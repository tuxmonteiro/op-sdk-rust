//! Live tests for the secret cache against a real 1Password account.
//!
//! ## Opt-in and low volume
//!
//! These tests make real API calls, so they run only when `OP_LIVE_TESTS=1` is set in
//! addition to `OP_SERVICE_ACCOUNT_TOKEN`. A normal `cargo test` never touches the
//! network. Each test spends a fixed, small number of calls: one vault list, one item
//! create, one resolve, one delete. Nothing loops, retries, or polls the service, so
//! these tests never provoke a rate limit and stop after a single attempt if one is
//! already in effect.
//!
//! ## What is real and what is simulated
//!
//! Live reads go through the real client: 1Password produces the value, and recovery
//! re-reads from 1Password. Only the *outage* is simulated, injected at the
//! `SecretProvider` seam, which is the same boundary production uses when the
//! transport fails. The service is never taken down and never asked to rate limit.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use async_trait::async_trait;
use op_sdk_rust::types::{ItemCategory, ItemCreateParams, ItemField, ItemFieldType};
use op_sdk_rust::{
    Auth, CachePolicy, CachedSecrets, Client, Error, Result, SecretProvider, Source,
};

fn load_token() -> Option<String> {
    if std::env::var("OP_LIVE_TESTS").ok().as_deref() != Some("1") {
        return None;
    }
    if let Ok(token) = std::env::var("OP_SERVICE_ACCOUNT_TOKEN") {
        if !token.is_empty() {
            return Some(token);
        }
    }
    let env_file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.env");
    dotenvy::from_path(&env_file).ok();
    std::env::var("OP_SERVICE_ACCOUNT_TOKEN")
        .ok()
        .filter(|token| !token.is_empty())
}

fn token() -> Option<&'static str> {
    static TOKEN: OnceLock<Option<String>> = OnceLock::new();
    TOKEN.get_or_init(load_token).as_deref()
}

async fn client() -> Option<Client> {
    let token = token()?;
    Client::builder()
        .auth(Auth::ServiceAccount(token.to_string()))
        .integration("op-sdk-rust-live-cache", "1.0.1")
        .build()
        .await
        .ok()
}

fn is_rate_limited(err: &Error) -> bool {
    matches!(err, Error::RateLimitExceeded { .. })
        || matches!(err, Error::Sdk { message } if message.contains("rate limit"))
}

fn unique(prefix: &str) -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("{prefix}-{}-{nanos}", std::process::id())
}

/// Live provider with a switchable simulated outage.
struct FlakyProvider {
    live: Arc<op_sdk_rust::secret::Secrets>,
    available: AtomicBool,
}

impl FlakyProvider {
    fn new(live: op_sdk_rust::secret::Secrets) -> Self {
        Self {
            live: Arc::new(live),
            available: AtomicBool::new(true),
        }
    }

    fn take_down(&self) {
        self.available.store(false, Ordering::SeqCst);
    }

    fn bring_up(&self) {
        self.available.store(true, Ordering::SeqCst);
    }
}

#[async_trait]
impl SecretProvider for FlakyProvider {
    async fn get_secret(&self, reference: &str) -> Result<String> {
        if self.available.load(Ordering::SeqCst) {
            self.live.resolve(reference).await
        } else {
            Err(Error::Sdk {
                message: "simulated outage: connection reset".into(),
            })
        }
    }
}

/// Create one login item with a random password.
///
/// Returns `None` (and the test skips) on the first rate limit or when no vault is
/// visible, so a limited account costs at most one call per test.
async fn create_item_with_password(client: &Client) -> Option<(String, String, String)> {
    let vaults = match client.vaults().list(None).await {
        Ok(vaults) => vaults,
        Err(err) if is_rate_limited(&err) => {
            eprintln!("skipping: {err}");
            return None;
        }
        Err(err) => panic!("list vaults: {err}"),
    };
    let Some(vault) = vaults.first() else {
        eprintln!("skipping: no vault visible");
        return None;
    };

    let password = unique("pw");
    let params = ItemCreateParams {
        category: ItemCategory::LOGIN,
        vault_id: vault.id.clone(),
        title: unique("cache-live-item"),
        fields: Some(vec![ItemField {
            id: "password".into(),
            title: "password".into(),
            section_id: None,
            field_type: ItemFieldType::CONCEALED,
            value: password.clone(),
            details: None,
        }]),
        sections: None,
        notes: None,
        tags: None,
        websites: None,
        files: None,
        document: None,
    };

    match client.items().create(&params).await {
        Ok(item) => Some((vault.id.clone(), item.id, password)),
        Err(err) if is_rate_limited(&err) => {
            eprintln!("skipping: {err}");
            None
        }
        Err(err) => panic!("create item: {err}"),
    }
}

/// The full cycle with five real calls total: list, create, two resolves, delete.
#[tokio::test]
async fn live_failover_then_recovery_cycle() {
    let Some(client) = client().await else {
        eprintln!("skipping: set OP_LIVE_TESTS=1 and OP_SERVICE_ACCOUNT_TOKEN to run");
        return;
    };
    let Some((vault_id, item_id, password)) = create_item_with_password(&client).await else {
        return;
    };

    let reference = format!("op://{vault_id}/{item_id}/password");
    let provider = Arc::new(FlakyProvider::new(client.secrets().clone()));
    let cached = Arc::new(CachedSecrets::new(
        Arc::clone(&provider) as Arc<dyn SecretProvider>,
        CachePolicy::new(Duration::from_secs(600), Duration::from_millis(200)),
    ));

    // 1. Healthy: a real read primes the cache.
    let live = cached.resolve(&reference).await.expect("live resolve");
    assert_eq!(live.source, Source::Live);
    assert_eq!(live.value, password);
    assert_eq!(cached.cache().len(), 1);
    assert!(!cached.is_degraded());

    // 2. Simulated outage: the real value is served from the cache, no API call.
    provider.take_down();
    let fallback = cached.resolve(&reference).await.expect("fallback");
    assert_eq!(fallback.source, Source::CacheFallback);
    assert_eq!(fallback.value, password);
    assert!(cached.is_degraded());

    // 3. Simulated recovery: one real read re-validates and refreshes the cache.
    provider.bring_up();
    tokio::time::timeout(Duration::from_secs(10), cached.recover(&reference))
        .await
        .expect("recovery must finish")
        .expect("recovery must succeed against the real service");

    let recovered = cached.resolve(&reference).await.expect("live again");
    assert_eq!(recovered.source, Source::Live);
    assert_eq!(recovered.value, password);
    assert!(!cached.is_degraded());

    // 4. Simulated outage again: the cycle repeats with no API call.
    provider.take_down();
    let again = cached.resolve(&reference).await.expect("fallback again");
    assert_eq!(again.source, Source::CacheFallback);
    assert_eq!(again.value, password);

    client.items().delete(&vault_id, &item_id).await.ok();
}

/// A deletion on the real service must not be masked by a cached value.
#[tokio::test]
async fn live_deleted_secret_is_not_served_from_cache() {
    let Some(client) = client().await else {
        eprintln!("skipping: set OP_LIVE_TESTS=1 and OP_SERVICE_ACCOUNT_TOKEN to run");
        return;
    };
    let Some((vault_id, item_id, _password)) = create_item_with_password(&client).await else {
        return;
    };

    let reference = format!("op://{vault_id}/{item_id}/password");
    let provider = Arc::new(FlakyProvider::new(client.secrets().clone()));
    let cached = CachedSecrets::new(
        Arc::clone(&provider) as Arc<dyn SecretProvider>,
        CachePolicy::new(Duration::from_secs(600), Duration::from_millis(200)),
    );

    cached.resolve(&reference).await.expect("prime");

    // Delete on the real service, then read again while it is healthy: the read must
    // fail rather than serve the primed value.
    client
        .items()
        .delete(&vault_id, &item_id)
        .await
        .expect("delete item");

    match cached.resolve(&reference).await {
        Err(err) => eprintln!("deleted secret reported as: {err}"),
        Ok(secret) => panic!(
            "deleted secret must not resolve; got value from {:?}",
            secret.source
        ),
    }
}
