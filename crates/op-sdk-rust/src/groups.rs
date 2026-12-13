//! Groups API.

use std::sync::Arc;

use op_sdk_rust_bridge::Bridge;
use op_sdk_rust_shared::types::{Group, GroupGetParams};
use op_sdk_rust_shared::{Error, Result};
use serde_json::json;

/// Groups operations (`client.groups`).
#[derive(Clone)]
pub struct Groups {
    bridge: Arc<Bridge>,
}

impl Groups {
    pub(crate) fn new(bridge: Arc<Bridge>) -> Self {
        Self { bridge }
    }

    /// Get a group by ID.
    ///
    /// # Errors
    ///
    /// Returns an error when the group cannot be read.
    pub async fn get(&self, group_id: &str, params: &GroupGetParams) -> Result<Group> {
        let params = serde_json::to_value(params).map_err(Error::Json)?;
        let value = crate::invoke(
            &self.bridge,
            "GroupsGet",
            json!({ "group_id": group_id, "group_params": params }),
        )
        .await?;
        serde_json::from_value(value).map_err(Error::Json)
    }
}
