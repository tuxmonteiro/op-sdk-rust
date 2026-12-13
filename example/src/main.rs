//! Example: load application secrets from a 1Password Environment.
//!
//! The app authenticates with a Service Account, resolves one Environment by name or
//! ID, and reads its variables. Commands:
//!
//! - `list`    list environments visible to the Service Account
//! - `show`    print an environment's variables with values masked
//! - `check`   load the typed configuration through the cache and report the result
//! - `set`     create or update a variable in the environment
//! - `remove`  delete a variable from the environment
//!
//! Secret values are never printed. `show` masks them; `check` prints only presence and
//! whether each value came from 1Password or the cache.

mod config;
mod loader;
mod mask;

use std::time::Duration;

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

    /// How long a cached value may be used when 1Password is unavailable.
    #[arg(long, env = "OP_CACHE_TTL_SECS", default_value_t = 600)]
    cache_ttl_secs: u64,

    /// How often to retry 1Password while it is unavailable.
    #[arg(long, env = "OP_PROBE_SECS", default_value_t = 30)]
    probe_secs: u64,

    /// How long `--simulate-outage` waits for recovery before giving up.
    #[arg(long, env = "OP_RECOVERY_WAIT_SECS", default_value_t = 5)]
    recovery_wait_secs: u64,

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
        /// Prime the cache, then prove the fallback path by simulating an outage.
        ///
        /// The outage is local: no request is sent after priming, and 1Password is
        /// never asked to fail.
        #[arg(long)]
        simulate_outage: bool,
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
    let ttl = Duration::from_secs(cli.cache_ttl_secs);
    let probe = Duration::from_secs(cli.probe_secs.max(1));

    match cli.command {
        Command::List => list(&client).await,
        Command::Show => show(&client, &environment_id).await,
        Command::Check {
            create_missing,
            simulate_outage,
        } => {
            if simulate_outage {
                check_with_simulated_outage(
                    client,
                    &environment_id,
                    ttl,
                    probe,
                    Duration::from_secs(cli.recovery_wait_secs),
                )
                .await
            } else {
                check(client, &environment_id, create_missing, (ttl, probe)).await
            }
        }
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

async fn check(
    client: Client,
    environment_id: &str,
    create_missing: bool,
    policy: (Duration, Duration),
) -> Result<()> {
    let (ttl, probe) = policy;

    // Load through the cache: live first, cached fallback during an outage.
    let variables = if create_missing {
        // Creating placeholders needs a working service; use the direct read to see
        // exactly what is absent.
        let response = client.environments().get_variables(environment_id).await?;
        config::ensure_not_empty(&response.variables)?;
        let present: std::collections::HashSet<String> = response
            .variables
            .iter()
            .map(|variable| variable.name.clone())
            .collect();
        let missing: Vec<&str> = config::AppConfig::required_names()
            .iter()
            .copied()
            .filter(|name| !present.contains(*name))
            .collect();
        if !missing.is_empty() {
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
        response.variables
    } else {
        match loader::load_required(client, environment_id, ttl, probe).await {
            Ok(loaded) => {
                if loaded.degraded {
                    tracing::warn!("served from cache; 1Password was unavailable");
                }
                loaded.into_variables()
            }
            Err(err) if is_not_found(&err) => {
                anyhow::bail!(
                    "missing required variables: {}; re-run with --create-missing or use `set`",
                    config::AppConfig::required_names().join(", ")
                );
            }
            Err(err) => return Err(err),
        }
    };

    // Downstream application code consumes the typed config here.
    let app = config::AppConfig::from_variables(variables)?;
    for line in app.describe()? {
        tracing::info!("{line}");
    }
    tracing::info!("configuration loaded; required variables present");
    Ok(())
}

/// Prime the cache from 1Password, then show the fallback with a simulated outage.
///
/// The outage is local to this process: after priming, the provider is switched to
/// failing, so no further request reaches 1Password. The final `wait_for_recovery`
/// switches nothing back by itself; it simply reports whether a bounded probe would
/// have reconnected. Because the outage is simulated and already cleared, recovery
/// succeeds immediately against the still-healthy service with one real call.
async fn check_with_simulated_outage(
    client: Client,
    environment_id: &str,
    ttl: Duration,
    probe: Duration,
    max_wait: Duration,
) -> Result<()> {
    let served = loader::demonstrate_failover(client, environment_id, ttl).await?;

    println!("{:<24}  {:<14}  VALUE (masked)", "VARIABLE", "SOURCE");
    for variable in &served {
        println!(
            "{:<24}  {:<14}  {}",
            variable.name,
            "cache",
            mask::mask(&variable.value)
        );
    }
    tracing::warn!("all values came from the cache while 1Password was unreachable");

    // The simulated outage is already cleared, so this measures the probe path with a
    // single real read. `wait_for_recovery` needs its own client, built from the token.
    match std::env::var("OP_SERVICE_ACCOUNT_TOKEN") {
        Ok(token) if !token.is_empty() => {
            let probe_client = Client::builder()
                .auth(Auth::ServiceAccount(token))
                .integration("env-secrets-example", env!("CARGO_PKG_VERSION"))
                .build()
                .await
                .context("rebuild client for recovery probe")?;
            let recovered =
                loader::wait_for_recovery(probe_client, environment_id, ttl, probe, max_wait)
                    .await?;
            if recovered {
                tracing::info!("recovery probe reconnected to 1Password within {max_wait:?}");
            } else {
                tracing::warn!("recovery probe did not finish within {max_wait:?}");
            }
        }
        _ => tracing::warn!("skipping recovery probe: no token in the environment"),
    }
    Ok(())
}

/// True when the environment does not contain a required variable.
fn is_not_found(err: &anyhow::Error) -> bool {
    err.chain().any(|cause| {
        matches!(
            cause.downcast_ref::<op_sdk_rust::Error>(),
            Some(op_sdk_rust::Error::NotFound { .. })
        )
    })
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
