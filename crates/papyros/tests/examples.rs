//! Alle Beispielprojekte müssen fehlerfrei bauen und erwarteten Text rendern.

use std::path::Path;

use papyros::{Options, Project};

#[test]
#[ignore = "langsam (~3 s, baut alle Beispielprojekte) – läuft mit `cargo slow`"]
fn alle_beispiele_bauen() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    let opts = Options { data: None, today: Some((2026, 12, 6)), ..Default::default() };
    let mut count = 0;
    for entry in std::fs::read_dir(&dir).expect("examples/") {
        let path = entry.expect("Eintrag").path();
        if !path.is_dir() || path.extension().is_none_or(|e| e != "papyros") {
            continue;
        }
        let project = Project::open(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let out = project
            .render(&opts)
            .unwrap_or_else(|e| panic!("{}:\n{}", path.display(), e.iter().map(|d| d.to_string()).collect::<Vec<_>>().join("\n")));
        assert!(out.pdf.starts_with(b"%PDF"), "{}", path.display());
        // Die Beispiele sind unsere Visitenkarte: sie dürfen auch nicht warnen.
        assert!(
            out.warnings.is_empty(),
            "{}: Warnungen:\n{}",
            path.display(),
            out.warnings.iter().map(|d| d.to_string()).collect::<Vec<_>>().join("\n")
        );
        let text = project.extract_text(&opts).unwrap().join("\n");
        let name = path.file_name().unwrap().to_string_lossy();
        if name == "bewilligungsbescheid.papyros" {
            assert!(text.contains("BEWILLIGUNGSBESCHEID"), "text: {text}");
            assert!(text.contains("€"), "text: {text}");
        } else if name == "rechnung.papyros" {
            assert!(text.contains("Rechnung Nr."), "text: {text}");
            assert!(text.contains("Zwischensumme (netto)"), "text: {text}");
            assert!(text.contains("IBAN"), "text: {text}");
        } else if name == "pendel-paper.papyros" {
            assert!(text.contains("Bewegungsgleichung"), "text: {text}");
            assert!(text.contains("9,8"), "berechnetes g fehlt: {text}");
            assert!(text.contains("Literatur"), "text: {text}");
        } else if name == "zugferd-xrechnung.papyros" {
            let raw = String::from_utf8_lossy(&out.pdf);
            assert!(raw.contains("xrechnung.xml"), "zugferd-xrechnung muss xrechnung.xml einbetten");
            assert!(raw.contains("XRECHNUNG"), "fx:ConformanceLevel XRECHNUNG fehlt im XMP");
        }
        count += 1;
    }
    assert!(count >= 55, "erwartet mindestens 55 Beispiele, gefunden: {count}");

    // Auch den 6-seitigen Pitch-Flyer mitprüfen
    let pitch = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../example-papyrospitch");
    if pitch.is_dir() {
        let project = Project::open(&pitch).expect("example-papyrospitch");
        let out = project.render(&opts).expect("pitch render");
        assert!(out.pdf.starts_with(b"%PDF"));
        assert_eq!(out.pages, 6);
        assert!(
            out.warnings.is_empty(),
            "example-papyrospitch: Warnungen:\n{}",
            out.warnings.iter().map(|d| d.to_string()).collect::<Vec<_>>().join("\n")
        );
    }
}
