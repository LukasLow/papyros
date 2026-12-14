# Syntax

## Frontmatter (`--- … ---`)

```yaml
---
title: Invoice RE-2026-001
author: Studio GmbH
description: Electronic invoice
keywords: [invoice, zugferd]
date: 2026-12-13
lang: de                     # en (default) or de: date, num, eur, currency, percent filters
pdf-standard: [a-3b, ua-1]   # optional: 1.4..2.0, a-1b..a-4e, ua-1
tagged: true                 # optional: Tagged PDF (default true)
data: sample.json            # optional default data
output: "Invoice-{number}"   # optional file-name template (batch builds)
numbering: true              # optional heading/page numbering (or "1.1")
citation-style: apa          # apa, ieee, iso-690, harvard, chicago or a .csl path
use:
  - std/norm/din5008-invoice
  - comp/*.ppr
props:
  number: string
  date: date
  items: [{ text: string, qty: number = 1, unit: string?, price: number }]
---
```

Prop types:
- `string`, `number`, `int`, `bool`, `length`, `color`, `date`, `content`, `path` (also `image`/`file`), `any`
- `[T]` (or `list`), `{ field: T }` (or `object`)
- `T?` makes a prop optional, and `= value` sets a default.

## Expressions (Python-like)

- Values: `{customer.name}`, `{f"Nr. {number}"}`, `{"yes" if ok else "no"}`
- List comprehensions: `[x * 2 for x in xs if x > 0]`
- Functions: `sum`, `len`, `round`, `floor`, `min`, `max`, `abs`, `sqrt`, `enumerate`, `range`, `sorted`, `has_slot()`, `has_slot("name")`, `invoice_totals(obj)` (see `papyros skill einvoice`)

## Filters

`eur`, `currency("USD")`, `num`, `percent`, `date`, `upper`, `lower`, `round`, `default("–")`, `join(", ")`, `str`, `lines`

## Control flow

```
{#if cond}…{:else if other}…{:else}…{/if}
{#each items as item, i}…{/each}
{@let total = sum([i.price for i in items])}
```

## Built-in tags

These need no `<typst>` and work under every security policy.

- `<comp class="…" style="…">…</comp>`: a block on its own line, inline inside prose. Supports `slot="name"`.
- `<slot/>`, `<slot name="header"/>`, `<slot name={expr}/>`: insert slot content inside a component.
- `<Header page="first|rest|even|odd|left|right|all">`, `<Footer …>`, `<Background …>`, `<Foreground …>`: running page content. Use `{page}`/`{pages}` for formatted page numbers and `page_num`/`page_count` for numeric ones.
- Tables: `<table>`, `<thead repeat>`, `<tbody>`, `<tfoot>`, `<tr>`, `<th width colspan rowspan>`, `<td>`. Style them with CSS (`table-columns`, `column-align`, `tr:nth-child(even)`).
- `<img src="logo.png" width="24mm" fit="contain|cover|stretch" alt="Logo"/>`
- `<svg src="icon.svg" width="12mm" alt="…"/>` or inline `<svg>…</svg>` (`currentColor` follows the text color)
- `<attach src="data.csv" name="data.csv" mime="text/csv" relationship="source|data|alternative|supplement" description="…"/>`: PDF/A-3 file attachment
- `<Include src="chapters/*.ppr"/>`, `<br/>`, `<hr/>`
- Math: `$E = m c^2$` inline, `$$ … $$` display (Typst math syntax)
- Citations: `[@key, p. 12]`, footnotes `^[text]`, cross-references `{#sec-id}` and `@sec-id`
