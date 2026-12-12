//! Regressionstests für CSS-Detailbugs (siehe `todo.md`, Runde 3/4).
//!
//! Deckt ab: `auto` nur wo CSS es erlaubt, partielle Ränder, `@page :left/:right`
//! mit Basis-`@page`, `url(…)` in globalen `.css`-Klassen, Kommentare/`{…}`-Ausdrücke,
//! `columns`/`gap`, `top`/`left` ohne `position`, `white-space: nowrap`, `li`,
//! Selektor-Validierung sowie Injection-Härtung für `rgb()`/`cmyk()`/`transform`.

use papyros::css::{Display, compute, compute_page, default_vars, parse_decls, parse_sheet, Styled};
use papyros::{Options, Project};

/// Einzelne Deklaration auswerten, Fehler als Text.
fn styled(decl: &str) -> Result<Styled, String> {
    let decls = parse_decls(decl, 1);
    compute(&decls, "test.prs", &default_vars(), &|_| Ok(String::new()))
        .map_err(|e| e.iter().map(|d| d.message.clone()).collect::<Vec<_>>().join("\n"))
}

/// Deklaration muss fehlschlagen und die Meldung `needle` enthalten.
fn assert_err(decl: &str, needle: &str) {
    match styled(decl) {
        Ok(s) => panic!("{decl} muss ein Fehler sein, bekam aber {s:?}"),
        Err(msg) => assert!(
            msg.to_lowercase().contains(&needle.to_lowercase()),
            "{decl}: Fehlermeldung soll `{needle}` nennen, war: {msg}"
        ),
    }
}

/// `@page`-Deklaration auswerten.
fn page(decl: &str) -> Result<Styled, String> {
    let decls = parse_decls(decl, 1);
    compute_page(&decls, "test.prs", &default_vars(), &|_| Ok(String::new()))
        .map_err(|e| e.iter().map(|d| d.message.clone()).collect::<Vec<_>>().join("\n"))
}

fn files(list: &[(&str, &str)]) -> Project {
    Project::from_files(list.iter().map(|(k, v)| (k.to_string(), v.as_bytes().to_vec()))).expect("Projekt")
}

/// Erzeugter Typst-Code; Fehler als Panik mit Meldung.
fn typst(p: &Project) -> String {
    p.typst_source(&Options::default())
        .unwrap_or_else(|e| panic!("Codegen-Fehler:\n{}", e.iter().map(|d| d.to_string()).collect::<Vec<_>>().join("\n")))
}

fn source_typst(src: &str) -> String {
    typst(&Project::from_source(src))
}

/// Warnungen einer Kompilierung (nur Check, kein PDF).
fn warnings(p: &Project) -> Vec<String> {
    match p.check(&Options::default()) {
        Ok(w) => w.iter().map(|d| d.to_string()).collect(),
        Err(e) => panic!("Check-Fehler:\n{}", e.iter().map(|d| d.to_string()).collect::<Vec<_>>().join("\n")),
    }
}

fn block_value(s: &Styled, key: &str) -> Option<String> {
    s.block.iter().find(|(k, _)| k == key).map(|(_, v)| v.clone())
}

// ── `auto` nur, wo CSS es erlaubt ─────────────────────────────────

#[test]
fn auto_nur_bei_laengen_eigenschaften() {
    // `auto` ist keine gültige Länge für Schriftgröße, Zeilenhöhe, Radius usw.
    assert_err("font-size: auto;", "auto");
    assert_err("line-height: auto;", "auto");
    assert_err("border-radius: auto;", "auto");
    assert_err("letter-spacing: auto;", "auto");
    assert_err("text-indent: auto;", "auto");

    // Wo CSS `auto` kennt, bleibt es erlaubt.
    let s = styled("width: auto;").unwrap();
    assert_eq!(s.width.as_deref(), Some("auto"));
    assert_eq!(styled("height: auto;").unwrap().height.as_deref(), Some("auto"));
    assert_eq!(styled("min-height: auto;").unwrap().height.as_deref(), Some("auto"));
    let s = styled("position: absolute; top: auto;").unwrap();
    assert_eq!(s.position.as_ref().unwrap().top.as_deref(), Some("auto"));
    // `margin: auto` zentriert den Block und wird nicht als Länge nach Typst gegeben.
    let s = styled("margin: auto;").unwrap();
    assert!(s.center_block, "margin: auto zentriert");
    assert!(!s.margin.as_ref().unwrap().iter().any(|m| m == "auto"), "kein `auto` in Typst-Rändern");
}

// ── Partielle Ränder ─────────────────────────────────────────────

#[test]
fn partieller_rand_nullt_gegenseite_nicht() {
    let s = styled("margin-top: 5mm;").unwrap();
    assert_eq!(s.margin_set, [true, false, false, false], "nur oben ist gesetzt");

    let s = styled("margin-bottom: 3mm;").unwrap();
    assert_eq!(s.margin_set, [false, false, true, false]);

    let s = styled("margin: 4mm 0;").unwrap();
    assert_eq!(s.margin_set, [true, true, true, true], "die Kurzform setzt alle Seiten");

    // Absätze: nur `margin-top` → oben, die Gegenseite bleibt beim Standard.
    let code = source_typst("<style>\np { margin-top: 5mm; }\n</style>\n\nAbsatz eins.\n\nAbsatz zwei.\n");
    assert!(code.contains("above: 5mm"), "margin-top landet in `above`: {code}");
    assert!(!code.contains("below: 0pt"), "die Gegenseite wird nicht genullt: {code}");
    assert!(!code.contains("calc.max(5mm, 0pt)"), "kein spacing über beide Seiten: {code}");

    // Überschriften: `margin-bottom` allein setzt nur `below`.
    let code = source_typst("<style>\nh2 { margin-bottom: 3mm; }\n</style>\n\n## Titel\n\nText\n");
    assert!(code.contains("below: 3mm"), "{code}");
    assert!(!code.contains("above: 0pt"), "{code}");

    // Klassen auf <cmp>: dito.
    let code = source_typst("<style>\n.kopf { margin-top: 6mm; }\n</style>\n\n<cmp class=\"kopf\">Kopf</cmp>\n");
    assert!(code.contains("above: 6mm"), "{code}");
    assert!(!code.contains("below: 0pt"), "{code}");
}

#[test]
fn element_rule_unterstuetzt_hoehe_und_zentrierung() {
    // `height` wurde bei Element-Selektoren still ignoriert.
    let code = source_typst("<style>\nh2 { height: 12mm; }\n</style>\n\n## Titel\n");
    assert!(code.contains("height: 12mm"), "height kommt beim Element an: {code}");

    // `margin: 0 auto` zentriert (statt wie bisher wirkungslos zu sein).
    let code = source_typst("<style>\nh2 { width: 60mm; margin: 0 auto; }\n</style>\n\n## Titel\n");
    assert!(code.contains("std.align(") && code.contains("center"), "margin: 0 auto zentriert: {code}");
}

#[test]
fn element_rule_meldet_nicht_unterstuetzte_eigenschaften() {
    // `margin-left`/`position`/`background-image` können Element-Selektoren nicht
    // abbilden – das muss eine Warnung sein, kein stilles Ignorieren.
    let p = Project::from_source("<style>\np { margin-left: 5mm; }\n</style>\n\nAbsatz.\n");
    let w = warnings(&p);
    assert!(w.iter().any(|m| m.contains("margin-left")), "Warnung zu margin-left: {w:?}");

    let p = Project::from_source("<style>\nh2 { position: absolute; top: 2mm; }\n</style>\n\n## Titel\n");
    let w = warnings(&p);
    assert!(w.iter().any(|m| m.contains("position")), "Warnung zu position: {w:?}");
}

#[test]
fn seitenraender_von_null_warnen_nicht() {
    // `margin: 7mm 0 3mm 0` setzt links/rechts nur 0 – das ist nichts Unterstütztes zu melden.
    let p = Project::from_source("<style>\nh1 { margin: 7mm 0 3mm 0; }\n</style>\n\n# Titel\n");
    let w = warnings(&p);
    assert!(!w.iter().any(|m| m.contains("margin")), "keine Rand-Warnung erwartet: {w:?}");
}

// ── `@page :left`/`:right` mit Basis-`@page` ──────────────────────

#[test]
fn page_left_mergt_mit_basis_raendern() {
    let code = source_typst(
        "<style>\n@page { size: A4; margin: 20mm 15mm; }\n@page :left { margin-left: 30mm; }\n</style>\n\nHallo\n",
    );
    let line = code.lines().find(|l| l.starts_with("#set std.page(") && l.contains("margin")).expect("Seiten-Setup mit Rändern");
    // `margin-left` einer linken Seite ist der Außenrand; die übrigen Seiten erben
    // von der Basis-Regel (`20mm`/`15mm`).
    assert!(line.contains("outside: 30mm"), "linker Rand aus :left: {line}");
    assert!(line.contains("inside: 15mm"), "rechter Rand aus der Basis: {line}");
    assert!(line.contains("top: 20mm"), "oberer Rand aus der Basis: {line}");
    assert!(line.contains("binding: std.left"), "Binding mit `std.left` (Props dürfen `left` nicht überschreiben): {line}");
    assert!(!line.contains("auto"), "kein `auto` in Typst-Rändern: {line}");
}

#[test]
fn partial_pagerand_ohne_basis_bleibt_gueltig() {
    // Nur `margin-top` in @page: die übrigen Seiten dürfen nicht als `auto` in Typst landen.
    let s = page("margin-top: 10mm;").unwrap();
    let m = s.page_margin.as_ref().unwrap();
    assert_eq!(m[0], "10mm");
    let code = source_typst("<style>\n@page { margin-top: 10mm; }\n</style>\n\nHallo\n");
    let line = code.lines().find(|l| l.starts_with("#set std.page(") && l.contains("margin")).expect("Seiten-Setup mit Rändern");
    assert!(!line.contains("auto"), "kein `auto` in Typst-Rändern: {line}");
}

// ── `url(…)` in globalen `.css`-Klassen ──────────────────────────

#[test]
fn url_in_globaler_css_relativ_zur_css_datei() {
    let p = files(&[
        ("+document.prs", "---\nuse: styles/base.css\n---\n\n<cmp class=\"foto\">Bild</cmp>\n"),
        ("styles/base.css", ".foto { background-image: url(\"bild.png\"); width: 20mm; height: 10mm; }\n"),
        ("styles/bild.png", "\u{89}PNG"),
    ]);
    let code = typst(&p);
    assert!(code.contains("/styles/bild.png"), "url relativ zur .css-Datei: {code}");
    assert!(!code.contains("\"/bild.png\""), "nicht relativ zum Dokument: {code}");
}

// ── Kommentare und `{…}`-Ausdrücke ───────────────────────────────

#[test]
fn strip_comments_kennt_quotes_und_slash() {
    // `/*/` ist CSS-korrekt ein offener Kommentar bis zum Ende (kein implizites `*/`).
    let rules = parse_sheet(".a { color: red; }\n/*/ .b { color: blue; }\n", 1, "x").unwrap();
    assert_eq!(rules.len(), 1, "alles nach `/*/` ist Kommentar: {rules:?}");
    assert_eq!(rules[0].selector, papyros::css::Selector::Class("a".into()));

    // `/*` in einer Zeichenkette beginnt keinen Kommentar.
    let rules = parse_sheet(".a { font-family: \"/*\"; color: red; }\n", 1, "x").unwrap();
    assert_eq!(rules.len(), 1);
    assert_eq!(rules[0].decls.len(), 2, "Zeichenkette bleibt heil: {:?}", rules[0].decls);
    assert_eq!(rules[0].decls[0].value, "\"/*\"");

    // Ein normaler Kommentar verschwindet weiter, Zeilen zählen mit.
    let rules = parse_sheet(".a { /* rot */ color: red; }\n", 1, "x").unwrap();
    assert_eq!(rules[0].decls.len(), 1);
}

#[test]
fn dynamischer_wert_mit_klammer_im_string() {
    let s = styled(r#"width: {"}" if breit else "10mm"};"#).unwrap();
    let w = s.width.unwrap();
    assert!(w.contains("__pp_len_val"), "Ausdruck bleibt Ausdruck: {w}");
    assert!(w.contains('}'), "String bleibt String: {w}");
}

// ── columns / gap ────────────────────────────────────────────────

#[test]
fn columns_und_gap_reihenfolge() {
    // `gap` nach `columns` muss den Spaltenabstand nachziehen.
    let s = styled("columns: 2; gap: 5mm;").unwrap();
    let (n, gap) = s.columns.clone().unwrap();
    assert_eq!(n, "2");
    assert_eq!(gap.as_deref(), Some("5mm"), "gap nach columns wirkt");

    // … und umgekehrt.
    let s = styled("gap: 5mm 3mm; columns: 2;").unwrap();
    assert_eq!(s.columns.unwrap().1.as_deref(), Some("3mm"));

    // Null Spalten sind ungültig.
    assert_err("columns: 0;", "spalten");
    assert_err("column-count: 0;", "spalten");
}

// ── position / offsets ──────────────────────────────────────────

#[test]
fn offsets_brauchen_position() {
    assert_err("top: 2mm;", "position");
    assert_err("left: 1cm;", "position");
    assert_err("position: relative; top: 2mm;", "position");

    let s = styled("position: absolute; top: 2mm;").unwrap();
    assert_eq!(s.position.as_ref().unwrap().top.as_deref(), Some("2mm"));
    // Reihenfolge der Deklarationen darf egal sein.
    let s = styled("top: 2mm; position: fixed;").unwrap();
    let pos = s.position.unwrap();
    assert!(pos.fixed);
    assert_eq!(pos.top.as_deref(), Some("2mm"));
}

// ── white-space ─────────────────────────────────────────────────

#[test]
fn nowrap_ueberschreibt_display_nicht() {
    let s = styled("display: block; white-space: nowrap;").unwrap();
    assert_eq!(s.display, Display::Block, "explizites display gewinnt");

    let s = styled("white-space: nowrap;").unwrap();
    assert_eq!(s.display, Display::Inline, "nowrap macht Text inline");

    let s = styled("white-space: pre-line;").unwrap();
    assert!(s.pre_line);
}

// ── li-Selektor ─────────────────────────────────────────────────

#[test]
fn li_stylt_eintraege_nicht_die_liste() {
    let code = source_typst("<style>\nli { padding-left: 2mm; }\n</style>\n\n- eins\n- zwei\n");
    assert!(code.contains("std.list.item"), "li wirkt auf Einträge: {code}");
    assert!(!code.contains("#show std.list: "), "nicht auf die ganze Liste: {code}");
}

// ── Selektor-Validierung ────────────────────────────────────────

#[test]
fn parse_selector_meldet_compound_und_pseudo() {
    for (sel, needle) in [
        (".a.b { color: red; }", "klasse"),
        (".a:hover { color: red; }", "pseudo"),
        ("p:first-child { color: red; }", "pseudo"),
        (".a > p { color: red; }", "selektor"),
    ] {
        match parse_sheet(sel, 1, "x") {
            Ok(rules) => panic!("{sel} muss ein Fehler sein, bekam {rules:?}"),
            Err(e) => {
                let msg = e.iter().map(|d| d.message.clone()).collect::<Vec<_>>().join(" ");
                assert!(msg.to_lowercase().contains(needle), "{sel}: `{needle}` in {msg}");
            }
        }
    }
    // Gültige Selektoren bleiben gültig.
    assert!(parse_sheet(".a-b_1 { color: red; }", 1, "x").is_ok());
    assert!(parse_sheet(".karte h2 { color: red; }", 1, "x").is_ok());
}

// ── font-family ─────────────────────────────────────────────────

#[test]
fn font_family_cursive_leer_und_ausdruck() {
    // `cursive` gibt es nicht → Fehler statt kaputtem `()`-Wert.
    assert_err("font-family: cursive;", "cursive");
    assert_err("font-family: ;", "schrift");
    assert_err("font-family: \",\" ;", "schrift");

    let s = styled("font-family: {schrift};").unwrap();
    let font = s.text.iter().find(|(k, _)| k == "font").map(|(_, v)| v.clone()).unwrap();
    assert!(font.contains("__pp_font_val"), "Ausdruck wird zur Laufzeit aufgelöst: {font}");

    // Gemischte Liste bleibt erhalten, Unbekanntes fliegt raus.
    let s = styled("font-family: \"Meine Schrift\", serif;").unwrap();
    let font = s.text.iter().find(|(k, _)| k == "font").map(|(_, v)| v.clone()).unwrap();
    assert!(font.contains("Meine Schrift") && font.contains("Libertinus Serif"), "{font}");
}

// ── Rahmenbreite dynamisch ──────────────────────────────────────

#[test]
fn dynamische_rahmenbreite() {
    let s = styled("border: {w} solid red;").unwrap();
    let stroke = block_value(&s, "stroke").expect("stroke");
    assert!(stroke.contains("__pp_len_val"), "Breite bleibt Ausdruck: {stroke}");
    assert!(stroke.contains("paint: std.rgb(\"#ff0000\")"), "Farbe bleibt Farbe: {stroke}");
    assert!(!stroke.contains("__pp_color_val"), "Ausdruck ist keine Farbe: {stroke}");

    // Statische Breite funktioniert weiter.
    let s = styled("border: 1pt solid red;").unwrap();
    assert!(block_value(&s, "stroke").unwrap().contains("thickness: 1pt"));
}

// ── transform ───────────────────────────────────────────────────

#[test]
fn scale_und_rotate_validiert() {
    assert_err("transform: scale(inf);", "scale");
    assert_err("transform: scale(NaN);", "scale");
    assert_err("transform: scale(0);", "scale");
    assert_err("transform: scale(-2);", "scale");

    let s = styled("transform: scale(2);").unwrap();
    assert_eq!(s.wrappers, vec![papyros::css::Wrapper::Scale("200%".into())]);

    for ok in ["rotate(45deg);", "rotate(0.5turn);", "rotate(-10deg);"] {
        assert!(styled(&format!("transform: {ok}")).is_ok(), "{ok}");
    }
    // Kein beliebiger Typst-Ausdruck in rotate()/scale().
    assert_err("transform: rotate(45deg red);", "rotate");
    assert_err("transform: rotate(red);", "rotate");
    // Dynamische Winkel bleiben erlaubt.
    assert!(styled("transform: rotate({winkel});").is_ok());
}

// ── Injection in Farben ─────────────────────────────────────────

#[test]
fn rgb_und_cmyk_validiert() {
    assert_eq!(styled("color: rgb(1, 2, 3);").unwrap().text[0].1, "std.rgb(1, 2, 3)");
    assert_eq!(styled("color: rgba(0, 0, 0, 0.5);").unwrap().text[0].1, "std.rgb(0, 0, 0, 50%)");
    // Prozentwerte wie in CSS.
    assert_eq!(styled("color: rgb(100%, 0%, 50%);").unwrap().text[0].1, "std.rgb(100%, 0%, 50%)");

    for bad in [
        "color: rgb(red, green, blue);",
        "color: rgb(1, 2);",
        "color: rgb(1, 2, 3, hide(x));",
        "color: rgba(0, 0, 0, super);",
    ] {
        assert!(styled(bad).is_err(), "{bad} muss ein Fehler sein");
    }

    assert_eq!(styled("color: cmyk(0%, 80%, 100%, 0%);").unwrap().text[0].1, "std.cmyk(0%, 80%, 100%, 0%)");
    assert!(styled("color: cmyk(0, 0.8, 1, 0);").is_ok());
    for bad in ["color: cmyk(0, 0, 0, hide(x));", "color: cmyk(1, 0, 0);", "color: cmyk(2, 0, 0, 0);"] {
        assert!(styled(bad).is_err(), "{bad} muss ein Fehler sein");
    }
}

// ── Still ignorierte Werte melden ───────────────────────────────

#[test]
fn ungueltige_werte_werden_gemeldet() {
    assert_err("hyphens: banana;", "hyphens");
    assert_err("flex-direction: row-reverse;", "row-reverse");
    assert_err("break-inside: banana;", "break-inside");
    assert_err("visibility: banana;", "visibility");
    assert_err("background-size: 50%;", "background-size");

    // Gültige Werte bleiben gültig.
    assert!(styled("hyphens: manual;").is_ok());
    assert!(styled("flex-direction: column;").is_ok());
    assert!(styled("break-inside: auto;").is_ok());
    assert!(styled("visibility: hidden;").is_ok());
    assert!(styled("background-size: contain;").is_ok());
}
