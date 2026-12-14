//! papyros for JavaScript (WebAssembly).
//!
//! ```js
//! import init, { Prepared, render, renderSvg, propsSchema } from "./pkg/papyros_wasm.js";
//! await init();
//!
//! // One-shot rendering
//! const pdf = render({ "+document.ppr": "# Hello {name}" }, JSON.stringify({ name: "World" }));
//! const svgs = renderSvg({ "+document.ppr": "# Hello {name}" }, JSON.stringify({ name: "World" }));
//!
//! // Reusable Prepared handle (caches parsed AST & FontBook across renders)
//! const doc = Prepared.fromFiles({ "+document.ppr": "# Hello {name}" });
//! const schema = doc.propsSchema();
//! const pdf1 = doc.render(JSON.stringify({ name: "Alice" }));
//! const svg2 = doc.renderSvg(JSON.stringify({ name: "Bob" }));
//! doc.free();
//! ```

use js_sys::{Array, Error as JsErrorObj, Map, Object, Reflect, Uint8Array};
use papyros::{Diagnostic, FontCatalog, Json, Options, PdfStandard, Project, SecurityPolicy, Severity, TypstPolicy};
use wasm_bindgen::prelude::*;

/// Bytes passed from JavaScript; `None` for `null`/`undefined`.
pub(crate) type JsBytes = Option<Vec<u8>>;

/// Convert a slice of [`Diagnostic`]s into a structured JSON array (pure Rust, testable natively).
pub fn diagnostics_to_json(errors: &[Diagnostic]) -> Json {
    Json::Array(
        errors
            .iter()
            .map(|d| {
                let mut obj = papyros::JsonObject::new();
                obj.insert(
                    "severity",
                    Json::String(match d.severity {
                        Severity::Error => "error".into(),
                        Severity::Warning => "warning".into(),
                    }),
                );
                obj.insert("file", d.file.as_ref().map_or(Json::Null, |f| Json::String(f.clone())));
                obj.insert("line", d.line.map_or(Json::Null, |l| Json::from(l as i64)));
                obj.insert("message", Json::String(d.message.clone()));
                obj.insert("hints", Json::Array(d.hints.iter().map(|h| Json::String(h.clone())).collect()));
                Json::Object(obj)
            })
            .collect(),
    )
}

/// Pure-Rust representation of a `check()` result: `{ ok, diagnostics }`.
pub fn check_result_json(ok: bool, diagnostics: &[Diagnostic]) -> Json {
    let mut obj = papyros::JsonObject::new();
    obj.insert("ok", Json::Bool(ok));
    obj.insert("diagnostics", diagnostics_to_json(diagnostics));
    Json::Object(obj)
}

/// Convert a [`papyros::Json`] value into a native JavaScript value.
fn json_to_js(value: &Json) -> JsValue {
    match value {
        Json::Null => JsValue::NULL,
        Json::Bool(b) => JsValue::from_bool(*b),
        Json::Number(n) => JsValue::from_f64(n.as_f64()),
        Json::String(s) => JsValue::from_str(s),
        Json::Array(items) => {
            let arr = Array::new_with_length(items.len() as u32);
            for (i, item) in items.iter().enumerate() {
                arr.set(i as u32, json_to_js(item));
            }
            arr.into()
        }
        Json::Object(map) => {
            let obj = Object::new();
            for (k, v) in map.iter() {
                let _ = Reflect::set(&obj, &JsValue::from_str(k), &json_to_js(v));
            }
            obj.into()
        }
    }
}

/// Build a JS `Error` with both a readable `.message` and a structured `.diagnostics` array.
fn js_err(errors: Vec<Diagnostic>) -> JsValue {
    let message = errors.iter().map(ToString::to_string).collect::<Vec<_>>().join("\n");
    let err = JsErrorObj::new(&message);
    let diags = json_to_js(&diagnostics_to_json(&errors));
    let _ = Reflect::set(&err, &JsValue::from_str("diagnostics"), &diags);
    err.into()
}

fn js_single_err(msg: impl Into<String>) -> JsValue {
    js_err(vec![Diagnostic::error(msg)])
}

/// Decode JSON data from raw bytes; empty or `None` -> no data.
///
/// Pure Rust so validation can be unit-tested natively without wasm32.
pub fn decode_data(data: JsBytes) -> Result<Option<Json>, String> {
    let Some(d) = data else { return Ok(None) };
    let d = String::from_utf8(d).map_err(|_| "data: not valid UTF-8".to_string())?;
    if d.trim().is_empty() {
        return Ok(None);
    }
    papyros::parse_json(&d).map(Some).map_err(|e| e.to_string())
}

/// Parse JS `data`: JSON string or `Uint8Array`; `null`/`undefined` -> no data.
fn parse_data(data: &JsValue) -> Result<Option<Json>, JsValue> {
    if data.is_null() || data.is_undefined() {
        return Ok(None);
    }
    let bytes = to_bytes(data).ok_or_else(|| js_single_err("data: expected JSON string or Uint8Array"))?;
    decode_data(Some(bytes)).map_err(js_single_err)
}

/// `"2026-12-06"` (also single-digit or ISO timestamp) -> `(2026, 12, 6)`; empty -> `None`.
pub fn parse_today(today: Option<String>) -> Result<Option<(i32, u8, u8)>, String> {
    let Some(t) = today else { return Ok(None) };
    if t.trim().is_empty() {
        return Ok(None);
    }
    papyros::value::parse_date(&t)
        .map(Some)
        .ok_or_else(|| format!("today: invalid date \"{t}\" – expected YYYY-MM-DD"))
}

/// `today` from the caller, otherwise the browser's local date (`new Date()`), so `today`,
/// PDF timestamps and PDF/A attachment dates are real instead of a placeholder.
fn today_or_now(today: Option<String>) -> Result<Option<(i32, u8, u8)>, JsValue> {
    let parsed = parse_today(today).map_err(js_single_err)?;
    #[cfg(target_arch = "wasm32")]
    {
        if parsed.is_none() {
            let d = js_sys::Date::new_0();
            return Ok(Some((d.get_full_year() as i32, (d.get_month() + 1) as u8, d.get_date() as u8)));
        }
    }
    Ok(parsed)
}

/// Convert text directly to bytes without an extra JS copy.
pub fn text_to_bytes(s: &str) -> Vec<u8> {
    s.as_bytes().to_vec()
}

fn to_bytes(v: &JsValue) -> Option<Vec<u8>> {
    if let Some(s) = v.as_string() {
        return Some(s.into_bytes());
    }
    // Only accept real Uint8Arrays: calling Uint8Array::new on a number would allocate a huge zero buffer.
    v.dyn_ref::<Uint8Array>().map(Uint8Array::to_vec)
}

fn collect_files(files: &JsValue) -> Vec<(String, Vec<u8>)> {
    let mut out = vec![];
    if let Some(map) = files.dyn_ref::<Map>() {
        map.for_each(&mut |value, key| {
            if let (Some(k), Some(b)) = (key.as_string(), to_bytes(&value)) {
                out.push((k, b));
            }
        });
    } else if let Some(obj) = files.dyn_ref::<Object>() {
        for entry in Object::entries(obj).iter() {
            let pair: Array = entry.into();
            if let (Some(k), Some(b)) = (pair.get(0).as_string(), to_bytes(&pair.get(1))) {
                out.push((k, b));
            }
        }
    }
    out
}

fn collect_font_catalog(fonts: &JsValue) -> Option<FontCatalog> {
    if fonts.is_null() || fonts.is_undefined() {
        return None;
    }
    let arr = fonts.dyn_ref::<Array>()?;
    let mut catalog = FontCatalog::new();
    for item in arr.iter() {
        if let Some(bytes) = to_bytes(&item) {
            catalog.add_bytes(bytes);
        }
    }
    Some(catalog)
}

fn prepare_project(project: Project, fonts: &JsValue) -> Result<papyros::Prepared<'static>, JsValue> {
    match collect_font_catalog(fonts) {
        Some(cat) => project.into_prepared_with_fonts(&cat).map_err(js_err),
        None => project.into_prepared().map_err(js_err),
    }
}

fn strings_to_js_array(items: Vec<String>) -> Array {
    let arr = Array::new_with_length(items.len() as u32);
    for (i, s) in items.into_iter().enumerate() {
        arr.set(i as u32, JsValue::from_str(&s));
    }
    arr
}


/// Parse a security policy JSON object (pure Rust, testable natively).
///
/// Supports either the easy boolean `{ "safeMode": true }` (uses `SecurityPolicy::sandbox()`)
/// or fine-grained overrides:
/// `{ "preset": "permissive"|"sandbox"|"strict", "safeMode": bool, "typst": "allow-all"|"std-only"|"deny-all", "allowMathCode": bool, "maxPages": number|null, "maxLoopIterations": number|null, "blockSourceReads": bool }`.
pub fn parse_security_json(val: &Json) -> Result<SecurityPolicy, String> {
    let Some(obj) = val.as_object() else {
        return Err("security: expected a JSON object".into());
    };
    let mut policy = if let Some(preset) = obj.get("preset").and_then(Json::as_str) {
        match preset {
            "permissive" => SecurityPolicy::permissive(),
            "sandbox" | "safe" => SecurityPolicy::sandbox(),
            "strict" => SecurityPolicy::strict(),
            other => return Err(format!("security.preset: unknown preset `{other}` (allowed: permissive, sandbox, strict)")),
        }
    } else if obj.get("safeMode").and_then(Json::as_bool) == Some(true) {
        SecurityPolicy::sandbox()
    } else {
        SecurityPolicy::permissive()
    };

    if let Some(t) = obj.get("typst").and_then(Json::as_str) {
        policy.typst = match t {
            "allow-all" | "allowAll" | "all" => TypstPolicy::AllowAll,
            "std-only" | "stdOnly" | "std" => TypstPolicy::StdOnly,
            "deny-all" | "denyAll" | "none" => TypstPolicy::DenyAll,
            other => return Err(format!("security.typst: unknown value `{other}` (allowed: allow-all, std-only, deny-all)")),
        };
    }
    if let Some(b) = obj.get("allowMathCode").and_then(Json::as_bool) {
        policy.allow_math_code = b;
    }
    if let Some(v) = obj.get("maxPages") {
        policy.max_pages = match v {
            Json::Null => None,
            Json::Number(n) => {
                let Some(i) = n.as_i64().filter(|&i| i >= 0) else {
                    return Err("security.maxPages: expected non-negative integer or null".into());
                };
                Some(i as usize)
            }
            _ => return Err("security.maxPages: expected non-negative integer or null".into()),
        };
    }
    if let Some(v) = obj.get("maxLoopIterations") {
        policy.max_loop_iterations = match v {
            Json::Null => None,
            Json::Number(n) => {
                let Some(i) = n.as_i64().filter(|&i| i >= 0) else {
                    return Err("security.maxLoopIterations: expected non-negative integer or null".into());
                };
                Some(i as usize)
            }
            _ => return Err("security.maxLoopIterations: expected non-negative integer or null".into()),
        };
    }
    if let Some(v) = obj.get("maxTotalIterations") {
        policy.max_total_iterations = match v {
            Json::Null => None,
            Json::Number(n) => {
                let Some(i) = n.as_i64().filter(|&i| i >= 0) else {
                    return Err("security.maxTotalIterations: expected non-negative integer or null".into());
                };
                Some(i as usize)
            }
            _ => return Err("security.maxTotalIterations: expected non-negative integer or null".into()),
        };
    }
    if let Some(b) = obj.get("blockSourceReads").and_then(Json::as_bool) {
        policy.block_source_reads = b;
    }
    Ok(policy)
}

fn parse_security_js(val: &JsValue) -> Result<SecurityPolicy, JsValue> {
    if val.is_null() || val.is_undefined() {
        return Ok(SecurityPolicy::permissive());
    }
    if let Some(b) = val.as_bool() {
        return Ok(if b { SecurityPolicy::sandbox() } else { SecurityPolicy::permissive() });
    }
    let json_str = if let Some(s) = val.as_string() {
        s
    } else {
        js_sys::JSON::stringify(val)
            .map_err(|_| js_single_err("security: could not serialize options object"))?
            .as_string()
            .ok_or_else(|| js_single_err("security: expected boolean or options object"))?
    };
    let parsed = papyros::parse_json(&json_str).map_err(|e| js_err(vec![e]))?;
    parse_security_json(&parsed).map_err(js_single_err)
}

/// Pure-Rust parser for PDF standards (`"a-2b"`, `"a-3b,ua-1"`, `["a-3b", "ua-1"]`).
pub fn parse_pdf_standards_json(val: &Json) -> Result<Vec<PdfStandard>, String> {
    match val {
        Json::Null => Ok(vec![]),
        Json::String(s) => s
            .split(',')
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .map(PdfStandard::parse)
            .collect(),
        Json::Array(items) => items
            .iter()
            .map(|item| {
                let s = item.as_str().ok_or_else(|| "pdfStandards array entries must be strings".to_string())?;
                PdfStandard::parse(s)
            })
            .collect(),
        _ => Err("pdfStandards: expected string or array of strings".into()),
    }
}

fn parse_pdf_standards_js(val: &JsValue) -> Result<Vec<PdfStandard>, JsValue> {
    if val.is_null() || val.is_undefined() {
        return Ok(vec![]);
    }
    if let Some(s) = val.as_string() {
        return parse_pdf_standards_json(&Json::String(s)).map_err(js_single_err);
    }
    let json_str = js_sys::JSON::stringify(val)
        .map_err(|_| js_single_err("pdfStandards: could not serialize value"))?
        .as_string()
        .ok_or_else(|| js_single_err("pdfStandards: expected string or string[]"))?;
    let parsed = papyros::parse_json(&json_str).map_err(|e| js_err(vec![e]))?;
    parse_pdf_standards_json(&parsed).map_err(js_single_err)
}

/// Reusable prepared papyros project: parses files and builds the `FontBook` once,
/// then renders PDF, SVG, text, or diagnostics repeatedly with different data.
#[wasm_bindgen]
pub struct Prepared {
    inner: papyros::Prepared<'static>,
    security: SecurityPolicy,
    pdf_standards: Vec<PdfStandard>,
    tagged: Option<bool>,
    attachments: Vec<papyros::Attachment>,
}

#[wasm_bindgen]
impl Prepared {
    /// Prepare a project from a JS object or `Map` (`path -> string | Uint8Array`),
    /// optionally registering additional font buffers (`Uint8Array[]`).
    #[wasm_bindgen(js_name = fromFiles)]
    pub fn from_files(files: JsValue, fonts: JsValue) -> Result<Prepared, JsValue> {
        let project = Project::from_files(collect_files(&files)).map_err(|e| js_err(vec![e]))?;
        Ok(Prepared {
            inner: prepare_project(project, &fonts)?,
            security: SecurityPolicy::permissive(),
            pdf_standards: vec![],
            tagged: None,
            attachments: vec![],
        })
    }

    /// Prepare a single `.ppr` source string, optionally registering additional font buffers.
    #[wasm_bindgen(js_name = fromSource)]
    pub fn from_source(source: &str, fonts: JsValue) -> Result<Prepared, JsValue> {
        let project = Project::from_source(source);
        Ok(Prepared {
            inner: prepare_project(project, &fonts)?,
            security: SecurityPolicy::permissive(),
            pdf_standards: vec![],
            tagged: None,
            attachments: vec![],
        })
    }

    /// Prepare a packed `.papyros` archive (Zip bytes), optionally registering additional font buffers.
    #[wasm_bindgen(js_name = fromZip)]
    pub fn from_zip(bytes: &[u8], fonts: JsValue) -> Result<Prepared, JsValue> {
        let project = Project::from_zip(bytes).map_err(|e| js_err(vec![e]))?;
        Ok(Prepared {
            inner: prepare_project(project, &fonts)?,
            security: SecurityPolicy::permissive(),
            pdf_standards: vec![],
            tagged: None,
            attachments: vec![],
        })
    }

    /// Enable or disable the easy sandbox safe-mode preset (`SecurityPolicy::sandbox()`).
    #[wasm_bindgen(js_name = setSafeMode)]
    pub fn set_safe_mode(&mut self, enabled: bool) {
        self.security = if enabled { SecurityPolicy::sandbox() } else { SecurityPolicy::permissive() };
    }

    /// Configure fine-grained security policy & limits from a boolean, JSON string, or JS object.
    #[wasm_bindgen(js_name = setSecurity)]
    pub fn set_security(&mut self, options: JsValue) -> Result<(), JsValue> {
        self.security = parse_security_js(&options)?;
        Ok(())
    }

    /// Configure PDF conformance standards (e.g. `"a-2b"`, `"a-3b,ua-1"`, `["a-3b", "ua-1"]`, or `null` to clear).
    #[wasm_bindgen(js_name = setPdfStandards)]
    pub fn set_pdf_standards(&mut self, standards: JsValue) -> Result<(), JsValue> {
        self.pdf_standards = parse_pdf_standards_js(&standards)?;
        Ok(())
    }

    /// Explicitly enable or disable Tagged PDF (`true`, `false`, or `null` to inherit frontmatter/default).
    #[wasm_bindgen(js_name = setTagged)]
    pub fn set_tagged(&mut self, tagged: Option<bool>) {
        self.tagged = tagged;
    }

    /// Attach a file (PDF/A-3 associated file) to subsequent PDF renders.
    #[wasm_bindgen(js_name = addAttachment)]
    pub fn add_attachment(
        &mut self,
        name: &str,
        data: &[u8],
        mime_type: Option<String>,
        relationship: Option<String>,
        description: Option<String>,
    ) -> Result<(), JsValue> {
        let rel = match relationship.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            None | Some("supplement") => papyros::AttachmentRelationship::Supplement,
            Some("source") => papyros::AttachmentRelationship::Source,
            Some("data") => papyros::AttachmentRelationship::Data,
            Some("alternative") => papyros::AttachmentRelationship::Alternative,
            Some("unspecified") => papyros::AttachmentRelationship::Unspecified,
            Some(other) => {
                return Err(js_single_err(format!(
                    "attachment relationship `{other}` invalid (expected source, data, alternative, supplement)"
                )));
            }
        };
        self.attachments.push(papyros::Attachment {
            name: name.to_string(),
            data: data.to_vec(),
            mime_type,
            relationship: rel,
            description,
        });
        Ok(())
    }

    /// Remove all attachments previously added via `addAttachment`.
    #[wasm_bindgen(js_name = clearAttachments)]
    pub fn clear_attachments(&mut self) {
        self.attachments.clear();
    }

    /// Render the prepared project to PDF (`Uint8Array`).
    pub fn render(&self, data: JsValue, today: Option<String>) -> Result<Vec<u8>, JsValue> {
        let data = parse_data(&data)?;
        let today = today_or_now(today)?;
        let opts = Options {
            data: data.as_ref(),
            today,
            security: self.security,
            pdf_standards: self.pdf_standards.clone(),
            tagged: self.tagged,
            attachments: self.attachments.clone(),
        };
        self.inner.render(&opts).map(|o| o.pdf).map_err(js_err)
    }

    /// Render the prepared project to SVG pages (`string[]`, one SVG per page).
    #[wasm_bindgen(js_name = renderSvg)]
    pub fn render_svg(&self, data: JsValue, today: Option<String>) -> Result<Array, JsValue> {
        let data = parse_data(&data)?;
        let today = today_or_now(today)?;
        let opts = Options { data: data.as_ref(), today, security: self.security, ..Default::default() };
        self.inner.render_svg(&opts).map(|o| strings_to_js_array(o.pages)).map_err(js_err)
    }

    /// Validate the prepared project and return `{ ok: boolean, diagnostics: Diagnostic[] }`.
    pub fn check(&self, data: JsValue, today: Option<String>) -> Result<JsValue, JsValue> {
        let data = parse_data(&data)?;
        let today = today_or_now(today)?;
        let opts = Options {
            data: data.as_ref(),
            today,
            security: self.security,
            pdf_standards: self.pdf_standards.clone(),
            tagged: self.tagged,
            attachments: self.attachments.clone(),
        };
        let res = match self.inner.compile(&opts) {
            Ok(doc) => {
                if !self.pdf_standards.is_empty() || self.tagged.is_some() {
                    match doc.to_pdf() {
                        Ok(_) => check_result_json(true, doc.warnings()),
                        Err(errors) => check_result_json(false, &errors),
                    }
                } else {
                    check_result_json(true, doc.warnings())
                }
            }
            Err(errors) => check_result_json(false, &errors),
        };
        Ok(json_to_js(&res))
    }

    /// Generate the intermediate Typst source (for debugging).
    #[wasm_bindgen(js_name = typstSource)]
    pub fn typst_source(&self, data: JsValue, today: Option<String>) -> Result<String, JsValue> {
        let data = parse_data(&data)?;
        let today = today_or_now(today)?;
        self.inner.typst_source(&Options { data: data.as_ref(), today, security: self.security, ..Default::default() }).map_err(js_err)
    }

    /// Extract rendered plain text per page (`string[]`).
    #[wasm_bindgen(js_name = extractText)]
    pub fn extract_text(&self, data: JsValue, today: Option<String>) -> Result<Array, JsValue> {
        let data = parse_data(&data)?;
        let today = today_or_now(today)?;
        self.inner.extract_text(&Options { data: data.as_ref(), today, security: self.security, ..Default::default() }).map(strings_to_js_array).map_err(js_err)
    }

    /// Return structured metadata for all declared `props:`.
    pub fn props(&self) -> JsValue {
        json_to_js(&self.inner.props_json())
    }

    /// Export a JSON Schema (Draft 2020-12) describing the project's expected data object.
    #[wasm_bindgen(js_name = propsSchema)]
    pub fn props_schema(&self) -> JsValue {
        json_to_js(&self.inner.props_json_schema())
    }

    /// Return parsed default data from `data:` in frontmatter, or `null`.
    #[wasm_bindgen(js_name = defaultData)]
    pub fn default_data(&self) -> JsValue {
        match self.inner.default_data() {
            Some(d) => json_to_js(d),
            None => JsValue::NULL,
        }
    }
}

fn run_pdf(project: Project, data: &JsValue, today: Option<String>) -> Result<Vec<u8>, JsValue> {
    let data = parse_data(data)?;
    let today = today_or_now(today)?;
    let opts = Options { data: data.as_ref(), today, ..Default::default() };
    project.render(&opts).map(|o| o.pdf).map_err(js_err)
}

fn run_svg(project: Project, data: &JsValue, today: Option<String>) -> Result<Array, JsValue> {
    let data = parse_data(data)?;
    let today = today_or_now(today)?;
    let opts = Options { data: data.as_ref(), today, ..Default::default() };
    project.render_svg(&opts).map(|o| strings_to_js_array(o.pages)).map_err(js_err)
}

/// Render project files (Object or Map: `path -> string | Uint8Array`) + JSON data -> PDF.
#[wasm_bindgen]
pub fn render(files: JsValue, data: JsValue, today: Option<String>) -> Result<Vec<u8>, JsValue> {
    let project = Project::from_files(collect_files(&files)).map_err(|e| js_err(vec![e]))?;
    run_pdf(project, &data, today)
}

/// Render a single `.ppr` source -> PDF.
#[wasm_bindgen(js_name = renderSource)]
pub fn render_source(source: &str, data: JsValue, today: Option<String>) -> Result<Vec<u8>, JsValue> {
    run_pdf(Project::from_source(source), &data, today)
}

/// Render a packed `.papyros` archive -> PDF.
#[wasm_bindgen(js_name = renderZip)]
pub fn render_zip(bytes: &[u8], data: JsValue, today: Option<String>) -> Result<Vec<u8>, JsValue> {
    let project = Project::from_zip(bytes).map_err(|e| js_err(vec![e]))?;
    run_pdf(project, &data, today)
}

/// Render project files + JSON data -> SVG pages (`string[]`).
#[wasm_bindgen(js_name = renderSvg)]
pub fn render_svg(files: JsValue, data: JsValue, today: Option<String>) -> Result<Array, JsValue> {
    let project = Project::from_files(collect_files(&files)).map_err(|e| js_err(vec![e]))?;
    run_svg(project, &data, today)
}

/// Render a single `.ppr` source -> SVG pages (`string[]`).
#[wasm_bindgen(js_name = renderSourceSvg)]
pub fn render_source_svg(source: &str, data: JsValue, today: Option<String>) -> Result<Array, JsValue> {
    run_svg(Project::from_source(source), &data, today)
}

/// Render a packed `.papyros` archive -> SVG pages (`string[]`).
#[wasm_bindgen(js_name = renderZipSvg)]
pub fn render_zip_svg(bytes: &[u8], data: JsValue, today: Option<String>) -> Result<Array, JsValue> {
    let project = Project::from_zip(bytes).map_err(|e| js_err(vec![e]))?;
    run_svg(project, &data, today)
}

/// Validate project files and return `{ ok: boolean, diagnostics: Diagnostic[] }`.
#[wasm_bindgen]
pub fn check(files: JsValue, data: JsValue, today: Option<String>) -> Result<JsValue, JsValue> {
    let project = match Project::from_files(collect_files(&files)) {
        Ok(p) => p,
        Err(e) => return Ok(json_to_js(&check_result_json(false, &[e]))),
    };
    let data = parse_data(&data)?;
    let today = today_or_now(today)?;
    let opts = Options { data: data.as_ref(), today, ..Default::default() };
    let res = match project.check(&opts) {
        Ok(warnings) => check_result_json(true, &warnings),
        Err(errors) => check_result_json(false, &errors),
    };
    Ok(json_to_js(&res))
}

/// Return structured prop metadata for a project.
#[wasm_bindgen]
pub fn props(files: JsValue) -> Result<JsValue, JsValue> {
    let project = Project::from_files(collect_files(&files)).map_err(|e| js_err(vec![e]))?;
    Ok(json_to_js(&project.props_json().map_err(js_err)?))
}

/// Export JSON Schema (Draft 2020-12) for a project's declared `props:`.
#[wasm_bindgen(js_name = propsSchema)]
pub fn props_schema(files: JsValue) -> Result<JsValue, JsValue> {
    let project = Project::from_files(collect_files(&files)).map_err(|e| js_err(vec![e]))?;
    Ok(json_to_js(&project.props_json_schema().map_err(js_err)?))
}

/// Generate intermediate Typst source (for debugging).
#[wasm_bindgen(js_name = typstSource)]
pub fn typst_source(files: JsValue, data: JsValue) -> Result<String, JsValue> {
    let project = Project::from_files(collect_files(&files)).map_err(|e| js_err(vec![e]))?;
    let data = parse_data(&data)?;
    project.typst_source(&Options { data: data.as_ref(), today: None , ..Default::default() }).map_err(js_err)
}

/// Format a `.ppr` source document canonically.
#[wasm_bindgen(js_name = formatSource)]
pub fn format_source(source: &str) -> String {
    papyros::fmt::format_source(source)
}

/// Generate standalone ZUGFeRD 2.3 / Factur-X / XRechnung 3.0 XML from an invoice JSON string or object.
#[wasm_bindgen(js_name = zugferdXml)]
pub fn zugferd_xml_js(invoice: JsValue) -> Result<String, JsValue> {
    let data = parse_data(&invoice)?.ok_or_else(|| js_single_err("zugferdXml: invoice object required"))?;
    papyros::zugferd_xml(&data).map_err(js_single_err)
}

#[wasm_bindgen]
pub fn version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}
