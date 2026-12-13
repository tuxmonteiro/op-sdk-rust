//! In-memory secret cache used as a fallback when 1Password is unreachable.
//!
//! ## Contract
//!
//! - Every successful read populates the cache.
//! - When a read fails with a transport or availability error, the cached value is
//!   returned if it is still within its TTL.
//! - Each failed read records the outage. A later read that succeeds evicts and
//!   refreshes the entry, so the cache follows the service back to healthy state.
//! - Rate limits and authentication failures do not serve stale secrets: a rate
//!   limit means retry later, and an auth failure means the caller's credentials are
//!   wrong, which a cached value would mask.
//!
//! The cache never expires a successful path: it is checked only after a failure,
//! so a healthy service always wins over stale data.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use op_sdk_rust_shared::Error;

/// A cached secret and the instant it stops being usable as a fallback.
#[derive(Debug, Clone)]
struct Entry {
    value: String,
    expires_at: Instant,
}

/// Thread-safe, TTL-bounded cache of secret values keyed by reference.
#[derive(Debug, Default)]
pub struct SecretCache {
    ttl: Option<Duration>,
    entries: Mutex<HashMap<String, Entry>>,
    /// Number of consecutive failed reads since the last success.
    outages: Mutex<u64>,
}

impl SecretCache {
    /// Create a cache whose fallback values live for `ttl`.
    ///
    /// A zero TTL disables fallback: entries are stored but immediately expired.
    #[must_use]
    pub fn new(ttl: Duration) -> Self {
        Self {
            ttl: if ttl.is_zero() { None } else { Some(ttl) },
            entries: Mutex::new(HashMap::new()),
            outages: Mutex::new(0),
        }
    }

    /// The configured time-to-live.
    #[must_use]
    pub fn ttl(&self) -> Option<Duration> {
        self.ttl
    }

    /// Store a value, replacing any previous entry and resetting the outage count.
    pub fn store(&self, reference: &str, value: &str) {
        let Some(ttl) = self.ttl else {
            return;
        };
        if let Ok(mut entries) = self.entries.lock() {
            entries.insert(
                reference.to_string(),
                Entry {
                    value: value.to_string(),
                    expires_at: Instant::now() + ttl,
                },
            );
        }
        self.reset_outages();
    }

    /// Look up a still-valid fallback value. Expired entries are evicted.
    pub fn get_valid(&self, reference: &str) -> Option<String> {
        let Ok(mut entries) = self.entries.lock() else {
            return None;
        };
        let entry = entries.get(reference)?;
        if entry.expires_at <= Instant::now() {
            entries.remove(reference);
            return None;
        }
        Some(entry.value.clone())
    }

    /// Record one failed read.
    pub fn record_failure(&self) {
        if let Ok(mut outages) = self.outages.lock() {
            *outages = outages.saturating_add(1);
        }
    }

    /// Consecutive failed reads since the last success.
    #[must_use]
    pub fn outage_count(&self) -> u64 {
        self.outages.lock().map(|count| *count).unwrap_or(0)
    }

    /// True when the last read failed and no read has succeeded since.
    #[must_use]
    pub fn is_recovering(&self) -> bool {
        self.outage_count() > 0
    }

    /// Drop every entry.
    pub fn clear(&self) {
        if let Ok(mut entries) = self.entries.lock() {
            entries.clear();
        }
    }

    /// Number of stored entries, including expired ones not yet evicted.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries
            .lock()
            .map(|entries| entries.len())
            .unwrap_or(0)
    }

    /// True when no entry is stored.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    fn reset_outages(&self) {
        if let Ok(mut outages) = self.outages.lock() {
            *outages = 0;
        }
    }

    /// Classify an SDK error as an availability failure.
    ///
    /// Returns `true` only for errors that mean "the service is unreachable or
    /// failing", where a cached value is the right answer. Rate limits and auth
    /// failures are deliberately excluded.
    #[must_use]
    pub fn is_availability_failure(err: &Error) -> bool {
        match err {
            Error::RateLimitExceeded { .. }
            | Error::AuthExpired { .. }
            | Error::DesktopSessionExpired { .. }
            | Error::NotFound { .. }
            | Error::MessageTooLarge { .. }
            | Error::UnsupportedPlatform(_)
            | Error::Json(_)
            | Error::UnexpectedResponse(_) => false,
            // Transport and Python runtime failures mean the value could not be
            // fetched right now, so a cached value is the correct fallback.
            Error::Sdk { .. } | Error::Python { .. } => true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cache(ttl_ms: u64) -> SecretCache {
        SecretCache::new(Duration::from_millis(ttl_ms))
    }

    #[test]
    fn stores_and_returns_within_ttl() {
        let cache = cache(60_000);
        cache.store("op://vault/item/password", "hunter2");
        assert_eq!(
            cache.get_valid("op://vault/item/password").as_deref(),
            Some("hunter2")
        );
    }

    #[test]
    fn missing_reference_returns_none() {
        let cache = cache(60_000);
        assert!(cache.get_valid("op://nope").is_none());
    }

    #[test]
    fn zero_ttl_disables_caching() {
        let cache = cache(0);
        cache.store("op://vault/item/password", "value");
        assert!(cache.get_valid("op://vault/item/password").is_none());
        assert_eq!(cache.ttl(), None);
        assert!(cache.is_empty());
    }

    #[test]
    fn tracks_outages_and_recovery() {
        let cache = cache(60_000);
        assert!(!cache.is_recovering());
        cache.record_failure();
        cache.record_failure();
        assert_eq!(cache.outage_count(), 2);
        assert!(cache.is_recovering());
        cache.store("op://vault/item/password", "value");
        assert_eq!(cache.outage_count(), 0);
        assert!(!cache.is_recovering());
    }

    #[test]
    fn replacing_an_entry_updates_the_value() {
        let cache = cache(60_000);
        cache.store("op://vault/item/password", "old");
        cache.store("op://vault/item/password", "new");
        assert_eq!(
            cache.get_valid("op://vault/item/password").as_deref(),
            Some("new")
        );
    }

    #[test]
    fn poisoned_lock_falls_back_gracefully() {
        // A poisoned mutex must not panic a reader; it reports "no cached value".
        let cache = SecretCache::new(Duration::from_secs(60));
        let poisoned = std::sync::Arc::new(cache);
        let clone = std::sync::Arc::clone(&poisoned);
        let _ = std::thread::spawn(move || {
            let _guard = clone.entries.lock().unwrap();
            panic!("poison the lock");
        })
        .join();

        // Reads and writes on the poisoned entry store degrade to no-ops; they never
        // panic a caller.
        assert!(poisoned.get_valid("missing").is_none());
        assert_eq!(poisoned.len(), 0);
        poisoned.store("reference", "value");
        assert!(poisoned.get_valid("reference").is_none());

        // The outage counter lives behind its own lock and still works.
        poisoned.record_failure();
        assert_eq!(poisoned.outage_count(), 1);
        assert!(poisoned.is_recovering());
    }

    #[test]
    fn clear_drops_everything() {
        let cache = cache(60_000);
        cache.store("a", "1");
        cache.store("b", "2");
        assert_eq!(cache.len(), 2);
        cache.clear();
        assert!(cache.is_empty());
    }

    #[test]
    fn rate_limit_is_not_an_availability_failure() {
        let err = Error::RateLimitExceeded {
            message: "slow down".into(),
        };
        assert!(!SecretCache::is_availability_failure(&err));
    }

    #[test]
    fn auth_expiry_is_not_an_availability_failure() {
        let err = Error::AuthExpired {
            message: "expired".into(),
        };
        assert!(!SecretCache::is_availability_failure(&err));
    }

    #[test]
    fn unsupported_platform_is_not_an_availability_failure() {
        // A wrong CPU cannot be fixed by waiting; a cached value would hide it.
        let err = Error::UnsupportedPlatform("riscv64".into());
        assert!(!SecretCache::is_availability_failure(&err));
    }

    #[test]
    fn not_found_is_not_an_availability_failure() {
        let err = Error::NotFound {
            message: "variable is not in the environment".into(),
        };
        assert!(!SecretCache::is_availability_failure(&err));
    }

    #[test]
    fn transport_failures_are_availability_failures() {
        assert!(SecretCache::is_availability_failure(&Error::Sdk {
            message: "connection reset".into()
        }));
        assert!(SecretCache::is_availability_failure(&Error::Python {
            message: "interpreter gone".into()
        }));
    }

    #[test]
    fn entry_expires_after_ttl() {
        // Expiry uses the monotonic clock, so a short real TTL is the honest test.
        let cache = cache(20);
        cache.store("op://vault/item/password", "value");
        assert!(cache.get_valid("op://vault/item/password").is_some());
        std::thread::sleep(Duration::from_millis(30));
        assert!(cache.get_valid("op://vault/item/password").is_none());
        // Expired entries are evicted on read.
        assert!(cache.is_empty());
    }
}
