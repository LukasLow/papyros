#!/bin/sh
# Baut die Beispielbriefe und legt sie als SVG in assets/ ab.
# Aufruf im conix-Container: sh example-papyrospitch/demo/bilder.sh
set -e
cd "$(dirname "$0")"
../../target/release/papyros build abholung.prs --data kunden.jsonl
mkdir -p ../assets
i=1
for name in "Mara Lind" "Jonte Berg" "Kim Adler"; do
  pdftocairo -svg ".out/Abholung-$name.pdf" "../assets/brief-$i.svg"
  # Ausschnitt oben links (470 x 490 pt) für die Detailansichten
  sed -E '1,3s/width="[0-9.]+(pt)?" height="[0-9.]+(pt)?" viewBox="[^"]+"/width="470pt" height="490pt" viewBox="0 0 470 490"/' \
    "../assets/brief-$i.svg" > "../assets/brief-$i-oben.svg"
  i=$((i + 1))
done