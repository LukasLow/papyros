//! Regressionen zu `papyros check` mit JSONL (ein `prepare()`, Fehler aller
//! Datensätze) sowie zu den CLI-Ergänzungen `unpack`, `--data -` (stdin),
//! `--strict` und JSON-Arrays als Serienbrief-Daten.
//!
//! Geprüft wird die CLI, nicht der Compiler: die Projekte sind winzig.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

const BIN: &str = env!("CARGO_BIN_EXE_papyros");

/// Frischer Testordner unter `temp`.
fn wurzel(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("papyros-cli-extra-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("Testordner anlegen");
    dir
}

/// Minimales Projekt: `+document.ppr` mit Kopf (`kopf` = YAML ohne `---`) und Rumpf.
fn projekt(wurzel: &Path, name: &str, kopf: &str, rumpf: &str) -> PathBuf {
    let dir = wurzel.join(name);
    std::fs::create_dir_all(&dir).expect("Projektordner anlegen");
    std::fs::write(dir.join("+document.ppr"), format!("---\n{kopf}---\n\n{rumpf}\n")).expect("Projekt schreiben");
    dir
}

fn lauf(args: &[&str]) -> Output {
    Command::new(BIN).args(args).output().expect("papyros startet")
}

/// Lauf mit Text auf stdin (`--data -`).
fn lauf_stdin(args: &[&str], eingabe: &str) -> Output {
    let mut child = Command::new(BIN)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("papyros startet");
    {
        // Der Griff muss fallen, sonst wartet das Kind ewig auf das Dateiende.
        let mut stdin = child.stdin.take().expect("stdin");
        stdin.write_all(eingabe.as_bytes()).expect("stdin schreiben");
    }
    child.wait_with_output().expect("Ausgabe lesen")
}

fn stderr(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}

fn stdout(out: &Output) -> String {
    String::from_utf8_lossy(&out.stdout).into_owned()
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

fn pdfs(projekt: &Path) -> Vec<String> {
    dateien(&projekt.join(".out")).into_iter().filter(|n| n.ends_with(".pdf")).collect()
}

fn ist_pdf(pfad: &Path) -> bool {
    std::fs::read(pfad).is_ok_and(|b| b.starts_with(b"%PDF"))
}

/// Kopf eines Projekts mit einem Pflichtfeld `name`.
const KOPF: &str = "props:\n  name: string\n";
const RUMPF: &str = "# Hallo {name}";

// ------------------------------------------------------- check mit JSONL

#[test]
fn check_meldet_fehler_aller_datensaetze() {
    let w = wurzel("check-alle");
    let p = projekt(&w, "brief", KOPF, RUMPF);
    let data = w.join("empfaenger.jsonl");
    std::fs::write(&data, "{\"name\": \"A\"}\n{}\n{\"name\": \"C\"}\n{}\n").expect("jsonl schreiben");

    let out = lauf(&["check", p.to_str().unwrap(), "--data", data.to_str().unwrap()]);
    let fehler = stderr(&out);
    assert!(!out.status.success(), "check mit zwei kaputten Datensätzen muss scheitern");
    assert!(fehler.contains("record 2"), "error for record 2 missing: {fehler}");
    assert!(fehler.contains("record 4"), "check must not stop at first error: {fehler}");
    assert!(!fehler.contains("record 1"), "valid records not numbered: {fehler}");
    assert!(!stdout(&out).contains("all checks passed"), "no success message on errors: {}", stdout(&out));
}

#[test]
fn check_ohne_fehler_bleibt_gruen() {
    let w = wurzel("check-gruen");
    let p = projekt(&w, "brief", KOPF, RUMPF);
    let data = w.join("empfaenger.jsonl");
    std::fs::write(&data, "{\"name\": \"A\"}\n{\"name\": \"B\"}\n").expect("jsonl schreiben");

    let out = lauf(&["check", p.to_str().unwrap(), "--data", data.to_str().unwrap()]);
    assert!(out.status.success(), "check scheiterte: {}", stderr(&out));
    assert!(stdout(&out).contains("all checks passed"), "success message missing: {}", stdout(&out));
}

#[test]
fn check_zeigt_warnungen_aller_datensaetze() {
    let w = wurzel("check-warnungen");
    let p = projekt(&w, "brief", KOPF, RUMPF);
    let data = w.join("empfaenger.jsonl");
    std::fs::write(&data, "{\"name\": \"A\", \"zuzatz\": 1}\n{\"name\": \"B\", \"zuzatz\": 2}\n").expect("jsonl schreiben");

    let out = lauf(&["check", p.to_str().unwrap(), "--data", data.to_str().unwrap()]);
    let fehler = stderr(&out);
    assert!(out.status.success(), "Warnungen sind kein Fehler: {fehler}");
    assert_eq!(fehler.matches("warning").count(), 2, "one warning per record: {fehler}");
}

// ------------------------------------------------------------ --emit-typst

#[test]
fn emit_typst_ersetzt_nur_die_endung() {
    let w = wurzel("emit-typst-name");
    // `.pdf` steckt mitten im Namen – nur die Endung darf zu `.typ` werden.
    let p = projekt(&w, "brief", "output: bericht.pdf-{name}\nprops:\n  name: string\n", RUMPF);
    let data = w.join("empfaenger.json");
    std::fs::write(&data, "{\"name\": \"A\"}").expect("json schreiben");

    let out = lauf(&["build", p.to_str().unwrap(), "--data", data.to_str().unwrap(), "--emit-typst"]);
    assert!(out.status.success(), "build mit --emit-typst scheiterte: {}", stderr(&out));
    assert_eq!(
        dateien(&p.join(".out")),
        vec!["bericht.pdf-A.pdf", "bericht.pdf-A.typ"],
        "nur die Endung wird zu .typ getauscht"
    );
    assert!(ist_pdf(&p.join(".out").join("bericht.pdf-A.pdf")), "die .pdf bleibt ein PDF");
}

#[test]
fn emit_typst_mit_jsonl_erzeugt_ein_typ_pro_datensatz() {
    let w = wurzel("emit-typst-jsonl");
    let p = projekt(&w, "brief", "output: bericht.pdf\nprops:\n  name: string\n", RUMPF);
    let data = w.join("empfaenger.jsonl");
    std::fs::write(&data, "{\"name\": \"A\"}\n{\"name\": \"B\"}\n").expect("jsonl schreiben");

    let out = lauf(&["build", p.to_str().unwrap(), "--data", data.to_str().unwrap(), "--emit-typst"]);
    assert!(out.status.success(), "build scheiterte: {}", stderr(&out));
    assert_eq!(
        dateien(&p.join(".out")),
        vec!["bericht-001.pdf", "bericht-001.typ", "bericht-002.pdf", "bericht-002.typ"],
        "pro Datensatz ein PDF und ein .typ"
    );
    assert!(ist_pdf(&p.join(".out").join("bericht-001.pdf")), "Datensatz 1 ist ein PDF");
    assert!(ist_pdf(&p.join(".out").join("bericht-002.pdf")), "Datensatz 2 ist ein PDF");
    let typ = std::fs::read_to_string(p.join(".out").join("bericht-001.typ")).expect(".typ lesbar");
    assert!(typ.contains('#'), "die .typ-Datei enthält Typst-Code");
}

// ------------------------------------------------- output-Kollisionen

#[test]
fn statisches_output_wird_bei_jsonl_numeriert() {
    let w = wurzel("output-statisch");
    let p = projekt(&w, "brief", "output: bericht.pdf\nprops:\n  name: string\n", RUMPF);
    let data = w.join("empfaenger.jsonl");
    std::fs::write(&data, "{\"name\": \"A\"}\n{\"name\": \"B\"}\n").expect("jsonl schreiben");

    let out = lauf(&["build", p.to_str().unwrap(), "--data", data.to_str().unwrap()]);
    assert!(out.status.success(), "build scheiterte: {}", stderr(&out));
    assert_eq!(pdfs(&p), vec!["bericht-001.pdf", "bericht-002.pdf"], "kein Datensatz überschreibt den anderen");
    for name in pdfs(&p) {
        assert!(ist_pdf(&p.join(".out").join(&name)), "{name} ist ein PDF");
    }
}

#[test]
fn gleiche_platzhalter_werden_numeriert() {
    let w = wurzel("output-gleich");
    let p = projekt(&w, "brief", "output: \"{name}.pdf\"\nprops:\n  name: string\n", RUMPF);
    let data = w.join("empfaenger.jsonl");
    std::fs::write(&data, "{\"name\": \"A\"}\n{\"name\": \"A\"}\n").expect("jsonl schreiben");

    let out = lauf(&["build", p.to_str().unwrap(), "--data", data.to_str().unwrap()]);
    assert!(out.status.success(), "build scheiterte: {}", stderr(&out));
    assert_eq!(pdfs(&p), vec!["A-001.pdf", "A-002.pdf"], "gleiche Namen werden durchnumeriert");
}

#[test]
fn leeres_output_faellt_auf_den_projektnamen_zurueck() {
    let w = wurzel("output-leer");
    let p = projekt(&w, "brief", "output: \"\"\nprops:\n  name: string\n", RUMPF);
    let data = w.join("empfaenger.json");
    std::fs::write(&data, "{\"name\": \"A\"}").expect("json schreiben");

    let out = lauf(&["build", p.to_str().unwrap(), "--data", data.to_str().unwrap()]);
    assert!(out.status.success(), "build scheiterte: {}", stderr(&out));
    assert_eq!(pdfs(&p), vec!["brief.pdf"], "leeres output: heißt Projektname, keine Datei `.pdf`");
}

// ------------------------------------------------------------- unpack

#[test]
fn unpack_und_pack_sind_ein_rundlauf() {
    let w = wurzel("unpack-rundlauf");
    let p = projekt(&w, "brief", "props:\n  name: string = \"Welt\"\n", RUMPF);

    let out = lauf(&["pack", p.to_str().unwrap()]);
    assert!(out.status.success(), "pack scheiterte: {}", stderr(&out));
    let datei = w.join("brief.papyros");
    assert!(datei.exists(), "erwartet brief.papyros, gefunden: {:?}", dateien(&w));
    // Wie nach dem Verschicken: der Ordner ist weg, nur die Datei ist unterwegs.
    std::fs::rename(&p, w.join("original")).expect("Ordner wegschieben");

    let out = lauf(&["unpack", datei.to_str().unwrap()]);
    assert!(out.status.success(), "unpack scheiterte: {}", stderr(&out));
    let entpackt = w.join("brief");
    assert_eq!(dateien(&entpackt), vec!["+document.ppr"], "der entpackte Ordner enthält das Projekt");

    // Der entpackte Ordner baut wie das Original.
    let out = lauf(&["build", entpackt.to_str().unwrap()]);
    assert!(out.status.success(), "build nach unpack scheiterte: {}", stderr(&out));
    assert!(entpackt.join(".out").join("brief.pdf").exists(), "packen → entpacken → bauen");
}

#[test]
fn unpack_schreibt_in_ein_ziel() {
    let w = wurzel("unpack-ziel");
    let p = projekt(&w, "brief", "props:\n  name: string = \"Welt\"\n", RUMPF);
    let out = lauf(&["pack", p.to_str().unwrap()]);
    assert!(out.status.success(), "pack scheiterte: {}", stderr(&out));
    let ziel = w.join("ausgepackt");

    let out = lauf(&["unpack", w.join("brief.papyros").to_str().unwrap(), ziel.to_str().unwrap()]);
    assert!(out.status.success(), "unpack ins Ziel scheiterte: {}", stderr(&out));
    assert_eq!(dateien(&ziel), vec!["+document.ppr"], "die Dateien liegen im Zielordner");
}

#[test]
fn unpack_in_einen_nicht_leeren_ordner_ist_ein_fehler() {
    let w = wurzel("unpack-belegt");
    let p = projekt(&w, "brief", "props:\n  name: string = \"Welt\"\n", RUMPF);
    let out = lauf(&["pack", p.to_str().unwrap()]);
    assert!(out.status.success(), "pack scheiterte: {}", stderr(&out));
    let ziel = w.join("belegt");
    std::fs::create_dir_all(&ziel).expect("Zielordner anlegen");
    std::fs::write(ziel.join("alt.txt"), "alt").expect("Datei anlegen");

    let out = lauf(&["unpack", w.join("brief.papyros").to_str().unwrap(), ziel.to_str().unwrap()]);
    let fehler = stderr(&out);
    assert!(!out.status.success(), "unpack darf keinen gefüllten Ordner überschreiben");
    assert!(fehler.contains("not empty"), "expected clear message: {fehler}");
    assert_eq!(dateien(&ziel), vec!["alt.txt"], "der Zielordner bleibt unangetastet");
}

#[test]
fn unpack_eines_ordners_ist_ein_fehler() {
    let w = wurzel("unpack-ordner");
    let p = projekt(&w, "brief", KOPF, RUMPF);

    let out = lauf(&["unpack", p.to_str().unwrap()]);
    let fehler = stderr(&out);
    assert!(!out.status.success(), "unpack auf einen Ordner muss scheitern");
    assert!(fehler.contains("directory"), "message must refer to directory/archive: {fehler}");
}

#[test]
fn unpack_einer_kaputten_datei_ist_ein_fehler() {
    let w = wurzel("unpack-kaputt");
    let kaputt = w.join("kaputt.papyros");
    std::fs::write(&kaputt, b"kein Zip").expect("Datei schreiben");

    let out = lauf(&["unpack", kaputt.to_str().unwrap()]);
    let fehler = stderr(&out);
    assert!(!out.status.success(), "kaputte .papyros-Datei muss scheitern");
    assert!(fehler.contains("papyros"), "die Meldung nennt die Dateiart: {fehler}");
}

// --------------------------------------------------------- --data - (stdin)

#[test]
fn data_aus_stdin_als_jsonl() {
    let w = wurzel("stdin-jsonl");
    let p = projekt(&w, "brief", KOPF, RUMPF);

    let out = lauf_stdin(&["build", p.to_str().unwrap(), "--data", "-"], "{\"name\": \"A\"}\n{\"name\": \"B\"}\n");
    assert!(out.status.success(), "build mit stdin scheiterte: {}", stderr(&out));
    assert_eq!(pdfs(&p), vec!["brief-001.pdf", "brief-002.pdf"], "eine Zeile = ein PDF");
}

#[test]
fn data_aus_stdin_als_json() {
    let w = wurzel("stdin-json");
    let p = projekt(&w, "brief", KOPF, RUMPF);

    let out = lauf_stdin(&["build", p.to_str().unwrap(), "--data", "-"], "{\"name\": \"A\"}\n");
    assert!(out.status.success(), "build mit stdin scheiterte: {}", stderr(&out));
    assert_eq!(pdfs(&p), vec!["brief.pdf"], "ein Objekt = ein PDF");
}

#[test]
fn data_aus_stdin_erkennt_mehrzeiliges_json() {
    let w = wurzel("stdin-json-mehrzeilig");
    let p = projekt(&w, "brief", KOPF, RUMPF);

    let out = lauf_stdin(&["build", p.to_str().unwrap(), "--data", "-"], "{\n  \"name\": \"A\"\n}\n");
    assert!(out.status.success(), "mehrzeiliges JSON ist ein Datensatz, kein JSONL: {}", stderr(&out));
    assert_eq!(pdfs(&p), vec!["brief.pdf"], "genau ein PDF");
}

#[test]
fn leeres_stdin_ist_ein_fehler() {
    let w = wurzel("stdin-leer");
    let p = projekt(&w, "brief", KOPF, RUMPF);

    let out = lauf_stdin(&["build", p.to_str().unwrap(), "--data", "-"], "");
    let fehler = stderr(&out);
    assert!(!out.status.success(), "leeres stdin darf nicht auf Beispieldaten zurückfallen");
    assert!(fehler.contains("no data records"), "expected clear message: {fehler}");
    assert!(pdfs(&p).is_empty(), "es darf kein PDF entstehen: {:?}", pdfs(&p));
}

// --------------------------------------------------------- JSON-Array

#[test]
fn json_array_ergibt_einen_datensatz_pro_objekt() {
    let w = wurzel("json-array");
    let p = projekt(&w, "brief", KOPF, RUMPF);
    let data = w.join("serie.json");
    std::fs::write(&data, "[{\"name\": \"A\"}, {\"name\": \"B\"}]").expect("json schreiben");

    let out = lauf(&["build", p.to_str().unwrap(), "--data", data.to_str().unwrap()]);
    assert!(out.status.success(), "build mit JSON-Array scheiterte: {}", stderr(&out));
    assert_eq!(pdfs(&p), vec!["brief-001.pdf", "brief-002.pdf"], "ein Element = ein PDF");
}

#[test]
fn json_array_mit_nicht_objekten_ist_ein_fehler() {
    let w = wurzel("json-array-zahlen");
    let p = projekt(&w, "brief", KOPF, RUMPF);
    let data = w.join("serie.json");
    std::fs::write(&data, "[1, 2]").expect("json schreiben");

    let out = lauf(&["build", p.to_str().unwrap(), "--data", data.to_str().unwrap()]);
    let fehler = stderr(&out);
    assert!(!out.status.success(), "ein Array aus Zahlen ist kein Serienbrief");
    assert!(fehler.contains("object"), "message must expect objects: {fehler}");
    assert!(pdfs(&p).is_empty(), "es darf kein PDF entstehen: {:?}", pdfs(&p));
}

// --------------------------------------------------------------- --strict

#[test]
fn strict_macht_warnungen_zu_fehler() {
    let w = wurzel("strict-build");
    let p = projekt(&w, "brief", KOPF, RUMPF);
    let data = w.join("empfaenger.json");
    // `zuzatz` steht nicht in props → Warnung.
    std::fs::write(&data, "{\"name\": \"A\", \"zuzatz\": 1}").expect("json schreiben");

    let out = lauf(&["build", p.to_str().unwrap(), "--data", data.to_str().unwrap(), "--strict"]);
    let fehler = stderr(&out);
    assert!(!out.status.success(), "mit --strict muss eine Warnung den Exit-Code ≠ 0 ergeben");
    assert!(fehler.contains("warning"), "warning must still be printed: {fehler}");
    assert!(fehler.contains("--strict"), "die Meldung erklärt den Exit-Code: {fehler}");
    assert!(p.join(".out").join("brief.pdf").exists(), "das PDF entsteht trotzdem – nur der Exit-Code ist streng");
}

#[test]
fn strict_ohne_warnungen_baut_normal() {
    let w = wurzel("strict-sauber");
    let p = projekt(&w, "brief", KOPF, RUMPF);
    let data = w.join("empfaenger.json");
    std::fs::write(&data, "{\"name\": \"A\"}").expect("json schreiben");

    let out = lauf(&["build", p.to_str().unwrap(), "--data", data.to_str().unwrap(), "--strict"]);
    assert!(out.status.success(), "ohne Warnungen bleibt --strict grün: {}", stderr(&out));
    assert_eq!(pdfs(&p), vec!["brief.pdf"], "das PDF entsteht");
}

#[test]
fn strict_gilt_auch_fuer_check() {
    let w = wurzel("strict-check");
    let p = projekt(&w, "brief", KOPF, RUMPF);
    let data = w.join("empfaenger.json");
    std::fs::write(&data, "{\"name\": \"A\", \"zuzatz\": 1}").expect("json schreiben");

    let out = lauf(&["check", p.to_str().unwrap(), "--data", data.to_str().unwrap(), "--strict"]);
    let fehler = stderr(&out);
    assert!(!out.status.success(), "check --strict muss bei Warnungen scheitern");
    assert!(fehler.contains("warning"), "warning must still be printed: {fehler}");
    assert!(fehler.contains("--strict"), "die Meldung erklärt den Exit-Code: {fehler}");
}

#[test]
fn pdf_standard_tagged_und_attach_flags_funktionieren() {
    let w = wurzel("pdf-a3-attach");
    let p = projekt(
        &w,
        "archiv",
        "title: Archivbeleg\nlang: de\ndate: 2026-12-13\n",
        "# Archiv\n\nInhalt für PDF/A-3b.",
    );
    let att = w.join("beilage.csv");
    std::fs::write(&att, "a,b\n1,2\n").expect("csv schreiben");

    let out_pdf = w.join("archiv.pdf");
    let out = lauf(&[
        "build",
        p.to_str().unwrap(),
        "-o",
        out_pdf.to_str().unwrap(),
        "--pdf-standard",
        "a-3b,ua-1",
        "--attach",
        att.to_str().unwrap(),
    ]);
    assert!(out.status.success(), "PDF/A-3b + PDF/UA-1 + --attach muss bauen: {}", stderr(&out));
    let bytes = std::fs::read(&out_pdf).expect("PDF lesen");
    let raw = String::from_utf8_lossy(&bytes);
    assert!(raw.contains("beilage.csv"), "Anhang beilage.csv im PDF erwartet");
    assert!(raw.contains("pdfaid:part>3</pdfaid:part>") || raw.contains("pdfaid:part=\"3\""), "PDF/A-3 XMP erwartet");
    assert!(raw.contains("pdfuaid:part>1</pdfuaid:part>") || raw.contains("pdfuaid:part=\"1\""), "PDF/UA-1 XMP erwartet");

    // --no-tagged entfernt den Strukturbaum
    let out_untagged = w.join("untagged.pdf");
    let out2 = lauf(&["build", p.to_str().unwrap(), "-o", out_untagged.to_str().unwrap(), "--no-tagged"]);
    assert!(out2.status.success(), "--no-tagged muss bauen: {}", stderr(&out2));
    let bytes2 = std::fs::read(&out_untagged).unwrap();
    let raw2 = String::from_utf8_lossy(&bytes2);
    assert!(!raw2.contains("/StructTreeRoot"), "--no-tagged darf kein /StructTreeRoot schreiben");
}
