//! Tests für die Live-Vorschau (`papyros watch`): JSON-Status, Header, Warnungen und die Vorschau-Seite.

use papyros::Diagnostic;
use papyros_cli::args_watch::{
    PAGE, State, apply_failure, apply_success, apply_warnings, build_info, pages_body,
    pages_response, status_body, status_response,
};

/// Alle Meldungen nach Severity trennen.
fn split(list: Vec<Diagnostic>) -> (Vec<Diagnostic>, Vec<Diagnostic>) {
    list.into_iter().partition(|d| d.is_error())
}

/// Header einer Antwort als String (Header-Namen sind ASCII-case-insensitiv).
fn header(resp: &akku::http::Response, name: &str) -> Option<String> {
    resp.headers()
        .get(name)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string)
}

#[test]
fn status_json_escaped_sonderzeichen() {
    let mut st = State::default();
    st.errors =
        "Zeile 1 mit \"Anführung\" und \\ Backslash\nzweite Zeile\ttab \u{7} glocke".to_string();
    let json = status_body(&st);
    let value =
        papyros::parse_json(&json).unwrap_or_else(|e| panic!("kein gültiges JSON: {e}\n{json}"));
    assert_eq!(
        value.get("errors").and_then(|v| v.as_str()),
        Some(st.errors.as_str())
    );
    assert_eq!(value.get("version").and_then(|v| v.as_u64()), Some(0));
}

#[test]
fn status_json_escaped_steuerzeichen_als_u_escape() {
    let mut st = State::default();
    st.errors = "\u{1}\u{1f}\u{7f}".to_string();
    let json = status_body(&st);
    // JSON kennt nur \uXXXX für Steuerzeichen ohne Kurzform.
    assert!(
        json.contains("\\u0001"),
        "Steuerzeichen nicht escaped: {json}"
    );
    assert!(
        json.contains("\\u001f"),
        "Steuerzeichen nicht escaped: {json}"
    );
    assert!(
        json.contains("\\u007f"),
        "Steuerzeichen nicht escaped: {json}"
    );
    let value = papyros::parse_json(&json).unwrap();
    assert_eq!(
        value.get("errors").and_then(|v| v.as_str()),
        Some(st.errors.as_str())
    );
}

#[test]
fn status_json_leer_und_unicode() {
    let mut st = State::default();
    assert_eq!(st.errors, "");
    let value = papyros::parse_json(&status_body(&st)).unwrap();
    assert_eq!(value.get("errors").and_then(|v| v.as_str()), Some(""));

    st.errors = "äöüß ☃ 🎉".to_string();
    let value = papyros::parse_json(&status_body(&st)).unwrap();
    assert_eq!(
        value.get("errors").and_then(|v| v.as_str()),
        Some("äöüß ☃ 🎉")
    );
}

#[test]
fn alle_vorschau_routen_ohne_cache() {
    for (name, resp) in [
        ("status", status_response(&State::default())),
        ("pages", pages_response(&State::default())),
    ] {
        assert_eq!(
            header(&resp, "cache-control").as_deref(),
            Some("no-store"),
            "{name}: cache-control fehlt"
        );
    }
}

#[test]
fn status_json_header() {
    let resp = status_response(&State::default());
    assert_eq!(
        header(&resp, "content-type").as_deref(),
        Some("application/json")
    );
}

#[test]
fn pages_body_zeigt_jede_seite() {
    let mut st = State::default();
    st.svgs = vec!["<svg>1</svg>".to_string(), "<svg>2</svg>".to_string()];
    let html = pages_body(&st);
    assert_eq!(html.matches("class=\"sheet\"").count(), 2);
    assert_eq!(pages_body(&State::default()), "");
}

#[test]
fn info_text_initialfehler() {
    // version == 0: erster Build ist fehlgeschlagen → Statuszeile statt „lade …“.
    let mut st = State::default();
    st.errors = "kaputt".to_string();
    assert_eq!(build_info(&st), "1 error");
    st.errors = "a\nb\nc".to_string();
    assert_eq!(build_info(&st), "3 errors");
    // Erfolgreicher Build: Seiten & Dauer.
    st.errors.clear();
    st.ms = 42;
    assert_eq!(build_info(&st), "0 pages · 42 ms");
    st.svgs = vec!["<svg/>".to_string()];
    assert_eq!(build_info(&st), "1 page · 42 ms");
    // Noch kein Build gelaufen und kein Fehler → weiter „lade …“.
    assert_eq!(build_info(&State::default()), "loading ...");
}

#[test]
fn info_text_zaehlt_warnungen() {
    let mut st = State::default();
    apply_warnings(&mut st, &[Diagnostic::warning("Titel fehlt")]);
    assert_eq!(build_info(&st), "0 pages · 0 ms · 1 warning");
    apply_warnings(
        &mut st,
        &[
            Diagnostic::warning("Titel fehlt"),
            Diagnostic::warning("Bild fehlt"),
        ],
    );
    assert_eq!(build_info(&st), "0 pages · 0 ms · 2 warnings");
}

#[test]
fn warnungen_bleiben_nach_neuem_fehler_erhalten() {
    let mut st = State::default();
    let (errors, warnings) = split(vec![Diagnostic::warning("Titel fehlt")]);
    assert!(errors.is_empty());
    assert_eq!(warnings.len(), 1);
    apply_warnings(&mut st, &warnings);
    apply_failure(&mut st, &errors);
    assert_eq!(st.errors, "");
    assert_eq!(st.warnings, "Titel fehlt");

    // Nächster Build kaputt: Warnungen nicht stillschweigend löschen.
    let (errors, warnings) = split(vec![
        Diagnostic::error("Zeile 3: unbekannt"),
        Diagnostic::warning("Titel fehlt"),
    ]);
    apply_warnings(&mut st, &warnings);
    apply_failure(&mut st, &errors);
    assert_eq!(st.errors, "Zeile 3: unbekannt");
    assert_eq!(st.warnings, "Titel fehlt");
}

#[test]
fn warnungen_in_status_json() {
    let mut st = State::default();
    let (errors, warnings) = split(vec![
        Diagnostic::warning("Titel fehlt"),
        Diagnostic::warning("Bild fehlt"),
    ]);
    apply_warnings(&mut st, &warnings);
    apply_failure(&mut st, &errors);
    let value = papyros::parse_json(&status_body(&st)).unwrap();
    assert_eq!(
        value.get("warnings").and_then(|v| v.as_str()),
        Some("Titel fehlt\nBild fehlt")
    );
    assert_eq!(value.get("errors").and_then(|v| v.as_str()), Some(""));
}

#[test]
fn erfolgreicher_build_trennt_warnungen() {
    let mut st = State::default();
    apply_success(
        &mut st,
        vec![],
        vec!["<svg/>".to_string()],
        7,
        &[Diagnostic::warning("Titel fehlt")],
    );
    assert_eq!(st.version, 1);
    assert_eq!(st.ms, 7);
    assert_eq!(st.errors, "");
    assert_eq!(st.warnings, "Titel fehlt");
    let value = papyros::parse_json(&status_body(&st)).unwrap();
    assert_eq!(value.get("version").and_then(|v| v.as_u64()), Some(1));
    assert_eq!(value.get("pages").and_then(|v| v.as_u64()), Some(1));
    assert_eq!(
        value.get("warnings").and_then(|v| v.as_str()),
        Some("Titel fehlt")
    );
}

#[test]
fn fehler_verschwinden_erst_mit_erfolgreichem_build() {
    let mut st = State::default();
    apply_failure(&mut st, &[Diagnostic::error("Zeile 2: kaputt")]);
    assert_eq!(st.version, 0);
    apply_success(&mut st, vec![], vec![], 3, &[]);
    assert_eq!(st.errors, "");
    assert_eq!(st.warnings, "");
    assert_eq!(st.version, 1);
}

#[test]
fn vorschau_html_hat_warnzeile() {
    assert!(PAGE.contains("id=\"warn\""), "HTML enthält keine Warnzeile");
    assert!(PAGE.contains("s.warnings"), "JS zeigt keine Warnungen an");
}

#[test]
fn vorschau_html_initialfehler_status() {
    // Bei Fehlern muss die Statuszeile aus `/status` kommen, nicht aus
    // `version`/`errors` im Browser (sonst dauerhaft „lade …“).
    assert!(
        PAGE.contains("s.info"),
        "Statuszeile kommt nicht aus /status"
    );
    assert!(
        PAGE.contains("s.version > v"),
        "Seiten werden nicht anhand der Version geladen"
    );
}
