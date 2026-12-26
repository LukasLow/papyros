//! `papyros build`: Argumente, Ausgabeziel (`-o`), Dateinamen, Anhänge und das
//! Schreiben der PDFs/SVGs.

use std::path::{Path, PathBuf};
use std::time::Instant;

use akku::cli::{Arg, Command, Matches};
use papyros::{Attachment, AttachmentRelationship, Diagnostic, Options, Project, SecurityPolicy};

use crate::clock::today;
use crate::input::{DataSource, load_data, mit_datensatz, open};
use crate::{compile_flags, term};

pub fn command() -> Command {
    compile_flags::args(Command::new("build").about("Compile a project; outputs go to .out/ or the `-o` target"))
        .arg(Arg::option("format").short('f').long("format").default_value("pdf").help("Output format: pdf (default) or svg"))
        .arg(
            Arg::option("out")
                .short('o')
                .long("out")
                .value_name("TARGET")
                .help("Output target instead of .out/: file (single document), directory (batch), or `-` for stdout"),
        )
        .arg(Arg::flag("typst").long("emit-typst").help("Also write generated Typst source next to the output"))
        .arg(Arg::option("attach").long("attach").value_name("FILE").help("Attach file(s) to the generated PDF (comma-separated paths)"))
}

pub fn run(m: &Matches) -> Result<(), Vec<Diagnostic>> {
    let (path, project) = open(m)?;
    let data = load_data(m.get_str("data"))?;
    let format = m.get_str("format").unwrap_or("pdf");
    let out = m.get_str("out");
    let start = Instant::now();
    let security = compile_flags::security(m)?;
    let (pdf_standards, tagged) = compile_flags::pdf(m)?;
    let attachments = attachments(m.get_str("attach"))?;
    let written = build_project_with_options(
        &path,
        &project,
        &data,
        m.get_flag("typst"),
        format,
        out,
        m.get_flag("strict"),
        security,
        &pdf_standards,
        tagged,
        &attachments,
    )?;
    let ms = start.elapsed().as_millis();
    // Mit `-o -` trägt stdout das PDF: die Zusammenfassung geht dann nach stderr.
    let to_stderr = out == Some("-");
    for (file, pages) in &written {
        let line = format!("{} ({pages} {})", file.display(), if *pages == 1 { "page" } else { "pages" });
        if to_stderr { term::ok_stderr(line) } else { term::ok(line) }
    }
    let summary = format!("  {} {} in {ms} ms", written.len(), format.to_uppercase());
    if to_stderr {
        eprintln!("{summary}");
    } else {
        println!("{summary}");
    }
    Ok(())
}

/// `--attach a.csv,b.xml`: Dateien lesen, MIME-Typ und Beziehung ableiten.
pub fn attachments(raw: Option<&str>) -> Result<Vec<Attachment>, Vec<Diagnostic>> {
    let Some(raw) = raw else { return Ok(vec![]) };
    let mut out = vec![];
    for item in raw.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        let p = Path::new(item);
        let data = std::fs::read(p).map_err(|e| vec![Diagnostic::error(format!("--attach `{item}`: {e}"))])?;
        let name = p.file_name().and_then(|n| n.to_str()).unwrap_or(item).to_string();
        let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
        let mime = match ext.as_str() {
            "xml" => "text/xml",
            "csv" => "text/csv",
            "json" => "application/json",
            "txt" => "text/plain",
            "pdf" => "application/pdf",
            "png" => "image/png",
            "jpg" | "jpeg" => "image/jpeg",
            "svg" => "image/svg+xml",
            _ => "application/octet-stream",
        };
        let relationship = match name.to_ascii_lowercase().as_str() {
            "factur-x.xml" | "xrechnung.xml" | "zugferd-invoice.xml" => AttachmentRelationship::Alternative,
            _ => AttachmentRelationship::Supplement,
        };
        out.push(Attachment { description: Some(name.clone()), name, data, mime_type: Some(mime.into()), relationship });
    }
    Ok(out)
}

/// Ausgabeordner: `<projekt>/.out/` bzw. `.out/` neben einer Datei.
pub fn out_dir(path: &Path) -> PathBuf {
    if path.is_dir() {
        path.join(".out")
    } else {
        path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new(".")).join(".out")
    }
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
                Diagnostic::error(format!("`-o -` writes to stdout and only supports a single document – this run produced {docs}")).hint(
                    "specify an output directory with `-o DIR` or provide a single data record",
                ),
            ])
        };
    }
    let ziel = PathBuf::from(out);
    if docs != 1 || out.ends_with('/') || out.ends_with('\\') || (ziel.exists() && ziel.is_dir()) {
        if ziel.exists() && !ziel.is_dir() {
            return Err(vec![Diagnostic::error(format!(
                "{out}: is a file, expected an output directory ({docs} documents)"
            ))
            .hint("specify a directory (`-o DIR`) or render a single document")]);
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
/// `out` ist das rohe `-o` / `--out` (siehe [`out_target`]), `strict` macht
/// Warnungen zum Fehler (Exit-Code ≠ 0, für CI).
pub fn build_project(
    path: &Path,
    project: &Project,
    data: &DataSource,
    emit_typst: bool,
    format: &str,
    out: Option<&str>,
    strict: bool,
) -> Result<Vec<(PathBuf, usize)>, Vec<Diagnostic>> {
    build_project_with_security(path, project, data, emit_typst, format, out, strict, SecurityPolicy::permissive())
}

pub fn build_project_with_security(
    path: &Path,
    project: &Project,
    data: &DataSource,
    emit_typst: bool,
    format: &str,
    out: Option<&str>,
    strict: bool,
    security: SecurityPolicy,
) -> Result<Vec<(PathBuf, usize)>, Vec<Diagnostic>> {
    build_project_with_options(path, project, data, emit_typst, format, out, strict, security, &[], None, &[])
}

#[allow(clippy::too_many_arguments)]
pub fn build_project_with_options(
    path: &Path,
    project: &Project,
    data: &DataSource,
    emit_typst: bool,
    format: &str,
    out: Option<&str>,
    strict: bool,
    security: SecurityPolicy,
    pdf_standards: &[papyros::PdfStandard],
    tagged: Option<bool>,
    attachments: &[papyros::Attachment],
) -> Result<Vec<(PathBuf, usize)>, Vec<Diagnostic>> {
    let as_svg = match format.to_lowercase().as_str() {
        "pdf" => false,
        "svg" => true,
        other => {
            return Err(vec![
                Diagnostic::error(format!("unknown format `{other}`")).hint("allowed: pdf or svg"),
            ]);
        }
    };
    let runs = data.runs();
    let target = out_target(path, out, runs.len(), if as_svg { "svg" } else { "pdf" })?;
    if emit_typst && target == OutTarget::Stdout {
        return Err(vec![
            Diagnostic::error("`--emit-typst` cannot be combined with `-o -`").hint("write the PDF to a file or directory instead"),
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
    let prepared = project.prepare()?;
    let default_data = prepared.default_data();
    // Dateinamen vorab: ein statisches oder leeres `output:`-Template liefert für
    // jeden Datensatz denselben Namen – dann würde jeder Lauf den vorigen
    // überschreiben, also wird durchnumeriert.
    let roh: Vec<String> = runs.iter().map(|(d, idx)| project.output_name(d.or(default_data), *idx)).collect();
    let namen = eindeutige_namen(roh.clone());
    if namen != roh {
        term::note("`output:` yields the same file name for several records – numbering them");
    }
    let mut written = vec![];
    let mut warnings = vec![];
    let mut all_errors = vec![];
    for (i, (d, idx)) in runs.iter().enumerate() {
        let name = &namen[i];
        let opts = Options {
            data: *d,
            today: today(),
            security,
            pdf_standards: pdf_standards.to_vec(),
            tagged,
            attachments: attachments.to_vec(),
        };
        let quelle = if as_svg {
            match prepared.render_svg(&opts) {
                Ok(o) => {
                    warnings.extend(o.warnings);
                    let stem = name.strip_suffix(".pdf").unwrap_or(name);
                    if o.pages.len() == 1 {
                        let file = ziel_datei(&target, &format!("{stem}.svg"), None);
                        written.push((schreibe(file.as_deref(), o.pages[0].as_bytes())?, 1));
                    } else {
                        for (seite, svg) in o.pages.iter().enumerate() {
                            let file = ziel_datei(&target, &format!("{stem}-{}.svg", seite + 1), Some(seite));
                            written.push((schreibe(file.as_deref(), svg.as_bytes())?, 1));
                        }
                    }
                    Some(o.source)
                }
                Err(mut e) => {
                    mit_datensatz(&mut e, *idx);
                    all_errors.append(&mut e);
                    None
                }
            }
        } else {
            match prepared.render(&opts) {
                Ok(o) => {
                    warnings.extend(o.warnings);
                    let file = ziel_datei(&target, name, None);
                    written.push((schreibe(file.as_deref(), &o.pdf)?, o.pages));
                    Some(o.source)
                }
                Err(mut e) => {
                    mit_datensatz(&mut e, *idx);
                    all_errors.append(&mut e);
                    None
                }
            }
        };
        // Der Typst-Code stammt aus demselben Lauf – kein zweites Codegen.
        if emit_typst && let Some(src) = quelle {
            let file = match &target {
                // Neben einer explizit genannten Datei: `.typ` statt die Datei selbst.
                OutTarget::File(file) => Some(file.with_extension("typ")),
                other => ziel_datei(other, &typ_name(name), None),
            };
            schreibe(file.as_deref(), src.as_bytes())?;
        }
    }
    term::print_diags(&warnings);
    if !all_errors.is_empty() {
        return Err(all_errors);
    }
    if strict {
        compile_flags::strict_fail(&warnings)?;
    }
    Ok(written)
}

/// Dateinamen für alle Läufe – kollisionsfrei.
///
/// Sobald zwei Namen gleich sind (statisches `output:`-Template oder gleiche
/// Platzhalterwerte), werden alle durchnumeriert (`bericht-001.pdf`), damit kein
/// Datensatz einen anderen überschreibt.
pub fn eindeutige_namen(namen: Vec<String>) -> Vec<String> {
    let kollision = {
        let mut sortiert = namen.clone();
        sortiert.sort();
        sortiert.windows(2).any(|w| w[0] == w[1])
    };
    if namen.len() < 2 || !kollision {
        return namen;
    }
    namen.iter().enumerate().map(|(i, n)| mit_index(n, i)).collect()
}

/// `bericht.pdf` + Index → `bericht-001.pdf`.
fn mit_index(name: &str, idx: usize) -> String {
    match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => format!("{stem}-{:03}.{ext}", idx + 1),
        _ => format!("{name}-{:03}", idx + 1),
    }
}

/// `.typ`-Name zu einem PDF-Namen: nur die Endung wird getauscht.
fn typ_name(pdf_name: &str) -> String {
    match pdf_name.strip_suffix(".pdf") {
        Some(stem) => format!("{stem}.typ"),
        None => format!("{pdf_name}.typ"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let vorhanden = projekt_ordner();
        assert_eq!(out_target(projekt, Some(vorhanden.to_str().unwrap()), 1, "pdf").unwrap(), OutTarget::Dir(vorhanden));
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

    /// Datei im Temp-Ordner (ohne zusätzliche Dev-Abhängigkeit).
    fn temp(name: &str, inhalt: &str) -> String {
        let pfad = std::env::temp_dir().join(format!("papyros-cli-{}-{name}", std::process::id()));
        std::fs::write(&pfad, inhalt).expect("Testdatei schreiben");
        pfad.to_string_lossy().into_owned()
    }

    #[test]
    fn out_datei_mit_mehreren_dokumenten_ist_ein_fehler() {
        // Eine vorhandene Datei als Ziel für mehrere Dokumente: klarer Fehler statt
        // stillem Überschreiben.
        let datei = temp("out-ziel.pdf", "alt");
        let fehler = out_target(Path::new("/tmp/papyros-testprojekt"), Some(&datei), 2, "pdf")
            .expect_err("Datei als Ziel für zwei Dokumente");
        assert!(fehler[0].message.to_lowercase().contains("directory"), "message must ask for a directory: {}", fehler[0]);
    }

    // -------------------------------------------------------- Namen & --strict

    #[test]
    fn eindeutige_namen_laesst_verschiedene_namen_in_ruhe() {
        let namen = vec!["brief-001.pdf".to_string(), "brief-002.pdf".to_string()];
        assert_eq!(eindeutige_namen(namen.clone()), namen);
    }

    #[test]
    fn eindeutige_namen_numeriert_bei_kollision() {
        let namen = eindeutige_namen(vec!["bericht.pdf".to_string(), "bericht.pdf".to_string()]);
        assert_eq!(namen, vec!["bericht-001.pdf".to_string(), "bericht-002.pdf".to_string()]);
    }

    #[test]
    fn eindeutige_namen_numeriert_ein_einzelnes_dokument_nicht() {
        assert_eq!(eindeutige_namen(vec!["bericht.pdf".to_string()]), vec!["bericht.pdf".to_string()]);
    }

    #[test]
    fn typ_name_tauscht_nur_die_endung() {
        assert_eq!(typ_name("bericht.pdf"), "bericht.typ");
        assert_eq!(typ_name("bericht.pdf-2026.pdf"), "bericht.pdf-2026.typ", "`.pdf` im Namen bleibt stehen");
        assert_eq!(typ_name("bericht"), "bericht.typ");
    }
}

