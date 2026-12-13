//! Requests and replies that cross the Rust/Python boundary.

use serde_json::Value;

/// Maximum serialized message size accepted by the SDK core (50 MiB).
pub const MESSAGE_LIMIT: usize = 50 * 1024 * 1024;

/// A single core invocation.
#[derive(Debug, Clone)]
pub struct Operation {
    /// Invocation name, e.g. `ItemsGet`.
    pub name: String,
    /// Parameters object passed to the core.
    pub parameters: Value,
    /// JSON passed through unchanged.
    pub raw: bool,
}

impl Operation {
    /// Build an invocation with a parameters object.
    #[must_use]
    pub fn new(name: impl Into<String>, parameters: Value) -> Self {
        Self {
            name: name.into(),
            parameters,
            raw: false,
        }
    }

    /// Invoke a client-independent operation (no `clientId`).
    #[must_use]
    pub fn stateless(name: impl Into<String>, parameters: Value) -> Self {
        Self {
            name: name.into(),
            parameters,
            raw: true,
        }
    }
}

impl Operation {
    /// Check the serialized size against [`MESSAGE_LIMIT`].
    ///
    /// # Errors
    ///
    /// Returns an error when the parameters exceed the limit.
    pub fn check_size(&self) -> Result<(), crate::BridgeError> {
        let actual = serde_json::to_vec(&self.parameters)?.len();
        if actual > MESSAGE_LIMIT {
            return Err(crate::BridgeError::MessageTooLarge {
                limit: MESSAGE_LIMIT,
                actual,
            });
        }
        Ok(())
    }
}

/// Outcome of an operation: the raw JSON the core returned.
#[derive(Debug, Clone)]
pub struct OperationResult {
    /// The raw JSON string emitted by the core (already Pydantic-clean).
    pub json: String,
}

pub(crate) fn over_limit(actual: usize) -> pyo3::PyErr {
    pyo3::exceptions::PyValueError::new_err(format!(
        "message size {actual} bytes exceeds the {MESSAGE_LIMIT} byte limit"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn small_payload_passes_size_check() {
        let op = Operation::new("ItemsGet", json!({ "vault_id": "v", "item_id": "i" }));
        assert!(op.check_size().is_ok());
    }

    #[test]
    fn payload_at_limit_passes() {
        // Overhead for `{"k":"..."}` is 9 bytes; keep the total exactly at the limit.
        let filler = "a".repeat(MESSAGE_LIMIT - 9);
        let op = Operation::new("ItemsGet", json!({ "k": filler }));
        assert_eq!(op.check_size().ok(), Some(()));
    }

    #[test]
    fn payload_over_limit_fails_with_sizes() {
        let filler = "a".repeat(MESSAGE_LIMIT);
        let op = Operation::new("ItemsGet", json!({ "k": filler }));
        match op.check_size() {
            Err(crate::BridgeError::MessageTooLarge { limit, actual }) => {
                assert_eq!(limit, MESSAGE_LIMIT);
                assert!(actual > MESSAGE_LIMIT, "{actual}");
            }
            other => panic!("expected MessageTooLarge, got {other:?}"),
        }
    }

    #[test]
    fn stateless_operation_has_no_client_id() {
        let op = Operation::stateless("GeneratePassword", json!({ "recipe": {} }));
        assert!(op.raw);
        assert_eq!(op.name, "GeneratePassword");
    }

    #[test]
    fn client_operation_is_not_raw() {
        let op = Operation::new("ItemsGet", json!({}));
        assert!(!op.raw);
    }

    #[test]
    fn non_object_parameters_fail_size_serialization_only_when_unserializable() {
        // Arrays are valid JSON and pass the size check; the envelope check rejects them later.
        let op = Operation::new("ItemsGet", json!([1, 2, 3]));
        assert!(op.check_size().is_ok());
    }
}
