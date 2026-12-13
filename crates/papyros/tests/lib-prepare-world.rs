//! Regressionstests für `Project::prepare()` und `MemoryWorld`:
//! Beispieldaten (`data:`), Zero-Copy-Dateien und Diagnostik-Rückabbildung.

use papyros::{Options, Project, parse_json};

fn files(list: &[(&str, &str)]) -> Project {
    Project::from_files(list.iter().map(|(k, v)| (k.to_string(), v.as_bytes().to_vec()))).expect("Projekt")
}

fn error_text(errors: Vec<papyros::Diagnostic>) -> String {
    errors.iter().map(|e| e.to_string()).collect::<Vec<_>>().join("\n")
}

/// Komponente mit mehreren Zeilen: ohne Marken zeigen Fehler im Dokumentcode
/// gern auf ihre letzte Zeile.
const KARTE: &str = "Karte\n\nZeile drei\n\nZeile fünf\n";

#[test]
fn prepare_mit_expliziten_daten_ohne_beispieldaten() {
    // `data:` verweist auf eine Datei, die es (z. B. bei Server-Runs mit
    // `--data echtdaten.json`) gar nicht gibt – mit expliziten Daten ist das egal.
    let p = files(&[("+document.ppr", "---\ndata: beispiel.json\nprops:\n  name: string\n---\nHallo {name}\n")]);
    let prepared = p.prepare().expect("prepare() darf bei expliziten Daten nicht am fehlenden `data:` scheitern");
    let d = parse_json(r#"{"name":"Anna"}"#).unwrap();
    let opts = Options { data: Some(&d), today: None , ..Default::default() };
    let out = prepared.render(&opts).expect("Render mit expliziten Daten");
    assert!(out.pdf.starts_with(b"%PDF"));
    assert!(prepared.typst_source(&opts).expect("typst_source").contains("Hallo"));
}

#[test]
fn ohne_daten_bleibt_der_fehler_zu_fehlenden_beispieldaten() {
    let p = files(&[("+document.ppr", "---\ndata: beispiel.json\nprops:\n  name: string\n---\nHallo {name}\n")]);
    let prepared = p.prepare().expect("prepare() selbst ist unabhängig von den Beispieldaten");
    let err = error_text(prepared.render(&Options::default()).err().expect("Fehler erwartet"));
    assert!(err.contains("beispiel.json"), "{err}");
    assert!(err.contains("+document.ppr"), "{err}");
    // Ohne Daten bleibt `default_data()` leer, statt zu panicken.
    assert!(prepared.default_data().is_none());
}

#[test]
fn prepared_rendert_mehrfach_mit_denselben_dateien() {
    let p = files(&[("+document.ppr", "---\nprops:\n  name: string\n---\n# Titel\n\nHallo {name}\n")]);
    let prepared = p.prepare().unwrap();
    let d = parse_json(r#"{"name":"Anna"}"#).unwrap();
    let opts = Options { data: Some(&d), today: Some((2026, 12, 6)), ..Default::default() };
    let first = prepared.render(&opts).expect("erster Render");
    let second = prepared.render(&opts).expect("zweiter Render");
    assert!(first.pdf.starts_with(b"%PDF"));
    assert_eq!(first.pages, second.pages);
    assert_eq!(first.pdf, second.pdf, "zwei Renders mit demselben Prepared müssen gleich sein");
    assert_eq!(prepared.render_svg(&opts).expect("SVG").pages.len(), 1);
}

#[test]
fn laufzeitfehler_aus_prelude_zeigt_auf_die_prs_stelle() {
    // Ein ungültiges Datum scheitert erst zur Laufzeit in `prelude.typ`; der
    // Fehler soll trotzdem auf die auslösende Zeile im Dokument zeigen.
    let p = files(&[("+document.ppr", "---\nprops:\n  n: string\n---\nErste Zeile\n\nWert: {n | date}\n")]);
    let d = parse_json(r#"{"n": "kaputt"}"#).unwrap();
    let err = p.render(&Options { data: Some(&d), today: None , ..Default::default() }).err().expect("Fehler erwartet");
    let first = &err[0];
    assert_eq!(first.file.as_deref(), Some("+document.ppr"), "{err:?}");
    assert_eq!(first.line, Some(7), "{err:?}");
}

#[test]
fn fehler_in_datengebundenem_prop_zeigt_auf_die_kopfzeile() {
    let p = files(&[
        ("+document.ppr", "---\nuse:\n  - comp/karte\nprops:\n  titel: string = unbekannt\n---\nHallo {titel}\n"),
        ("comp/karte.ppr", KARTE),
    ]);
    let err = p.render(&Options::default()).err().expect("Fehler erwartet");
    let first = &err[0];
    assert_eq!(first.file.as_deref(), Some("+document.ppr"), "{err:?}");
    assert_eq!(first.line, Some(5), "{err:?}");
}

#[test]
fn fehler_in_seitenregel_zeigt_auf_die_regel() {
    let p = files(&[
        ("+document.ppr", "---\nuse:\n  - comp/karte\n---\nText\n\n<style>\n@page { margin: {kaputt} }\n</style>\n"),
        ("comp/karte.ppr", KARTE),
    ]);
    let err = p.render(&Options::default()).err().expect("Fehler erwartet");
    let first = &err[0];
    assert_eq!(first.file.as_deref(), Some("+document.ppr"), "{err:?}");
    assert_eq!(first.line, Some(8), "{err:?}");
}
