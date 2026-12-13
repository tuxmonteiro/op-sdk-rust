//! Error model mirroring the Python SDK's typed exceptions.

/// Result alias used across the SDK.
pub type Result<T> = std::result::Result<T, Error>;

/// Errors surfaced by the SDK.
///
/// The three named variants mirror the Python SDK's typed exceptions. Everything
/// else is carried in [`Error::Sdk`] with the message raised by the core.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The desktop app session expired. The bridge re-authenticates once before
    /// returning this.
    #[error("desktop session expired: {message}")]
    DesktopSessionExpired { message: String },

    /// The 1Password API rate limit was exceeded.
    #[error("rate limit exceeded: {message}")]
    RateLimitExceeded { message: String },

    /// Authentication credentials expired or were rejected.
    #[error("authentication expired: {message}")]
    AuthExpired { message: String },

    /// Any other error reported by the SDK core.
    #[error("1Password SDK error: {message}")]
    Sdk { message: String },

    /// The requested item or reference does not exist.
    ///
    /// Distinct from [`Error::Sdk`] because it is a definite answer from a healthy
    /// service, not an outage: a cache must not serve a stale value for it.
    #[error("not found: {message}")]
    NotFound { message: String },

    /// The request payload exceeds the 50 MiB FFI message limit.
    #[error("message size {actual} bytes exceeds the {limit} byte limit")]
    MessageTooLarge { limit: usize, actual: usize },

    /// The embedded Python runtime could not be started or is misconfigured.
    #[error("python runtime error: {message}")]
    Python { message: String },

    /// The current platform/architecture has no bundled native core.
    #[error("unsupported platform: {0}")]
    UnsupportedPlatform(String),

    /// JSON (de)serialization failed.
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),

    /// The SDK returned a response that does not match the expected type.
    #[error("unexpected response shape: {0}")]
    UnexpectedResponse(String),
}
