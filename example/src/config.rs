//! Application configuration loaded from 1Password Environments.
//!
//! Proves the intended pattern: an app declares the environment variables it needs,
//! loads them once at startup, and holds them in a typed struct. Nothing in the rest
//! of the app touches the 1Password client.

use std::collections::HashMap;

use anyhow::{anyhow, Context, Result};
use op_sdk_rust::types::EnvironmentVariable;

/// Settings read from one 1Password Environment.
#[derive(Debug, Clone)]
pub struct AppConfig {
    pub database_url: String,
    pub api_token: String,
    /// Every other variable in the environment, keyed by name.
    pub extra: HashMap<String, String>,
}

impl AppConfig {
    /// Report where the app would use each required secret, without revealing them.
    ///
    /// This stands in for the real startup work: parse the database URL, attach the
    /// API token to an HTTP client, and so on. It demonstrates that the app consumes
    /// the typed config, not the raw variable list.
    ///
    /// # Errors
    ///
    /// Returns an error when the database URL has no `scheme://` prefix.
    pub fn describe(&self) -> Result<Vec<String>> {
        let scheme = self
            .database_url
            .split_once("://")
            .map(|(scheme, _)| scheme)
            .filter(|scheme| !scheme.is_empty())
            .ok_or_else(|| anyhow!("DATABASE_URL is not a URL with a scheme"))?;

        Ok(vec![
            format!(
                "database: scheme={scheme}, value={}",
                crate::mask::mask(&self.database_url)
            ),
            format!(
                "api token: length={}, value={}",
                self.api_token.chars().count(),
                crate::mask::mask(&self.api_token)
            ),
            format!("extra variables: {}", self.extra.len()),
        ])
    }

    /// Build the typed config from the variables returned by the SDK.
    ///
    /// Required variables are checked up front so a missing secret fails at
    /// startup with a clear message instead of at first use.
    ///
    /// # Errors
    ///
    /// Returns an error naming the first missing required variable.
    pub fn from_variables(variables: Vec<EnvironmentVariable>) -> Result<Self> {
        let mut map: HashMap<String, String> = variables
            .into_iter()
            .map(|variable| (variable.name, variable.value))
            .collect();

        let database_url = take_required(&mut map, "DATABASE_URL")?;
        let api_token = take_required(&mut map, "API_TOKEN")?;

        Ok(Self {
            database_url,
            api_token,
            extra: map,
        })
    }

    /// Variable names this app understands.
    #[must_use]
    pub fn required_names() -> &'static [&'static str] {
        &["DATABASE_URL", "API_TOKEN"]
    }
}

fn take_required(map: &mut HashMap<String, String>, name: &str) -> Result<String> {
    map.remove(name)
        .with_context(|| format!("required variable {name} is missing from the environment"))
}

/// Fail early when the environment is empty.
///
/// # Errors
///
/// Returns an error when no variables were returned.
pub fn ensure_not_empty(variables: &[EnvironmentVariable]) -> Result<()> {
    if variables.is_empty() {
        return Err(anyhow!(
            "environment returned no variables; check OP_ENVIRONMENT_ID and the Service Account scope"
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn var(name: &str, value: &str) -> EnvironmentVariable {
        EnvironmentVariable {
            name: name.to_string(),
            value: value.to_string(),
            masked: false,
        }
    }

    #[test]
    fn builds_config_from_required_and_extra() {
        let variables = vec![
            var("DATABASE_URL", "postgres://local"),
            var("API_TOKEN", "token-123"),
            var("LOG_LEVEL", "debug"),
        ];
        let config = AppConfig::from_variables(variables).expect("config");
        assert_eq!(config.database_url, "postgres://local");
        assert_eq!(config.api_token, "token-123");
        assert_eq!(
            config.extra.get("LOG_LEVEL").map(String::as_str),
            Some("debug")
        );
    }

    #[test]
    fn missing_required_names_the_variable() {
        let variables = vec![var("DATABASE_URL", "postgres://local")];
        let err = AppConfig::from_variables(variables).expect_err("must fail");
        assert!(err.to_string().contains("API_TOKEN"), "{err}");
    }

    #[test]
    fn describe_reports_scheme_without_revealing_values() {
        let variables = vec![
            var("DATABASE_URL", "postgres://user:secret@host/db"),
            var("API_TOKEN", "sk-live-abcdef"),
        ];
        let config = AppConfig::from_variables(variables).expect("config");
        let lines = config.describe().expect("describe");
        assert!(lines[0].contains("scheme=postgres"), "{:?}", lines[0]);
        assert!(!lines.join(" ").contains("secret"));
    }

    #[test]
    fn describe_rejects_a_url_without_scheme() {
        let variables = vec![var("DATABASE_URL", "not-a-url"), var("API_TOKEN", "t")];
        let config = AppConfig::from_variables(variables).expect("config");
        assert!(config.describe().is_err());
    }

    #[test]
    fn empty_produces_an_error() {
        assert!(ensure_not_empty(&[]).is_err());
        assert!(ensure_not_empty(&[var("A", "b")]).is_ok());
    }
}
