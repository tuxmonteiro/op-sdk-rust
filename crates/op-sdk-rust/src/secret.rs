//! Secrets API: resolve secret references and generate passwords.

use std::sync::Arc;

use op_shared::types::{GeneratePasswordResponse, PasswordRecipe, ResolveAllResponse};
use python_bridge::{Bridge, BridgeError};
use serde_json::json;

/// Secrets operations (`client.secrets` in the Python SDK).
#[derive(Clone)]
pub struct Secrets {
    bridge: Arc<Bridge>,
}

impl Secrets {
    pub(crate) fn new(bridge: Arc<Bridge>) -> Self {
        Self { bridge }
    }

    /// Resolve a single secret reference (`op://vault/item/field`).
    ///
    /// # Errors
    ///
    /// Returns an error when the reference cannot be resolved or the core raises.
    pub async fn resolve(&self, secret_reference: &str) -> Result<String, BridgeError> {
        let value = crate::invoke(
            &self.bridge,
            "SecretsResolve",
            json!({ "secret_reference": secret_reference }),
        )
        .await?;
        serde_json::from_value(value).map_err(BridgeError::Json)
    }

    /// Resolve several secret references in one call.
    ///
    /// # Errors
    ///
    /// Returns an error when the core raises; per-reference failures are reported
    /// inside [`ResolveAllResponse`].
    pub async fn resolve_all(
        &self,
        secret_references: &[String],
    ) -> Result<ResolveAllResponse, BridgeError> {
        let value = crate::invoke(
            &self.bridge,
            "SecretsResolveAll",
            json!({ "secret_references": secret_references }),
        )
        .await?;
        serde_json::from_value(value).map_err(BridgeError::Json)
    }

    /// Validate a secret reference without contacting the server.
    ///
    /// # Errors
    ///
    /// Returns an error when the reference is syntactically invalid.
    pub async fn validate_secret_reference(
        &self,
        secret_reference: &str,
    ) -> Result<(), BridgeError> {
        crate::invoke_stateless(
            &self.bridge,
            "ValidateSecretReference",
            json!({ "secret_reference": secret_reference }),
        )
        .await?;
        Ok(())
    }

    /// Generate a password from a recipe.
    ///
    /// # Errors
    ///
    /// Returns an error when the recipe is rejected by the core.
    pub async fn generate_password(
        &self,
        recipe: &PasswordRecipe,
    ) -> Result<GeneratePasswordResponse, BridgeError> {
        let recipe = serde_json::to_value(recipe).map_err(BridgeError::Json)?;
        let value = crate::invoke_stateless(
            &self.bridge,
            "GeneratePassword",
            json!({ "recipe": recipe }),
        )
        .await?;
        serde_json::from_value(value).map_err(BridgeError::Json)
    }
}
