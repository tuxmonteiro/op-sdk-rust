//! Shared kernel: wire types, errors and JSON helpers for the 1Password Rust SDK.

pub mod bytes;
pub mod error;
pub mod timestamps;
pub mod types;

pub use error::{Error, Result};
pub use types::*;
