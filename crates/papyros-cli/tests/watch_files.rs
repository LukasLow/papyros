//! Tests für das Datei-Watching der Live-Vorschau (`papyros watch`):
//! Momentaufnahme statt `max(mtime)` (Löschungen, Anlegen, Größe), externe
//! `--data`-Dateien, Nachbardateien einer einzelnen `.ppr` und **eine**
//! Kompilierung pro Vorschau-Build.

use std::path::{Path, PathBuf};

use papyros::{Options, Project, parse_json};
use papyros_cli::args_watch::{Snapshot, Stamp, build_preview, changes, snapshot, watch_roots};

/// Frischer Testordner unter `temp`.
fn wurzel(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("papyros-watch-files-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("Testordner anlegen");
    dir
}

fn schreibe(pfad: &Path, inhalt: &str) {
    if let Some(dir) = pfad.parent() {
        std::fs::create_dir_all(dir).expect("Ordner anlegen");
    }
    std::fs::write(pfad, inhalt).expect("Datei schreiben");
}

fn pfade(s: &Snapshot) -> Vec<String> {
    let mut out: Vec<String> = s.keys().map(|p| p.to_string_lossy().replace('\\', "/")).collect();
    out.sort();
    out
}

fn enthaelt(s: &Snapshot, name: &str) -> bool {
    pfade(s).iter().any(|p| p.ends_with(name))
}

#[test]
fn snapshot_umfasst_projekt_und_externe_data_datei() {
    let w = wurzel("data-datei");
    let projekt = w.join("brief");
    schreibe(&projekt.join("+document.ppr"), "---\nprops:\n  name: string\n---\n\nHallo {name}\n");
    // Die Datendatei liegt bewusst außerhalb des Projektordners.
    let data = w.join("daten/empfaenger.json");
    schreibe(&data, "{\"name\":\"Anna\"}");

    let roots = watch_roots(&projekt, Some(data.to_str().expect("Pfad")));
    assert_eq!(roots.len(), 2, "Projekt und --data-Datei: {roots:?}");
    let s = snapshot(&roots);
    assert!(enthaelt(&s, "+document.ppr"), "{:?}", pfade(&s));
    assert!(enthaelt(&s, "empfaenger.json"), "{:?}", pfade(&s));
}

#[test]
fn geloeschte_datei_gilt_als_aenderung() {
    let w = wurzel("loeschen");
    let projekt = w.join("brief");
    schreibe(&projekt.join("+document.ppr"), "Hallo\n");
    let daten = projekt.join("beispiel.json");
    schreibe(&daten, "{}");
    let roots = watch_roots(&projekt, Some(daten.to_str().expect("Pfad")));

    let vorher = snapshot(&roots);
    assert!(enthaelt(&vorher, "beispiel.json"), "{:?}", pfade(&vorher));
    std::fs::remove_file(&daten).expect("Datei löschen");
    let nachher = snapshot(&roots);

    let geaendert = changes(&vorher, &nachher);
    assert_eq!(geaendert.len(), 1, "genau die gelöschte Datei: {geaendert:?}");
    assert!(geaendert[0].ends_with("beispiel.json"), "{geaendert:?}");
}

#[test]
fn angelegte_datei_gilt_als_aenderung() {
    let w = wurzel("anlegen");
    let projekt = w.join("brief");
    schreibe(&projekt.join("+document.ppr"), "Hallo\n");
    let roots = vec![projekt.clone()];

    let vorher = snapshot(&roots);
    schreibe(&projekt.join("neu.css"), "body { color: red }\n");
    let nachher = snapshot(&roots);

    let geaendert = changes(&vorher, &nachher);
    assert_eq!(geaendert.len(), 1, "{geaendert:?}");
    assert!(geaendert[0].ends_with("neu.css"), "{geaendert:?}");
    // Ohne Änderung bleibt es leer (kein Dauer-Rebuild).
    assert!(changes(&nachher, &snapshot(&roots)).is_empty());
}

#[test]
fn gleiche_mtime_aber_andere_groesse_zaehlt() {
    // Zwei Stempel mit identischer Zeit: nur die Größe unterscheidet sie.
    let pfad = PathBuf::from("brief.ppr");
    let alt: Snapshot = [(pfad.clone(), Stamp { mtime: 7, size: 10 })].into_iter().collect();
    let neu: Snapshot = [(pfad.clone(), Stamp { mtime: 7, size: 11 })].into_iter().collect();
    assert_eq!(changes(&alt, &neu).len(), 1);
    assert!(changes(&alt, &alt).is_empty());
}

#[test]
fn out_und_versteckte_dateien_loesen_keinen_build_aus() {
    let w = wurzel("rauschen");
    let projekt = w.join("brief");
    schreibe(&projekt.join("+document.ppr"), "Hallo\n");
    schreibe(&projekt.join(".out/brief.pdf"), "%PDF-1.7");
    schreibe(&projekt.join(".versteckt.ppr"), "Hallo\n");

    let s = snapshot(&[projekt.clone()]);
    assert!(!enthaelt(&s, "brief.pdf"), "`.out/` gehört nicht dazu: {:?}", pfade(&s));
    assert!(!enthaelt(&s, ".versteckt.ppr"), "versteckte Dateien gehören nicht dazu: {:?}", pfade(&s));

    // Die eigene Ausgabe neu schreiben darf keinen Rebuild anstoßen.
    let vorher = snapshot(&[projekt.clone()]);
    schreibe(&projekt.join(".out/brief.pdf"), "%PDF-1.7 neu");
    assert!(changes(&vorher, &snapshot(&[projekt.clone()])).is_empty());
}

#[test]
fn einzelne_ppr_beobachtet_nachbardateien() {
    let w = wurzel("nachbarn");
    let ppr = w.join("brief.ppr");
    schreibe(&ppr, "---\nprops:\n  name: string\n---\n\nHallo {name}\n");
    schreibe(&w.join("stil.css"), "body { color: red }\n");
    schreibe(&w.join("beispiel.json"), "{}");
    schreibe(&w.join("logo.png"), "nicht wirklich ein PNG");
    schreibe(&w.join("notizen.txt"), "geht papyros nichts an\n");

    let roots = watch_roots(&ppr, None);
    let s = snapshot(&roots);
    for name in ["brief.ppr", "stil.css", "beispiel.json", "logo.png"] {
        assert!(enthaelt(&s, name), "{name} fehlt: {:?}", pfade(&s));
    }
    assert!(!enthaelt(&s, "notizen.txt"), "fremde Endungen nicht mitlesen: {:?}", pfade(&s));

    // Eine neue Nachbardatei muss einen Rebuild auslösen können.
    schreibe(&w.join("nachtraeglich.css"), "body { color: blue }\n");
    let nachher = snapshot(&roots);
    let geaendert = changes(&s, &nachher);
    assert_eq!(geaendert.len(), 1, "{geaendert:?}");
    assert!(geaendert[0].ends_with("nachtraeglich.css"), "{geaendert:?}");
}

#[test]
fn stdin_ist_kein_beobachtbarer_pfad() {
    let projekt = PathBuf::from("brief");
    assert_eq!(watch_roots(&projekt, Some("-")), vec![projekt.clone()]);
    assert_eq!(watch_roots(&projekt, None), vec![projekt]);
}

#[test]
fn vorschau_kompiliert_genau_einmal() {
    // Eine Warnung aus dem Codegen darf nicht doppelt auftauchen – genau das
    // passierte, als PDF und SVG getrennt kompiliert wurden.
    let projekt = Project::from_source("---\nprops:\n  name: string\n---\n\nHallo {name}\n");
    let prepared = projekt.prepare().expect("prepare");
    let d = parse_json(r#"{"name":"Anna","zusatz":"x"}"#).expect("Daten");
    let opts = Options { data: Some(&d), today: None , ..Default::default() };

    let (pdf, svgs, warnings) = build_preview(&prepared, &opts).expect("Vorschau-Build");
    assert!(pdf.starts_with(b"%PDF"));
    assert_eq!(svgs.len(), 1);
    assert_eq!(warnings.len(), 1, "Warnungen: {warnings:?}");
}
