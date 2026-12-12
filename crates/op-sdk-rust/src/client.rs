//! The authenticated client aggregate and its builder.

use std::sync::Arc;

use python_bridge::{Auth as BridgeAuth, Bridge, BridgeConfig, BridgeError};
use serde_json::Value;

use crate::environments::Environments;
use crate::groups::Groups;
use crate::items::Items;
use crate::secret::Secrets;
use crate::vaults::Vaults;

/// Authentication accepted by [`ClientBuilder::auth`].
#[derive(Debug, Clone)]
pub enum Auth {
    /// 1Password service account token (`ops_...`).
    ServiceAccount(String),
    /// Desktop app account name; authenticates through the running 1Password app.
    Desktop(String),
}

/// Builder for [`Client`].
pub struct ClientBuilder {
    auth: Option<Auth>,
    integration_name: String,
    integration_version: String,
    bridge_config: BridgeConfig,
}

impl ClientBuilder {
    /// Set the authentication method.
    #[must_use]
    pub fn auth(mut self, auth: Auth) -> Self {
        self.auth = Some(auth);
        self
    }

    /// Developer identifiers reported to 1Password.
    #[must_use]
    pub fn integration(mut self, name: impl Into<String>, version: impl Into<String>) -> Self {
        self.integration_name = name.into();
        self.integration_version = version.into();
        self
    }

    /// Point at a specific SDK `src` directory containing `onepassword/`.
    #[must_use]
    pub fn sdk_src(mut self, path: impl Into<std::path::PathBuf>) -> Self {
        self.bridge_config = self.bridge_config.clone().with_python_path(path);
        self
    }

    /// Authenticate and return a ready [`Client`].
    ///
    /// # Errors
    ///
    /// Returns an error when authentication is missing, the interpreter fails to
    /// start, or the core rejects the credentials.
    pub async fn build(self) -> Result<Client, BridgeError> {
        let auth = self.auth.ok_or_else(|| BridgeError::Python {
            message: "no authentication method set; call ClientBuilder::auth".into(),
        })?;
        let bridge = Arc::new(Bridge::new(self.bridge_config)?);
        let bridge_auth = match &auth {
            Auth::ServiceAccount(token) => BridgeAuth::ServiceAccount(token.clone()),
            Auth::Desktop(account) => BridgeAuth::Desktop(account.clone()),
        };
        bridge
            .authenticate(bridge_auth, self.integration_name, self.integration_version)
            .await?;
        Ok(Client {
            secrets: Secrets::new(Arc::clone(&bridge)),
            items: Items::new(Arc::clone(&bridge)),
            vaults: Vaults::new(Arc::clone(&bridge)),
            environments: Environments::new(Arc::clone(&bridge)),
            groups: Groups::new(Arc::clone(&bridge)),
            bridge,
        })
    }
}

/// An authenticated 1Password client. Sub-clients are exposed as accessors.
pub struct Client {
    #[allow(dead_code)]
    bridge: Arc<Bridge>,
    secrets: Secrets,
    items: Items,
    vaults: Vaults,
    environments: Environments,
    groups: Groups,
}

impl Client {
    /// Start building a client.
    #[must_use]
    pub fn builder() -> ClientBuilder {
        ClientBuilder {
            auth: None,
            integration_name: crate::DEFAULT_INTEGRATION_NAME.to_string(),
            integration_version: crate::DEFAULT_INTEGRATION_VERSION.to_string(),
            bridge_config: BridgeConfig::default(),
        }
    }

    /// Secrets API.
    #[must_use]
    pub fn secrets(&self) -> &Secrets {
        &self.secrets
    }

    /// Items API.
    #[must_use]
    pub fn items(&self) -> &Items {
        &self.items
    }

    /// Vaults API.
    #[must_use]
    pub fn vaults(&self) -> &Vaults {
        &self.vaults
    }

    /// Environments API.
    #[must_use]
    pub fn environments(&self) -> &Environments {
        &self.environments
    }

    /// Groups API.
    #[must_use]
    pub fn groups(&self) -> &Groups {
        &self.groups
    }
}

/// Shared invocation helper used by every sub-client.
pub(crate) async fn invoke(
    bridge: &Bridge,
    operation: &str,
    parameters: Value,
) -> Result<Value, BridgeError> {
    let result = bridge
        .invoke(python_bridge::Operation::new(operation, parameters))
        .await?;
    parse_result(result)
}

/// Shared helper for client-independent operations.
pub(crate) async fn invoke_stateless(
    bridge: &Bridge,
    operation: &str,
    parameters: Value,
) -> Result<Value, BridgeError> {
    let result = bridge
        .invoke(python_bridge::Operation::stateless(operation, parameters))
        .await?;
    parse_result(result)
}

fn parse_result(result: python_bridge::OperationResult) -> Result<Value, BridgeError> {
    serde_json::from_str(&result.json).map_err(BridgeError::Json)
}
