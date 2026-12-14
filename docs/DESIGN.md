# papyros – Design

> Build documents like Svelte components. Data in, PDF out.
> CLI, Rust library, WebAssembly, and Language Server — one core.

## 1. Core Idea

| Concept | What it is |
|---|---|
| `.ppr` | A papyros file: Markdown + `<comp>` elements + expressions + `<style>` |
| `name.papyros/` | A project as a **directory** bundle |
| `name.papyros` (file) | The same project **packed as a single Zip archive** — for sharing, WASM, or APIs |

A single `.ppr` file can also be compiled standalone (`papyros build letter.ppr`).

Under the hood: `.ppr` -> (papyros compiler) -> Typst source -> (Typst engine) -> PDF / SVG.
Typst is an implementation detail; users write papyros (math formulas use Typst math, and `<typst>` is an explicit escape hatch).

### Why Markdown — but not *only* Markdown

Markdown excels at **prose** (headings, emphasis, lists, tables), where HTML is verbose. For **layout and styling** (alignment, spacing, borders, typography), Markdown offers nothing. Therefore:

- **Prose** -> Markdown
- **Styling & layout** -> a single HTML-like element: `<comp>` + CSS (including CSS variables `var(--...)`)
- **Reuse** -> components in `comp/` (and built-in `std/` components)

### Design Principles

1. **Tolerant parser, strict tag pairs.** `<` opens a tag only when followed by a valid name (`<comp`, `<Logo`, `<slot`...); `a < b` in prose stays text. Component calls are case-insensitive (`<din5008-b>` or `<Din5008B>`), while opening and closing tags must match exactly (`<a4>...</a4>`).
2. **No blank-line rule.** Markdown works everywhere inside `<comp>` and components. Indented text never turns into a code block (code blocks always use ```` ``` ````).
3. **In-memory sandbox (`MemoryWorld`).** The compiler core never accesses the host filesystem, shell, or network; all inputs live in an in-memory map `path -> bytes`. *(Note for multi-tenant servers: `<typst>` and large loops can still consume CPU/RAM or read files within the same bundle via `std.read`, so servers should enforce process/memory/time limits.)*
4. **Actionable diagnostics** with file, line, and suggestions (`did you mean <Logo>?`).
5. **Everything is a component with `<slot/>`** (including named slots) — no separate `layout:` concept.
6. **English by default.** CLI, diagnostics, documentation, and generic `std/` components default to English (`lang: en`). Region-specific standards like `std/norm/din5008-*` explicitly declare `lang: de`.

## 2. Project Structure: Explicit Over Magic

```
my-proposal.papyros/
├── +document.ppr        Entry point — imports, props, and composition
├── sample.json          Default/sample data (`data:` in frontmatter)
├── comp/                 Any folder name — imported explicitly via `use:`
│   ├── Logo.ppr         -> <Logo/>
│   └── title-page.ppr   -> <TitlePage/>
├── chapters/            Included via <Include src="chapters/*.ppr"/>
├── assets/
├── fonts/
├── references.bib
└── .out/                Default output folder
```

Rules:
- **One special entry filename:** `+document.ppr` declares `use:`, `data:`, `props:`, `lang:`, `output:` and composes components.
- **No magic directories** (except the reserved `std/` prefix). Import explicitly with `use:`:
  ```yaml
  use:
    - comp/*.ppr          # Components (filename -> tag name)
    - fonts/*.ttf        # Fonts
    - style.css          # Global styles
    - references.bib     # Bibliography
    - std/norm/report    # Standard library
  ```
- **File extensions determine role:** `.ppr` component, `.css` global styles, `.ttf`/`.otf` font, `.bib`/`.yml` bibliography. Unknown extensions are errors.
- **Case-insensitive paths & tolerant keys:** File paths match case-insensitively (`src="Assets/Logo.PNG"` matches `assets/logo.png`). Prop/attribute keys match across `snake_case`, `kebab-case`, and `camelCase`.

## 3. Anatomy of a `.ppr` File

```ppr
---
use: std/norm/report
lang: en
props:
  title: string
  subtitle: string = ""
  logo: bool = true
---
<style>
:root { --accent: #0f766e; }
.sub { color: var(--muted); font-style: italic; }
</style>

<Report title={title}>
  {#if logo}<Logo width="3cm"/>{/if}

  # {title}

  <comp class="sub">{subtitle}</comp>
</Report>
```

Three optional sections:
1. **Frontmatter** (`---` ... `---`, YAML): `use:`, `lang:`, `data:`, `output:`, `props:`, metadata (`title`, `author`, `description`, `keywords`, `date`, `numbering`, `citation-style`).
2. **`<style>`** (anywhere in the file).
3. **Body**: Markdown with `<comp>`, components, control flow, and expressions.

## 4. Content Syntax

- **Markdown (CommonMark + GFM tables/strikethrough/task lists)** works inside `<comp>` and components.
- **`<comp>`**: block on its own line (`<div>`), inline within a sentence (`<span>`). Supports static and dynamic `class` and `style`.
- **Math (Typst math)**: inline `$d = 0$`, display `$$ E = m c^2 $$`.
- **Expressions `{...}` (Python-like)**:
  - Logic & comparisons: `and`, `or`, `not`, `in`, `not in`, `==`, `!=`, `<`, `<=`, `>`, `>=` (including chained comparisons `0 < x <= 10`)
  - Conditionals: `a if cond else b`
  - Arithmetic: `+`, `-`, `*`, `/`, `//`, `%`, `**`
  - Data structures: lists, list comprehensions `[x * 2 for x in xs if x > 0]`, dicts, indexing/slicing
  - f-strings: `f"Invoice #{number}"`
  - Builtins: `len`, `sum`, `min`, `max`, `abs`, `round`, `int`, `float`, `str`, `bool`, `sorted`, `reversed`, `range`, `enumerate`, `any`, `all`, `has_slot`, `sqrt`, `sin`, `cos`, `tan`, `floor`, `ceil`, `log`, `ln`, `exp`, `pow`, `pi`
  - Filters (`|`): `eur`, `currency`, `num`, `percent`, `date`, `upper`, `lower`, `round`, `default`, `join`, `str`, `lines`
- **Localization (`lang`)**: defaults to `en` (`1,234.50`, `$1,234.50`, `12%`, `December 6, 2026`). Setting `lang: de` formats German numbers, currencies, and dates (`1.234,50`, `1.234,50 €`, `12 %`, `06.12.2026`). The active language is also readable as `lang` in expressions.
- **Control flow (Svelte-like)**: `{#if ...}...{:else if ...}...{:else}...{/if}`, `{#each items as item, i}...{/each}`, `{@let total = ...}`.
- **Named slots**: `<comp slot="header">...</comp>` as direct children of a component call; `<slot name="header"/>`, dynamic `<slot name={expr}/>`, `<slot/>`, and `has_slot()` / `has_slot("name")` inside components.
- **Page headers, footers & layers**: `<Header>`, `<Footer>`, `<Background>`, and `<Foreground>` support per-page-type targeting via `page="first|rest|even|odd|left|right|all"` (or `skip-first`), merge cleanly within a scope, and expose `page`/`pages` (formatted) plus numeric `page_num`/`page_count`.
- **QR codes (`std/qr/*`)**: zero-dependency pure-Rust ISO/IEC 18004 vector QR codes (`std/qr/qr-code`, `link`, `girocode`, `wifi`, `vcard`, `email`, `phone`, `sms`, `event`, `geo`) with colors/theme tokens, linear gradients (`gradient`, `gradient_angle`), module & finder eye shapes (`square`, `rounded`, `dots`, `classy`, `circle`), center logo (`logo` / `<slot/>`) with automatic ECC `H` and cutout, plus optional `girocode={true}` in `std/comp/bank-details` and `std/norm/din5008-invoice`.
- **1D Barcodes (`std/barcode/*`) & 2D Matrixcodes (`std/matrix/*`)**: zero-dependency pure-Rust vector SVG generators served via `/__pp_code/` — 1D (`barcode`, `ean13`, `ean8`, `code128`, `code39`, `itf`, `isbn`, `issn` with check-digit validation/auto-completion and selectable HRI text) and 2D (`matrix-code`, `datamatrix`, `gs1-datamatrix`, `aztec`, `pdf417`).
- **PDF/A, PDF/UA-1 & PDF/A-3 E-Invoicing (ZUGFeRD / Factur-X / XRechnung 3.0)**: PDF conformance (`pdf-standard: a-2b | a-3b | ua-1 | [a-3b, ua-1]`, `tagged: true | false`) in frontmatter, Rust API (`Options`), CLI (`--pdf-standard`, `--tagged`/`--no-tagged`, `--attach`), and WASM (`setPdfStandards`, `setTagged`, `addAttachment`, `zugferdXml`); declarative `<attach>` element lowering to `std.pdf.attach`; pure-Rust UN/CEFACT CII XML generator integrated into `std/norm/din5008-invoice` via `zugferd={true | "en16931" | "basic" | "basic-wl" | "minimum" | "xrechnung"}`. The generator auto-enables PDF/A-3b and embeds `factur-x.xml` (`xrechnung.xml` for XRechnung) together with the Factur-X XMP metadata. EN 16931/XRechnung business rules are checked before rendering, totals are computed in integer cents (`codes/invoice.rs`, shared with `line-items` via `invoice_totals`), and the output is validated in CI with Mustang-CLI (`scripts/validate-einvoices.sh`).
- **Native tables**: both Markdown tables and HTML-style `<table>` / `<thead>` / `<tbody>` / `<tfoot>` / `<tr>` / `<th>` / `<td>` (with `{#each}`/`{#if}` rows, `colspan`/`rowspan`, repeated headers on page breaks via `repeat`, column widths via `table-columns`/`grid-template-columns` or `<th>` `width`, `column-align`, and zebra striping via `tr:nth-child(even|odd)`).
- **Escape hatch**: `<typst>...</typst>`.

## 5. Styles, Print Scoping & Theme Tokens

- Standard CSS property names (`font-size`, `margin`, `padding`, `border`, `border-radius`, `width`, `height`, `max-width`, `max-height`, `overflow`, `columns`, `break-before`, `break-inside`, `display: grid / flex`, `grid-template-columns`, `grid-template-rows`, `flex-wrap`, `position: absolute / fixed` with runtime page-edge resolution, `heading-numbering` on `body`, styled `<hr>`, `transform: rotate(...) / scale(...)`, etc.). Unknown properties raise errors.
- Selectors: `:root`, `body`, elements (`h1`..`h6`, `p`, `table`, `thead`, `tbody`, `tfoot`, `tr`, `th`, `td`, `tr:nth-child(even|odd)`, `li`, `a`, `code`, `blockquote`, ...), `.class`, `.class element`, `@page` (`:first`, `:left`, `:right`).
- Scoping: `.class` rules inside `<style>` are file-local; `.css` files imported via `use:` are global; element rules and `@page` cascade through the subtree.
- Built-in theme tokens (`--accent`, `--text`, `--muted`, `--surface`, `--border`, `--radius`, etc.) overrideable via `:root`.

## 6. Academic Features

- Citations `[@key, p. 12]` with `.bib` / Hayagriva `.yml` and `citation-style: apa | ieee | iso-690 | harvard | chicago` or custom `.csl`
- Cross-references `@sec-intro`, `@fig-x`, `@eq-x`
- `<toc/>`, `<list-of-figures/>`, `<bibliography/>`, `<figure/>`, footnotes `[^1]` / `^[inline]`

## 7. APIs, Fonts & Tooling

- **Rust (`papyros`)**:
  - `Project::open`, `from_files`, `from_zip`, `from_source`
  - `Project::prepare` / `into_prepared` / `prepare_with_fonts` / `into_prepared_with_fonts` (`Prepared` caches AST + `FontBook`)
  - `Project::props`, `props_json`, `props_json_schema` (JSON Schema Draft 2020-12)
  - `CompiledDocument` (single compile -> PDF, SVG, extracted text, warnings)
  - Optional Cargo feature `embedded-fonts` (enabled by default; disable with `--no-default-features`) + `FontCatalog` for eager or lazy on-demand font loading
  - `papyros::fmt::format_source` for idempotent `.ppr` formatting
- **WASM (`papyros-wasm`)**:
  - `render`, `renderSource`, `renderZip`, `renderSvg`, `renderSourceSvg`, `renderZipSvg`, `check`, `props`, `propsSchema`, `typstSource`, `formatSource`
  - Reusable `Prepared` class (AST & font cache across renders)
  - Structured `.diagnostics` array on errors (`{ severity, file, line, message, hints }`)
  - Optional `embedded-fonts` Cargo feature
- **CLI (`papyros-cli`)**: `build`, `check`, `watch`, `new`, `pack`, `unpack`, `schema`, `fmt`, `lsp`, `std`
- **LSP (`papyros-lsp` + `editors/vscode`)**: live diagnostics, completion (props, `std/` imports, components, component attributes, CSS classes, filters, prop types), hover, go-to-definition, and formatting.

## 8. Architecture

```
crates/
├── papyros/        Core: front -> parse -> markdown -> css -> expr -> codegen -> Typst -> PDF/SVG, schema, fmt
│   └── std/        Embedded standard library (.ppr via build.rs)
├── papyros-lsp/    Language Server Protocol (JSON-RPC 2.0 over stdio)
├── papyros-cli/    CLI binary `papyros` (build, check, watch, new, pack, unpack, schema, fmt, lsp, std)
└── papyros-wasm/   wasm-bindgen bindings + browser playground (demo/index.html)
```

## CLI layout: one file per concern

`crates/papyros-cli/src/args-<command>.rs` holds everything about `papyros <command>`: the argument definition, the execution and its helpers. The flags shared by `build` and `check` live in `compile-flags.rs`. Static content is stored as real files under `crates/papyros-cli/static/`, and `build.rs` embeds them:

- `static/skill/index.md` is the output of `papyros skill`; `static/skill/<topic>.md` is the output of `papyros skill <topic>`.
- `static/init/<name>/` is the project template for `papyros init <name>`. A new template is a new folder, with no code change.
