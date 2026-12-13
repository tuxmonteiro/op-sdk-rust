//! Example: load application secrets from a 1Password Environment.
//!
//! The app authenticates with a Service Account, resolves one Environment by name or
//! ID, and reads its variables. Commands:
//!
//! - `list`    list environments visible to the Service Account
//! - `show`    print an environment's variables with values masked
//! - `check`   load the typed configuration and report which required variables exist
//! - `set`     create or update a variable in the environment
//! - `remove`  delete a variable from the environment
//!
//! Secret values are never printed. `show` masks them; `check` prints only presence.

mod config;
mod mask;

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use op_sdk_rust::types::{CreateEnvironmentSecretInput, EditEnvironmentSecretInput};
use op_sdk_rust::{Auth, Client};

/// Load secrets for an application from 1Password Environments.
#[derive(Debug, Parser)]
#[command(name = "env-secrets-example", version, about)]
struct Cli {
    /// Service account token. Defaults to OP_SERVICE_ACCOUNT_TOKEN.
    #[arg(long, env = "OP_SERVICE_ACCOUNT_TOKEN", hide_env_values = true)]
    token: String,

    /// Environment name or ID to operate on. Defaults to OP_ENVIRONMENT_ID.
    #[arg(long, env = "OP_ENVIRONMENT_ID", default_value = "")]
    environment: String,

    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// List every environment the Service Account can see.
    List,
    /// Print the environment's variables with values masked.
    Show,
    /// Validate that the required variables are present.
    Check {
        /// Also create the missing variables with placeholder values.
        #[arg(long)]
        create_missing: bool,
    },
    /// Create or update a variable.
    Set {
        /// Variable name, e.g. DATABASE_URL.
        name: String,
        /// Value. Prefer passing it through stdin or a shell that does not log history.
        value: String,
    },
    /// Delete a variable.
    Remove {
        /// Variable name.
        name: String,
    },
}

#[tokio::main]
async fn main() -> Result<()> {
    init_tracing();
    dotenvy::dotenv().ok();
    let cli = Cli::parse();

    let client = Client::builder()
        .auth(Auth::ServiceAccount(cli.token.clone()))
        .integration("env-secrets-example", env!("CARGO_PKG_VERSION"))
        .build()
        .await
        .context("authenticate with the Service Account")?;

    let environment_id = resolve_environment(&client, &cli.environment).await?;

    match cli.command {
        Command::List => list(&client).await,
        Command::Show => show(&client, &environment_id).await,
        Command::Check { create_missing } => check(&client, &environment_id, create_missing).await,
        Command::Set { name, value } => set(&client, &environment_id, &name, &value).await,
        Command::Remove { name } => remove(&client, &environment_id, &name).await,
    }
}

fn init_tracing() {
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(false)
        .init();
}

/// Resolve the target environment: an explicit name/ID, else the only one visible.
async fn resolve_environment(client: &Client, requested: &str) -> Result<String> {
    if !requested.is_empty() {
        return Ok(requested.to_string());
    }
    let environments = client
        .environments()
        .list()
        .await
        .context("list environments")?;
    match environments.as_slice() {
        [only] => Ok(only.id.clone()),
        [] => anyhow::bail!("no environments visible; set OP_ENVIRONMENT_ID"),
        many => anyhow::bail!(
            "{} environments visible; set OP_ENVIRONMENT_ID to pick one",
            many.len()
        ),
    }
}

async fn list(client: &Client) -> Result<()> {
    let environments = client.environments().list().await?;
    if environments.is_empty() {
        println!("No environments visible to this Service Account.");
        return Ok(());
    }
    println!("{:<36}  {:<20}  VERSION", "ID", "NAME");
    for environment in environments {
        println!(
            "{:<36}  {:<20}  {}",
            environment.id, environment.name, environment.content_version
        );
    }
    Ok(())
}

async fn show(client: &Client, environment_id: &str) -> Result<()> {
    let response = client.environments().get_variables(environment_id).await?;
    config::ensure_not_empty(&response.variables)?;
    println!("{:<24}  VALUE (masked)", "VARIABLE");
    for variable in &response.variables {
        let marker = if variable.masked { " (masked)" } else { "" };
        println!(
            "{:<24}  {}{marker}",
            variable.name,
            mask::mask(&variable.value)
        );
    }
    Ok(())
}

async fn check(client: &Client, environment_id: &str, create_missing: bool) -> Result<()> {
    let response = client.environments().get_variables(environment_id).await?;
    config::ensure_not_empty(&response.variables)?;

    let mut present = std::collections::HashSet::new();
    for variable in &response.variables {
        present.insert(variable.name.as_str());
    }

    let mut missing = Vec::new();
    for name in config::AppConfig::required_names() {
        if present.contains(name) {
            tracing::info!(variable = name, "present");
        } else {
            tracing::warn!(variable = name, "missing");
            missing.push(*name);
        }
    }

    if missing.is_empty() {
        // Downstream application code consumes the typed config here.
        let app = config::AppConfig::from_variables(response.variables)?;
        for line in app.describe()? {
            tracing::info!("{line}");
        }
        tracing::info!("configuration loaded; required variables present");
        return Ok(());
    }

    if create_missing {
        for name in missing {
            client
                .environments()
                .create_secret(
                    environment_id,
                    &CreateEnvironmentSecretInput {
                        name: name.to_string(),
                        value: Some(format!("replace-{name}")),
                        concealed: Some(true),
                    },
                )
                .await
                .with_context(|| format!("create placeholder for {name}"))?;
            tracing::info!(variable = name, "created placeholder; replace its value");
        }
        return Ok(());
    }

    anyhow::bail!(
        "missing required variables: {}; re-run with --create-missing or use `set`",
        missing.join(", ")
    )
}

async fn set(client: &Client, environment_id: &str, name: &str, value: &str) -> Result<()> {
    let existing = client
        .environments()
        .list_secrets(environment_id, false)
        .await?;

    let result = if existing.iter().any(|secret| secret.name == name) {
        client
            .environments()
            .edit_secret(
                environment_id,
                name,
                &EditEnvironmentSecretInput {
                    name: Some(name.to_string()),
                    value: Some(value.to_string()),
                    concealed: Some(true),
                },
            )
            .await
            .with_context(|| format!("update {name}"))?
    } else {
        client
            .environments()
            .create_secret(
                environment_id,
                &CreateEnvironmentSecretInput {
                    name: name.to_string(),
                    value: Some(value.to_string()),
                    concealed: Some(true),
                },
            )
            .await
            .with_context(|| format!("create {name}"))?
    };

    tracing::info!(
        variable = result.name,
        concealed = result.concealed,
        value = mask::mask(&result.value),
        "variable stored"
    );
    Ok(())
}

async fn remove(client: &Client, environment_id: &str, name: &str) -> Result<()> {
    client
        .environments()
        .delete_secret(environment_id, name)
        .await
        .with_context(|| format!("delete {name}"))?;
    tracing::info!(variable = name, "variable deleted");
    Ok(())
}
