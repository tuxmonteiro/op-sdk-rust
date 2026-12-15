# v1.0.2

Housekeeping release. No API changes; the public surface of `op-sdk-rust` is unchanged.

## Changed

- Bumped the workspace version from `1.0.1` to `1.0.2`.
- Verified the release gate: `cargo fmt --check`, `cargo clippy -- -D warnings`, and the
  offline test suite (fixture round-trip, operation parity, stateless core ops, auth
  rejection) all pass with Python 3.14 and `onepassword-sdk==0.5.0`.

## Upgrade

Dependents keep their existing dependency and import lines:

```toml
[dependencies]
op-sdk-rust-shared = "1.0.2"
op-sdk-rust-bridge = "1.0.2"
op-sdk-rust = "1.0.2"
```

```rust
use op_sdk_rust_shared::Error;
use op_sdk_rust_bridge::Bridge;
use op_sdk_rust::{Auth, Client};
```

Nothing else changes: type names, the invocation protocol and the client API are identical
to v1.0.1.
