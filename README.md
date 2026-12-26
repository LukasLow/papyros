# papyros

Build documents like Svelte components — **Markdown + Components + CSS -> PDF**.
Data in, PDF or SVG out: as a Rust library, CLI, or WebAssembly. No LaTeX.

Everything in papyros is a **component with `<slot/>`** — paper sizes, document standards, and custom building blocks all work the same way. Component tags are case-insensitive (`<report>` or `<Report>`), while opening and closing tags must match exactly.

```ppr
---
use: std/norm/us-letter
props:
  name: string
---
<style>
:root { --accent: #1d4e89; }
.banner { text-align: center; font-size: 17pt; font-weight: bold; letter-spacing: 0.2em; color: var(--accent); }
</style>

<us-letter recipient={name} subject="Application Status">
  Hello {name},

  <comp class="banner">APPROVAL NOTICE</comp>

  Your application has been **approved**.
</us-letter>
```

## Install with Nix

The repo is a flake: `packages.default` is the `papyros` CLI, including the language server (`papyros lsp`).

```sh
# from a local checkout (e.g. a specific tag)
nix profile install "git+file://$PWD?ref=v0.0.4"
# from a private GitHub repo over SSH
nix profile install "git+ssh://git@github.com/LukasLow/papyros?ref=v0.0.4"
# try it without installing
nix run "git+file://$PWD" -- init invoice my.papyros
# update / remove
nix profile upgrade papyros
nix profile remove papyros
```

In a NixOS or home-manager config, add the flake as an input and use `inputs.papyros.packages.${system}.default` or `overlays.default`. `nix develop` opens a shell with the Rust toolchain, rust-analyzer, clippy and rustfmt.

## Quick Start

```sh
cargo build --release -p papyros-cli               # builds target/release/papyros
papyros init                                       # list templates (letter, invoice, behoerdenantwort, …)
papyros init letter my-letter.papyros              # create a project from a template
papyros build my-letter.papyros                    # -> my-letter.papyros/.out/my-letter.pdf
papyros build my-letter.papyros --format svg       # -> one SVG per page in .out/
papyros build my-letter.papyros -o report.pdf      # custom target (`-o -` = stdout, `-o dir` = batch)
papyros watch my-letter.papyros                    # live SVG preview at http://127.0.0.1:4242
papyros build invoice.papyros --data rows.jsonl    # batch render: one PDF per line
papyros build letter.papyros --data items.json     # JSON array [{...}, {...}] = one PDF per object
cat rows.jsonl | papyros build letter.papyros -d - # read data from stdin (JSON or JSONL)
papyros check letter.papyros --strict              # validate; treat warnings as errors (CI)
papyros build untrusted.papyros --safe             # sandbox: blocks user <typst>, math code, source reads; caps pages/loops; 60 s timeout
papyros build invoice.papyros --pdf-standard a-3b,ua-1  # PDF/A-2b/3b & PDF/UA-1 conformance (`--tagged` / `--no-tagged`)
papyros build report.papyros --attach raw.csv      # embed PDF/A-3 file attachments
papyros schema invoice.papyros                     # export declared props as JSON Schema
papyros fmt my-letter.papyros                      # format .ppr files (`--check` for CI)
papyros pack my-letter.papyros                     # pack directory into a single .papyros archive
papyros unpack my-letter.papyros                   # extract .papyros archive back to a directory
papyros std                                        # list all built-in std/ modules
papyros skill [topic]                              # AI agent guide: overview, or syntax, codes, einvoice, typst-escape, …
papyros skill --install .agents/skills             # install SKILL.md + topic files for agents
```

## Project Layout

```
my-project.papyros/
├── +document.ppr     Entry point – use:, data:, lang:, props:, and composition
├── comp/*.ppr        Custom components, imported with `use: comp/*.ppr`
├── chapters/*.ppr    Content included with `<Include src="chapters/*.ppr"/>`
├── fonts/*.ttf       `use: fonts/*.ttf`
├── sample.json       `data: sample.json`
└── .out/             Generated PDFs / SVGs
```

The `std/` prefix is reserved for the built-in standard library. Single `.ppr` files work standalone as well.

## Standard Library (`std/`)

Embedded in the `papyros` crate and imported via `use:` just like local files (case-insensitive, `.ppr` optional):

- **`std/paper/`** – Paper sizes (`a3`, `a4`, `a5`, `a6`, `a7`, `dl`, `letter`, `legal`, `postcard`, `business-card`, `slides`) and A4 multi-up / folded sheets with crop marks (`flyer-third`, `flyer-half`, `flyer-quarter`, `trifold-wrap`, `trifold-z`, `bifold`, `cards-sheet`)
- **`std/norm/`** – Document layouts & standards (`us-letter`, `report`, `thesis`, `din5008-a`, `din5008-b`, `din5008-invoice` with optional GiroCode & ZUGFeRD / XRechnung 3.0)
- **`std/comp/`** – Reusable components (`callout`, `checklist`, `figure`, `key-value`, `line-items`, `bank-details`, `signature`, `letter-footer`, `letter-infoblock`, `german-letterwindow`, `fold-marks`, `title-page`, `toc`, `list-of-figures`, `bibliography`, `page-number`, `page-break`, `spacer`)
- **`std/qr/`** – Zero-dep ISO/IEC 18004 styled QR codes (`qr-code`, `link`, `girocode`, `wifi`, `vcard`, `email`, `phone`, `sms`, `event`, `geo`) with gradients, shapes, logos, `<slot/>` emblems, and frames
- **`std/barcode/`** – Zero-dep 1D barcodes (`barcode`, `ean13`, `ean8`, `code128`, `code39`, `itf`, `isbn`, `issn`) with check-digit validation and HRI text
- **`std/matrix/`** – Zero-dep 2D matrix codes (`matrix-code`, `datamatrix`, `gs1-datamatrix`, `aztec`, `pdf417`)

See [`examples/`](examples/) for 55+ ready-to-build documents covering invoices (incl. ZUGFeRD / XRechnung), contracts, HR, logistics, tickets, brochures, academia, and compliance reports.

## Syntax at a Glance

| Feature | Example |
|---|---|
| Prose | Markdown: `# Title`, `**bold**`, `*italic*`, lists, tables, `> quote`, ```` ``` ```` |
| Styling | `<comp class="box {tone}" style="height: {size}">...</comp>` – block on its own line, inline in text |
| CSS & Theming | `<style>` with real CSS, file-local `.classes`, cascading element/`@page` rules, `:root { --accent: #0f766e }` + `var(--accent)` |
| Layout | `display: grid / flex`, `position: absolute / fixed`, `transform: rotate(-8deg)`, `columns: 2` |
| Vectors | `<svg src="icon.svg" width="5mm"/>` or inline `<svg>...</svg>` (`currentColor` inherits text color) |
| Expressions (Python-like) | `{customer.name}`, `{sum([p.qty * p.price for p in items]) \| currency("USD")}`, `{f"No. {nr}"}`, `{"yes" if ok else "no"}` |
| Localization | `lang: en` (default) or `lang: de` controls hyphenation and `date`, `num`, `percent`, `eur`, `currency` filters |
| Control Flow | `{#if x}...{:else}...{/if}`, `{#each items as p, i}...{/each}`, `{@let total = ...}` |
| Components & Slots | `<Card title="Hello">Body</Card>` with `<slot/>` and named `<comp slot="header">` |
| Props | Frontmatter: `props: { title: string, width: length = 8cm, logo: path? }` |
| Academic | `[@miller2020, p. 12]`, `@sec-intro`, `^[footnote]`, Typst math `$E = m c^2$` |
| Escape Hatch | `<typst>...</typst>` |

Filters: `eur`, `currency`, `num`, `percent`, `date`, `upper`, `lower`, `round`, `default`, `join`, `str`.
Default font: **Atkinson Hyperlegible** (included via the default `embedded-fonts` Cargo feature; disable with `--no-default-features` and supply fonts via project files or `FontCatalog`).

## Editor Support

[`editors/vscode`](editors/vscode) – VS Code extension with syntax highlighting, file icons, live diagnostics, autocomplete, hover, go-to-definition, and formatting via `papyros lsp`.

## Library Usage

```rust
let pdf = papyros::render("# Hello {name}", Some(r#"{"name":"World"}"#))?;
```

```js
import init, { Prepared, render, renderSvg } from "./pkg/papyros_wasm.js"; // scripts/build-wasm.sh
await init();
const prepared = Prepared.fromFiles({ "+document.ppr": source });
const pdf = prepared.render(JSON.stringify(data));
const pages = prepared.renderSvg(JSON.stringify(data));
const schema = prepared.propsSchema();
```

Under the hood, papyros compiles to [Typst](https://typst.app) and uses its typesetting engine.
See [`docs/DESIGN.md`](docs/DESIGN.md) for architecture and design details.
