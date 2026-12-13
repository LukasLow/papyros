#!/usr/bin/env bash
# Build the WASM package into crates/papyros-wasm/pkg (browser) and pkg-node (Node.js).
# Runs inside the conix container: wasm-bindgen-cli and binaryen come from conix.toml.
#
# Before building, verify that wasm-bindgen-cli matches the exact version pinned in
# Cargo.lock (`wasm-bindgen = "=0.2.x"` in crates/papyros-wasm/Cargo.toml).
#
#   ./scripts/build-wasm.sh           # verify version and build
#   ./scripts/build-wasm.sh --check   # version check only
#
# PAPYROS_CARGO_LOCK overrides the lockfile path (for tests).
set -euo pipefail
cd "$(dirname "$0")/.."

LOCK=${PAPYROS_CARGO_LOCK:-Cargo.lock}

version_from_lock() {
  awk -F'"' '
    /^\[\[package\]\]/ { name = "" }
    /^name = /          { name = $2 }
    /^version = /       { if (name == "wasm-bindgen") { print $2; exit } }
  ' "$1"
}

check_version() {
  if [ ! -f "$LOCK" ]; then
    echo "✗ $LOCK not found – run from the repository root" >&2
    return 1
  fi
  local expected
  expected=$(version_from_lock "$LOCK")
  if [ -z "$expected" ]; then
    echo "✗ no package \`wasm-bindgen\` found in $LOCK – regenerate lockfile (cargo update -p wasm-bindgen)" >&2
    return 1
  fi
  local output
  if ! output=$(wasm-bindgen --version 2>/dev/null); then
    echo "✗ \`wasm-bindgen --version\` failed – is the CLI installed?" >&2
    echo "  expected: $expected (from $LOCK)" >&2
    echo "  install: cargo install wasm-bindgen-cli --version $expected --locked" >&2
    return 1
  fi
  local found=${output##* }
  if [ "$found" != "$expected" ]; then
    echo "✗ wasm-bindgen-cli version does not match Cargo.lock – build aborted" >&2
    echo "  Cargo.lock:             $expected" >&2
    echo "  wasm-bindgen --version: $found" >&2
    echo "  The CLI must match the library version exactly or the JS bundle fails to load." >&2
    echo "  Fix inside the container:" >&2
    echo "    cargo install wasm-bindgen-cli --version $expected --locked" >&2
    echo "    export PATH=\"\$HOME/.cargo/bin:\$PATH\"" >&2
    return 1
  fi
  echo "✓ wasm-bindgen $found matches Cargo.lock"
}

check_version

if [ "${1:-}" = "--check" ]; then
  exit 0
fi
if [ -n "${1:-}" ]; then
  echo "✗ unknown option \`$1\` – allowed: --check" >&2
  exit 2
fi

cargo build -p papyros-wasm --target wasm32-unknown-unknown --profile wasm
WASM=target/wasm32-unknown-unknown/wasm/papyros_wasm.wasm

for target in web nodejs; do
  out=crates/papyros-wasm/pkg$([ "$target" = nodejs ] && echo "-node" || true)
  rm -rf "$out"
  wasm-bindgen "$WASM" --target "$target" --out-dir "$out"
  wasm-opt -Oz --enable-bulk-memory --enable-nontrapping-float-to-int --enable-sign-ext --enable-mutable-globals \
    "$out/papyros_wasm_bg.wasm" -o "$out/papyros_wasm_bg.wasm"
  echo "✓ $out ($(du -h "$out/papyros_wasm_bg.wasm" | cut -f1))"
done
