//! Regressionstests für die Standardkomponenten aus todo.md (Runden 1–3):
//! `<page-number>`, `<us-letter>`, `<din5008-invoice>`, `<page-break>` und `<signature>`.
//!
//! Geprüft wird möglichst, was im gerenderten Dokument ankommt (Seitenzahl im
//! extrahierten Text, Seitenanzahl, Text). Wo der Text-Extraktor keine Geometrie
//! liefert (leere Fußzeilen-Spalte, 4-mm-Zusatz, Ausrichtung der Unterschriften),
//! zusätzlich der erzeugte Typst-Code der Komponente.

use papyros::{Options, Project, parse_json};

fn seiten(p: &Project, data: Option<&str>) -> Vec<String> {
    let json = data.map(|d| parse_json(d).unwrap());
    let opts = Options { data: json.as_ref(), today: Some((2026, 12, 6)), ..Default::default() };
    match p.extract_text(&opts) {
        Ok(pages) => pages,
        Err(e) => panic!("Render-Fehler:\n{}", e.iter().map(|d| d.to_string()).collect::<Vec<_>>().join("\n")),
    }
}

fn typst(p: &Project, data: Option<&str>) -> String {
    let json = data.map(|d| parse_json(d).unwrap());
    let opts = Options { data: json.as_ref(), today: Some((2026, 12, 6)), ..Default::default() };
    match p.typst_source(&opts) {
        Ok(code) => code,
        Err(e) => panic!("Codegen-Fehler:\n{}", e.iter().map(|d| d.to_string()).collect::<Vec<_>>().join("\n")),
    }
}

/// Definition einer Komponente aus dem erzeugten Typst-Code (`#let __c_Name(…) = [ … ]`).
fn komponente(src: &str, name: &str) -> String {
    let start = src.find(&format!("#let __c_{name}(")).unwrap_or_else(|| panic!("keine Definition für {name}:\n{src}"));
    let rest = &src[start..];
    let mut ende = rest.len();
    if let Some(i) = rest[1..].find("\n#let __c_") {
        ende = ende.min(i + 1);
    }
    if let Some(i) = rest[1..].find("\n]\n") {
        ende = ende.min(i + 3);
    }
    rest[..ende].to_string()
}

// ── (1) <page-number> ────────────────────────────────────────────

#[test]
fn page_number_format_greift_auf_den_seiten() {
    // Römische Ziffern: die Seitenzahl steht im extrahierten Text der Fußzeile.
    let p = Project::from_source(
        "---\nuse: std/comp/page-number\n---\n<page-number format=\"I\"/>\n\nErste Seite.\n\n<typst>#std.pagebreak()</typst>\n\nZweite Seite.\n",
    );
    let pages = seiten(&p, None);
    assert_eq!(pages.len(), 2, "zwei Seiten erwartet: {pages:?}");
    assert!(pages[0].ends_with(" I"), "Seite 1 ohne römische Seitenzahl: {:?}", pages[0]);
    assert!(pages[1].ends_with(" II"), "Seite 2 ohne römische Seitenzahl: {:?}", pages[1]);

    // Standardformat ist "1".
    let p = Project::from_source("---\nuse: std/comp/page-number\n---\n<page-number/>\n\nEins.\n\n<typst>#std.pagebreak()</typst>\n\nZwei.\n");
    let pages = seiten(&p, None);
    assert!(pages[0].ends_with(" 1"), "Seite 1 ohne Zahl: {:?}", pages[0]);
    assert!(pages[1].ends_with(" 2"), "Seite 2 ohne Zahl: {:?}", pages[1]);

    // Startnummer und Format "aktuell / gesamt".
    let p = Project::from_source(
        "---\nuse: std/comp/page-number\n---\n<page-number format=\"1 / 1\" start={5}/>\n\nEins.\n\n<typst>#std.pagebreak()</typst>\n\nZwei.\n",
    );
    let pages = seiten(&p, None);
    assert!(pages[0].ends_with(" 5 / 6"), "Startnummer greift nicht: {:?}", pages[0]);
    assert!(pages[1].ends_with(" 6 / 6"), "Startnummer greift nicht: {:?}", pages[1]);
}

// ── (2) <us-letter> und <din5008-invoice> ────────────────────────

#[test]
fn us_letter_bricht_zeilen_um() {
    let p = Project::from_source(
        "---\nuse: std/norm/us-letter\n---\n\
         <us-letter sender=\"Firma A\\nWeg 1\\n10115 Berlin\" recipient=\"Herr B\\nStraße 2\\n10115 Berlin\" \
         date=\"6. Dezember 2026\" subject=\"Test\" name=\"Max Mustermann\">\n\nSehr geehrter Herr B,\n\nText.\n</us-letter>\n",
    );
    let pages = seiten(&p, None);
    assert_eq!(pages.len(), 1);
    assert!(!pages[0].contains("\\n"), "`\\n` landet als Text im PDF: {:?}", pages[0]);
    assert!(pages[0].contains("Firma A Weg 1 10115 Berlin"), "Absender fehlt: {:?}", pages[0]);
    assert!(pages[0].contains("Herr B Straße 2 10115 Berlin"), "Empfänger fehlt: {:?}", pages[0]);

    // Die Zeilenumbrüche werden als Typst-Zeilenumbrüche gesetzt (nicht als Leerzeichen).
    let komp = komponente(&typst(&p, None), "UsLetter");
    assert!(komp.contains("__pp_lines(sender)"), "Absender ohne Zeilenumbruch-Behandlung:\n{komp}");
    assert!(komp.contains("__pp_lines(recipient)"), "Empfänger ohne Zeilenumbruch-Behandlung:\n{komp}");
}

const INVOICE: &str = "---\nuse: std/norm/din5008-invoice\nprops:\n\
  sender: { name: string, street: string, city: string, email: string?, phone: string?, iban: string, bic: string?, bank: string?, tax_id: string? }\n\
  customer: { name: string, street: string, city: string, number: string? }\n\
  items: [{ text: string, qty: number = 1, unit: string?, price: number }]\n\
---\n";

fn invoice(slot: &str) -> Project {
    let doc = format!(
        "{INVOICE}<din5008-invoice number=\"2026-001\" date=\"2026-12-06\" sender={{sender}} customer={{customer}} items={{items}}>{slot}</din5008-invoice>\n"
    );
    Project::from_source(&doc)
}

/// Minimaler Absender: weder E-Mail noch Telefon → keine Kontaktspalte in der Fußzeile.
const DATEN_MIN: &str = r#"{"sender":{"name":"Muster GmbH","street":"Weg 1","city":"10115 Berlin","iban":"DE00 1111"},"customer":{"name":"Kunde AG","street":"Str. 2","city":"80331 München"},"items":[{"text":"Beratung","qty":2,"price":100.0}]}"#;

#[test]
fn din5008_invoice_ohne_leere_spalte_und_ohne_leeren_zusatz() {
    let pages = seiten(&invoice(""), Some(DATEN_MIN));
    assert_eq!(pages.len(), 1, "Rechnung ohne Zusatz bleibt einseitig: {pages:?}");
    let text = &pages[0];
    assert!(!text.contains("\\n"), "`\\n` landet als Text im PDF: {text:?}");
    assert!(text.contains("Muster GmbH Weg 1 10115 Berlin"), "Fußzeilen-Adresse fehlt: {text:?}");
    assert!(text.contains("IBAN DE00 1111"), "Bankzeile fehlt: {text:?}");

    let komp = komponente(&typst(&invoice(""), Some(DATEN_MIN)), "Din5008Invoice");
    // Der Zusatzblock (4 mm Abstand) darf nur mit gefülltem Slot entstehen …
    assert!(komp.contains("__pp_has("), "Zusatz wird auch ohne Slot gerendert:\n{komp}");
    // … und leere Fußzeilen-Spalten (fehlende Kontaktdaten) müssen entfallen.
    assert!(
        komp.contains("filter(") || komp.contains("!= \"\""),
        "leere Kontaktspalte wird nicht gefiltert:\n{komp}"
    );

    // Mit Slot erscheint der Zusatz weiterhin.
    let pages = seiten(&invoice("\nZusatztext.\n"), Some(DATEN_MIN));
    assert!(pages[0].contains("Zusatztext."), "Zusatztext fehlt: {:?}", pages[0]);
}

// ── (3) <page-break> und <signature> ────────────────────────────

#[test]
fn page_break_am_ende_erzeugt_keine_leere_seite() {
    // Leerer Umbruch am Dokumentende: der weak-Break darf kollabieren.
    let p = Project::from_source("---\nuse: std/comp/page-break\n---\nText.\n\n<page-break/>\n");
    assert_eq!(seiten(&p, None).len(), 1, "<page-break/> am Ende erzeugt eine leere Seite");

    // Dasselbe für ein leeres <comp> mit `break-before`.
    let p = Project::from_source("Text.\n\n<comp style=\"break-before: page\"/>\n");
    assert_eq!(seiten(&p, None).len(), 1, "leeres <comp> mit break-before erzeugt eine leere Seite");

    // In der Mitte des Textes bricht er weiterhin.
    let p = Project::from_source("---\nuse: std/comp/page-break\n---\nEins.\n\n<page-break/>\n\nZwei.\n");
    let pages = seiten(&p, None);
    assert_eq!(pages.len(), 2, "Umbruch in der Mitte fehlt: {pages:?}");
    assert!(pages[0].contains("Eins.") && pages[1].contains("Zwei."), "{pages:?}");

    // Im Komponenten-Code steht kein leerer Block hinter dem Umbruch.
    let komp = komponente(&typst(&p, None), "PageBreak");
    assert!(!komp.contains("std.block(c)"), "leerer Block hinter dem Umbruch:\n{komp}");
}

#[test]
fn signature_zwei_spalten_ort_ueber_beiden_spalten() {
    let p = Project::from_source(
        "---\nuse: std/comp/signature\n---\n\
         <signature place_date=\"Berlin, 6.12.2026\" name=\"Anna A\" second_name=\"Ben B\" \
         role=\"Geschäftsführung\" second_role=\"Geschäftsführung\"/>\n",
    );
    let pages = seiten(&p, None);
    assert!(pages[0].contains("Anna A") && pages[0].contains("Ben B"), "{:?}", pages[0]);

    // Ort/Datum gehört im 2-Spalten-Modus über das Grid – innerhalb einer Spalte
    // würde es den linken Namen gegenüber dem rechten nach unten schieben.
    let komp = komponente(&typst(&p, None), "Signature");
    let ort = komp
        .find("if __pp_truthy((place_date != none))")
        .unwrap_or_else(|| panic!("place_date fehlt:\n{komp}"));
    let grid = komp.find("let cells = (").unwrap_or_else(|| panic!("2-Spalten-Grid fehlt:\n{komp}"));
    assert!(ort < grid, "place_date steht in der Spalte statt über dem Grid:\n{komp}");
}
