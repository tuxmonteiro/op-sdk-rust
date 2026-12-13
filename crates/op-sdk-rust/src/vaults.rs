//! Vaults API: lifecycle and group permission management.

use std::sync::Arc;

use op_sdk_rust_bridge::Bridge;
use op_sdk_rust_shared::types::{
    GroupAccess, Vault, VaultCreateParams, VaultGetParams, VaultListParams, VaultOverview,
    VaultUpdateParams,
};
use op_sdk_rust_shared::{Error, Result};
use serde_json::json;

/// Vaults operations (`client.vaults`).
#[derive(Clone)]
pub struct Vaults {
    bridge: Arc<Bridge>,
}

impl Vaults {
    pub(crate) fn new(bridge: Arc<Bridge>) -> Self {
        Self { bridge }
    }

    /// Create a user vault.
    ///
    /// # Errors
    ///
    /// Returns an error when the vault is rejected.
    pub async fn create(&self, params: &VaultCreateParams) -> Result<Vault> {
        let params = serde_json::to_value(params).map_err(Error::Json)?;
        let value =
            crate::invoke(&self.bridge, "VaultsCreate", json!({ "params": params })).await?;
        serde_json::from_value(value).map_err(Error::Json)
    }

    /// List vaults, optionally filtered.
    ///
    /// # Errors
    ///
    /// Returns an error when the account cannot be read.
    pub async fn list(&self, params: Option<&VaultListParams>) -> Result<Vec<VaultOverview>> {
        let params = match params {
            Some(params) => serde_json::to_value(params).map_err(Error::Json)?,
            None => serde_json::Value::Null,
        };
        let value = crate::invoke(&self.bridge, "VaultsList", json!({ "params": params })).await?;
        serde_json::from_value(value).map_err(Error::Json)
    }

    /// Get a vault's overview row.
    ///
    /// # Errors
    ///
    /// Returns an error when the vault cannot be read.
    pub async fn get_overview(&self, vault_id: &str) -> Result<VaultOverview> {
        let value = crate::invoke(
            &self.bridge,
            "VaultsGetOverview",
            json!({ "vault_id": vault_id }),
        )
        .await?;
        serde_json::from_value(value).map_err(Error::Json)
    }

    /// Get a vault with the requested detail.
    ///
    /// # Errors
    ///
    /// Returns an error when the vault cannot be read.
    pub async fn get(&self, vault_id: &str, params: &VaultGetParams) -> Result<Vault> {
        let params = serde_json::to_value(params).map_err(Error::Json)?;
        let value = crate::invoke(
            &self.bridge,
            "VaultsGet",
            json!({ "vault_id": vault_id, "vault_params": params }),
        )
        .await?;
        serde_json::from_value(value).map_err(Error::Json)
    }

    /// Update a vault's metadata.
    ///
    /// # Errors
    ///
    /// Returns an error when the update is rejected.
    pub async fn update(&self, vault_id: &str, params: &VaultUpdateParams) -> Result<Vault> {
        let params = serde_json::to_value(params).map_err(Error::Json)?;
        let value = crate::invoke(
            &self.bridge,
            "VaultsUpdate",
            json!({ "vault_id": vault_id, "params": params }),
        )
        .await?;
        serde_json::from_value(value).map_err(Error::Json)
    }

    /// Delete a vault.
    ///
    /// # Errors
    ///
    /// Returns an error when the vault cannot be deleted.
    pub async fn delete(&self, vault_id: &str) -> Result<()> {
        crate::invoke(
            &self.bridge,
            "VaultsDelete",
            json!({ "vault_id": vault_id }),
        )
        .await?;
        Ok(())
    }

    /// Grant group permissions on a vault.
    ///
    /// # Errors
    ///
    /// Returns an error when the grant is rejected.
    pub async fn grant_group_permissions(
        &self,
        vault_id: &str,
        group_permissions_list: &[GroupAccess],
    ) -> Result<()> {
        let list = serde_json::to_value(group_permissions_list).map_err(Error::Json)?;
        crate::invoke(
            &self.bridge,
            "VaultsGrantGroupPermissions",
            json!({ "vault_id": vault_id, "group_permissions_list": list }),
        )
        .await?;
        Ok(())
    }

    /// Update existing group permissions on a vault.
    ///
    /// The vault is identified by the `group_permissions_list` entries; this matches
    /// the Python SDK's `update_group_permissions(group_permissions_list)`.
    ///
    /// # Errors
    ///
    /// Returns an error when the update is rejected.
    pub async fn update_group_permissions(
        &self,
        group_permissions_list: &[GroupAccess],
    ) -> Result<()> {
        let list = serde_json::to_value(group_permissions_list).map_err(Error::Json)?;
        crate::invoke(
            &self.bridge,
            "VaultsUpdateGroupPermissions",
            json!({ "group_permissions_list": list }),
        )
        .await?;
        Ok(())
    }

    /// Revoke a group's access to a vault.
    ///
    /// # Errors
    ///
    /// Returns an error when the revoke is rejected.
    pub async fn revoke_group_permissions(&self, vault_id: &str, group_id: &str) -> Result<()> {
        crate::invoke(
            &self.bridge,
            "VaultsRevokeGroupPermissions",
            json!({ "vault_id": vault_id, "group_id": group_id }),
        )
        .await?;
        Ok(())
    }
}
