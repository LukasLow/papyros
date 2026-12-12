//! Weitere native Tests der reinen Rust-Funktionen der WASM-Schnittstelle.
//!
//! Ergänzt `wasm-validation.rs`: dort ging es um kaputte Eingaben, hier um die
//! Formen, die JavaScript tatsächlich schickt (Objekte, Arrays, Zahlen, `Date`).

use papyros_wasm::{decode_data, parse_today, text_to_bytes, version};

#[test]
fn objekte_werden_als_json_geliefert() {
    let json = decode_data(Some(r#"{"name": "Müller", "betrag": 12.5, "aktiv": true, "leer": null}"#.as_bytes().to_vec()))
        .expect("gültiges JSON")
        .expect("Daten vorhanden");
    assert_eq!(json.get("name").and_then(|v| v.as_str()), Some("Müller"));
    assert_eq!(json.get("betrag").and_then(|v| v.as_f64()), Some(12.5));
    assert_eq!(json.get("aktiv").and_then(|v| v.as_bool()), Some(true));
    assert!(json.get("leer").unwrap().is_null());
}

#[test]
fn zahlen_und_listen_sind_gueltige_daten() {
    let zahl = decode_data(Some(b" 3 ".to_vec())).expect("Zahl ist gültiges JSON").expect("Daten vorhanden");
    assert_eq!(zahl.as_i64(), Some(3));

    let liste = decode_data(Some(b"[1, 2, 3]".to_vec())).expect("Liste ist gültiges JSON").expect("Daten vorhanden");
    assert_eq!(liste.as_array().map(Vec::len), Some(3));
}

#[test]
fn unvollstaendiges_json_wird_abgelehnt() {
    for kaputt in [&b"{\"a\": 1"[..], &b"nichts"[..], &b"{\"a\": }"[..]] {
        let err = decode_data(Some(kaputt.to_vec())).expect_err("ungültiges JSON");
        assert!(!err.is_empty(), "der Fehler braucht eine Meldung");
    }
}

#[test]
fn einstellige_monate_und_tage_sind_erlaubt() {
    assert_eq!(parse_today(Some("2026-1-6".into())).unwrap(), Some((2026, 1, 6)));
    assert_eq!(parse_today(Some("2026-01-06".into())).unwrap(), Some((2026, 1, 6)));
    // Mit Uhrzeit-Suffix wie aus `toISOString()`, auch mit Millisekunden.
    assert_eq!(parse_today(Some("2026-01-06T23:59:59.999Z".into())).unwrap(), Some((2026, 1, 6)));
}

#[test]
fn zusaetzliche_striche_werden_abgelehnt() {
    // Ein viertes Feld ist kein Datum mehr – lieber ein Fehler als ein stilles 2026-12-06.
    for kaputt in ["2026-12-06-07", "2026-12-06-07-08"] {
        assert!(parse_today(Some(kaputt.into())).is_err(), "{kaputt} muss abgelehnt werden");
    }
}

#[test]
fn version_ist_die_crate_version() {
    assert_eq!(version(), env!("CARGO_PKG_VERSION"));
    assert!(!version().is_empty());
}

#[test]
fn umlaute_bleiben_byte_gleich() {
    assert_eq!(text_to_bytes("Grüße aus München"), "Grüße aus München".as_bytes());
    assert_eq!(text_to_bytes("Grüße").len(), "Grüße".len());
}
