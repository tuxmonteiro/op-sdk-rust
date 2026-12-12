//! Environments API: environment lifecycle, variables and secrets.

use std::sync::Arc;

use op_shared::types::{
    CreateEnvironmentSecretInput, EditEnvironmentSecretInput, Environment, EnvironmentSecret,
    GetVariablesResponse,
};
use python_bridge::{Bridge, BridgeError};
use serde_json::json;

/// Environments operations (`client.environments`).
#[derive(Clone)]
pub struct Environments {
    bridge: Arc<Bridge>,
}

impl Environments {
    pub(crate) fn new(bridge: Arc<Bridge>) -> Self {
        Self { bridge }
    }

    /// List an environment's variables.
    ///
    /// # Errors
    ///
    /// Returns an error when the environment cannot be read.
    pub async fn get_variables(
        &self,
        environment_id: &str,
    ) -> Result<GetVariablesResponse, BridgeError> {
        let value = crate::invoke(
            &self.bridge,
            "EnvironmentsGetVariables",
            json!({ "environment_id": environment_id }),
        )
        .await?;
        serde_json::from_value(value).map_err(BridgeError::Json)
    }

    /// Create an environment.
    ///
    /// # Errors
    ///
    /// Returns an error when the name is invalid or rejected.
    pub async fn create(&self, environment_name: &str) -> Result<Environment, BridgeError> {
        let value = crate::invoke(
            &self.bridge,
            "EnvironmentsCreate",
            json!({ "environment_name": environment_name }),
        )
        .await?;
        serde_json::from_value(value).map_err(BridgeError::Json)
    }

    /// Get an environment by name or ID.
    ///
    /// # Errors
    ///
    /// Returns an error when the environment does not exist or the name is ambiguous.
    pub async fn get(&self, environment_name_id: &str) -> Result<Environment, BridgeError> {
        let value = crate::invoke(
            &self.bridge,
            "EnvironmentsGet",
            json!({ "environment_name_id": environment_name_id }),
        )
        .await?;
        serde_json::from_value(value).map_err(BridgeError::Json)
    }

    /// List all accessible environments.
    ///
    /// # Errors
    ///
    /// Returns an error when the account cannot be read.
    pub async fn list(&self) -> Result<Vec<Environment>, BridgeError> {
        let value = crate::invoke(&self.bridge, "EnvironmentsList", json!({})).await?;
        serde_json::from_value(value).map_err(BridgeError::Json)
    }

    /// Rename an environment.
    ///
    /// # Errors
    ///
    /// Returns an error when the environment cannot be updated.
    pub async fn edit(
        &self,
        environment_name_id: &str,
        name: &str,
    ) -> Result<Environment, BridgeError> {
        let value = crate::invoke(
            &self.bridge,
            "EnvironmentsEdit",
            json!({ "environment_name_id": environment_name_id, "name": name }),
        )
        .await?;
        serde_json::from_value(value).map_err(BridgeError::Json)
    }

    /// Delete an environment.
    ///
    /// # Errors
    ///
    /// Returns an error when the environment cannot be deleted.
    pub async fn delete(&self, environment_name_id: &str) -> Result<(), BridgeError> {
        crate::invoke(
            &self.bridge,
            "EnvironmentsDelete",
            json!({ "environment_name_id": environment_name_id }),
        )
        .await?;
        Ok(())
    }

    /// Read a secret from an environment, optionally revealing it.
    ///
    /// # Errors
    ///
    /// Returns an error when the secret cannot be read.
    pub async fn get_secret(
        &self,
        environment_name_id: &str,
        secret_name: &str,
        reveal: bool,
    ) -> Result<EnvironmentSecret, BridgeError> {
        let value = crate::invoke(
            &self.bridge,
            "EnvironmentsGetSecret",
            json!({
                "environment_name_id": environment_name_id,
                "secret_name": secret_name,
                "reveal": reveal,
            }),
        )
        .await?;
        serde_json::from_value(value).map_err(BridgeError::Json)
    }

    /// List an environment's secrets.
    ///
    /// # Errors
    ///
    /// Returns an error when the environment cannot be read.
    pub async fn list_secrets(
        &self,
        environment_name_id: &str,
        reveal: bool,
    ) -> Result<Vec<EnvironmentSecret>, BridgeError> {
        let value = crate::invoke(
            &self.bridge,
            "EnvironmentsListSecrets",
            json!({ "environment_name_id": environment_name_id, "reveal": reveal }),
        )
        .await?;
        serde_json::from_value(value).map_err(BridgeError::Json)
    }

    /// Create a secret in an environment.
    ///
    /// # Errors
    ///
    /// Returns an error when the secret name or value is rejected.
    pub async fn create_secret(
        &self,
        environment_name_id: &str,
        input: &CreateEnvironmentSecretInput,
    ) -> Result<EnvironmentSecret, BridgeError> {
        let input = serde_json::to_value(input).map_err(BridgeError::Json)?;
        let value = crate::invoke(
            &self.bridge,
            "EnvironmentsCreateSecret",
            json!({ "environment_name_id": environment_name_id, "input": input }),
        )
        .await?;
        serde_json::from_value(value).map_err(BridgeError::Json)
    }

    /// Edit a secret in an environment.
    ///
    /// # Errors
    ///
    /// Returns an error when the secret cannot be updated.
    pub async fn edit_secret(
        &self,
        environment_name_id: &str,
        secret_name: &str,
        input: &EditEnvironmentSecretInput,
    ) -> Result<EnvironmentSecret, BridgeError> {
        let input = serde_json::to_value(input).map_err(BridgeError::Json)?;
        let value = crate::invoke(
            &self.bridge,
            "EnvironmentsEditSecret",
            json!({
                "environment_name_id": environment_name_id,
                "secret_name": secret_name,
                "input": input,
            }),
        )
        .await?;
        serde_json::from_value(value).map_err(BridgeError::Json)
    }

    /// Delete a secret from an environment.
    ///
    /// # Errors
    ///
    /// Returns an error when the secret cannot be deleted.
    pub async fn delete_secret(
        &self,
        environment_name_id: &str,
        secret_name: &str,
    ) -> Result<(), BridgeError> {
        crate::invoke(
            &self.bridge,
            "EnvironmentsDeleteSecret",
            json!({ "environment_name_id": environment_name_id, "secret_name": secret_name }),
        )
        .await?;
        Ok(())
    }
}
