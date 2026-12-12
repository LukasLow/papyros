# papyros – Design (v4, Stand der Umsetzung)

> Dokumente wie Svelte-Komponenten bauen. Daten rein, PDF raus.
> CLI, Rust-Funktion und WASM – ein Kern.

## 1. Grundidee

| Begriff | Was es ist |
|---|---|
| `.prs` | Eine papyros-Datei: Markdown + `<cmp>`-Elemente + Ausdrücke + `<style>` |
| `name.papyros/` | Ein Projekt als **Ordner** (Bundle, wie `.app` auf macOS) |
| `name.papyros` (Datei) | Dasselbe Projekt **gepackt als eine Datei** (Zip) – zum Teilen, Versenden, für WASM/API |

Eine einzelne `.prs` ist auch allein kompilierbar (`papyros build brief.prs`).

Unter der Haube: `.prs` → (papyros-Compiler) → Typst-Code → (Typst-Engine) → PDF.
Typst ist Implementierungsdetail; Nutzer schreiben regulär nur papyros (Ausnahme: Mathe-Formeln nutzen Typst-Math und `<typst>` dient als bewusster Notausgang).

### Warum Markdown – aber nicht *nur* Markdown

Markdown ist unschlagbar für **Fließtext** (Überschriften, fett, Listen, Tabellen) – in HTML
wäre das mühsam (`<p>`, `<strong>`, `<ul><li>`). Für **Gestaltung** (mittig, Abstände,
Rahmen, Schriftgröße) hat Markdown nichts. Deshalb:

- **Text** → Markdown
- **Gestaltung** → ein einziges HTML-artiges Element: `<cmp>` + CSS (inkl. CSS-Variablen `var(--...)`)
- **Wiederverwendung** → Komponenten in `cmp/` (und eingebaute `std/`-Komponenten)

Genau eine Art, etwas zu gestalten – keine fünf konkurrierenden Syntaxen.

### Gelernt von MDX, mdsvex, Markdoc, Astro, Quarto

| Vorbild | Gut → übernehmen | Schlecht → vermeiden |
|---|---|---|
| **MDX** | Komponenten mitten im Markdown, Props, Imports | Strenger JSX-Parser: ein `<` oder `{` im Text bricht alles; beliebiger JS-Code |
| **mdsvex** | Svelte-Syntax (`{#each}`, `{#if}`, `{@let}`) | Markdown in Komponenten nur mit Leerzeilen drumherum; Einrückung wird plötzlich zum Code-Block |
| **Markdoc** (Stripe) | Schema-Validierung für Props, gute Fehlermeldungen | Schwer merkbare Syntax `{% callout %}` |
| **Astro** | Scoped `.klassen` pro Komponente, **benannte Slots** | – |
| **Quarto/Pandoc** | **Zitate `[@key]`, Querverweise `@abb-x`, Literaturverzeichnis** – Pflicht für wissenschaftliche Arbeiten | Fenced-Div-Syntax `::: {.x}` ist schwer zu merken |

Daraus folgt für papyros:
1. **Toleranter Parser, aber saubere Tag-Paare.** `<` ist nur ein Tag, wenn ein gültiger Name folgt (`<cmp`, `<Logo`, `<slot` …); `a < b` im Text ist einfach Text. Aufrufe von Komponenten sind case-insensitiv (`<din5008-b>` oder `<Din5008B>`), aber Öffnungs- und Schließtag müssen exakt gleich geschrieben sein (`<a4>…</a4>`, nicht `<a4>…</A4>`).
2. **Keine Leerzeilen-Regel.** Markdown in `<cmp>`/Komponenten funktioniert immer. Eingerückter Text wird nie zum Code-Block (Code nur mit ```` ``` ````).
3. **In-Memory-Sandbox (`MemoryWorld`).** Der Kern hat **keinen Host-Dateisystem-, Shell- oder Netzwerkzugriff** (kein RCE, kein Löschen/Lesen von Host-Dateien; alle Eingaben liegen in einer In-Memory-Map `Pfad → Bytes`). *Ehrlicher Hinweis für Server-Betrieb mit fremden Templates:* `<typst>` und große Schleifen/Layouts können dennoch CPU/RAM verbrauchen (DoS) oder Dateien innerhalb desselben Projekt-Bundles via `std.read` lesen – Server sollten daher Prozess-/Timeout- und Speicherlimits setzen.
4. **Fehlermeldungen mit Datei, Zeile und Vorschlag** („Meintest du `<Logo>`?“).
5. **Alles sind Komponenten mit `<slot/>`** (inkl. benannter Slots) – es gibt kein separates `layout:`-Konzept.
6. **Zitate und Querverweise** wie Pandoc, siehe Abschnitt 6.

## 2. Projektstruktur: explizit statt Magie

```
mein-konzept.papyros/
├── +document.prs        Einstieg – wie main.go: nur verwalten und einbinden
├── beispiel.json        Beispieldaten (über `data:` im Kopf)
├── cmp/                 Name frei wählbar – eingebunden über `use:`
│   ├── Logo.prs         → <Logo/>
│   └── titel-seite.prs  → <TitelSeite/>
├── kapitel/             eingebunden über <Include src="kapitel/*.prs"/>
├── assets/
├── fonts/
├── literatur.bib
└── .out/                fester Ausgabeordner: hier landen alle PDFs
```

Regeln:
- **Nur eine Sonderdatei:** `+document.prs` ist der Einstieg (`use:`, `data:`, `props:`, `lang:`, `output:`) und das Zusammensetzen der Komponenten.
- **Keine magischen Ordnernamen** (außer dem reservierten `std/`). Ob `cmp/`, `components/` oder `teile/` – eingebunden wird explizit mit `use:`:
  ```yaml
  use:
    - cmp/*.prs          # Komponenten (Dateiname → Tag-Name)
    - fonts/*.ttf        # Schriften
    - stil.css           # globale Styles
    - literatur.bib      # Literatur
    - std/norm/din5008-b # Standardbibliothek
  ```
- **Dateien sagen über ihre Endung, was sie sind:** `.prs` Komponente, `.css` globale Styles, `.ttf/.otf` Schrift, `.bib/.yml` Literatur. Unbekannte Endungen sind ein Fehler.
- **Komponenten** können selbst `use:` haben (z. B. `std/norm/din5008-invoice` nutzt `std/norm/din5008-b`, `std/comp/line-items`, `std/comp/bank-details`, `std/comp/letter-footer`).
- **Ausgabe** immer nach `.out/` im Projekt (bzw. neben einer einzelnen `.prs`-Datei). Dateiname per `output:` im Kopf, z. B. `output: "Rechnung-{nummer}"`.

Jede Datei deklariert im Kopf ihre **Props** (welche Daten sie erwartet) → Validierung und gute Fehlermeldungen.

**Dateipfade und Schlüssel sind tolerant:** Groß-/Kleinschreibung von Pfaden ist egal
(`src="Bilder/Logo.PNG"` findet `bilder/logo.png` – in Attributen, CSS-`url(…)`,
`<Include>`, `data:` und der Typst-Welt). Feldnamen werden wie Attributnamen verglichen:
`first_name`, `first-name` und `firstName` treffen dieselbe Prop bzw. dasselbe Feld.
Ausgegeben wird immer der echte Pfad aus dem Projekt.

## 3. Anatomie einer `.prs`-Datei

```prs
---
use: std/norm/report
lang: de
props:
  titel: string
  untertitel: string = ""
  logo: bool = true
---
<style>
:root { --accent: #0f766e; }
.sub { color: var(--muted); font-style: italic; }
</style>

<Report title={titel}>
  {#if logo}<Logo width="3cm"/>{/if}

  # {titel}

  <cmp class="sub">{untertitel}</cmp>
</Report>
```

Drei optionale Teile:
1. **Kopf** (`---` … `---`, YAML): `use:`, `lang:`, `data:`, `output:`, Props mit Typ und Default, Metadaten (`title`, `author`, `numbering`, `citation-style`). `numbering: true` nummeriert die Überschriften (`1.1`) und setzt zusätzlich Seitenzahlen (`1`) auf allen Seiten; `numbering: "1.1"` steuert nur die Überschriften-Nummerierung. Der Kopf einer `<Include>`-Datei gilt für den eingebundenen Abschnitt: `lang:` wirkt auf Silbentrennung und Filter, `numbering:` auf die Überschriften darin, `@page` auf das Dokument.
   PDF-Metadaten stehen ebenfalls im Kopf: `title`, `author`, `description`, `keywords` und `date`
   (JJJJ-MM-TT) landen über `std.document(…)` im PDF.

2. **`<style>`** (darf oben oder unten stehen).
3. **Inhalt**: Markdown mit `<cmp>`, Komponenten und Ausdrücken.

## 4. Syntax des Inhalts

### Markdown (CommonMark-Teilmenge)
`# Überschrift`, `**fett**`, `*kursiv*`, `` `code` ``, Listen (`-`, `1.`), Tabellen, Zitate,
Code-Blöcke, Links, Bilder `![Text](assets/bild.png)`, `---` als Trennlinie.

Anders als in normalem Markdown funktioniert Markdown **auch innerhalb** von `<cmp>` und Komponenten.

### `<cmp>` – das freie Element (wie `<div>`/`<span>`)

- **Eigene Zeile → Block** (wie `<div>`), **mitten im Satz → inline** (wie `<span>`). Ein Element, der Kontext entscheidet.
- `class="…"` verweist auf Klassen aus `<style>`; `style="…"` für Einmaliges.
- Verschachtelbar, Markdown und Ausdrücke im Inneren erlaubt.

### Mathe (bewusst Typst-Math)
`$d = 0$` inline, `$$ ... $$` als Block (`$P_L$`, `$sum_(i=1)^n x_i$`, `$a/b$`).
Papyros erfindet bewusst keine eigene Mathe-Syntax – Typst-Math ist kompakt und deutlich einfacher als LaTeX.

### Ausdrücke `{…}` (konsequent Python-artig)

```prs
{kunde.name}
{p.menge * p.preis | eur}
{preis | currency("USD")}
{datum | date("D. MMMM YYYY")}
{sum([p.menge * p.preis for p in posten]) | eur}
{"Bewilligt" if betrag > 0 and not abgelehnt else "Offen"}
{f"Rechnung Nr. {number}"}
```

- **Logik & Vergleiche:** `and`, `or`, `not`, `in`, `not in`, `==`, `!=`, `<`, `<=`, `>`, `>=` (inkl. verketteter Vergleiche `0 < x <= 10`)
- **Bedingung:** `a if bedingung else b`
- **Arithmetik:** `+`, `-`, `*`, `/`, `//`, `%`, `**`
- **Datenstrukturen:** Listen `[1, 2]`, Comprehensions `[x * 2 for x in xs if x > 0]`, Dicts `{"a": 1, "b": 2}`, Index/Slices `xs[-1]`, `xs[1:3]`
- **Strings:** `"..."`, `'...'`, f-Strings `f"Summe: {x | eur}"`
- **Builtins:** `len`, `sum`, `min`, `max`, `abs`, `round`, `int`, `float`, `str`, `bool`, `sorted`, `reversed`, `range`, `enumerate`, `any`, `all`, `sqrt`, `sin`, `cos`, `tan`, `floor`, `ceil`, `log`, `ln`, `exp`, `pow`, `pi`
- **Filter mit `|`:** `eur`, `currency`, `num`, `percent`, `date`, `upper`, `lower`, `round`, `default`, `join`, `str`

### Lokalisierung (`lang`)
`lang:` im Frontmatter (Default: `de`) steuert sowohl Silbentrennung als auch alle Formatierungsfilter:
- **`de`:** `1.234,50`, `1.234,50 €`, `1.234,50 CHF`, `12 %`, `06.12.2026` / `6. Dezember 2026`
- **`en`:** `1,234.50`, `€1,234.50`, `$1,234.50`, `12%`, `December 6, 2026`

### Steuerblöcke (wie Svelte)
```prs
{#if kunde.firma}
**{kunde.firma}**
{:else}
{kunde.name}
{/if}

{#each posten as p, i}
- {i + 1}. {p.text}
{/each}

{@let summe = sum([p.menge * p.preis for p in posten])}
```

### Komponenten & benannte Slots
```prs
<Logo/>
<din5008-b sender="Absender · Weg 1" recipient={anschrift} subject="Ihr Antrag">
  <cmp slot="header">Briefkopf</cmp>
  Sehr geehrte Damen und Herren, …
</din5008-b>
```
In der Komponente: `<slot name="header"/>` und `<slot/>`.

Ein benannter Slot muss ein **direktes Kind** des Komponentenaufrufs sein (eigene Zeile,
kein `{#if}`/`{#each}` und kein Element drumherum) – sonst landet der Inhalt im normalen
`<slot/>` und papyros warnt.

### Notausgang
```prs
<typst>
#rotate(10deg)[Alles, was papyros (noch) nicht kann]
</typst>
```

## 5. Styles: echtes CSS, Print-Scoping & Theme-Tokens

**Eigenschaftsnamen sind echte CSS-Namen:**
`text-align`, `font-size`, `font-weight`, `font-style`, `font-family`, `color`, `background`,
`letter-spacing`, `text-transform`, `line-height`, `margin`, `padding`, `border`,
`border-radius`, `width`, `height`, `max-width`, `max-height`, `columns`, `break-before`, `break-inside`,
`white-space`, `overflow: hidden` (Text in festen Kacheln abschneiden), `display: grid / flex`,
`flex-wrap: wrap`, `position: absolute / fixed`, `transform: rotate(...)` …
Unbekannte Eigenschaften → Fehler, kein stilles Ignorieren.

**Selektoren:** `:root`/`body`, Elemente (`h1`..`h6`, `p`, `strong`, `em`, `table`, `li`, `a`, `code`, `blockquote`, …), Klassen (`.bescheid`), Nachfahren (`.box h2`), `@page` (`@page :first`, `@page :left`, `@page :right`).

**Dynamische Styles & Klassen:** `<cmp class="box {tone}" style="height: {size}; border-left: 1mm solid {farbe}">` und dynamische Werte in `@page` (`margin: {margin}`, `size: {h if landscape else w} ...`) funktionieren nativ mit Python-Ausdrücken. Dynamische Klassen und `style` sind frei kombinierbar: das Layout (`display: grid/flex`, `columns`, `position`, Umbruch, `max-width`) folgt der zuletzt passenden Klasse, `style` hat als Inline-Stil Vorrang.

**Scoping-Modell (für Dokumente & Print optimiert):**
- **`.klassen`** in `<style>` einer Komponente sind **datei-lokal** – zwei Komponenten können beide `.box` definieren, ohne sich zu überschreiben.
- **Klassen aus `<style>` des Dokuments** (`+document.prs`) gelten im Dokument inklusive `<include>`-Dateien, aber **nicht innerhalb von Komponenten** – dort zählt nur, was die Komponente selbst (oder eine `.css`-Datei) definiert. Überall gelten nur `.klassen` aus `.css`-Dateien.
- **Globale & Element-Regeln** (`body`, `h1`, `p`, `table`, `@page`) gelten als Normalfall für den gesamten Teilbaum – in `+document.prs` / `.css`-Dateien fürs ganze Dokument, und in Wrapper-Komponenten (wie `<Report>` oder `<us-letter>`) für die Komponente **inkl. ihres `<slot/>`**. Einzelne Komponenten können jederzeit gezielt abweichen.

### CSS-Variablen & Standard-Theme-Tokens (`var(--...)`)
Eigene Tokens werden in `:root` (global oder komponenten-lokal) oder direkt an einer Klasse/`style` definiert und per `var(--name)` oder `var(--name, fallback)` aufgelöst.

Eingebaute Standard-Tokens (über `:root { --accent: #... }` zentral überschreibbar – wirken sowohl in eigenem CSS als auch in `std/`-Komponenten):

| Token | Standard | Verwendung |
|---|---|---|
| `--accent` / `--accent-soft` | `#1d4e89` / `#eef4fa` | Primärfarbe, Balken, Checklisten, Überschriften |
| `--text` / `--muted` | `#111827` / `#6b7280` | Haupttext / gedimmter Sekundärtext, Fußzeilen |
| `--border` / `--surface` | `#d1d5db` / `#f8fafc` | Rahmen, Trennlinien, Karten-Hintergründe |
| `--success` / `--success-soft` | `#15803d` / `#f0fdf4` | Erfolgs-Callouts |
| `--warning` / `--warning-soft` | `#b45309` / `#fffbeb` | Warn-Callouts |
| `--danger` / `--danger-soft` | `#b91c1c` / `#fef2f2` | Fehler-/Gefahr-Callouts |
| `--radius` | `1.5mm` | Standard-Eckenradius |

### Freie Gestaltung für Poster und Flyer

| CSS | Wofür |
|---|---|
| `display: grid; grid-template-columns: 1fr 2fr; gap: 5mm` | Raster, Spalten, Kacheln |
| `display: flex; justify-content: space-between; align-items: center` | Reihen, Zentrieren |
| `position: absolute; top: 2cm; right: 1cm` | Frei platzieren (Logo, Störer, Badge) |
| `background: url(assets/foto.jpg); background-size: cover` | Vollflächige Bilder |
| `transform: rotate(-8deg)` | Gedrehte Elemente |
| `color: cmyk(0%, 80%, 100%, 0%)` | Druckfarben |
| `@page { size: A2; margin: 0; }` | Posterformat, randlos |
| `@page :left / :right { … }`, `break-before: right` | Bücher: gespiegelte Ränder, Kapitel rechts |

## 6. Wissenschaftliches Arbeiten

- **Zitate** `[@key]`, `[@key, S. 12]`, mehrere `[@a; @b]` (BibTeX `.bib` oder Hayagriva `.yml`)
- **Zitierstil** per Kopfzeile: `citation-style: apa | ieee | iso-690 | harvard | chicago` oder `.csl`-Datei
- **Querverweise** `@abb-x`, `@tab-x`, `@gl-x`, `@kap-x`
- `<toc/>`, `<list-of-figures/>`, `<bibliography/>`, `<figure/>`, Fußnoten `[^1]` / `^[inline]`

## 7. Daten rein, PDF raus & Drei Wege, ein Kern

```sh
papyros build rechnung.papyros --data rechnung.json      # → rechnung.papyros/.out/…pdf
papyros build flyer.papyros --format svg                 # → SVG pro Seite in .out/ (nativ über typst-svg)
papyros build brief.papyros --data adressen.jsonl        # Serienbrief: 1 PDF pro Zeile in .out/ (AST & FontBook gecacht)
papyros build brief.papyros --data adressen.json         # JSON-Array `[{…}, {…}]` = 1 PDF pro Objekt
papyros build brief.papyros --data -                     # Daten aus stdin (JSON oder JSONL, Format aus dem Inhalt)
papyros build brief.prs -o bericht.pdf                   # Ausgabeziel statt .out/; `-o -` = stdout, `-o ordner` bei JSONL
papyros build brief.papyros --strict                     # Warnungen gelten als Fehler (Exit-Code ≠ 0, für CI)
papyros check projekt.papyros                            # prüfen, ohne PDF; JSONL = jeder Datensatz, alle Fehler gesammelt
papyros watch projekt.papyros [--host 127.0.0.1] [--port 4242]  # scroll-stabile SVG-Live-Vorschau + PDF-Download
papyros new <vorlage> <ziel>   # leer, brief, rechnung, hausarbeit, report, flyer
papyros pack <ordner>          # Ordner → eine .papyros-Datei (`brief.papyros/` → `brief.papyros.zip`)
papyros unpack <datei> [ziel]  # .papyros-Datei → Ordner (`brief.papyros` → `brief/`), Gegenstück zu `pack`
papyros std                    # Standardbibliothek anzeigen
```

**Rust:** `Project::open`, `Project::from_files`, `Project::from_zip`, `Project::prepare` (`Prepared` für schnelle Serienbriefe mit gecachtem `FontBook`/AST), `Project::render`, `Project::render_svg`, `Project::extract_text`, `Project::typst_source`, sowie Kurzform `papyros::render`.
**WASM:** `render`, `renderSource`, `renderZip`, `typstSource` (gebaut via `scripts/build-wasm.sh` → `crates/papyros-wasm/pkg*`, nicht im Git-Repo eingecheckt).

## 8. Standardbibliothek (`std/`) & Dogfooding-Prinzip

**Prinzip:** Alles, was papyros selbst ausdrücken kann, wird in **reinem papyros** geschrieben (kein `<typst>`). Jedes verbleibende `<typst>` in `std/` markiert bewusst eine konkrete Sprach-/CSS-Lücke, die wir bei Bedarf schließen können.

| Bereich | Reines papyros (21 / 50 %) | Noch `<typst>` (21) |
|---|---|---|
| `std/paper/` | `a3`, `a4`, `a5`, `a6`, `a7`, `dl`, `letter`, `legal`, `postcard`, `business-card`, `slides` (alle 11 Einzelformate) | `bifold`, `cards-sheet`, `flyer-half`, `flyer-quarter`, `flyer-third`, `trifold-wrap`, `trifold-z` (Druck-/Falzbögen mit Schnittmarken) |
| `std/comp/` | `bank-details`, `callout`, `checklist`, `key-value`, `letter-footer`, `page-break`, `signature`, `spacer` | `bibliography`, `figure`, `fold-marks`, `german-letterwindow`, `letter-infoblock`, `line-items`, `list-of-figures`, `page-number`, `title-page`, `toc` |
| `std/norm/` | `din5008-invoice`, `us-letter` | `din5008-a`, `din5008-b`, `report`, `thesis` |

### Konkrete Lücken hinter den verbleibenden `<typst>`-Komponenten
1. **Seiten-Koordinaten / Falz- & Schnittmarken relativ zum Seitenrand** – `fold-marks`, `german-letterwindow`, `letter-infoblock`, `din5008-a/b` sowie die Druck-/Falzbögen (`flyer-*`, `trifold-*`, `bifold`, `cards-sheet`).
2. **Feingranulares Tabellen-Styling** (Spalten-Alignment, Zeilen-/Kopfrahmen, wiederholter Tabellenkopf bei Seitenumbruch) – `line-items`.
3. **Dynamische Heading-Nummerierung & isolierte Titelseiten ohne Header/Footer** – `report`, `thesis`, `title-page`.
4. **Native Dokument-Primitive** (Inhalts-/Abbildungsverzeichnis, Bibliografie, nummerierte `<figure>` mit Anker, Seitenzähler-Reset) – `toc`, `list-of-figures`, `bibliography`, `figure`, `page-number`.

## 9. Architektur & Tests

```
crates/
├── papyros/        Kern: front → parse → markdown → css (inkl. var(--...)) → expr (Python-AST) → codegen → Typst → PDF
│   ├── std/        Standardbibliothek als .prs (per build.rs ins Crate eingebettet)
│   └── tests/      render.rs, examples.rs, snapshots.rs (Typst-Codegen-Snapshots + extract_text-Inhaltstests)
├── papyros-cli/    Binary `papyros`; CLI über akku::cli, watch über akku::http (Default 127.0.0.1:4242)
└── papyros-wasm/   wasm-bindgen-Hülle (+ demo/index.html als Spielplatz)
```

## 10. Bewusst später (nach Kern & Dogfooding)

- EPC-QR-Code (GiroCode) und ZUGFeRD/XRechnung (XML-Anhang als PDF/A-3) für `din5008-invoice`
- Anschnitt (`bleed`) und Schnittmarken (`marks`) für Druckereien
- Kleineres WASM-Bundle (Fonts optional/lazy statt alle embedded-fonts einbacken)
- Language Server (LSP) für VS Code (Props-Autocomplete aus Frontmatter, Go-to-Definition)
