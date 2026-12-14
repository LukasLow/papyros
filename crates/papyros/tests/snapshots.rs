//! Deterministische Typst-Codegen-Snapshots und PDF-Inhaltsprüfungen.

use papyros::{Options, Project, parse_json};

fn body_after_prelude(src: &str) -> String {
    let marker = "// ── Ende Prelude ─────────────────────────────────────────────────\n";
    let rest = src.split_once(marker).map_or(src, |(_, r)| r);
    rest.trim().to_string()
}

#[test]
fn snapshot_codegen_python_und_css_vars() {
    let p = Project::from_source(
        r#"---
lang: en
props:
  items: [{ name: string, price: number }]
---
<style>
:root { --accent: #0f766e; }
.card { border-left: 1mm solid var(--accent); background: var(--surface); }
</style>
{@let total = sum([x.price for x in items if x.price > 0])}
<comp class="card">{f"Total: {total | currency('USD')}"}</comp>
"#,
    );
    let data = parse_json(r#"{"items":[{"name":"A","price":10},{"name":"B","price":25.5}]}"#).unwrap();
    let opts = Options { data: Some(&data), today: Some((2026, 12, 6)), ..Default::default() };
    let typst = p.typst_source(&opts).unwrap();
    assert!(typst.starts_with("#let __pp_lang = \"en\"\n"));
    let body = body_after_prelude(&typst);

    let expected = r##"#let meta = ("lang": "en")
#let today = std.datetime(year: 2026, month: 12, day: 6)
#let __pp_bib = ()
#let __pp_cite_style = "apa"
#let __pp_theme = ("accent": "#0f766e", "accent-soft": "#eef4fa", "border": "#d1d5db", "danger": "#b91c1c", "danger-soft": "#fef2f2", "muted": "#6b7280", "radius": "1.5mm", "success": "#15803d", "success-soft": "#f0fdf4", "surface": "#f8fafc", "text": "#111827", "warning": "#b45309", "warning-soft": "#fffbeb")
#let __pp_var(name, default) = __pp_theme.at(name, default: default)
#let __pp_color(name, default) = __pp_color_val(__pp_theme.at(name, default: default))
#let items = (("name": "A", "price": 10), ("name": "B", "price": 25.5))
#let data = ("items": (("name": "A", "price": 10), ("name": "B", "price": 25.5)))
#set std.text(lang: "en")
#let total = (__pp_sum({ let __pp_s = __pp_iter(items, budget: __pp_budget); let __pp_budget = __pp_split(__pp_budget, __pp_s.len()); __pp_s.filter(x => __pp_truthy((x.price > 0))).map(x => x.price) }));

#{
let c = [#(__pp_concat("Total: ", __pp_f_currency(total, "USD")));]
c = std.block(fill: std.rgb("#f8fafc"), stroke: (left: (thickness: 1mm, paint: std.rgb("#0f766e"))), width: 100%, c)
c
};"##;
    assert_eq!(body, expected);

    let pages = p.extract_text(&opts).unwrap();
    assert_eq!(pages.len(), 1);
    assert!(pages[0].contains("Total: $35.50"), "rendered: {}", pages[0]);
}

#[test]
fn inhalt_lokalisierung_de_und_en() {
    let data = parse_json(r#"{"price": 1234.5, "date": "2026-12-06"}"#).unwrap();
    let opts = Options { data: Some(&data), today: Some((2026, 12, 6)), ..Default::default() };

    let en = Project::from_source(
        "---\nlang: en\nprops:\n  price: number\n  date: date\n---\n\
         USD={price | currency(\"USD\")} EUR={price | eur} NUM={price | num(2)} PCT={0.125 | percent(1)} DATE={date | date}\n",
    );
    let en_text = en.extract_text(&opts).unwrap().join("\n");
    assert!(en_text.contains("USD=$1,234.50"), "{en_text}");
    assert!(en_text.contains("EUR=€1,234.50"), "{en_text}");
    assert!(en_text.contains("NUM=1,234.50"), "{en_text}");
    assert!(en_text.contains("PCT=12.5%"), "{en_text}");
    assert!(en_text.contains("DATE=December 6, 2026"), "{en_text}");

    let de = Project::from_source(
        "---\nlang: de\nprops:\n  price: number\n  date: date\n---\n\
         EUR={price | eur} CHF={price | currency(\"CHF\")} NUM={price | num(2)} DATE={date | date(\"D. MMMM YYYY\")}\n",
    );
    let de_text = de.extract_text(&opts).unwrap().join("\n");
    assert!(de_text.contains("EUR=1.234,50\u{a0}€"), "{de_text}");
    assert!(de_text.contains("CHF=1.234,50\u{a0}CHF"), "{de_text}");
    assert!(de_text.contains("NUM=1.234,50"), "{de_text}");
    assert!(de_text.contains("DATE=6. Dezember 2026"), "{de_text}");
}

#[test]
fn inhalt_dogfood_std_komponenten() {
    let p = Project::from_source(
        r#"---
use:
  - std/comp/callout
  - std/comp/checklist
  - std/comp/key-value
  - std/comp/bank-details
  - std/comp/signature
  - std/comp/letter-footer
  - std/comp/page-break
---
<callout title="Info" tone="info">Hinweistext</callout>
<callout title="Achtung" tone="warning">Warntext</callout>
<callout title="Fehler" tone="danger">Gefahrtext</callout>
<callout title="Erfolg" tone="success">Erfolgstext</callout>
<checklist items={["Aufgabe A", "Aufgabe B"]}/>
<key-value items={{"Projekt": "Papyros", "Version": "0.1", "Leer": None}}/>
<bank-details holder="Max Muster" bank="Musterbank" iban="DE00 1234" bic="TESTDEFF" reference="RE-1" due_days={10}/>
<signature greeting="Viele Grüße" name="Anna" role="Leitung" second_name="Ben" second_role="Technik" line/>
<letter-footer columns={["Spalte 1\nZeile 2", "Spalte 2"]}/>
<page-break/>
Zweite Seite
"#,
    );
    let pages = p.extract_text(&Options::default()).unwrap();
    assert_eq!(pages.len(), 2, "pages: {pages:?}");
    let p1 = &pages[0];
    for expected in [
        "Info",
        "Hinweistext",
        "Achtung",
        "Warntext",
        "Fehler",
        "Gefahrtext",
        "Erfolg",
        "Erfolgstext",
        "Aufgabe A",
        "Aufgabe B",
        "Projekt",
        "Papyros",
        "Max Muster",
        "DE00 1234",
        "RE-1",
        "Viele Grüße",
        "Anna",
        "Ben",
        "Spalte 1",
    ] {
        assert!(p1.contains(expected), "fehlt `{expected}` in Seite 1:\n{p1}");
    }
    assert!(!p1.contains("Leer"), "None-Feld sollte ausgeblendet sein: {p1}");
    assert!(pages[1].contains("Zweite Seite"), "Seite 2: {}", pages[1]);
}

#[test]
fn inhalt_us_letter_pure_papyros() {
    let p = Project::from_source(
        r#"---
use: std/norm/us-letter
---
<us-letter sender="Acme Corp\nNew York" recipient="Jane Doe\nBoston" date="December 6, 2026" subject="Welcome" name="John Smith" role="CEO">
  Dear Jane,

  Welcome aboard!
</us-letter>
"#,
    );
    let pages = p.extract_text(&Options::default()).unwrap();
    assert_eq!(pages.len(), 1);
    let t = &pages[0];
    for expected in ["Acme Corp", "Jane Doe", "Re: Welcome", "Welcome aboard!", "Sincerely,", "John Smith"] {
        assert!(t.contains(expected), "fehlt `{expected}`:\n{t}");
    }
}
