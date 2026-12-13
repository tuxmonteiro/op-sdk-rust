//! Secrets API: resolve secret references and generate passwords.

use std::sync::Arc;

use async_trait::async_trait;
use op_sdk_rust_bridge::Bridge;
use op_sdk_rust_shared::types::{GeneratePasswordResponse, PasswordRecipe, ResolveAllResponse};
use op_sdk_rust_shared::{Error, Result};
use serde_json::json;

use crate::cached::SecretProvider;

/// The live API implements the provider trait so [`crate::CachedSecrets`] can wrap it.
#[async_trait]
impl SecretProvider for Secrets {
    async fn get_secret(&self, reference: &str) -> Result<String> {
        self.resolve(reference).await
    }
}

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
    pub async fn resolve(&self, secret_reference: &str) -> Result<String> {
        let value = crate::invoke(
            &self.bridge,
            "SecretsResolve",
            json!({ "secret_reference": secret_reference }),
        )
        .await?;
        serde_json::from_value(value).map_err(Error::Json)
    }

    /// Resolve several secret references in one call.
    ///
    /// # Errors
    ///
    /// Returns an error when the core raises; per-reference failures are reported
    /// inside [`ResolveAllResponse`].
    pub async fn resolve_all(&self, secret_references: &[String]) -> Result<ResolveAllResponse> {
        let value = crate::invoke(
            &self.bridge,
            "SecretsResolveAll",
            json!({ "secret_references": secret_references }),
        )
        .await?;
        serde_json::from_value(value).map_err(Error::Json)
    }

    /// Validate a secret reference without contacting the server.
    ///
    /// # Errors
    ///
    /// Returns an error when the reference is syntactically invalid.
    pub async fn validate_secret_reference(&self, secret_reference: &str) -> Result<()> {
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
    ) -> Result<GeneratePasswordResponse> {
        let recipe = serde_json::to_value(recipe).map_err(Error::Json)?;
        let value = crate::invoke_stateless(
            &self.bridge,
            "GeneratePassword",
            json!({ "recipe": recipe }),
        )
        .await?;
        serde_json::from_value(value).map_err(Error::Json)
    }
}
