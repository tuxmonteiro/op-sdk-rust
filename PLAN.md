# Implementation Plan: op-sdk-rust

## Status (2026-12-12): implemented through Phase 5

Delivered:

- `scripts/dump_python_surface.py` -> 41-operation manifest (`tests/parity/manifest.json`).
- `scripts/gen_fixtures.py` -> 80 wire fixtures (`crates/op-sdk-rust/tests/fixtures/types.json`).
- `scripts/gen_rust_types.py` -> generated serde model for all 81 pydantic models,
  20 enums and 6 tagged unions (`crates/op-shared/src/types.rs`).
- `crates/python-bridge`: interpreter thread, asyncio loop, both transports, typed
  error mapping, 50 MiB guard.
- `crates/op-sdk-rust`: `Client` + `secrets`/`items`(+`files`,`shares`)/`vaults`/
  `environments`/`groups`, all 41 operations bound.
- Tests: fixture round-trip (80 types), operation parity (41), stateless core ops
  (password generation against the real uniffi core), auth rejection. 11 tests pass;
  `cargo fmt --check` and `clippy -D warnings` clean.

Remaining (non-blocking): live-account integration tests across every operation, and
replacing `serde_json::Value` returns on share/permission calls with typed models once
their wire shapes are confirmed against a live account.

## Environment (verified 2026-12-12)

- Python 3.14.4 (system, `python3-dev` installed), shared `libpython3.14.so`.
- `uv` 0.13.10; venv at `/workspace/.venv` with `pydantic 2.14.4`, `pytest`, `pytest-asyncio`.
- Rust 1.100.0, cargo 1.100.0.
- PyO3 0.26 compiles and initializes CPython 3.14 (probe run OK).
- Vendored SDK imports from `python/onepassword-sdk-python/src` via `PYTHONPATH`.
- uniffi core `libop_uniffi_core` (x86_64) loads; a fake token is rejected with a typed
  base64 error, so the native transport works without a live account.

Build-time env: `PYO3_PYTHON=/workspace/.venv/bin/python` and `PATH=/workspace/.venv/bin:$PATH`.
The SDK `src` path is resolved at runtime (env `OP_SDK_PYTHON_PATH`, else the dev checkout
`python/onepassword-sdk-python/src`).

## Goal

A Rust crate that exposes every public capability of the vendored 1Password Python SDK
(`python/onepassword-sdk-python/`, v0.5.0) through an idiomatic Rust API, using PyO3 to run
the Python SDK. Parity is the acceptance bar: 41 operations (1 `Client.authenticate`, 4 secrets,
16 items incl. files/shares, 9 vaults, 10 environments, 1 groups) and the full `types.py` data
model (measured: 81 pydantic models, 20 string enums, 6 union aliases).

Two operations are client-independent and synchronous in Python (`ValidateSecretReference`,
`GeneratePassword`): they construct a bare `UniffiCore()` and call `invoke_sync` with no
`clientId`. The Rust bridge must support a "no client" invocation mode for these two.

## Key design decisions

### D1. Binding layer: PyO3, per project objective

Embed CPython and import `onepassword` from the vendored sources. The Rust crate remains a
wrapper; the Python SDK stays the source of truth for protocol behaviour.

### D2. Call at the `InnerClient.invoke` level, not per-Python-method

The Python sub-clients are thin generated wrappers that all converge on
`InnerClient.invoke({invocation: {clientId, parameters: {name, parameters}}})` and parse JSON
into Pydantic models. Two options:

- **A. Mirror each Python method.** Call `client.items.get(...)` etc., receive Pydantic objects,
  convert each field. Cost: ~41 Python-side calls plus a Pydantic-to-Rust converter for 100 classes.
- **B. Call `invoke` directly (recommended).** Build the same JSON envelope in Rust, parse the
  JSON response with `serde` into Rust types matching `types.py`. Python is used only for
  authentication, config, the two sync utilities (`generate_password`, `validate_secret_reference`),
  and the FFI core.

Choose **B**. It produces native Rust types once (serde), avoids Pydantic round-trips, and
keeps one conversion boundary. Risk: invocation names and parameter keys are internal, but the
vendored source is pinned, and `tests/parity` asserts each operation name exists.

### D3. Concurrency: one dedicated Python thread, not a GIL-shared tokio runtime

Spawn one OS thread that owns the embedded interpreter and an asyncio event loop for its whole
life. Rust async callers send `(operation, payload)` over a channel and await a oneshot reply;
the loop thread runs `await invoke(...)`. This avoids `pyo3-async-runtimes` edge cases, keeps all
Python state single-threaded, and works for the desktop IPC transport, which is also async.

Dependencies: `pyo3`, `tokio` (runtime side), `serde`, `serde_json`, `thiserror`, optional
`async-trait`.

### D4. Error model

Python maps core errors to `DesktopSessionExpired`, `RateLimitExceeded`, `AuthExpired`, and a
generic `Exception(message)`. Rust mirrors this as a `thiserror` enum:

```rust
pub enum Error {
    DesktopSessionExpired { message: String },
    RateLimitExceeded { message: String },
    AuthExpired { message: String },
    Python { message: String },
    PyO3(pyo3::PyErr),
    Json(serde_json::Error),
    MessageTooLarge { limit: usize, actual: usize },
    UnsupportedPlatform(String),
}
```

`InnerClient` also auto-retries once on desktop session expiry (re-init with stored config)  - 
replicate that in the bridge.

### D5. Packaging and native libraries (decided)

The vendored tree is 129 MB; crates.io caps a crate at 10 MB, and the native uniffi libs are
~52-78 MB per architecture. Decision: the published crate does **not** embed native libs or
Python source. Python (`>=3.9`), `pydantic>=2.5`, and the SDK sources are runtime
prerequisites. Resolution order at runtime:

1. `OP_SDK_PYTHON_PATH` if set,
2. the vendored `python/onepassword-sdk-python/src` in a dev checkout,
3. an installed `onepassword-sdk` distribution (import `onepassword` from the venv).

The native uniffi core (`libop_uniffi_core`) and the desktop IPC lib come with the Python SDK
sources; the bridge imports `onepassword.lib.<arch>.op_uniffi_core` exactly as Python does.
Keep the type model and operation registry independent of the transport so a future direct
uniffi binding stays possible.

## Workspace layout

Follows `.claude/rules/ddd-workspace-subfeatures.md`: each bounded context is a crate; layers
inside.

```
Cargo.toml                     # [workspace]
crates/
  shared/                      # error types, JSON envelope, config
  python-bridge/               # PyO3 embed + interpreter thread + invoke transport
  secrets/                     # Secrets API (resolve, resolve_all, password recipes)
  items/                       # Items + ItemsFiles + ItemsShares
  vaults/                      # Vaults API
  environments/                # Environments API
  groups/                      # Groups API
  op-sdk-rust/                 # Client aggregate, wiring, re-exports
python/                        # vendored SDK (read-only reference)
tests/parity/                  # parity gate: Python surface vs Rust registry
tests/integration/             # live-account tests
```

Each API crate: `domain/` (types + operation names), `application/` (use cases), no
`infrastructure/` of its own - the transport is injected from `python-bridge`.

## Phases

### Phase 0 - Fixtures and ground truth (no Rust yet)

- [ ] Write `scripts/dump_python_surface.py`: walk the vendored modules, emit a JSON manifest of
      every public method and its invocation name/parameter keys (`ItemsCreate`, ...).
- [ ] Write `scripts/gen_fixtures.py`: for each type in `types.py`, emit representative
      `model_dump_json(by_alias=True)` samples into `tests/fixtures/`. No account needed.
- [ ] Record the exact serde shape rules: camelCase aliases (`vaultId`, `fieldId`), maps of
      `ItemCategory` string values (`"Login"`, `"ApiCredentials"`), RFC 3339 timestamps with
      nanosecond precision, `bytes` encoded as `[u8]` arrays, tagged unions keyed by `type`.

Acceptance: manifest lists 41 operations; fixtures cover every class in `types.py`.

### Phase 1 - Workspace skeleton

- [ ] `cargo new --lib` each crate; workspace manifest; shared `Error`/`Result`.
- [ ] `Client::authenticate` signature draft: service-account token or `DesktopAuth`.
- [ ] Quality gate wired: `cargo fmt --check`, `cargo clippy -- -D warnings`.

Acceptance: `cargo test` runs with empty crates; gate passes.

### Phase 2 - Python bridge (the hard part)

- [ ] Embedded interpreter bootstrap: `pyo3::prepare_freethreaded_python`, prepend SDK `src`
      to `sys.path`, `import onepassword`; surface a clear error when pydantic is missing.
- [ ] Interpreter thread + asyncio loop; request channel from tokio; `invoke` and `invoke_sync`.
- [ ] `Client.authenticate` over the bridge: config dict (`programmingLanguage`, `sdkVersion`,
      `integrationName`, `integrationVersion`, ...), transport selection, client id, release on
      drop (mirror `weakref.finalize`).
- [ ] Error mapping from the Python exception names + JSON-encoded typed errors.
- [ ] 50 MiB `MESSAGE_LIMIT` guard (reject in Rust before crossing the boundary).
- [ ] Transport constraints: reject unsupported arch; desktop transport requires the 1Password
      app IPC lib at the per-OS paths.

Acceptance: authenticate against a test service account; `secrets.resolve` on
`op://.../password` returns a value; invalid token maps to `AuthExpired`/`Python`, not a panic.

### Phase 3 - Type model from `types.py`

- [ ] Port all 100 classes: models (`Item`, `Vault`, `Environment`, `Group`, param structs,
      responses), string enums, and the 6 tagged unions (`ItemFieldDetails`, `ValidRecipient`,
      `ItemUpdateFailureReason`, `ItemsGetAllError`, `ResolveReferenceError`, `PasswordRecipe`).
- [ ] `serde` attributes: `rename_all = "camelCase"`, explicit renames where Python aliases
      differ, `#[serde(tag = "type")]` on unions, custom `bytes` (u8 array) and RFC 3339
      nanoseconds (truncate to microseconds, as Python does) adapters.
- [ ] Property tests: every fixture from Phase 0 deserializes and re-serializes byte-equal.

Acceptance: fixture round-trip suite passes for all classes; no `unwrap` on untrusted JSON.

### Phase 4 - Sub-client parity

Port operation groups in dependency order:

- [ ] Vaults (9): create, list, get_overview, get, update, delete, grant/update/revoke group perms.
- [ ] Items (16): items CRUD/list/archive/batch, files attach/read/delete/replace_document,
      shares policy/validate/create.
- [ ] Secrets (4): resolve, resolve_all, validate_secret_reference (sync), generate_password (sync).
- [ ] Environments (10): environment CRUD, variables, secrets CRUD.
- [ ] Groups (1): get.
- [ ] `op-sdk-rust::Client` exposes `secrets()`, `items()`, `items().files()`,
      `items().shares()`, `vaults()`, `environments()`, `groups()`.

Acceptance: every operation in the Phase 0 manifest has a Rust method and a registered
`invoke` name.

### Phase 5 - Parity gate

- [ ] `tests/parity`: parse the manifest and a Rust-side operation registry; fail when an
      operation is unbound or an invocation name drifts.
- [ ] Document each mapping in `PARITY.md` (Python method -> Rust method), generated.

Acceptance: adding a new Python method without a Rust binding fails the gate.

### Phase 6 - Testing and distribution

- [ ] Integration tests mirroring `test_client.py`: valid/invalid resolve, auth failures,
      lifecycle; gated on `OP_SERVICE_ACCOUNT_TOKEN`.
- [ ] Desktop-transport test, gated on app availability.
- [ ] Example program mirroring `example/example.py` (without tokens in output).
- [ ] Resolve D5; decide publishable scope, docs, and CI matrix (linux/macos/windows x
      rust stable; python 3.10-3.13).

Acceptance: CI green across the matrix; release notes state the runtime prerequisites.

## Risks

| Risk | Impact | Mitigation |
|------|--------|-----------|
| Python embedding + user threading | GIL deadlocks, hangs | single owning thread, no Python calls from arbitrary threads |
| Pydantic major-version drift | startup failure | pin `pydantic>=2.5`, fail loudly |
| Vendored native libs per arch/OS | unsupported targets | explicit `UnsupportedPlatform`, document x86_64/aarch64 only |
| Desktop IPC library paths | desktop auth fails on Linux | detect paths in `desktop_core.py`, surface the missing path |
| 50 MiB payload cap | large file attachments fail | pre-check in Rust with the same limit |
| crates.io 10 MB cap | cannot ship vendored SDK | runtime resolution plan in D5 |
| Internal invocation names | drift on SDK upgrade | parity gate + pinned vendored source |

## Verification commands (once scaffolded)

```bash
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
python scripts/dump_python_surface.py > tests/parity/manifest.json
cargo test -p op-sdk-rust --test parity
OP_SERVICE_ACCOUNT_TOKEN=... cargo test --workspace --test integration
```
