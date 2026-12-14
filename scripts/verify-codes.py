#!/usr/bin/env python3
"""Decode papyros-generated codes with an independent reader (zxing-cpp).

Usage:
    cargo run -p papyros --example code-samples -- target/code-samples
    python3 scripts/verify-codes.py target/code-samples

Requirements: `pip install zxing-cpp pillow` and `rsvg-convert` (librsvg) on PATH.
Exit code 1 if any sample does not decode to its expected text.
"""
import os
import subprocess
import sys
import tempfile

import zxingcpp
from PIL import Image


def unescape(s: str) -> str:
    out, i = [], 0
    while i < len(s):
        if s[i] == "\\" and i + 1 < len(s):
            nxt = s[i + 1]
            if nxt == "x":
                out.append(chr(int(s[i + 2 : i + 4], 16)))
                i += 4
                continue
            out.append({"n": "\n", "r": "\r", "t": "\t", "\\": "\\"}.get(nxt, nxt))
            i += 2
            continue
        out.append(s[i])
        i += 1
    return "".join(out)


def rasterize(svg: str, png: str) -> None:
    subprocess.run(["rsvg-convert", "-z", "8", "-b", "white", "-o", png, svg], check=True)


def main() -> int:
    d = sys.argv[1] if len(sys.argv) > 1 else "target/code-samples"
    failures = 0
    with open(os.path.join(d, "expected.tsv"), encoding="utf-8") as f, tempfile.TemporaryDirectory() as tmp:
        for line in f:
            if not line.strip():
                continue
            name, fmt, expected = line.rstrip("\n").split("\t", 2)
            expected = unescape(expected)
            png = os.path.join(tmp, name + ".png")
            rasterize(os.path.join(d, name), png)
            img = Image.open(png).convert("L")
            kwargs = {"text_mode": zxingcpp.TextMode.Plain}
            if hasattr(zxingcpp, "EanAddOnSymbol"):
                kwargs["ean_add_on_symbol"] = zxingcpp.EanAddOnSymbol.Read
            results = zxingcpp.read_barcodes(img, **kwargs)
            got = [(r.format.name, r.symbology_identifier, r.text, r.bytes) for r in results]
            ok = False
            shown = got[0][2] if got else "<nothing decoded>"
            for fmt_name, sym, text, raw in got:
                # GS1 / AIM: compare symbology identifier + raw bytes when expected starts with "]"
                candidate = (sym + raw.decode("latin-1")) if expected.startswith("]") else text
                if fmt_name.lower().startswith(fmt.lower()) and candidate == expected:
                    ok = True
                    shown = candidate
            status = "ok  " if ok else "FAIL"
            if not ok:
                failures += 1
            print(f"{status} {name:22s} {fmt:11s} {shown[:60]!r}" + ("" if ok else f"  expected {expected[:60]!r}"))
    print(f"\n{failures} failure(s)")
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
