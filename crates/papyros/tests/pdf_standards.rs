//! Integrationstests für PDF/A-2b, PDF/A-3b, PDF/UA-1 und Tagged PDF
//! über Frontmatter, Rust-API (`Options`) und barrierefreie Codes (`alt`).

use papyros::{Options, PdfStandard, Project};

#[test]
fn pdf_a_2b_und_a_3b_ueber_frontmatter_und_api() {
    let src = r##"---
title: Archivdokument
author: Papyros Test
date: 2026-12-13
lang: de
pdf-standard: a-2b
---
# Langzeitarchivierung

Dieses Dokument wird als **PDF/A-2b** erzeugt.
"##;
    let p = Project::from_source(src);
    let pdf_a2b = p.render(&Options::strict().with_today((2026, 12, 13))).expect("PDF/A-2b muss rendern").pdf;
    assert!(pdf_a2b.starts_with(b"%PDF-1.7"), "PDF/A-2b basiert auf PDF 1.7");
    let raw = String::from_utf8_lossy(&pdf_a2b);
    assert!(raw.contains("pdfaid:part>2</pdfaid:part>") || raw.contains("pdfaid:part=\"2\""), "XMP PDF/A-2 Kennung erwartet");
    assert!(raw.contains("pdfaid:conformance>B</pdfaid:conformance>") || raw.contains("pdfaid:conformance=\"B\""), "XMP Conformance B erwartet");

    // API-Override auf PDF/A-3b
    let opts_a3b = Options::strict().with_today((2026, 12, 13)).with_pdf_standard(PdfStandard::A3b);
    let pdf_a3b = p.render(&opts_a3b).expect("PDF/A-3b muss rendern").pdf;
    let raw3 = String::from_utf8_lossy(&pdf_a3b);
    assert!(raw3.contains("pdfaid:part>3</pdfaid:part>") || raw3.contains("pdfaid:part=\"3\""), "XMP PDF/A-3 Kennung erwartet");
}

#[test]
fn pdf_ua_1_mit_qr_und_barcode_und_tagged_toggle() {
    let src = r##"---
title: Barrierefreies Dokument
author: Papyros
lang: de
pdf-standard: [a-3b, ua-1]
use:
  - std/qr/link
  - std/barcode/ean13
  - std/matrix/datamatrix
---
# Barrierefreier Beleg

Alle eingebetteten Codes besitzen einen Alternativtext für Screenreader.

<link url="https://papyros.dev" label="Papyros Website" size="24mm"/>
<ean13 value="400638133393"/>
<datamatrix value="BELEG-2026-01" label="Sendungscode"/>
"##;
    let p = Project::from_source(src);
    let pdf = p.render(&Options::strict().with_today((2026, 12, 13))).expect("PDF/A-3b + PDF/UA-1 muss rendern").pdf;
    let raw = String::from_utf8_lossy(&pdf);
    assert!(raw.contains("pdfuaid:part>1</pdfuaid:part>") || raw.contains("pdfuaid:part=\"1\""), "XMP PDF/UA-1 Kennung erwartet");
    assert!(raw.contains("pdfaid:part>3</pdfaid:part>") || raw.contains("pdfaid:part=\"3\""), "XMP PDF/A-3 Kennung erwartet");
    assert!(raw.contains("/StructTreeRoot"), "Tagged PDF Strukturbaum erwartet");

    // `tagged: false` entfernt den Strukturbaum bei normalem PDF 1.7
    let plain = Project::from_source("---\ntitle: Untag\ntagged: false\n---\nHallo Welt.\n");
    let untagged = plain.render(&Options::strict()).expect("untagged PDF").pdf;
    let raw_u = String::from_utf8_lossy(&untagged);
    assert!(!raw_u.contains("/StructTreeRoot"), "untagged PDF darf kein /StructTreeRoot enthalten");
}

#[test]
fn pdf_ua_1_verlangt_titel_und_meldet_klaren_fehler() {
    let src = "---\nlang: de\npdf-standard: ua-1\n---\nKein Titel vorhanden.\n";
    let p = Project::from_source(src);
    let err = p.render(&Options::strict()).err().expect("PDF/UA-1 ohne Titel muss fehlschlagen");
    let msg = err.iter().map(|d| d.to_string()).collect::<Vec<_>>().join("\n");
    assert!(msg.to_lowercase().contains("title"), "Fehlermeldung sollte fehlenden Titel nennen: {msg}");
}

#[test]
fn ungueltiger_pdf_standard_im_frontmatter_wird_abgelehnt() {
    let src = "---\npdf-standard: pdf-99x\n---\nHallo.\n";
    let p = Project::from_source(src);
    let err = p.render(&Options::strict()).err().expect("ungültiger PDF-Standard muss fehlschlagen");
    let msg = err.iter().map(|d| d.to_string()).collect::<Vec<_>>().join("\n");
    assert!(msg.contains("pdf-99x"), "{msg}");
}
