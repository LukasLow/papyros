//! `papyros` – Bibliothek der Kommandozeile.
//!
//! Die Bin `papyros` ist eine dünne Hülle um diese Bausteine, damit die Logik
//! (z. B. die Live-Vorschau in [`watch`]) testbar bleibt.

pub mod templates;
pub mod watch;

use std::path::{Path, PathBuf};

use akku::cli::Matches;
use papyros::{Diagnostic, Json, Options, Project, Severity};

pub fn print_diags(list: &[Diagnostic]) {
    for d in list {
        let prefix = match d.severity {
            Severity::Error => "\x1b[1;31mFehler\x1b[0m",
            Severity::Warning => "\x1b[1;33mWarnung\x1b[0m",
        };
        eprintln!("{prefix}: {d}");
    }
}

/// Heutiges Datum in der **lokalen** Zeitzone.
///
/// `today` landet in Rechnungen und Briefen; in UTC wäre es kurz nach
/// Mitternacht einen Tag daneben. Den Versatz zur Ortszeit liefert unter Unix
/// `libc::localtime_r` – `libc` ist über akku/typst ohnehin im Abhängigkeitsbaum,
/// damit kommt keine neue Crate dazu.
pub fn today() -> Option<(i32, u8, u8)> {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?.as_secs() as i64;
    Some(civil_from_unix(secs, utc_offset_secs()))
}

/// Versatz der lokalen Zeitzone zu UTC in Sekunden (0, wenn nicht ermittelbar).
///
/// Ohne Unix (oder wenn die C-Bibliothek nichts liefert) bleibt es bei UTC – das
/// ist immer noch besser als ein geratenes Datum.
#[cfg(unix)]
pub fn utc_offset_secs() -> i64 {
    // `localtime_r` füllt `tm` mit der Ortszeit zum Zeitstempel; `tm_gmtoff`
    // ist der zugehörige Versatz in Sekunden (inkl. Sommerzeit).
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as libc::time_t).unwrap_or(0);
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    // SAFETY: `secs` und `&mut tm` sind gültige, lokale Werte; `localtime_r`
    // schreibt ausschließlich in `tm` und liest `secs`.
    let ok = unsafe { !libc::localtime_r(&secs, &mut tm).is_null() };
    if ok { tm.tm_gmtoff as i64 } else { 0 }
}

/// Ohne Unix gibt es keinen `localtime_r`: dann bleibt es bei UTC.
#[cfg(not(unix))]
pub fn utc_offset_secs() -> i64 {
    0
}

/// Datum `(Jahr, Monat, Tag)` für einen Unix-Zeitstempel plus Zeitzonen-Versatz.
///
/// Algorithmus von Howard Hinnant (`civil_from_days`), nur um den Versatz
/// verschoben – dadurch ist die Umrechnung ohne Uhr und ohne Zeitzone testbar.
pub fn civil_from_unix(secs: i64, utc_offset_secs: i64) -> (i32, u8, u8) {
    let days = (secs + utc_offset_secs).div_euclid(86_400);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    ((y + i64::from(m <= 2)) as i32, m as u8, d as u8)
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

/// Ziel der Ausgabe: der Standardordner `.out/`, ein expliziter Ordner, eine
/// explizite Datei oder stdout (`-o -`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OutTarget {
    Dir(PathBuf),
    File(PathBuf),
    Stdout,
}

/// Löst `-o` / `--out` auf.
///
/// Ohne `--out` bleibt es beim Ordner `<projekt>/.out/`. Mit `--out` gilt:
/// `-` schreibt auf stdout (nur bei genau einem Dokument), bei einem Dokument ist
/// der Pfad die Zieldatei (eine fehlende Endung wird zu `.pdf`/`.svg` ergänzt),
/// bei mehreren Dokumenten (JSONL) ist er ein Ordner. Ein abschließender `/`
/// erzwingt den Ordner auch bei einem einzelnen Dokument.
pub fn out_target(path: &Path, out: Option<&str>, docs: usize, ext: &str) -> Result<OutTarget, Vec<Diagnostic>> {
    let Some(out) = out else { return Ok(OutTarget::Dir(out_dir(path))) };
    if out == "-" {
        return if docs == 1 {
            Ok(OutTarget::Stdout)
        } else {
            Err(vec![
                Diagnostic::error(format!("`-o -` schreibt auf stdout und geht nur mit genau einem Dokument – dieser Lauf hat {docs}")).hint(
                    "gib mit `-o ORDNER` einen Ausgabeordner an oder sorge mit `--data` für genau einen Datensatz",
                ),
            ])
        };
    }
    let ziel = PathBuf::from(out);
    if docs != 1 || out.ends_with('/') || (ziel.exists() && ziel.is_dir()) {
        if ziel.exists() && !ziel.is_dir() {
            return Err(vec![Diagnostic::error(format!(
                "{out}: ist eine Datei, erwartet wird ein Ausgabeordner ({docs} Dokumente)"
            ))
            .hint("gib einen Ordner an (`-o ORDNER`) oder sorge für genau ein Dokument")]);
        }
        return Ok(OutTarget::Dir(ziel));
    }
    // Bloßes `-o bericht` soll `bericht.pdf` heißen, nicht `bericht`.
    Ok(OutTarget::File(if ziel.extension().is_some() { ziel } else { ziel.with_extension(ext) }))
}

/// Zieldatei für einen Lauf; `None` heißt stdout.
///
/// `name` gilt im Ordnerfall, `teil` ist die Seitennummer bei mehrseitigem SVG –
/// bei einer expliziten Datei muss das Suffix an *deren* Namen hängen, nicht am
/// Projektnamen.
fn ziel_datei(target: &OutTarget, name: &str, teil: Option<usize>) -> Option<PathBuf> {
    match target {
        OutTarget::Dir(dir) => Some(dir.join(name)),
        OutTarget::File(file) => Some(match teil {
            Some(i) => {
                let stem = file.file_stem().and_then(|s| s.to_str()).unwrap_or("ausgabe").to_string();
                let ext = file.extension().and_then(|s| s.to_str()).unwrap_or("svg");
                let parent = file.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
                parent.join(format!("{stem}-{}.{ext}", i + 1))
            }
            None => file.clone(),
        }),
        OutTarget::Stdout => None,
    }
}

/// Bytes schreiben: an `file` oder – bei `None` – nach stdout.
fn schreibe(file: Option<&Path>, bytes: &[u8]) -> Result<PathBuf, Vec<Diagnostic>> {
    let Some(file) = file else {
        use std::io::Write;
        let mut out = std::io::stdout().lock();
        out.write_all(bytes).and_then(|()| out.flush()).map_err(|e| vec![Diagnostic::error(format!("stdout: {e}"))])?;
        return Ok(PathBuf::from("-"));
    };
    std::fs::write(file, bytes).map_err(|e| vec![Diagnostic::error(format!("{}: {e}", file.display()))])?;
    Ok(file.to_path_buf())
}

/// Baut alle PDFs oder SVGs; liefert (Dateien, Seiten).
///
/// `out` ist das rohe `-o` / `--out` (siehe [`out_target`]).
pub fn build_project(
    path: &Path,
    project: &Project,
    data: &DataSource,
    emit_typst: bool,
    format: &str,
    out: Option<&str>,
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
    let runs = data.runs();
    let target = out_target(path, out, runs.len(), if as_svg { "svg" } else { "pdf" })?;
    if emit_typst && target == OutTarget::Stdout {
        return Err(vec![
            Diagnostic::error("`--emit-typst` und `-o -` gehen nicht zusammen").hint("schreibe das PDF in eine Datei oder einen Ordner"),
        ]);
    }
    match &target {
        OutTarget::Dir(dir) => {
            std::fs::create_dir_all(dir).map_err(|e| vec![Diagnostic::error(format!("{}: {e}", dir.display()))])?
        }
        OutTarget::File(file) => {
            if let Some(parent) = file.parent().filter(|p| !p.as_os_str().is_empty()) {
                std::fs::create_dir_all(parent).map_err(|e| vec![Diagnostic::error(format!("{}: {e}", parent.display()))])?;
            }
        }
        OutTarget::Stdout => {}
    }
    let mut written = vec![];
    let mut all_errors = vec![];
    let prepared = project.prepare()?;
    let default_data = prepared.default_data();
    for (d, idx) in runs {
        let name_data = d.or(default_data);
        let opts = Options { data: d, today: today() };
        if emit_typst && let Ok(src) = prepared.typst_source(&opts) {
            let name = project.output_name(name_data, idx).replace(".pdf", ".typ");
            let file = match &target {
                // Neben einer explizit genannten Datei: `.typ` statt die Datei selbst.
                OutTarget::File(file) => Some(file.with_extension("typ")),
                other => ziel_datei(other, &name, None),
            };
            let _ = schreibe(file.as_deref(), src.as_bytes());
        }
        if as_svg {
            match prepared.render_svg(&opts) {
                Ok(o) => {
                    print_diags(&o.warnings);
                    let base = project.output_name(name_data, idx);
                    let stem = base.strip_suffix(".pdf").unwrap_or(&base);
                    if o.pages.len() == 1 {
                        let file = ziel_datei(&target, &format!("{stem}.svg"), None);
                        written.push((schreibe(file.as_deref(), o.pages[0].as_bytes())?, 1));
                    } else {
                        for (i, svg) in o.pages.iter().enumerate() {
                            let file = ziel_datei(&target, &format!("{stem}-{}.svg", i + 1), Some(i));
                            written.push((schreibe(file.as_deref(), svg.as_bytes())?, 1));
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
                    let name = project.output_name(name_data, idx);
                    let file = ziel_datei(&target, &name, None);
                    written.push((schreibe(file.as_deref(), &o.pdf)?, o.pages));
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

/// Projektordner zu einer `.papyros`-Datei packen.
///
/// Gepackt werden nur Ordner: Eine einzelne `.prs`-Datei und eine bereits
/// gepackte `.papyros`-Datei ergeben kein sinnvolles Paket – beide werden mit
/// klarer Meldung abgelehnt. Der Name kommt vom echten Ordnernamen, damit
/// `papyros pack .` nicht plötzlich `projekt.papyros` heißt; ein Ordner
/// `brief.papyros/` wird zu `brief.papyros.zip` (der `.papyros`-Name ist schon
/// vom Ordner belegt).
pub fn pack(dir: &Path) -> Result<(), Vec<Diagnostic>> {
    let meta = std::fs::metadata(dir).map_err(|e| vec![Diagnostic::error(format!("{}: {e}", dir.display()))])?;
    if !meta.is_dir() {
        let dateiname = dir.file_name().and_then(|n| n.to_str()).unwrap_or("");
        let gepackt = dateiname.ends_with(".papyros") || dateiname.ends_with(".papyros.zip");
        let fehler = if gepackt {
            Diagnostic::error(format!("{}: bereits gepackt", dir.display()))
                .hint("`papyros build` baut eine `.papyros`-Datei direkt; zum Ändern vorher entpacken")
        } else {
            Diagnostic::error(format!("{}: ist eine Datei – `papyros pack` packt Ordner", dir.display()))
                .hint("übergebe den Projektordner, z. B. `mein-brief.papyros/`")
        };
        return Err(vec![fehler]);
    }
    // Kanonisch auflösen: `papyros pack .` soll wie sein Ordner heißen und neben
    // ihm landen, nicht im Ordner selbst.
    let ordner = dir.canonicalize().unwrap_or_else(|_| dir.to_path_buf());
    let project = Project::open(&ordner).map_err(|e| vec![e])?;
    let zip = project.to_zip().map_err(|e| vec![e])?;
    let name = ordner.file_name().and_then(|n| n.to_str()).unwrap_or("projekt").to_string();
    let datei = if name.ends_with(".papyros") { format!("{name}.zip") } else { format!("{name}.papyros") };
    let target = ordner.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new(".")).join(datei);
    std::fs::write(&target, zip).map_err(|e| vec![Diagnostic::error(format!("{}: {e}", target.display()))])?;
    println!("\x1b[1;32m✓\x1b[0m {} ({} Dateien)", target.display(), project.files().len());
    Ok(())
}

/// Standardbibliothek mit Komponenten und Props ausgeben.
pub fn print_std() {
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

    /// Vorhandener Projektordner im Temp-Verzeichnis (`out_dir` prüft, ob der Pfad ein Ordner ist).
    fn projekt_ordner() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("papyros-cli-projekt-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("Projektordner anlegen");
        dir
    }

    #[test]
    fn ohne_out_bleibt_es_bei_dem_punkt_out_ordner() {
        let projekt = projekt_ordner();
        assert_eq!(out_target(&projekt, None, 1, "pdf").unwrap(), OutTarget::Dir(projekt.join(".out")));
        // Auch bei JSONL mit mehreren Dokumenten: Standard bleibt .out/.
        assert_eq!(out_target(&projekt, None, 3, "svg").unwrap(), OutTarget::Dir(projekt.join(".out")));
    }

    #[test]
    fn out_datei_bei_einem_dokument() {
        let projekt = Path::new("/tmp/papyros-testprojekt");
        assert_eq!(out_target(projekt, Some("/tmp/bericht.pdf"), 1, "pdf").unwrap(), OutTarget::File(PathBuf::from("/tmp/bericht.pdf")));
        // Fehlende Endung ergibt das Format, nicht eine Datei ohne Endung.
        assert_eq!(out_target(projekt, Some("/tmp/bericht"), 1, "pdf").unwrap(), OutTarget::File(PathBuf::from("/tmp/bericht.pdf")));
        assert_eq!(out_target(projekt, Some("/tmp/bericht"), 1, "svg").unwrap(), OutTarget::File(PathBuf::from("/tmp/bericht.svg")));
        // Ein vorhandener Ordner gewinnt gegen die Datei-Annahme.
        assert_eq!(out_target(projekt, Some("/tmp"), 1, "pdf").unwrap(), OutTarget::Dir(PathBuf::from("/tmp")));
        // Abschließender `/` erzwingt den Ordner.
        assert_eq!(out_target(projekt, Some("/tmp/pdfs/"), 1, "pdf").unwrap(), OutTarget::Dir(PathBuf::from("/tmp/pdfs/")));
    }

    #[test]
    fn out_ordner_bei_mehreren_dokumenten() {
        let projekt = Path::new("/tmp/papyros-testprojekt");
        assert_eq!(out_target(projekt, Some("/tmp/pdfs"), 2, "pdf").unwrap(), OutTarget::Dir(PathBuf::from("/tmp/pdfs")));
    }

    #[test]
    fn out_stdout_nur_bei_genau_einem_dokument() {
        let projekt = Path::new("/tmp/papyros-testprojekt");
        assert_eq!(out_target(projekt, Some("-"), 1, "pdf").unwrap(), OutTarget::Stdout);
        let fehler = out_target(projekt, Some("-"), 2, "pdf").expect_err("zwei Dokumente passen nicht auf stdout");
        assert!(fehler[0].is_error());
        assert!(fehler[0].message.contains("stdout"), "klare Meldung: {}", fehler[0]);
        assert!(!fehler[0].hints.is_empty(), "Hinweis auf Ordner/--data fehlt");
    }

    #[test]
    fn out_datei_mit_mehreren_dokumenten_ist_ein_fehler() {
        // Eine vorhandene Datei als Ziel für mehrere Dokumente: klarer Fehler statt
        // stillem Überschreiben.
        let datei = temp("out-ziel.pdf", "alt");
        let fehler = out_target(Path::new("/tmp/papyros-testprojekt"), Some(&datei), 2, "pdf")
            .expect_err("Datei als Ziel für zwei Dokumente");
        assert!(fehler[0].message.to_lowercase().contains("ordner"), "Meldung muss einen Ordner verlangen: {}", fehler[0]);
    }

    #[test]
    fn civil_from_unix_beruecksichtigt_den_zeitzonen_versatz() {
        // 2026-01-01T00:00:00Z
        let secs = 1_767_225_600;
        assert_eq!(civil_from_unix(secs, 0), (2026, 1, 1));
        // Eine Stunde westlich ist noch der 31.12.
        assert_eq!(civil_from_unix(secs, -3600), (2025, 12, 31));
        // Östlich bleibt es der 1.1. (05:30 in Indien).
        assert_eq!(civil_from_unix(secs, 19_800), (2026, 1, 1));
        // Sommerzeit-Versatz und ein Zeitstempel mitten am Tag.
        assert_eq!(civil_from_unix(secs + 43_200, 7_200), (2026, 1, 1));
        // Vor der Epoche (negativer Zeitstempel) darf nichts unter null rutschen.
        assert_eq!(civil_from_unix(-1, 0), (1969, 12, 31));
    }

    #[test]
    fn versatz_zur_ortszeit_ist_plausibel() {
        // Unter Unix liefert `localtime_r` einen echten Versatz; realistisch sind
        // -12 h bis +14 h (mit Sommerzeit). Ohne Unix bleibt es bei 0.
        let versatz = utc_offset_secs();
        assert!((-12 * 3600..=14 * 3600).contains(&versatz), "unplausibler Zeitzonen-Versatz: {versatz}");
    }

    #[test]
    fn today_liegt_auf_dem_lokalen_kalendertag() {
        let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64;
        assert_eq!(today(), Some(civil_from_unix(secs, utc_offset_secs())));
    }
}
