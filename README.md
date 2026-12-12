# 1Password Rust SDK

A Rust crate wrapping the official 1Password Python SDK. The Python source lives in the [`python/`](python/) directory, and [PyO3](https://pyo3.rs/) is used to import and call it from Rust.

## Objective: complete API coverage

This project MUST cover the full 1Password Python API in Rust. Every public capability of the Python SDK gets a corresponding, idiomatic Rust binding. Partial coverage is not done — a Python SDK feature without a Rust equivalent is a bug in this crate.

The Python SDK stays the source of truth for protocol behaviour. This crate mirrors it; it does not diverge from it. The parity gate in `crates/op-sdk-rust/tests/parity.rs` fails the build when an operation is missing or an invocation name drifts.

## How it works

The 1Password Python SDK provides full access to 1Password without the `op` CLI. Rather than reimplementing the protocol in Rust, this crate embeds that Python SDK and exposes its functionality through a typed, idiomatic Rust API:

```
┌──────────────────────┐
│  op-sdk-rust         │  ← typed Rust structs, errors, traits
├──────────────────────┤
│  PyO3 boundary       │  ← one interpreter-owning thread + asyncio
├──────────────────────┤
│  python/             │  ← vendored 1Password Python SDK source
├──────────────────────┤
│  1Password           │  ← uniffi core / desktop IPC
└──────────────────────┘
```

A single dedicated thread owns the CPython interpreter and its asyncio loop for the
process lifetime; async Rust callers submit an invocation and await a reply. All
authentication, item, and vault operations flow through the Python SDK, and results
are converted into native Rust types (serde) on the way back.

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

The interpreter is selected at build time via `PYO3_PYTHON`. In this repository a
`uv` virtualenv is used:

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

```rust
use op_sdk_rust::{Auth, Client};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let client = Client::builder()
        .auth(Auth::ServiceAccount(std::env::var("OP_SERVICE_ACCOUNT_TOKEN")?))
        .integration("my-app", "1.0.0")
        .build()
        .await?;

    let value = client.secrets().resolve("op://vault/item/field").await?;
    println!("{value}");

    for vault in client.vaults().list(None).await? {
        println!("{} {}", vault.id, vault.title);
    }
    Ok(())
}
```

Operations that need no account — `secrets().generate_password(...)` and
`secrets().validate_secret_reference(...)` — run against the bundled native core.

## Codegen

`types.rs`, the fixture registry and the parity manifest are generated from the
vendored SDK, not hand-written:

```bash
PYTHONPATH=python/onepassword-sdk-python/src python scripts/dump_python_surface.py > tests/parity/manifest.json
PYTHONPATH=python/onepassword-sdk-python/src python scripts/gen_fixtures.py crates/op-sdk-rust/tests/fixtures
PYTHONPATH=python/onepassword-sdk-python/src python scripts/gen_rust_types.py
```

Re-run all three after replacing `python/` with a newer upstream release.

## Status

Working: all 41 Python SDK operations bound, the full `types.py` data model mirrored
and round-trip tested against Python-generated fixtures, interpreter bridge, both
transports, typed error mapping, and the 50 MiB message guard. Live-account
integration tests are gated on `OP_SERVICE_ACCOUNT_TOKEN`.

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
