//! Rust SDK for 1Password, wrapping the official Python SDK through PyO3.

pub(crate) use client::{invoke, invoke_stateless};

pub mod cache;
pub mod cached;
pub mod client;
pub mod environments;
pub mod groups;
pub mod items;
pub mod secret;
pub mod vaults;

/// Default integration name reported to 1Password.
pub const DEFAULT_INTEGRATION_NAME: &str = op_sdk_rust_bridge::DEFAULT_INTEGRATION_NAME;
/// Default integration version reported to 1Password.
pub const DEFAULT_INTEGRATION_VERSION: &str = op_sdk_rust_bridge::DEFAULT_INTEGRATION_VERSION;

pub use cache::SecretCache;
pub use cached::{
    spawn_recovery, CachePolicy, CachedSecret, CachedSecrets, SecretProvider, Source,
};
pub use client::{Auth, Client, ClientBuilder};
pub use op_sdk_rust_shared as types;
pub use op_sdk_rust_shared::{Error, Result};
