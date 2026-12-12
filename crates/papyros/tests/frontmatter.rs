//! Dateikopf: optionale/vorbelegte Listen und Objekte, ungeschlossener Kopf und Schlüssel.

use papyros::front::{self, Head, Ty};
use papyros::{Diagnostic, Options, Project};

fn kopf(yaml: &str) -> Result<front::Front, Vec<Diagnostic>> {
    front::parse(yaml, 2, "doc.prs")
}

fn fehler(e: &[Diagnostic]) -> String {
    e.iter().map(|d| d.to_string()).collect::<Vec<_>>().join("\n")
}

#[test]
fn optionale_und_vorbelegte_listen_und_objekte() {
    // `[string]?` und `{ ... }?` schreibt man als Text, weil YAML nach einer
    // Flow-Liste kein `?` erlaubt.
    let f = kopf("props:\n  tags: \"[string]?\"\n  kunde: \"{ name: string }?\"\n  zahlen: \"[number] = [1, 2]\"\n  posten: [number?]\n")
        .unwrap_or_else(|e| panic!("{}", fehler(&e)));
    assert_eq!(f.props.len(), 4);

    let tags = &f.props[0];
    assert!(!tags.required, "optionale Liste darf kein Pflichtfeld sein");
    assert!(matches!(&tags.ty, Ty::List(inner) if matches!(**inner, Ty::String)), "{:?}", tags.ty);
    assert_eq!(tags.default, None);

    let kunde = &f.props[1];
    assert!(!kunde.required, "optionales Objekt darf kein Pflichtfeld sein");
    match &kunde.ty {
        Ty::Object(fields) => assert_eq!(fields.len(), 1),
        other => panic!("Objekt erwartet, gefunden {other:?}"),
    }

    let zahlen = &f.props[2];
    assert!(!zahlen.required, "vorbelegte Liste ist kein Pflichtfeld");
    assert_eq!(zahlen.default.as_deref(), Some("[1, 2]"));
    assert!(matches!(&zahlen.ty, Ty::List(inner) if matches!(**inner, Ty::Number)), "{:?}", zahlen.ty);

    let posten = &f.props[3];
    assert!(!posten.required, "`[number?]` markiert die Liste als optional");
    assert!(matches!(&posten.ty, Ty::List(inner) if matches!(**inner, Ty::Number)), "{:?}", posten.ty);

    // Der Standardwert darf kein `=` aus den Feldern verschlucken.
    let f = kopf("props:\n  kunde: \"{ name: string = \\\"a=b\\\" } = { name: \\\"x=y\\\" }\"\n").unwrap();
    assert_eq!(f.props[0].default.as_deref(), Some("{ name: \"x=y\" }"));
    match &f.props[0].ty {
        Ty::Object(fields) => assert_eq!(fields[0].default.as_deref(), Some("\"a=b\"")),
        other => panic!("Objekt erwartet, gefunden {other:?}"),
    }
}

#[test]
fn optionale_liste_ohne_daten_rendert() {
    let p = Project::from_source("---\nprops:\n  titel: string = \"Hallo\"\n  tags: \"[string]?\"\n---\n# {titel}\n");
    let out = p.render(&Options::default()).unwrap_or_else(|e| panic!("{}", fehler(&e)));
    assert!(out.pdf.starts_with(b"%PDF"));
}

#[test]
fn ungeschlossener_kopf_ist_ein_fehler() {
    assert!(matches!(front::split("---\ntitle: Test\n\n# Hallo\n"), Head::Unclosed));
    assert!(matches!(front::split("# Hallo\n"), Head::Absent));
    assert!(matches!(front::split("---\ntitle: Test\n---\n# Hallo\n"), Head::Present { .. }));

    let p = Project::from_source("---\ntitle: Test\n\n# Hallo\n");
    let e = match p.render(&Options::default()) {
        Ok(_) => panic!("ungeschlossener Kopf muss ein Fehler sein"),
        Err(e) => fehler(&e),
    };
    assert!(e.contains("Kopf") && e.contains("---"), "{e}");
}

#[test]
fn nicht_text_schluessel_geben_fehler() {
    let e = fehler(&kopf("1: wert\n").unwrap_err());
    assert!(e.contains("Schlüssel") && e.contains('1'), "{e}");

    let e = fehler(&kopf("props:\n  1: string\n").unwrap_err());
    assert!(e.contains("Schlüssel"), "{e}");

    // Auch verschachtelt in einem Metafeld (`meta.…`) darf kein Schlüssel verschwinden.
    let e = fehler(&kopf("daten:\n  ~: wert\n").unwrap_err());
    assert!(e.contains("Schlüssel"), "{e}");

    let p = Project::from_source("---\n1: wert\n---\n# Hallo\n");
    assert!(p.render(&Options::default()).is_err(), "nicht-Text-Schlüssel muss das Rendern abbrechen");
}
