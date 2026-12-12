#!/usr/bin/env bash
# Baut das WASM-Paket nach crates/papyros-wasm/pkg (Browser) und pkg-node (Node.js).
# Läuft im conix-Container: wasm-bindgen-cli und binaryen kommen aus conix.toml.
set -euo pipefail
cd "$(dirname "$0")/.."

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
