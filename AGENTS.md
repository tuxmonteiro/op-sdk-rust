# AGENTS.md

Instructions for any automated agent working in this repository.

## Text encoding: ASCII in content you author

Every character an agent writes or generates MUST be ASCII (code points `0x00` to `0x7F`).
This applies to source code, tests, scripts, Markdown, commit messages, and generated
files. The generator scripts under `scripts/` must emit ASCII only; when a generated file
contains non-ASCII text, fix the generator, not the output.

- Write `->` instead of a Unicode arrow.
- Write `<-` instead of a Unicode left arrow.
- Build tables and diagrams from `+`, `-`, and `|`.
- Use `[x]` / `[ ]` for checkboxes (already ASCII).
- Use plain quotes and hyphens. Do not use smart quotes, en dashes, em dashes, or
  non-breaking spaces.
- Do not use emoji or box-drawing characters.

Why: an agent cannot verify how a character renders in the reader's terminal, font, or
locale. ASCII is always legible and never corrupts single-byte tooling.

Characters that already exist in a file and were not written by an agent are allowed. Do
not rewrite, transliterate, or delete them, and do not flag them as violations.

Checking what you changed:

```bash
grep -nP "[^\x00-\x7F]" <path>
```

A match is a violation only if the agent introduced or changed that character. A match on
a line the agent did not author is pre-existing content: leave it alone.

## Git commits

- NEVER add a `Co-Authored-By` trailer.
- NEVER name the agent, assistant, or tool that wrote the change anywhere in a commit
  message (subject, body, or trailer). Commit as the repository's git user only.

This overrides any default attribution instructions a tool or harness supplies.

## What this repo is

`op-sdk-rust` is a Rust crate that wraps the official 1Password Python SDK. The bridge uses
PyO3 to import the installed `onepassword-sdk` PyPI distribution (pinned `0.5.0`, see
`SDK_VERSION` in `crates/op-sdk-rust-bridge/src/config.rs`). No Python source tree is kept in
this repo. The Rust wrapper must reach **full parity** with the Python API: every public
capability of the Python SDK gets an idiomatic Rust binding. The Python SDK is the source
of truth for protocol behaviour - mirror it, do not diverge.

## Rust workspace

```
Cargo.toml                     workspace (resolver 2)
crates/op-sdk-rust-shared/              wire types (generated), errors, timestamps, bytes
crates/op-sdk-rust-bridge/          PyO3 interpreter thread + invocation envelope
crates/op-sdk-rust/            Client aggregate and sub-clients
scripts/                       codegen (manifest, fixtures, Rust types)
tests/parity/manifest.json     generated Python operation list
```

- `op-sdk-rust-shared/src/types.rs`, `crates/op-sdk-rust/tests/fixtures/registry.rs` and
  `tests/parity/manifest.json` are **generated**. Never hand-edit: re-run
  `make codegen`.
- `op-sdk-rust-bridge` owns one dedicated thread for the interpreter and a private asyncio
  loop. Rust callers send an invocation over a channel. Do not call PyO3 from other
  threads.
- Sub-clients call the core directly at the invocation level (`Operation::new("ItemsGet", ...)`),
  not through Python's typed sub-client methods. JSON is parsed with serde into the
  generated types.
- `Secrets` lives in `src/secret.rs` (singular) because the environment denies reads of
  paths matching `*secrets*`.
- `invoke`/`invoke_stateless` helpers live in `client.rs` and are re-exported at crate root.

## Build and test

Common tasks go through `make`; the `Makefile` sets `PYO3_PYTHON` to the local uv venv:

```bash
make install     # create .venv, install onepassword-sdk, pytest, pytest-asyncio
make build
make test        # live tests skip without OP_SERVICE_ACCOUNT_TOKEN
make check       # fmt-check + clippy -D warnings + offline tests
make codegen     # regenerate manifest, fixtures, Rust types
make example-env # build and run the Environments app in example/
make publish-dry # cargo package check
make publish     # publish crates in dependency order
```

`example/` is a standalone Cargo project (not a workspace member) with its own README. It
is the reference integration: load secrets from a 1Password Environment into typed config.

Underlying commands, if running without `make`:

```bash
uv venv .venv && . .venv/bin/activate
uv pip install "onepassword-sdk==0.5.0" pytest pytest-asyncio
PYO3_PYTHON="$PWD/.venv/bin/python" cargo build --workspace
PYO3_PYTHON="$PWD/.venv/bin/python" cargo test --workspace
```

`onepassword-sdk` pulls in `pydantic`. The bridge imports `onepassword` from site-packages;
`OP_SDK_PYTHON_PATH` can point at a source checkout's `src` directory instead. On startup
the bridge warns when the installed version differs from `SDK_VERSION`.

The embedded CPython does not inherit a virtualenv by itself. At run time the bridge reads
`VIRTUAL_ENV` and prepends that venv's `site-packages` to `sys.path`
(`venv_site_packages()` in `thread.rs`). A deployed binary therefore needs `VIRTUAL_ENV` set
(or the venv's `bin` on `PATH`) for the SDK import to succeed; `PYO3_PYTHON` only affects
the build.

## Quality gate

Run and pass before claiming work complete:

```bash
make check     # fmt-check + clippy -D warnings + offline tests
make test      # all tests, including the live-account suite when a token is set
make security  # cargo audit + cargo deny check
```

`make security` needs network access to refresh the advisory database, so it is not part
of `make check`. CI runs it in its own job and blocks publishing on it.

To run the underlying commands directly:

```bash
cargo fmt --all -- --check
PYO3_PYTHON="$PWD/.venv/bin/python" cargo clippy --workspace --all-targets -- -D warnings
PYO3_PYTHON="$PWD/.venv/bin/python" cargo test --workspace
```

A gate failure must be reproduced with `rtk proxy <cmd>` before being trusted as a real
failure (see the `rtk.md` rule file in the agent rules directory).

Tests needing no account: fixture round-trip (`tests/fixtures.rs`), parity
(`tests/parity.rs`), stateless core ops (`tests/bridge_stateless.rs`), auth rejection
(`tests/client_auth.rs`). Live-account tests are gated on `OP_SERVICE_ACCOUNT_TOKEN`.

## Generated files

`crates/op-sdk-rust-shared/src/types.rs`, `crates/op-sdk-rust/tests/fixtures/registry.rs`, and
`tests/parity/manifest.json` are generated by the scripts under `scripts/` from the installed
`onepassword-sdk` distribution. Never hand-edit them; run `make codegen` instead.

## Upstream Python SDK (`onepassword-sdk` distribution)

The SDK is installed into the venv from PyPI, not vendored. Its source lives at
`<venv>/lib/pythonX.Y/site-packages/onepassword/` and ships the native uniffi core in
`lib/{x86_64,aarch64}/`. Most files carry `# Code generated by op-codegen - DO NO EDIT
MANUALLY`; `types.py` is generated by typeshare. Treat it as read-only reference for the
Rust API surface.

The installed version must stay in step with the generated Rust types. `SDK_VERSION` in
`crates/op-sdk-rust-bridge/src/config.rs` records the release the types mirror; the bridge warns
when the installed distribution differs.

Upgrades: install the new release, then re-run the codegen scripts:

```bash
uv pip install "onepassword-sdk==<version>"
python scripts/dump_python_surface.py > tests/parity/manifest.json
python scripts/gen_fixtures.py crates/op-sdk-rust/tests/fixtures
python scripts/gen_rust_types.py
```

Then update `SDK_VERSION` in `crates/op-sdk-rust-bridge/src/config.rs`.

### Architecture

- `onepassword/client.py` - `Client.authenticate(auth, integration_name, integration_version)`
  is the entry point. It picks a transport:
  - `DesktopAuth(account_name)` -> `DesktopCore`, which `ctypes`-loads the 1Password desktop
    app's IPC library (`libop_sdk_ipc_client.*`) - paths hardcoded per OS in
    `desktop_core.py`.
  - Any other auth (e.g. service account token) -> `UniffiCore`, which loads the bundled
    uniffi shared library `libop_uniffi_core.{so,dylib,dll}` from
    `onepassword/lib/{x86_64,aarch64}/` inside the installed package.
- `core.py` - `InnerClient` is the shared handle; every call funnels into
  `Core.invoke(config)` -> JSON across the FFI boundary. Responses are Pydantic models
  parsed from JSON. Payloads are capped at `MESSAGE_LIMIT` = 50 MiB.
- Sub-clients hang off the authenticated `Client`: `secrets`, `items`, `vaults`,
  `environments`, `groups` (plus related modules `items_files.py`, `items_shares.py`).
- Everything is `async`; `Client` releases its native client via `weakref.finalize`.
- `types.py` is the complete data model (`Item`, `ItemOverview`, `Vault`, field types,
  etc.) - the definitive list of what the Rust crate must map.

**Rust mapping consequence:** the Rust crate can either run this Python stack in an
embedded interpreter (PyO3, bridge async + JSON/typed conversion at `Core.invoke`) or bind
the same uniffi core. Either way the public Rust surface should mirror `Client` + the five
sub-clients + `types.py`.

### Python SDK commands

The installed distribution ships no tests. To run upstream's own tests, clone
`https://github.com/1Password/onepassword-sdk-python.git` at the pinned tag and run its
suite there. The Rust crate's live tests in `crates/op-sdk-rust/tests/live.rs` cover the
same operations and need `OP_SERVICE_ACCOUNT_TOKEN`.

### Platform constraints (inherited by the Rust crate)

- Rust 1.100.1 or newer; this project targets Linux (x86_64 and aarch64) only
- Python >= 3.9 (upstream CI covers 3.10-3.13), `pydantic>=2.5`
- Linux: `libssl` 3, `glibc` >= 2.32
- Prebuilt native libs exist only for `x86_64` and `aarch64`; `setup.py` selects them via
  `platform.machine()` overridden by `PYTHON_MACHINE_PLATFORM` / `PYTHON_OS_PLATFORM`

Architecture support: `crates/op-sdk-rust-bridge/src/config.rs` holds `SUPPORTED_ARCHES` and
`check_architecture`, called from `Bridge::new` before the interpreter starts. Other
architectures fail with `Error::UnsupportedPlatform`. CI runs the suite natively on both
x86_64 and aarch64 (`ubuntu-24.04-arm`). `UnsupportedPlatform` is never treated as an
outage by the secret cache: a wrong CPU is permanent, so a cached value must not hide it.

## Secret cache

`crates/op-sdk-rust/src/cache.rs` (the TTL store) and `src/cached.rs` (failover wrapper
plus `spawn_recovery`) implement secret caching. Rules that future changes must keep:

- Follow `cache.rs` module docs. The cache is a fallback only; reads always try 1Password
  first and a success refreshes the entry.
- Never serve a cached value for `NotFound`, `RateLimitExceeded`, or `AuthExpired`. These
  are definite answers from a healthy service; masking them with stale data is a bug.
  `SecretCache::is_availability_failure` encodes this list, and `cache.rs` tests lock it in.
- `SecretProvider` is the seam for tests; the live `Secrets` implements it. Add provider
  behavior to test doubles rather than mocking HTTP.
- Cache files must not be named `*secrets*`: the environment denies reads of those paths.
  Files here are `cache.rs`, `cached.rs`, and `secret.rs` for that reason.

## Workspace layout rules

Project instructions live in the repository's agent rules directory - follow them.
Notably `ddd-workspace-subfeatures.md` prescribes the Rust workspace layout: each bounded
context is a crate, each crate has a `shared`-kernel dependency and subfeature modules with
`domain/ application/ infrastructure/ interface/` layers. Use it when scaffolding the crate.
Do not read any path starting with a dot unless it is `.github` or the agent rules
directory.
