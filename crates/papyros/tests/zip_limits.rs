//! Grenzen beim Einlesen: Zip-Bomb-Limits, macOS-Zips, Lesetiefe, Einzeldatei-`use:`.

use std::path::{Path, PathBuf};

use akku::archive::deflate::CompressionLevel;
use akku::archive::zip::ZipWriter;
use papyros::{Options, Project};

/// Kleines Projekt mit `+document.prs`, Komponenten und optional weiteren Dateien.
fn dateien(zusatz: &[(&str, &[u8])]) -> Vec<(String, Vec<u8>)> {
    let mut out: Vec<(String, Vec<u8>)> = vec![
        ("+document.prs".into(), b"# Hallo\n".to_vec()),
        ("karte.prs".into(), b"<cmp>Karte</cmp>\n".to_vec()),
    ];
    for (pfad, inhalt) in zusatz {
        out.push(((*pfad).to_string(), inhalt.to_vec()));
    }
    out
}

/// Zip aus Roh-Eintraegen bauen (Reihenfolge bleibt erhalten).
fn als_zip(eintraege: &[(String, Vec<u8>)]) -> Vec<u8> {
    let mut w = ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (pfad, inhalt) in eintraege {
        w.add_file(pfad, inhalt, CompressionLevel::default())
            .expect("Zip-Eintrag");
    }
    w.finish().expect("Zip fertig").into_inner()
}

/// Sehr gut komprimierbarer Puffer der angegebenen Groesse.
fn fuellung(groesse: usize) -> Vec<u8> {
    vec![b'x'; groesse]
}

#[test]
fn zip_ignoriert_macosx_und_appledouble() {
    // macOS-Zips enthalten zu jeder Datei `__MACOSX/…/._name` mit Ressourcen-Gabeln.
    let eintraege = vec![
        ("projekt.papyros/.DS_Store".to_string(), fuellung(64)),
        (
            "projekt.papyros/+document.prs".to_string(),
            b"# Echt\n".to_vec(),
        ),
        (
            "projekt.papyros/karte.prs".to_string(),
            b"<cmp>Karte</cmp>\n".to_vec(),
        ),
        (
            "__MACOSX/projekt.papyros/._+document.prs".to_string(),
            fuellung(500),
        ),
        (
            "__MACOSX/projekt.papyros/._karte.prs".to_string(),
            fuellung(500),
        ),
        ("projekt.papyros/._+document.prs".to_string(), fuellung(500)),
    ];
    let projekt = Project::from_zip(&als_zip(&eintraege)).expect("macOS-Zip lesen");
    assert_eq!(projekt.entry(), "+document.prs");
    assert!(
        projekt.files().contains_key("+document.prs"),
        "echte Einstiegsdatei fehlt: {:?}",
        projekt.files().keys()
    );
    assert!(
        projekt.files().contains_key("karte.prs"),
        "echte Komponente fehlt: {:?}",
        projekt.files().keys()
    );
    for pfad in projekt.files().keys() {
        assert!(
            !pfad.starts_with("__MACOSX/"),
            "__MACOSX-Eintrag übernommen: {pfad}"
        );
        assert!(
            !pfad.rsplit('/').next().unwrap_or(pfad).starts_with("._"),
            "AppleDouble übernommen: {pfad}"
        );
        assert!(!pfad.ends_with(".DS_Store"), ".DS_Store übernommen: {pfad}");
    }
    // Der echte Einstieg muss gewinnen, nicht eine Ressourcen-Gabel.
    let out = projekt.render(&Options::default()).expect("render");
    assert!(out.pdf.starts_with(b"%PDF"));
}

#[test]
#[ignore = "langsam (~40 s) – läuft mit `cargo slow`"]
fn zip_gesamtlimit_verhindert_bombe() {
    // Viele harmlos komprimierte Eintraege: zusammen weit mehr als das Gesamtlimit.
    let mut eintraege = dateien(&[]);
    for i in 0..80 {
        eintraege.push((format!("gross/{i}.bin"), fuellung(10 * 1024 * 1024)));
    }
    let zip = als_zip(&eintraege);
    let err = Project::from_zip(&zip)
        .err()
        .expect("Gesamtlimit muss greifen")
        .to_string();
    assert!(err.contains("unpacked"), "unerwartete Meldung: {err}");
}

#[test]
#[ignore = "langsam (~20 s) – läuft mit `cargo slow`"]
fn zip_gesamtlimit_gilt_nach_entpacken() {
    // Eintraege, die im Zip winzig sind, aber zusammen das Limit reissen.
    let mut eintraege = dateien(&[]);
    for i in 0..12 {
        eintraege.push((format!("teil{i}.bin"), fuellung(25 * 1024 * 1024)));
    }
    let zip = als_zip(&eintraege);
    assert!(
        zip.len() < 4 * 1024 * 1024,
        "Test-Zip sollte klein bleiben: {}",
        zip.len()
    );
    let err = Project::from_zip(&zip)
        .err()
        .expect("Gesamtlimit muss greifen")
        .to_string();
    assert!(err.contains("unpacked"), "unerwartete Meldung: {err}");
}

#[test]
fn zip_grosses_aber_erlaubtes_projekt() {
    // Ein einzelnes grosses Bild darf weiterhin funktionieren.
    let eintraege = dateien(&[("bilder/gross.png", &fuellung(8 * 1024 * 1024))]);
    let projekt = Project::from_zip(&als_zip(&eintraege)).expect("normales Projekt");
    assert_eq!(projekt.files()["bilder/gross.png"].len(), 8 * 1024 * 1024);
}

fn temp_ordner(name: &str) -> PathBuf {
    let pfad =
        std::env::temp_dir().join(format!("papyros-zip-limits-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&pfad);
    std::fs::create_dir_all(&pfad).expect("Temp-Ordner");
    pfad
}

fn schreibe(root: &Path, rel: &str, inhalt: &str) {
    let pfad = root.join(rel);
    if let Some(eltern) = pfad.parent() {
        std::fs::create_dir_all(eltern).expect("Ordner");
    }
    std::fs::write(&pfad, inhalt).expect("Datei");
}

#[test]
fn einzeldatei_behaelt_komponenten_in_unterordnern() {
    let root = temp_ordner("komponenten");
    schreibe(&root, "+document.prs", "# Haupt\n");
    schreibe(&root, "kapitel.prs", "# Kapitel\n");
    schreibe(&root, "comp/karte.prs", "<cmp>Karte</cmp>\n");
    let projekt = Project::open(&root.join("+document.prs")).expect("Einzeldatei öffnen");
    assert!(
        projekt.files().contains_key("comp/karte.prs"),
        "Unterordner-Komponente weggefiltert: {:?}",
        projekt.files().keys()
    );
    assert!(
        !projekt.files().contains_key("kapitel.prs"),
        "andere Wurzel-.prs muss wegbleiben: {:?}",
        projekt.files().keys()
    );
    assert_eq!(projekt.entry(), "+document.prs");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn einzeldatei_liest_nur_bis_zur_tiefe_drei() {
    let root = temp_ordner("tiefe");
    schreibe(&root, "text.prs", "# Text\n");
    schreibe(&root, "fonts/tief.ttf", "ttf");
    // Tiefe 3 (Ordner, Ordner, Datei) ist noch erlaubt …
    schreibe(&root, "a/b/c.txt", "ok");
    // … alles darunter wird nicht mehr eingesammelt.
    schreibe(&root, "tiefer/eins/zwei/drei/vier/riesig.bin", "zu tief");
    let projekt = Project::open(&root.join("text.prs")).expect("Einzeldatei öffnen");
    assert!(
        projekt.files().contains_key("fonts/tief.ttf"),
        "flache Datei fehlt: {:?}",
        projekt.files().keys()
    );
    assert!(
        projekt.files().contains_key("a/b/c.txt"),
        "Datei in Tiefe 3 fehlt: {:?}",
        projekt.files().keys()
    );
    assert!(
        !projekt.files().keys().any(|k| k.contains("riesig.bin")),
        "Datei unterhalb des Tiefenlimits gelesen: {:?}",
        projekt.files().keys()
    );
    let _ = std::fs::remove_dir_all(&root);
}
