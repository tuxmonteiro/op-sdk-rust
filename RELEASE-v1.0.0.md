# v1.0.0

First stable release. A Rust SDK for 1Password that covers the full official Python SDK:
secrets, items, vaults, environments and groups, with typed async bindings and an in-memory
fallback cache.

## Added

- Typed async bindings for all 41 Python SDK operations. Every operation returns a concrete
  Rust type; no public signature returns `serde_json::Value`.
- Generated data model for 81 models, 20 enums and 6 tagged unions, with matching field
  aliases, optionality and union tags. A fixture suite asserts byte-identical round trips
  against Python-serialized values.
- Parity gate that fails the build when a Python operation is unbound or its invocation
  name drifts.
- `Client` and `ClientBuilder` with Service Account and desktop authentication.
- In-memory secret cache with TTL failover: reads hit 1Password first, cached values serve
  only while the service is unavailable and within the TTL, and a background probe
  refreshes once it returns. `NotFound`, `RateLimitExceeded` and `AuthExpired` are never
  served from cache. `Source::Live` / `Source::CacheFallback` reports provenance.
- Typed error model: `DesktopSessionExpired`, `RateLimitExceeded`, `AuthExpired`,
  `NotFound`, `MessageTooLarge`, `UnsupportedPlatform`, plus transport and runtime
  failures. The 50 MiB FFI message limit is enforced before crossing the boundary.
- `example/`: CLI app loading configuration from a 1Password Environment, with
  `list`, `show`, `check`, `set`, `remove`, and `check --simulate-outage` to show the
  fallback path locally.
- `make install`, `build`, `test`, `check`, `codegen`, `coverage`, `publish`,
  `security`.
- Linux x86_64 and aarch64 support, tested natively on both, with
  `Error::UnsupportedPlatform` for anything else.
- CI running build, tests, dependency audit and publish from a single workflow; the
  publish job refuses to run when the tag does not match the workspace version.

## Fixed

- Void operations returned an empty string instead of null, which failed JSON parsing.
- A deleted secret was reported as a transport error, so the cache served the stale value
  instead of failing with `NotFound`.
- `pyo3` 0.26 carried two advisories; the wrapper now uses 0.29.

## Testing

- 98 tests and the parity and fixture gates. Live tests exercise all five sub-clients
  against a Service Account and skip when the API rate limits the account.
- Line coverage of the library sources is reported by `make coverage`; the cache modules
  measure 98-99%.

## Requirements

- Rust 1.100.1 or newer, on Linux (x86_64 or aarch64).
- Python 3.9+ with development headers and `onepassword-sdk` 0.5.0.
- A Service Account token, or the desktop app with desktop authentication.
- Runtime: the embedded interpreter needs `VIRTUAL_ENV` set (or the venv on `PATH`).

## Known limits

- Item sharing and group permission management need account permissions a Service Account
  usually lacks. The calls are typed and verified well formed; a successful round trip
  needs a privileged token.
- The embedded interpreter links the host's CPython; a deployed binary must ship an
  interpreter and set `VIRTUAL_ENV`.

## Upgrading

Install the newer `onepassword-sdk`, run `make codegen`, update `SDK_VERSION` in
`crates/python-bridge/src/config.rs`. The parity gate and fixture suite verify the result.
