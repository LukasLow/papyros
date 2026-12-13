//! Native tests for `papyros-wasm` helpers (structured diagnostics, data/date parsing, schema/SVG/Prepared).

use papyros::{Diagnostic, Json, Options, Project};
use papyros_wasm::{check_result_json, decode_data, diagnostics_to_json, parse_security_json, parse_today, text_to_bytes};

#[test]
fn structured_diagnostics_json_preserves_fields() {
    let err = Diagnostic::error("unknown component <Logo>")
        .at("+document.ppr", 4)
        .hint("did you mean <Icon>?");
    let warn = Diagnostic::warning("unused data field `foo`").in_file("+document.ppr");

    let json = diagnostics_to_json(&[err, warn]);
    let arr = json.as_array().expect("diagnostics array");
    assert_eq!(arr.len(), 2);

    let first = arr[0].as_object().unwrap();
    assert_eq!(first["severity"].as_str(), Some("error"));
    assert_eq!(first["file"].as_str(), Some("+document.ppr"));
    assert_eq!(first["line"].as_i64(), Some(4));
    assert_eq!(first["message"].as_str(), Some("unknown component <Logo>"));
    assert_eq!(first["hints"].as_array().unwrap()[0].as_str(), Some("did you mean <Icon>?"));

    let second = arr[1].as_object().unwrap();
    assert_eq!(second["severity"].as_str(), Some("warning"));
    assert_eq!(second["file"].as_str(), Some("+document.ppr"));
    assert_eq!(second["line"], Json::Null);
}

#[test]
fn check_result_json_wraps_ok_and_diagnostics() {
    let warn = Diagnostic::warning("extra field");
    let ok = check_result_json(true, &[warn]);
    assert_eq!(ok.as_object().unwrap()["ok"].as_bool(), Some(true));
    assert_eq!(ok.as_object().unwrap()["diagnostics"].as_array().unwrap().len(), 1);

    let err = Diagnostic::error("broken");
    let fail = check_result_json(false, &[err]);
    assert_eq!(fail.as_object().unwrap()["ok"].as_bool(), Some(false));
    assert_eq!(fail.as_object().unwrap()["diagnostics"].as_array().unwrap().len(), 1);
}

#[test]
fn owned_prepared_renders_pdf_svg_and_schema() {
    let src = "---\ntitle: Batch Card\nprops:\n  name: string\n---\n# Hello {name}\n";
    let prepared = Project::from_source(src).into_prepared().expect("into_prepared succeeds");

    let schema = prepared.props_json_schema();
    assert_eq!(schema.as_object().unwrap()["title"].as_str(), Some("Batch Card"));

    let d1 = decode_data(Some(text_to_bytes(r#"{"name":"Alice"}"#))).unwrap();
    let d2 = decode_data(Some(text_to_bytes(r#"{"name":"Bob"}"#))).unwrap();
    let today = parse_today(Some("2026-12-06".into())).unwrap();

    let pdf1 = prepared.render(&Options { data: d1.as_ref(), today, ..Default::default() }).expect("pdf render");
    assert!(pdf1.pdf.starts_with(b"%PDF"));

    let svg2 = prepared.render_svg(&Options { data: d2.as_ref(), today, ..Default::default() }).expect("svg render");
    assert_eq!(svg2.pages.len(), 1);
    assert!(svg2.pages[0].contains("<svg"));
}

#[test]
fn parse_security_json_supports_easy_safe_mode_and_fine_grained_overrides() {
    let easy = papyros::parse_json(r#"{"safeMode": true}"#).unwrap();
    assert_eq!(parse_security_json(&easy).unwrap(), papyros::SecurityPolicy::sandbox());

    let custom = papyros::parse_json(
        r#"{"preset": "sandbox", "typst": "deny-all", "maxPages": 25, "maxLoopIterations": null, "allowMathCode": true}"#,
    )
    .unwrap();
    let policy = parse_security_json(&custom).unwrap();
    assert_eq!(policy.typst, papyros::TypstPolicy::DenyAll);
    assert_eq!(policy.max_pages, Some(25));
    assert_eq!(policy.max_loop_iterations, None);
    assert!(policy.allow_math_code);
    assert!(policy.block_source_reads);

    let bad = papyros::parse_json(r#"{"typst": "bogus"}"#).unwrap();
    assert!(parse_security_json(&bad).is_err());
}

#[test]
fn parse_pdf_standards_json_akzeptiert_strings_und_arrays() {
    use papyros::PdfStandard;
    let s = papyros::parse_json("\"a-3b, ua-1\"").unwrap();
    assert_eq!(papyros_wasm::parse_pdf_standards_json(&s).unwrap(), vec![PdfStandard::A3b, PdfStandard::Ua1]);
    let arr = papyros::parse_json("[\"PDF/A-2b\", \"PDF/UA-1\"]").unwrap();
    assert_eq!(papyros_wasm::parse_pdf_standards_json(&arr).unwrap(), vec![PdfStandard::A2b, PdfStandard::Ua1]);
    let bad = papyros::parse_json("\"unknown-std\"").unwrap();
    assert!(papyros_wasm::parse_pdf_standards_json(&bad).is_err());
}
