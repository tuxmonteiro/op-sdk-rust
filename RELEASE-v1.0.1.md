# v1.0.1

Housekeeping release. No API changes; the public surface of `op-sdk-rust` is unchanged.

## Changed

- Renamed the workspace crates to namespace them under the project:
  - `op-shared` -> `op-sdk-rust-shared`
  - `python-bridge` -> `op-sdk-rust-bridge`
- Crate READMEs: `op-sdk-rust-shared` and `op-sdk-rust-bridge` document their own module
  surface, and each crate's manifest points at its README for crates.io. `op-sdk-rust`
  keeps the repository root README.
- The codegen script `scripts/gen_rust_types.py` writes to the renamed crate path, and
  generated files import `op_sdk_rust_shared` instead of `op_shared`.

## Upgrade

Dependents of the old names switch their dependency and import lines:

```toml
[dependencies]
op-sdk-rust-shared = "1.0.1"
op-sdk-rust-bridge = "1.0.1"
op-sdk-rust = "1.0.1"
```

```rust
use op_sdk_rust_shared::Error;      // was op_shared::Error
use op_sdk_rust_bridge::Bridge;     // was python_bridge::Bridge
```

Nothing else changes: type names, the invocation protocol and the client API are
identical to v1.0.0.
