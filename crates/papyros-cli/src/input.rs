//! Eingaben eines Laufs: `<project>` öffnen und `--data` (Datei, JSONL, stdin) lesen.

use std::path::PathBuf;

use akku::cli::Matches;
use papyros::{Diagnostic, Json, Project};

/// Datensätze für einen Build.
///
/// „Kein `--data` übergeben“ und „`--data`-`.jsonl` mit 0 Datensätzen“ sind
/// ausdrücklich nicht dasselbe: nur ohne `--data` dürfen die Beispieldaten aus
/// `data:` im Projektkopf einspringen. Wer Datensätze übergibt und keine bekommt,
/// will kein Dokument für einen Empfänger, den es nicht gibt.
#[derive(Debug, PartialEq)]
pub enum DataSource {
    /// Kein `--data`: ein Dokument aus den Beispieldaten des Projekts.
    Default,
    /// `--data`: ein Dokument pro Datensatz (nie leer, leere Dateien sind Fehler).
    Records(Vec<Json>),
}

impl DataSource {
    /// Renderläufe als `(Datensatz, Index)`: Standarddaten ohne Datensatz, ein Lauf
    /// pro Datensatz, ab zwei Datensätzen mit Index für den Dateinamen.
    pub fn runs(&self) -> Vec<(Option<&Json>, Option<usize>)> {
        match self {
            Self::Default => vec![(None, None)],
            Self::Records(records) => match records.len() {
                0 => vec![],
                1 => vec![(Some(&records[0]), None)],
                _ => records.iter().enumerate().map(|(i, d)| (Some(d), Some(i))).collect(),
            },
        }
    }
}

/// Pfad-Kennung für Daten von stdin (`--data -`).
pub const STDIN: &str = "-";

/// Liest `--data`: `.json` = ein Datensatz (oder ein Array = mehrere),
/// `.jsonl`/`.ndjson` = ein Datensatz pro Zeile, `-` = stdin.
pub fn load_data(path: Option<&str>) -> Result<DataSource, Vec<Diagnostic>> {
    let Some(path) = path else { return Ok(DataSource::Default) };
    let text = if path == STDIN {
        let mut text = String::new();
        use std::io::Read;
        std::io::stdin().read_to_string(&mut text).map_err(|e| vec![Diagnostic::error(format!("stdin: {e}"))])?;
        text
    } else {
        std::fs::read_to_string(path).map_err(|e| vec![Diagnostic::error(format!("{path}: {e}"))])?
    };
    let records = if path == STDIN { parse_data_stdin(&text)? } else { parse_data(path, &text)? };
    if records.is_empty() {
        let quelle = if path == STDIN { "stdin" } else { path };
        return Err(vec![
            Diagnostic::error(format!("{quelle}: no data records found")).hint(
                "input contains no records – omit `--data` to render default data from `data:` in frontmatter",
            ),
        ]);
    }
    Ok(DataSource::Records(records))
}

/// Zerlegt den Inhalt einer `--data`-Datei in Datensätze (ohne Dateisystem).
pub fn parse_data(path: &str, text: &str) -> Result<Vec<Json>, Vec<Diagnostic>> {
    if path.ends_with(".jsonl") || path.ends_with(".ndjson") {
        text.lines()
            .enumerate()
            .filter(|(_, l)| !l.trim().is_empty())
            .map(|(i, l)| papyros::parse_json(l).map_err(|e| vec![e.at(path, i + 1)]))
            .collect()
    } else {
        let json = papyros::parse_json(text).map_err(|e| vec![e.in_file(path)])?;
        records_from(json).map_err(|e| vec![e.in_file(path)])
    }
}

/// Datensätze aus stdin: das Format kommt aus dem Inhalt, nicht aus dem Dateinamen.
///
/// Erst wird der ganze Text als JSON gelesen (auch mehrzeilig und als Array);
/// scheitert das, gilt „eine Zeile pro Objekt“ (JSONL) – so kommt es aus einer Pipe.
pub fn parse_data_stdin(text: &str) -> Result<Vec<Json>, Vec<Diagnostic>> {
    if let Ok(json) = papyros::parse_json(text) {
        return records_from(json).map_err(|e| vec![e]);
    }
    text.lines()
        .enumerate()
        .filter(|(_, l)| !l.trim().is_empty())
        .map(|(i, l)| papyros::parse_json(l).map_err(|e| vec![e.at(STDIN, i + 1)]))
        .collect()
}

/// Ein JSON-Array ist ein Serienbrief (ein Datensatz pro Objekt), sonst ein Datensatz.
fn records_from(mut json: Json) -> Result<Vec<Json>, Diagnostic> {
    if !matches!(json, Json::Array(_)) {
        return Ok(vec![json]);
    }
    // `Json` hat einen `Drop` (tiefe Bäume), deshalb wird der Inhalt nur entnommen.
    let items = match &mut json {
        Json::Array(items) => std::mem::take(items),
        _ => unreachable!("oben als Array geprüft"),
    };
    let mut records = Vec::with_capacity(items.len());
    for (i, item) in items.into_iter().enumerate() {
        if !matches!(item, Json::Object(_)) {
            return Err(Diagnostic::error(format!(
                "record {} in JSON array is not an object, found {}",
                i + 1,
                item.type_name()
            )));
        }
        records.push(item);
    }
    Ok(records)
}

pub fn open(m: &Matches) -> Result<(PathBuf, Project), Vec<Diagnostic>> {
    let path = PathBuf::from(m.get_str("project").unwrap_or("."));
    let project = Project::open(&path).map_err(|e| vec![e])?;
    Ok((path, project))
}


/// Hängt die Datensatz-Nummer (1-basiert) an Fehler – bei JSONL ist sonst unklar, wer scheitert.
pub fn mit_datensatz(errors: &mut [Diagnostic], idx: Option<usize>) {
    let Some(i) = idx else { return };
    for d in errors {
        d.message = format!("record {}: {}", i + 1, d.message);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Datei im Temp-Ordner (ohne zusätzliche Dev-Abhängigkeit).
    fn temp(name: &str, inhalt: &str) -> String {
        let pfad = std::env::temp_dir().join(format!("papyros-cli-{}-{name}", std::process::id()));
        std::fs::write(&pfad, inhalt).expect("Testdatei schreiben");
        pfad.to_string_lossy().into_owned()
    }

    #[test]
    fn ohne_data_greifen_die_beispieldaten() {
        let data = load_data(None).expect("kein --data ist kein Fehler");
        assert_eq!(data, DataSource::Default);
        let runs = data.runs();
        assert_eq!(runs.len(), 1, "genau ein Dokument");
        assert!(runs[0].0.is_none(), "ohne Datensatz, damit `data:` aus dem Projektkopf greift");
        assert_eq!(runs[0].1, None, "ohne Numerierung im Dateinamen");
    }

    #[test]
    fn leere_jsonl_ist_ein_fehler_statt_beispieldaten() {
        for inhalt in ["", "\n", "\n \n\t\n"] {
            let datei = temp("leer.jsonl", inhalt);
            let fehler = load_data(Some(&datei)).expect_err("leere .jsonl darf nicht wie „kein --data“ aussehen");
            assert!(fehler.iter().all(|d| d.is_error()), "harter Fehler, damit der Exit-Code 1 ist: {fehler:?}");
            assert!(fehler[0].message.contains("no data records"), "clear message: {}", fehler[0]);
            assert!(!fehler[0].hints.is_empty(), "Hinweis auf die Beispieldaten fehlt");
        }
    }

    #[test]
    fn leere_ndjson_ist_ebenfalls_ein_fehler() {
        let datei = temp("leer.ndjson", "\n");
        assert!(load_data(Some(&datei)).is_err());
    }

    #[test]
    fn jsonl_ergibt_einen_lauf_pro_zeile() {
        let datei = temp("zwei.jsonl", "{\"nr\": 1}\n\n{\"nr\": 2}\n");
        let data = load_data(Some(&datei)).expect("gültige .jsonl");
        let DataSource::Records(records) = &data else { panic!("--data muss Datensätze liefern, nicht die Beispieldaten") };
        assert_eq!(records.len(), 2, "Leerzeilen zählen nicht als Datensatz");
        let runs = data.runs();
        let indizes: Vec<Option<usize>> = runs.iter().map(|(_, i)| *i).collect();
        assert_eq!(indizes, vec![Some(0), Some(1)], "ab zwei Datensätzen wird der Dateiname numeriert");
        assert!(runs.iter().all(|(d, _)| d.is_some()), "jeder Lauf hat seinen Datensatz");
    }

    #[test]
    fn ein_datensatz_bekommt_keinen_index() {
        let datei = temp("eins.jsonl", "{\"nr\": 1}\n");
        let data = load_data(Some(&datei)).expect("gültige .jsonl");
        assert_eq!(data.runs().len(), 1);
        assert_eq!(data.runs()[0].1, None, "einzelnes Dokument ohne -1 im Dateinamen");
    }

    #[test]
    fn json_datei_ist_ein_dokument() {
        let datei = temp("eins.json", "{\"nr\": 1}");
        let data = load_data(Some(&datei)).expect("gültiges .json");
        assert!(matches!(data, DataSource::Records(_)), "--data .json ist ein Datensatz, kein Standarddatenfall");
        assert_eq!(data.runs().len(), 1);
    }

    #[test]
    fn kaputte_jsonl_bleibt_ein_fehler() {
        let datei = temp("kaputt.jsonl", "{\"nr\": 1}\n{kaputt\n");
        let fehler = load_data(Some(&datei)).expect_err("ungültige Zeile");
        assert_eq!(fehler[0].line, Some(2), "Zeile 2 ist die kaputte: {}", fehler[0]);
    }

    #[test]
    fn keine_datensaetze_ergeben_keinen_lauf() {
        // Über `load_data` nicht erreichbar; `runs` soll trotzdem nichts erfinden.
        assert!(DataSource::Records(vec![]).runs().is_empty());
    }

    // ------------------------------------------------- Daten aus Datei & stdin

    #[test]
    fn json_array_ist_ein_serienbrief() {
        let records = parse_data("serie.json", "[{\"nr\": 1}, {\"nr\": 2}]").expect("Array = mehrere Datensätze");
        assert_eq!(records.len(), 2, "ein Element pro Datensatz");
    }

    #[test]
    fn json_array_mit_nicht_objekten_ist_ein_fehler() {
        let fehler = parse_data("serie.json", "[1, 2]").expect_err("aus Zahlen wird kein Serienbrief");
        assert!(fehler[0].message.contains("object"), "clear message: {}", fehler[0]);
        assert!(fehler[0].message.contains("record 1"), "mentions first record: {}", fehler[0]);
    }

    #[test]
    fn jsonl_zaehlt_weiter_nach_zeilen() {
        let records = parse_data("serie.jsonl", "{\"nr\": 1}\n[{\"nr\": 2}]\n").expect("JSONL bleibt zeilenweise");
        assert_eq!(records.len(), 2, "in JSONL ist auch eine Array-Zeile ein Datensatz");
    }

    #[test]
    fn stdin_erkennt_jsonl_am_mehrzeiligen_inhalt() {
        let records = parse_data_stdin("{\"nr\": 1}\n{\"nr\": 2}\n").expect("zwei Zeilen = zwei Datensätze");
        assert_eq!(records.len(), 2);
    }

    #[test]
    fn stdin_erkennt_ein_mehrzeiliges_json_objekt() {
        let records = parse_data_stdin("{\n  \"nr\": 1\n}\n").expect("ein Objekt über mehrere Zeilen ist ein Datensatz");
        assert_eq!(records.len(), 1, "kein JSONL, nur weil Zeilen umbrechen");
    }

    #[test]
    fn stdin_versteht_json_arrays() {
        let records = parse_data_stdin("[{\"nr\": 1}, {\"nr\": 2}]").expect("Array aus stdin");
        assert_eq!(records.len(), 2);
    }

    #[test]
    fn leeres_stdin_sind_keine_datensaetze() {
        // Kein Parse-Fehler, sondern „nichts geliefert“ – `load_data` macht daraus einen harten Fehler.
        assert!(parse_data_stdin("").expect("leer ist kein Syntaxfehler").is_empty());
        assert!(parse_data_stdin("\n \n").expect("Leerzeilen zählen nicht").is_empty());
    }
}

