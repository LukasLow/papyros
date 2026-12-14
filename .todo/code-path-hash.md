# Virtual code files: hash instead of hex JSON in the path

**Status:** deferred; not possible with the current architecture.

## Goal
Make the virtual paths `/__pp_code/<kind>/<hex-json>.<ext>` shorter (a hash plus a lookup table) so that large payloads, such as long PDF417 texts, do not produce extremely long paths.

## Why it does not work today
- Typst is pure. Component code can pass data to Rust only through the **file path** of `std.read` / `std.image`. There is no side channel through which Typst could register a table entry.
- The path is generated in Typst (`__pp_code_src` in `crates/papyros/src/prelude.typ`) and resolved in Rust (`codes::render_virtual_code`). A hash would need the payload to be known up front on the Rust side, which only holds for static values, not for `{expr}` values computed at runtime.

## Possible ways
- A Typst plugin (WASM) that renders the codes directly. This replaces the path trick entirely but means a large rebuild.
- A two-pass compile: the first pass collects paths, the second uses hashes. This doubles the compile time.
