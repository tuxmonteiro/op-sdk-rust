//! Cached secret resolution with automatic failover and recovery.
//!
//! Wraps [`SecretProvider`] so reads hit 1Password first and fall back to an
//! in-memory cache only when the service is unavailable. A background probe polls
//! while the service is down; the first successful probe evicts stale entries and
//! refreshes them, returning the client to the live path. If the service fails
//! again, the cache takes over once more.
//!
//! Useful for applications that start before the network, run during an outage, or
//! hold a long-lived session through a 1Password restart.

use std::sync::Arc;
use std::time::Duration;

#[cfg(test)]
use op_sdk_rust_shared::Error;

use async_trait::async_trait;
use op_sdk_rust_shared::Result;

use crate::cache::SecretCache;

/// Anything that can resolve a secret reference. Implemented by the live client and
/// by test doubles.
#[async_trait]
pub trait SecretProvider: Send + Sync {
    /// Resolve one secret reference.
    ///
    /// # Errors
    ///
    /// Returns the provider's error, unmodified.
    async fn get_secret(&self, reference: &str) -> Result<String>;
}

/// Timing for cache failover and recovery.
#[derive(Debug, Clone, Copy)]
pub struct CachePolicy {
    /// How long a cached value stays usable as a fallback.
    pub ttl: Duration,
    /// How often to retry 1Password while it is unavailable.
    pub probe_interval: Duration,
}

impl CachePolicy {
    /// Build a policy from a TTL, probing every `probe_interval`.
    #[must_use]
    pub fn new(ttl: Duration, probe_interval: Duration) -> Self {
        Self {
            ttl,
            probe_interval,
        }
    }
}

impl Default for CachePolicy {
    /// Ten-minute TTL, probing once a minute.
    fn default() -> Self {
        Self {
            ttl: Duration::from_secs(600),
            probe_interval: Duration::from_secs(60),
        }
    }
}

/// Where a resolved value came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// The value came from 1Password.
    Live,
    /// The value came from the cache after an availability failure.
    CacheFallback,
}

/// A resolved value along with where it came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CachedSecret {
    /// The resolved value.
    pub value: String,
    /// Where the value came from.
    pub source: Source,
}

/// Caching wrapper over a [`SecretProvider`].
pub struct CachedSecrets {
    provider: Arc<dyn SecretProvider>,
    cache: Arc<SecretCache>,
    policy: CachePolicy,
}

impl CachedSecrets {
    /// Wrap `provider`, caching fallbacks for the policy's TTL.
    #[must_use]
    pub fn new(provider: Arc<dyn SecretProvider>, policy: CachePolicy) -> Self {
        Self {
            provider,
            cache: Arc::new(SecretCache::new(policy.ttl)),
            policy,
        }
    }

    /// Wrap the live [`crate::secret::Secrets`] API.
    #[must_use]
    pub fn from_client(client: &crate::Client, policy: CachePolicy) -> Self {
        Self::new(Arc::new(client.secrets().clone()), policy)
    }

    /// Share the cache so a recovery task can refresh it.
    #[must_use]
    pub fn cache(&self) -> Arc<SecretCache> {
        Arc::clone(&self.cache)
    }

    /// Resolve a reference, using the cache only if 1Password is unavailable.
    ///
    /// # Errors
    ///
    /// Returns the original error when the failure is not an availability failure,
    /// or when no unexpired fallback value exists.
    pub async fn resolve(&self, reference: &str) -> Result<CachedSecret> {
        match self.provider.get_secret(reference).await {
            Ok(value) => {
                // Healthy path: refresh the entry. This evicts any stale value and
                // resets the outage count, completing recovery.
                self.cache.store(reference, &value);
                Ok(CachedSecret {
                    value,
                    source: Source::Live,
                })
            }
            Err(err) if SecretCache::is_availability_failure(&err) => {
                self.cache.record_failure();
                match self.cache.get_valid(reference) {
                    Some(value) => Ok(CachedSecret {
                        value,
                        source: Source::CacheFallback,
                    }),
                    None => Err(err),
                }
            }
            Err(err) => Err(err),
        }
    }

    /// True while 1Password is considered unavailable.
    #[must_use]
    pub fn is_degraded(&self) -> bool {
        self.cache.is_recovering()
    }

    /// Retry a reference until 1Password answers, refreshing the cache on success.
    ///
    /// Runs one attempt per `probe_interval`. Dropping the future stops the loop,
    /// which is how a caller cancels recovery.
    ///
    /// # Errors
    ///
    /// Returns an error only for a non-availability failure, which retrying cannot
    /// fix; otherwise runs until cancelled.
    pub async fn recover(&self, reference: &str) -> Result<()> {
        loop {
            match self.provider.get_secret(reference).await {
                Ok(value) => {
                    self.cache.store(reference, &value);
                    return Ok(());
                }
                Err(err) if SecretCache::is_availability_failure(&err) => {
                    tokio::time::sleep(self.policy.probe_interval).await;
                }
                Err(err) => return Err(err),
            }
        }
    }

    /// One probe pass over `references`: refresh every one that answers.
    ///
    /// Returns the references still waiting, so the caller can retry them.
    ///
    /// A non-availability error (bad credentials, rate limit) cannot be fixed by
    /// retrying, so that reference is dropped here rather than spinning forever;
    /// the error is reported once instead.
    async fn probe_once(&self, references: &[String]) -> Vec<String> {
        let mut pending = Vec::new();
        for reference in references {
            match self.provider.get_secret(reference).await {
                Ok(value) => self.cache.store(reference, &value),
                Err(err) if SecretCache::is_availability_failure(&err) => {
                    pending.push(reference.clone());
                }
                Err(err) => {
                    eprintln!("op-sdk-rust: recovery stopped for {reference}: {err}");
                }
            }
        }
        pending
    }
}

/// Start a background task that probes `references` until 1Password answers.
///
/// Each successful probe stores the fresh value in the cache. The task ends once
/// every reference has been refreshed. Dropping the returned handle aborts it.
#[must_use]
pub fn spawn_recovery(
    secrets: Arc<CachedSecrets>,
    references: Vec<String>,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let started = std::time::Instant::now();
        let mut pending = references;
        loop {
            let remaining = secrets.probe_once(&pending).await;
            if remaining.is_empty() {
                eprintln!(
                    "op-sdk-rust: 1Password is reachable again after {:?}; cache refreshed",
                    started.elapsed()
                );
                return;
            }
            pending = remaining;
            tokio::time::sleep(secrets.policy.probe_interval).await;
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    /// Provider whose behavior the test flips at will.
    ///
    /// `Error` is not `Clone`, so the failure is stored as a factory closure that
    /// builds a fresh error per call.
    struct ScriptedProvider {
        fail_with: Mutex<Option<fn() -> op_sdk_rust_shared::Error>>,
        value: Mutex<String>,
    }

    impl ScriptedProvider {
        fn up(value: &str) -> Arc<Self> {
            Arc::new(Self {
                fail_with: Mutex::new(None),
                value: Mutex::new(value.to_string()),
            })
        }

        fn down(&self, err: fn() -> Error) {
            *self.fail_with.lock().unwrap() = Some(err);
        }

        fn recover_with(&self, value: &str) {
            *self.value.lock().unwrap() = value.to_string();
            *self.fail_with.lock().unwrap() = None;
        }
    }

    #[async_trait]
    impl SecretProvider for ScriptedProvider {
        async fn get_secret(&self, _reference: &str) -> Result<String> {
            let failure = *self.fail_with.lock().unwrap();
            match failure {
                Some(build_err) => Err(build_err()),
                None => Ok(self.value.lock().unwrap().clone()),
            }
        }
    }

    fn outage() -> Error {
        Error::Sdk {
            message: "connection reset".into(),
        }
    }

    fn outage_err() -> fn() -> Error {
        outage
    }

    fn rate_limit_err() -> fn() -> Error {
        || Error::RateLimitExceeded {
            message: "slow down".into(),
        }
    }

    fn auth_expired_err() -> fn() -> Error {
        || Error::AuthExpired {
            message: "expired".into(),
        }
    }

    const REF: &str = "op://vault/item/password";

    fn wrap(provider: &Arc<ScriptedProvider>, policy: CachePolicy) -> CachedSecrets {
        CachedSecrets::new(Arc::clone(provider) as Arc<dyn SecretProvider>, policy)
    }

    fn fast_policy() -> CachePolicy {
        CachePolicy::new(Duration::from_secs(600), Duration::from_millis(1))
    }

    #[tokio::test]
    async fn live_reads_populate_the_cache() {
        let provider = ScriptedProvider::up("hunter2");
        let secrets = wrap(&provider, CachePolicy::default());
        let got = secrets.resolve(REF).await.expect("resolve");
        assert_eq!(got.value, "hunter2");
        assert_eq!(got.source, Source::Live);
        assert!(!secrets.is_degraded());
    }

    #[tokio::test]
    async fn serves_cache_when_the_service_fails() {
        let provider = ScriptedProvider::up("hunter2");
        let secrets = wrap(&provider, CachePolicy::default());
        secrets.resolve(REF).await.expect("prime cache");

        provider.down(outage_err());
        let got = secrets.resolve(REF).await.expect("fallback");
        assert_eq!(got.value, "hunter2");
        assert_eq!(got.source, Source::CacheFallback);
        assert!(secrets.is_degraded());
    }

    #[tokio::test]
    async fn fails_when_down_without_a_cached_value() {
        let provider = ScriptedProvider::up("x");
        provider.down(outage_err());
        let secrets = wrap(&provider, CachePolicy::default());
        assert!(secrets.resolve(REF).await.is_err());
        assert!(secrets.is_degraded());
    }

    #[tokio::test]
    async fn recovery_evicts_stale_values_and_returns_to_live() {
        let provider = ScriptedProvider::up("old");
        let secrets = wrap(&provider, fast_policy());
        secrets.resolve(REF).await.expect("prime cache");
        provider.down(outage_err());
        let stale = secrets.resolve(REF).await.expect("fallback");
        assert_eq!(stale.source, Source::CacheFallback);

        provider.recover_with("new");
        secrets.recover(REF).await.expect("recover");

        let fresh = secrets.resolve(REF).await.expect("live again");
        assert_eq!(fresh.value, "new");
        assert_eq!(fresh.source, Source::Live);
        assert!(!secrets.is_degraded());
    }

    #[tokio::test]
    async fn cycles_between_live_and_cache() {
        let provider = ScriptedProvider::up("v1");
        let secrets = wrap(&provider, fast_policy());

        assert_eq!(secrets.resolve(REF).await.unwrap().source, Source::Live);

        provider.down(outage_err());
        assert_eq!(
            secrets.resolve(REF).await.unwrap().source,
            Source::CacheFallback
        );

        provider.recover_with("v2");
        secrets.recover(REF).await.expect("recover");
        assert_eq!(secrets.resolve(REF).await.unwrap().source, Source::Live);

        // Fails again: the refreshed value is served from cache.
        provider.down(outage_err());
        let again = secrets.resolve(REF).await.expect("fallback again");
        assert_eq!(again.value, "v2");
        assert_eq!(again.source, Source::CacheFallback);
    }

    #[tokio::test]
    async fn rate_limit_is_not_masked_by_the_cache() {
        let provider = ScriptedProvider::up("value");
        let secrets = wrap(&provider, CachePolicy::default());
        secrets.resolve(REF).await.expect("prime");

        provider.down(rate_limit_err());
        assert!(
            secrets.resolve(REF).await.is_err(),
            "rate limit must surface"
        );
    }

    #[tokio::test]
    async fn auth_failure_is_not_masked_by_the_cache() {
        let provider = ScriptedProvider::up("value");
        let secrets = wrap(&provider, CachePolicy::default());
        secrets.resolve(REF).await.expect("prime");

        provider.down(auth_expired_err());
        assert!(
            secrets.resolve(REF).await.is_err(),
            "auth failure must surface"
        );
    }

    #[tokio::test]
    async fn expired_cache_is_not_served() {
        let provider = ScriptedProvider::up("value");
        // 20 ms TTL: let it lapse, then fail.
        let secrets = wrap(
            &provider,
            CachePolicy::new(Duration::from_millis(20), Duration::from_millis(1)),
        );
        secrets.resolve(REF).await.expect("prime");
        std::thread::sleep(Duration::from_millis(40));
        provider.down(outage_err());
        assert!(
            secrets.resolve(REF).await.is_err(),
            "expired fallback must not be served"
        );
    }

    #[tokio::test]
    async fn cache_accessor_returns_the_shared_store() {
        let provider = ScriptedProvider::up("value");
        let secrets = wrap(&provider, CachePolicy::default());
        secrets.resolve(REF).await.expect("prime");
        assert_eq!(secrets.cache().len(), 1);
    }

    #[tokio::test]
    async fn recover_retries_until_the_service_answers() {
        let provider = ScriptedProvider::up("old");
        let secrets = wrap(&provider, fast_policy());
        secrets.resolve(REF).await.expect("prime");
        provider.down(outage_err());

        // Flip to healthy after one failed probe: `recover` must loop, not give up.
        let handle = {
            let provider = Arc::clone(&provider);
            tokio::spawn(async move {
                tokio::time::sleep(Duration::from_millis(20)).await;
                provider.recover_with("recovered");
            })
        };
        secrets.recover(REF).await.expect("recover");
        handle.await.expect("flipper");

        assert_eq!(secrets.resolve(REF).await.unwrap().value, "recovered");
    }

    #[tokio::test]
    async fn recover_returns_non_retryable_errors() {
        let provider = ScriptedProvider::up("old");
        let secrets = wrap(&provider, fast_policy());
        secrets.resolve(REF).await.expect("prime");
        provider.down(auth_expired_err());
        assert!(secrets.recover(REF).await.is_err());
    }

    #[tokio::test]
    async fn spawn_recovery_retries_until_the_service_answers() {
        let provider = ScriptedProvider::up("old");
        let secrets = Arc::new(wrap(&provider, fast_policy()));
        provider.down(outage_err());

        let handle = {
            let provider = Arc::clone(&provider);
            tokio::spawn(async move {
                tokio::time::sleep(Duration::from_millis(20)).await;
                provider.recover_with("later");
            })
        };
        let task = spawn_recovery(Arc::clone(&secrets), vec![REF.to_string()]);
        tokio::time::timeout(Duration::from_secs(5), task)
            .await
            .expect("recovery finishes")
            .expect("no panic");
        handle.await.expect("flipper");

        assert_eq!(secrets.resolve(REF).await.unwrap().value, "later");
    }

    #[tokio::test]
    async fn spawn_recovery_gives_up_on_non_retryable_errors() {
        let provider = ScriptedProvider::up("old");
        let secrets = Arc::new(wrap(&provider, fast_policy()));
        secrets.resolve(REF).await.expect("prime");

        // Auth failure is not retryable: the recovery task must end, not spin.
        provider.down(auth_expired_err());
        let handle = spawn_recovery(Arc::clone(&secrets), vec![REF.to_string()]);
        tokio::time::timeout(Duration::from_secs(5), handle)
            .await
            .expect("recovery must not spin on auth errors")
            .expect("no panic");
    }

    #[tokio::test]
    async fn spawn_recovery_refreshes_and_stops() {
        let provider = ScriptedProvider::up("old");
        let secrets = Arc::new(wrap(&provider, fast_policy()));
        secrets.resolve(REF).await.expect("prime");

        provider.down(outage_err());
        provider.recover_with("fresh");
        let handle = spawn_recovery(Arc::clone(&secrets), vec![REF.to_string()]);
        tokio::time::timeout(Duration::from_secs(5), handle)
            .await
            .expect("recovery finishes")
            .expect("no panic");

        let got = secrets.resolve(REF).await.expect("live");
        assert_eq!(got.value, "fresh");
        assert_eq!(got.source, Source::Live);
        assert!(!secrets.is_degraded());
    }
}
