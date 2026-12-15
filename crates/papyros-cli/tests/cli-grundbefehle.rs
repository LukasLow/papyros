//! Grundbefehle der CLI: `build`, `check`, `new <vorlage>` und `std`.
//!
//! Die Vorlagen aus `papyros init` sind der schnellste End-to-End-Test der CLI:
//! sie benutzen std/-Komponenten, `Include`-Muster, Beispiel-JSON und CSS – wenn
//! eine dieser Vorlagen nicht mehr baut, bricht hier der erste Test.
//!
//! Die Projekte sind absichtlich winzig; geprüft wird die CLI, nicht der Compiler.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const BIN: &str = env!("CARGO_BIN_EXE_papyros");

/// Alle Vorlagen von `papyros init` (Reihenfolge wie im Hinweis der CLI).
const VORLAGEN: [&str; 7] = ["behoerdenantwort", "empty", "flyer", "invoice", "letter", "report", "thesis"];

/// Wurzel für einen Test: frischer Ordner unter `temp`.
fn wurzel(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("papyros-cli-grund-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("Testordner anlegen");
    dir
}

/// Minimales Projekt im Ordner `name`; gibt den Projektordner zurück.
fn projekt(wurzel: &Path, name: &str, quelle: &str) -> PathBuf {
    let dir = wurzel.join(name);
    std::fs::create_dir_all(&dir).expect("Projektordner anlegen");
    std::fs::write(dir.join("+document.ppr"), quelle).expect("Projekt schreiben");
    dir
}

fn aufruf(args: &[&str]) -> Output {
    Command::new(BIN).args(args).output().expect("papyros startet")
}

fn stdout(out: &Output) -> String {
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn stderr(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}

fn dateien(dir: &Path) -> Vec<String> {
    let mut namen: Vec<String> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    namen.sort();
    namen
}

/// Kopiert einen Ordner samt Inhalt (und ohne `.out/`) nach `ziel`.
fn kopiere(quelle: &Path, ziel: &Path) {
    std::fs::create_dir_all(ziel).expect("Zielordner anlegen");
    for eintrag in std::fs::read_dir(quelle).expect("Quellordner lesen").flatten() {
        let name = eintrag.file_name();
        if name == ".out" {
            continue;
        }
        let von = eintrag.path();
        let nach = ziel.join(&name);
        if von.is_dir() {
            kopiere(&von, &nach);
        } else {
            std::fs::copy(&von, &nach).expect("Datei kopieren");
        }
    }
}

/// Ordner der Beispielprojekte im Repo.
fn beispiele() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples")
}

// --------------------------------------------------------------------- build

#[test]
fn build_schreibt_ein_pdf_nach_dot_out() {
    let w = wurzel("build");
    let p = projekt(&w, "brief", "# Hallo Welt\n");

    let out = aufruf(&["build", p.to_str().unwrap()]);
    assert!(out.status.success(), "build scheiterte: {}", stderr(&out));

    // Ohne `-o` landet genau ein PDF in `.out/`, benannt nach dem Projektordner.
    assert_eq!(dateien(&p.join(".out")), vec!["brief.pdf"], "falscher Inhalt in .out/");
    let bytes = std::fs::read(p.join(".out/brief.pdf")).expect("PDF lesen");
    assert!(bytes.starts_with(b"%PDF"), "die Ausgabe ist kein PDF");

    // Die Zusammenfassung nennt Datei, Seiten und Format.
    let text = stdout(&out);
    assert!(text.contains("brief.pdf"), "die Zusammenfassung nennt die Datei nicht: {text}");
    assert!(text.contains("(1 page)"), "page count missing: {text}");
    assert!(text.contains("1 PDF"), "die Anzahl der Dokumente fehlt: {text}");
}

#[test]
fn build_meldet_fehler_mit_datei_und_zeile() {
    let w = wurzel("build-fehler");
    let p = projekt(&w, "kaputt", "# Hallo\n\n<Logoo/>\n");

    let out = aufruf(&["build", p.to_str().unwrap()]);
    let fehler = stderr(&out);
    assert!(!out.status.success(), "ein unbekanntes Element muss build scheitern lassen");
    assert!(fehler.contains("error"), "message missing error prefix: {fehler}");
    assert!(fehler.contains("+document.ppr:3:"), "Datei und Zeile fehlen: {fehler}");
    assert!(fehler.contains("Logoo"), "der Name des Elements fehlt: {fehler}");
    // `.out/` legt `build_project` vor dem Kompilieren an; bei einem Fehler bleibt
    // es leer. Entscheidend ist, dass dort kein PDF liegt.
    let pdfs: Vec<String> = dateien(&p.join(".out")).into_iter().filter(|n| n.ends_with(".pdf")).collect();
    assert!(pdfs.is_empty(), "bei einem Fehler darf kein PDF entstehen: {pdfs:?}");
}

// --------------------------------------------------------------------- check

#[test]
fn check_ist_bei_gueltigem_projekt_gruen_und_schreibt_nichts() {
    let w = wurzel("check-gut");
    let p = projekt(&w, "brief", "---\nprops:\n  name: string = \"Welt\"\n---\n\n# Hallo {name}\n");

    let out = aufruf(&["check", p.to_str().unwrap()]);
    assert!(out.status.success(), "check scheiterte: {}", stderr(&out));
    assert!(stdout(&out).contains("all checks passed"), "check missing success message: {}", stdout(&out));
    assert!(stderr(&out).is_empty(), "bei einem gültigen Projekt darf nichts auf stderr stehen: {}", stderr(&out));
    assert!(!p.join(".out").exists(), "check darf kein PDF schreiben");
}

#[test]
fn check_ist_bei_fehlern_rot() {
    let w = wurzel("check-fehler");
    let p = projekt(&w, "kaputt", "# Hallo\n\n<Logoo/>\n");

    let out = aufruf(&["check", p.to_str().unwrap()]);
    assert!(!out.status.success(), "check muss bei Fehlern mit Exit-Code 1 enden");
    assert!(stderr(&out).contains("error"), "message missing error prefix: {}", stderr(&out));
    assert!(!stdout(&out).contains("all checks passed"), "no success on errors: {}", stdout(&out));
    assert!(!p.join(".out").exists(), "check darf kein PDF schreiben");
}

#[test]
fn check_prueft_bei_jsonl_jeden_datensatz() {
    let w = wurzel("check-jsonl");
    let p = projekt(&w, "serie", "---\nprops:\n  name: string\n---\n\n# Hallo {name}\n");
    let gut = w.join("gut.jsonl");
    std::fs::write(&gut, "{\"name\": \"A\"}\n{\"name\": \"B\"}\n").expect("jsonl schreiben");
    let kaputt = w.join("kaputt.jsonl");
    std::fs::write(&kaputt, "{\"name\": \"A\"}\n{}\n").expect("jsonl schreiben");

    let out = aufruf(&["check", p.to_str().unwrap(), "-d", gut.to_str().unwrap()]);
    assert!(out.status.success(), "zwei gültige Datensätze: {}", stderr(&out));

    // Der zweite Datensatz hat kein `name` – das muss auffallen, nicht nur der erste.
    let out = aufruf(&["check", p.to_str().unwrap(), "-d", kaputt.to_str().unwrap()]);
    let fehler = stderr(&out);
    assert!(!out.status.success(), "ein fehlendes Pflichtfeld im zweiten Datensatz muss check scheitern lassen");
    assert!(fehler.contains("name"), "die Meldung nennt das Feld nicht: {fehler}");
}

// ---------------------------------------------------------------------- init

#[test]
fn jede_vorlage_legt_ein_baubares_projekt_an() {
    let w = wurzel("new");
    for vorlage in VORLAGEN {
        let ziel = w.join(vorlage);
        let out = aufruf(&["init", vorlage, ziel.to_str().unwrap()]);
        assert!(out.status.success(), "init {vorlage} scheiterte: {}", stderr(&out));
        assert!(ziel.join("+document.ppr").exists(), "init {vorlage} hat kein +document.ppr angelegt");

        let out = aufruf(&["build", ziel.to_str().unwrap()]);
        assert!(out.status.success(), "Vorlage {vorlage} baut nicht: {}", stderr(&out));

        // Genau ein PDF (Rechnung heißt nach `output:` anders, deshalb nur die Endung).
        let pdfs = dateien(&ziel.join(".out"));
        assert_eq!(pdfs.len(), 1, "Vorlage {vorlage} ergab {pdfs:?}");
        assert!(pdfs[0].ends_with(".pdf"), "Vorlage {vorlage} ergab {} statt eines PDF", pdfs[0]);
        let bytes = std::fs::read(ziel.join(".out").join(&pdfs[0])).expect("PDF lesen");
        assert!(bytes.starts_with(b"%PDF"), "Vorlage {vorlage} ergab kein PDF");

        // Und die Vorlage ist auch ohne PDF prüfbar (frischer Ordner, kein .out nötig).
        std::fs::remove_dir_all(ziel.join(".out")).expect(".out entfernen");
        let out = aufruf(&["check", ziel.to_str().unwrap()]);
        assert!(out.status.success(), "Vorlage {vorlage} ist nicht check-clean: {}", stderr(&out));
        assert!(stderr(&out).is_empty(), "Vorlage {vorlage} warnt: {}", stderr(&out));
    }
}

#[test]
fn new_mit_unbekannter_vorlage_nennt_die_auswahl() {
    let w = wurzel("new-unbekannt");
    let ziel = w.join("projekt");

    let out = aufruf(&["init", "quatsch", ziel.to_str().unwrap()]);
    let fehler = stderr(&out);
    assert!(!out.status.success(), "unbekannte Vorlage muss scheitern");
    assert!(fehler.contains("unknown template"), "expected clear message: {fehler}");
    for vorlage in VORLAGEN {
        assert!(fehler.contains(vorlage), "der Hinweis nennt `{vorlage}` nicht: {fehler}");
    }
    assert!(!ziel.exists(), "bei einem Fehler darf kein Projekt entstehen");
}

#[test]
fn new_ueberschreibt_kein_vorhandenes_verzeichnis() {
    let w = wurzel("new-existiert");
    let ziel = w.join("projekt");
    std::fs::write(&ziel, "ich bin eine Datei").expect("Datei anlegen");

    let out = aufruf(&["init", "letter", ziel.to_str().unwrap()]);
    let fehler = stderr(&out);
    assert!(!out.status.success(), "ein vorhandenes Ziel muss scheitern");
    assert!(fehler.contains("already exists"), "expected clear message: {fehler}");
    assert_eq!(std::fs::read_to_string(&ziel).unwrap(), "ich bin eine Datei", "die vorhandene Datei bleibt unangetastet");
}

#[test]
fn init_ohne_vorlage_listet_alle_vorlagen_mit_titel() {
    let out = aufruf(&["init"]);
    assert!(out.status.success(), "{}", stderr(&out));
    let text = stdout(&out);
    for vorlage in VORLAGEN {
        assert!(text.contains(vorlage), "`{vorlage}` fehlt in der Liste: {text}");
    }
    assert!(text.contains("Antwort an eine Behörde"), "Titel aus dem Frontmatter fehlt: {text}");
}

#[test]
fn init_ohne_ziel_legt_vorlage_punkt_papyros_an() {
    let w = wurzel("init-ziel");
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_papyros")).current_dir(&w).args(["init", "letter"]).output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(w.join("letter.papyros").join("+document.ppr").is_file(), "Standardziel ist <vorlage>.papyros");
}

// ----------------------------------------------------------------------- std

#[test]
fn std_listet_papier_normen_und_bausteine() {
    let out = aufruf(&["std"]);
    let text = stdout(&out);
    assert!(out.status.success(), "std scheiterte: {}", stderr(&out));
    assert!(stderr(&out).is_empty(), "std darf nicht warnen: {}", stderr(&out));
    for gruppe in ["std/paper/", "std/norm/", "std/comp/"] {
        assert!(text.contains(gruppe), "die Gruppe {gruppe} fehlt: {text}");
    }
    // Papierformat, Norm und Baustein – jeweils mit Komponentenname und Props.
    for eintrag in ["std/paper/a4", "std/norm/din5008-b", "std/comp/page-number"] {
        assert!(text.contains(eintrag), "{eintrag} fehlt in der Ausgabe: {text}");
    }
    assert!(text.contains("<A4>"), "der Komponentenname von std/paper/a4 fehlt: {text}");
    assert!(text.contains("<PageNumber>"), "der Komponentenname von std/comp/page-number fehlt: {text}");
    // Pflicht-Props ohne `?`, optionale mit.
    assert!(text.contains("recipient"), "die Props von din5008-b fehlen: {text}");
    assert!(text.contains("format?"), "optionale Props sind nicht als optional markiert: {text}");
    assert!(text.contains("columns: [string]"), "Prop-Typ von letter-footer fehlt: {text}");
}

// ------------------------------------------------- Beispielprojekte über die CLI

#[test]
fn beispielprojekt_baut_ueber_die_cli() {
    // Die Beispielprojekte im Repo werden nie mit `.out/` gebaut – hier in einer
    // Kopie, damit der Arbeitsbaum sauber bleibt.
    let quelle = beispiele().join("rechnung.papyros");
    assert!(quelle.is_dir(), "Beispielprojekt fehlt: {}", quelle.display());
    let w = wurzel("beispiel");
    let p = w.join("rechnung.papyros");
    kopiere(&quelle, &p);

    let out = aufruf(&["build", p.to_str().unwrap()]);
    assert!(out.status.success(), "Beispielprojekt baut nicht: {}", stderr(&out));
    // Der Dateiname kommt aus `output:` im Projektkopf.
    assert_eq!(dateien(&p.join(".out")), vec!["Rechnung-2026-042.pdf"], "falscher Dateiname");

    let out = aufruf(&["check", p.to_str().unwrap()]);
    assert!(out.status.success(), "Beispielprojekt ist nicht check-clean: {}", stderr(&out));
    assert!(stderr(&out).is_empty(), "Beispielprojekt warnt: {}", stderr(&out));
}
