//! Regressionstests für CSS-Sicherheit und Parser-Robustheit (siehe `todo.md`).
//!
//! Deckt ab: Obergrenze für `repeat(N, …)`, Papierformate `B4`/`B5`, `line-height`
//! (Prozent, Faktor, ungültige Werte) sowie Werte mit `{…}`-Ausdrücken und
//! asymmetrischem `auto` in `border-radius`, `margin` und `gap`.

use papyros::css::{compute, compute_page, default_vars, parse_decls, Styled};
use papyros::{Options, Project};

/// Einzelne Deklaration auswerten, Fehler als Text.
fn styled(decl: &str) -> Result<Styled, String> {
    let decls = parse_decls(decl, 1);
    compute(&decls, "test.ppr", &default_vars(), &|_| Ok(String::new()))
        .map_err(|e| e.iter().map(|d| d.message.clone()).collect::<Vec<_>>().join("\n"))
}

/// `@page`-Deklaration auswerten.
fn page(decl: &str) -> Result<Styled, String> {
    let decls = parse_decls(decl, 1);
    compute_page(&decls, "test.ppr", &default_vars(), &|_| Ok(String::new()))
        .map_err(|e| e.iter().map(|d| d.message.clone()).collect::<Vec<_>>().join("\n"))
}

fn leading(s: &Styled) -> Option<String> {
    s.par.iter().find(|(k, _)| k == "leading").map(|(_, v)| v.clone())
}

// ── repeat(N, …) ──────────────────────────────────────────────────

#[test]
fn repeat_hat_obergrenze() {
    // Ohne Limit würde `repeat(100000, …)` 100 000 Spalten materialisieren (OOM/DoS).
    let err = styled("grid-template-columns: repeat(100000, 1fr);").unwrap_err();
    assert!(err.contains("repeat"), "Fehlermeldung nennt `repeat`: {err}");
    assert!(err.contains("256") || err.to_lowercase().contains("höchstens"), "klare Grenze: {err}");

    // Kleine Wiederholungen bleiben erlaubt.
    let s = styled("grid-template-columns: repeat(3, 1fr);").unwrap();
    assert_eq!(s.grid_columns.as_deref(), Some("(1fr, 1fr, 1fr)"));

    // Null Spalten sind ebenfalls ein Fehler, kein leeres Raster.
    assert!(styled("grid-template-columns: repeat(0, 1fr);").is_err());
}

// ── Papierformate ─────────────────────────────────────────────────

#[test]
fn papierformate_b4_b5_sind_iso() {
    // B4/B5 sind in Typst nur als `iso-b4`/`iso-b5` bekannt.
    for (css, want) in [("size: B4;", "iso-b4"), ("size: b5;", "iso-b5"), ("size: A5;", "a5"), ("size: letter;", "us-letter")] {
        let s = page(css).unwrap();
        assert!(
            s.page.iter().any(|(k, v)| k == "paper" && v == &format!("\"{want}\"")),
            "{css} → paper {want}, bekommen: {:?}",
            s.page
        );
    }

    // DIN lang/DL bleibt ein eigenes Format (99 × 210 mm) – kein `paper`-Name.
    let dl = page("size: DL;").unwrap();
    assert!(!dl.page.iter().any(|(k, _)| k == "paper"), "DL ohne paper-Name: {:?}", dl.page);
    assert!(dl.page.iter().any(|(k, v)| k == "width" && v == "99mm"));
    assert!(dl.page.iter().any(|(k, v)| k == "height" && v == "210mm"));

    // Wirklich unbekannte Formate melden weiter einen Fehler.
    assert!(page("size: B6;").is_err());
}

// ── line-height ───────────────────────────────────────────────────

#[test]
fn line_height_prozent_und_faktor() {
    // 150 % von 1em = 1.5em Zeilenhöhe → 0.75em zusätzliche `leading`.
    assert_eq!(leading(&styled("line-height: 150%;").unwrap()).as_deref(), Some("0.750em"));
    // 1.5 ist in CSS ein Faktor, keine Länge.
    assert_eq!(leading(&styled("line-height: 1.5;").unwrap()).as_deref(), Some("0.750em"));
    assert_eq!(leading(&styled("line-height: 2;").unwrap()).as_deref(), Some("1.250em"));
    // Längen bleiben Längen.
    assert_eq!(leading(&styled("line-height: 12pt;").unwrap()).as_deref(), Some("12pt - 0.75em"));
    assert_eq!(leading(&styled("line-height: normal;").unwrap()).as_deref(), Some("0.65em"));
    assert!(styled("line-height: 120%;").is_ok());
}

#[test]
fn line_height_lehnt_ungueltige_werte_ab() {
    for css in ["line-height: inf;", "line-height: NaN;", "line-height: -1;", "line-height: -50%;"] {
        assert!(styled(css).is_err(), "{css} muss ein Fehler sein");
    }
}

#[test]
fn line_height_dynamisch_ist_faktor() {
    let lead = leading(&styled("line-height: {faktor};").unwrap()).unwrap();
    // Dynamische Werte sind Faktoren: erst mit 1em multiplizieren, dann `leading` abziehen.
    assert!(lead.contains("1em"), "Faktor wird zu Länge: {lead}");
    assert!(lead.contains("- 0.75em"), "leading-Abstand fehlt: {lead}");
    assert!(!lead.contains("__pp_len_val"), "kein Längen-Cast auf einen Faktor: {lead}");
}

// ── margin / border-radius / gap mit `{…}` ────────────────────────

#[test]
fn asymmetrisches_margin_mit_auto() {
    // `auto` in der Mitte (rechts) muss zentrieren und darf nicht als Länge nach Typst.
    let s = styled("margin: 10mm auto 20mm 0;").unwrap();
    assert!(s.center_block, "auto rechts zentriert den Block");
    assert_eq!(s.margin.as_ref().unwrap(), &["10mm".to_string(), "0pt".into(), "20mm".into(), "0pt".into()]);

    // Klassisch `0 auto` bleibt zentriert.
    let s = styled("margin: 0 auto;").unwrap();
    assert!(s.center_block);
    assert_eq!(s.margin.as_ref().unwrap(), &["0pt".to_string(), "0pt".into(), "0pt".into(), "0pt".into()]);

    // Ohne `auto` wird nichts zentriert.
    let s = styled("margin: 10mm 5mm 20mm 0;").unwrap();
    assert!(!s.center_block);
    assert_eq!(s.margin.as_ref().unwrap(), &["10mm".to_string(), "5mm".into(), "20mm".into(), "0pt".into()]);
}

#[test]
fn margin_mit_ausdruck_und_auto() {
    // `{…}` darf Leerzeichen enthalten und trotzdem ein einzelner Wert bleiben.
    let s = styled("margin: {10mm if breit else 4mm} auto;").unwrap();
    assert!(s.center_block, "auto zentriert auch neben einem Ausdruck");
    let m = s.margin.clone().unwrap();
    assert!(m[0].contains("__pp_len_val"), "Ausdruck bleibt Ausdruck: {m:?}");
    assert_eq!(m[1], "0pt");
}

#[test]
fn border_radius_und_gap_mit_ausdruck() {
    let s = styled("border-radius: {1mm if klein else 3mm} 0;").unwrap();
    let radius = s.block.iter().find(|(k, _)| k == "radius").map(|(_, v)| v.clone()).unwrap();
    assert!(radius.starts_with("(top-left: ") && radius.contains("top-right: 0pt"), "zwei Ecken: {radius}");

    let s = styled("gap: {2mm if dicht else 6mm} 1mm;").unwrap();
    assert!(s.row_gap.as_deref().unwrap().contains("__pp_len_val"));
    assert_eq!(s.col_gap.as_deref(), Some("1mm"));
}

// ── Erzeugtes Typst kompiliert ────────────────────────────────────

#[test]
fn typst_mit_margin_leading_und_grid_kompiliert() {
    let p = Project::from_source(
        "<style>\n\
         .kasten { margin: 10mm auto 20mm 0; line-height: 150%; }\n\
         .raster { display: grid; grid-template-columns: repeat(2, 1fr); gap: 2mm 1mm; }\n\
         </style>\n\n\
         <comp class=\"kasten\">Zentriert mit asymmetrischem Rand.</comp>\n\n\
         <comp class=\"raster\"><comp>eins</comp><comp>zwei</comp><comp>drei</comp><comp>vier</comp></comp>\n",
    );
    match p.render(&Options::default()) {
        Ok(out) => assert!(out.pdf.starts_with(b"%PDF")),
        Err(errors) => panic!("Fehler:\n{}", errors.iter().map(|e| e.to_string()).collect::<Vec<_>>().join("\n")),
    }
}
