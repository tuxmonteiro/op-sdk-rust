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
