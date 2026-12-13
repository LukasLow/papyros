use papyros::{Options, Project, parse_json};

fn files(list: &[(&str, &str)]) -> Project {
    Project::from_files(list.iter().map(|(k, v)| (k.to_string(), v.as_bytes().to_vec()))).expect("Projekt")
}

fn ok(p: &Project, data: Option<&str>) -> usize {
    let data = data.map(|d| parse_json(d).unwrap());
    match p.render(&Options { data: data.as_ref(), today: Some((2026, 12, 6)), ..Default::default() }) {
        Ok(out) => {
            assert!(out.pdf.starts_with(b"%PDF"));
            out.pages
        }
        Err(errors) => {
            let src = p.typst_source(&Options { data: data.as_ref(), today: Some((2026, 12, 6)), ..Default::default() }).unwrap_or_default();
            panic!("Fehler:\n{}\n--- Typst ---\n{src}", errors.iter().map(|e| e.to_string()).collect::<Vec<_>>().join("\n"));
        }
    }
}

fn err(p: &Project) -> String {
    match p.render(&Options::default()) {
        Ok(_) => panic!("Fehler erwartet"),
        Err(e) => e.iter().map(|e| e.to_string()).collect::<Vec<_>>().join("\n"),
    }
}

#[test]
fn markdown_grundlagen() {
    let p = Project::from_source(
        "# Titel {#kap-titel}\n\nEin **fetter** und *kursiver* Text mit `code`, $a^2 + b^2$ und einem [Link](https://example.com).\n\n\
         - eins\n- zwei\n  - verschachtelt\n\n1. erstens\n2. zweitens\n\n> Zitat\n\n| A | B |\n|---|--:|\n| 1 | 2 |\n\n---\n\n\
         ```rust\nfn main() {}\n```\n\n$$ x = sum_(i=1)^n i $$\n\nSiehe @kap-titel. 1500. Jahr -- und \"Anführung\".\n\n\
         Text mit Fußnote[^1] und ^[inline].\n\n[^1]: Die Fußnote.\n",
    );
    ok(&p, None);
}

#[test]
fn cmp_mit_klasse_und_style() {
    let p = Project::from_source(
        "<style>\n.bescheid { text-align: center; font-size: 18pt; font-weight: bold; letter-spacing: 0.15em; margin: 1cm 0; }\n</style>\n\n\
         Sehr geehrte Frau Muster,\n\n<comp class=\"bescheid\">BEWILLIGUNGSBESCHEID</comp>\n\nhiermit wird Ihr Antrag **bewilligt**. \
         Inline <comp style=\"color: #e63946\">rot</comp> im Satz.\n",
    );
    ok(&p, None);
}

#[test]
fn komponenten_props_slots() {
    let p = files(&[
        (
            "+document.ppr",
            "---\nuse: comp/*.ppr\n---\n<Hinweis typ=\"warnung\" breite=\"8cm\">\n  Das ist **wichtig**.\n</Hinweis>\n\n\
             <Karte titel=\"Hallo\">\n  <comp slot=\"fuss\">Fußzeile</comp>\n  Inhalt der Karte\n</Karte>\n\nText <Badge/> im Satz.\n",
        ),
        (
            "comp/hinweis.ppr",
            "---\nprops:\n  typ: string = \"info\"\n  breite: length = 100%\n---\n<style>\n.box { padding: 3mm; border: 1pt solid #ccc; border-radius: 2mm; }\n</style>\n\n\
             <comp class=\"box\" style=\"background: #fff3cd\">\n  {#if typ == \"warnung\"}⚠ {/if}<slot/>\n</comp>\n",
        ),
        ("comp/karte.ppr", "---\nprops:\n  titel: string\n---\n## {titel}\n\n<slot/>\n\n<comp style=\"font-size: 9pt\"><slot name=\"fuss\">Standard</slot></comp>\n"),
        ("comp/badge.ppr", "<comp style=\"background: #222; color: white; padding: 1pt 4pt\">NEU</comp>"),
    ]);
    ok(&p, None);
}

#[test]
fn daten_each_if_filter() {
    let p = files(&[(
        "+document.ppr",
        "---\nprops:\n  kunde: { name: string, firma: string? }\n  posten: [{ text: string, menge: number, preis: number }]\n  datum: date\n---\n\
         # Rechnung an {kunde.name}\n\n{#if kunde.firma}**{kunde.firma}**{:else}Privat{/if}\n\nDatum: {datum | date(\"D. MMMM YYYY\")}\n\n\
         {#each posten as p, i}\n- {i + 1}. {p.text}: {p.menge * p.preis | eur}\n{/each}\n\n\
         {@let summe = sum([p.menge * p.preis for p in posten])}\n\n**Summe: {summe | eur}** ({len(posten)} Posten)\n",
    )]);
    ok(
        &p,
        Some(r#"{"kunde":{"name":"Muster GmbH"},"posten":[{"text":"Beratung","menge":2,"preis":1234.5},{"text":"Reise","menge":1,"preis":99}],"datum":"2026-12-06"}"#),
    );
}

#[test]
fn grid_und_flex() {
    let p = Project::from_source(
        "<comp style=\"display: grid; grid-template-columns: 1fr 2fr; gap: 5mm\">\n  <comp style=\"background: #eee; grid-column: span 2\">Kopf</comp>\n  \
         <comp>Links</comp>\n  <comp>Rechts mit **Text**</comp>\n</comp>\n\n\
         <comp style=\"display: flex; justify-content: space-between; align-items: center\">\n  <comp>A</comp>\n  <comp>B</comp>\n  <comp>C</comp>\n</comp>\n\n\
         <comp style=\"display: flex; flex-direction: column; gap: 2mm\">\n  {#each [1, 2, 3] as n}\n  <comp>Zeile {n}</comp>\n  {/each}\n</comp>\n\n\
         <comp style=\"position: absolute; top: 1cm; right: 1cm; transform: rotate(-8deg); background: gold; padding: 2mm\">Störer!</comp>\n",
    );
    ok(&p, None);
}

#[test]
fn wrapper_component_header_footer_page() {
    let p = files(&[
        (
            "+document.ppr",
            "---\ntitle: Test\nuse: frame.ppr\nnumbering: true\n---\n<Frame>\n# Eins\n\nText\n\n# Zwei\n\nMehr\n</Frame>\n",
        ),
        (
            "frame.ppr",
            "<style>\n@page { size: A5; margin: 2cm; }\nbody { font-size: 11pt; text-align: justify; }\nh1 { break-before: page; color: #336; }\n</style>\n\n\
             <Header style=\"text-align: right\">{meta.title}</Header>\n<Footer skip-first style=\"text-align: center\">Seite {page} von {pages}</Footer>\n\n<slot/>\n",
        ),
    ]);
    assert!(ok(&p, None) >= 2);
}

#[test]
fn std_report_und_include() {
    let p = files(&[
        (
            "+document.ppr",
            "---\ntitle: Mein Konzept\nauthor: Test\nuse:\n  - std/norm/report\n  - std/comp/title-page\n  - std/comp/toc\n---\n\
             <report title=\"Mein Konzept\">\n<title-page title=\"Mein Konzept\" subtitle=\"Design\" date=\"März 2026\"/>\n\n<toc/>\n\n<include src=\"kapitel/*.ppr\"/>\n</report>\n",
        ),
        ("kapitel/01.ppr", "# Vision\n\n## Kern\n\nText.\n"),
        ("kapitel/02.ppr", "<style>\np { font-style: italic; }\n</style>\n\n# Welt\n\nKursiv nur hier.\n"),
    ]);
    ok(&p, None);
}

#[test]
fn fehler_mit_zeilen() {
    let e = err(&Project::from_source("Text\n\n<Logoo/>\n"));
    assert!(e.contains(":3:") && e.contains("Logoo"), "{e}");

    let e = err(&Project::from_source("<style>\n.x { colour: red; }\n</style>\n<comp class=\"x\">a</comp>\n"));
    assert!(e.contains("colour") && e.contains("color"), "{e}");

    let e = err(&Project::from_source("Hallo {unbekannt}\n"));
    assert!(e.contains("unbekannt") && e.contains(":1"), "{e}");

    let e = err(&files(&[("+document.ppr", "---\nuse: comp/*.ppr\n---\n<Karte/>\n"), ("comp/karte.ppr", "---\nprops:\n  titel: string\n---\n{titel}\n")]));
    assert!(e.contains("titel") && e.contains(":4"), "{e}");

    let e = err(&Project::from_source("<comp class=\"fehlt\">x</comp>"));
    assert!(e.contains(".fehlt"), "{e}");

    // Eigener std/-Ordner im Projekt ist verboten
    let e = err(&files(&[("+document.ppr", "# Hallo"), ("std/eigen.ppr", "X")]));
    assert!(e.contains("std/") && e.contains("reserved"), "{e}");

    // Altes layout: gibt hilfreichen Hinweis
    let e = err(&Project::from_source("---\nlayout: std/norm/report\n---\nHallo"));
    assert!(e.contains("layout:") && e.contains("slot"), "{e}");

    // Öffnen und Schließen müssen exakt gleich geschrieben sein
    let e = err(&Project::from_source("---\nuse: std/paper/a4\n---\n<a4>Hallo</A4>"));
    assert!(e.contains("</A4>") && e.contains("<a4>"), "{e}");
}

#[test]
fn css_variablen_und_theme_tokens() {
    let p = Project::from_source(
        "<style>\n         :root { --accent: #0f766e; --abstand: 4mm; }\n         .box { border-left: 1mm solid var(--accent); background: var(--surface); padding: var(--abstand); border-radius: var(--radius); color: var(--text); }\n         .sub { color: var(--muted); }\n         </style>\n\n         <comp class=\"box\">Hallo Theme</comp>\n         <comp class=\"sub\">Gedimmt</comp>\n",
    );
    let src = p.typst_source(&Options::default()).unwrap();
    assert!(src.contains("#0f766e"), "{src}");
    assert!(src.contains("#f8fafc"), "{src}");
    assert_eq!(ok(&p, None), 1);

    let e = err(&Project::from_source("<comp style=\"color: var(--unbekannt)\">x</comp>"));
    assert!(e.contains("--unbekannt"), "{e}");
}

#[test]
fn lokalisierung_de_en_und_currency() {
    let en = Project::from_source(
        "---\nlang: en\nprops:\n  price: number\n  date: date\n---\n\
         Price: {price | currency(\"USD\")}, Euro: {price | eur}, Num: {price | num(2)}, Pct: {0.125 | percent(1)}, Date: {date | date}\n",
    );
    assert_eq!(ok(&en, Some(r#"{"price": 1234.5, "date": "2026-12-06"}"#)), 1);

    let de = Project::from_source(
        "---\nlang: de\nprops:\n  price: number\n  date: date\n---\n\
         Preis: {price | currency(\"CHF\")}, USD: {price | currency(\"USD\")}, Datum: {date | date(\"D. MMMM YYYY\")}\n",
    );
    assert_eq!(ok(&de, Some(r#"{"price": 1234.5, "date": "2026-12-06"}"#)), 1);
}

#[test]
fn svg_export_und_prepared_serienbrief() {
    let p = Project::from_source("---\nprops:\n  name: string\n---\n# Hallo {name}\n");
    let prepared = p.prepare().unwrap();
    for who in ["Anna", "Ben", "Clara"] {
        let data = parse_json(&format!(r#"{{"name":"{who}"}}"#)).unwrap();
        let opts = Options { data: Some(&data), today: Some((2026, 12, 6)), ..Default::default() };
        let pdf = prepared.render(&opts).unwrap();
        assert!(pdf.pdf.starts_with(b"%PDF"));
        let svg = prepared.render_svg(&opts).unwrap();
        assert_eq!(svg.pages.len(), 1);
        assert!(svg.pages[0].contains("<svg"), "kein SVG");
    }
}

#[test]
fn dynamic_class_style_und_page_first() {
    let p = Project::from_source(
        r#"---
use:
  - std/paper/a5
  - std/comp/spacer
  - std/comp/page-break
props:
  tone: string
  farbe: string
  gap: length = 6mm
---
<style>
@page :first { header: none; footer: none; }
.badge { padding: 2mm; }
.ok { color: var(--success); }
.warn { color: var(--warning); }
</style>
<Header>Kopfzeile</Header>
<Footer>Fußzeile</Footer>
<a5 landscape={true} margin="12mm">
  <comp class="badge {tone}" style="border-left: 1mm solid {farbe}">Status</comp>
  <spacer size={gap}/>
  <page-break/>
  Zweite Seite
</a5>
"#,
    );
    let data = parse_json(r##"{"tone":"ok","farbe":"#0f766e"}"##).unwrap();
    let pages = p.extract_text(&Options { data: Some(&data), today: None , ..Default::default() }).unwrap();
    assert_eq!(pages.len(), 2);
    assert!(pages[0].contains("Status"));
    assert!(!pages[0].contains("Kopfzeile"), "Seite 1 sollte wegen @page :first keine Kopfzeile haben: {}", pages[0]);
    assert!(pages[1].contains("Kopfzeile"), "Seite 2 braucht Kopfzeile: {}", pages[1]);
    assert!(pages[1].contains("Fußzeile"), "Seite 2 braucht Fußzeile: {}", pages[1]);
}

#[test]
fn zip_roundtrip() {
    let p = files(&[("+document.ppr", "# Hallo")]);
    let zip = p.to_zip().unwrap();
    let back = Project::from_zip(&zip).unwrap();
    assert_eq!(back.entry(), "+document.ppr");
    ok(&back, None);
}

#[test]
fn svg_und_trifold_case_insensitive() {
    let icon = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><circle cx="12" cy="12" r="9"/></svg>"#;
    let p = files(&[
        (
            "+document.ppr",
            "---\nuse: STD/PAPER/TrifoldWrap\n---\n\
             <style>\n\
             .box { width: 50mm; margin: 4mm auto 0 auto; border-radius: 4mm 4mm 0 0; color: #37b5be; }\n\
             </style>\n\
             <trifold-wrap>\n\
               <comp slot=\"Cover\" class=\"box\"><svg src=\"icon.svg\" width=\"6mm\"/> Titel</comp>\n\
               <comp slot=\"INSIDE-LEFT\"><svg viewBox=\"0 0 10 10\" width=\"5mm\"><rect width=\"10\" height=\"10\" fill=\"currentColor\"/></svg></comp>\n\
             </trifold-wrap>\n",
        ),
        ("icon.svg", icon),
    ]);
    assert_eq!(ok(&p, None), 2);
}

#[test]
fn std_paper_norm_comp_case_insensitive() {
    // Freie Kombination aus std/paper + std/comp, case-insensitiv
    let p = Project::from_source(
        "---\nuse:\n  - std/paper/A4\n  - std/comp/german-letterwindow\n  - std/comp/Fold-Marks\n  - std/comp/Callout\n  - std/comp/Checklist\n---\n\
         <a4 margin=\"25mm\">\n\
           <fold-marks form=\"B\"/>\n\
           <GermanLetterwindow form=\"B\" sender=\"Absender · Weg 1 · Berlin\" recipient=\"Firma GmbH\nStraße 2\n10115 Berlin\"/>\n\
           <callout title=\"Hinweis\" tone=\"info\">Alles sind einfach Komponenten.</callout>\n\
           <checklist items={[\"Punkt 1\", \"Punkt 2\"]}/>\n\
         </a4>\n",
    );
    assert_eq!(ok(&p, None), 1);

    // 1/3 A4 Flyer-Bogen (3× DIN lang auf A4 quer)
    let f = Project::from_source(
        "---\nuse: std/paper/flyer-third\n---\n<flyer-third>Hallo 1/3 A4</flyer-third>\n",
    );
    assert_eq!(ok(&f, None), 1);

    // DIN 5008 A, US Letter, Thesis, Cards Sheet, Bifold, Trifold-Z
    let n = Project::from_source(
        "---\nuse:\n  - std/norm/DIN5008A\n---\n<din5008-a sender=\"A · B\" recipient=\"X\nY\" subject=\"Test\" date=\"06.12.2026\">Hallo</din5008-a>\n",
    );
    assert_eq!(ok(&n, None), 1);

    let c = Project::from_source(
        "---\nuse: std/paper/cards-sheet\n---\n<cards-sheet>Visitenkarte</cards-sheet>\n",
    );
    assert_eq!(ok(&c, None), 1);
}
