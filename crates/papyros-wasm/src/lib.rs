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

fn js_err(errors: Vec<papyros::Diagnostic>) -> JsError {
    JsError::new(&errors.iter().map(ToString::to_string).collect::<Vec<_>>().join("\n"))
}

fn parse_data(data: Option<String>) -> Result<Option<Json>, JsError> {
    match data {
        Some(d) if !d.trim().is_empty() => papyros::parse_json(&d).map(Some).map_err(|e| js_err(vec![e])),
        _ => Ok(None),
    }
}

/// `"2026-12-06"` → (2026, 12, 6)
fn parse_today(today: Option<String>) -> Option<(i32, u8, u8)> {
    let t = today?;
    let mut p = t.split('-');
    Some((p.next()?.parse().ok()?, p.next()?.parse().ok()?, p.next()?.get(..2)?.parse().ok()?))
}

fn to_bytes(v: &JsValue) -> Vec<u8> {
    match v.as_string() {
        Some(s) => s.into_bytes(),
        None => Uint8Array::new(v).to_vec(),
    }
}

fn collect_files(files: &JsValue) -> Vec<(String, Vec<u8>)> {
    let mut out = vec![];
    if let Some(map) = files.dyn_ref::<Map>() {
        map.for_each(&mut |value, key| {
            if let Some(k) = key.as_string() {
                out.push((k, to_bytes(&value)));
            }
        });
    } else if let Some(obj) = files.dyn_ref::<Object>() {
        for entry in Object::entries(obj).iter() {
            let pair: Array = entry.into();
            if let Some(k) = pair.get(0).as_string() {
                out.push((k, to_bytes(&pair.get(1))));
            }
        }
    }
    out
}

fn run(project: Project, data: Option<String>, today: Option<String>) -> Result<Vec<u8>, JsError> {
    let data = parse_data(data)?;
    let opts = Options { data: data.as_ref(), today: parse_today(today) };
    project.render(&opts).map(|o| o.pdf).map_err(js_err)
}

/// Projekt aus Dateien (Objekt oder Map: Pfad → String | Uint8Array) + JSON-Daten → PDF.
#[wasm_bindgen]
pub fn render(files: JsValue, data: Option<String>, today: Option<String>) -> Result<Vec<u8>, JsError> {
    let project = Project::from_files(collect_files(&files)).map_err(|e| js_err(vec![e]))?;
    run(project, data, today)
}

/// Eine einzelne `.prs`-Quelle → PDF.
#[wasm_bindgen(js_name = renderSource)]
pub fn render_source(source: &str, data: Option<String>, today: Option<String>) -> Result<Vec<u8>, JsError> {
    run(Project::from_source(source), data, today)
}

/// Gepacktes Projekt (`.papyros`-Datei) → PDF.
#[wasm_bindgen(js_name = renderZip)]
pub fn render_zip(bytes: &[u8], data: Option<String>, today: Option<String>) -> Result<Vec<u8>, JsError> {
    let project = Project::from_zip(bytes).map_err(|e| js_err(vec![e]))?;
    run(project, data, today)
}

/// Erzeugten Typst-Code liefern (zum Debuggen).
#[wasm_bindgen(js_name = typstSource)]
pub fn typst_source(files: JsValue, data: Option<String>) -> Result<String, JsError> {
    let project = Project::from_files(collect_files(&files)).map_err(|e| js_err(vec![e]))?;
    let data = parse_data(data)?;
    project.typst_source(&Options { data: data.as_ref(), today: None }).map_err(js_err)
}

#[wasm_bindgen]
pub fn version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}
