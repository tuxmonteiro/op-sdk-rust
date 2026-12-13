//! Wire encoding for binary content.
//!
//! The SDK core encodes `bytes` as a JSON array of unsigned 8-bit integers
//! (see `serialize_binary_data` in the vendored Python SDK's `types.py`).

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// Opaque binary payload that transits the FFI as a JSON array of bytes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Bytes(pub Vec<u8>);

impl Bytes {
    /// Borrow the underlying bytes.
    #[must_use]
    pub fn as_slice(&self) -> &[u8] {
        &self.0
    }

    /// Consume into the underlying vector.
    #[must_use]
    pub fn into_vec(self) -> Vec<u8> {
        self.0
    }
}

impl From<Vec<u8>> for Bytes {
    fn from(value: Vec<u8>) -> Self {
        Self(value)
    }
}

impl From<&[u8]> for Bytes {
    fn from(value: &[u8]) -> Self {
        Self(value.to_vec())
    }
}

impl Serialize for Bytes {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_bytes(&self.0)
    }
}

impl<'de> Deserialize<'de> for Bytes {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw: Vec<u8> = Vec::deserialize(deserializer)?;
        Ok(Self(raw))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serializes_as_integer_array() {
        let bytes = Bytes::from(&[1u8, 2, 3][..]);
        let json = serde_json::to_string(&bytes).unwrap();
        assert_eq!(json, "[1,2,3]");
    }

    #[test]
    fn round_trips_through_json() {
        let original = Bytes(vec![0, 127, 255]);
        let json = serde_json::to_string(&original).unwrap();
        let decoded: Bytes = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded, original);
    }

    #[test]
    fn empty_payload_round_trips() {
        let decoded: Bytes = serde_json::from_str("[]").unwrap();
        assert!(decoded.as_slice().is_empty());
        assert_eq!(serde_json::to_string(&decoded).unwrap(), "[]");
    }

    #[test]
    fn rejects_out_of_range_byte() {
        let result = serde_json::from_str::<Bytes>("[256]");
        assert!(result.is_err());
    }

    #[test]
    fn into_vec_returns_owned_data() {
        let bytes = Bytes::from(vec![9u8, 8]);
        assert_eq!(bytes.into_vec(), vec![9, 8]);
    }

    #[test]
    fn default_is_empty() {
        assert!(Bytes::default().as_slice().is_empty());
    }
}
