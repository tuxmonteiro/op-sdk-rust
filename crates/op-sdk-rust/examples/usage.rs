//! Compilable examples mirroring the README "Usage" section.
//!
//! Every function here is kept in sync with README.md; the examples compile as part of
//! the workspace so signature drift is caught by `cargo build --examples`.
//!
//! Run against a real account:
//!
//! ```bash
//! OP_SERVICE_ACCOUNT_TOKEN=ops_... cargo run --example usage
//! ```

use op_sdk_rust::types::{
    CreateEnvironmentSecretInput, ItemCategory, ItemCreateParams, PasswordRecipe,
    PasswordRecipeRandomInner,
};
use op_sdk_rust::{Auth, Client, Result};

async fn connect() -> Result<Client> {
    let token =
        std::env::var("OP_SERVICE_ACCOUNT_TOKEN").map_err(|_| op_sdk_rust::Error::Python {
            message: "OP_SERVICE_ACCOUNT_TOKEN is not set".into(),
        })?;
    Client::builder()
        .auth(Auth::ServiceAccount(token))
        .integration("op-sdk-rust-examples", "0.1.0")
        .build()
        .await
}

/// Read one secret and several at once.
async fn read_secrets(client: &Client) -> Result<()> {
    let password = client
        .secrets()
        .resolve("op://Private/Example Login/password")
        .await?;
    println!("{password}");

    let all = client
        .secrets()
        .resolve_all(&["op://Private/Example Login/password".into()])
        .await?;
    for (reference, response) in &all.individual_responses {
        println!("{reference} -> {:?}", response.content);
    }
    Ok(())
}

/// List vaults and items, then read one item.
async fn read_items(client: &Client) -> Result<()> {
    let vaults = client.vaults().list(None).await?;
    for vault in &vaults {
        println!("{} {}", vault.id, vault.title);
    }

    let vault_id = vaults[0].id.clone();
    for overview in client.items().list(&vault_id, &[]).await? {
        println!("{} {}", overview.id, overview.title);
    }

    let item = client.items().get(&vault_id, "some-item-id").await?;
    println!("{} has {} fields", item.title, item.fields.len());
    Ok(())
}

/// Create, archive, and delete an item.
async fn item_lifecycle(client: &Client) -> Result<()> {
    let vault_id = client.vaults().list(None).await?[0].id.clone();

    let created = client
        .items()
        .create(&ItemCreateParams {
            category: ItemCategory::LOGIN,
            vault_id: vault_id.clone(),
            title: "Example Login".into(),
            fields: None,
            sections: None,
            notes: Some("created by op-sdk-rust".into()),
            tags: None,
            websites: None,
            files: None,
            document: None,
        })
        .await?;

    client.items().archive(&vault_id, &created.id).await?;
    client.items().delete(&vault_id, &created.id).await?;
    Ok(())
}

/// Work with 1Password Environments.
async fn environments(client: &Client) -> Result<()> {
    for environment in client.environments().list().await? {
        println!(
            "{} {} (version {})",
            environment.id, environment.name, environment.content_version
        );
    }

    let environment_id = client.environments().list().await?[0].id.clone();

    let variables = client.environments().get_variables(&environment_id).await?;
    for variable in variables.variables {
        println!("{} masked={}", variable.name, variable.masked);
    }

    let secret = client
        .environments()
        .get_secret(&environment_id, "DATABASE_URL", true)
        .await?;
    println!("{} = {}", secret.name, secret.value);

    for secret in client
        .environments()
        .list_secrets(&environment_id, false)
        .await?
    {
        println!("{} concealed={}", secret.name, secret.concealed);
    }

    let created = client
        .environments()
        .create_secret(
            &environment_id,
            &CreateEnvironmentSecretInput {
                name: "API_TOKEN".into(),
                value: Some("replace-me".into()),
                concealed: Some(true),
            },
        )
        .await?;
    println!("created {}", created.name);

    let fresh = client.environments().create("staging").await?;
    println!("{} {}", fresh.id, fresh.name);
    client.environments().delete(&fresh.id).await?;
    Ok(())
}

/// Local-only operations: password generation and reference validation.
async fn local_only(client: &Client) -> Result<()> {
    let generated = client
        .secrets()
        .generate_password(&PasswordRecipe::Random {
            parameters: PasswordRecipeRandomInner {
                length: 32,
                include_digits: true,
                include_symbols: true,
            },
        })
        .await?;
    println!("{}", generated.password);

    client
        .secrets()
        .validate_secret_reference("op://Private/Example Login/password")
        .await?;
    Ok(())
}

#[tokio::main]
async fn main() -> Result<()> {
    let client = connect().await?;
    read_secrets(&client).await?;
    read_items(&client).await?;
    item_lifecycle(&client).await?;
    environments(&client).await?;
    local_only(&client).await?;
    Ok(())
}
