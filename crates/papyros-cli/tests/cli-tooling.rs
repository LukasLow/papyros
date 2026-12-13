//! Integration tests for `papyros schema`, `papyros fmt`, and `papyros lsp`.

use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

const BIN: &str = env!("CARGO_BIN_EXE_papyros");

fn tmp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("papyros-cli-tooling-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn cli_schema_exports_valid_json_schema() {
    let w = tmp_dir("schema");
    let doc = w.join("+document.prs");
    std::fs::write(&doc, "---\ntitle: Order\nprops:\n  id: string\n  total: number = 0\n---\n# Order {id}\n").unwrap();

    let out = Command::new(BIN).args(["schema", w.to_str().unwrap()]).output().unwrap();
    assert!(out.status.success(), "schema failed: {}", String::from_utf8_lossy(&out.stderr));
    let stdout = String::from_utf8_lossy(&out.stdout);
    let json = akku::json::parse(&stdout).expect("valid JSON output");
    let obj = json.as_object().unwrap();
    assert_eq!(obj["title"].as_str(), Some("Order"));
    assert_eq!(obj["required"].as_array().unwrap()[0].as_str(), Some("id"));
    let _ = std::fs::remove_dir_all(&w);
}

#[test]
fn cli_fmt_and_fmt_check_work_on_project() {
    let w = tmp_dir("fmt");
    let doc = w.join("+document.prs");
    std::fs::write(&doc, "---\n---\n<style>\n.a{color:red}\n</style>\n<A4>\n# Hi\n</A4>\n").unwrap();

    // --check fails on unformatted file
    let check1 = Command::new(BIN).args(["fmt", w.to_str().unwrap(), "--check"]).output().unwrap();
    assert!(!check1.status.success(), "fmt --check should fail before formatting");

    // fmt formats in place
    let run = Command::new(BIN).args(["fmt", w.to_str().unwrap()]).output().unwrap();
    assert!(run.status.success(), "fmt failed: {}", String::from_utf8_lossy(&run.stderr));

    // --check now passes
    let check2 = Command::new(BIN).args(["fmt", w.to_str().unwrap(), "--check"]).output().unwrap();
    assert!(check2.status.success(), "fmt --check should pass after formatting: {}", String::from_utf8_lossy(&check2.stderr));

    let formatted = std::fs::read_to_string(&doc).unwrap();
    assert!(formatted.contains(".a { color: red; }"));
    assert!(formatted.contains("<A4>\n  # Hi\n</A4>"));
    let _ = std::fs::remove_dir_all(&w);
}

#[test]
fn cli_lsp_responds_to_initialize_and_exits_cleanly() {
    let mut child = Command::new(BIN)
        .arg("lsp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn papyros lsp");

    let init = r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#;
    let shutdown = r#"{"jsonrpc":"2.0","id":2,"method":"shutdown"}"#;
    let exit = r#"{"jsonrpc":"2.0","method":"exit"}"#;
    let payload = format!(
        "Content-Length: {}\r\n\r\n{init}Content-Length: {}\r\n\r\n{shutdown}Content-Length: {}\r\n\r\n{exit}",
        init.len(),
        shutdown.len(),
        exit.len()
    );
    child.stdin.take().unwrap().write_all(payload.as_bytes()).unwrap();

    let out = child.wait_with_output().unwrap();
    assert!(out.status.success(), "lsp failed: {}", String::from_utf8_lossy(&out.stderr));
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("\"papyros-lsp\""), "missing serverInfo: {stdout}");
    assert!(stdout.contains("\"completionProvider\""), "missing capabilities: {stdout}");
}
