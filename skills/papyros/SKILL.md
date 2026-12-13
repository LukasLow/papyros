---
name: papyros
description: Author, style, validate, and render print-ready PDF/SVG documents with Papyros (`.ppr` Markdown + Svelte-like components + CSS -> PDF/A, PDF/UA-1, ZUGFeRD/XRechnung, QR/Barcode/Matrix codes). Use when creating or editing `.ppr` files, `.papyros` projects, or running the `papyros` CLI.
---

# Papyros Document Authoring Guide

Papyros builds print-ready PDFs and SVGs from **Markdown + Components + CSS** (`.ppr` files) — data in, PDF/SVG out, with zero LaTeX. Everything is a component with `<slot/>`.

## 1. File & Project Layout

A standalone `.ppr` file works directly, or organize a project folder `my-doc.papyros/`:

```
my-doc.papyros/
├── +document.ppr      # Entry point (frontmatter, styles, composition)
├── comp/*.ppr         # Local components (`use: comp/*.ppr`)
├── assets/*           # SVGs, PNGs, CSVs (`<svg src="..."/>`, `<img src="..."/>`, `<attach src="..."/>`)
├── data.json          # Sample data (`data: data.json`)
└── .out/              # Rendered PDFs / SVGs
```

## 2. Frontmatter (`--- ... ---`)

```yaml
---
title: Invoice RE-2026-001
author: Studio GmbH
description: Electronic invoice
keywords: [invoice, zugferd]
date: 2026-12-13
lang: de                     # `en` (default) or `de` (controls date, num, eur, currency, percent filters)
pdf-standard: [a-3b, ua-1]   # Optional: 1.4..2.0, a-1b..a-4e, ua-1
tagged: true                 # Optional: Tagged PDF accessibility tree (default: true)
data: sample.json            # Optional default JSON data
output: "Invoice-{number}"   # Optional output filename template (batch builds)
numbering: true              # Optional heading & page numbering (or `"1.1"`)
citation-style: apa          # Optional: apa, ieee, iso-690, harvard, chicago, or .csl path
use:
  - std/norm/din5008-invoice
  - comp/*.ppr
props:
  number: string
  date: date
  items: [{ text: string, qty: number = 1, unit: string?, price: number }]
---
```

Prop types: `string`, `number`, `int`, `bool`, `length`, `color`, `date`, `content`, `path` (`image`/`file`), `any`, `[T]` (`list`), `{ field: T }` (`object`). Add `?` for optional (`string?`), `= value` for defaults.

## 3. Core Syntax & Built-in Elements

- **Expressions (Python-like)**: `{customer.name}`, `{f"Nr. {number}"}`, `{"yes" if ok else "no"}`, `[x * 2 for x in xs if x > 0]`, `sum(...)`, `len(...)`, `round(...)`, `floor(...)`, `min(...)`, `max(...)`, `enumerate(...)`, `range(...)`, `has_slot()`, `has_slot("name")`.
- **Filters**: `eur`, `currency("USD")`, `num`, `percent`, `date`, `upper`, `lower`, `round`, `default("–")`, `join(", ")`, `str`, `lines`.
- **Control Flow**: `{#if cond}...{:else if cond2}...{:else}...{/if}`, `{#each items as item, i}...{/each}`, `{@let total = ...}`.
- **Built-in Tags (no `<typst>` needed — all `SecurityPolicy::strict()` safe!)**:
  - `<comp class="..." style="...">...</comp>` — block on its own line, inline inside prose; supports `slot="name"`.
  - `<slot/>`, `<slot name="header"/>`, `<slot name={expr}/>` — slot insertion inside components.
  - `<Header page="first|rest|even|odd|left|right|all">`, `<Footer ...>`, `<Background ...>`, `<Foreground ...>` — page-typed running headers, footers, and layers (`page`/`pages` formatted, `page_num`/`page_count` numeric).
  - Native tables: `<table>`, `<thead>` (with `repeat` for multi-page header repeat), `<tbody>`, `<tfoot>`, `<tr>`, `<th width="..." colspan="..." rowspan="...">`, `<td>`, styled via CSS (`table-columns`, `column-align`, `tr:nth-child(even|odd)`).
  - `<img src="logo.png" width="24mm" height="24mm" fit="contain|cover|stretch" alt="Logo"/>` — raster/SVG image (static or `{expr}`).
  - `<svg src="icon.svg" width="12mm" alt="Icon"/>` or inline `<svg>...</svg>` (`currentColor` follows text color).
  - `<attach src="data.csv" name="data.csv" mime="text/csv" relationship="source|data|alternative|supplement" description="Raw data"/>` — PDF/A-3 file attachment (`std.pdf.attach`).
  - `<Include src="chapters/*.ppr"/>`, `<br/>`, `<hr/>`.

## 4. Scoped Print CSS

- `:root { --accent: #1d4e89; --text: #111827; --muted: #6b7280; --surface: #f8fafc; --border: #e5e7eb; --radius: 2mm; }`
- `@page { size: a4; margin: 20mm; }` and `@page :first`, `@page :left`, `@page :right`.
- `.class` in `<style>` is **file-local**; `.css` files imported via `use:` are global.
- Supported layout: `display: grid | flex | block | inline | none`, `grid-template-columns`, `grid-template-rows`, `gap`, `justify-content`, `align-items`, `flex-wrap`, `position: absolute | fixed`, `top/right/bottom/left`, `transform: rotate(...) / scale(...)`, `columns: 2`, `break-before: page`, `break-inside: avoid`.

## 5. Standard Library (`std/`)

Run `papyros std` for the full live listing with all prop signatures.

- **`std/paper/`**: `a3`, `a4`, `a5`, `a6`, `a7`, `dl`, `letter`, `legal`, `postcard`, `business-card`, `slides`, `flyer-third`, `flyer-half`, `flyer-quarter`, `trifold-wrap`, `trifold-z`, `bifold`, `cards-sheet`.
- **`std/norm/`**: `us-letter`, `report`, `thesis`, `din5008-a`, `din5008-b`, `din5008-invoice`.
- **`std/comp/`**: `callout`, `checklist`, `figure`, `key-value`, `line-items`, `bank-details`, `signature`, `letter-footer`, `letter-infoblock`, `german-letterwindow`, `fold-marks`, `title-page`, `toc`, `list-of-figures`, `bibliography`, `page-number`, `page-break`, `spacer`.
- **`std/qr/`**: `qr-code`, `link`, `girocode`, `wifi`, `vcard`, `email`, `phone`, `sms`, `event`, `geo`.
  - Styling: `color`, `background`, `gradient={["#f59e0b", "#1d4e89"]}`, `gradient_angle={45}`, `eye_color="var(--accent)"`, `eye_dot_color`, `shape="square|rounded|dots|classy"`, `eye_style="square|rounded|circle"`, `logo="assets/logo.svg"` or `<slot/>` center emblem (auto ECC `H` + cutout), `frame="none|card|badge"`, `label`.
- **`std/barcode/`**: `barcode`, `ean13`, `ean8`, `code128`, `code39`, `itf`, `isbn`, `issn` (auto check-digit + HRI text).
- **`std/matrix/`**: `matrix-code`, `datamatrix`, `gs1-datamatrix`, `aztec`, `pdf417`.

## 6. E-Invoicing (ZUGFeRD 2.3 / Factur-X / XRechnung 3.0) & PDF/A

```html
---
title: Rechnung RE-2026-042
date: 2026-12-13
pdf-standard: [a-3b, ua-1]
use: std/norm/din5008-invoice
---
<din5008-invoice
  number="RE-2026-042"
  date="2026-12-13"
  girocode={true}
  zugferd="xrechnung"
  buyer_reference="991-12345-67"
  sender={{ "name": "Studio GmbH", "street": "Hauptstr. 1", "city": "10115 Berlin", "email": "billing@studio.de", "iban": "DE89370400440532013000", "bic": "COBADEFFXXX", "tax_id": "DE123456789" }}
  customer={{ "name": "Kunde AG", "street": "Marktplatz 5", "city": "80331 München" }}
  items={[{ "text": "Beratung", "qty": 4, "unit": "Std.", "price": 125.0 }]}
/>
```

Setting `zugferd={true}` (`"en16931"`), `"basic"`, `"minimum"`, `"basic-wl"`, or `"xrechnung"` embeds `factur-x.xml` (`AFRelationship: Alternative`) and automatically enables **PDF/A-3b**.

## 7. CLI Reference

```sh
papyros build project.papyros                          # Render PDF to .out/
papyros build project.papyros --format svg -o out/     # Render SVGs
papyros build project.papyros --data rows.jsonl        # Batch render (or `-d -` for stdin)
papyros build project.papyros --pdf-standard a-3b,ua-1 # Enforce PDF/A-3b + PDF/UA-1
papyros build project.papyros --no-tagged              # Disable Tagged PDF
papyros build project.papyros --attach raw.csv         # Attach file(s) to PDF
papyros build project.papyros --safe --strict          # Multi-tenant sandbox + fail on warnings
papyros check project.papyros --strict                 # Validate without writing output
papyros watch project.papyros                          # Live preview server
papyros fmt project.papyros                            # Format .ppr files (`--check` for CI)
papyros schema project.papyros                         # Export props JSON Schema
papyros pack / unpack                                  # Archive / extract .papyros bundles
papyros std                                            # List all std/ components & props
papyros skill [--install DIR]                          # Print or install this SKILL.md
```
