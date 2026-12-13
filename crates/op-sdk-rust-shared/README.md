# op-sdk-rust-shared

Shared kernel for the [op-sdk-rust](https://github.com/tuxmonteiro/op-sdk-rust) workspace:
wire types, errors, and the small helpers the other crates use to talk the 1Password SDK's
JSON protocol.

## Contents

- `types` - the generated data model mirrored from the Python SDK's `types.py`: 81 models,
  20 enums and 6 tagged unions, with the field aliases, optionality and union tags of the
  upstream release. **Generated** by `make codegen` from the installed
  `onepassword-sdk` distribution; never hand-edit.
- `error` - the `Error` enum shared by all workspace crates: `DesktopSessionExpired`,
  `RateLimitExceeded`, `AuthExpired`, `NotFound`, `MessageTooLarge`,
  `UnsupportedPlatform`, plus transport, Python runtime and JSON failures.
- `timestamps` - RFC 3339 handling. Timestamps are truncated to microseconds to match the
  Python SDK's serialization, and range validation rejects out-of-range values.
- `bytes` - byte payloads as JSON integer arrays, the wire format the Python SDK uses.

## Position in the workspace

`op-sdk-rust-shared` is the lowest crate. `op-sdk-rust-bridge` and `op-sdk-rust` both depend on it, and
its `Error` type is the single error type across the public API. It has no 1Password or
Python dependency of its own.

## Regenerating the types

```bash
make codegen
```

## More documentation

- Root [README](https://github.com/tuxmonteiro/op-sdk-rust#readme)
- [op-sdk-rust-bridge](https://github.com/tuxmonteiro/op-sdk-rust/tree/main/crates/op-sdk-rust-bridge)
- [op-sdk-rust](https://github.com/tuxmonteiro/op-sdk-rust/tree/main/crates/op-sdk-rust)
