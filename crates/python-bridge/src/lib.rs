//! PyO3 bridge to the vendored 1Password Python SDK.
//!
//! ## Model
//!
//! A single dedicated thread owns the CPython interpreter and a private asyncio
//! event loop for the lifetime of the process. Rust callers submit an
//! [`Operation`] over a channel and await a [`oneshot`] reply; the owner thread
//! runs `await InnerClient.invoke(...)` and returns the raw JSON string.
//!
//! This keeps all Python state single-threaded (no GIL contention, no re-entrant
//! interpreter loops) and matches the SDK's own async design. The 50 MiB
//! `MESSAGE_LIMIT` is enforced on the Rust side before crossing the boundary.
//!
//! Transport selection (matches `Client.authenticate`):
//! - service account token -> `UniffiCore` (bundled native core),
//! - desktop account name -> `DesktopCore` (IPC to the 1Password app).

mod config;
mod error;
mod operation;
mod thread;

pub use config::{
    BridgeConfig, SDK_DISTRIBUTION, SDK_SRC_DIR_ENV_VAR, SDK_VERSION, SDK_VERSION_CHECK_ENV_VAR,
};
pub use error::BridgeError;
pub use operation::{Operation, OperationResult};
pub use thread::{Auth, Bridge};

/// Default integration name reported to 1Password (matches the Python SDK).
pub const DEFAULT_INTEGRATION_NAME: &str = "Unknown";
/// Default integration version reported to 1Password.
pub const DEFAULT_INTEGRATION_VERSION: &str = "Unknown";
