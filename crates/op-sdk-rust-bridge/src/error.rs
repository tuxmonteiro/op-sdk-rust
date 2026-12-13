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

    /// The host architecture has no bundled native SDK library.
    #[error(
        "unsupported architecture: {0}; the SDK ships native libraries for x86_64 and aarch64"
    )]
    UnsupportedPlatform(String),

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

impl From<BridgeError> for op_sdk_rust_shared::Error {
    fn from(err: BridgeError) -> Self {
        match err {
            BridgeError::Sdk { kind, message } => match kind.as_str() {
                "DesktopSessionExpired" | "DesktopSessionExpiredException" => {
                    op_sdk_rust_shared::Error::DesktopSessionExpired { message }
                }
                "RateLimitExceeded" | "RateLimitExceededException" => {
                    op_sdk_rust_shared::Error::RateLimitExceeded { message }
                }
                "AuthExpired" | "AuthExpiredException" => {
                    op_sdk_rust_shared::Error::AuthExpired { message }
                }
                _ => op_sdk_rust_shared::Error::Sdk { message },
            },
            BridgeError::MessageTooLarge { limit, actual } => {
                op_sdk_rust_shared::Error::MessageTooLarge { limit, actual }
            }
            BridgeError::UnsupportedPlatform(machine) => {
                op_sdk_rust_shared::Error::UnsupportedPlatform(machine)
            }
            BridgeError::Json(err) => op_sdk_rust_shared::Error::Json(err),
            other => op_sdk_rust_shared::Error::Python {
                message: other.to_string(),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn classify(kind: &str) -> op_sdk_rust_shared::Error {
        op_sdk_rust_shared::Error::from(BridgeError::Sdk {
            kind: kind.into(),
            message: "boom".into(),
        })
    }

    #[test]
    fn maps_desktop_session_expired_both_spellings() {
        assert!(matches!(
            classify("DesktopSessionExpired"),
            op_sdk_rust_shared::Error::DesktopSessionExpired { .. }
        ));
        assert!(matches!(
            classify("DesktopSessionExpiredException"),
            op_sdk_rust_shared::Error::DesktopSessionExpired { .. }
        ));
    }

    #[test]
    fn maps_rate_limit_both_spellings() {
        assert!(matches!(
            classify("RateLimitExceeded"),
            op_sdk_rust_shared::Error::RateLimitExceeded { .. }
        ));
        assert!(matches!(
            classify("RateLimitExceededException"),
            op_sdk_rust_shared::Error::RateLimitExceeded { .. }
        ));
    }

    #[test]
    fn maps_auth_expired_both_spellings() {
        assert!(matches!(
            classify("AuthExpired"),
            op_sdk_rust_shared::Error::AuthExpired { .. }
        ));
        assert!(matches!(
            classify("AuthExpiredException"),
            op_sdk_rust_shared::Error::AuthExpired { .. }
        ));
    }

    #[test]
    fn unknown_kind_becomes_generic_sdk_error() {
        match classify("ValueError") {
            op_sdk_rust_shared::Error::Sdk { message } => assert_eq!(message, "boom"),
            other => panic!("unexpected: {other:?}"),
        }
    }

    #[test]
    fn message_too_large_is_preserved() {
        let err = op_sdk_rust_shared::Error::from(BridgeError::MessageTooLarge {
            limit: 10,
            actual: 20,
        });
        assert!(matches!(
            err,
            op_sdk_rust_shared::Error::MessageTooLarge {
                limit: 10,
                actual: 20
            }
        ));
    }

    #[test]
    fn unsupported_platform_is_preserved() {
        let err =
            op_sdk_rust_shared::Error::from(BridgeError::UnsupportedPlatform("riscv64".into()));
        match err {
            op_sdk_rust_shared::Error::UnsupportedPlatform(machine) => {
                assert_eq!(machine, "riscv64")
            }
            other => panic!("unexpected: {other:?}"),
        }
    }

    #[test]
    fn json_errors_pass_through() {
        let json_err = serde_json::from_str::<u8>("nope").unwrap_err();
        let err = op_sdk_rust_shared::Error::from(BridgeError::Json(json_err));
        assert!(matches!(err, op_sdk_rust_shared::Error::Json(_)));
    }

    #[test]
    fn runtime_failures_become_python_errors() {
        let err = op_sdk_rust_shared::Error::from(BridgeError::ThreadGone);
        match err {
            op_sdk_rust_shared::Error::Python { message } => {
                assert!(message.contains("no longer running"), "{message}");
            }
            other => panic!("unexpected: {other:?}"),
        }
    }
}
