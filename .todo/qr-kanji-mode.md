# QR: Kanji mode

**Status:** deferred; not implemented, so nothing had to be removed.

## Goal
Encode Japanese text more compactly in QR codes: 13 bits per character in Kanji mode instead of 24 bits in byte mode (UTF-8).

## Context
- The QR engine is `crates/papyros/src/codes/qr.rs`. It currently supports numeric, alphanumeric and byte mode, with ECI for UTF-8.
- Kanji mode requires the **Shift_JIS** encoding (JIS X 0208). Rust's standard library has no such table, and a dependency (`encoding_rs`) would add about 1 MB to the WASM bundle.
- Without Kanji mode, Japanese text still works correctly in byte mode with ECI 26. Only the code gets larger.

## Approach for later
1. Generate a compact table (JIS X 0208 ↔ Unicode, about 7,000 entries) via `build.rs` from the Unicode mapping file `JIS0208.TXT`, or make it a cargo feature.
2. Extend mode segmentation: Kanji segments for runs of Shift_JIS double-byte characters in the ranges 0x8140–0x9FFC and 0xE040–0xEBBF.
3. Tests: compare against zxing-cpp (`scripts/verify-codes.py`).
