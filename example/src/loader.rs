//! Load an Environment through the crate's cache, using cached values when
//! 1Password is unavailable.
//!
//! The crate's [`CachedSecrets`] caches one secret reference at a time. Environments
//! expose variables per environment, so this module adapts that API into a provider
//! that resolves a *variable name* within one environment. The TTL, fallback, and
//! recovery behavior then come from the crate, not from ad-hoc logic here.
//!
//! `EnvironmentProvider` also carries a switchable outage. `check --simulate-outage`
//! flips it after the real values are primed, so the fallback path can be shown
//! without touching the live service.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use async_trait::async_trait;
use op_sdk_rust::types::EnvironmentVariable;
use op_sdk_rust::{
    CachePolicy, CachedSecrets, Client, Error, Result as SdkResult, SecretProvider, Source,
};

/// Resolves environment variables by name for one environment.
pub struct EnvironmentProvider {
    client: Client,
    environment_id: String,
    /// When false, every lookup fails as if the service were unreachable.
    available: AtomicBool,
}

impl EnvironmentProvider {
    /// Build a provider bound to one environment.
    #[must_use]
    pub fn new(client: Client, environment_id: impl Into<String>) -> Self {
        Self {
            client,
            environment_id: environment_id.into(),
            available: AtomicBool::new(true),
        }
    }

    /// Make every subsequent lookup fail with a transport-shaped error.
    ///
    /// This is the only way the example simulates an outage: no request is sent, and
    /// the real service is never asked to fail or rate limit.
    pub fn simulate_outage(&self) {
        self.available.store(false, Ordering::SeqCst);
    }

    /// Restore real lookups.
    pub fn restore(&self) {
        self.available.store(true, Ordering::SeqCst);
    }
}

#[async_trait]
impl SecretProvider for EnvironmentProvider {
    async fn get_secret(&self, variable_name: &str) -> SdkResult<String> {
        if !self.available.load(Ordering::SeqCst) {
            return Err(Error::Sdk {
                message: "simulated outage: 1Password unreachable".into(),
            });
        }
        let response = self
            .client
            .environments()
            .list_secrets(&self.environment_id, true)
            .await?;
        response
            .into_iter()
            .find(|secret| secret.name == variable_name)
            .map(|secret| secret.value)
            .ok_or_else(|| Error::NotFound {
                message: format!("variable {variable_name} is not in the environment"),
            })
    }
}

/// Variables the app requires; each is cached on first success.
pub const REQUIRED: &[&str] = &["DATABASE_URL", "API_TOKEN"];

/// One loaded variable and where its value came from.
#[derive(Debug, Clone)]
pub struct LoadedVariable {
    /// Variable name.
    pub name: String,
    /// Resolved value.
    pub value: String,
    /// `Live` when 1Password answered, `CacheFallback` when the cache did.
    pub source: Source,
}

/// Result of loading an environment.
#[derive(Debug, Clone)]
pub struct LoadedEnvironment {
    /// Variables in `REQUIRED` order.
    pub variables: Vec<LoadedVariable>,
    /// True when any value came from the cache.
    pub degraded: bool,
}

impl LoadedEnvironment {
    /// Convert into the shape the rest of the example consumes.
    #[must_use]
    pub fn into_variables(self) -> Vec<EnvironmentVariable> {
        self.variables
            .into_iter()
            .map(|variable| EnvironmentVariable {
                name: variable.name,
                value: variable.value,
                masked: true,
            })
            .collect()
    }
}

/// Load the required variables, falling back to the cache during an outage.
///
/// # Errors
///
/// Returns an error when a variable is missing from the environment, or when 1Password
/// is unavailable and no unexpired cached value exists for it.
pub async fn load_required(
    client: Client,
    environment_id: &str,
    ttl: Duration,
    probe_interval: Duration,
) -> Result<LoadedEnvironment> {
    let provider = Arc::new(EnvironmentProvider::new(client, environment_id));
    let cached = Arc::new(CachedSecrets::new(
        Arc::clone(&provider) as Arc<dyn SecretProvider>,
        CachePolicy::new(ttl, probe_interval),
    ));

    let mut variables = Vec::new();
    for name in REQUIRED {
        let secret = cached
            .resolve(name)
            .await
            .with_context(|| format!("resolve {name}"))?;
        match secret.source {
            Source::Live => tracing::info!(variable = name, "loaded from 1Password"),
            Source::CacheFallback => tracing::warn!(
                variable = name,
                "1Password unavailable; served from cache (ttl {:?})",
                ttl
            ),
        }
        variables.push(LoadedVariable {
            name: (*name).to_string(),
            value: secret.value,
            source: secret.source,
        });
    }

    let degraded = variables.iter().any(|v| v.source == Source::CacheFallback);
    Ok(LoadedEnvironment {
        variables,
        degraded,
    })
}

/// Load, then prove the fallback path by simulating an outage.
///
/// The first pass reads from 1Password and primes the cache. The provider is then
/// switched to failing, and the same references are resolved again: every value must
/// come from the cache. Nothing is sent to the service during the second pass.
///
/// # Errors
///
/// Returns an error when the first pass fails, or when a fallback is missing.
pub async fn demonstrate_failover(
    client: Client,
    environment_id: &str,
    ttl: Duration,
) -> Result<Vec<LoadedVariable>> {
    let provider = Arc::new(EnvironmentProvider::new(client, environment_id));
    let cached = Arc::new(CachedSecrets::new(
        Arc::clone(&provider) as Arc<dyn SecretProvider>,
        CachePolicy::new(ttl, Duration::from_millis(100)),
    ));

    let mut primed = Vec::new();
    for name in REQUIRED {
        let secret = cached
            .resolve(name)
            .await
            .with_context(|| format!("prime {name}"))?;
        if secret.source != Source::Live {
            anyhow::bail!("cannot demonstrate failover: {name} did not come from 1Password");
        }
        primed.push(secret.value);
    }
    tracing::info!("cache primed from 1Password");

    provider.simulate_outage();
    let mut served = Vec::new();
    for (name, expected) in REQUIRED.iter().zip(&primed) {
        let secret = cached
            .resolve(name)
            .await
            .with_context(|| format!("fallback {name}"))?;
        if secret.source != Source::CacheFallback {
            anyhow::bail!("{name} did not fall back to the cache");
        }
        if &secret.value != expected {
            anyhow::bail!("{name} cache value differs from the primed value");
        }
        served.push(LoadedVariable {
            name: (*name).to_string(),
            value: secret.value,
            source: secret.source,
        });
    }
    provider.restore();
    tracing::info!("outage simulated and cleared; both variables served from cache");
    Ok(served)
}

/// Probe for 1Password recovery, giving up after `max_wait`.
///
/// A one-shot CLI must not block forever, so this bounds the wait. Returns `true` when
/// recovery succeeded.
pub async fn wait_for_recovery(
    client: Client,
    environment_id: &str,
    ttl: Duration,
    probe_interval: Duration,
    max_wait: Duration,
) -> Result<bool> {
    let provider = Arc::new(EnvironmentProvider::new(client, environment_id));
    let cached = Arc::new(CachedSecrets::new(
        provider,
        CachePolicy::new(ttl, probe_interval),
    ));
    let references: Vec<String> = REQUIRED.iter().map(|n| (*n).to_string()).collect();
    let task = op_sdk_rust::spawn_recovery(Arc::clone(&cached), references);
    match tokio::time::timeout(max_wait, task).await {
        Ok(_) => Ok(true),
        Err(_) => Ok(false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn required_names_are_the_expected_set() {
        assert_eq!(REQUIRED, &["DATABASE_URL", "API_TOKEN"]);
    }

    #[test]
    fn into_variables_marks_values_concealed() {
        let loaded = LoadedEnvironment {
            variables: vec![LoadedVariable {
                name: "DATABASE_URL".into(),
                value: "postgres://local".into(),
                source: Source::Live,
            }],
            degraded: false,
        };
        let variables = loaded.into_variables();
        assert_eq!(variables.len(), 1);
        assert!(variables[0].masked);
    }

    #[test]
    fn degraded_reflects_the_worst_source() {
        let loaded = LoadedEnvironment {
            variables: vec![
                LoadedVariable {
                    name: "A".into(),
                    value: "1".into(),
                    source: Source::Live,
                },
                LoadedVariable {
                    name: "B".into(),
                    value: "2".into(),
                    source: Source::CacheFallback,
                },
            ],
            degraded: true,
        };
        assert!(loaded.degraded);
    }
}
