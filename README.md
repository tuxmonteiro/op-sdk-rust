# 1Password Rust SDK

> [!WARNING]
> **⚠️ Not affiliated with, endorsed by, or supported by AgileBits Inc. / 1Password.** </br>
> Using an unofficial client may be against 1Password's terms of service; that's for you to judge. For anything important, use the official [`op` CLI](https://developer.1password.com/docs/cli/) or the [official SDKs](https://developer.1password.com/docs/sdks/).

A Rust crate wrapping the official 1Password Python SDK. The bridge runs on
[PyO3](https://pyo3.rs/) and imports the installed `onepassword-sdk` distribution (pinned to
`0.5.0`) from the interpreter. No source copy of the Python SDK is kept in this repository.

## Objective: complete API coverage

This project cover the full 1Password Python API in Rust. Every public capability of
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
|  onepassword-sdk     |  <- installed PyPI distribution (native core)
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
crates/op-sdk-rust-shared/        Wire types (generated from types.py), errors, RFC 3339 timestamps
crates/op-sdk-rust-bridge/    PyO3 interpreter thread, transport, invocation envelope
crates/op-sdk-rust/      Client aggregate: secrets, items, vaults, environments, groups
scripts/                 Codegen: Python surface manifest, fixtures, Rust types
tests/parity/            Generated operation manifest
example/                 Standalone app loading secrets from 1Password Environments
```

The [`example/`](example/) directory holds a complete application that loads its
configuration from a 1Password Environment. It is a separate project (not a workspace
member) with its own [README](example/README.md).

## Python SDK dependency

The bridge imports `onepassword` from the interpreter's installed `onepassword-sdk`
distribution. Install the version the generated types mirror (`0.5.0`):

```bash
uv pip install "onepassword-sdk==0.5.0"
```

The wheel bundles the native uniffi core for x86_64/aarch64 on Linux, macOS, and Windows,
so no separate source or binaries are needed.

At startup the bridge compares the installed distribution version against `SDK_VERSION` in
`crates/op-sdk-rust-bridge/src/config.rs` and prints a warning on mismatch (override the expected
version with `OP_SDK_REQUIRED_VERSION`). To import an uninstalled source checkout instead,
set `OP_SDK_PYTHON_PATH` to its `src` directory.

To upgrade the SDK: install the new version, re-run the [Codegen](#codegen) commands, and
update `SDK_VERSION` in `config.rs`.

## Requirements

- Rust 1.100.1 or newer, on Linux (x86_64 or aarch64)
- Python 3.9+ with development headers (runtime for the embedded SDK)
- The `onepassword-sdk` distribution (see above)
- 1Password credentials: a service account token, or the desktop app with `DesktopAuth`

## Build and test

Everything goes through the `Makefile`, which sets `PYO3_PYTHON` to the local uv virtualenv:

```bash
make install       # create .venv, install onepassword-sdk and dev tools
make build         # cargo build --workspace
make test          # all tests (live tests skip without a token)
make check         # fmt-check + clippy -D warnings + offline tests
```

Full target list:

| Target | Action |
|--------|--------|
| `make install` | Create `.venv`, install `onepassword-sdk==0.5.0`, pytest, pytest-asyncio |
| `make build` | Build the workspace |
| `make test` | Run every test; live tests need `OP_SERVICE_ACCOUNT_TOKEN` |
| `make test-live` | Run only the live-account suite, single-threaded |
| `make test-live-cache` | Live cache failover tests (opt-in, a few real calls) |
| `make test-offline` | Run only the tests that need no account |
| `make fmt` / `make fmt-check` | Format / verify formatting |
| `make lint` | `cargo clippy --workspace --all-targets -- -D warnings` |
| `make check` | `fmt-check` + `lint` + `test-offline` |
| `make doc` | Build the workspace documentation |
| `make codegen` | Regenerate the operation manifest, fixtures, and Rust types |
| `make parity-check` | Run codegen, then fail if any generated file changed |
| `make example` | Run `crates/op-sdk-rust/examples/usage.rs` |
| `make coverage` | Run the suite under llvm coverage and print the table |
| `make publish-dry` | `cargo package` the crate(s) without uploading |
| `make publish` | Publish crates to crates.io in dependency order |
| `make clean` / `make clean-all` | Remove build output / also the venv |

Override the virtualenv or SDK version when needed:

```bash
make install SDK_VERSION=0.5.0 VENV=.venv
```

## Publishing

The crates reference each other by version, so they publish in order. `make publish`
runs the quality gate first, then publishes `op-sdk-rust-shared`, `op-sdk-rust-bridge`, and
`op-sdk-rust` in sequence. Before the first release:

```bash
# one-time: authenticate with crates.io
cargo login
```

Bump the version in `Cargo.toml` (`[workspace.package].version`) before publishing.
`make publish-dry` only packages `op-sdk-rust-shared` by default, because the dependent crates
cannot resolve `op-sdk-rust-shared` from crates.io until it is published. Check the others with
`make publish-dry PUBLISH_DRY_CRATES="op-sdk-rust-shared op-sdk-rust-bridge op-sdk-rust"` once
`op-sdk-rust-shared` is live.

### Automated release

`.github/workflows/ci.yml` runs on every push, pull request, and `v*` tag:

| Job | Runs |
|-----|------|
| `test` (x86_64) | fmt, clippy, workspace tests, example tests, codegen-drift check, on `ubuntu-latest` |
| `test` (arm64) | clippy and tests on `ubuntu-24.04-arm` |
| `security` | `cargo audit` for vulnerabilities, `cargo deny check` for policy |
| `live` | live-account tests, main branch only, skipped without a token |
| `publish` | on a `v*` tag, publishes the crates in dependency order |

Every job runs on Linux with Rust 1.100.1, using the `tuxmonteiro/rust-toolchain` and
`tuxmonteiro/rust-cache` actions. Nothing here targets macOS or Windows.

## Architectures

Linux x86_64 and aarch64 are both supported. The SDK ships native libraries for both
(`manylinux_2_32_x86_64` and `manylinux_2_32_aarch64` wheels), and the bridge checks the
host architecture before starting the interpreter:

- `x86_64` / `amd64` and `aarch64` / `arm64` are accepted.
- Anything else fails with `Error::UnsupportedPlatform`, naming the architecture.

CI runs the full test suite natively on both architectures, so arm64 is verified rather
than cross-compiled. A cross build also works:

```bash
PYO3_CROSS=1 PYO3_CROSS_PYTHON_VERSION=3.12 \
  cargo check --workspace --target aarch64-unknown-linux-gnu
```

Publishing needs two repository secrets:

- `CARGO_REGISTRY_TOKEN` - a crates.io API token with publish scope.
- `OP_SERVICE_ACCOUNT_TOKEN` - optional; enables the live test job.

To release: bump `[workspace.package].version` in `Cargo.toml`, commit, then push a
matching tag:

```bash
git tag v1.0.0
git push origin v1.0.0
```

The publish job refuses to run when the tag does not match the workspace version.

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

`types.rs`, the fixture registry and the parity manifest are generated from the installed
SDK, not hand-written:

```bash
make codegen
```

This runs `scripts/dump_python_surface.py`, `scripts/gen_fixtures.py`, and
`scripts/gen_rust_types.py` with the venv interpreter, then formats the output. Re-run it
after installing a newer SDK release, and update `SDK_VERSION` in
`crates/op-sdk-rust-bridge/src/config.rs` to match.

`make parity-check` runs codegen and fails when the committed generated files would change,
so CI catches a stale snapshot.

## Status

Working: all 41 Python SDK operations bound, the full `types.py` data model mirrored and
round-trip tested against Python-generated fixtures, interpreter bridge, both transports,
typed error mapping, and the 50 MiB message guard. Every operation returns a typed value;
none return `serde_json::Value`. Live-account integration tests cover all five sub-clients
and are gated on `OP_SERVICE_ACCOUNT_TOKEN`.

Known limit: item sharing and group permission management require account permissions that
a Service Account usually lacks. Those calls are type-checked and covered by tests that
assert the request is well formed, but a successful round trip needs a privileged token.

## Secret cache and failover

`CachedSecrets` keeps resolved secrets in memory and uses them only when 1Password is
unavailable:

- Reads always hit 1Password first. A successful read refreshes the entry.
- On an availability failure, the cached value is returned if it is still within its TTL.
- The cache is never used for a "not found", a rate limit, or an auth failure: those are
  definite answers from a healthy service, and a stale value would hide them.
- `spawn_recovery` probes in the background while the service is down. The first success
  evicts the stale entries, stores the fresh values, and returns the client to the live
  path. If the service fails again, the cache takes over again. The cycle repeats.

```rust
use std::sync::Arc;
use std::time::Duration;
use op_sdk_rust::{CachePolicy, CachedSecrets, Source};

let secrets = CachedSecrets::from_client(
    &client,
    // ttl: how long a value may serve as a fallback; probe: retry cadence
    CachePolicy::new(Duration::from_secs(600), Duration::from_secs(30)),
);

let got = secrets.resolve("op://vault/item/password").await?;
match got.source {
    Source::Live => println!("from 1Password"),
    Source::CacheFallback => println!("1Password down; served from cache"),
}
println!("{}", got.value);
```

`CachePolicy::new(ttl, probe_interval)` is the full configuration; `Default` is a
ten-minute TTL with a one-minute probe. A zero TTL disables the cache entirely.

The failover logic is tested two ways:

- `crates/op-sdk-rust/src/cached.rs` unit tests use a scripted provider and need no
  account. They cover priming, fallback, expiry, the full live/cache cycle, recovery
  retry and give-up, and the exclusions for not-found, rate limit, and auth failure.
- `crates/op-sdk-rust/tests/live_cache.rs` exercises the same cycle with real reads.
  It is opt-in (`OP_LIVE_TESTS=1`) and deliberately small: one vault list, one item
  create, a couple of resolves, one delete per test. Run it with
  `make test-live-cache`.

The outage is simulated at the provider boundary in every test. No test forces 1Password
to rate limit or takes the service down.

## Roadmap

- [x] Run on the installed `onepassword-sdk` distribution through PyO3
- [x] Rust workspace skeleton: errors, config, codegen
- [x] PyO3 boundary (interpreter bootstrap, invocation envelope, type conversion)
- [x] Full API parity: every Python SDK entry point bound in Rust
- [x] Parity gate and fixture round-trip tests
- [x] Typed returns for every operation, including share and permission calls
- [x] Live-account integration tests across all operations
- [x] Examples (`example/`), docs, and a publish workflow (`make publish`)

## License

MIT. See [LICENSE](LICENSE) once added.
