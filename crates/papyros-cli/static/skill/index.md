---
name: papyros
description: Author, style, validate, and render print-ready PDF/SVG documents with Papyros (`.ppr` Markdown + Svelte-like components + CSS -> PDF/A, PDF/UA-1, ZUGFeRD/Factur-X/XRechnung, QR/barcode/matrix codes). Use when creating or editing `.ppr` files or `.papyros` projects, or when running the `papyros` CLI.
---

# Papyros

Papyros builds print-ready PDFs and SVGs from **Markdown, components and CSS** in `.ppr` files. You put data in and get PDF or SVG out, with no LaTeX. Every document is a component, and components compose with `<slot/>`.

## Start

```sh
papyros init                      # list the project templates
papyros init invoice my.papyros   # create a project from a template
papyros build my.papyros          # -> my.papyros/.out/*.pdf
papyros check my.papyros --strict # validate; warnings fail
papyros std                       # list the std/ components and their props
```

## Project layout

A single `.ppr` file can be built on its own. Larger documents use a project folder:

```
my-doc.papyros/
├── +document.ppr      # entry point: frontmatter, styles, composition
├── comp/*.ppr         # local components (`use: comp/*.ppr`)
├── assets/*           # images, SVGs, CSV files, attachments
├── data.json          # sample data (`data: data.json`)
└── .out/              # rendered PDFs / SVGs
```

## Minimal document

```html
---
title: Hello
lang: de
use: std/paper/a4
props:
  name: string = "Welt"
---
<A4>
  # Hallo, {name}!

  Markdown, components and CSS -> PDF.
</A4>
```

## Topics

Read a topic with `papyros skill <topic>`:

| Topic | Contents |
|---|---|
| `syntax` | Frontmatter, prop types, expressions, filters, control flow, built-in tags |
| `css` | Scoped print CSS, `@page`, supported layout properties |
| `std` | Standard library overview (`std/paper`, `std/norm`, `std/comp`) |
| `codes` | QR codes, 1D barcodes (EAN, GS1-128, ITF-14, …) and matrix codes (DataMatrix, Aztec, PDF417) |
| `einvoice` | Invoices, VAT categories, ZUGFeRD / Factur-X / XRechnung, PDF/A-3 |
| `typst-escape` | The `<typst>` escape hatch and when to avoid it |
| `security` | Sandbox mode, limits and timeouts for untrusted templates |
| `cli` | Full CLI reference |

After `papyros skill --install DIR`, every topic is also a file next to this one (`<topic>.md`).

## Rules of thumb

- Prefer `std/` components and built-in tags over `<typst>`. They work in sandbox mode and stay stable across Typst versions.
- Run `papyros check --strict` after every edit. Warnings point at real layout or data problems.
- Use `papyros schema` to get a JSON Schema for the `props` a project declares, for example to validate data.
