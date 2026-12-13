//! Integrationstests für 1D-Barcodes (`std/barcode/*`, `std/comp/barcode`)
//! und 2D-Matrixcodes (`std/matrix/*`, `std/comp/matrix-code`).

use papyros::{Options, Project};

#[test]
fn alle_barcode_komponenten_rendern_im_strict_mode_mit_hri_und_pruefziffer() {
    let src = r##"---
use:
  - std/barcode/barcode
  - std/barcode/ean13
  - std/barcode/ean8
  - std/barcode/code128
  - std/barcode/code39
  - std/barcode/itf
  - std/barcode/isbn
  - std/barcode/issn
---
<style>
:root { --accent: #1d4e89; }
</style>

<barcode value="RE-2026-0042" format="code128" color="var(--accent)" frame="card" label="Rechnung"/>
<ean13 value="400638133393"/>
<ean8 value="9638507"/>
<code128 value="Papyros-128-Test"/>
<code39 value="INV-2026" check_digit={true}/>
<itf value="1001234567890" check_digit={true}/>
<isbn value="3-16-148410-X"/>
<issn value="0378-5955"/>
"##;
    let p = Project::from_source(src);
    let pdf = p.render(&Options::strict()).expect("Barcodes müssen im strict-Mode rendern").pdf;
    assert!(pdf.starts_with(b"%PDF-"));
    let text = p.extract_text(&Options::strict()).unwrap().join("\n");
    assert!(text.contains("4 006381 333931"), "EAN-13 inkl. Prüfziffer 1 erwartet:\n{text}");
    assert!(text.contains("9638 5074"), "EAN-8 inkl. Prüfziffer 4 erwartet:\n{text}");
    assert!(text.contains("ISBN 9783161484100"), "ISBN-10->ISBN-13 HRI erwartet:\n{text}");
    assert!(text.contains("ISSN 0378-5955"), "ISSN HRI erwartet:\n{text}");
    assert!(text.contains("10012345678902"), "ITF-14 inkl. Prüfziffer 2 erwartet:\n{text}");
}

#[test]
fn barcode_lehnt_falsche_ean13_pruefziffer_ab() {
    let src = r##"---
use: std/barcode/ean13
---
<ean13 value="4006381333939"/>
"##;
    let p = Project::from_source(src);
    let err = p.render(&Options::strict()).err().expect("falsche EAN-13-Prüfziffer muss fehlschlagen");
    let msg = err.iter().map(|d| d.to_string()).collect::<Vec<_>>().join("\n");
    assert!(msg.contains("EAN-13") && msg.contains("check digit"), "Fehlermeldung erwartet: {msg}");
}

#[test]
fn alle_matrixcode_komponenten_rendern_im_strict_mode() {
    let src = r##"---
use:
  - std/matrix/matrix-code
  - std/matrix/datamatrix
  - std/matrix/gs1-datamatrix
  - std/matrix/aztec
  - std/matrix/pdf417
---
<style>
:root { --accent: #1d4e89; }
</style>

<matrix-code value="POST-DE-10115" format="datamatrix" color="var(--accent)" frame="card" label="DataMatrix"/>
<datamatrix value="Bauteil-SN-4711" size="22mm"/>
<gs1-datamatrix value="010401234567890117261231^121SER9988" label="GS1 Pharma"/>
<aztec value="DB-TICKET-BERLIN-MUENCHEN-2026" size="28mm" frame="badge" label="Ticket"/>
<pdf417 value="DHL-VERSAND-2026-99887766" width="60mm" label="Versandlabel"/>
"##;
    let p = Project::from_source(src);
    let pdf = p.render(&Options::strict()).expect("Matrixcodes müssen im strict-Mode rendern").pdf;
    assert!(pdf.starts_with(b"%PDF-"));
    let text = p.extract_text(&Options::strict()).unwrap().join("\n");
    assert!(text.contains("DataMatrix") && text.contains("GS1 Pharma") && text.contains("Ticket") && text.contains("Versandlabel"), "{text}");
}
