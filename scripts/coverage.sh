#!/usr/bin/env bash
# Line coverage for the library sources using the rustc-bundled llvm-cov tools.
#
# Usage: scripts/coverage.sh
# Requires: rustup component add llvm-tools-preview
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

SYSROOT_BIN="$(rustc --print sysroot)/lib/rustlib/$(rustc -vV | sed -n 's/^host: //p')/bin"
LLVM_COV="$SYSROOT_BIN/llvm-cov"
LLVM_PROFDATA="$SYSROOT_BIN/llvm-profdata"

if [[ ! -x "$LLVM_COV" ]]; then
    echo "llvm-tools not found; run: rustup component add llvm-tools-preview" >&2
    exit 1
fi

TARGET_DIR="${CARGO_TARGET_DIR:-target-cov}"
PROF_DIR="$TARGET_DIR/prof"
rm -rf "$PROF_DIR"
mkdir -p "$PROF_DIR"

LLVM_PROFILE_FILE="$PROF_DIR/%p-%m.profraw" \
CARGO_TARGET_DIR="$TARGET_DIR" \
RUSTFLAGS="-C instrument-coverage" \
    cargo test --workspace -- --test-threads=1 >/dev/null

"$LLVM_PROFDATA" merge -sparse "$PROF_DIR"/*.profraw -o "$TARGET_DIR/coverage.profdata"

mapfile -t BINS < <(
    find "$TARGET_DIR/debug/build" -type f -executable \
        \( -name 'op_sdk_rust-*' -o -name 'op_sdk_rust_shared-*' -o -name 'op_sdk_rust_bridge-*' \
           -o -name 'fixtures-*' -o -name 'parity-*' -o -name 'bridge_stateless-*' \
           -o -name 'client_auth-*' -o -name 'live-*' \) \
        | grep -v build_script_build | sed 's/^/-object /'
)

# shellcheck disable=SC2086
"$LLVM_COV" report ${BINS[*]} \
    -instr-profile="$TARGET_DIR/coverage.profdata" \
    --ignore-filename-regex='(/rustc/|\.cargo/registry|/tests/|examples/)'
