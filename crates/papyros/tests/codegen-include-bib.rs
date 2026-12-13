//! Regressionstests: `<Include>`- und Fußnoten-Zyklen, `<Include>` in Komponenten,
//! Fußnoten über Dateigrenzen, Platz der Auto-Bibliografie und `citation-style`.

use std::sync::mpsc;
use std::time::Duration;

use papyros::{Options, Project};

const BIB: &str = "\
@book{knuth1997,
  author = {Knuth, Donald E.},
  title = {The Art of Computer Programming},
  publisher = {Addison-Wesley},
  address = {Reading, MA},
  year = {1997}
}
";

fn files(list: &[(&str, &str)]) -> Project {
    Project::from_files(list.iter().map(|(k, v)| (k.to_string(), v.as_bytes().to_vec()))).expect("Projekt")
}

fn opts() -> Options<'static> {
    Options { data: None, today: Some((2026, 12, 6)), ..Default::default() }
}

/// Prüft das Projekt in einem eigenen Thread mit kleinem Stack und Zeitlimit –
/// eine Endlosrekursion (Stack-Overflow) fällt so als Testfehler auf.
fn check_mit_limit(p: Project, was: &str) -> (bool, String) {
    let (tx, rx) = mpsc::channel();
    std::thread::Builder::new()
        .stack_size(512 * 1024)
        .spawn(move || {
            let ergebnis = match p.typst_source(&opts()) {
                Ok(_) => (false, String::new()),
                Err(errors) => (true, errors.iter().map(|d| d.to_string()).collect::<Vec<_>>().join("\n")),
            };
            let _ = tx.send(ergebnis);
        })
        .expect("Thread");
    match rx.recv_timeout(Duration::from_secs(20)) {
        Ok(ergebnis) => ergebnis,
        Err(_) => panic!("{was}: Zeitüberschreitung – vermutlich Endlosrekursion"),
    }
}

#[test]
fn include_zyklus_ist_ein_fehler_statt_stack_overflow() {
    let p = files(&[
        ("+document.ppr", "# Titel\n\n<Include src=\"a.ppr\"/>\n"),
        ("a.ppr", "Aus A\n\n<Include src=\"b.ppr\"/>\n"),
        ("b.ppr", "Aus B\n\n<Include src=\"a.ppr\"/>\n"),
    ]);
    let (failed, text) = check_mit_limit(p, "Include-Zyklus");
    assert!(failed, "Zyklus muss ein Fehler sein, war aber ok: {text}");
    assert!(text.contains("Include") && text.to_lowercase().contains("circular"), "{text}");
    assert!(text.contains("a.ppr") && text.contains("b.ppr"), "Pfadkette fehlt: {text}");
}

#[test]
fn fussnoten_zyklus_ist_ein_fehler_statt_stack_overflow() {
    let p = Project::from_source("Text[^1].\n\n[^1]: Siehe[^2].\n\n[^2]: wieder[^1].\n");
    let (failed, text) = check_mit_limit(p, "Fußnoten-Zyklus");
    assert!(failed, "Fußnoten-Zyklus muss ein Fehler sein: {text}");
    assert!(text.to_lowercase().contains("footnote"), "{text}");
    assert!(text.contains("[^1]") && text.contains("[^2]"), "Kette fehlt: {text}");
}

#[test]
fn fussnote_in_sich_selbst_ist_ein_fehler() {
    let p = Project::from_source("Text[^1].\n\n[^1]: Siehe[^1].\n");
    let (failed, text) = check_mit_limit(p, "Fußnote in sich selbst");
    assert!(failed, "Selbstverweis muss ein Fehler sein: {text}");
    assert!(text.to_lowercase().contains("footnote") && text.contains("[^1]"), "{text}");
}

#[test]
fn include_in_komponente_wird_gerendert() {
    let p = files(&[
        ("+document.ppr", "---\nuse: rahmen.ppr\n---\n<Rahmen>\nEigener Text\n</Rahmen>\n"),
        ("rahmen.ppr", "<slot/>\n\n<Include src=\"kapitel/eins.ppr\"/>\n"),
        ("kapitel/eins.ppr", "## Kapitel eins\n\nInhalt aus dem Kapitel.\n"),
    ]);
    let pages = p.extract_text(&opts()).expect("render");
    let text = pages.join("\n");
    assert!(text.contains("Kapitel eins"), "eingebundene Datei fehlt: {text}");
    assert!(text.contains("Inhalt aus dem Kapitel"), "{text}");
}

#[test]
fn fussnote_ueber_include_grenze() {
    let p = files(&[
        ("+document.ppr", "# Titel\n\n<Include src=\"kapitel/eins.ppr\"/>\n\n[^1]: Definition steht in der Hauptdatei.\n"),
        ("kapitel/eins.ppr", "## Kapitel\n\nAussage[^1] im Kapitel.\n"),
    ]);
    let text = p.extract_text(&opts()).expect("render").join("\n");
    assert!(text.contains("Definition steht in der Hauptdatei"), "Fußnotentext fehlt: {text}");
}

#[test]
fn auto_bibliografie_bleibt_im_dokument_scope() {
    let p = files(&[
        (
            "+document.ppr",
            "---\nuse:\n  - std/paper/a4\n  - literatur.bib\n---\n\
             <a4 margin=\"20mm\">\n<Footer>Seite {page}</Footer>\n\n# Text\n\nEin Zitat [@knuth1997].\n</a4>\n",
        ),
        ("literatur.bib", BIB),
    ]);
    let src = p.typst_source(&opts()).expect("typst");
    // Die Bibliografie muss innerhalb des <a4>-Blocks stehen (Bracket-Tiefe > 0),
    // sonst gilt `@page` der Komponente für sie nicht mehr.
    let pos = src.find("#std.bibliography").expect("Bibliografie im Code");
    let tiefe = src[..pos].matches('[').count() as i64 - src[..pos].matches(']').count() as i64;
    assert!(tiefe > 0, "Bibliografie steht auf oberster Ebene:\n{}", &src[pos.saturating_sub(300)..]);

    let pages = p.extract_text(&opts()).expect("render");
    let seite = pages.iter().find(|s| s.contains("Knuth")).unwrap_or_else(|| panic!("Bibliografie fehlt: {pages:?}"));
    assert!(seite.contains("Seite"), "Bibliografie-Seite ohne Fußzeile (US-Letter?): {seite}\nSeiten: {pages:?}");
}

#[test]
fn auto_bibliografie_im_report_bleibt_im_scope() {
    let p = files(&[
        (
            "+document.ppr",
            "---\ntitle: Studie\nuse:\n  - std/norm/report\n  - literatur.bib\n---\n\
             <report title=\"Studie\">\n# Kapitel\n\nEin Zitat [@knuth1997].\n</report>\n",
        ),
        ("literatur.bib", BIB),
    ]);
    let src = p.typst_source(&opts()).expect("typst");
    let pos = src.find("#std.bibliography").expect("Bibliografie im Code");
    let tiefe = src[..pos].matches('[').count() as i64 - src[..pos].matches(']').count() as i64;
    assert!(tiefe > 0, "Bibliografie steht hinter dem <report>:\n{}", &src[pos.saturating_sub(300)..]);

    // Die Bibliografie-Seite trägt die Fußzeile des <report> (bei falscher
    // Platzierung gilt `@page` der Komponente dort nicht mehr).
    let pages = p.extract_text(&opts()).expect("render");
    let seite = pages.iter().find(|s| s.contains("Addison-Wesley")).unwrap_or_else(|| panic!("Bibliografie fehlt: {pages:?}"));
    assert!(seite.contains("Page"), "Bibliografie-Seite ohne Fußzeile des <report>: {seite}\nSeiten: {pages:?}");
}

#[test]
fn citation_style_case_insensitiv() {
    let doc = |style: &str| {
        let head = format!("---\ncitation-style: {style}\nuse: literatur.bib\n---\nZitat [@knuth1997].\n");
        files(&[("+document.ppr", head.as_str()), ("literatur.bib", BIB)])
    };

    let src = doc("APA").typst_source(&opts()).expect("typst");
    assert!(src.contains("#let __pp_cite_style = \"apa\""), "{src}");

    let src = doc("DIN").typst_source(&opts()).expect("typst");
    assert!(src.contains("#let __pp_cite_style = \"iso-690-author-date\""), "{src}");

    let src = doc("Iso-690-Numeric").typst_source(&opts()).expect("typst");
    assert!(src.contains("#let __pp_cite_style = \"iso-690-numeric\""), "{src}");

    // Gerendert wird die Bibliografie auch in Großschreibung korrekt
    let text = doc("APA").extract_text(&opts()).expect("render").join("\n");
    assert!(text.contains("Knuth"), "{text}");
}

#[test]
fn citation_style_csl_datei_wird_geprueft() {
    // Vorhandene Datei: Pfad wird aufgelöst
    let p = files(&[
        ("+document.ppr", "---\ncitation-style: stile/eigen.csl\nuse: literatur.bib\n---\nZitat [@knuth1997].\n"),
        ("literatur.bib", BIB),
        ("stile/eigen.csl", "<style/>\n"),
    ]);
    let src = p.typst_source(&opts()).expect("typst");
    assert!(src.contains("#let __pp_cite_style = \"/stile/eigen.csl\""), "{src}");

    // Fehlende Datei: klarer Fehler mit Dateihinweis
    let p = files(&[
        ("+document.ppr", "---\ncitation-style: stile/fehlt.csl\nuse: literatur.bib\n---\nZitat [@knuth1997].\n"),
        ("literatur.bib", BIB),
    ]);
    let errors = match p.typst_source(&opts()) {
        Ok(src) => panic!("Fehler erwartet, Code:\n{src}"),
        Err(e) => e.iter().map(|d| d.to_string()).collect::<Vec<_>>().join("\n"),
    };
    assert!(errors.contains("stile/fehlt.csl"), "{errors}");
    assert!(errors.to_lowercase().contains("not found"), "{errors}");
}
