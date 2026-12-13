//! Regressionstests für die zentralen Wert-Parser (`value.rs`): Datum, Länge, Farbe.
//!
//! Hier geht es um das Verhalten beim Rendern – die Parser selbst sind in
//! `crates/papyros/src/value.rs` unit-getestet.

use papyros::{Options, Project, parse_json};

fn options(data: Option<&papyros::Json>) -> Options<'_> {
    Options { data, today: Some((2026, 5, 7)), ..Default::default() }
}

fn render_text(src: &str, json: Option<&str>) -> String {
    let p = Project::from_source(src);
    let data: Option<papyros::Json> = json.map(|j| parse_json(j).unwrap());
    p.extract_text(&options(data.as_ref())).unwrap().join("\n")
}

/// Fehlermeldungen einer Dokument-Kompilierung (oder `KEIN FEHLER: …`).
fn render_err(src: &str, json: Option<&str>) -> String {
    let p = Project::from_source(src);
    let data: Option<papyros::Json> = json.map(|j| parse_json(j).unwrap());
    match p.extract_text(&options(data.as_ref())) {
        Ok(t) => format!("KEIN FEHLER: {}", t.join("\n")),
        Err(e) => e.iter().map(|d| d.message.clone()).collect::<Vec<_>>().join(" | "),
    }
}

#[test]
fn datumsformat_laesst_woerter_stehen() {
    // Buchstabenfolgen in Wörtern (auch Großbuchstaben) sind Text, keine Platzhalter.
    let text = render_text(
        r#"---
lang: de
props:
  d: string
---
A=[{d | date("STAMMDATEN: DD.MM.YYYY")}]
B=[{d | date("PROGRAMM D. MMMM YYYY")}]
"#,
        Some(r#"{"d": "2026-05-07"}"#),
    );
    assert!(text.contains("A=[STAMMDATEN: 07.05.2026]"), "{text}");
    assert!(text.contains("B=[PROGRAMM 7. Mai 2026]"), "{text}");
}

#[test]
fn datumsformat_einzelne_und_doppelte_platzhalter() {
    let de = r#"---
lang: de
props:
  d: string
---
A=[{d | date("D. MMMM YYYY")}]
B=[{d | date("DD.MM.YYYY")}]
C=[{d | date("D.M.YYYY")}]
D=[{d | date("M/D/YYYY")}]
E=[{d | date("YYYY-MM-DD")}]
F=[{d | date("Datum: D")}]
"#;
    let text = render_text(de, Some(r#"{"d": "2026-05-07"}"#));
    assert!(text.contains("A=[7. Mai 2026]"), "{text}");
    assert!(text.contains("B=[07.05.2026]"), "{text}");
    assert!(text.contains("C=[7.5.2026]"), "{text}");
    assert!(text.contains("D=[5/7/2026]"), "{text}");
    assert!(text.contains("E=[2026-05-07]"), "{text}");
    assert!(text.contains("F=[Datum: 7]"), "{text}");

    let en = r#"---
lang: en
props:
  d: string
---
G=[{d | date("MMMM D, YYYY")}]
H=[{d | date("MMM YYYY")}]
"#;
    let text = render_text(en, Some(r#"{"d": "2026-05-07"}"#));
    assert!(text.contains("G=[May 7, 2026]"), "{text}");
    assert!(text.contains("H=[May 2026]"), "{text}");
}

#[test]
fn datums_props_werden_validiert() {
    let src = r#"---
props:
  d: date
---
{d}
"#;
    // Einstellige Tage/Monate und Schaltjahre sind gültig.
    assert!(render_text(src, Some(r#"{"d": "2026-5-7"}"#)).contains("month: 5, day: 7"));
    assert!(render_text(src, Some(r#"{"d": "2024-02-29"}"#)).contains("day: 29"));
    // Unmögliche Monate/Tage werden mit deutscher Meldung abgelehnt.
    for kaputt in ["2026-13-99", "2026-02-30", "2025-02-29", "2026-00-10", "06.12.2026"] {
        let err = render_err(src, Some(&format!(r#"{{"d": "{kaputt}"}}"#)));
        assert!(err.contains("expected date in YYYY-MM-DD format"), "{kaputt}: {err}");
    }
}

#[test]
fn date_filter_meldet_ungueltige_daten_auf_deutsch() {
    let src = r#"---
props:
  d: string
---
{d | date}
"#;
    assert!(render_text(src, Some(r#"{"d": "2026-5-7"}"#)).contains("May 7, 2026"));
    for kaputt in ["2026-13-99", "2026-02-30", "2025-02-29"] {
        let err = render_err(src, Some(&format!(r#"{{"d": "{kaputt}"}}"#)));
        assert!(err.contains("invalid date"), "{kaputt}: {err}");
    }
}

#[test]
fn laengen_props_werden_validiert() {
    let src = r#"---
props:
  w: length
---
{w}
"#;
    // Gültige Längen landen unverändert im Typst-Quelltext.
    let data = parse_json(r#"{"w": "2.5cm"}"#).unwrap();
    let p = Project::from_source(src);
    assert!(p.typst_source(&options(Some(&data))).unwrap().contains("#let w = 2.5cm"));
    // Halbe Zahlen wie `1-2cm` oder `-pt` sind keine Längen.
    for kaputt in ["-pt", "1-2cm", "pt", "1.2.3cm", "12foo"] {
        let err = render_err(src, Some(&format!(r#"{{"w": "{kaputt}"}}"#)));
        assert!(err.contains("`w`") && (err.contains("expected length") || err.contains("unknown unit")), "{kaputt}: {err}");
    }
}

#[test]
fn farbtabelle_ist_eine_quelle() {
    // Die Typst-Prelude bekommt die Farbnamen aus `value.rs` erzeugt.
    let p = Project::from_source("---\n---\nHallo\n");
    let src = p.typst_source(&options(None)).unwrap();
    assert!(src.contains("\"tomato\": \"#ff6347\""), "Farbtabelle fehlt im generierten Quelltext");
    assert_eq!(papyros::value::named_color("TOMATO"), Some("#ff6347"));
    // … und die Typst-Seite liest dieselbe Tabelle.
    assert_eq!(render_text("---\n---\n{__pp_named_colors.at(\"tomato\")}\n", None).trim(), "#ff6347");
}

#[test]
fn len_val_rechnet_rem_vw_vh_und_rohe_zahlen() {
    // Bereits erledigt – hier gegen Regressionen abgesichert.
    let text = render_text(
        r#"---
---
A={__pp_len_val(10) == 10pt}
B={__pp_len_val("1.5rem") == 1.5em}
C={__pp_len_val("50vw") == 50% * 1}
D={__pp_len_val("2.5cm") == 2.5cm}
"#,
        None,
    );
    assert!(text.contains("A=true"), "{text}");
    assert!(text.contains("B=true"), "{text}");
    assert!(text.contains("C=true"), "{text}");
    assert!(text.contains("D=true"), "{text}");
}
