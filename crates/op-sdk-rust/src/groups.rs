//! Groups API.

use std::sync::Arc;

use op_shared::types::{Group, GroupGetParams};
use python_bridge::{Bridge, BridgeError};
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
    pub async fn get(&self, group_id: &str, params: &GroupGetParams) -> Result<Group, BridgeError> {
        let params = serde_json::to_value(params).map_err(BridgeError::Json)?;
        let value = crate::invoke(
            &self.bridge,
            "GroupsGet",
            json!({ "group_id": group_id, "group_params": params }),
        )
        .await?;
        serde_json::from_value(value).map_err(BridgeError::Json)
    }
}
