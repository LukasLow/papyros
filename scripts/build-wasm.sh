#!/usr/bin/env bash
# Baut das WASM-Paket nach crates/papyros-wasm/pkg (Browser) und pkg-node (Node.js).
# Läuft im conix-Container: wasm-bindgen-cli und binaryen kommen aus conix.toml.
#
# Vor dem Build wird geprüft, dass die wasm-bindgen-CLI exakt zu der in Cargo.lock
# gepinnten Version passt (crates/papyros-wasm/Cargo.toml: `wasm-bindgen = "=0.2.x"`).
# conix.toml kommt aus nixpkgs-unstable und pinnt keine Version: driftet die CLI,
# schreibt `wasm-bindgen` ein Paket, das der Browser/Node mit „it looks like the
# Rust project used to create this wasm file was linked against a different version
# of wasm-bindgen“ ablehnt. Lieber vorher klar abbrechen als ein kaputtes pkg/ hinterlassen.
#
#   ./scripts/build-wasm.sh           # Version prüfen und bauen
#   ./scripts/build-wasm.sh --check   # nur die Versionsprüfung
#
# PAPYROS_CARGO_LOCK überschreibt den Pfad der Lockfile (nur für die Tests).
set -euo pipefail
cd "$(dirname "$0")/.."

LOCK=${PAPYROS_CARGO_LOCK:-Cargo.lock}

# Version des Pakets `wasm-bindgen` aus der Lockfile.
# Der Vergleich ist exakt, damit nicht `wasm-bindgen-macro`, `wasm-bindgen-futures`
# oder `wasm-bindgen-cli-support` erwischt werden; `[[package]]` setzt den Namen
# zurück, damit die Version nur zum vorangehenden Block gehört.
version_aus_lock() {
  awk -F'"' '
    /^\[\[package\]\]/ { name = "" }
    /^name = /          { name = $2 }
    /^version = /       { if (name == "wasm-bindgen") { print $2; exit } }
  ' "$1"
}

# Bricht ab, wenn die CLI fehlt oder eine andere Version meldet als die Lockfile.
pruefe_version() {
  if [ ! -f "$LOCK" ]; then
    echo "✗ $LOCK nicht gefunden – bitte aus der Projektwurzel ausführen" >&2
    return 1
  fi
  local erwartet
  erwartet=$(version_aus_lock "$LOCK")
  if [ -z "$erwartet" ]; then
    echo "✗ in $LOCK steht kein Paket `wasm-bindgen` – Lockfile neu erzeugen (cargo update -p wasm-bindgen)" >&2
    return 1
  fi
  local meldung
  if ! meldung=$(wasm-bindgen --version 2>/dev/null); then
    echo "✗ `wasm-bindgen --version` schlug fehl – ist die CLI installiert?" >&2
    echo "  erwartet: $erwartet (aus $LOCK)" >&2
    echo "  nachinstallieren: cargo install wasm-bindgen-cli --version $erwartet --locked" >&2
    return 1
  fi
  local gefunden=${meldung##* }
  if [ "$gefunden" != "$erwartet" ]; then
    echo "✗ wasm-bindgen-CLI passt nicht zu Cargo.lock – Build abgebrochen" >&2
    echo "  Cargo.lock:             $erwartet" >&2
    echo "  wasm-bindgen --version: $gefunden" >&2
    echo "  Die CLI muss exakt zur Bibliothek passen, sonst lädt das JS-Paket nicht." >&2
    echo "  Abhilfe im Container:" >&2
    echo "    cargo install wasm-bindgen-cli --version $erwartet --locked" >&2
    echo "    export PATH=\"\$HOME/.cargo/bin:\$PATH\"" >&2
    echo "  (conix.toml pinnt bewusst nichts: nixpkgs-unstable liefert die Version, die es gerade gibt.)" >&2
    return 1
  fi
  echo "✓ wasm-bindgen $gefunden passt zu Cargo.lock"
}

pruefe_version

if [ "${1:-}" = "--check" ]; then
  exit 0
fi
if [ -n "${1:-}" ]; then
  echo "✗ unbekannte Option \`$1\` – erlaubt: --check" >&2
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
