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

pub fn load_data(path: Option<&str>) -> Result<Vec<Json>, Vec<Diagnostic>> {
    let Some(path) = path else { return Ok(vec![]) };
    let text = std::fs::read_to_string(path).map_err(|e| vec![Diagnostic::error(format!("{path}: {e}"))])?;
    if path.ends_with(".jsonl") || path.ends_with(".ndjson") {
        text.lines()
            .enumerate()
            .filter(|(_, l)| !l.trim().is_empty())
            .map(|(i, l)| papyros::parse_json(l).map_err(|e| vec![e.at(path, i + 1)]))
            .collect()
    } else {
        Ok(vec![papyros::parse_json(&text).map_err(|e| vec![e.in_file(path)])?])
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
    data: &[Json],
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
    let runs: Vec<(Option<&Json>, Option<usize>)> = match data.len() {
        0 => vec![(None, None)],
        1 => vec![(Some(&data[0]), None)],
        _ => data.iter().enumerate().map(|(i, d)| (Some(d), Some(i))).collect(),
    };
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

/// Projektordner zu einer `.papyros`-Datei packen.
pub fn pack(dir: &Path) -> Result<(), Vec<Diagnostic>> {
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
