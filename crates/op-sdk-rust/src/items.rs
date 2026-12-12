//! Items API: CRUD, batch operations, file fields and sharing.

use std::sync::Arc;

use op_shared::bytes::Bytes;
use op_shared::types::{
    DocumentCreateParams, FileAttributes, FileCreateParams, Item, ItemCreateParams, ItemListFilter,
    ItemOverview, ItemShareAccountPolicy, ItemShareParams, ItemsDeleteAllResponse,
    ItemsGetAllResponse, ItemsUpdateAllResponse, ValidRecipient,
};
use python_bridge::{Bridge, BridgeError};
use serde_json::json;

/// Items operations (`client.items`).
#[derive(Clone)]
pub struct Items {
    pub(crate) bridge: Arc<Bridge>,
}

impl Items {
    pub(crate) fn new(bridge: Arc<Bridge>) -> Self {
        Self { bridge }
    }

    /// Create a new item.
    ///
    /// # Errors
    ///
    /// Returns an error when the core rejects the item.
    pub async fn create(&self, params: &ItemCreateParams) -> Result<Item, BridgeError> {
        let params = serde_json::to_value(params).map_err(BridgeError::Json)?;
        let value = crate::invoke(&self.bridge, "ItemsCreate", json!({ "params": params })).await?;
        serde_json::from_value(value).map_err(BridgeError::Json)
    }

    /// Create items in batch within a single vault.
    ///
    /// # Errors
    ///
    /// Returns an error when the core rejects the request.
    pub async fn create_all(
        &self,
        vault_id: &str,
        params: &[ItemCreateParams],
    ) -> Result<ItemsUpdateAllResponse, BridgeError> {
        let params = serde_json::to_value(params).map_err(BridgeError::Json)?;
        let value = crate::invoke(
            &self.bridge,
            "ItemsCreateAll",
            json!({ "vault_id": vault_id, "params": params }),
        )
        .await?;
        serde_json::from_value(value).map_err(BridgeError::Json)
    }

    /// Get an item by vault and item ID.
    ///
    /// # Errors
    ///
    /// Returns an error when the item does not exist or cannot be read.
    pub async fn get(&self, vault_id: &str, item_id: &str) -> Result<Item, BridgeError> {
        let value = crate::invoke(
            &self.bridge,
            "ItemsGet",
            json!({ "vault_id": vault_id, "item_id": item_id }),
        )
        .await?;
        serde_json::from_value(value).map_err(BridgeError::Json)
    }

    /// Get several items by ID.
    ///
    /// # Errors
    ///
    /// Returns an error when the core rejects the request.
    pub async fn get_all(
        &self,
        vault_id: &str,
        item_ids: &[String],
    ) -> Result<ItemsGetAllResponse, BridgeError> {
        let value = crate::invoke(
            &self.bridge,
            "ItemsGetAll",
            json!({ "vault_id": vault_id, "item_ids": item_ids }),
        )
        .await?;
        serde_json::from_value(value).map_err(BridgeError::Json)
    }

    /// Update an existing item.
    ///
    /// # Errors
    ///
    /// Returns an error when the update is rejected (e.g. version conflict).
    pub async fn put(&self, item: &Item) -> Result<Item, BridgeError> {
        let item = serde_json::to_value(item).map_err(BridgeError::Json)?;
        let value = crate::invoke(&self.bridge, "ItemsPut", json!({ "item": item })).await?;
        serde_json::from_value(value).map_err(BridgeError::Json)
    }

    /// Delete an item.
    ///
    /// # Errors
    ///
    /// Returns an error when the item cannot be deleted.
    pub async fn delete(&self, vault_id: &str, item_id: &str) -> Result<(), BridgeError> {
        crate::invoke(
            &self.bridge,
            "ItemsDelete",
            json!({ "vault_id": vault_id, "item_id": item_id }),
        )
        .await?;
        Ok(())
    }

    /// Delete items in batch.
    ///
    /// # Errors
    ///
    /// Returns an error when the core rejects the request.
    pub async fn delete_all(
        &self,
        vault_id: &str,
        item_ids: &[String],
    ) -> Result<ItemsDeleteAllResponse, BridgeError> {
        let value = crate::invoke(
            &self.bridge,
            "ItemsDeleteAll",
            json!({ "vault_id": vault_id, "item_ids": item_ids }),
        )
        .await?;
        serde_json::from_value(value).map_err(BridgeError::Json)
    }

    /// Archive an item.
    ///
    /// # Errors
    ///
    /// Returns an error when the item cannot be archived.
    pub async fn archive(&self, vault_id: &str, item_id: &str) -> Result<(), BridgeError> {
        crate::invoke(
            &self.bridge,
            "ItemsArchive",
            json!({ "vault_id": vault_id, "item_id": item_id }),
        )
        .await?;
        Ok(())
    }

    /// List item overviews, optionally filtered.
    ///
    /// # Errors
    ///
    /// Returns an error when the vault cannot be read.
    pub async fn list(
        &self,
        vault_id: &str,
        filters: &[ItemListFilter],
    ) -> Result<Vec<ItemOverview>, BridgeError> {
        let filters = serde_json::to_value(filters).map_err(BridgeError::Json)?;
        let value = crate::invoke(
            &self.bridge,
            "ItemsList",
            json!({ "vault_id": vault_id, "filters": filters }),
        )
        .await?;
        serde_json::from_value(value).map_err(BridgeError::Json)
    }

    /// File operations on items (`client.items.files`).
    #[must_use]
    pub fn files(&self) -> ItemsFiles<'_> {
        ItemsFiles {
            bridge: &self.bridge,
        }
    }

    /// Share operations on items (`client.items.shares`).
    #[must_use]
    pub fn shares(&self) -> ItemsShares<'_> {
        ItemsShares {
            bridge: &self.bridge,
        }
    }
}

/// File-field operations on items.
pub struct ItemsFiles<'a> {
    bridge: &'a Arc<Bridge>,
}

impl ItemsFiles<'_> {
    /// Attach a file to an item.
    ///
    /// # Errors
    ///
    /// Returns an error when the attachment is rejected or too large.
    pub async fn attach(
        &self,
        item: &Item,
        file_params: &FileCreateParams,
    ) -> Result<Item, BridgeError> {
        let item = serde_json::to_value(item).map_err(BridgeError::Json)?;
        let file_params = serde_json::to_value(file_params).map_err(BridgeError::Json)?;
        let value = crate::invoke(
            self.bridge,
            "ItemsFilesAttach",
            json!({ "item": item, "file_params": file_params }),
        )
        .await?;
        serde_json::from_value(value).map_err(BridgeError::Json)
    }

    /// Read a file field's content from an item.
    ///
    /// # Errors
    ///
    /// Returns an error when the file cannot be read.
    pub async fn read(
        &self,
        vault_id: &str,
        item_id: &str,
        attr: &FileAttributes,
    ) -> Result<Bytes, BridgeError> {
        let attr = serde_json::to_value(attr).map_err(BridgeError::Json)?;
        let value = crate::invoke(
            self.bridge,
            "ItemsFilesRead",
            json!({ "vault_id": vault_id, "item_id": item_id, "attr": attr }),
        )
        .await?;
        serde_json::from_value(value).map_err(BridgeError::Json)
    }

    /// Delete a file field from an item.
    ///
    /// # Errors
    ///
    /// Returns an error when the field cannot be removed.
    pub async fn delete(
        &self,
        item: &Item,
        section_id: &str,
        field_id: &str,
    ) -> Result<Item, BridgeError> {
        let item = serde_json::to_value(item).map_err(BridgeError::Json)?;
        let value = crate::invoke(
            self.bridge,
            "ItemsFilesDelete",
            json!({ "item": item, "section_id": section_id, "field_id": field_id }),
        )
        .await?;
        serde_json::from_value(value).map_err(BridgeError::Json)
    }

    /// Replace an item's Document-type payload.
    ///
    /// # Errors
    ///
    /// Returns an error when the document is rejected.
    pub async fn replace_document(
        &self,
        item: &Item,
        doc_params: &DocumentCreateParams,
    ) -> Result<Item, BridgeError> {
        let item = serde_json::to_value(item).map_err(BridgeError::Json)?;
        let doc_params = serde_json::to_value(doc_params).map_err(BridgeError::Json)?;
        let value = crate::invoke(
            self.bridge,
            "ItemsFilesReplaceDocument",
            json!({ "item": item, "doc_params": doc_params }),
        )
        .await?;
        serde_json::from_value(value).map_err(BridgeError::Json)
    }
}

/// Sharing operations on items.
pub struct ItemsShares<'a> {
    bridge: &'a Arc<Bridge>,
}

impl ItemsShares<'_> {
    /// Fetch the account's sharing policy for an item.
    ///
    /// # Errors
    ///
    /// Returns an error when the item cannot be read.
    pub async fn get_account_policy(
        &self,
        vault_id: &str,
        item_id: &str,
    ) -> Result<ItemShareAccountPolicy, BridgeError> {
        let value = crate::invoke(
            self.bridge,
            "ItemsSharesGetAccountPolicy",
            json!({ "vault_id": vault_id, "item_id": item_id }),
        )
        .await?;
        serde_json::from_value(value).map_err(BridgeError::Json)
    }

    /// Validate share recipients against a policy.
    ///
    /// # Errors
    ///
    /// Returns an error when the core rejects the request.
    pub async fn validate_recipients(
        &self,
        policy: &ItemShareAccountPolicy,
        recipients: &[ValidRecipient],
    ) -> Result<serde_json::Value, BridgeError> {
        let policy = serde_json::to_value(policy).map_err(BridgeError::Json)?;
        let recipients = serde_json::to_value(recipients).map_err(BridgeError::Json)?;
        crate::invoke(
            self.bridge,
            "ItemsSharesValidateRecipients",
            json!({ "policy": policy, "recipients": recipients }),
        )
        .await
    }

    /// Create a share link for an item.
    ///
    /// # Errors
    ///
    /// Returns an error when the policy rejects the share.
    pub async fn create(
        &self,
        item: &Item,
        policy: &ItemShareAccountPolicy,
        params: &ItemShareParams,
    ) -> Result<serde_json::Value, BridgeError> {
        let item = serde_json::to_value(item).map_err(BridgeError::Json)?;
        let policy = serde_json::to_value(policy).map_err(BridgeError::Json)?;
        let params = serde_json::to_value(params).map_err(BridgeError::Json)?;
        crate::invoke(
            self.bridge,
            "ItemsSharesCreate",
            json!({ "item": item, "policy": policy, "params": params }),
        )
        .await
    }
}
