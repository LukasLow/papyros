//! # papyros
//!
//! Dokumente wie Svelte-Komponenten bauen: Markdown + Komponenten + CSS.
//! Daten rein, PDF raus – als Rust-Funktion, CLI oder WASM.
//!
//! ```no_run
//! let pdf = papyros::render("# Hallo\n\nWelt", None).unwrap();
//! assert!(pdf.starts_with(b"%PDF"));
//! ```
//!
//! Der Kern greift nie selbst auf das Dateisystem oder das Netz zu: Dateien
//! kommen als Map `Pfad → Bytes` herein.

pub mod ast;
pub(crate) mod codes;
pub mod codegen;
pub mod compiler;
pub mod css;
pub mod diag;
pub mod expr;
mod facturx;
pub mod fmt;
pub mod front;
pub mod markdown;
pub mod parse;
pub mod schema;
pub mod security;
pub mod stdlib;
pub mod value;
mod world;

use std::collections::BTreeMap;
use std::sync::OnceLock;

pub use akku::json::{Object as JsonObject, Value as Json};
pub use diag::{Diagnostic, Severity};
pub use security::{SecurityPolicy, TypstPolicy};
pub use world::{FontCatalog, FontInfo, font_infos};
use typst::WorldExt;
use typst::foundations::{Bytes, NativeElement};
use typst::introspection::Introspector;
use typst_layout::PagedDocument;

/// Ein papyros-Projekt: alle Dateien im Speicher.
#[derive(Clone)]
pub struct Project {
    files: BTreeMap<String, Vec<u8>>,
    entry: String,
    name: String,
    /// Hinweise beim Laden (z. B. übersprungene Nachbardateien), erscheinen als Warnungen.
    load_warnings: Vec<Diagnostic>,
}

/// Compilation options (input data, date, and security/resource policy).
#[derive(Default, Clone)]
pub struct Options<'a> {
    /// Input data for `+document.ppr` props. `None` = sample data from `data:` in frontmatter.
    pub data: Option<&'a Json>,
    /// Date for `today` `(year, month, day)`.
    pub today: Option<(i32, u8, u8)>,
    /// Security policy and resource limits (defaults to [`SecurityPolicy::permissive()`]).
    pub security: SecurityPolicy,
    /// PDF conformance standards (e.g. `PdfStandard::A2b`, `PdfStandard::A3b`, `PdfStandard::Ua1`).
    /// When empty, inherits `pdf-standard:` from document frontmatter (or defaults to PDF 1.7).
    pub pdf_standards: Vec<PdfStandard>,
    /// Explicitly enable or disable Tagged PDF (accessibility tree).
    /// When `None`, inherits `tagged:` from frontmatter (default: `true`).
    pub tagged: Option<bool>,
    /// Additional files to embed into the output PDF (PDF/A-3 associated files / attachments).
    pub attachments: Vec<Attachment>,
}

/// Relationship of an attached PDF file to the document (PDF/A-3 `AFRelationship`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AttachmentRelationship {
    Source,
    Data,
    Alternative,
    #[default]
    Supplement,
    Unspecified,
}

impl AttachmentRelationship {
    pub fn as_typst_str(self) -> Option<&'static str> {
        match self {
            Self::Source => Some("source"),
            Self::Data => Some("data"),
            Self::Alternative => Some("alternative"),
            Self::Supplement => Some("supplement"),
            Self::Unspecified => None,
        }
    }
}

/// A file attached to the generated PDF (via `Options::with_attachment`).
#[derive(Debug, Clone)]
pub struct Attachment {
    pub name: String,
    pub data: Vec<u8>,
    pub mime_type: Option<String>,
    pub relationship: AttachmentRelationship,
    pub description: Option<String>,
}

/// Generate a standalone UN/CEFACT CII XML string (ZUGFeRD 2.3 / Factur-X 1.07 / XRechnung 3.0)
/// from an invoice JSON object (matching the `din5008-invoice` schema).
pub fn zugferd_xml(invoice: &Json) -> Result<String, String> {
    let obj = invoice
        .as_object()
        .ok_or_else(|| "ZUGFeRD invoice input must be a JSON object".to_string())?;
    codes::zugferd::render_xml_from_json(obj)
}

/// Current date (UTC) from the system clock; `None` where no clock exists (WebAssembly).
pub fn today_utc() -> Option<(i32, u8, u8)> {
    #[cfg(target_arch = "wasm32")]
    {
        None
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?.as_secs() as i64;
        // Howard Hinnant's civil_from_days.
        let z = secs.div_euclid(86_400) + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z - era * 146_097;
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let d = (doy - (153 * mp + 2) / 5 + 1) as u8;
        let m = if mp < 10 { mp + 3 } else { mp - 9 } as u8;
        let y = (yoe + era * 400 + i64::from(m <= 2)) as i32;
        Some((y, m, d))
    }
}

/// Render a standalone code as SVG with the same generators the `std/qr`, `std/barcode` and
/// `std/matrix` components use. `kind` is `qr`, `barcode` or `matrix`; `params` is the JSON
/// object those components pass (`value`, `format`, `ecc`, `color`, …).
pub fn code_svg(kind: &str, params: &Json) -> Result<String, String> {
    let obj = params.as_object().ok_or_else(|| "code parameters must be a JSON object".to_string())?;
    codes::render_code_from_json(kind, obj)
}

/// Supported PDF versions, archival (PDF/A), and accessibility (PDF/UA) standards.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PdfStandard {
    V1_4,
    V1_5,
    V1_6,
    V1_7,
    V2_0,
    A1b,
    A1a,
    A2b,
    A2u,
    A2a,
    A3b,
    A3u,
    A3a,
    A4,
    A4f,
    A4e,
    Ua1,
}

impl PdfStandard {
    /// Parse a PDF standard string (case-insensitive), e.g. `"a-2b"`, `"PDF/A-3b"`, `"ua-1"`, `"1.7"`.
    pub fn parse(raw: &str) -> Result<Self, String> {
        let norm = raw
            .trim()
            .to_ascii_lowercase()
            .replace("pdf/", "")
            .replace("pdf", "")
            .replace(['_', ' '], "-");
        let norm = norm.trim_start_matches('-');
        match norm {
            "1.4" | "v1.4" => Ok(Self::V1_4),
            "1.5" | "v1.5" => Ok(Self::V1_5),
            "1.6" | "v1.6" => Ok(Self::V1_6),
            "1.7" | "v1.7" => Ok(Self::V1_7),
            "2.0" | "v2.0" => Ok(Self::V2_0),
            "a-1b" | "a1b" => Ok(Self::A1b),
            "a-1a" | "a1a" => Ok(Self::A1a),
            "a-2b" | "a2b" => Ok(Self::A2b),
            "a-2u" | "a2u" => Ok(Self::A2u),
            "a-2a" | "a2a" => Ok(Self::A2a),
            "a-3b" | "a3b" => Ok(Self::A3b),
            "a-3u" | "a3u" => Ok(Self::A3u),
            "a-3a" | "a3a" => Ok(Self::A3a),
            "a-4" | "a4" => Ok(Self::A4),
            "a-4f" | "a4f" => Ok(Self::A4f),
            "a-4e" | "a4e" => Ok(Self::A4e),
            "ua-1" | "ua1" => Ok(Self::Ua1),
            _ => Err(format!(
                "unknown PDF standard `{raw}` (expected e.g. `1.7`, `a-2b`, `a-3b`, `a-3u`, `a-4`, `ua-1`)"
            )),
        }
    }

    pub fn is_pdf_a(self) -> bool {
        matches!(
            self,
            Self::A1b | Self::A1a | Self::A2b | Self::A2u | Self::A2a | Self::A3b | Self::A3u | Self::A3a | Self::A4 | Self::A4f | Self::A4e
        )
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::V1_4 => "1.4",
            Self::V1_5 => "1.5",
            Self::V1_6 => "1.6",
            Self::V1_7 => "1.7",
            Self::V2_0 => "2.0",
            Self::A1b => "a-1b",
            Self::A1a => "a-1a",
            Self::A2b => "a-2b",
            Self::A2u => "a-2u",
            Self::A2a => "a-2a",
            Self::A3b => "a-3b",
            Self::A3u => "a-3u",
            Self::A3a => "a-3a",
            Self::A4 => "a-4",
            Self::A4f => "a-4f",
            Self::A4e => "a-4e",
            Self::Ua1 => "ua-1",
        }
    }

    fn to_typst(self) -> typst_pdf::PdfStandard {
        match self {
            Self::V1_4 => typst_pdf::PdfStandard::V_1_4,
            Self::V1_5 => typst_pdf::PdfStandard::V_1_5,
            Self::V1_6 => typst_pdf::PdfStandard::V_1_6,
            Self::V1_7 => typst_pdf::PdfStandard::V_1_7,
            Self::V2_0 => typst_pdf::PdfStandard::V_2_0,
            Self::A1b => typst_pdf::PdfStandard::A_1b,
            Self::A1a => typst_pdf::PdfStandard::A_1a,
            Self::A2b => typst_pdf::PdfStandard::A_2b,
            Self::A2u => typst_pdf::PdfStandard::A_2u,
            Self::A2a => typst_pdf::PdfStandard::A_2a,
            Self::A3b => typst_pdf::PdfStandard::A_3b,
            Self::A3u => typst_pdf::PdfStandard::A_3u,
            Self::A3a => typst_pdf::PdfStandard::A_3a,
            Self::A4 => typst_pdf::PdfStandard::A_4,
            Self::A4f => typst_pdf::PdfStandard::A_4f,
            Self::A4e => typst_pdf::PdfStandard::A_4e,
            Self::Ua1 => typst_pdf::PdfStandard::Ua_1,
        }
    }
}

impl std::fmt::Display for PdfStandard {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl<'a> Options<'a> {
    /// Permissive default options.
    pub fn new() -> Self {
        Self::default()
    }

    /// Easy safe-mode preset with sensible multi-tenant defaults ([`SecurityPolicy::sandbox()`]):
    /// blocks user `<typst>` blocks (built-in `std/` remains usable), blocks `#...` code in math,
    /// blocks `std.read` of `.ppr`/`.json` files, caps pages at 100 and loops at 10,000 iterations.
    pub fn safe() -> Self {
        Self { security: SecurityPolicy::sandbox(), ..Self::default() }
    }

    /// Alias for [`Options::safe()`].
    pub fn sandbox() -> Self {
        Self::safe()
    }

    /// Strict preset ([`SecurityPolicy::strict()`]): same as `safe()`, also disables `<typst>` inside `std/`.
    pub fn strict() -> Self {
        Self { security: SecurityPolicy::strict(), ..Self::default() }
    }

    pub fn with_data(mut self, data: &'a Json) -> Self {
        self.data = Some(data);
        self
    }

    pub fn with_today(mut self, today: (i32, u8, u8)) -> Self {
        self.today = Some(today);
        self
    }

    pub fn with_security(mut self, security: SecurityPolicy) -> Self {
        self.security = security;
        self
    }

    pub fn with_safe_mode(mut self) -> Self {
        self.security = SecurityPolicy::sandbox();
        self
    }

    pub fn with_max_pages(mut self, max_pages: usize) -> Self {
        self.security.max_pages = Some(max_pages);
        self
    }

    pub fn with_pdf_standard(mut self, standard: PdfStandard) -> Self {
        self.pdf_standards.push(standard);
        self
    }

    pub fn with_pdf_standards(mut self, standards: impl IntoIterator<Item = PdfStandard>) -> Self {
        self.pdf_standards.extend(standards);
        self
    }

    pub fn with_tagged(mut self, tagged: bool) -> Self {
        self.tagged = Some(tagged);
        self
    }

    pub fn with_attachment(mut self, attachment: Attachment) -> Self {
        self.attachments.push(attachment);
        self
    }
}

/// Ergebnis einer erfolgreichen Kompilierung.
pub struct Output {
    pub pdf: Vec<u8>,
    pub pages: usize,
    pub warnings: Vec<Diagnostic>,
    /// Erzeugter Typst-Code – für `--emit-typst`, ohne ein zweites Codegen.
    pub source: String,
}

/// Ergebnis einer SVG-Kompilierung (ein SVG-String pro Seite).
pub struct SvgOutput {
    pub pages: Vec<String>,
    pub warnings: Vec<Diagnostic>,
    /// Erzeugter Typst-Code – für `--emit-typst`, ohne ein zweites Codegen.
    pub source: String,
}

/// Ein fertig kompiliertes Dokument: **ein** Typst-Lauf, aus dem sich PDF,
/// SVG-Seiten, Text, Seitenzahl und Warnungen ableiten lassen.
///
/// Wer mehrere Ausgabeformen braucht (Live-Vorschau, PDF plus Textprüfung),
/// kompiliert damit nur einmal statt je Ziel erneut.
pub struct CompiledDocument {
    document: PagedDocument,
    warnings: Vec<Diagnostic>,
    /// Erzeugter Typst-Code – für `--emit-typst`, ohne ein zweites Codegen.
    source: String,
    pdf_standards: Vec<PdfStandard>,
    tagged: bool,
    today: Option<(i32, u8, u8)>,
    /// Embedded ZUGFeRD / Factur-X / XRechnung invoice (gets Factur-X XMP metadata in PDF/A).
    einvoice: Option<facturx::EInvoice>,
}

impl CompiledDocument {
    /// Seitenzahl des kompilierten Dokuments.
    pub fn pages(&self) -> usize {
        self.document.pages().len()
    }

    /// Warnungen aus Quelltext und Typst-Lauf (jede genau einmal).
    pub fn warnings(&self) -> &[Diagnostic] {
        &self.warnings
    }

    /// Erzeugter Typst-Code dieses Laufs.
    pub fn source(&self) -> &str {
        &self.source
    }

    /// PDF-Bytes aus dem bereits kompilierten Dokument (mit den konfigurierten PDF-Standards & Tagged-Einstellung).
    pub fn to_pdf(&self) -> Result<Vec<u8>, Vec<Diagnostic>> {
        self.to_pdf_with(&self.pdf_standards, self.tagged)
    }

    /// PDF-Bytes mit expliziten PDF-Standards und Tagged-PDF-Einstellung erzeugen.
    pub fn to_pdf_with(&self, standards: &[PdfStandard], tagged: bool) -> Result<Vec<u8>, Vec<Diagnostic>> {
        let std_list: Vec<typst_pdf::PdfStandard> = standards.iter().map(|s| s.to_typst()).collect();
        let pdf_standards = if std_list.is_empty() {
            typst_pdf::PdfStandards::default()
        } else {
            typst_pdf::PdfStandards::new(&std_list).map_err(|e| {
                let mut d = Diagnostic::error(e.message().to_string());
                for h in e.hints() {
                    d = d.hint(h.to_string());
                }
                vec![d]
            })?
        };
        let has_attach = !self
            .document
            .introspector()
            .query(&typst::pdf::AttachElem::ELEM.select())
            .is_empty();
        let is_pdf_a = standards.iter().any(|s| s.is_pdf_a());
        // PDF/A attachments need a modification date: without an explicit `today` use the
        // real current date (UTC) instead of a fixed placeholder.
        let effective_ymd = self.today.or_else(|| if has_attach && is_pdf_a { today_utc() } else { None });
        if has_attach && is_pdf_a && effective_ymd.is_none() {
            return Err(vec![
                Diagnostic::error("PDF/A attachments need a creation date, but no current date is available")
                    .hint("pass the date explicitly (`Options::with_today`, or `setToday` in WebAssembly)"),
            ]);
        }
        let timestamp = effective_ymd
            .and_then(|(y, m, d)| typst::foundations::Datetime::from_ymd_hms(y, m, d, 0, 0, 0))
            .map(typst_pdf::Timestamp::new_utc);
        let pdf_opts = typst_pdf::PdfOptions {
            standards: pdf_standards,
            tagged,
            timestamp,
            ..typst_pdf::PdfOptions::default()
        };
        let pdf = typst_pdf::pdf(&self.document, &pdf_opts).map_err(|errors| {
            errors
                .iter()
                .map(|e| {
                    let mut d = Diagnostic::error(e.message.to_string());
                    for h in &e.hints {
                        d = d.hint(h.v.to_string());
                    }
                    d
                })
                .collect::<Vec<_>>()
        })?;
        match &self.einvoice {
            Some(inv) if is_pdf_a => facturx::add_facturx_xmp(&pdf, inv).map_err(|e| {
                vec![Diagnostic::error(format!("could not add Factur-X XMP metadata: {e}"))]
            }),
            _ => Ok(pdf),
        }
    }

    /// Ein SVG pro Seite.
    pub fn to_svg(&self) -> Vec<String> {
        let svg_opts = typst_svg::SvgOptions::default();
        self.document.pages().iter().map(|p| typst_svg::svg(p, &svg_opts)).collect()
    }

    /// Gerenderter Text je Seite (z. B. für Inhaltstests).
    pub fn extract_text(&self) -> Vec<String> {
        self.document.pages().iter().map(|p| frame_text(&p.frame)).collect()
    }
}

pub const ENTRY: &str = "+document.ppr";
const MAX_FILE: u64 = 200 * 1024 * 1024;
/// Gesamtgröße aller entpackten Dateien (Zip-Bomben-Schutz).
const MAX_TOTAL: u64 = 256 * 1024 * 1024;
/// Für einzelne `.ppr`-Dateien: so tief wird der Nachbarordner höchstens gelesen.
#[cfg(not(target_arch = "wasm32"))]
const MAX_DIR_DEPTH: usize = 3;

/// Kurzform: eine `.ppr`-Quelle (und optional JSON-Daten) → PDF.
pub fn render(source: &str, data_json: Option<&str>) -> Result<Vec<u8>, Vec<Diagnostic>> {
    let project = Project::from_source(source);
    let data = data_json.map(parse_json).transpose().map_err(|e| vec![e])?;
    project.render(&Options { data: data.as_ref(), today: None, ..Default::default() }).map(|o| o.pdf)
}

pub fn parse_json(text: &str) -> Result<Json, Diagnostic> {
    akku::json::parse(text).map_err(|e| Diagnostic::error(format!("invalid JSON: {e}")))
}

/// Normalisiert Projektpfade: `/`-getrennt, ohne führendes `/` oder `./`.
fn norm_path(p: &str) -> String {
    compiler::join("/", &p.replace('\\', "/"))
}

/// macOS-Zip-Gelumpe: `__MACOSX/`-Ordner, `._*`-AppleDouble und `.DS_Store`.
fn is_macos_noise(path: &str) -> bool {
    path.split('/').any(|s| s == "__MACOSX" || s.starts_with("._") || s == ".DS_Store")
}

impl Project {
    /// Ein Projekt aus einer einzelnen Quelle.
    pub fn from_source(source: &str) -> Self {
        let mut files = BTreeMap::new();
        files.insert(ENTRY.to_string(), source.as_bytes().to_vec());
        Self { files, entry: ENTRY.into(), name: "document".into(), load_warnings: vec![] }
    }

    /// Ein Projekt aus einer Map `Pfad → Inhalt`. Einstieg: `+document.ppr`
    /// oder die einzige `.ppr`-Datei im Wurzelverzeichnis.
    pub fn from_files(files: impl IntoIterator<Item = (String, Vec<u8>)>) -> Result<Self, Diagnostic> {
        let files: BTreeMap<String, Vec<u8>> = files.into_iter().map(|(k, v)| (norm_path(&k), v)).collect();
        let entry = find_entry(&files)?;
        Ok(Self { files, entry, name: "document".into(), load_warnings: vec![] })
    }

    /// Gepacktes Projekt (`.papyros`-Datei = Zip).
    pub fn from_zip(bytes: &[u8]) -> Result<Self, Diagnostic> {
        use akku::archive::zip::ZipReader;
        let mut reader =
            ZipReader::new(std::io::Cursor::new(bytes)).map_err(|e| Diagnostic::error(format!("not a valid .papyros archive: {e}")))?;
        // macOS-Gelumpe (`__MACOSX/`, `._*` AppleDouble, `.DS_Store`) raus – sonst
        // verdrängen Ressourcen-Gabeln die echten Dateien.
        let entries: Vec<_> =
            reader.entries().iter().filter(|e| !e.is_dir() && !is_macos_noise(&norm_path(e.name()))).cloned().collect();
        let mut files = BTreeMap::new();
        let mut total = 0u64;
        for e in entries {
            let data = reader.read_entry(&e, MAX_FILE).map_err(|err| Diagnostic::error(format!("{}: {err}", e.name())))?;
            total += data.len() as u64;
            if total > MAX_TOTAL {
                return Err(Diagnostic::error(format!(
                    "unpacked archive exceeds {} MiB limit",
                    MAX_TOTAL / (1024 * 1024)
                ))
                .hint("remove large files from the `.papyros` archive (e.g. downscale images first)"));
            }
            files.insert(norm_path(e.name()), data);
        }
        // Gepackter Ordner `name.papyros/…` → Präfix entfernen. Bei mehreren
        // Einstiegen (z. B. `projekt/` und `__MACOSX/projekt/`) gewinnt der kürzeste.
        let kandidaten = |files: &BTreeMap<String, Vec<u8>>| -> Option<String> {
            if compiler::find_path(files.keys(), ENTRY).is_some() {
                return None;
            }
            files
                .keys()
                .filter_map(|k| k.strip_suffix(ENTRY).filter(|p| p.ends_with('/')).map(str::to_string))
                .min_by_key(|p| (p.matches('/').count(), p.len(), p.clone()))
        };
        if let Some(prefix) = kandidaten(&files) {
            files = files.into_iter().filter_map(|(k, v)| k.strip_prefix(&prefix).map(|s| (s.to_string(), v))).collect();
        } else if compiler::find_path(files.keys(), ENTRY).is_none() {
            // Einzelne Dateien ohne gemeinsamen Ordner: Unterordner weglassen, damit
            // der Einstieg im Wurzelverzeichnis gefunden wird.
            files.retain(|k, _| !k.contains('/'));
        }
        let entry = find_entry(&files)?;
        Ok(Self { files, entry, name: "document".into(), load_warnings: vec![] })
    }

    /// Projekt von der Platte laden: Ordner, `.papyros`-Datei oder einzelne `.ppr`.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn open(path: &std::path::Path) -> Result<Self, Diagnostic> {
        let name = project_name(path);
        let meta = std::fs::metadata(path).map_err(|e| Diagnostic::error(format!("{}: {e}", path.display())))?;
        let mut project = if meta.is_dir() {
            let files = read_dir_files(path)?;
            if files.is_empty() {
                return Err(Diagnostic::error(format!("{}: directory is empty", path.display())));
            }
            Self::from_files(files)?
        } else if path.extension().is_some_and(|e| e == "papyros" || e == "zip") {
            let bytes = std::fs::read(path).map_err(|e| Diagnostic::error(format!("{}: {e}", path.display())))?;
            Self::from_zip(&bytes)?
        } else {
            let text = std::fs::read(path).map_err(|e| Diagnostic::error(format!("{}: {e}", path.display())))?;
            let file_name = path.file_name().and_then(|n| n.to_str()).unwrap_or(ENTRY).to_string();
            let dir = path.parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or(std::path::Path::new("."));
            let (mut files, load_warnings) = read_dir_files_limited(dir, &file_name);
            // Nur die anderen Wurzel-`.ppr` weglassen: Komponenten in Unterordnern
            // (`comp/karte.ppr`) sollen erreichbar bleiben.
            files.retain(|(k, _)| !(k.ends_with(".ppr") && !k.contains('/')) || k == &file_name);
            files.push((file_name.clone(), text));
            let files: BTreeMap<String, Vec<u8>> = files.into_iter().map(|(k, v)| (norm_path(&k), v)).collect();
            Self { files, entry: file_name, name: name.clone(), load_warnings }
        };
        project.name = name;
        Ok(project)
    }

    pub fn files(&self) -> &BTreeMap<String, Vec<u8>> {
        &self.files
    }

    pub fn entry(&self) -> &str {
        &self.entry
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn set_name(&mut self, name: impl Into<String>) {
        self.name = name.into();
    }

    /// Projekt als eine `.papyros`-Datei (Zip).
    pub fn to_zip(&self) -> Result<Vec<u8>, Diagnostic> {
        use akku::archive::deflate::CompressionLevel;
        use akku::archive::zip::ZipWriter;
        let mut w = ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for (path, data) in &self.files {
            w.add_file(path, data, CompressionLevel::default()).map_err(|e| Diagnostic::error(format!("{path}: {e}")))?;
        }
        Ok(w.finish().map_err(|e| Diagnostic::error(e.to_string()))?.into_inner())
    }

    /// Parsed frontmatter of the entry document (`Front::default()` if absent).
    pub fn front(&self) -> Result<front::Front, Vec<Diagnostic>> {
        let Some(bytes) = self.files.get(&self.entry) else {
            return Err(vec![Diagnostic::error(format!("entry file `{}` not found", self.entry))]);
        };
        let text = std::str::from_utf8(bytes)
            .map_err(|_| vec![Diagnostic::error(format!("{}: not valid UTF-8", self.entry)).in_file(&self.entry)])?;
        match front::split(text) {
            front::Head::Absent => Ok(front::Front::default()),
            front::Head::Unclosed => Err(vec![Diagnostic::error("frontmatter opened with `---` is never closed").at(&self.entry, 1)]),
            front::Head::Present { yaml, line, .. } => front::parse(yaml, line, &self.entry),
        }
    }

    /// Declared `props:` of the entry document.
    pub fn props(&self) -> Result<Vec<front::Prop>, Vec<Diagnostic>> {
        Ok(self.front()?.props)
    }

    /// Structured JSON metadata for all declared `props:` of the entry document.
    pub fn props_json(&self) -> Result<Json, Vec<Diagnostic>> {
        Ok(schema::props_to_json(&self.props()?))
    }

    /// JSON Schema (Draft 2020-12) describing the expected data object for this project.
    pub fn props_json_schema(&self) -> Result<Json, Vec<Diagnostic>> {
        let f = self.front()?;
        let title = f.title.as_deref().or(Some(self.name.as_str()));
        Ok(schema::props_to_json_schema(&f.props, title, f.description.as_deref()))
    }

    /// Beispieldaten aus `data:` im Kopf von `+document.ppr`.
    pub fn default_data(&self) -> Result<Option<Json>, Diagnostic> {
        let Some(text) = self.files.get(&self.entry).and_then(|b| std::str::from_utf8(b).ok()) else { return Ok(None) };
        let front::Head::Present { yaml, line, .. } = front::split(text) else { return Ok(None) };
        let Ok(f) = front::parse(yaml, line, &self.entry) else { return Ok(None) };
        let Some(path) = f.data else { return Ok(None) };
        let full = compiler::join(&compiler::dir_of(&self.entry), &path);
        // Auch hier gilt: Groß-/Kleinschreibung ist egal (wie bei allen Dateipfaden).
        let real = compiler::find_path(self.files.keys(), &full)
            .ok_or_else(|| Diagnostic::error(format!("default data file `{full}` (from `data:`) not found")).in_file(&self.entry))?;
        let bytes = &self.files[real];
        let text = std::str::from_utf8(bytes).map_err(|_| Diagnostic::error(format!("{full}: not valid UTF-8")))?;
        parse_json(text).map(Some).map_err(|d| d.in_file(&full))
    }

    /// Projekt einmalig parsen und Fonts cachen – ideal für Serienbriefe (JSONL).
    ///
    /// Beispieldaten aus `data:` werden erst beim ersten Zugriff gelesen: ein
    /// fehlendes/defektes `data:` stört nur, wenn wirklich keine Daten übergeben
    /// werden (z. B. `--data echtdaten.json` ohne mitgelieferte `beispiel.json`).
    pub fn prepare(&self) -> Result<Prepared<'_>, Vec<Diagnostic>> {
        self.prepare_inner(None)
    }

    /// Parse project once and cache fonts with an explicit [`FontCatalog`] (eager or lazy loaders).
    pub fn prepare_with_fonts(&self, catalog: &FontCatalog) -> Result<Prepared<'_>, Vec<Diagnostic>> {
        self.prepare_inner(Some(catalog))
    }

    fn prepare_inner(&self, catalog: Option<&FontCatalog>) -> Result<Prepared<'_>, Vec<Diagnostic>> {
        let unit = compiler::load(&self.files, &self.entry)?;
        let files: BTreeMap<String, Bytes> = self.files.iter().map(|(k, v)| (k.clone(), Bytes::new(v.clone()))).collect();
        let fonts = world::FontCache::with_catalog(&files, &unit.fonts, catalog);
        Ok(Prepared { project: ProjectRef::Borrowed(self), unit, files, default_data: OnceLock::new(), fonts })
    }

    /// Owned variant of [`Project::prepare`] (`Prepared<'static>`), suitable for FFI/WASM handles.
    pub fn into_prepared(self) -> Result<Prepared<'static>, Vec<Diagnostic>> {
        self.into_prepared_inner(None)
    }

    /// Owned variant of [`Project::prepare_with_fonts`] (`Prepared<'static>`).
    pub fn into_prepared_with_fonts(self, catalog: &FontCatalog) -> Result<Prepared<'static>, Vec<Diagnostic>> {
        self.into_prepared_inner(Some(catalog))
    }

    fn into_prepared_inner(self, catalog: Option<&FontCatalog>) -> Result<Prepared<'static>, Vec<Diagnostic>> {
        let unit = compiler::load(&self.files, &self.entry)?;
        let files: BTreeMap<String, Bytes> = self.files.iter().map(|(k, v)| (k.clone(), Bytes::new(v.clone()))).collect();
        let fonts = world::FontCache::with_catalog(&files, &unit.fonts, catalog);
        Ok(Prepared { project: ProjectRef::Owned(self), unit, files, default_data: OnceLock::new(), fonts })
    }

    /// Erzeugten Typst-Code liefern (zum Debuggen).
    pub fn typst_source(&self, opts: &Options) -> Result<String, Vec<Diagnostic>> {
        self.prepare()?.typst_source(opts)
    }

    /// Prüfen und kompilieren, ohne PDF zu erzeugen.
    pub fn check(&self, opts: &Options) -> Result<Vec<Diagnostic>, Vec<Diagnostic>> {
        self.prepare()?.check(opts)
    }

    /// Einmal kompilieren → [`CompiledDocument`] (PDF, SVG, Text aus einem Lauf).
    pub fn compile(&self, opts: &Options) -> Result<CompiledDocument, Vec<Diagnostic>> {
        self.prepare()?.compile(opts)
    }

    /// Kompilieren → PDF.
    pub fn render(&self, opts: &Options) -> Result<Output, Vec<Diagnostic>> {
        self.prepare()?.render(opts)
    }

    /// Kompilieren → SVG (ein SVG pro Seite).
    pub fn render_svg(&self, opts: &Options) -> Result<SvgOutput, Vec<Diagnostic>> {
        self.prepare()?.render_svg(opts)
    }

    /// Kompilieren und gerenderten Text je Seite extrahieren (z. B. für Inhaltstests).
    pub fn extract_text(&self, opts: &Options) -> Result<Vec<String>, Vec<Diagnostic>> {
        self.prepare()?.extract_text(opts)
    }
}

/// Vorbereitetes Projekt (geparster AST + gecachter FontBook) für schnelles Serien-Rendering.
enum ProjectRef<'a> {
    Borrowed(&'a Project),
    Owned(Project),
}

impl std::ops::Deref for ProjectRef<'_> {
    type Target = Project;
    fn deref(&self) -> &Project {
        match self {
            Self::Borrowed(p) => p,
            Self::Owned(p) => p,
        }
    }
}

pub struct Prepared<'a> {
    project: ProjectRef<'a>,
    unit: compiler::Unit,
    /// Projektdateien als `Bytes` (Arc) für die Typst-Welt.
    files: BTreeMap<String, Bytes>,
    /// Beispieldaten aus `data:` – erst beim ersten Zugriff ausgewertet.
    default_data: OnceLock<Result<Option<Json>, Diagnostic>>,
    fonts: world::FontCache,
}

impl<'a> Prepared<'a> {
    /// Declared `props:` of the entry document (already parsed).
    pub fn props(&self) -> &[front::Prop] {
        &self.unit.entry.front.props
    }

    /// Structured JSON metadata for all declared `props:`.
    pub fn props_json(&self) -> Json {
        schema::props_to_json(&self.unit.entry.front.props)
    }

    /// JSON Schema (Draft 2020-12) describing the expected data object.
    pub fn props_json_schema(&self) -> Json {
        let f = &self.unit.entry.front;
        let title = f.title.as_deref().or(Some(self.project.name.as_str()));
        schema::props_to_json_schema(&f.props, title, f.description.as_deref())
    }

    /// Beispieldaten aus `data:` im Kopf – leer, wenn keine (lesbaren) vorhanden sind.
    pub fn default_data(&self) -> Option<&Json> {
        self.beispieldaten().as_ref().ok().and_then(|d| d.as_ref())
    }

    /// Beispieldaten, einmalig ausgewertet (Fehler erst beim Zugriff).
    fn beispieldaten(&self) -> &Result<Option<Json>, Diagnostic> {
        self.default_data.get_or_init(|| self.project.default_data())
    }

    /// Daten für einen Lauf: explizite Daten haben Vorrang vor den Beispieldaten.
    fn data_for<'o>(&'o self, opts: &Options<'o>) -> Result<Option<&'o Json>, Vec<Diagnostic>> {
        if let Some(d) = opts.data {
            return Ok(Some(d));
        }
        match self.beispieldaten() {
            Ok(d) => Ok(d.as_ref()),
            Err(e) => Err(vec![e.clone()]),
        }
    }

    pub fn typst_source(&self, opts: &Options) -> Result<String, Vec<Diagnostic>> {
        let data = self.data_for(opts)?;
        let generated = codegen::generate(codegen::Input { unit: &self.unit, files: &self.project.files, data, today: opts.today, security: opts.security })?;
        Ok(generated.code)
    }

    pub fn check(&self, opts: &Options) -> Result<Vec<Diagnostic>, Vec<Diagnostic>> {
        self.compile(opts).map(|doc| doc.warnings)
    }

    pub fn render(&self, opts: &Options) -> Result<Output, Vec<Diagnostic>> {
        let doc = self.compile(opts)?;
        let pages = doc.pages();
        let pdf = doc.to_pdf()?;
        Ok(Output { pdf, pages, warnings: doc.warnings, source: doc.source })
    }

    pub fn render_svg(&self, opts: &Options) -> Result<SvgOutput, Vec<Diagnostic>> {
        let doc = self.compile(opts)?;
        let pages = doc.to_svg();
        Ok(SvgOutput { pages, warnings: doc.warnings, source: doc.source })
    }

    pub fn extract_text(&self, opts: &Options) -> Result<Vec<String>, Vec<Diagnostic>> {
        Ok(self.compile(opts)?.extract_text())
    }

    /// **Einmal** kompilieren; PDF, SVG, Text, Seitenzahl und Warnungen kommen
    /// danach aus demselben Lauf ([`CompiledDocument`]).
    pub fn compile(&self, opts: &Options) -> Result<CompiledDocument, Vec<Diagnostic>> {
        let data = self.data_for(opts)?;
        let mut generated = codegen::generate(codegen::Input { unit: &self.unit, files: &self.project.files, data, today: opts.today, security: opts.security })?;
        // Append programmatic PDF attachments (`Options::attachments`)
        let mut extra_attachments: Vec<Bytes> = Vec::with_capacity(opts.attachments.len());
        for (idx, att) in opts.attachments.iter().enumerate() {
            extra_attachments.push(Bytes::new(att.data.clone()));
            let mut args = vec![];
            if let Some(m) = &att.mime_type {
                args.push(format!("mime-type: {}", expr::quote(m)));
            }
            if let Some(r) = att.relationship.as_typst_str() {
                args.push(format!("relationship: {}", expr::quote(r)));
            }
            let desc = att.description.as_deref().unwrap_or(&att.name);
            args.push(format!("description: {}", expr::quote(desc)));
            generated.code.push_str(&format!(
                "\n#std.pdf.attach({}, std.read(\"/__pp_attach/{idx}\", encoding: none), {});\n",
                // Root-absolute so the embedded name is not prefixed with `.papyros/`.
                expr::quote(&format!("/{}", att.name.trim_start_matches('/'))),
                args.join(", ")
            ));
        }
        let world = world::MemoryWorld::with_attachments(
            generated.code.clone(),
            &self.files,
            &extra_attachments,
            &self.fonts,
            opts.today,
            opts.security.block_source_reads,
        );
        let warned = typst::compile::<PagedDocument>(&world);
        let mut warnings = self.project.load_warnings.clone();
        warnings.extend(generated.warnings.iter().cloned());
        warnings.extend(warned.warnings.iter().map(|d| map_diag(&world, &generated.marks, d, Severity::Warning)));
        let document = match warned.output {
            Ok(doc) => doc,
            Err(errors) => return Err(errors.iter().map(|d| map_diag(&world, &generated.marks, d, Severity::Error)).collect()),
        };
        if let Some(max) = opts.security.max_pages
            && document.pages().len() > max
        {
            return Err(vec![
                Diagnostic::error(format!(
                    "document exceeds page limit ({} pages, max {max})",
                    document.pages().len()
                ))
                .hint("reduce document length or raise the `max_pages` limit"),
            ]);
        }
        let mut pdf_standards = if !opts.pdf_standards.is_empty() {
            opts.pdf_standards.clone()
        } else {
            self.unit.entry.front.pdf_standards.clone()
        };
        // Auto-enable PDF/A-3b if an e-invoice XML (ZUGFeRD / Factur-X / XRechnung) is attached
        // and the caller did not specify another PDF/A standard.
        let einvoice = document
            .introspector()
            .query(&typst::pdf::AttachElem::ELEM.select())
            .iter()
            .find_map(|el| {
                let a = el.to_packed::<typst::pdf::AttachElem>()?;
                let name = a.path.derived.as_str();
                facturx::is_einvoice_name(name).then(|| facturx::detect(name, a.data.as_slice()))
            });
        if let Some(inv) = &einvoice {
            if !pdf_standards.iter().any(|s| s.is_pdf_a()) {
                pdf_standards.push(PdfStandard::A3b);
            }
            if !inv.profile.is_full_invoice() {
                warnings.push(
                    Diagnostic::warning(format!(
                        "ZUGFeRD profile {} is not an EN 16931 invoice: in Germany it is not a valid e-invoice since 2025",
                        inv.profile.conformance_level()
                    ))
                    .hint("use zugferd=\"en16931\" (or \"xrechnung\" for public authorities)"),
                );
            }
        }
        let tagged = opts.tagged.or(self.unit.entry.front.tagged).unwrap_or(true);
        Ok(CompiledDocument {
            document,
            warnings,
            source: generated.code,
            pdf_standards,
            tagged,
            today: opts.today,
            einvoice,
        })
    }
}

impl Project {

    /// Dateiname für die Ausgabe: `output:` im Kopf (mit `{feld}`) oder Projektname.
    pub fn output_name(&self, data: Option<&Json>, index: Option<usize>) -> String {
        let template = self
            .files
            .get(&self.entry)
            .and_then(|b| std::str::from_utf8(b).ok())
            .and_then(|t| match front::split(t) {
                front::Head::Present { yaml, line, .. } => front::parse(yaml, line, &self.entry).ok(),
                front::Head::Absent | front::Head::Unclosed => None,
            })
            .and_then(|f| f.output);
        let standard = |index: Option<usize>| match index {
            Some(i) => format!("{}-{:03}", self.name, i + 1),
            None => self.name.clone(),
        };
        let mut name = match template {
            Some(t) => fill_template(&t, data),
            None => standard(index),
        };
        // Ein leeres `output:` (oder ein Platzhalter ohne Wert) darf keine Datei
        // namens `.pdf` erzeugen – dann gilt der Projektname.
        if name.trim().is_empty() {
            name = standard(index);
        }
        name = name.chars().map(|c| if c.is_alphanumeric() || matches!(c, '-' | '_' | '.' | ' ') { c } else { '_' }).collect();
        if !name.ends_with(".pdf") {
            name.push_str(".pdf");
        }
        name
    }
}

fn fill_template(t: &str, data: Option<&Json>) -> String {
    let mut out = String::new();
    let mut rest = t;
    loop {
        // Das gefundene Präfix darf am Ende nur einmal ausgegeben werden – sonst
        // verdoppelt ein ungeschlossenes `{` den Text davor (`Brief-{name`).
        let Some(open) = rest.find('{') else {
            out.push_str(rest);
            break;
        };
        out.push_str(&rest[..open]);
        let Some(close) = rest[open..].find('}') else {
            out.push_str(&rest[open..]);
            break;
        };
        let key = rest[open + 1..open + close].trim();
        let value = data.and_then(|d| d.get_path(key)).map(|v| match v {
            Json::String(s) => s.clone(),
            other => akku::json::to_string(other),
        });
        out.push_str(&value.unwrap_or_default());
        rest = &rest[open + close + 1..];
    }
    out
}

fn find_entry(files: &BTreeMap<String, Vec<u8>>) -> Result<String, Diagnostic> {
    if let Some(entry) = compiler::find_path(files.keys(), ENTRY) {
        return Ok(entry.clone());
    }
    let root_ppr: Vec<&String> = files.keys().filter(|k| k.ends_with(".ppr") && !k.contains('/')).collect();
    match root_ppr.as_slice() {
        [one] => Ok((*one).clone()),
        [] => Err(Diagnostic::error("no entry file found").hint("create a `+document.ppr` file")),
        many => Err(Diagnostic::error(format!(
            "multiple .ppr files found and no `+document.ppr`: {}",
            many.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(", ")
        ))
        .hint("rename the entry file to `+document.ppr`")),
    }
}

/// Projektname aus dem Pfad: `papyros build .` heißt wie sein Ordner, nicht
/// `dokument`. `.papyros`/`.ppr` fallen als Endung weg (das Dateiformat ist keine
/// Namenshälfte).
#[cfg(not(target_arch = "wasm32"))]
fn project_name(path: &std::path::Path) -> String {
    let full = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    full.file_name()
        .and_then(|n| n.to_str())
        .map(|n| {
            // `brief.papyros.zip` (gepackter Ordner) heißt ebenfalls `brief`.
            let n = n.strip_suffix(".zip").unwrap_or(n);
            n.strip_suffix(".papyros").or_else(|| n.strip_suffix(".ppr")).unwrap_or(n).to_string()
        })
        .unwrap_or_else(|| "document".into())
}

#[cfg(not(target_arch = "wasm32"))]
fn read_dir_files(root: &std::path::Path) -> Result<Vec<(String, Vec<u8>)>, Diagnostic> {
    let mut out = vec![];
    for entry in akku::fs::WalkBuilder::new(root).sort_by_name(true).include_hidden(false).build() {
        let entry = entry.map_err(|e| Diagnostic::error(e.to_string()))?;
        if !entry.is_file() {
            continue;
        }
        let rel = entry.path.strip_prefix(root).unwrap_or(&entry.path);
        let rel_s = rel.to_string_lossy().replace('\\', "/");
        if rel_s.starts_with(".out/") || rel_s.split('/').any(|s| s.starts_with('.') || s == "target" || s == "node_modules") {
            continue;
        }
        let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
        if size > MAX_FILE {
            continue;
        }
        let data = std::fs::read(&entry.path).map_err(|e| Diagnostic::error(format!("{}: {e}", entry.path.display())))?;
        out.push((rel_s, data));
    }
    Ok(out)
}

/// Für einzelne `.ppr`-Dateien: Nachbardateien (Komponenten, Bilder, Daten) laden.
/// Unlesbare Dateien werden einzeln übersprungen; sehr große Ordner werden nur bis zur
/// Grenze gelesen (Dateien neben der `.ppr` zuerst) – beides als Warnung statt still.
#[cfg(not(target_arch = "wasm32"))]
fn read_dir_files_limited(root: &std::path::Path, entry: &str) -> (Vec<(String, Vec<u8>)>, Vec<Diagnostic>) {
    const MAX_COUNT: usize = 500;
    const MAX_BYTES: u64 = 300 * 1024 * 1024;
    let mut candidates = vec![];
    let walk = akku::fs::WalkBuilder::new(root).max_depth(MAX_DIR_DEPTH).include_hidden(false).skip_errors(true).sort_by_name(true);
    for entry in walk.build().flatten() {
        if !entry.is_file() {
            continue;
        }
        let rel = entry.path.strip_prefix(root).unwrap_or(&entry.path);
        let rel_s = rel.to_string_lossy().replace('\\', "/");
        if rel_s.split('/').any(|s| s.starts_with('.') || s == "target" || s == "node_modules") {
            continue;
        }
        let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
        if size > MAX_FILE {
            continue;
        }
        candidates.push((rel_s, entry.path.clone(), size));
    }
    // Flache Nachbarn zuerst: sie werden am ehesten referenziert.
    candidates.sort_by_key(|(rel, _, _)| (rel.matches('/').count(), rel.clone()));
    let mut out = vec![];
    let mut warnings = vec![];
    let mut total = 0u64;
    let mut skipped = 0usize;
    let mut unreadable = vec![];
    for (rel, path, size) in candidates {
        if rel == entry {
            continue;
        }
        if out.len() >= MAX_COUNT || total + size > MAX_BYTES {
            skipped += 1;
            continue;
        }
        match std::fs::read(&path) {
            Ok(data) => {
                total += size;
                out.push((rel, data));
            }
            Err(e) => unreadable.push(format!("{rel} ({e})")),
        }
    }
    if skipped > 0 {
        warnings.push(
            Diagnostic::warning(format!(
                "folder `{}` is large: {skipped} neighbouring files were not loaded (limit {MAX_COUNT} files / 300 MB)",
                root.display()
            ))
            .hint("put the document into its own folder (`name.papyros/` with `+document.ppr`)"),
        );
    }
    if !unreadable.is_empty() {
        warnings.push(Diagnostic::warning(format!("skipped unreadable files: {}", unreadable.join(", "))));
    }
    (out, warnings)
}

fn translate_message(msg: &str) -> String {
    if let Some(v) = msg.strip_prefix("unknown variable: ") {
        return format!("unknown variable `{v}`");
    }
    if let Some(rest) = msg.strip_prefix("dictionary does not contain key ") {
        return format!("unknown field {rest}");
    }
    if msg.starts_with("unknown font family") {
        return format!("{msg} – place the font in `fonts/` and add `use: fonts/*.ttf`");
    }
    msg.to_string()
}

fn map_diag(world: &world::MemoryWorld, marks: &[(usize, String, usize)], d: &typst::diag::SourceDiagnostic, sev: Severity) -> Diagnostic {
    let mut out = Diagnostic {
        severity: sev,
        file: None,
        line: None,
        message: translate_message(&d.message),
        hints: d.hints.iter().map(|h| h.v.to_string()).collect(),
    };
    let main_id = world.main_source().id();
    // Fehler in einer Projektdatei (z. B. eingebundene Komponente) zeigen direkt dorthin.
    if let Some(id) = d.span.id().filter(|id| *id != main_id) {
        out.file = Some(id.get().vpath().get_without_slash().to_string());
        return out;
    }
    // Erst die Fehlerstelle, dann die Aufrufkette (`d.trace`) im erzeugten Code
    // suchen: Laufzeitfehler in `prelude.typ` zeigen so auf die auslösende Stelle
    // im Dokument statt nur auf den internen Typst-Code.
    for span in std::iter::once(d.span).chain(d.trace.iter().map(|t| t.span.into())) {
        if span.id().is_none_or(|id| id != main_id) {
            continue;
        }
        let Some(range) = world.range(span) else { continue };
        let idx = marks.partition_point(|(off, ..)| *off <= range.start);
        if idx > 0 {
            let (_, file, line) = &marks[idx - 1];
            out.file = Some(file.clone());
            out.line = Some(*line);
            return out;
        }
    }
    if let Some(range) = world.range(d.span) {
        let gen_line = world.main_source().lines().byte_to_line(range.start).map_or(0, |l| l + 1);
        out.hints.push(format!("internal: generated Typst code, line {gen_line}"));
    }
    out
}

fn frame_text(frame: &typst::layout::Frame) -> String {
    let mut runs = Vec::new();
    collect_frame_text(frame, (0.0, 0.0), (1.0, 1.0), &mut runs);
    let mut out = String::new();
    let mut prev: Option<(f64, f64, f64)> = None; // x, y, rechtes Ende
    for (pos, width, text) in runs {
        // Nur bei einer echten Lücke im Satzspiegel trennen. Leerzeichen sind selbst
        // Glyphen und stehen deshalb schon im Text eines Laufs.
        let gap = match prev {
            None => false,
            Some((_, py, end)) => (pos.1 - py).abs() > 0.5 || pos.0 - end > 0.1,
        };
        if gap && !out.ends_with([' ', '\n']) && !text.starts_with(|c: char| c.is_whitespace()) {
            out.push(' ');
        }
        out.push_str(&text);
        prev = Some((pos.0, pos.1, pos.0 + width));
    }
    out
}

/// Textläufe einer Seite mit absoluten Koordinaten einsammeln (Gruppen transformiert).
fn collect_frame_text(
    frame: &typst::layout::Frame,
    origin: (f64, f64),
    scale: (f64, f64),
    out: &mut Vec<((f64, f64), f64, String)>,
) {
    use typst::layout::FrameItem;
    for (pos, item) in frame.items() {
        let x = origin.0 + scale.0 * pos.x.to_pt();
        let y = origin.1 + scale.1 * pos.y.to_pt();
        match item {
            FrameItem::Text(t) => out.push(((x, y), scale.0 * t.width().to_pt(), t.text.to_string())),
            FrameItem::Group(g) => {
                let shifted = (x + g.transform.tx.to_pt(), y + g.transform.ty.to_pt());
                let scaled = (scale.0 * g.transform.sx.get(), scale.1 * g.transform.sy.get());
                collect_frame_text(&g.frame, shifted, scaled, out);
            }
            _ => {}
        }
    }
}
