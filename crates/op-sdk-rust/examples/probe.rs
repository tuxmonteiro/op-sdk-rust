//! Diagnostic probe: print what the configured Service Account can see.

use op_sdk_rust::{Auth, Client};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let env_file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.env");
    match dotenvy::from_path(&env_file) {
        Ok(()) => println!("loaded env file: {}", env_file.display()),
        Err(err) => println!("env file not loaded: {err}"),
    }
    let token = std::env::var("OP_SERVICE_ACCOUNT_TOKEN")?;
    let client = Client::builder()
        .auth(Auth::ServiceAccount(token))
        .integration("op-sdk-rust-probe", "0.1.0")
        .build()
        .await?;

    let vaults = client.vaults().list(None).await?;
    println!("vaults: {}", vaults.len());
    for vault in &vaults {
        println!("  {} | {} | {:?}", vault.id, vault.title, vault.vault_type);
    }

    if let Some(vault) = vaults.first() {
        let items = client.items().list(&vault.id, &[]).await?;
        println!("items in {}: {}", vault.title, items.len());
        for item in items.iter().take(5) {
            println!("  {} | {} | {:?}", item.id, item.title, item.category);
        }
    }

    match client.environments().list().await {
        Ok(envs) => {
            println!("environments: {}", envs.len());
            for env in envs.iter().take(5) {
                println!("  {} | {}", env.id, env.name);
            }
        }
        Err(err) => println!("environments unavailable: {err}"),
    }

    Ok(())
}
