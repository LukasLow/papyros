# Scoped print CSS

- Theme variables: `:root { --accent: #1d4e89; --text: #111827; --muted: #6b7280; --surface: #f8fafc; --border: #e5e7eb; --radius: 2mm; }`
- Pages: `@page { size: a4; margin: 20mm; background: transparent; }`, plus `@page :first`, `@page :left`, `@page :right`. Use `background: transparent` (or `none`) for transparent PDF/SVG pages (e.g. overlays on existing PDFs; PDF/A-1b compatible).
- Scope:
  - `.class` rules in a file's `<style>` apply to that file only.
  - `.css` files imported via `use:` apply globally.
- Layout properties: `display: grid | flex | block | inline | none`, `grid-template-columns`, `grid-template-rows`, `gap`, `justify-content`, `align-items`, `flex-wrap`, `position: absolute | fixed`, `top/right/bottom/left`, `transform: rotate(…) / scale(…)`, `columns: 2`, `break-before: page`, `break-inside: avoid`.
- Text properties: `font-family`, `font-size`, `font-weight`, `font-style`, `color`, `text-align`, `line-height`, `letter-spacing`, `text-transform`.
- Box properties: `width`, `height`, `margin`, `padding`, `background`, `border`, `border-radius`.
- Props can be used inside `<style>`, e.g. `.wrap { width: {width}; }`.
- Unknown properties and unsupported selectors are errors with a hint. Allowed selectors: `element`, `.class`, `.class element`, `body`, `@page`, `tr:nth-child(even|odd)`.
