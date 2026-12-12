//! `papyros` – Kommandozeile.
//!
//! ```text
//! papyros build <projekt>            → <projekt>/.out/<name>.pdf
//! papyros build <projekt> --data x.json|x.jsonl
//! papyros check <projekt>
//! papyros watch <projekt>            Live-Vorschau auf http://localhost:4242
//! papyros new <vorlage> <ziel>       brief, rechnung, hausarbeit, report, flyer, leer
//! papyros pack <ordner>              → <name>.papyros (eine Datei)
//! papyros std                        Standardbibliothek anzeigen
//! ```

mod templates;
mod watch;

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;

use akku::cli::{Arg, Command, Matches};
use papyros::{Diagnostic, Json, Options, Project, Severity};

fn main() -> ExitCode {
    let cmd = Command::new("papyros")
        .version(env!("CARGO_PKG_VERSION"))
        .about("Dokumente wie Svelte-Komponenten bauen: Markdown + Komponenten + CSS → PDF")
        .subcommand_required(true)
        .subcommand(
            Command::new("build")
                .about("Projekt kompilieren; PDFs landen in .out/")
                .arg(Arg::positional("projekt").required(true).help("Ordner (name.papyros/), .papyros-Datei oder .prs-Datei"))
                .arg(Arg::option("data").short('d').long("data").value_name("DATEI").help("Daten als .json (ein PDF) oder .jsonl (ein PDF pro Zeile)"))
                .arg(Arg::option("format").short('f').long("format").default_value("pdf").help("Ausgabeformat: pdf (Standard) oder svg"))
                .arg(Arg::flag("typst").long("emit-typst").help("erzeugten Typst-Code zusätzlich in .out/ ablegen")),
        )
        .subcommand(
            Command::new("check")
                .about("Projekt prüfen, ohne PDF zu schreiben")
                .arg(Arg::positional("projekt").required(true))
                .arg(Arg::option("data").short('d').long("data").value_name("DATEI")),
        )
        .subcommand(
            Command::new("watch")
                .about("Bei jeder Änderung neu bauen, Live-Vorschau im Browser")
                .arg(Arg::positional("projekt").required(true))
                .arg(Arg::option("data").short('d').long("data").value_name("DATEI"))
                .arg(Arg::option("host").long("host").default_value("127.0.0.1").help("Bind-Adresse (z. B. 0.0.0.0 im Container)"))
                .arg(Arg::option("port").short('p').long("port").default_value("4242")),
        )
        .subcommand(
            Command::new("new")
                .about("Neues Projekt aus einer Vorlage anlegen")
                .arg(Arg::positional("vorlage").required(true).help("brief, rechnung, hausarbeit, report, flyer, leer"))
                .arg(Arg::positional("ziel").required(true).help("z. B. mein-brief.papyros")),
        )
        .subcommand(Command::new("pack").about("Ordner zu einer .papyros-Datei packen").arg(Arg::positional("ordner").required(true)))
        .subcommand(Command::new("std").about("Komponenten der Standardbibliothek anzeigen"));

    let matches = cmd.parse();
    let Some((name, m)) = matches.subcommand() else { return ExitCode::FAILURE };
    let result = match name {
        "build" => build(m),
        "check" => check(m),
        "watch" => watch::run(m),
        "new" => templates::new(m.get_str("vorlage").unwrap_or(""), Path::new(m.get_str("ziel").unwrap_or(""))),
        "pack" => pack(Path::new(m.get_str("ordner").unwrap_or("."))),
        "std" => {
            print_std();
            Ok(())
        }
        _ => Err(vec![Diagnostic::error(format!("unbekannter Befehl {name}"))]),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(errors) => {
            print_diags(&errors);
            ExitCode::FAILURE
        }
    }
}

pub fn print_diags(list: &[Diagnostic]) {
    for d in list {
        let prefix = match d.severity {
            Severity::Error => "\x1b[1;31mFehler\x1b[0m",
            Severity::Warning => "\x1b[1;33mWarnung\x1b[0m",
        };
        eprintln!("{prefix}: {d}");
    }
}

/// Heutiges Datum (UTC) ohne externe Abhängigkeiten.
pub fn today() -> Option<(i32, u8, u8)> {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?.as_secs() as i64;
    let days = secs.div_euclid(86_400);
    // Algorithmus von Howard Hinnant (civil_from_days)
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    Some(((y + i64::from(m <= 2)) as i32, m as u8, d as u8))
}

/// Ausgabeordner: `<projekt>/.out/` bzw. `.out/` neben einer Datei.
pub fn out_dir(path: &Path) -> PathBuf {
    if path.is_dir() {
        path.join(".out")
    } else {
        path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new(".")).join(".out")
    }
}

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

/// Liest `--data`: `.json` = ein Datensatz, `.jsonl`/`.ndjson` = ein Datensatz pro Zeile.
pub fn load_data(path: Option<&str>) -> Result<DataSource, Vec<Diagnostic>> {
    let Some(path) = path else { return Ok(DataSource::Default) };
    let text = std::fs::read_to_string(path).map_err(|e| vec![Diagnostic::error(format!("{path}: {e}"))])?;
    let records = parse_data(path, &text)?;
    if records.is_empty() {
        return Err(vec![
            Diagnostic::error(format!("{path}: keine Datensätze")).hint(
                "die Datei enthält keine Datenzeile – ohne `--data` rendert papyros die Beispieldaten aus `data:` im Projektkopf",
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
        Ok(vec![papyros::parse_json(text).map_err(|e| vec![e.in_file(path)])?])
    }
}

pub fn open(m: &Matches) -> Result<(PathBuf, Project), Vec<Diagnostic>> {
    let path = PathBuf::from(m.get_str("projekt").unwrap_or("."));
    let project = Project::open(&path).map_err(|e| vec![e])?;
    Ok((path, project))
}

/// Baut alle PDFs oder SVGs; liefert (Dateien, Seiten).
pub fn build_project(
    path: &Path,
    project: &Project,
    data: &DataSource,
    emit_typst: bool,
    format: &str,
) -> Result<Vec<(PathBuf, usize)>, Vec<Diagnostic>> {
    let as_svg = match format.to_lowercase().as_str() {
        "pdf" => false,
        "svg" => true,
        other => {
            return Err(vec![
                Diagnostic::error(format!("unbekanntes Format `{other}`")).hint("erlaubt: pdf oder svg"),
            ]);
        }
    };
    let out = out_dir(path);
    std::fs::create_dir_all(&out).map_err(|e| vec![Diagnostic::error(format!("{}: {e}", out.display()))])?;
    let runs = data.runs();
    let mut written = vec![];
    let mut all_errors = vec![];
    let prepared = project.prepare()?;
    let default_data = prepared.default_data();
    for (d, idx) in runs {
        let name_data = d.or(default_data);
        let opts = Options { data: d, today: today() };
        if emit_typst && let Ok(src) = prepared.typst_source(&opts) {
            let name = project.output_name(name_data, idx).replace(".pdf", ".typ");
            let _ = std::fs::write(out.join(name), src);
        }
        if as_svg {
            match prepared.render_svg(&opts) {
                Ok(o) => {
                    print_diags(&o.warnings);
                    let base = project.output_name(name_data, idx);
                    let stem = base.strip_suffix(".pdf").unwrap_or(&base);
                    if o.pages.len() == 1 {
                        let file = out.join(format!("{stem}.svg"));
                        std::fs::write(&file, &o.pages[0]).map_err(|e| vec![Diagnostic::error(format!("{}: {e}", file.display()))])?;
                        written.push((file, 1));
                    } else {
                        for (i, svg) in o.pages.iter().enumerate() {
                            let file = out.join(format!("{stem}-{}.svg", i + 1));
                            std::fs::write(&file, svg).map_err(|e| vec![Diagnostic::error(format!("{}: {e}", file.display()))])?;
                            written.push((file, 1));
                        }
                    }
                }
                Err(mut e) => {
                    if let Some(i) = idx {
                        for d in &mut e {
                            d.message = format!("Datensatz {}: {}", i + 1, d.message);
                        }
                    }
                    all_errors.append(&mut e);
                }
            }
        } else {
            match prepared.render(&opts) {
                Ok(o) => {
                    print_diags(&o.warnings);
                    let file = out.join(project.output_name(name_data, idx));
                    std::fs::write(&file, &o.pdf).map_err(|e| vec![Diagnostic::error(format!("{}: {e}", file.display()))])?;
                    written.push((file, o.pages));
                }
                Err(mut e) => {
                    if let Some(i) = idx {
                        for d in &mut e {
                            d.message = format!("Datensatz {}: {}", i + 1, d.message);
                        }
                    }
                    all_errors.append(&mut e);
                }
            }
        }
    }
    if all_errors.is_empty() { Ok(written) } else { Err(all_errors) }
}

fn build(m: &Matches) -> Result<(), Vec<Diagnostic>> {
    let (path, project) = open(m)?;
    let data = load_data(m.get_str("data"))?;
    let format = m.get_str("format").unwrap_or("pdf");
    let start = Instant::now();
    let written = build_project(&path, &project, &data, m.get_flag("typst"), format)?;
    let ms = start.elapsed().as_millis();
    for (file, pages) in &written {
        println!("\x1b[1;32m✓\x1b[0m {} ({pages} {})", file.display(), if *pages == 1 { "Seite" } else { "Seiten" });
    }
    let label = format.to_uppercase();
    println!("  {} {label} in {ms} ms", written.len());
    Ok(())
}

fn check(m: &Matches) -> Result<(), Vec<Diagnostic>> {
    let (_, project) = open(m)?;
    let data = load_data(m.get_str("data"))?;
    for (d, _) in data.runs() {
        let warnings = project.check(&Options { data: d, today: today() })?;
        print_diags(&warnings);
    }
    println!("\x1b[1;32m✓\x1b[0m alles in Ordnung");
    Ok(())
}

fn pack(dir: &Path) -> Result<(), Vec<Diagnostic>> {
    let project = Project::open(dir).map_err(|e| vec![e])?;
    let zip = project.to_zip().map_err(|e| vec![e])?;
    let name = dir.file_name().and_then(|n| n.to_str()).unwrap_or("projekt");
    let name = if name.ends_with(".papyros") { format!("{name}.zip") } else { format!("{name}.papyros") };
    let target = dir.parent().unwrap_or(Path::new(".")).join(&name);
    let target = if dir.extension().is_some_and(|e| e == "papyros") {
        // `x.papyros/` → `x.papyros.zip` wäre verwirrend: als `x.pack.papyros` ablegen
        dir.with_extension("pack.papyros")
    } else {
        target
    };
    std::fs::write(&target, zip).map_err(|e| vec![Diagnostic::error(format!("{}: {e}", target.display()))])?;
    println!("\x1b[1;32m✓\x1b[0m {} ({} Dateien)", target.display(), project.files().len());
    Ok(())
}

fn print_std() {
    println!("Standardbibliothek – einbinden wie eigene Dateien über `use:` (Groß-/Kleinschreibung egal)\n");
    let mut current = "";
    for (path, src) in papyros::stdlib::FILES {
        let mut parts = path.split('/');
        let _ = parts.next();
        let group = parts.next().unwrap_or("");
        if group != current {
            current = group;
            let label = match group {
                "paper" => "std/paper/   – Papierformate, Nutzen- & Falzbögen",
                "norm" => "std/norm/    – Normen & feste Dokument-Vorgaben",
                "comp" => "std/comp/    – Wiederverwendbare Einzelbausteine",
                other => other,
            };
            println!("\n{label}");
        }
        let short = path.strip_suffix(".prs").unwrap_or(path);
        let tag = papyros::compiler::component_name(path);
        let props = papyros::compiler::parse_prs(path, src)
            .map(|f| {
                f.front
                    .props
                    .iter()
                    .map(|p| format!("{}{}", p.name, if p.required { "" } else { "?" }))
                    .collect::<Vec<_>>()
                    .join(", ")
            })
            .unwrap_or_default();
        println!("  {short:<32} <{tag}>  {props}");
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
            assert!(fehler[0].message.contains("keine Datensätze"), "klare Meldung: {}", fehler[0]);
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
}
