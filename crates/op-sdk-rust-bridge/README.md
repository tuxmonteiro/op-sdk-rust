# op-sdk-rust-bridge

PyO3 bridge to the official 1Password Python SDK, the transport layer of the
[op-sdk-rust](https://github.com/tuxmonteiro/op-sdk-rust) workspace.

## Model

One dedicated thread owns the embedded CPython interpreter and a private asyncio loop for
the lifetime of the process. Rust callers submit an `Operation` over a channel and await a
oneshot reply; the owner thread runs `await InnerClient.invoke(...)` and returns the raw
JSON string. All Python state stays single-threaded: no GIL contention, no re-entrant
interpreter loops. Never call PyO3 from another thread.

The 50 MiB `MESSAGE_LIMIT` is enforced on the Rust side before crossing the boundary.

## Usage

```rust
use op_sdk_rust_bridge::{Auth, Bridge, BridgeConfig, Operation};

let bridge = Bridge::new(BridgeConfig::default())?;
bridge
    .authenticate(Auth::ServiceAccount(token), "my-integration", "1.0.1")
    .await?;
let result = bridge
    .invoke(Operation::new("VaultsList", serde_json::json!({})))
    .await?;
// result.json is the raw JSON reply from the SDK core
```

## Finding the SDK

The bridge imports the installed `onepassword-sdk` PyPI distribution (pinned release in
`SDK_VERSION`). On startup it warns when the installed version differs from the release
the generated types mirror.

- At build time, `PYO3_PYTHON` points at the interpreter that has the distribution
  installed.
- At run time, the embedded interpreter does not inherit a virtualenv by itself: the
  bridge reads `VIRTUAL_ENV` and prepends that venv's `site-packages` to `sys.path`
  (`venv_site_packages()` in `thread.rs`). A deployed binary needs `VIRTUAL_ENV` set (or
  the venv's `bin` on `PATH`).
- `OP_SDK_PYTHON_PATH` imports a source checkout's `src` directory instead.
- `OP_SDK_REQUIRED_VERSION` overrides the version-check target.

Architecture is checked before the interpreter starts: `SUPPORTED_ARCHES` and
`check_architecture` in `config.rs` accept x86_64 (amd64) and aarch64 (arm64); anything
else fails with `BridgeError::UnsupportedPlatform` instead of a deep Python import error.

## Transport selection

Matches `Client.authenticate` in the Python SDK:

- Service Account token -> `UniffiCore` (bundled native core)
- Desktop account name -> `DesktopCore` (IPC to the 1Password app)

Invocations go to the core directly as JSON envelopes:
`{"invocation": {"clientId", "parameters": {"name", "parameters"}}}`.

## More documentation

- Root [README](https://github.com/tuxmonteiro/op-sdk-rust#readme)
- [op-sdk-rust-shared](https://github.com/tuxmonteiro/op-sdk-rust/tree/main/crates/op-sdk-rust-shared)
- [op-sdk-rust](https://github.com/tuxmonteiro/op-sdk-rust/tree/main/crates/op-sdk-rust)
