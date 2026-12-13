//! The authenticated client aggregate and its builder.

use std::sync::Arc;

use op_sdk_rust_bridge::{Auth as BridgeAuth, Bridge, BridgeConfig};
use op_sdk_rust_shared::{Error, Result};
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
    pub async fn build(self) -> Result<Client> {
        let auth = self.auth.ok_or_else(|| Error::Python {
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
pub(crate) async fn invoke(bridge: &Bridge, operation: &str, parameters: Value) -> Result<Value> {
    let result = bridge
        .invoke(op_sdk_rust_bridge::Operation::new(operation, parameters))
        .await?;
    parse_result(result)
}

/// Shared helper for client-independent operations.
pub(crate) async fn invoke_stateless(
    bridge: &Bridge,
    operation: &str,
    parameters: Value,
) -> Result<Value> {
    let result = bridge
        .invoke(op_sdk_rust_bridge::Operation::stateless(
            operation, parameters,
        ))
        .await?;
    parse_result(result)
}

fn parse_result(result: op_sdk_rust_bridge::OperationResult) -> Result<Value> {
    // Void operations (delete, archive, validate) return an empty string from the core;
    // Python's sub-clients discard it without parsing. Mirror that: an empty response is
    // `null`.
    if result.json.trim().is_empty() {
        return Ok(Value::Null);
    }
    serde_json::from_str(&result.json).map_err(Error::Json)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn result(json: &str) -> op_sdk_rust_bridge::OperationResult {
        op_sdk_rust_bridge::OperationResult {
            json: json.to_string(),
        }
    }

    #[test]
    fn empty_response_is_null() {
        assert_eq!(parse_result(result("")).ok(), Some(Value::Null));
        assert_eq!(parse_result(result("   \n")).ok(), Some(Value::Null));
    }

    #[test]
    fn valid_json_is_parsed() {
        let value = parse_result(result(r#"{"title":"x"}"#)).expect("parse");
        assert_eq!(value["title"], "x");
    }

    #[test]
    fn malformed_json_is_an_error() {
        assert!(matches!(parse_result(result("{")), Err(Error::Json(_))));
    }

    #[test]
    fn builder_without_auth_fails_before_starting_python() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("runtime");
        let err = runtime
            .block_on(Client::builder().build())
            .err()
            .expect("missing auth must fail");
        assert!(matches!(err, Error::Python { .. }));
    }

    #[test]
    fn auth_variants_are_distinct() {
        let token = Auth::ServiceAccount("ops_x".into());
        let desktop = Auth::Desktop("account".into());
        assert!(matches!(token, Auth::ServiceAccount(_)));
        assert!(matches!(desktop, Auth::Desktop(_)));
    }
}
