# Changelog

## 0.0.5 – 2026-12-26

### Bugfixes
- **Windows path & LSP URI handling:** Strip the leading `/` before Windows drive letters in `papyros-lsp` `uri_to_path()` (fixing `file:///C:/…` and `file:///c%3A/…` URIs), recognize trailing `\` in CLI `-o` directory detection, and enforce LF line endings via `.gitattributes` (fixing Windows snapshot and CLI tests).

### CI & Dependencies
- **Python e-invoice validation (no Java):** Replaced Java/Mustang (`scripts/validate-einvoices.sh`) with `scripts/validate-einvoices.py` using `factur-x` and `saxonche` for PDF/A-3b & Factur-X XMP metadata, Factur-X XSD, EN 16931 CII Schematron, and KoSIT XRechnung 3.0.2 Schematron validation.
- **Dependencies & Actions:** Updated `libc` to `0.2.192`, `vscode-languageclient` to `12.0.0` (aligning `engines.vscode` to `^1.91.0`), and GitHub Actions (`actions/checkout@v7`, `actions/setup-node@v7`, `actions/setup-python@v7`, `actions/cache@v6`).

## 0.0.4 – 2026-12-26

### Features
- **Transparent page background (`@page { background: transparent; }`):** Made `transparent` and `none` case-insensitive in `css::color()`, mapped zero-alpha colors (`rgba(..., 0)`, `#rrggbb00`) to Typst `fill: none` (keeping transparent PDFs valid under PDF/A-1b and removing the white background rectangle in SVG output for PDF/SVG overlays), properly cascaded `background: transparent` / `background-image: none` over earlier `@page { background-image: ... }` rules, added a checkerboard canvas behind pages in `papyros watch`, and documented transparent pages in `papyros skill css`.

### Bugfixes
- **Empty `display: flex` with `justify-content`:** Guarded empty flex containers (`cells.len() == 0`) in codegen so `justify-content: flex-end | center | space-between | space-around | space-evenly` no longer crashes Typst with a negative array repeat count.
- **Dynamic `class={expr}` layout cascade:** Preserved all dynamic classes sharing identical layout rules using combined `or` conditions while keeping exact CSS cascade order for interleaved layouts.
- **`papyros watch` warnings banner:** Fixed the inverted `hatFehler` condition in the live-preview UI so compiler warnings are shown after successful builds.
- **Unitless `cmyk(c, m, y, k)` colors:** Emitted Typst percentage ratios (`std.cmyk(0%, 80%, 100%, 0%)`) instead of invalid bare floats in `css::color()`, and fixed `css::color_hex()` scaling for `0..=1` CMYK channels.
- **Formatter nested Markdown lists:** Preserved relative sub-item indentation for nested Markdown lists inside indented block tags (`<A4>`, `<comp>`, `{#if}`, `{#each}`) in `papyros fmt`.

### CI & Packaging
- **GitHub Actions release automation:** Added `.github/workflows/release.yml` using crates.io Trusted Publishing (OIDC) to publish all workspace crates and create tagged GitHub Releases automatically.
- **Windows & VS Code CI fixes:** Gated the Unix shell test in `papyros-wasm` with `#[cfg(unix)]` and removed the redundant `editors/vscode/.vscodeignore` conflicting with `package.json` `"files"`.

## 0.0.3 – 2026-12-25

- **Dependencies:** Upgraded `akku` from `0.0.2` to `0.0.3` with explicit minimal feature flags (`archive`, `fs`, `json`, `yaml` in the workspace; `cli`, `fs`, `http`, `json` in `papyros-cli`), dropping the transitive proc-macro dependency `akku-drive`.
- **Maintenance:** Added `.github/dependabot.yml` for `cargo` (`/` and `/fuzz`), `npm` (`/editors/vscode`), and `github-actions`.

## 0.0.2 – 2026-12-15

Bugfixes and usability improvements from real-world batch builds and multi-page document tests.

### Layout & components
- **`std/norm/din5008-invoice` / `std/comp/bank-details` (`girocode={true}`):** Fixed text and QR-code overlap in `grid-template-columns: 1fr auto` layouts. Blocks with only spacing/break properties (`margin`, `break-inside`) and blocks placed inside `auto` grid tracks no longer receive a synthetic `width: 100%` that crushes neighboring `fr` columns.
- **Dynamic `:root` CSS variables across components:** Document data bindings are now emitted before component definitions and dynamic `:root` tokens (such as `--accent: {accent_color}`) are evaluated into `__pp_theme` and resolved without colliding with component props (fixes `unknown variable 'accent_color'` in `std/comp/callout`).
- **`std/comp/letter-footer`:** Typed `columns` as `[string]`, added support for nested line arrays (`[[string]]`) and `{ title?, lines }` column objects, documented schemas in `papyros skill std`, and displayed list/object prop types in `papyros std`.

### Templates, tables & frontmatter
- **Block-level `{#each}` paragraphs:** Consecutive paragraphs rendered inside a block-level `{#each}` loop (e.g. inside `<din5008-b>`) are now cleanly separated instead of concatenated without a break, while inline `{#each}` loops remain inline.
- **Dynamic table columns (`{#each}` / `{#if}` in `<tr>`):** Table column counts are now computed dynamically at runtime when the first `<tr>` uses `{#each}` or `{#if}` (including `<tbody>`-only tables without `<thead>`), instead of collapsing to a single column.
- **Frontmatter YAML prop defaults:** Unquoted prop defaults containing `:` (e.g. `signer_name: string = "Im Auftrag: K. Meier"`, `sender: object = { name: "..." }`) and unquoted compound list/object defaults (`[string] = [...]`) now parse cleanly instead of being misread as nested YAML mappings.
- **HTML entities in text nodes:** Named entities (`&lt;`, `&gt;`, `&amp;`, `&nbsp;`, `&ndash;`, `&mdash;`, `&euro;`, German umlauts, …) and numeric entities (`&#…;`, `&#x…;`) are decoded in text and `<comp>` bodies while leaving code spans, code blocks, math, and escaped `\&…` untouched.
- **Inline `<svg>` interpolation:** `{expr}` placeholders inside inline `<svg>…</svg>` are now evaluated with XML escaping and automatic color-to-hex conversion, while preserving `<style>…</style>`, comments, and CDATA blocks.

## 0.0.1 – 2026-12-14

First tagged version, not yet published.

### Documents and language
- `.ppr`: Markdown, Svelte-like components, scoped print CSS → PDF/SVG, with Python-like expressions, filters and `{#if}`/`{#each}`.
- Standard library: paper formats, DIN 5008 letters (with `salutation`), thesis and report, invoices, QR codes, 1D barcodes and matrix codes.

### E-invoicing
- ZUGFeRD 2.3 / Factur-X / XRechnung 3.0 with the profiles MINIMUM, BASIC WL, BASIC, EN 16931 and XRECHNUNG. PDF/A-3b, Factur-X XMP metadata and `xrechnung.xml` / `factur-x.xml` are set automatically.
- The XML and the PDF use the same calculation, in integer cents (`invoice_totals`).
- Supported:
  - VAT categories S, Z, E, AE, K, G, O, L and M;
  - allowances and charges, prepaid amounts, cash discount (Skonto);
  - credit notes (381) and corrections (384);
  - payment means, including SEPA direct debit.
- EN 16931/XRechnung business rules are checked before rendering. All test invoices pass Mustang-CLI (PDF/A-3b, XMP, Schematron).

### Security
- Sandbox mode (`--safe`) with limits on pages, items per loop and a total iteration budget (nested loops, component calls, repetition), plus `--timeout` (exit code 124).
- Folder loading is capped at 500 files / 300 MB and warns at the limit.

### CLI
- Restructured with one file per command (`args-<command>.rs`).
- `papyros init`: templates under `static/init/` (new: `behoerdenantwort`). Without arguments it lists all templates, and the target defaults to `<template>.papyros`. Replaces `papyros new`.
- `papyros skill [topic]`: the agent guide is split into topics (`syntax`, `css`, `std`, `codes`, `einvoice`, `typst-escape`, `security`, `cli`). `--install` also writes the topic files.
- Colors follow `NO_COLOR` and switch off without a terminal.

### Tooling
- Language server with debouncing, VS Code extension based on `vscode-languageclient`, fuzz targets (`fuzz/`), CI workflow.

### Deferred (see `.todo/`)
- QR Kanji mode, hashed virtual code paths, rustfmt/clippy in CI.
