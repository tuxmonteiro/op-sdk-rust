# env-secrets-example

A small Rust application that loads its configuration from a
[1Password Environment](https://developer.1password.com/docs/environments/) using the
`op-sdk-rust` crate.

This example shows the pattern the crate is meant for: a Service Account reads named
variables from one Environment at startup, the app validates that the variables it needs
are present, and the rest of the code works with typed values and never touches the
1Password client again.

## Why 1Password Environments

An Environment holds named secrets for one deployment (for example `staging`). The app
declares the variables it needs, and operators rotate or replace values in 1Password
without redeploying. A Service Account token scopes what the app can read.

## Prerequisites

1. A 1Password account with Environments enabled.
2. A Service Account token (`ops_...`) with access to the target Environment.
3. An Environment containing at least `DATABASE_URL` and `API_TOKEN`.
4. Rust stable, and Python 3.9+ with the `onepassword-sdk` distribution installed in the
   interpreter used to run the app (the crate embeds the Python SDK through PyO3).

```bash
uv venv .venv
uv pip install "onepassword-sdk==0.5.0"
```

## Configure

The app reads two variables:

| Variable | Purpose |
|----------|---------|
| `OP_SERVICE_ACCOUNT_TOKEN` | Service Account token used to authenticate |
| `OP_ENVIRONMENT_ID` | Environment name or ID to operate on |

Put them in a `.env` file in this directory (the app loads `.env` automatically):

```bash
OP_SERVICE_ACCOUNT_TOKEN=ops_...
OP_ENVIRONMENT_ID=staging
```

`OP_ENVIRONMENT_ID` is optional when the account sees exactly one Environment: the app then
picks it automatically. Both can also be passed as `--token` and `--environment`, or
exported as environment variables.

## Run

The crate embeds CPython, so the interpreter must find `onepassword-sdk`. It finds it
through the active virtualenv:

- At build time, `PYO3_PYTHON` selects the interpreter.
- At run time, set `VIRTUAL_ENV` to the virtualenv directory. The bridge adds its
  `site-packages` to `sys.path`, so the import works even when `PATH` does not include the
  venv. (Setting `PATH` to include the venv's `bin` also works, but `VIRTUAL_ENV` is the
  reliable toggle for a deployed binary.)

Build and run from this directory:

```bash
PYO3_PYTHON="$PWD/../.venv/bin/python" cargo build

VIRTUAL_ENV="$PWD/../.venv" ../target/debug/env-secrets-example list
```

Or from the repository root:

```bash
make example-env
```

If the SDK lives in a different virtualenv, point both variables at it:

```bash
PYO3_PYTHON=/path/to/venv/bin/python VIRTUAL_ENV=/path/to/venv \
    cargo run -- list
```

### Commands

Every command below assumes the shell already has `VIRTUAL_ENV` pointing at the venv and
the two variables from `.env` loaded (the app loads `.env` automatically):

```bash
export VIRTUAL_ENV="$PWD/../.venv"
```

List the Environments the Service Account can see:

```bash
cargo run -- list
```

```
ID                                    NAME                  VERSION
kbsqbr4jhd7mkqyvj6glvaey4u            staging               4
```

Show the Environment's variables. Values are masked; the app never prints a secret:

```bash
cargo run -- show
```

```
VARIABLE                  VALUE (masked)
DATABASE_URL              post**********
API_TOKEN                 sk-l**********
LOG_LEVEL                 de****
```

Validate that the required variables are present. This is the check you run in CI or at
startup:

```bash
cargo run -- check
```

Exit code 0 means `DATABASE_URL` and `API_TOKEN` both exist; the app then loads them into
the typed config and reports how it would use them. A missing variable exits non-zero and
names it:

```
error: missing required variables: API_TOKEN; re-run with --create-missing or use `set`
```

Create placeholders for any missing required variables:

```bash
cargo run -- check --create-missing
```

Create or update one variable (values are never echoed back in full):

```bash
cargo run -- set DATABASE_URL "postgres://user:pass@localhost/app"
cargo run -- set API_TOKEN "sk-live-..."
cargo run -- set LOG_LEVEL debug
```

Delete a variable:

```bash
cargo run -- remove LOG_LEVEL
```

## How the app uses the secrets

`src/config.rs` is the integration point. It turns raw variables into a typed struct and
fails fast when a required one is missing:

```rust
use op_sdk_rust::types::EnvironmentVariable;

#[derive(Debug, Clone)]
pub struct AppConfig {
    pub database_url: String,
    pub api_token: String,
    pub extra: std::collections::HashMap<String, String>,
}

impl AppConfig {
    pub fn from_variables(variables: Vec<EnvironmentVariable>) -> anyhow::Result<Self> {
        let mut map: std::collections::HashMap<_, _> = variables
            .into_iter()
            .map(|v| (v.name, v.value))
            .collect();
        let database_url = take_required(&mut map, "DATABASE_URL")?;
        let api_token = take_required(&mut map, "API_TOKEN")?;
        Ok(Self { database_url, api_token, extra: map })
    }
}
```

The minimum code to load secrets, without the CLI or masking:

```rust
use op_sdk_rust::{Auth, Client};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let client = Client::builder()
        .auth(Auth::ServiceAccount(std::env::var("OP_SERVICE_ACCOUNT_TOKEN")?))
        .integration("my-app", "1.0.0")
        .build()
        .await?;

    let response = client
        .environments()
        .get_variables(&std::env::var("OP_ENVIRONMENT_ID")?)
        .await?;

    for variable in response.variables {
        println!("{} = {}", variable.name, mask::mask(&variable.value));
    }
    Ok(())
}
```

## Security notes

- The example masks every value it prints. Do not log secret values directly, and do not
  write them to disk.
- Prefer creating a token scoped to this one Environment. A Service Account that can read
  every Environment is more than the app needs.
- Pass values to `set` through a shell that does not record history, or develop a version
  that reads from stdin, to keep them out of shell history.
- Treat `.env` as sensitive. It is gitignored in this repository.

## Layout

```
example/
  Cargo.toml      standalone project, not part of the crate workspace
  src/main.rs     CLI: list, show, check, set, remove
  src/config.rs   typed configuration built from Environment variables
  src/mask.rs     masked rendering for safe logging
```

## Tests

The masking and configuration logic is unit-tested and needs no account:

```bash
cargo test
```
