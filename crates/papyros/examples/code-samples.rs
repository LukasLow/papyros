//! Writes a set of sample codes as SVG plus `expected.tsv` for external decoder verification.
//!
//! ```sh
//! cargo run -p papyros --example code-samples -- target/code-samples
//! python3 scripts/verify-codes.py target/code-samples
//! ```
//!
//! Every line of `expected.tsv` is `file<TAB>zxing-format<TAB>expected text (escaped)`.

use papyros::{Json, code_svg};

fn main() {
    let out = std::env::args().nth(1).unwrap_or_else(|| "target/code-samples".into());
    std::fs::create_dir_all(&out).expect("create output dir");
    let long: String = (0..400).map(|i| (b'a' + (i % 26) as u8) as char).collect();
    let mixed = "Ticket 12345 Muenchen-Berlin, ICE 1234: Wagen 7/Platz 42a (2. Klasse)!\r\nGueltig: 14.12.2026";

    // (name, kind, params, zxing format, expected text)
    let mut samples: Vec<(String, &str, String, &str, String)> = Vec::new();
    let mut add = |name: &str, kind: &'static str, params: String, fmt: &'static str, expected: &str| {
        samples.push((name.to_string(), kind, params, fmt, expected.to_string()));
    };
    let j = |s: &str| Json::String(s.to_string()).to_string();

    // ── QR ──
    add("qr_m", "qr", format!(r#"{{"value":{},"ecc":"M"}}"#, j("https://example.com/äöü")), "QRCode", "https://example.com/äöü");
    add("qr_num", "qr", format!(r#"{{"value":{},"ecc":"H"}}"#, j("0123456789012345")), "QRCode", "0123456789012345");
    add("qr_mixed", "qr", format!(r#"{{"value":{},"ecc":"L"}}"#, j("INV-2026-0042 1234567890123456 https://x.de")), "QRCode", "INV-2026-0042 1234567890123456 https://x.de");
    add("qr_big", "qr", format!(r#"{{"value":{},"ecc":"L"}}"#, j(&long.repeat(4))), "QRCode", &long.repeat(4));
    add("qr_logo_L", "qr", format!(r#"{{"value":{},"ecc":"L","has_logo":true,"logo_size":0.3}}"#, j("https://example.com/some/longer/path?x=1")), "QRCode", "https://example.com/some/longer/path?x=1");
    add("qr_logo_max", "qr", format!(r#"{{"value":{},"has_logo":true,"logo_size":0.5,"logo_padding":3}}"#, j("BCD\n002\n1\nSCT\nCOBADEFFXXX\nMax Mustermann\nDE89370400440532013000\nEUR123.45\n\n\nRechnung 2026-042")), "QRCode", "BCD\n002\n1\nSCT\nCOBADEFFXXX\nMax Mustermann\nDE89370400440532013000\nEUR123.45\n\n\nRechnung 2026-042");
    add("qr_utf8", "qr", format!(r#"{{"value":{}}}"#, j("Grüße aus Köln – €")), "QRCode", "Grüße aus Köln – €");

    // ── Aztec ──
    add("az_small", "matrix", format!(r#"{{"format":"aztec","value":{}}}"#, j("HELLO WORLD")), "Aztec", "HELLO WORLD");
    add("az_mixed", "matrix", format!(r#"{{"format":"aztec","value":{}}}"#, j(mixed)), "Aztec", mixed);
    add("az_mid", "matrix", format!(r#"{{"format":"aztec","value":{}}}"#, j(&"Ticket 12345 Muenchen-Berlin ICE 1234 abcdefghij".repeat(2))), "Aztec", &"Ticket 12345 Muenchen-Berlin ICE 1234 abcdefghij".repeat(2));
    add("az_full", "matrix", format!(r#"{{"format":"aztec","value":{}}}"#, j(&long)), "Aztec", &long);
    add("az_huge", "matrix", format!(r#"{{"format":"aztec","value":{}}}"#, j(&long.repeat(3))), "Aztec", &long.repeat(3));
    add("az_umlaut", "matrix", format!(r#"{{"format":"aztec","value":{}}}"#, j("Müller Straße 7 – Grüße")), "Aztec", "Müller Straße 7 – Grüße");
    add("az_digits", "matrix", format!(r#"{{"format":"aztec","value":{}}}"#, j("12345678901234567890, 3.14")), "Aztec", "12345678901234567890, 3.14");
    add("az_rune", "matrix", r#"{"format":"aztec-rune","value":"42"}"#.into(), "Aztec", "042");

    // ── DataMatrix ──
    add("dm_small", "matrix", format!(r#"{{"value":{}}}"#, j("ABC123")), "DataMatrix", "ABC123");
    add("dm_umlaut", "matrix", format!(r#"{{"value":{}}}"#, j("Müller Straße – €")), "DataMatrix", "Müller Straße – €");
    add("dm_big", "matrix", format!(r#"{{"value":{}}}"#, j(&long.repeat(3))), "DataMatrix", &long.repeat(3));
    add("dm_upper", "matrix", format!(r#"{{"value":{}}}"#, j("POST SENDUNG ABCDEFGHIJKLMNOPQRSTUVWXYZ 0123456789")), "DataMatrix", "POST SENDUNG ABCDEFGHIJKLMNOPQRSTUVWXYZ 0123456789");
    add("dm_rect", "matrix", format!(r#"{{"value":{},"shape":"rect"}}"#, j("LOT 2026-12 EXP")), "DataMatrix", "LOT 2026-12 EXP");
    add("dm_dmre", "matrix", format!(r#"{{"value":{},"shape":"dmre"}}"#, j("DMRE-RECTANGULAR-EXTENSION-0123456789")), "DataMatrix", "DMRE-RECTANGULAR-EXTENSION-0123456789");
    add("dm_gs1", "matrix", format!(r#"{{"format":"gs1-datamatrix","value":{}}}"#, j("(01)04012345678901(17)261231(10)ABC123(21)SER9988")), "DataMatrix", "]d201040123456789011726123110ABC123\u{1d}21SER9988");

    // ── PDF417 ──
    add("pdf_small", "matrix", format!(r#"{{"format":"pdf417","value":{}}}"#, j("Hello PDF417")), "PDF417", "Hello PDF417");
    add("pdf_text", "matrix", format!(r#"{{"format":"pdf417","value":{}}}"#, j(mixed)), "PDF417", mixed);
    add("pdf_num", "matrix", format!(r#"{{"format":"pdf417","value":{}}}"#, j("0012345678901234567890123456789012345678901234")), "PDF417", "0012345678901234567890123456789012345678901234");
    add("pdf_big", "matrix", format!(r#"{{"format":"pdf417","value":{}}}"#, j(&long)), "PDF417", &long);
    add("pdf_umlaut", "matrix", format!(r#"{{"format":"pdf417","value":{}}}"#, j("Müller Straße – €")), "PDF417", "Müller Straße – €");

    // ── 1D barcodes ──
    add("c128", "barcode", format!(r#"{{"format":"code128","value":{}}}"#, j("Hello-128 abc")), "Code128", "Hello-128 abc");
    add("c128num", "barcode", format!(r#"{{"format":"code128","value":{}}}"#, j("1234567890123")), "Code128", "1234567890123");
    add("gs1_128", "barcode", format!(r#"{{"format":"gs1-128","value":{}}}"#, j("(00)340123450000000017")), "Code128", "]C100340123450000000017");
    add("gs1_128_multi", "barcode", format!(r#"{{"format":"gs1-128","value":{}}}"#, j("(01)04012345678901(10)LOT42(17)261231")), "Code128", "]C1010401234567890110LOT42\u{1d}17261231");
    add("ean13", "barcode", format!(r#"{{"format":"ean13","value":{}}}"#, j("400638133393")), "EAN13", "4006381333931");
    add("ean13_addon", "barcode", format!(r#"{{"format":"ean13","value":{}}}"#, j("4006381333931 12")), "EAN13", "400638133393112");
    add("ean8", "barcode", format!(r#"{{"format":"ean8","value":{}}}"#, j("9638507")), "EAN8", "96385074");
    add("c39", "barcode", format!(r#"{{"format":"code39","value":{}}}"#, j("CODE-39 TEST")), "Code39", "CODE-39 TEST");
    add("c39_full", "barcode", format!(r#"{{"format":"code39","value":{},"full_ascii":true}}"#, j("Code39 lower+case!")), "Code39", "Code39 lower+case!");
    add("itf", "barcode", format!(r#"{{"format":"itf","value":{},"check_digit":true}}"#, j("1540014128876")), "ITF", "15400141288763");
    add("itf14", "barcode", format!(r#"{{"format":"itf14","value":{}}}"#, j("1540014128876")), "ITF", "15400141288763");
    add("isbn", "barcode", format!(r#"{{"format":"isbn","value":{}}}"#, j("978-3-16-148410-0")), "EAN13", "9783161484100");
    add("isbn_addon", "barcode", format!(r#"{{"format":"isbn","value":{}}}"#, j("978-3-16-148410-0 51999")), "EAN13", "978316148410051999");
    add("issn_addon", "barcode", format!(r#"{{"format":"issn","value":{}}}"#, j("0317-8471 05")), "EAN13", "977031784700105");

    let mut manifest = String::new();
    for (name, kind, params, fmt, expected) in &samples {
        let p = papyros::parse_json(params).unwrap_or_else(|e| panic!("{name}: bad params: {e:?}"));
        match code_svg(kind, &p) {
            Ok(svg) => {
                std::fs::write(format!("{out}/{name}.svg"), svg).expect("write svg");
                let esc = expected.replace('\\', "\\\\").replace('\t', "\\t").replace('\n', "\\n").replace('\r', "\\r").replace('\u{1d}', "\\x1d");
                manifest.push_str(&format!("{name}.svg\t{fmt}\t{esc}\n"));
            }
            Err(e) => eprintln!("{name}: {e}"),
        }
    }
    std::fs::write(format!("{out}/expected.tsv"), manifest).expect("write manifest");
    println!("{} samples written to {out}", samples.len());
}
