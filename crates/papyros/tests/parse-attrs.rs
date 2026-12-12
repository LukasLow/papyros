//! Attribute: Interpolation mit Filtern, Klammer-Balancing, Escapes/Quotes
//! innerhalb `{…}` und Leerzeichen um `=`.

use papyros::{Options, Project};

/// Rendert die Quelle und liefert den extrahierten Text.
fn text(src: &str) -> String {
    Project::from_source(src)
        .extract_text(&Options::default())
        .expect("Quelle muss fehlerfrei rendern")
        .join("\n")
}

/// Quelltext mit `<callout>`-Komponente (gibt den `title` als Text aus).
fn callout(body: &str) -> String {
    format!("---\nuse: std/comp/callout\nlang: de\n---\n{body}\n")
}

#[test]
fn filter_im_interpolierten_attribut() {
    let t = text(&callout(
        "{@let x = 1234.5}\n<callout title=\"Summe: {x | eur}\">ok</callout>",
    ));
    assert!(t.contains("Summe: 1.234,50\u{a0}€"), "Filter im Attribut fehlt: {t}");
}

#[test]
fn filter_mit_argument_im_interpolierten_attribut() {
    let t = text(&callout(
        "{@let x = 0.125}\n<callout title=\"Anteil: {x | num(1)}\">ok</callout>",
    ));
    assert!(t.contains("Anteil: 0,1"), "{t}");
}

#[test]
fn verschachtelte_klammern_im_ausdruck() {
    // Das `}` des Dict-Literals darf die Interpolation nicht beenden.
    let t = text(&callout(
        "<callout title=\"Anzahl: {len({'a': 1, 'b': 2})}\">ok</callout>",
    ));
    assert!(t.contains("Anzahl: 2"), "{t}");
}

#[test]
fn schliessende_klammer_im_string_im_ausdruck() {
    let t = text(&callout("<callout title=\"{upper('a}b')}\">ok</callout>"));
    assert!(t.contains("A}B"), "{t}");
}

#[test]
fn escaped_quote_im_ausdruck() {
    // Escaptes `"` innerhalb `{…}` beendet den Attributwert nicht.
    let t = text(&callout("<callout title=\"{'a\\\"b'}\">ok</callout>"));
    assert!(t.contains("a\"b"), "{t}");

    let t = text(&callout("<callout title=\"{\\\"x\\\"}\">ok</callout>"));
    assert!(t.contains("x"), "{t}");
}

#[test]
fn leerzeichen_um_gleichheitszeichen() {
    for (name, src) in [
        ("ohne", "<callout title=\"Summe\">ok</callout>"),
        ("vor =", "<callout title =\"Summe\">ok</callout>"),
        ("nach =", "<callout title= \"Summe\">ok</callout>"),
        ("beide", "<callout title = \"Summe\">ok</callout>"),
    ] {
        let t = text(&callout(&format!("{src}")));
        assert!(t.contains("Summe"), "Leerzeichen {name} um `=` schlägt fehl: {t}");
    }
}

#[test]
fn leerraum_um_gleich_bei_flag_und_mehreren_attributen() {
    // Flags ohne `=` bleiben Flags, auch wenn danach ein Attribut mit `=` folgt.
    let t = text(&callout("<callout title = \"A\" tone = \"info\">ok</callout>"));
    assert!(t.contains("A"), "{t}");
}

#[test]
fn unvollstaendiger_attributwert_ist_klarer_fehler() {
    let p = Project::from_source(&callout("<callout title=\"Summe: {x\">ok</callout>"));
    let err = p.extract_text(&Options::default()).expect_err("offener Attributwert muss ein Fehler sein");
    let msg = err.iter().map(|d| d.message.clone()).collect::<Vec<_>>().join(" | ");
    assert!(msg.contains("callout"), "Meldung nennt das Tag nicht: {msg}");
    assert!(msg.contains('>'), "Meldung erklärt das fehlende `>` nicht: {msg}");
}
