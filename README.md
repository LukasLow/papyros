# papyros

Dokumente wie Svelte-Komponenten bauen – **Markdown + Komponenten + CSS → PDF**.
Daten rein, PDF raus: als Rust-Funktion, CLI oder WebAssembly. Ohne LaTeX.

Alles in papyros sind **Komponenten mit `<slot/>`** – Papierformate, Normen und eigene Bausteine funktionieren genau gleich. Komponenten-Aufrufe sind case-insensitiv (`<din5008-b>` oder `<Din5008B>`), Öffnungs- und Schließtag müssen jedoch zusammenpassen.

```prs
---
use: std/norm/din5008-b
props:
  name: string
---
<style>
:root { --accent: #1d4e89; }
.bescheid { text-align: center; font-size: 17pt; font-weight: bold; letter-spacing: 0.2em; color: var(--accent); }
</style>

<din5008-b recipient={name} subject="Ihr Antrag">
  Guten Tag {name},

  <cmp class="bescheid">BEWILLIGUNGSBESCHEID</cmp>

  Ihr Antrag wurde **bewilligt**.
</din5008-b>
```

## Schnellstart

```sh
cargo build --release -p papyros-cli          # baut target/release/papyros
papyros new brief mein-brief.papyros           # Vorlagen: leer, brief, rechnung, hausarbeit, report, flyer
papyros build mein-brief.papyros               # → mein-brief.papyros/.out/mein-brief.pdf
papyros build mein-brief.papyros --format svg  # → SVG pro Seite in .out/
papyros build mein-brief.papyros -o bericht.pdf # Ausgabeziel statt .out/ (`-o -` = stdout, `-o ordner` = JSONL)
papyros watch mein-brief.papyros               # SVG-Live-Vorschau auf http://127.0.0.1:4242
papyros build rechnung.papyros --data kunden.jsonl   # Serienbrief: ein PDF pro Zeile
papyros build brief.papyros --data adressen.json      # JSON-Array [{…}, {…}] = ein PDF pro Objekt
cat adressen.jsonl | papyros build brief.papyros --data -  # Daten aus der Pipe (JSON oder JSONL)
papyros check brief.papyros --strict           # prüfen; Warnungen gelten als Fehler (CI)
papyros unpack brief.papyros                   # .papyros-Datei → Ordner (Gegenstück zu pack)
papyros std                                    # alle eingebauten std/-Komponenten anzeigen
```

## Projekt

```
mein-projekt.papyros/
├── +document.prs     Einstieg – use:, data:, lang: und Komposition
├── comp/*.prs        eigene Komponenten, eingebunden mit `use: comp/*.prs`
├── kapitel/*.prs     Inhalt, eingebunden mit `<Include src="kapitel/*.prs"/>`
├── fonts/*.ttf       `use: fonts/*.ttf`
├── beispiel.json     `data: beispiel.json`
└── .out/             alle PDFs
```

Der Ordnername `std/` ist für die eingebaute Standardbibliothek reserviert.
Ein einzelnes `.prs` geht auch. `papyros pack` packt einen Ordner in **eine** `.papyros`-Datei (Zip),
`papyros unpack` holt sie wieder als Ordner heraus.

## Standardbibliothek (`std/`)

Eingebaut im `papyros`-Crate und einfach per `use:` wie eigene Dateien einbindbar (case-insensitiv, `.prs` optional):

- **`std/paper/`** – Papierformate (`a3`, `a4`, `a5`, `a6`, `a7`, `dl`, `letter`, `legal`, `postcard`, `business-card`, `slides`) sowie A4-Druck- & Falzbögen mit Marken (`flyer-third` = 3× 1/3 A4, `flyer-half`, `flyer-quarter`, `trifold-wrap`, `trifold-z`, `bifold`, `cards-sheet`)
- **`std/norm/`** – Verbindliche Normen & feste Vorlagen (`din5008-a`, `din5008-b`, `din5008-invoice`, `us-letter`, `report`, `thesis`)
- **`std/comp/`** – Wiederverwendbare Einzelbausteine (`german-letterwindow`, `fold-marks`, `letter-infoblock`, `letter-footer`, `signature`, `line-items`, `bank-details`, `key-value`, `title-page`, `toc`, `list-of-figures`, `bibliography`, `figure`, `page-number`, `callout`, `checklist`, `page-break`, `spacer`)

## Syntax auf einen Blick

| Was | Wie |
|---|---|
| Text | Markdown: `# Titel`, `**fett**`, `*kursiv*`, Listen, Tabellen, `> Zitat`, ```` ``` ```` |
| Gestaltung | `<cmp class="box {tone}" style="height: {size}">…</cmp>` – statisch & dynamisch; eigene Zeile = Block, im Satz = inline |
| Styles & Theming | `<style>` mit echtem CSS, `.klassen` lokal, Element-Regeln/`@page` kaskadieren; `:root { --accent: #0f766e }` + `var(--accent)` |
| Layout | `display: grid / flex`, `position: absolute`, `transform: rotate(-8deg)`, `columns: 2` |
| Vektoren | `<svg src="icon.svg" width="5mm"/>` oder inline `<svg>…</svg>` (`currentColor` folgt der Textfarbe) |
| Daten (Python-Syntax) | `{kunde.name}`, `{sum([p.menge * p.preis for p in posten]) \| eur}`, `{preis \| currency("USD")}`, `{f"Nr. {nr}"}`, `{"ja" if ok else "nein"}` |
| Lokalisierung | `lang: de` / `lang: en` im Kopf steuert Silbentrennung, `date`, `num`, `percent`, `eur`, `currency` |
| Logik | `{#if x}…{:else}…{/if}`, `{#each liste as p, i}…{/each}`, `{@let summe = …}` |
| Komponenten | `<Karte titel="Hallo">Inhalt</Karte>`, darin `<slot/>`, benannt: `<cmp slot="header">` |
| Props | im Kopf: `props: { title: string, width: length = 8cm, logo: path? }` |
| Wissenschaft | `[@mueller2020, S. 12]`, `@kap-einleitung`, `^[Fußnote]`, Typst-Mathe `$E = m c^2$` |
| Notausgang | `<typst>…</typst>` |

Filter: `eur`, `currency`, `num`, `percent`, `date`, `upper`, `lower`, `round`, `default`, `join`, `str`.
Standardschrift: **Atkinson Hyperlegible** (eingebaut, kein `use:` nötig).

## Beispiele

- [`examples/bewilligungsbescheid.papyros`](examples/bewilligungsbescheid.papyros) – DIN-5008-Brief + Serienbrief (`antraege.jsonl`)
- [`examples/rechnung.papyros`](examples/rechnung.papyros) – Rechnung nach § 14 UStG aus JSON
- [`examples/pendel-paper.papyros`](examples/pendel-paper.papyros) – Physik-Paper: Formeln, Zitate und Diagramm, alle Zahlen aus JSON berechnet
- [`example-papyrospitch`](example-papyrospitch) – sechsseitiger Flyer über papyros

## Editor

[`editors/vscode`](editors/vscode) – VS-Code-Plugin mit Syntaxhervorhebung und Datei-Icons

## Als Bibliothek

```rust
let pdf = papyros::render("# Hallo {name}", Some(r#"{"name":"Welt"}"#))?;
```

```js
import init, { render } from "./pkg/papyros_wasm.js";   // scripts/build-wasm.sh
await init();
const pdf = render({ "+document.prs": quelle }, JSON.stringify(daten));
```

Unter der Haube übersetzt papyros nach [Typst](https://typst.app) und nutzt dessen Satz-Engine.
Design und Entscheidungen: [`docs/DESIGN.md`](docs/DESIGN.md).
