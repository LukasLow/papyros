//! `papyros` – Bibliothek der Kommandozeile.
//!
//! Die Bin `papyros` ist eine dünne Hülle um diese Bausteine, damit die Logik
//! (z. B. die Live-Vorschau in [`watch`]) testbar bleibt.

pub mod templates;
pub mod watch;

use std::path::{Path, PathBuf};

use akku::cli::Matches;
use papyros::{Diagnostic, Json, Options, Project, SecurityPolicy, Severity};

pub fn print_diags(list: &[Diagnostic]) {
    for d in list {
        let prefix = match d.severity {
            Severity::Error => "\x1b[1;31merror\x1b[0m",
            Severity::Warning => "\x1b[1;33mwarning\x1b[0m",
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
    if docs != 1 || out.ends_with('/') || (ziel.exists() && ziel.is_dir()) {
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
        eprintln!(
            "\x1b[1;33mHinweis\x1b[0m: `output:` ergibt für mehrere Datensätze denselben Dateinamen – wird durchnumeriert"
        );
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
    print_diags(&warnings);
    if !all_errors.is_empty() {
        return Err(all_errors);
    }
    if strict {
        strict_fail(&warnings)?;
    }
    Ok(written)
}

/// Prüft alle Läufe eines Projekts: `prepare()` genau einmal, Fehler aller
/// Datensätze gesammelt statt Abbruch beim ersten.
///
/// Liefert `(Fehler, Warnungen)`; `errors` ist leer, wenn alles kompiliert.
pub fn check_all(project: &Project, data: &DataSource) -> (Vec<Diagnostic>, Vec<Diagnostic>) {
    check_all_with_security(project, data, SecurityPolicy::permissive())
}

pub fn check_all_with_security(project: &Project, data: &DataSource, security: SecurityPolicy) -> (Vec<Diagnostic>, Vec<Diagnostic>) {
    check_all_with_options(project, data, security, &[], None)
}

pub fn check_all_with_options(
    project: &Project,
    data: &DataSource,
    security: SecurityPolicy,
    pdf_standards: &[papyros::PdfStandard],
    tagged: Option<bool>,
) -> (Vec<Diagnostic>, Vec<Diagnostic>) {
    let prepared = match project.prepare() {
        Ok(p) => p,
        Err(e) => return (e, vec![]),
    };
    let mut errors = vec![];
    let mut warnings = vec![];
    let check_pdf_conformance = !pdf_standards.is_empty() || tagged.is_some();
    for (d, idx) in data.runs() {
        let opts = Options {
            data: d,
            today: today(),
            security,
            pdf_standards: pdf_standards.to_vec(),
            tagged,
            ..Default::default()
        };
        match prepared.compile(&opts) {
            Ok(doc) => {
                warnings.extend(doc.warnings().iter().cloned());
                if check_pdf_conformance {
                    if let Err(mut e) = doc.to_pdf() {
                        mit_datensatz(&mut e, idx);
                        errors.append(&mut e);
                    }
                }
            }
            Err(mut e) => {
                mit_datensatz(&mut e, idx);
                errors.append(&mut e);
            }
        }
    }
    (errors, warnings)
}

/// `--strict`: Warnungen beenden den Lauf mit Exit-Code ≠ 0 (für CI).
///
/// Die Warnungen bleiben Warnungen; die Zusammenfassung sagt, warum der Lauf
/// trotzdem scheitert.
pub fn strict_fail(warnings: &[Diagnostic]) -> Result<(), Vec<Diagnostic>> {
    match warnings.len() {
        0 => Ok(()),
        n => Err(vec![
            Diagnostic::error(format!("`--strict`: warnings treated as errors ({n} found)"))
                .hint("run without `--strict` to exit with status 0"),
        ]),
    }
}

/// Hängt die Datensatz-Nummer (1-basiert) an Fehler – bei JSONL ist sonst unklar, wer scheitert.
fn mit_datensatz(errors: &mut [Diagnostic], idx: Option<usize>) {
    let Some(i) = idx else { return };
    for d in errors {
        d.message = format!("record {}: {}", i + 1, d.message);
    }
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

/// Projektordner zu einer `.papyros`-Datei packen.
///
/// Gepackt werden nur Ordner: Eine einzelne `.ppr`-Datei und eine bereits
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
            Diagnostic::error(format!("{}: already packed", dir.display()))
                .hint("`papyros build` compiles a `.papyros` archive directly; run `papyros unpack` to edit it")
        } else {
            Diagnostic::error(format!("{}: is a file – `papyros pack` packs directories", dir.display()))
                .hint("pass a project directory, e.g. `my-letter.papyros/`")
        };
        return Err(vec![fehler]);
    }
    // Kanonisch auflösen: `papyros pack .` soll wie sein Ordner heißen und neben
    // ihm landen, nicht im Ordner selbst.
    let ordner = dir.canonicalize().unwrap_or_else(|_| dir.to_path_buf());
    let project = Project::open(&ordner).map_err(|e| vec![e])?;
    let zip = project.to_zip().map_err(|e| vec![e])?;
    let name = ordner.file_name().and_then(|n| n.to_str()).unwrap_or("project").to_string();
    let datei = if name.ends_with(".papyros") { format!("{name}.zip") } else { format!("{name}.papyros") };
    let target = ordner.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new(".")).join(datei);
    std::fs::write(&target, zip).map_err(|e| vec![Diagnostic::error(format!("{}: {e}", target.display()))])?;
    println!("\x1b[1;32m✓\x1b[0m {} ({} files)", target.display(), project.files().len());
    Ok(())
}

/// `.papyros`-Datei in einen Ordner entpacken – Gegenstück zu [`pack`].
///
/// Ziel ist ohne Angabe der Dateiname ohne Archiv-Endung (`brief.papyros` →
/// `brief/`), damit `pack` und `unpack` einander aufheben. Ein vorhandener, nicht
/// leerer Zielordner wird nicht überschrieben: dort liegen womöglich die
/// Originaldateien.
pub fn unpack(datei: &Path, ziel: Option<&Path>) -> Result<(), Vec<Diagnostic>> {
    let meta = std::fs::metadata(datei).map_err(|e| vec![Diagnostic::error(format!("{}: {e}", datei.display()))])?;
    if meta.is_dir() {
        return Err(vec![
            Diagnostic::error(format!("{}: is a directory – `papyros unpack` extracts a `.papyros` archive", datei.display()))
                .hint("use `papyros pack` to pack a directory into a `.papyros` archive"),
        ]);
    }
    let bytes = std::fs::read(datei).map_err(|e| vec![Diagnostic::error(format!("{}: {e}", datei.display()))])?;
    let project = Project::from_zip(&bytes).map_err(|e| vec![e])?;
    let ziel = ziel.map(Path::to_path_buf).unwrap_or_else(|| unpack_ziel(datei));
    if std::fs::read_dir(&ziel).is_ok_and(|e| e.flatten().next().is_some()) {
        return Err(vec![
            Diagnostic::error(format!("{}: destination directory is not empty", ziel.display()))
                .hint("specify a new directory or empty it first"),
        ]);
    }
    for (pfad, inhalt) in project.files() {
        let datei = ziel.join(pfad);
        if let Some(parent) = datei.parent() {
            std::fs::create_dir_all(parent).map_err(|e| vec![Diagnostic::error(format!("{}: {e}", parent.display()))])?;
        }
        std::fs::write(&datei, inhalt).map_err(|e| vec![Diagnostic::error(format!("{}: {e}", datei.display()))])?;
    }
    println!("\x1b[1;32m✓\x1b[0m {} ({} files)", ziel.display(), project.files().len());
    Ok(())
}

/// Zielordner für [`unpack`]: Dateiname ohne `.zip`/`.papyros`, daneben.
pub fn unpack_ziel(datei: &Path) -> PathBuf {
    let name = datei.file_name().and_then(|n| n.to_str()).unwrap_or("project");
    let name = name.strip_suffix(".zip").unwrap_or(name);
    let name = name.strip_suffix(".papyros").unwrap_or(name);
    let name = if name.trim_matches('.').is_empty() { "project" } else { name };
    datei.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new(".")).join(name)
}


/// Format a `.ppr` file or all `.ppr` files in a project directory.
/// When `check` is true, reports unformatted files without modifying them.
pub fn format_path(path: &Path, check: bool) -> Result<(usize, usize), Vec<Diagnostic>> {
    let meta = std::fs::metadata(path).map_err(|e| vec![Diagnostic::error(format!("{}: {e}", path.display()))])?;
    let mut files = Vec::new();
    if meta.is_file() {
        files.push(path.to_path_buf());
    } else {
        let walker = akku::fs::WalkBuilder::new(path)
            .include_hidden(false)
            .skip_errors(true)
            .sort_by_name(true);
        for entry in walker.build().flatten() {
            if entry.is_file()
                && entry.path.extension().and_then(|e| e.to_str()) == Some("ppr")
                && !entry.path.components().any(|c| matches!(c.as_os_str().to_str(), Some(".out" | "target" | "node_modules")))
            {
                files.push(entry.path);
            }
        }
    }
    let mut changed = 0usize;
    let mut needs_fmt = Vec::new();
    for file in &files {
        let src = std::fs::read_to_string(file).map_err(|e| vec![Diagnostic::error(format!("{}: {e}", file.display()))])?;
        let formatted = papyros::fmt::format_source(&src);
        if formatted != src {
            changed += 1;
            if check {
                needs_fmt.push(Diagnostic::error(format!("{}: not formatted", file.display())));
            } else {
                std::fs::write(file, formatted).map_err(|e| vec![Diagnostic::error(format!("{}: {e}", file.display()))])?;
            }
        }
    }
    if check && !needs_fmt.is_empty() {
        return Err(needs_fmt);
    }
    Ok((files.len(), changed))
}

/// Embedded AI agent skill (`skills/papyros/SKILL.md`).
pub const SKILL_MD: &str = include_str!("../../../skills/papyros/SKILL.md");

/// Print the embedded Papyros `SKILL.md` to stdout.
pub fn print_skill() {
    print!("{SKILL_MD}");
}

/// Install the embedded `SKILL.md` into `<target_dir>/papyros/SKILL.md`.
pub fn install_skill(target_dir: &Path) -> Result<PathBuf, Vec<Diagnostic>> {
    let dest_dir = target_dir.join("papyros");
    std::fs::create_dir_all(&dest_dir)
        .map_err(|e| vec![Diagnostic::error(format!("{}: {e}", dest_dir.display()))])?;
    let dest = dest_dir.join("SKILL.md");
    std::fs::write(&dest, SKILL_MD)
        .map_err(|e| vec![Diagnostic::error(format!("{}: {e}", dest.display()))])?;
    Ok(dest)
}

/// List standard library components and their props.
pub fn print_std() {
    println!("Standard library – import via `use:` just like local files (case-insensitive)\n");
    let mut current = "";
    for (path, src) in papyros::stdlib::FILES {
        let mut parts = path.split('/');
        let _ = parts.next();
        let group = parts.next().unwrap_or("");
        if group != current {
            current = group;
            let label = match group {
                "paper" => "std/paper/   – Paper sizes, multi-up sheets & folded brochures",
                "norm" => "std/norm/    – Standards & document layouts",
                "comp" => "std/comp/    – Reusable components",
                "qr" => "std/qr/      – Styled QR codes & structured payloads (GiroCode, Wi-Fi, vCard, …)",
                "barcode" => "std/barcode/ – 1D barcodes (EAN-13, EAN-8, Code 128, Code 39, ITF, ISBN, ISSN)",
                "matrix" => "std/matrix/  – 2D matrix codes (DataMatrix, GS1-DataMatrix, Aztec, PDF417)",
                other => other,
            };
            println!("\n{label}");
        }
        let short = path.strip_suffix(".ppr").unwrap_or(path);
        let tag = papyros::compiler::component_name(path);
        let props = papyros::compiler::parse_ppr(path, src)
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
        assert!(fehler[0].message.to_lowercase().contains("directory"), "message must ask for a directory: {}", fehler[0]);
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

    #[test]
    fn strict_ohne_warnungen_ist_ok() {
        assert!(strict_fail(&[]).is_ok(), "ohne Warnungen bleibt --strict grün");
    }

    #[test]
    fn strict_macht_aus_warnungen_einen_fehler() {
        let fehler = strict_fail(&[Diagnostic::warning("nur eine Warnung")]).expect_err("--strict muss scheitern");
        assert!(fehler[0].is_error(), "harter Fehler für den Exit-Code");
        assert!(fehler[0].message.contains("--strict"), "erklärt den Exit-Code: {}", fehler[0]);
    }

    // ------------------------------------------------------------------ unpack

    #[test]
    fn unpack_ziel_kommt_ohne_archiv_endung() {
        assert_eq!(unpack_ziel(Path::new("/tmp/brief.papyros")), PathBuf::from("/tmp/brief"));
        assert_eq!(unpack_ziel(Path::new("/tmp/brief.papyros.zip")), PathBuf::from("/tmp/brief"));
        // Ohne Ordner im Pfad landet es neben der Datei (wie `pack`, mit `./`).
        assert_eq!(unpack_ziel(Path::new("brief.zip")), PathBuf::from("./brief"), "neben der Datei, ohne Archiv-Endung");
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
