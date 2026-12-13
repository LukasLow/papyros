
//! Sammel-Bundle kleiner Codegen-/CSS-/Markdown-Bugs (todo #25, #32) plus
//! Seitenzahlen aus `numbering: true` im Projektkopf.

use papyros::{Json, Options, Project, parse_json};

fn opts() -> Options<'static> {
    Options { data: None, today: Some((2026, 12, 6)), ..Default::default() }
}

fn opts_mit(data: &Json) -> Options<'_> {
    Options { data: Some(data), today: Some((2026, 12, 6)), ..Default::default() }
}

fn fehler_text(e: Vec<papyros::Diagnostic>) -> String {
    e.iter().map(|d| d.to_string()).collect::<Vec<_>>().join("\n")
}

/// Erzeugter Typst-Code ohne die Prelude (die interessiert hier nicht).
fn code(src: &str) -> String {
    let p = Project::from_source(src);
    let typst = match p.typst_source(&opts()) {
        Ok(t) => t,
        Err(e) => panic!("unerwarteter Fehler:\n{}", fehler_text(e)),
    };
    match typst.find("// ── Ende Prelude") {
        Some(i) => typst[i..].to_string(),
        None => typst,
    }
}

/// Fehler beim Erzeugen des Typst-Codes (Codegen-Diagnostik).
fn fehler(src: &str) -> String {
    fehler_daten(src, None)
}

fn fehler_daten(src: &str, data: Option<&Json>) -> String {
    let p = Project::from_source(src);
    let opts = Options { data, today: Some((2026, 12, 6)), ..Default::default() };
    match p.typst_source(&opts) {
        Ok(_) => String::new(),
        Err(e) => fehler_text(e),
    }
}

/// Text je Seite – panikt mit dem Typst-Code, wenn die Kompilierung scheitert.
fn seiten(src: &str) -> Vec<String> {
    let p = Project::from_source(src);
    match p.extract_text(&opts()) {
        Ok(s) => s,
        Err(e) => {
            let typst = p.typst_source(&opts()).unwrap_or_default();
            panic!("Render-Fehler:\n{}\n--- Typst ---\n{typst}", fehler_text(e))
        }
    }
}

fn kompakt(s: &str) -> String {
    s.chars().filter(|c| !c.is_whitespace()).collect()
}

// ── A: todo #25 ───────────────────────────────────────────────────

#[test]
fn tabellen_header_wird_auf_die_spaltenzahl_aufgefuellt() {
    // Kopfzeile hat eine Zelle, die Tabelle zwei Spalten (die Datenzeile hat zwei).
    // Der Kopf muss auf zwei Zellen aufgefüllt werden, sonst fehlt die zweite Spalte.
    let c = code("| A |\n|---|---|\n| 1 | 2 |\n");
    assert_eq!(c.matches("#std.strong[").count(), 2, "Kopfzeile nicht aufgefüllt: {c}");
}

#[test]
fn klassenfehler_im_grid_wird_nur_einmal_gemeldet() {
    // `element_style` wurde im Grid einmal für colspan/rowspan und einmal beim
    // Ausgeben ausgewertet – der Fehler kam dadurch doppelt.
    let e = fehler("<comp style=\"display: grid\">\n<comp class=\"gibtsnicht\">X</comp>\n</comp>\n");
    // (Der Hinweis nennt die Klasse noch einmal – deshalb auf die Meldung zählen.)
    assert_eq!(e.matches("undefined CSS class").count(), 1, "Fehler doppelt gemeldet:\n{e}");
}

#[test]
fn display_none_erzeugt_keine_leere_grid_zelle() {
    let c = code(
        "<comp style=\"display: grid; grid-template-columns: 1fr 1fr\">\n\
         <comp style=\"display: none\">weg</comp>\n<comp>da</comp>\n</comp>\n",
    );
    assert!(!c.contains("[]"), "verstecktes Element belegt eine leere Zelle:\n{c}");
}

#[test]
fn let_im_grid_wird_vor_die_zellen_gezogen() {
    let s = seiten("<comp style=\"display: grid\">\n{@let x = 2}\n<comp>{x}</comp>\n</comp>\n");
    assert!(s[0].contains('2'), "gehoistetes {{@let}} wirkt nicht: {s:?}");
}

#[test]
fn header_set_regel_wird_terminiert() {
    // `#set std.page(header: …)` mitten im Absatz braucht ein `;` oder einen
    // Zeilenumbruch, sonst meldet Typst „expected semicolon or line break“.
    let s = seiten("Vorher <Header>Kopf</Header> nachher\n");
    let text = s.join(" ");
    assert!(text.contains("Vorher") && text.contains("nachher"), "{s:?}");
}

#[test]
fn svg_breite_aus_ausdruck_wird_als_laenge_gesetzt() {
    let src = "---\nprops:\n  breite: number = 20\n---\n\
               Text <svg viewBox=\"0 0 10 10\" width={breite}><rect width=\"10\" height=\"10\"/></svg> Ende\n";
    let c = code(src);
    assert!(c.contains("__pp_len_val((breite))"), "Ausdruck nicht als Länge übersetzt:\n{c}");
    seiten(src);
}

#[test]
fn block_svg_ohne_baseline_inline_svg_mit() {
    let block = code("<svg viewBox=\"0 0 10 10\" width=\"5mm\">\n<rect width=\"10\" height=\"10\"/>\n</svg>\n");
    assert!(!block.contains("baseline"), "Block-SVG mit Text-Grundlinie:\n{block}");
    let inline = code("Text <svg viewBox=\"0 0 10 10\" width=\"5mm\"><rect width=\"10\" height=\"10\"/></svg> Ende\n");
    assert!(inline.contains("baseline: 12%"), "Inline-SVG ohne Grundlinie:\n{inline}");
}

#[test]
fn css_deklaration_ohne_doppelpunkt_meldet_fehler() {
    let e = fehler("<style>\n.x { color red; }\n</style>\n<comp class=\"x\">a</comp>\n");
    assert!(e.contains("color red"), "stumm geschluckt:\n{e}");
    assert!(e.contains("`:`"), "Hinweis auf das fehlende `:` fehlt:\n{e}");
}

#[test]
fn css_fehlendes_semikolon_meldet_fehler() {
    let e = fehler("<style>\n.x { color: red\n  background: blue }\n</style>\n<comp class=\"x\">a</comp>\n");
    assert!(e.contains("`;`"), "fehlendes `;` nicht gemeldet:\n{e}");
}

#[test]
fn css_fuehrender_punkt_ist_erlaubt() {
    // `.5pt`/`.5mm` sind gültige CSS-Längen (schon behoben, Test bleibt).
    let c = code("<style>\n.x { padding: .5pt; margin: .5mm; }\n</style>\n<comp class=\"x\">a</comp>\n");
    assert!(c.contains("0.5pt") && c.contains("0.5mm"), "führender Punkt nicht unterstützt:\n{c}");
}

#[test]
fn page_first_margin_und_background_werden_gemeldet() {
    let p = Project::from_source(
        "<style>\n@page { margin: 2cm; }\n@page :first { margin: 5cm; background: #eee; }\n</style>\nHallo\n",
    );
    let w = match p.check(&opts()) {
        Ok(w) => fehler_text(w),
        Err(e) => panic!("unerwarteter Fehler:\n{}", fehler_text(e)),
    };
    assert!(w.contains(":first") && w.contains("margin"), "Ränder von :first still geschluckt:\n{w}");
    assert!(w.contains("background"), "Hintergrund von :first still geschluckt:\n{w}");
}

#[test]
fn markdown_url_mit_klammern() {
    let c = code("[Link](https://example.com/a_(b))\n");
    assert!(c.contains("https://example.com/a_(b)"), "URL an der Klammer abgeschnitten:\n{c}");
}

#[test]
fn vier_backtick_codeblock() {
    let c = code("````rust\nfn main() {}\n````\n");
    assert!(c.contains("lang: \"rust\""), "Sprache des Codeblocks falsch:\n{c}");
    assert!(!c.contains("`rust"), "Backtick landet in der Sprache:\n{c}");
}

#[test]
fn ausdruck_in_markdown_url_ist_ein_fehler() {
    let data = parse_json(r#"{"ziel":"https://example.com"}"#).unwrap();
    let src = "---\nprops:\n  ziel: string\n---\n[Link]({ziel})\n";
    let e = fehler_daten(src, Some(&data));
    assert!(e.to_lowercase().contains("link"), "Ausdruck in Markdown-URL still geschluckt:\n{e}");
    assert!(!e.contains('\u{e000}'), "Platzhalter-Zeichen leckt in die Meldung:\n{e}");
    let e2 = fehler_daten(src, Some(&data));
    assert!(!e2.contains('!'), "kein Plausibilitätsfehler erwartet:\n{e2}");
}

#[test]
fn ausdruck_im_markdown_bild_ist_ein_fehler() {
    let data = parse_json(r#"{"alt":"Logo","img":"logo.svg"}"#).unwrap();
    let src = "---\nprops:\n  alt: string\n  img: string\n---\n![{alt}]({img})\n";
    let e = fehler_daten(src, Some(&data));
    assert!(e.to_lowercase().contains("image"), "Ausdruck im Bildpfad still geschluckt:\n{e}");
    assert!(!e.contains('\u{e000}'), "Platzhalter-Zeichen leckt in die Meldung:\n{e}");
}

// ── B: todo #32 ───────────────────────────────────────────────────

#[test]
fn fussnote_ohne_definition_meldet_die_richtige_zeile() {
    let e = fehler("Zeile eins\n\nText mit [^x].\n");
    assert!(e.contains("[^x]") || e.contains("^x"), "Fußnote nicht gemeldet:\n{e}");
    assert!(e.contains(":3:"), "Fußnote ohne Zeilennummer:\n{e}");
}

#[test]
fn bild_fehler_meldet_die_richtige_zeile() {
    let e = fehler("Zeile eins\n\n![Bild](gibtsnicht.png)\n");
    assert!(e.contains("gibtsnicht.png"), "fehlende Bilddatei nicht gemeldet:\n{e}");
    assert!(e.contains(":3:"), "Bildfehler ohne Zeilennummer:\n{e}");
}

#[test]
fn ungueltige_namen_in_grid_und_flex_werden_geprueft() {
    let e = fehler("<comp style=\"display: grid\">\n{#each [1] as 1x}\n<comp>a</comp>\n{/each}\n</comp>\n");
    assert!(e.contains("invalid"), "ungültiger Name in {{#each}} im Grid nicht gemeldet:\n{e}");
    let e = fehler("<comp style=\"display: grid\">\n{#each [1] as x}\n{@let 2y = 3}\n<comp>{x}</comp>\n{/each}\n</comp>\n");
    assert!(e.contains("invalid"), "ungültiger Name in {{@let}} im Grid nicht gemeldet:\n{e}");
}

#[test]
fn svg_in_grossschreibung_verliert_root_attribute() {
    let c = code("<SVG width=\"30\" height=\"30\" viewBox=\"0 0 10 10\">\n<rect width=\"10\" height=\"10\"/>\n</SVG>\n");
    assert!(!c.contains("width=\\\"30\\\""), "Größe aus dem SVG-Wurzeltag nicht entfernt:\n{c}");
    assert!(!c.contains("height=\\\"30\\\""), "Größe aus dem SVG-Wurzeltag nicht entfernt:\n{c}");
}

#[test]
fn svg_mit_dynamischer_klasse() {
    let src = "---\nprops:\n  ton: string\n---\n<style>\n.rot { color: #e63946; }\n</style>\n\
               Text <svg class={ton} viewBox=\"0 0 10 10\"><rect width=\"10\" height=\"10\"/></svg> Ende\n";
    let data = parse_json(r#"{"ton":"rot"}"#).unwrap();
    let p = Project::from_source(src);
    let t = p.typst_source(&opts_mit(&data)).unwrap_or_else(|e| panic!("{}", fehler_text(e)));
    assert!(t.contains("__cls"), "dynamische Klasse am <svg> ignoriert:\n{t}");
}

#[test]
fn display_none_auf_komponente_und_svg() {
    let p = Project::from_files([
        (
            "+document.ppr".to_string(),
            "---\nuse: comp/*.ppr\n---\n<style>\n.weg { display: none; }\n</style>\n\
             <Karte class=\"weg\"/>\n\n<sVg class=\"weg\" viewBox=\"0 0 10 10\"><rect width=\"10\" height=\"10\"/></sVg>\n\nSichtbar\n"
                .as_bytes()
                .to_vec(),
        ),
        ("comp/karte.ppr".to_string(), b"KARTE".to_vec()),
    ])
    .unwrap();
    let s = p.extract_text(&opts()).unwrap_or_else(|e| panic!("{}", fehler_text(e)));
    let text = s.join("\n");
    assert!(!text.contains("KARTE"), "display: none auf Komponente ignoriert: {text}");
    let c = p.typst_source(&opts()).unwrap();
    assert!(!c.contains("std.image"), "display: none auf <svg> ignoriert:\n{c}");
}

#[test]
fn svg_src_null_ist_sicher() {
    let src = "---\nprops:\n  icon: image?\n---\nText\n\n<svg src={icon}/>\n\nEnde\n";
    let s = seiten(src);
    assert!(s[0].contains("Text") && s[0].contains("Ende"), "{s:?}");
}

// ── C: numbering: true → Seitenzahlen ─────────────────────────────

fn absaetze(n: usize) -> String {
    (0..n)
        .map(|i| {
            format!("Absatz {i}: Lorem ipsum dolor sit amet, consectetur adipiscing elit, sed do eiusmod tempor incididunt ut labore et dolore magna aliqua.\n\n")
        })
        .collect()
}

#[test]
fn numbering_true_setzt_seitenzahlen_auf_allen_seiten() {
    let doc = format!("---\nuse: std/paper/a5\nnumbering: true\n---\n<a5>\n{}</a5>\n", absaetze(60));
    let s = seiten(&doc);
    assert!(s.len() >= 3, "mehrseitiges Dokument erwartet: {}", s.len());
    for (i, seite) in s.iter().enumerate() {
        let erwartet = format!("{}", i + 1);
        let text = kompakt(seite);
        assert!(text.ends_with(&erwartet), "Seitenzahl „{erwartet}“ fehlt auf Seite {}: …{}", i + 1, &text[text.len().saturating_sub(20)..]);
    }
}

#[test]
fn ohne_numbering_keine_seitenzahlen() {
    let doc = format!("---\nuse: std/paper/a5\n---\n<a5>\n{}</a5>\n", absaetze(60));
    let s = seiten(&doc);
    assert!(s.len() >= 3, "mehrseitiges Dokument erwartet: {}", s.len());
    assert!(!kompakt(&s[0]).ends_with('1'), "ohne `numbering` keine Seitenzahl erwartet: {s:?}");
}
