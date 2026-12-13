//! Struktur der Codegen-Module: `padding` mit Ausdrücken (Seitenwerte statt
//! Rückparsen eines Typst-Strings) und der Platzhalter der automatischen
//! Bibliografie.

use papyros::{Options, Project};

fn project(files: &[(&str, &str)]) -> Project {
    Project::from_files(files.iter().map(|(k, v)| (k.to_string(), v.as_bytes().to_vec()))).expect("Projekt")
}

fn typst(p: &Project) -> String {
    p.typst_source(&Options::default())
        .unwrap_or_else(|e| panic!("Fehler: {}", e.iter().map(|d| d.to_string()).collect::<Vec<_>>().join("\n")))
}

// ── `padding` mit Ausdruck ────────────────────────────────────────

#[test]
fn padding_ausdruck_mit_komma_bleibt_heil() {
    // `inset_sides` zerlegte das fertige Typst-Dict am Komma: ein Ausdruck wie
    // `{min(2mm, 4mm)}` enthält selbst eins und wurde abgeschnitten.
    let p = project(&[
        ("+document.ppr", "<comp style=\"padding: {min(2mm, 4mm)}; background: url(bild.png); height: 10mm\">X</comp>\n"),
        ("bild.png", "\u{89}PNG"),
    ]);
    let code = typst(&p);
    let line = code.lines().find(|l| l.contains("std.place(std.top + std.left")).unwrap_or_else(|| panic!("kein Hintergrund:\n{code}"));
    // Alle vier Seiten kommen vollständig an – samt Komma im Ausdruck.
    let seite = "__pp_len_val((__pp_min(2mm, 4mm)))";
    assert!(line.contains(&format!("dx: -({seite})")), "links fehlt/abgeschnitten: {line}");
    assert!(line.contains(&format!("dy: -({seite})")), "oben fehlt/abgeschnitten: {line}");
    assert!(line.contains(&format!("width: 100% + {seite} + {seite}")), "Breite fehlt/abgeschnitten: {line}");
    assert!(line.contains(&format!("height: 100% + {seite} + {seite}")), "Höhe fehlt/abgeschnitten: {line}");
}

// ── Platzhalter der Bibliografie ──────────────────────────────────

const BIB: &str = "@book{knuth1997,\n  author = {Knuth, Donald E.},\n  title = {The Art of Computer Programming},\n  publisher = {Addison-Wesley},\n  year = {1997}\n}\n";

#[test]
fn bibliografie_ohne_steuerzeichen_im_code() {
    let p = project(&[
        ("+document.ppr", "---\nuse: literatur.bib\n---\nText [@knuth1997].\n"),
        ("literatur.bib", BIB),
    ]);
    let code = typst(&p);
    assert!(!code.contains('\u{0}'), "Steuerzeichen im erzeugten Code: {code:?}");
    assert_eq!(code.matches("#std.bibliography").count(), 1, "genau ein Bibliografie-Aufruf:\n{code}");
    // Die Positionsmarke ist nur ein Eintrag in `Gen::marks` – sie darf nie im
    // erzeugten Code stehen (sonst landet sie im PDF-Text oder bricht Typst).
    assert!(!code.contains("$pp_bibliografie"), "Positionsmarke im Code:\n{code}");
}
