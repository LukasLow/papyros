//! LSP session loop and request dispatcher.

use std::collections::HashMap;
use std::io::{self, BufRead, Write};
use std::sync::mpsc;
use std::time::Duration;

use akku::json::{Object, Value as Json};

use crate::analysis;
use crate::rpc::{notification, read_message, response_err, response_ok, write_message};

/// Quiet period after the last `didChange` before diagnostics are recomputed.
pub const DEBOUNCE: Duration = Duration::from_millis(200);

/// Stateful LSP server instance (testable in-memory via any `BufRead`/`Write`).
#[derive(Default)]
pub struct Server {
    open_docs: HashMap<String, String>,
    shutdown_requested: bool,
}

impl Server {
    pub fn new() -> Self {
        Self::default()
    }

    /// Serve until `exit` / EOF. Messages are read on a separate thread; `didChange`
    /// notifications only update the document and are **debounced**: diagnostics run once
    /// the client has been quiet for [`DEBOUNCE`], so a burst of keystrokes compiles once
    /// with the latest text instead of once per keystroke (stale versions are skipped).
    pub fn run(&mut self, reader: impl BufRead + Send + 'static, mut writer: impl Write) -> io::Result<()> {
        let (tx, rx) = mpsc::channel::<io::Result<Option<Json>>>();
        std::thread::spawn(move || {
            let mut reader = reader;
            loop {
                let msg = read_message(&mut reader);
                let done = !matches!(msg, Ok(Some(_)));
                if tx.send(msg).is_err() || done {
                    break;
                }
            }
        });
        let mut pending: Vec<String> = Vec::new();
        loop {
            let next = if pending.is_empty() {
                rx.recv().map_err(|_| mpsc::RecvTimeoutError::Disconnected)
            } else {
                rx.recv_timeout(DEBOUNCE)
            };
            let msg = match next {
                Ok(Ok(Some(msg))) => msg,
                Ok(Ok(None)) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
                Ok(Err(e)) => {
                    self.flush_pending(&mut pending, &mut writer)?;
                    return Err(e);
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    self.flush_pending(&mut pending, &mut writer)?;
                    continue;
                }
            };
            let method = msg.as_object().and_then(|o| o.get("method")).and_then(Json::as_str).unwrap_or("");
            if method == "textDocument/didChange" {
                if let Some(uri) = self.apply_change(msg.as_object().and_then(|o| o.get("params")))
                    && !pending.contains(&uri)
                {
                    pending.push(uri);
                }
                continue;
            }
            if method == "$/cancelRequest" {
                continue;
            }
            // Everything else sees the latest state: publish outstanding diagnostics first.
            self.flush_pending(&mut pending, &mut writer)?;
            for out in self.handle_message(&msg) {
                write_message(&mut writer, &out)?;
            }
            if self.is_exit(&msg) {
                return Ok(());
            }
        }
        self.flush_pending(&mut pending, &mut writer)
    }

    fn flush_pending(&mut self, pending: &mut Vec<String>, writer: &mut impl Write) -> io::Result<()> {
        for uri in pending.drain(..) {
            if self.open_docs.contains_key(&uri) {
                write_message(writer, &publish_diagnostics(&uri, analysis::diagnose(&uri, &self.open_docs)))?;
            }
        }
        Ok(())
    }

    fn is_exit(&self, msg: &Json) -> bool {
        msg.as_object()
            .and_then(|o| o.get("method"))
            .and_then(Json::as_str)
            == Some("exit")
    }

    /// Process one incoming JSON-RPC message and return zero or more outgoing messages.
    pub fn handle_message(&mut self, msg: &Json) -> Vec<Json> {
        let Some(obj) = msg.as_object() else {
            return vec![];
        };
        let id = obj.get("id").cloned();
        let method = obj.get("method").and_then(Json::as_str).unwrap_or("");
        let params = obj.get("params");

        match method {
            "initialize" => {
                let Some(id) = id else { return vec![] };
                vec![response_ok(id, initialize_result())]
            }
            "initialized" => vec![],
            "shutdown" => {
                self.shutdown_requested = true;
                id.map_or_else(Vec::new, |id| vec![response_ok(id, Json::Null)])
            }
            "exit" => vec![],
            "textDocument/didOpen" => self.on_did_open(params),
            "textDocument/didChange" => self.on_did_change(params),
            "textDocument/didSave" => self.on_did_save(params),
            "textDocument/didClose" => self.on_did_close(params),
            "textDocument/completion" => {
                let Some(id) = id else { return vec![] };
                let items = self
                    .extract_position(params)
                    .map(|(uri, line, ch)| analysis::completions(&uri, line, ch, &self.open_docs))
                    .unwrap_or_default();
                vec![response_ok(id, Json::Array(items))]
            }
            "textDocument/hover" => {
                let Some(id) = id else { return vec![] };
                let res = self
                    .extract_position(params)
                    .and_then(|(uri, line, ch)| analysis::hover(&uri, line, ch, &self.open_docs))
                    .unwrap_or(Json::Null);
                vec![response_ok(id, res)]
            }
            "textDocument/definition" => {
                let Some(id) = id else { return vec![] };
                let res = self
                    .extract_position(params)
                    .and_then(|(uri, line, ch)| analysis::definition(&uri, line, ch, &self.open_docs))
                    .unwrap_or(Json::Null);
                vec![response_ok(id, res)]
            }
            "textDocument/formatting" => {
                let Some(id) = id else { return vec![] };
                let edits = params
                    .and_then(|p| p.as_object())
                    .and_then(|p| p.get("textDocument"))
                    .and_then(|td| td.as_object())
                    .and_then(|td| td.get("uri"))
                    .and_then(Json::as_str)
                    .map(|uri| analysis::format_document(uri, &self.open_docs))
                    .unwrap_or_default();
                vec![response_ok(id, Json::Array(edits))]
            }
            _ => {
                // Unknown request -> MethodNotFound (-32601); ignore unknown notifications.
                id.map_or_else(Vec::new, |id| vec![response_err(id, -32601, &format!("method not found: {method}"))])
            }
        }
    }

    fn extract_position(&self, params: Option<&Json>) -> Option<(String, usize, usize)> {
        let p = params?.as_object()?;
        let uri = p.get("textDocument")?.as_object()?.get("uri")?.as_str()?.to_string();
        let pos = p.get("position")?.as_object()?;
        let line = pos.get("line")?.as_i64()? as usize;
        let character = pos.get("character")?.as_i64()? as usize;
        Some((uri, line, character))
    }

    fn on_did_open(&mut self, params: Option<&Json>) -> Vec<Json> {
        let Some(td) = params.and_then(Json::as_object).and_then(|p| p.get("textDocument")).and_then(Json::as_object) else {
            return vec![];
        };
        let (Some(uri), Some(text)) = (td.get("uri").and_then(Json::as_str), td.get("text").and_then(Json::as_str)) else {
            return vec![];
        };
        self.open_docs.insert(uri.to_string(), text.to_string());
        vec![publish_diagnostics(uri, analysis::diagnose(uri, &self.open_docs))]
    }

    /// Store the new full text of a `didChange` (full sync) and return the document URI.
    fn apply_change(&mut self, params: Option<&Json>) -> Option<String> {
        let p = params.and_then(Json::as_object)?;
        let uri = p.get("textDocument").and_then(Json::as_object).and_then(|td| td.get("uri")).and_then(Json::as_str)?;
        let changes = p.get("contentChanges").and_then(Json::as_array)?;
        if let Some(last_text) = changes.last().and_then(Json::as_object).and_then(|c| c.get("text")).and_then(Json::as_str) {
            self.open_docs.insert(uri.to_string(), last_text.to_string());
        }
        Some(uri.to_string())
    }

    fn on_did_change(&mut self, params: Option<&Json>) -> Vec<Json> {
        match self.apply_change(params) {
            Some(uri) => vec![publish_diagnostics(&uri, analysis::diagnose(&uri, &self.open_docs))],
            None => vec![],
        }
    }

    fn on_did_save(&mut self, params: Option<&Json>) -> Vec<Json> {
        let Some(p) = params.and_then(Json::as_object) else { return vec![] };
        let Some(uri) = p.get("textDocument").and_then(Json::as_object).and_then(|td| td.get("uri")).and_then(Json::as_str) else {
            return vec![];
        };
        if let Some(text) = p.get("text").and_then(Json::as_str) {
            self.open_docs.insert(uri.to_string(), text.to_string());
        }
        vec![publish_diagnostics(uri, analysis::diagnose(uri, &self.open_docs))]
    }

    fn on_did_close(&mut self, params: Option<&Json>) -> Vec<Json> {
        let Some(uri) = params
            .and_then(Json::as_object)
            .and_then(|p| p.get("textDocument"))
            .and_then(Json::as_object)
            .and_then(|td| td.get("uri"))
            .and_then(Json::as_str)
        else {
            return vec![];
        };
        self.open_docs.remove(uri);
        vec![publish_diagnostics(uri, vec![])]
    }
}

fn publish_diagnostics(uri: &str, diagnostics: Vec<Json>) -> Json {
    let mut params = Object::new();
    params.insert("uri", Json::String(uri.to_string()));
    params.insert("diagnostics", Json::Array(diagnostics));
    notification("textDocument/publishDiagnostics", Json::Object(params))
}

fn initialize_result() -> Json {
    let mut sync = Object::new();
    sync.insert("openClose", Json::Bool(true));
    sync.insert("change", Json::from(1i64)); // Full sync
    sync.insert("save", Json::Bool(true));

    let triggers = ["<", ".", ":", "{", "|", "\"", "/", " "]
        .into_iter()
        .map(|s| Json::String(s.into()))
        .collect();
    let mut completion = Object::new();
    completion.insert("triggerCharacters", Json::Array(triggers));

    let mut caps = Object::new();
    caps.insert("textDocumentSync", Json::Object(sync));
    caps.insert("completionProvider", Json::Object(completion));
    caps.insert("hoverProvider", Json::Bool(true));
    caps.insert("definitionProvider", Json::Bool(true));
    caps.insert("documentFormattingProvider", Json::Bool(true));

    let mut info = Object::new();
    info.insert("name", Json::String("papyros-lsp".into()));
    info.insert("version", Json::String(env!("CARGO_PKG_VERSION").into()));

    let mut result = Object::new();
    result.insert("capabilities", Json::Object(caps));
    result.insert("serverInfo", Json::Object(info));
    Json::Object(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn frame(msg: &str) -> String {
        format!("Content-Length: {}\r\n\r\n{msg}", msg.len())
    }

    #[test]
    fn lsp_lifecycle_diagnostics_completion_hover_and_formatting() {
        let uri = "file:///tmp/papyros-lsp-test/+document.ppr";
        let doc = "---\nuse: std/comp/callout\nprops:\n  customer: { name: string, city: string? }\n  total: number = 10\n---\n<style>\n.hero{color:red;padding:4mm;margin:2mm;background:#fff}\n</style>\n\n<callout title=\"Hi\">\nHello {customer.name} ({total | eur})\n<comp class=\"hero\">Box</comp>\n</callout>\n";

        let mut server = Server::new();

        // 1. Initialize
        let init = akku::json::parse(r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#).unwrap();
        let res = server.handle_message(&init);
        assert_eq!(res.len(), 1);
        assert!(res[0].as_object().unwrap()["result"].as_object().unwrap()["capabilities"].as_object().unwrap()["documentFormattingProvider"].as_bool() == Some(true));

        // 2. didOpen -> clean diagnostics
        let open_params = format!(
            r#"{{"jsonrpc":"2.0","method":"textDocument/didOpen","params":{{"textDocument":{{"uri":"{uri}","text":{}}}}}}}"#,
            akku::json::to_string(&Json::String(doc.into()))
        );
        let diags = server.handle_message(&akku::json::parse(&open_params).unwrap());
        assert_eq!(diags.len(), 1);
        assert_eq!(
            diags[0].as_object().unwrap()["params"].as_object().unwrap()["diagnostics"].as_array().unwrap().len(),
            0,
            "valid doc should have 0 diagnostics: {:?}",
            diags[0]
        );

        // 3. Completion: nested object prop fields after `customer.`
        let comp_req = akku::json::parse(&format!(
            r#"{{"jsonrpc":"2.0","id":2,"method":"textDocument/completion","params":{{"textDocument":{{"uri":"{uri}"}},"position":{{"line":11,"character":16}}}}}}"#
        ))
        .unwrap();
        let comp = server.handle_message(&comp_req);
        let labels: Vec<String> = comp[0].as_object().unwrap()["result"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|i| i.as_object()?.get("label")?.as_str().map(str::to_string))
            .collect();
        assert!(labels.contains(&"name".to_string()) && labels.contains(&"city".to_string()), "got: {labels:?}");

        // 4. Completion: CSS class inside `class="hero"`
        let css_req = akku::json::parse(&format!(
            r#"{{"jsonrpc":"2.0","id":3,"method":"textDocument/completion","params":{{"textDocument":{{"uri":"{uri}"}},"position":{{"line":12,"character":13}}}}}}"#
        ))
        .unwrap();
        let css_comp = server.handle_message(&css_req);
        let css_labels: Vec<String> = css_comp[0].as_object().unwrap()["result"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|i| i.as_object()?.get("label")?.as_str().map(str::to_string))
            .collect();
        assert!(css_labels.contains(&"hero".to_string()), "got: {css_labels:?}");

        // 5. Completion: component attribute props inside `<callout title="Hi">`
        let attr_req = akku::json::parse(&format!(
            r#"{{"jsonrpc":"2.0","id":4,"method":"textDocument/completion","params":{{"textDocument":{{"uri":"{uri}"}},"position":{{"line":10,"character":9}}}}}}"#
        ))
        .unwrap();
        let attr_comp = server.handle_message(&attr_req);
        let attr_labels: Vec<String> = attr_comp[0].as_object().unwrap()["result"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|i| i.as_object()?.get("label")?.as_str().map(str::to_string))
            .collect();
        assert!(attr_labels.contains(&"title".to_string()) && attr_labels.contains(&"tone".to_string()), "got: {attr_labels:?}");

        // 6. Hover over `<callout`
        let hover_req = akku::json::parse(&format!(
            r#"{{"jsonrpc":"2.0","id":5,"method":"textDocument/hover","params":{{"textDocument":{{"uri":"{uri}"}},"position":{{"line":10,"character":3}}}}}}"#
        ))
        .unwrap();
        let hover_res = server.handle_message(&hover_req);
        let md = hover_res[0].as_object().unwrap()["result"].as_object().unwrap()["contents"].as_object().unwrap()["value"]
            .as_str()
            .unwrap();
        assert!(md.contains("Callout") && md.contains("tone"), "hover md: {md}");

        // 7. Formatting formats messy CSS & indents body
        let fmt_req = akku::json::parse(&format!(
            r#"{{"jsonrpc":"2.0","id":6,"method":"textDocument/formatting","params":{{"textDocument":{{"uri":"{uri}"}}}}}}"#
        ))
        .unwrap();
        let fmt_res = server.handle_message(&fmt_req);
        let edits = fmt_res[0].as_object().unwrap()["result"].as_array().unwrap();
        assert_eq!(edits.len(), 1);
        let new_text = edits[0].as_object().unwrap()["newText"].as_str().unwrap();
        assert!(new_text.contains(".hero {\n  color: red;"), "formatted:\n{new_text}");

        // 8. Live diagnostics on broken edit via stdio framing
        let broken = "---\n---\n<UnknownTag/>\n";
        let change_msg = format!(
            r#"{{"jsonrpc":"2.0","method":"textDocument/didChange","params":{{"textDocument":{{"uri":"{uri}"}},"contentChanges":[{{"text":{}}}]}}}}"#,
            akku::json::to_string(&Json::String(broken.into()))
        );
        let stream = format!(
            "{}{}",
            frame(&change_msg),
            frame(r#"{"jsonrpc":"2.0","method":"exit"}"#)
        );
        let mut out = Vec::new();
        server.run(Cursor::new(stream.into_bytes()), &mut out).expect("run succeeds");
        let out_str = String::from_utf8(out).unwrap();
        assert!(out_str.contains("UnknownTag"), "diagnostic missing UnknownTag: {out_str}");
    }

    #[test]
    fn did_change_bursts_are_debounced_to_one_compile_of_the_latest_text() {
        let uri = "file:///tmp/papyros-lsp-debounce/+document.ppr";
        let change = |text: &str| {
            frame(&format!(
                r#"{{"jsonrpc":"2.0","method":"textDocument/didChange","params":{{"textDocument":{{"uri":"{uri}"}},"contentChanges":[{{"text":{}}}]}}}}"#,
                akku::json::to_string(&Json::String(text.into()))
            ))
        };
        let open = frame(&format!(
            r#"{{"jsonrpc":"2.0","method":"textDocument/didOpen","params":{{"textDocument":{{"uri":"{uri}","text":"Hallo"}}}}}}"#
        ));
        let stream = format!(
            "{open}{}{}{}{}",
            change("<FirstBroken/>\n"),
            change("<SecondBroken/>\n"),
            change("<LatestBroken/>\n"),
            frame(r#"{"jsonrpc":"2.0","method":"exit"}"#)
        );
        let mut out = Vec::new();
        Server::new().run(Cursor::new(stream.into_bytes()), &mut out).unwrap();
        let out = String::from_utf8(out).unwrap();
        assert_eq!(out.matches("publishDiagnostics").count(), 2, "didOpen + one debounced compile:\n{out}");
        assert!(out.contains("LatestBroken") && !out.contains("FirstBroken") && !out.contains("SecondBroken"), "{out}");
    }

    #[test]
    fn diagnostic_ranges_point_at_the_quoted_token() {
        use crate::analysis::diagnostic_columns;
        assert_eq!(diagnostic_columns("  Hallo <Unbekannt/> Welt", "unknown element `<Unbekannt>`"), (9, 18));
        assert_eq!(diagnostic_columns("    {kunde.name}", "unknown variable `xyz`"), (4, 16));
        assert_eq!(diagnostic_columns("ä `ö` {wert}", "`wert` is undefined"), (7, 11));
    }

    #[test]
    fn lsp_use_filter_type_completion_and_definition() {
        let dir = std::env::temp_dir().join(format!("papyros-lsp-def-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("comp")).unwrap();
        let card_path = dir.join("comp/card.ppr");
        std::fs::write(&card_path, "---\nprops:\n  heading: string\n---\n# {heading}\n").unwrap();
        let doc_path = dir.join("+document.ppr");
        let doc = r#"---
use:
  - comp/card.ppr
  - std/
props:
  amount: 
---
<Card heading="Hi"/>
{amount | }
"#;
        std::fs::write(&doc_path, doc).unwrap();

        let uri = crate::analysis::path_to_uri(&doc_path);
        let mut server = Server::new();
        let open_msg = akku::json::parse(&format!(
            r#"{{"jsonrpc":"2.0","method":"textDocument/didOpen","params":{{"textDocument":{{"uri":"{uri}","text":{}}}}}}}"#,
            akku::json::to_string(&Json::String(doc.into()))
        ))
        .unwrap();
        server.handle_message(&open_msg);

        // 1. `use:` completion suggests std/ modules and local files
        let req = akku::json::parse(&format!(
            r#"{{"jsonrpc":"2.0","id":10,"method":"textDocument/completion","params":{{"textDocument":{{"uri":"{uri}"}},"position":{{"line":3,"character":8}}}}}}"#
        ))
        .unwrap();
        let res = server.handle_message(&req);
        let labels: Vec<String> = res[0].as_object().unwrap()["result"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|i| i.as_object()?.get("label")?.as_str().map(str::to_string))
            .collect();
        assert!(labels.contains(&"std/paper/a4".to_string()), "missing std/paper/a4: {labels:?}");
        assert!(labels.contains(&"comp/card.ppr".to_string()), "missing comp/card.ppr: {labels:?}");

        // 2. Prop type completion after `amount: `
        let req = akku::json::parse(&format!(
            r#"{{"jsonrpc":"2.0","id":11,"method":"textDocument/completion","params":{{"textDocument":{{"uri":"{uri}"}},"position":{{"line":5,"character":10}}}}}}"#
        ))
        .unwrap();
        let res = server.handle_message(&req);
        let labels: Vec<String> = res[0].as_object().unwrap()["result"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|i| i.as_object()?.get("label")?.as_str().map(str::to_string))
            .collect();
        assert!(labels.contains(&"number".to_string()) && labels.contains(&"string".to_string()), "{labels:?}");

        // 3. Filter completion after `|`
        let req = akku::json::parse(&format!(
            r#"{{"jsonrpc":"2.0","id":12,"method":"textDocument/completion","params":{{"textDocument":{{"uri":"{uri}"}},"position":{{"line":8,"character":10}}}}}}"#
        ))
        .unwrap();
        let res = server.handle_message(&req);
        let labels: Vec<String> = res[0].as_object().unwrap()["result"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|i| i.as_object()?.get("label")?.as_str().map(str::to_string))
            .collect();
        assert!(labels.contains(&"currency".to_string()) && labels.contains(&"date".to_string()), "{labels:?}");

        // 4. Go-to-definition on `<Card` jumps to `comp/card.ppr`
        let req = akku::json::parse(&format!(
            r#"{{"jsonrpc":"2.0","id":13,"method":"textDocument/definition","params":{{"textDocument":{{"uri":"{uri}"}},"position":{{"line":7,"character":2}}}}}}"#
        ))
        .unwrap();
        let res = server.handle_message(&req);
        let def_uri = res[0].as_object().unwrap()["result"].as_object().unwrap()["uri"].as_str().unwrap();
        assert!(def_uri.ends_with("comp/card.ppr"), "got definition uri: {def_uri}");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
