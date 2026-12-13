//! Tests für die kombinierte `CompiledDocument`-API: **ein** Kompilierlauf
//! liefert PDF, SVG-Seiten, Text, Seitenzahl und Warnungen. `render`,
//! `render_svg`, `check` und `extract_text` bauen darauf auf und dürfen dafür
//! nicht erneut kompilieren.

use papyros::{CompiledDocument, Options, Project, parse_json};

fn files(list: &[(&str, &str)]) -> Project {
    Project::from_files(list.iter().map(|(k, v)| (k.to_string(), v.as_bytes().to_vec()))).expect("Projekt")
}

const KOPF: &str = "---\nprops:\n  name: string\n---\n\n# Hallo {name}\n\nWelt\n";

fn daten() -> papyros::Json {
    parse_json(r#"{"name":"Anna"}"#).expect("Beispieldaten")
}

#[test]
fn compile_liefert_pdf_svg_text_und_seiten() {
    let p = files(&[("+document.prs", KOPF)]);
    let prepared = p.prepare().expect("prepare");
    let d = daten();
    let opts = Options { data: Some(&d), today: Some((2026, 1, 2)), ..Default::default() };

    let doc: CompiledDocument = prepared.compile(&opts).expect("compile");

    assert_eq!(doc.pages(), 1, "eine Seite erwartet");
    assert!(doc.to_pdf().expect("PDF").starts_with(b"%PDF"));
    assert_eq!(doc.to_svg().len(), doc.pages(), "SVG je Seite aus demselben Lauf");
    let text = doc.extract_text();
    assert_eq!(text.len(), doc.pages());
    assert!(text[0].contains("Hallo"), "Text der Seite: {:?}", text[0]);
    assert!(doc.warnings().is_empty(), "Warnungen: {:?}", doc.warnings());
    assert!(doc.source().contains("Hallo"), "Typst-Code ohne Dokumenttext");
}

#[test]
fn compile_ist_wiederholbar_ohne_neuen_lauf() {
    let p = files(&[("+document.prs", KOPF)]);
    let prepared = p.prepare().expect("prepare");
    let d = daten();
    let opts = Options { data: Some(&d), today: Some((2026, 1, 2)), ..Default::default() };
    let doc = prepared.compile(&opts).expect("compile");

    // PDF/SVG/Text kommen aus dem gespeicherten Dokument, nicht aus einem neuen Lauf.
    assert_eq!(doc.to_pdf().expect("PDF"), doc.to_pdf().expect("PDF"), "PDF muss reproduzierbar sein");
    assert_eq!(doc.to_svg(), doc.to_svg());
    assert_eq!(doc.extract_text(), doc.extract_text());
}

#[test]
fn render_und_render_svg_bauen_auf_compile_auf() {
    let p = files(&[("+document.prs", KOPF)]);
    let prepared = p.prepare().expect("prepare");
    let d = daten();
    let opts = Options { data: Some(&d), today: Some((2026, 1, 2)), ..Default::default() };
    let doc = prepared.compile(&opts).expect("compile");

    let out = prepared.render(&opts).expect("render");
    assert_eq!(out.pdf, doc.to_pdf().expect("PDF"), "render muss dasselbe PDF liefern");
    assert_eq!(out.pages, doc.pages());
    assert_eq!(out.source, doc.source());
    assert_eq!(out.warnings.len(), doc.warnings().len());

    let svg = prepared.render_svg(&opts).expect("render_svg");
    assert_eq!(svg.pages, doc.to_svg());
    assert_eq!(svg.source, doc.source());
    assert_eq!(svg.warnings.len(), doc.warnings().len());

    assert_eq!(prepared.extract_text(&opts).expect("extract_text"), doc.extract_text());
    assert_eq!(prepared.check(&opts).expect("check").len(), doc.warnings().len());
}

#[test]
fn project_compile_ist_die_kurzform() {
    let p = files(&[("+document.prs", KOPF)]);
    let d = daten();
    let opts = Options { data: Some(&d), today: None , ..Default::default() };
    let doc = p.compile(&opts).expect("Project::compile");
    assert_eq!(doc.pages(), 1);
    assert!(doc.to_pdf().expect("PDF").starts_with(b"%PDF"));
}

#[test]
fn compile_meldet_fehler_mit_datei_und_zeile() {
    let p = files(&[("+document.prs", "Erste Zeile\n\nWert: {gibtsnicht}\n")]);
    let prepared = p.prepare().expect("prepare");
    let errors = prepared.compile(&Options::default()).err().expect("Fehler erwartet");
    assert_eq!(errors[0].file.as_deref(), Some("+document.prs"), "{errors:?}");
    assert_eq!(errors[0].line, Some(3), "{errors:?}");
}

#[test]
fn warnungen_stehen_genau_einmal_im_dokument() {
    // Ein Datenfeld ohne `props`-Deklaration erzeugt genau eine Warnung.
    let p = files(&[("+document.prs", KOPF)]);
    let prepared = p.prepare().expect("prepare");
    let d = parse_json(r#"{"name":"Anna","zusatz":"x"}"#).expect("Daten");
    let opts = Options { data: Some(&d), today: None , ..Default::default() };
    let doc = prepared.compile(&opts).expect("compile");
    assert_eq!(doc.warnings().len(), 1, "Warnungen: {:?}", doc.warnings());
    assert!(doc.warnings()[0].to_string().contains("zusatz"), "{:?}", doc.warnings());
}
