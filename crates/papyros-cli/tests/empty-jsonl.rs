//! Regression: eine `--data`-`.jsonl` mit 0 Datensätzen darf nicht still auf die
//! Beispieldaten aus `data:` zurückfallen. Sonst erzeugt ein abgebrochener
//! Serienbrief-Export ein PDF für einen Empfänger, den es gar nicht gibt.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const BIN: &str = env!("CARGO_BIN_EXE_papyros");
const BEISPIEL: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/bewilligungsbescheid.papyros");

/// Frischer Arbeitsordner mit einer Kopie des Beispielprojekts (`data: beispiel.json`).
fn arbeitsordner(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("papyros-jsonl-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    kopiere(Path::new(BEISPIEL), &dir);
    dir
}

fn kopiere(von: &Path, nach: &Path) {
    std::fs::create_dir_all(nach).expect("Ordner anlegen");
    for eintrag in std::fs::read_dir(von).expect("Projekt lesen").flatten() {
        // Alte Build-Ausgaben des Beispiels nicht mitkopieren, sonst zählen sie mit.
        if eintrag.file_name() == ".out" {
            continue;
        }
        let ziel = nach.join(eintrag.file_name());
        if eintrag.path().is_dir() {
            kopiere(&eintrag.path(), &ziel);
        } else {
            std::fs::copy(eintrag.path(), &ziel).expect("Datei kopieren");
        }
    }
}

fn baue(projekt: &Path, data: &Path) -> Output {
    Command::new(BIN)
        .arg("build")
        .arg(projekt)
        .arg("--data")
        .arg(data)
        .output()
        .expect("papyros startet")
}

/// PDFs in `<projekt>/.out/`.
fn pdfs(projekt: &Path) -> Vec<String> {
    std::fs::read_dir(projekt.join(".out"))
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with(".pdf"))
        .collect()
}

#[test]
fn leere_jsonl_baut_kein_pdf() {
    let projekt = arbeitsordner("leer");
    let data = projekt.join("export.jsonl");
    std::fs::write(&data, "\n \n").expect("jsonl schreiben");

    let out = baue(&projekt, &data);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success(), "leere .jsonl muss mit Fehler enden, war: {}", out.status);
    assert!(stderr.contains("keine Datensätze"), "erwartet klare Meldung, stderr war: {stderr}");
    assert!(pdfs(&projekt).is_empty(), "es darf kein PDF entstehen, gefunden: {:?}", pdfs(&projekt));
}

#[test]
fn jsonl_mit_datensaetzen_baut_ein_pdf_pro_zeile() {
    let projekt = arbeitsordner("gefuellt");
    let vorlage = std::fs::read_to_string(Path::new(BEISPIEL).join("antraege.jsonl")).expect("Beispiel-jsonl");
    let zwei: Vec<&str> = vorlage.lines().filter(|l| !l.trim().is_empty()).take(2).collect();
    let data = projekt.join("export.jsonl");
    std::fs::write(&data, zwei.join("\n")).expect("jsonl schreiben");

    let out = baue(&projekt, &data);
    assert!(out.status.success(), "Build scheiterte: {}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(pdfs(&projekt).len(), 2, "ein PDF pro Datensatz, gefunden: {:?}", pdfs(&projekt));
}
