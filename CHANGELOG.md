# Changelog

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
