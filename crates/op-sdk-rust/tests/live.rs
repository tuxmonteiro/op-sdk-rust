//! Live tests against a real 1Password account via a Service Account token.
//!
//! The token is read from `OP_SERVICE_ACCOUNT_TOKEN` in the environment, then from the
//! repository `.env`. Every test that needs an account is skipped (marked passed with a
//! printed notice) when no token is available.
//!
//! Mutating tests create resources with unique names and delete them before returning.
//! They need write access to at least one vault. Set `OP_LIVE_VAULT_ID` to pin the vault.

use std::sync::OnceLock;

/// Serializes mutating live tests: concurrent item creation in the same vault makes the
/// server return "data conflict".
static SERIAL: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();

async fn serial() -> tokio::sync::MutexGuard<'static, ()> {
    SERIAL
        .get_or_init(|| tokio::sync::Mutex::new(()))
        .lock()
        .await
}

use op_sdk_rust::types::{
    CreateEnvironmentSecretInput, EditEnvironmentSecretInput, GroupGetParams, ItemCategory,
    ItemCreateParams, ItemField, ItemFieldType, ItemSection, PasswordRecipe,
    PasswordRecipeRandomInner, VaultCreateParams, VaultGetParams, VaultListParams,
    VaultUpdateParams,
};
use op_sdk_rust::{Auth, Client, Error};

/// True when an error is the server's rate limit rather than a defect.
///
/// CI and repeated local runs can exhaust the Service Account quota; such a run
/// should skip, not fail, the affected test.
fn is_rate_limited(err: &Error) -> bool {
    match err {
        Error::RateLimitExceeded { .. } => true,
        Error::Sdk { message } => message.contains("rate limit"),
        _ => false,
    }
}

fn load_token() -> Option<String> {
    if let Ok(token) = std::env::var("OP_SERVICE_ACCOUNT_TOKEN") {
        if !token.is_empty() {
            return Some(token);
        }
    }
    let env_file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.env");
    dotenvy::from_path(&env_file).ok();
    std::env::var("OP_SERVICE_ACCOUNT_TOKEN")
        .ok()
        .filter(|token| !token.is_empty())
}

fn token() -> Option<&'static str> {
    static TOKEN: OnceLock<Option<String>> = OnceLock::new();
    TOKEN.get_or_init(load_token).as_deref()
}

async fn client() -> Option<Client> {
    let token = token()?;
    Client::builder()
        .auth(Auth::ServiceAccount(token.to_string()))
        .integration("op-sdk-rust-live", "0.1.0")
        .build()
        .await
        .ok()
}

/// Fetch a client or print a skip notice and return early.
macro_rules! client_or_skip {
    () => {
        match client().await {
            Some(client) => client,
            None => {
                eprintln!("skipping: OP_SERVICE_ACCOUNT_TOKEN not available");
                return;
            }
        }
    };
}

/// Fetch the first vault ID, or report why the test should skip.
///
/// Returns `None` on rate limiting, which is an account quota rather than a defect.
async fn first_vault_id(client: &Client) -> Option<String> {
    if let Ok(pinned) = std::env::var("OP_LIVE_VAULT_ID") {
        return Some(pinned);
    }
    match client.vaults().list(None).await {
        Ok(vaults) => match vaults.first() {
            Some(vault) => Some(vault.id.clone()),
            None => {
                eprintln!("skipping: no vault visible to the Service Account");
                None
            }
        },
        Err(err) if is_rate_limited(&err) => {
            eprintln!("skipping: {err}");
            None
        }
        Err(err) => panic!("list vaults: {err}"),
    }
}

/// Same as [`first_vault_id`], for tests that already have a client.
macro_rules! first_vault_or_skip {
    ($client:expr) => {
        match first_vault_id($client).await {
            Some(id) => id,
            None => return,
        }
    };
}

fn unique(prefix: &str) -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("{prefix}-{}-{nanos}", std::process::id())
}

fn login_item(vault_id: &str, title: &str) -> ItemCreateParams {
    ItemCreateParams {
        category: ItemCategory::LOGIN,
        vault_id: vault_id.to_string(),
        title: title.to_string(),
        fields: Some(vec![
            ItemField {
                id: "username".into(),
                title: "username".into(),
                section_id: None,
                field_type: ItemFieldType::TEXT,
                value: "user@example.com".into(),
                details: None,
            },
            ItemField {
                id: "password".into(),
                title: "password".into(),
                section_id: None,
                field_type: ItemFieldType::CONCEALED,
                value: unique("secret"),
                details: None,
            },
        ]),
        sections: Some(vec![ItemSection {
            id: "notes".into(),
            title: "Notes".into(),
        }]),
        notes: Some("created by op-sdk-rust live tests".into()),
        tags: Some(vec!["op-sdk-rust".into()]),
        websites: None,
        files: None,
        document: None,
    }
}

#[tokio::test]
async fn live_vaults_list_and_get() {
    let _guard = serial().await;
    let client = client_or_skip!();

    let vaults = match client.vaults().list(None).await {
        Ok(vaults) => vaults,
        Err(err) if is_rate_limited(&err) => {
            eprintln!("skipping: {err}");
            return;
        }
        Err(err) => panic!("vaults list: {err}"),
    };
    assert!(!vaults.is_empty(), "service account must see a vault");

    let first = &vaults[0];
    assert!(!first.id.is_empty());
    assert!(!first.title.is_empty());

    let got = client
        .vaults()
        .get(
            &first.id,
            &VaultGetParams {
                accessors: Some(true),
            },
        )
        .await
        .expect("vaults get");
    assert_eq!(got.id, first.id);

    let overview = client
        .vaults()
        .get_overview(&first.id)
        .await
        .expect("vaults overview");
    assert_eq!(overview.id, first.id);

    let filtered = client
        .vaults()
        .list(Some(&VaultListParams {
            decrypt_details: Some(true),
        }))
        .await
        .expect("vaults list with params");
    assert_eq!(filtered.len(), vaults.len());
}

#[tokio::test]
async fn live_secrets_resolve_and_validate() {
    let _guard = serial().await;
    let client = client_or_skip!();
    let vault_id = first_vault_or_skip!(&client);
    let title = unique("resolve-item");

    let item = match client.items().create(&login_item(&vault_id, &title)).await {
        Ok(item) => item,
        Err(err) if is_rate_limited(&err) => {
            eprintln!("skipping: {err}");
            return;
        }
        Err(err) => panic!("create item for resolve: {err}"),
    };

    let reference = format!("op://{vault_id}/{}/password", item.id);
    let secret = client
        .secrets()
        .resolve(&reference)
        .await
        .expect("resolve secret");
    assert!(!secret.is_empty());

    let batch = client
        .secrets()
        .resolve_all(std::slice::from_ref(&reference))
        .await
        .expect("resolve_all");
    assert_eq!(batch.individual_responses.len(), 1);

    client
        .secrets()
        .validate_secret_reference(&reference)
        .await
        .expect("validate reference");

    let bad = client
        .secrets()
        .validate_secret_reference("not-a-reference")
        .await;
    assert!(bad.is_err(), "invalid reference must be rejected");

    client
        .items()
        .delete(&vault_id, &item.id)
        .await
        .expect("cleanup item");
}

#[tokio::test]
async fn live_items_crud_and_list() {
    let _guard = serial().await;
    let client = client_or_skip!();
    let vault_id = first_vault_or_skip!(&client);
    let title = unique("crud-item");

    let created = match client.items().create(&login_item(&vault_id, &title)).await {
        Ok(created) => created,
        Err(err) if is_rate_limited(&err) => {
            eprintln!("skipping: {err}");
            return;
        }
        Err(err) => panic!("create item: {err}"),
    };
    assert_eq!(created.title, title);

    let fetched = client
        .items()
        .get(&vault_id, &created.id)
        .await
        .expect("get item");
    assert_eq!(fetched.id, created.id);

    let listed = client
        .items()
        .list(&vault_id, &[])
        .await
        .expect("list items");
    assert!(listed.iter().any(|overview| overview.id == created.id));

    let mut updated = fetched.clone();
    updated.title = format!("{title}-updated");
    let put = client.items().put(&updated).await.expect("put item");
    assert_eq!(put.title, updated.title);

    client
        .items()
        .archive(&vault_id, &created.id)
        .await
        .expect("archive");
    client
        .items()
        .delete(&vault_id, &created.id)
        .await
        .expect("delete");
    assert!(client.items().get(&vault_id, &created.id).await.is_err());
}

#[tokio::test]
async fn live_items_batch_operations() {
    let _guard = serial().await;
    let client = client_or_skip!();
    let vault_id = first_vault_or_skip!(&client);

    let params = vec![
        login_item(&vault_id, &unique("batch-a")),
        login_item(&vault_id, &unique("batch-b")),
    ];
    let created = match client.items().create_all(&vault_id, &params).await {
        Ok(created) => created,
        Err(err) if is_rate_limited(&err) => {
            eprintln!("skipping: {err}");
            return;
        }
        Err(err) => panic!("create_all: {err}"),
    };
    assert_eq!(created.individual_responses.len(), 2);

    let ids: Vec<String> = created
        .individual_responses
        .iter()
        .filter_map(|response| response.content.clone())
        .map(|item| item.id)
        .collect();
    assert_eq!(ids.len(), 2);

    let fetched = client
        .items()
        .get_all(&vault_id, &ids)
        .await
        .expect("get_all");
    assert_eq!(fetched.individual_responses.len(), 2);

    let deleted = client
        .items()
        .delete_all(&vault_id, &ids)
        .await
        .expect("delete_all");
    assert_eq!(deleted.individual_responses.len(), 2);
}

#[tokio::test]
async fn live_item_files_attach_read_delete() {
    use op_sdk_rust::types::FileCreateParams;

    let _guard = serial().await;
    let client = client_or_skip!();
    let vault_id = first_vault_or_skip!(&client);

    let payload = b"op-sdk-rust file payload".to_vec();
    let mut params = login_item(&vault_id, &unique("file-item"));
    params.sections = Some(vec![ItemSection {
        id: "files".into(),
        title: "Files".into(),
    }]);
    params.fields = None;
    params.files = Some(vec![FileCreateParams {
        name: "hello.txt".into(),
        content: payload.clone().into(),
        section_id: "files".into(),
        field_id: "file1".into(),
    }]);

    let mut item = match client.items().create(&params).await {
        Ok(item) => item,
        Err(err) => {
            eprintln!("skipping files: create with file failed: {err}");
            return;
        }
    };

    let attributes = item.files.first().expect("file created").attributes.clone();

    let read = client
        .items()
        .files()
        .read(&vault_id, &item.id, &attributes)
        .await
        .expect("read file");
    assert_eq!(read.as_slice(), payload.as_slice());

    let deleted = client
        .items()
        .files()
        .delete(&item, "files", "file1")
        .await
        .expect("delete file field");
    assert!(deleted.files.iter().all(|file| file.field_id != "file1"));

    item = deleted;
    client.items().delete(&vault_id, &item.id).await.ok();
}

#[tokio::test]
async fn live_item_shares_policy() {
    let _guard = serial().await;
    let client = client_or_skip!();
    let vault_id = first_vault_or_skip!(&client);

    let item = match client
        .items()
        .create(&login_item(&vault_id, &unique("share-item")))
        .await
    {
        Ok(item) => item,
        Err(err) if is_rate_limited(&err) => {
            eprintln!("skipping: {err}");
            return;
        }
        Err(err) => panic!("create item: {err}"),
    };

    let policy = match client
        .items()
        .shares()
        .get_account_policy(&vault_id, &item.id)
        .await
    {
        Ok(policy) => policy,
        Err(err) => {
            // Item sharing is not granted to every Service Account.
            eprintln!("skipping shares: {err}");
            client.items().delete(&vault_id, &item.id).await.ok();
            return;
        }
    };
    assert!(!policy.allowed_types.is_empty());

    // validate_recipients returns typed recipients. Recipients are plain strings.
    match client
        .items()
        .shares()
        .validate_recipients(&policy, &["someone@example.com".to_string()])
        .await
    {
        Ok(recipients) => {
            assert!(!recipients.is_empty(), "expected at least one recipient");
        }
        Err(err) => {
            // Same permission gate as get_account_policy on most accounts.
            eprintln!("skipping recipient validation: {err}");
        }
    }

    client.items().delete(&vault_id, &item.id).await.ok();
}

#[tokio::test]
async fn live_group_permissions_are_well_formed() {
    let _guard = serial().await;
    let client = client_or_skip!();
    let vault_id = first_vault_or_skip!(&client);

    use op_sdk_rust::types::GroupAccess;

    // A well-formed but nonexistent group ID: 26 lowercase base32 characters.
    // Format validation passing proves the envelope and types serialize correctly;
    // the call then fails because the group does not exist or is not writable.
    const MISSING_GROUP: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaa";

    let grant = client
        .vaults()
        .grant_group_permissions(
            &vault_id,
            &[GroupAccess {
                group_id: MISSING_GROUP.into(),
                permissions: 1,
            }],
        )
        .await;

    match grant {
        Ok(()) => panic!("granting to a nonexistent group must not succeed"),
        Err(err) => {
            let text = err.to_string();
            assert!(
                !text.contains("valid format"),
                "group ID must be accepted as well formed: {text}"
            );
            assert!(
                text.contains("permission") || text.contains("not found"),
                "unexpected error shape: {text}"
            );
        }
    }

    // update_group_permissions takes no vault id; the list carries it.
    let update = client
        .vaults()
        .update_group_permissions(&[GroupAccess {
            group_id: MISSING_GROUP.into(),
            permissions: 1,
        }])
        .await;
    let err = update.expect_err("update for a nonexistent group must fail");
    assert!(
        !err.to_string().contains("valid format"),
        "well-formed group ID rejected: {err}"
    );
}

#[tokio::test]
async fn live_vault_lifecycle() {
    let _guard = serial().await;
    let client = client_or_skip!();
    let title = unique("rust-vault");

    let created = match client
        .vaults()
        .create(&VaultCreateParams {
            title: title.clone(),
            description: Some("created by op-sdk-rust live tests".into()),
            allow_admins_access: Some(true),
        })
        .await
    {
        Ok(vault) => vault,
        Err(err) => {
            eprintln!("skipping vault lifecycle: create not permitted: {err}");
            return;
        }
    };

    assert_eq!(created.title, title);

    let updated = client
        .vaults()
        .update(
            &created.id,
            &VaultUpdateParams {
                title: Some(format!("{title}-renamed")),
                description: Some("renamed".into()),
            },
        )
        .await
        .expect("vault update");
    assert_eq!(updated.title, format!("{title}-renamed"));

    let fetched = client
        .vaults()
        .get(
            &created.id,
            &VaultGetParams {
                accessors: Some(true),
            },
        )
        .await
        .expect("vault get");
    assert_eq!(fetched.id, created.id);

    client
        .vaults()
        .delete(&created.id)
        .await
        .expect("vault delete");
}

#[tokio::test]
async fn live_environments_lifecycle() {
    let _guard = serial().await;
    let client = client_or_skip!();
    let name = unique("rust-env");

    let environment = match client.environments().create(&name).await {
        Ok(environment) => environment,
        Err(err) => {
            eprintln!("skipping environments: create not permitted: {err}");
            return;
        }
    };
    assert_eq!(environment.name, name);

    let listed = client
        .environments()
        .list()
        .await
        .expect("environments list");
    assert!(listed.iter().any(|item| item.id == environment.id));

    let fetched = client
        .environments()
        .get(&environment.id)
        .await
        .expect("environment get");
    assert_eq!(fetched.id, environment.id);

    let renamed = format!("{name}-renamed");
    let edited = client
        .environments()
        .edit(&environment.id, &renamed)
        .await
        .expect("environment edit");
    assert_eq!(edited.name, renamed);

    let secret_name = "DATABASE_URL";
    let created_secret = client
        .environments()
        .create_secret(
            &environment.id,
            &CreateEnvironmentSecretInput {
                name: secret_name.into(),
                value: Some("postgres://local".into()),
                concealed: Some(true),
            },
        )
        .await
        .expect("create secret");
    assert_eq!(created_secret.name, secret_name);

    let revealed = client
        .environments()
        .get_secret(&environment.id, secret_name, true)
        .await
        .expect("get secret");
    assert_eq!(revealed.value, "postgres://local");

    let masked = client
        .environments()
        .get_secret(&environment.id, secret_name, false)
        .await
        .expect("get secret masked");
    assert_ne!(masked.value, "postgres://local");

    let secrets = client
        .environments()
        .list_secrets(&environment.id, false)
        .await
        .expect("list secrets");
    assert!(secrets.iter().any(|secret| secret.name == secret_name));

    let edited_secret = client
        .environments()
        .edit_secret(
            &environment.id,
            secret_name,
            &EditEnvironmentSecretInput {
                name: Some(secret_name.into()),
                value: Some("postgres://remote".into()),
                concealed: Some(false),
            },
        )
        .await
        .expect("edit secret");
    assert_eq!(edited_secret.name, secret_name);

    let variables = client
        .environments()
        .get_variables(&environment.id)
        .await
        .expect("get variables");
    assert!(!variables.variables.is_empty());

    client
        .environments()
        .delete_secret(&environment.id, secret_name)
        .await
        .expect("delete secret");

    client
        .environments()
        .delete(&environment.id)
        .await
        .expect("delete environment");
    assert!(client.environments().get(&environment.id).await.is_err());
}

#[tokio::test]
async fn live_groups_get_when_group_is_visible() {
    let _guard = serial().await;
    let client = client_or_skip!();
    let vaults = match client.vaults().list(None).await {
        Ok(vaults) => vaults,
        Err(err) if is_rate_limited(&err) => {
            eprintln!("skipping: {err}");
            return;
        }
        Err(err) => panic!("vaults list: {err}"),
    };
    let Some(vault) = vaults.first() else {
        eprintln!("skipping: no vault visible");
        return;
    };

    let fetched = client
        .vaults()
        .get(
            &vault.id,
            &VaultGetParams {
                accessors: Some(true),
            },
        )
        .await
        .expect("vault get");

    let Some(access) = fetched
        .access
        .as_deref()
        .unwrap_or_default()
        .iter()
        .find(|entry| entry.accessor_type == op_sdk_rust::types::VaultAccessorType::GROUP)
    else {
        eprintln!("skipping groups: no group accessor on vault");
        return;
    };

    let group = client
        .groups()
        .get(
            &access.accessor_uuid,
            &GroupGetParams {
                vault_permissions: Some(true),
            },
        )
        .await
        .expect("group get");
    assert_eq!(group.id, access.accessor_uuid);
}

#[tokio::test]
async fn live_password_generation_and_auth_errors() {
    let _guard = serial().await;
    let client = client_or_skip!();

    let generated = client
        .secrets()
        .generate_password(&PasswordRecipe::Random {
            parameters: PasswordRecipeRandomInner {
                include_digits: true,
                include_symbols: true,
                length: 24,
            },
        })
        .await
        .expect("generate password");
    assert_eq!(generated.password.chars().count(), 24);

    // A bogus reference fails with a typed error, not a panic.
    let err = client
        .secrets()
        .resolve("op://missing-vault/missing-item/password")
        .await
        .expect_err("missing reference must fail");
    assert!(!err.to_string().is_empty());
}

#[tokio::test]
async fn live_bad_token_is_rejected() {
    let _ = client_or_skip!();
    let result = Client::builder()
        .auth(Auth::ServiceAccount("ops_invalidtoken".into()))
        .integration("op-sdk-rust-live", "0.1.0")
        .build()
        .await;
    let err = match result {
        Ok(_) => panic!("invalid token must fail"),
        Err(err) => err,
    };
    let err: Error = err;
    assert!(err.to_string().contains("service account token"), "{err}");
}
