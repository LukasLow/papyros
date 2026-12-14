#!/usr/bin/env bash
# Validiert die E-Rechnungen (ZUGFeRD/Factur-X/XRechnung) mit Mustang-CLI:
# PDF/A-3b (veraPDF), Factur-X-XMP und EN-16931-/XRechnung-Schematron.
#
#   scripts/validate-einvoices.sh            # baut die Fälle mit target/debug/papyros und prüft sie
#   BUILD_ONLY=1 scripts/validate-einvoices.sh     # nur PDFs bauen (z. B. im Container)
#   VALIDATE_ONLY=1 scripts/validate-einvoices.sh  # nur prüfen (z. B. auf dem Host mit Java)
#
# Voraussetzungen: Java 17+, curl, ein gebautes CLI (`cargo build -p papyros-cli`).
set -euo pipefail
cd "$(dirname "$0")/.."

MUSTANG_VERSION=2.17.0
MUSTANG_SHA256=c4d5379b6209fe4a52878d634237e16d6ef1442d2a8bedbcec0b4eb7e3240507
CACHE="${MUSTANG_CACHE:-target/mustang}"
JAR="$CACHE/Mustang-CLI-$MUSTANG_VERSION.jar"
PAPYROS="${PAPYROS:-target/debug/papyros}"
OUT=target/einvoice-validation

mkdir -p "$CACHE" "$OUT"
if [ -z "${BUILD_ONLY:-}" ] && [ ! -f "$JAR" ]; then
  curl -sSfL -o "$JAR.part" "https://repo1.maven.org/maven2/org/mustangproject/Mustang-CLI/$MUSTANG_VERSION/Mustang-CLI-$MUSTANG_VERSION.jar"
  echo "$MUSTANG_SHA256  $JAR.part" | shasum -a 256 -c - >/dev/null
  mv "$JAR.part" "$JAR"
fi

projects=(scripts/einvoice-cases/*.papyros examples/zugferd-xrechnung.papyros examples/kleinunternehmer-rechnung.papyros)
fail=0
for p in "${projects[@]}"; do
  name=$(basename "$p" .papyros)
  if [ -z "${VALIDATE_ONLY:-}" ]; then
    "$PAPYROS" build "$p" -o "$OUT/$name.pdf" >/dev/null 2>&1 || { echo "✗ $name: build failed"; fail=1; continue; }
  fi
  [ -n "${BUILD_ONLY:-}" ] && { echo "• $name.pdf"; continue; }
  java -Xmx1g -jar "$JAR" --action validate --source "$OUT/$name.pdf" --no-notices >"$OUT/$name.report.xml" 2>/dev/null || true
  if grep -q '<summary status="valid"/>' <(tail -n 3 "$OUT/$name.report.xml"); then
    echo "✓ $name"
  else
    echo "✗ $name (siehe $OUT/$name.report.xml)"
    grep -o '<error[^>]*>[^<]*' "$OUT/$name.report.xml" | sed 's/<error[^>]*>/    /' | head -5 || true
    fail=1
  fi
done
exit $fail
