//! Eingabe-Validierung der WASM-Schnittstelle – nativ testbar (ohne wasm32).

use papyros_wasm::{decode_data, parse_today, text_to_bytes};

#[test]
fn heute_wird_geparst() {
    assert_eq!(parse_today(Some("2026-12-06".into())).unwrap(), Some((2026, 12, 6)));
    // Mit Uhrzeit-Suffix, wie es `new Date().toISOString()` liefert.
    assert_eq!(parse_today(Some("2026-12-06T10:11:12.000Z".into())).unwrap(), Some((2026, 12, 6)));
    assert_eq!(parse_today(None).unwrap(), None);
    assert_eq!(parse_today(Some("  ".into())).unwrap(), None);
}

#[test]
fn einstelliges_und_schaltjahr_heute() {
    assert_eq!(parse_today(Some("2026-5-7".into())).unwrap(), Some((2026, 5, 7)));
    assert_eq!(parse_today(Some("2024-02-29".into())).unwrap(), Some((2024, 2, 29)));
}

#[test]
fn ungueltiges_heute_wird_abgelehnt() {
    for kaputt in
        ["heute", "2026-13-01", "2026-00-10", "2026-12-32", "2026-12-00", "2026-12", "06.12.2026", "2026-02-30", "2025-02-29"]
    {
        let err = parse_today(Some(kaputt.into())).expect_err(kaputt);
        assert!(err.contains("today"), "Fehler nennt den Parameter: {err}");
    }
}

#[test]
fn text_und_binaerdaten_werden_identisch() {
    assert_eq!(text_to_bytes("Hallo Welt"), "Hallo Welt".as_bytes());
    assert_eq!(text_to_bytes(""), Vec::<u8>::new());
}

#[test]
fn fehlende_daten_sind_kein_fehler() {
    assert_eq!(decode_data(None).unwrap(), None);
    assert_eq!(decode_data(Some(Vec::new())).unwrap(), None);
    assert_eq!(decode_data(Some(b"   ".to_vec())).unwrap(), None);
}

#[test]
fn ungueltige_daten_werden_abgelehnt() {
    let err = decode_data(Some(vec![0xff, 0xfe])).expect_err("kein UTF-8");
    assert!(err.contains("UTF-8"), "{err}");
    let err = decode_data(Some(b"{kaputt".to_vec())).expect_err("kein JSON");
    assert!(!err.is_empty());
}
