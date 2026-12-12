//! papyros für JavaScript (WebAssembly).
//!
//! ```js
//! import init, { render, renderSource, renderZip } from "./pkg/papyros_wasm.js";
//! await init();
//! const pdf = render({ "+document.prs": "# Hallo {name}" }, JSON.stringify({ name: "Welt" }));
//! // pdf: Uint8Array
//! ```

use js_sys::{Array, Map, Object, Uint8Array};
use papyros::{Json, Options, Project};
use wasm_bindgen::prelude::*;

/// Von JavaScript übergebene Bytes; `None` bei `null`/`undefined`.
pub(crate) type JsBytes = Option<Vec<u8>>;

fn js_err(errors: Vec<papyros::Diagnostic>) -> JsError {
    JsError::new(&errors.iter().map(ToString::to_string).collect::<Vec<_>>().join("\n"))
}

/// JSON-Daten aus Rohbytes; leer bzw. `null`/`undefined` → keine Daten.
///
/// Reines Rust, damit die Validierung nativ (ohne wasm32) testbar ist.
pub fn decode_data(data: JsBytes) -> Result<Option<Json>, String> {
    let Some(d) = data else { return Ok(None) };
    let d = String::from_utf8(d).map_err(|_| "data: kein gültiges UTF-8".to_string())?;
    if d.trim().is_empty() {
        return Ok(None);
    }
    papyros::parse_json(&d).map(Some).map_err(|e| e.to_string())
}

/// JS-Wert für `data`: JSON-Text (String) oder Bytes (`Uint8Array`); `null`/`undefined` → keine Daten.
fn parse_data(data: &JsValue) -> Result<Option<Json>, JsError> {
    if data.is_null() || data.is_undefined() {
        return Ok(None);
    }
    let bytes = to_bytes(data).ok_or_else(|| JsError::new("data: erwartet JSON-Text (String) oder Uint8Array"))?;
    decode_data(Some(bytes)).map_err(|e| JsError::new(&e))
}

/// `"2026-12-06"` (auch mit Uhrzeit-Suffix) → (2026, 12, 6); leer → kein Datum.
///
/// Ungültige Angaben werden abgelehnt statt still ignoriert, damit JavaScript
/// kein falsches Datum bemerkt.
pub fn parse_today(today: Option<String>) -> Result<Option<(i32, u8, u8)>, String> {
    let Some(t) = today else { return Ok(None) };
    let t = t.trim();
    if t.is_empty() {
        return Ok(None);
    }
    let fehler = || format!("today: ungültiges Datum \"{t}\" – erwartet JJJJ-MM-TT");
    let mut teile = t.split('-');
    // Jahr vollständig, Monat/Tag höchstens zwei Ziffern (Uhrzeit-Suffix bleibt so außen vor).
    let zahlen: Vec<&str> = teile
        .by_ref()
        .take(3)
        .enumerate()
        .map(|(i, teil)| {
            let max = if i == 0 { teil.len() } else { teil.len().min(2) };
            teil.get(..max).unwrap_or("")
        })
        .collect();
    let [jahr, monat, tag] = zahlen[..] else { return Err(fehler()) };
    let jahr: i32 = jahr.parse().map_err(|_| fehler())?;
    let monat: u8 = monat.parse().map_err(|_| fehler())?;
    let tag: u8 = tag.parse().map_err(|_| fehler())?;
    if teile.next().is_some() || !(1..=12).contains(&monat) || !(1..=31).contains(&tag) {
        return Err(fehler());
    }
    Ok(Some((jahr, monat, tag)))
}

/// Text direkt zu Bytes – ohne Umweg über eine JS-Kopie.
pub fn text_to_bytes(s: &str) -> Vec<u8> {
    s.as_bytes().to_vec()
}

fn to_bytes(v: &JsValue) -> Option<Vec<u8>> {
    if let Some(s) = v.as_string() {
        return Some(s.into_bytes());
    }
    // Nur echte Bytes übernehmen: mit einer Zahl würde `Uint8Array::new` sonst einen
    // beliebig großen Null-Buffer allokieren (`Uint8Array::new(100_000_000)`).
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

fn run(project: Project, data: &JsValue, today: Option<String>) -> Result<Vec<u8>, JsError> {
    let data = parse_data(data)?;
    let today = parse_today(today).map_err(|e| JsError::new(&e))?;
    let opts = Options { data: data.as_ref(), today };
    project.render(&opts).map(|o| o.pdf).map_err(js_err)
}

/// Projekt aus Dateien (Objekt oder Map: Pfad → String | Uint8Array) + JSON-Daten → PDF.
#[wasm_bindgen]
pub fn render(files: JsValue, data: JsValue, today: Option<String>) -> Result<Vec<u8>, JsError> {
    let project = Project::from_files(collect_files(&files)).map_err(|e| js_err(vec![e]))?;
    run(project, &data, today)
}

/// Eine einzelne `.prs`-Quelle → PDF.
#[wasm_bindgen(js_name = renderSource)]
pub fn render_source(source: &str, data: JsValue, today: Option<String>) -> Result<Vec<u8>, JsError> {
    run(Project::from_source(source), &data, today)
}

/// Gepacktes Projekt (`.papyros`-Datei) → PDF.
#[wasm_bindgen(js_name = renderZip)]
pub fn render_zip(bytes: &[u8], data: JsValue, today: Option<String>) -> Result<Vec<u8>, JsError> {
    let project = Project::from_zip(bytes).map_err(|e| js_err(vec![e]))?;
    run(project, &data, today)
}

/// Erzeugten Typst-Code liefern (zum Debuggen).
#[wasm_bindgen(js_name = typstSource)]
pub fn typst_source(files: JsValue, data: JsValue) -> Result<String, JsError> {
    let project = Project::from_files(collect_files(&files)).map_err(|e| js_err(vec![e]))?;
    let data = parse_data(&data)?;
    project.typst_source(&Options { data: data.as_ref(), today: None }).map_err(js_err)
}

#[wasm_bindgen]
pub fn version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}
