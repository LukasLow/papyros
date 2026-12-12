//! Regressionen zu drei CLI-Punkten:
//! * `-o` / `--out` für `papyros build` (Datei, Ordner und `-` für stdout),
//! * `pack`-Benennung (auch für `.`) und Typprüfung (Einzeldateien, fertige Zips),
//! * `papyros build .` über den echten Ordnernamen statt `dokument.pdf`.
//!
//! Die Projekte sind absichtlich winzig: geprüft wird die CLI, nicht der Compiler.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const BIN: &str = env!("CARGO_BIN_EXE_papyros");

/// Wurzel für einen Test: frischer Ordner unter `temp`.
fn wurzel(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("papyros-cli-otp-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("Testordner anlegen");
    dir
}

/// Minimales Projekt im Ordner `name`; gibt den Projektordner zurück.
fn projekt(wurzel: &Path, name: &str) -> PathBuf {
    let dir = wurzel.join(name);
    std::fs::create_dir_all(&dir).expect("Projektordner anlegen");
    std::fs::write(
        dir.join("+document.prs"),
        "---\nprops:\n  name: string = \"Welt\"\n---\n\n# Hallo {name}\n",
    )
    .expect("Projekt schreiben");
    dir
}

fn baue(projekt: &Path, extra: &[&str]) -> Output {
    let mut cmd = Command::new(BIN);
    cmd.arg("build").arg(projekt).args(extra);
    cmd.output().expect("papyros startet")
}

fn baue_in(cwd: &Path, args: &[&str]) -> Output {
    Command::new(BIN).current_dir(cwd).args(args).output().expect("papyros startet")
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

fn stderr(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}

// ---------------------------------------------------------------- -o / --out

#[test]
fn out_datei_bei_einem_dokument() {
    let w = wurzel("datei");
    let p = projekt(&w, "brief");
    let ziel = w.join("ausgabe").join("bericht.pdf");

    let out = baue(&p, &["-o", ziel.to_str().unwrap()]);
    assert!(out.status.success(), "-o Datei scheiterte: {}", stderr(&out));
    let bytes = std::fs::read(&ziel).expect("PDF am -o-Pfad");
    assert!(bytes.starts_with(b"%PDF"), "-o Datei enthält kein PDF");
    assert!(!p.join(".out").exists(), "bei -o darf kein .out/ entstehen: {:?}", dateien(&w));
}

#[test]
fn out_datei_ohne_endung_bekommt_pdf() {
    let w = wurzel("ohne-endung");
    let p = projekt(&w, "brief");
    let ziel = w.join("bericht");

    let out = baue(&p, &["-o", ziel.to_str().unwrap()]);
    assert!(out.status.success(), "-o ohne Endung scheiterte: {}", stderr(&out));
    assert!(w.join("bericht.pdf").exists(), "erwartet bericht.pdf, gefunden: {:?}", dateien(&w));
}

#[test]
fn out_ordner_bei_mehreren_dokumenten() {
    let w = wurzel("ordner");
    let p = projekt(&w, "serie");
    let data = w.join("empfaenger.jsonl");
    std::fs::write(&data, "{\"name\": \"A\"}\n{\"name\": \"B\"}\n").expect("jsonl schreiben");
    let ziel = w.join("pdfs");

    let out = baue(&p, &["-d", data.to_str().unwrap(), "-o", ziel.to_str().unwrap()]);
    assert!(out.status.success(), "-o Ordner scheiterte: {}", stderr(&out));
    assert_eq!(dateien(&ziel), vec!["serie-001.pdf", "serie-002.pdf"], "ein PDF pro Datensatz im -o-Ordner");
    assert!(!p.join(".out").exists(), "bei -o darf kein .out/ entstehen");
}

#[test]
fn out_stdout_bei_einem_dokument() {
    let w = wurzel("stdout");
    let p = projekt(&w, "brief");

    let out = baue(&p, &["-o", "-"]);
    assert!(out.status.success(), "-o - scheiterte: {}", stderr(&out));
    assert!(out.stdout.starts_with(b"%PDF"), "stdout muss das PDF sein, war: {:?}", &out.stdout[..out.stdout.len().min(40)]);
    assert!(!p.join(".out").exists(), "bei -o - darf kein .out/ entstehen");
}

#[test]
fn out_stdout_mit_mehreren_dokumenten_ist_ein_fehler() {
    let w = wurzel("stdout-mehrere");
    let p = projekt(&w, "serie");
    let data = w.join("empfaenger.jsonl");
    std::fs::write(&data, "{\"name\": \"A\"}\n{\"name\": \"B\"}\n").expect("jsonl schreiben");

    let out = baue(&p, &["-d", data.to_str().unwrap(), "-o", "-"]);
    let fehler = stderr(&out);
    assert!(!out.status.success(), "-o - mit zwei Dokumenten muss scheitern");
    assert!(out.stdout.is_empty(), "kein halbes PDF auf stdout: {:?}", out.stdout.first());
    assert!(fehler.contains("stdout"), "klare Meldung erwartet, stderr war: {fehler}");
    assert!(fehler.contains("Dokument"), "Hinweis auf genau ein Dokument fehlt: {fehler}");
}

#[test]
fn out_datei_bei_mehreren_dokumenten_ist_ein_fehler() {
    let w = wurzel("datei-mehrere");
    let p = projekt(&w, "serie");
    let data = w.join("empfaenger.jsonl");
    std::fs::write(&data, "{\"name\": \"A\"}\n{\"name\": \"B\"}\n").expect("jsonl schreiben");
    let ziel = w.join("bericht.pdf");
    std::fs::write(&ziel, b"alt").expect("Datei anlegen");

    let out = baue(&p, &["-d", data.to_str().unwrap(), "-o", ziel.to_str().unwrap()]);
    let fehler = stderr(&out);
    assert!(!out.status.success(), "-o Datei mit zwei Dokumenten muss scheitern");
    assert!(fehler.contains("Ordner"), "Hinweis auf einen Ausgabeordner fehlt: {fehler}");
    assert_eq!(std::fs::read(&ziel).unwrap(), b"alt", "die vorhandene Datei bleibt unangetastet");
}

#[test]
fn out_datei_mit_emit_typst_legt_den_typst_code_daneben() {
    let w = wurzel("emit-typst");
    let p = projekt(&w, "brief");
    let ziel = w.join("bericht.pdf");

    let out = baue(&p, &["-o", ziel.to_str().unwrap(), "--emit-typst"]);
    assert!(out.status.success(), "build mit --emit-typst scheiterte: {}", stderr(&out));
    assert!(std::fs::read(&ziel).unwrap().starts_with(b"%PDF"), "die .pdf darf nicht vom Typst-Code überschrieben werden");
    let typ = w.join("bericht.typ");
    assert!(typ.exists(), "erwartet bericht.typ neben der Ausgabe, gefunden: {:?}", dateien(&w));
    assert!(std::fs::read_to_string(&typ).unwrap().contains("#"), "die .typ-Datei enthält Typst-Code");
}

// ------------------------------------------------------------ build ./pack .

#[test]
fn build_punkt_nimmt_den_echten_ordnernamen() {
    let w = wurzel("build-punkt");
    let p = projekt(&w, "mein-brief");

    let out = baue_in(&p, &["build", "."]);
    assert!(out.status.success(), "build . scheiterte: {}", stderr(&out));
    assert_eq!(dateien(&p.join(".out")), vec!["mein-brief.pdf"], "PDF muss wie der Ordner heißen");
}

#[test]
fn pack_punkt_legt_die_datei_neben_den_ordner() {
    let w = wurzel("pack-punkt");
    let p = projekt(&w, "mein-brief");

    let out = baue_in(&p, &["pack", "."]);
    assert!(out.status.success(), "pack . scheiterte: {}", stderr(&out));
    assert!(w.join("mein-brief.papyros").exists(), "erwartet mein-brief.papyros, gefunden: {:?}", dateien(&w));
    assert!(!w.join("projekt.papyros").exists(), "kein generisches projekt.papyros");
}

#[test]
fn pack_ordner_mit_papyros_endung_ergibt_zip_namen() {
    let w = wurzel("pack-endung");
    let p = projekt(&w, "brief.papyros");

    let out = baue(&p, &[]);
    assert!(out.status.success(), "build scheiterte: {}", stderr(&out));
    let out = Command::new(BIN).arg("pack").arg(&p).output().expect("papyros startet");
    assert!(out.status.success(), "pack scheiterte: {}", stderr(&out));
    assert!(w.join("brief.papyros.zip").exists(), "erwartet brief.papyros.zip, gefunden: {:?}", dateien(&w));
    assert!(!w.join("brief.pack.papyros").exists(), "das alte .pack.papyros-Ausweichen ist weg");
}

#[test]
fn gepacktes_projekt_laesst_sich_wieder_bauen() {
    let w = wurzel("zip-build");
    let p = projekt(&w, "brief.papyros");

    let out = Command::new(BIN).arg("pack").arg(&p).output().expect("papyros startet");
    assert!(out.status.success(), "pack scheiterte: {}", stderr(&out));
    let zip = w.join("brief.papyros.zip");
    assert!(zip.exists(), "erwartet brief.papyros.zip, gefunden: {:?}", dateien(&w));

    let ziel = w.join("aus-dem-zip.pdf");
    let out = baue(&zip, &["-o", ziel.to_str().unwrap()]);
    assert!(out.status.success(), "build aus dem Zip scheiterte: {}", stderr(&out));
    assert!(std::fs::read(&ziel).unwrap().starts_with(b"%PDF"), "kein PDF aus dem Zip");
}

#[test]
fn pack_einzeldatei_ist_ein_fehler() {
    let w = wurzel("pack-datei");
    let p = projekt(&w, "brief");
    let datei = p.join("+document.prs");

    let out = baue(&p, &[]); // nur damit die Datei sicher existiert
    assert!(out.status.success(), "build scheiterte: {}", stderr(&out));
    let out = Command::new(BIN).arg("pack").arg(&datei).output().expect("papyros startet");
    let fehler = stderr(&out);
    assert!(!out.status.success(), "pack auf eine Einzeldatei muss scheitern");
    assert!(fehler.contains("Ordner"), "Meldung muss auf einen Ordner verweisen: {fehler}");
    assert!(!w.join("brief.papyros.papyros").exists(), "kein Paket aus einer Einzeldatei");
}

#[test]
fn pack_bereits_gepackter_datei_ist_ein_fehler() {
    let w = wurzel("pack-zip");
    let p = projekt(&w, "brief");

    let out = Command::new(BIN).arg("pack").arg(&p).output().expect("papyros startet");
    assert!(out.status.success(), "pack scheiterte: {}", stderr(&out));
    let zip = w.join("brief.papyros");
    assert!(zip.exists(), "erwartet brief.papyros, gefunden: {:?}", dateien(&w));

    let out = Command::new(BIN).arg("pack").arg(&zip).output().expect("papyros startet");
    let fehler = stderr(&out);
    assert!(!out.status.success(), "pack auf eine .papyros-Datei muss scheitern");
    assert!(fehler.contains("bereits gepackt"), "klare Meldung erwartet: {fehler}");
}
