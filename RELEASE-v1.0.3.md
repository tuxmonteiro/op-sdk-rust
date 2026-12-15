# v1.0.3

Housekeeping release. No API changes; the public surface of `op-sdk-rust` is unchanged.

## Changed

- Bumped the workspace version from `1.0.2` to `1.0.3`.
- Switched CI to `tuxmonteiro/rust-toolchain@stable` and `tuxmonteiro/rust-cache@v2`.
- Fixed the README "Automated release" section to match the jobs in
  `.github/workflows/ci.yml` (`test` x86_64 and arm64, `security`, `live`, `publish`).
- Updated internal crate dependencies to `1.0.3`.

## Upgrade

Dependents keep their existing dependency and import lines:

```toml
[dependencies]
op-sdk-rust-shared = "1.0.3"
op-sdk-rust-bridge = "1.0.3"
op-sdk-rust = "1.0.3"
```

```rust
use op_sdk_rust_shared::Error;
use op_sdk_rust_bridge::Bridge;
use op_sdk_rust::{Auth, Client};
```

Nothing else changes: type names, the invocation protocol and the client API are identical
to v1.0.2.
