# 1Password Rust SDK

A Rust crate wrapping the official 1Password Python SDK. The Python source lives in the
[`python/`](python/) directory, and [PyO3](https://pyo3.rs/) is used to import and call it
from Rust.

## Objective: complete API coverage

This project MUST cover the full 1Password Python API in Rust. Every public capability of
the Python SDK gets a corresponding, idiomatic Rust binding. Partial coverage is not done:
a Python SDK feature without a Rust equivalent is a bug in this crate.

The Python SDK stays the source of truth for protocol behaviour. This crate mirrors it; it
does not diverge from it. The parity gate in `crates/op-sdk-rust/tests/parity.rs` fails the
build when an operation is missing or an invocation name drifts.

## How it works

The 1Password Python SDK provides full access to 1Password without the `op` CLI. Rather than
reimplementing the protocol in Rust, this crate embeds that Python SDK and exposes its
functionality through a typed, idiomatic Rust API:

```
+----------------------+
|  op-sdk-rust         |  <- typed Rust structs, errors, traits
+----------------------+
|  PyO3 boundary       |  <- one interpreter-owning thread + asyncio
+----------------------+
|  python/             |  <- vendored 1Password Python SDK source
+----------------------+
|  1Password           |  <- uniffi core / desktop IPC
+----------------------+
```

A single dedicated thread owns the CPython interpreter and its asyncio loop for the process
lifetime; async Rust callers submit an invocation and await a reply. All authentication,
item, and vault operations flow through the Python SDK, and results are converted into
native Rust types (serde) on the way back.

## Workspace layout

```
crates/op-shared/        Wire types (generated from types.py), errors, RFC 3339 timestamps
crates/python-bridge/    PyO3 interpreter thread, transport, invocation envelope
crates/op-sdk-rust/      Client aggregate: secrets, items, vaults, environments, groups
scripts/                 Codegen: Python surface manifest, fixtures, Rust types
tests/parity/            Generated operation manifest
python/                  Vendored 1Password Python SDK (read-only reference)
```

## Requirements

- Rust (stable) with Cargo
- Python 3.9+ with development headers (runtime for the embedded SDK)
- `pydantic>=2.5` in the interpreter used at runtime
- 1Password credentials: a service account token, or the desktop app with `DesktopAuth`

## Build and test

The interpreter is selected at build time via `PYO3_PYTHON`. In this repository a `uv`
virtualenv is used:

```bash
uv venv .venv
. .venv/bin/activate
uv pip install pydantic pytest pytest-asyncio

PYO3_PYTHON="$PWD/.venv/bin/python" cargo build --workspace
PYO3_PYTHON="$PWD/.venv/bin/python" cargo test --workspace
```

Quality gate:

```bash
cargo fmt --all -- --check
PYO3_PYTHON="$PWD/.venv/bin/python" cargo clippy --workspace --all-targets -- -D warnings
```

At runtime the SDK sources are resolved from `OP_SDK_PYTHON_PATH`, then the vendored
checkout, then an installed `onepassword-sdk` distribution.

## Usage

All examples authenticate with a Service Account token read from
`OP_SERVICE_ACCOUNT_TOKEN`. Tokens start with `ops_`; no `op` CLI is involved. Set the
variable before running:

```bash
export OP_SERVICE_ACCOUNT_TOKEN="ops_..."
```

A complete, compiling version of every snippet below lives in
[`crates/op-sdk-rust/examples/usage.rs`](crates/op-sdk-rust/examples/usage.rs); run it with:

```bash
OP_SERVICE_ACCOUNT_TOKEN="ops_..." cargo run --example usage
```

### Connect

```rust
use op_sdk_rust::{Auth, Client, Result};

async fn connect() -> Result<Client> {
    let token = std::env::var("OP_SERVICE_ACCOUNT_TOKEN")
        .expect("OP_SERVICE_ACCOUNT_TOKEN is set");
    Client::builder()
        .auth(Auth::ServiceAccount(token))
        .integration("my-app", "1.0.0")
        .build()
        .await
}
```

The `Client` owns one authenticated session; every sub-client borrows from it.

### Read secrets by reference

```rust
async fn read_secrets(client: &Client) -> Result<()> {
    // op://<vault>/<item>[/<section>]/<field>
    let password = client
        .secrets()
        .resolve("op://Private/Example Login/password")
        .await?;
    println!("{password}");

    // Resolve many references in one round trip.
    let all = client
        .secrets()
        .resolve_all(&["op://Private/Example Login/password".into()])
        .await?;
    for (reference, response) in &all.individual_responses {
        println!("{reference} -> {:?}", response.content);
    }
    Ok(())
}
```

### List vaults and read items

```rust
async fn read_items(client: &Client) -> Result<()> {
    for vault in client.vaults().list(None).await? {
        println!("{} {}", vault.id, vault.title);
    }

    let vault_id = client.vaults().list(None).await?[0].id.clone();
    for overview in client.items().list(&vault_id, &[]).await? {
        println!("{} {}", overview.id, overview.title);
    }

    let item = client.items().get(&vault_id, "some-item-id").await?;
    println!("{} has {} fields", item.title, item.fields.len());
    Ok(())
}
```

### Create, archive, and delete an item

```rust
use op_sdk_rust::types::{ItemCategory, ItemCreateParams};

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
```

### Work with 1Password Environments

Service Account tokens can read and write Environments. Environments hold named secrets
that applications read at startup instead of embedding values in configuration.

```rust
use op_sdk_rust::types::CreateEnvironmentSecretInput;

async fn environments(client: &Client) -> Result<()> {
    // List every Environment the Service Account can see.
    for environment in client.environments().list().await? {
        println!(
            "{} {} (version {})",
            environment.id, environment.name, environment.content_version
        );
    }

    let environment_id = client.environments().list().await?[0].id.clone();

    // Read all variables of one Environment.
    let variables = client.environments().get_variables(&environment_id).await?;
    for variable in variables.variables {
        println!("{} masked={}", variable.name, variable.masked);
    }

    // Read a single secret, revealing its value.
    let secret = client
        .environments()
        .get_secret(&environment_id, "DATABASE_URL", true)
        .await?;
    println!("{} = {}", secret.name, secret.value);

    // List secrets without revealing values.
    for secret in client
        .environments()
        .list_secrets(&environment_id, false)
        .await?
    {
        println!("{} concealed={}", secret.name, secret.concealed);
    }

    // Create a new secret in the Environment.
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

    // Create and then remove a brand-new Environment.
    let fresh = client.environments().create("staging").await?;
    println!("{} {}", fresh.id, fresh.name);
    client.environments().delete(&fresh.id).await?;
    Ok(())
}
```

### Local-only operations

`generate_password` and `validate_secret_reference` run inside the bundled native core.
They send no request to 1Password, so the token is only needed to build the client:

```rust
use op_sdk_rust::types::{PasswordRecipe, PasswordRecipeRandomInner};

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
```

## Codegen

`types.rs`, the fixture registry and the parity manifest are generated from the vendored
SDK, not hand-written:

```bash
PYTHONPATH=python/onepassword-sdk-python/src python scripts/dump_python_surface.py > tests/parity/manifest.json
PYTHONPATH=python/onepassword-sdk-python/src python scripts/gen_fixtures.py crates/op-sdk-rust/tests/fixtures
PYTHONPATH=python/onepassword-sdk-python/src python scripts/gen_rust_types.py
```

Re-run all three after replacing `python/` with a newer upstream release.

## Status

Working: all 41 Python SDK operations bound, the full `types.py` data model mirrored and
round-trip tested against Python-generated fixtures, interpreter bridge, both transports,
typed error mapping, and the 50 MiB message guard. Live-account integration tests are gated
on `OP_SERVICE_ACCOUNT_TOKEN`.

## Roadmap

- [x] Vendor the 1Password Python SDK into `python/`
- [x] Rust workspace skeleton: errors, config, codegen
- [x] PyO3 boundary (interpreter bootstrap, invocation envelope, type conversion)
- [x] Full API parity: every Python SDK entry point bound in Rust
- [x] Parity gate and fixture round-trip tests
- [ ] Live-account integration tests across all operations
- [ ] Conversion of the `Value`-returning share/permission calls into typed models
- [ ] Examples, docs, publish to crates.io

## License

MIT. See [LICENSE](LICENSE) once added.
