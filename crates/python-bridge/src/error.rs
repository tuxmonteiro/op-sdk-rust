//! Errors raised by the bridge before or across the Python boundary.

/// Failures that occur in the Rust/Python boundary itself.
#[derive(Debug, thiserror::Error)]
pub enum BridgeError {
    /// The owning interpreter thread could not be started.
    #[error("failed to start interpreter thread: {0}")]
    ThreadStart(String),

    /// The interpreter thread is gone (panic or shutdown).
    #[error("interpreter thread is no longer running")]
    ThreadGone,

    /// The embedded Python runtime reported an error.
    #[error("python runtime error: {message}")]
    Python {
        /// Exception message reported by Python.
        message: String,
    },

    /// The SDK sources could not be located or imported.
    #[error("1Password Python SDK not found: {0}")]
    SdkNotFound(String),

    /// Authentication failed while starting the client.
    #[error("{kind}: {message}")]
    Sdk {
        /// Exception class name, e.g. `AuthExpired`.
        kind: String,
        /// Message text from the core.
        message: String,
    },

    /// The request exceeds the FFI message limit.
    #[error("message size {actual} bytes exceeds the {limit} byte limit")]
    MessageTooLarge {
        /// Configured limit in bytes.
        limit: usize,
        /// Actual serialized size in bytes.
        actual: usize,
    },

    /// JSON handling failed.
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
}

/// Alias used by the bridge internals.
pub type Result<T> = std::result::Result<T, BridgeError>;
