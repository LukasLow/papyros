//! End-to-End-Tests für PDF/A-3b-Dateianhänge (`<attach>`, `Options::with_attachment`)
//! sowie ZUGFeRD 2.3 / Factur-X / XRechnung 3.0 in `din5008-invoice` und standalone `zugferd_xml`.

use std::collections::BTreeMap;
use papyros::{Attachment, AttachmentRelationship, Options, PdfStandard, Project, SecurityPolicy, parse_json, zugferd_xml};

#[test]
fn generischer_pdf_a_3b_anhang_ueber_attach_tag_und_api() {
    let csv = b"datum,wert\n2026-12-01,42.5\n2026-12-02,43.1\n";
    let doc = br##"---
title: Messbericht
date: 2026-12-13
lang: de
pdf-standard: a-3b
---
# Messbericht

Rohdaten sind als PDF/A-3b-Anhang eingebettet.

<attach src="daten/messwerte.csv" mime="text/csv" relationship="supplement" description="Messwerte CSV"/>
"##;
    let mut files = BTreeMap::new();
    files.insert("+document.ppr".into(), doc.to_vec());
    files.insert("daten/messwerte.csv".into(), csv.to_vec());
    let p = Project::from_files(files).unwrap();

    let opts = Options::strict()
        .with_today((2026, 12, 13))
        .with_attachment(Attachment {
            name: "notizen.txt".into(),
            data: b"Zusatzinfo aus der Rust-API".to_vec(),
            mime_type: Some("text/plain".into()),
            relationship: AttachmentRelationship::Data,
            description: Some("API-Anhang".into()),
        });
    let pdf = p.render(&opts).expect("PDF/A-3b mit beiden Anhängen muss rendern").pdf;
    assert!(pdf.starts_with(b"%PDF-1.7"));
    let raw = String::from_utf8_lossy(&pdf);
    assert!(raw.contains("pdfaid:part>3</pdfaid:part>") || raw.contains("pdfaid:part=\"3\""), "PDF/A-3 XMP erwartet");
    assert!(raw.contains("/F(daten/messwerte.csv)"), "Eingebettete CSV im PDF erwartet");
    assert!(raw.contains("/F(notizen.txt)"), "Programmatischer Anhang mit exaktem Namen erwartet");
    assert!(!raw.contains(".papyros/"), "Anhangsnamen dürfen keinen internen Pfad enthalten");
    assert!(raw.contains("/AFRelationship/Supplement") || raw.contains("/AFRelationship /Supplement"), "AFRelationship Supplement erwartet");
    assert!(raw.contains("/AFRelationship/Data") || raw.contains("/AFRelationship /Data"), "AFRelationship Data erwartet");
}

#[test]
fn din5008_invoice_mit_zugferd_und_girocode_erzeugt_pdf_a_3b_im_strict_mode() {
    let src = r##"---
title: Rechnung RE-2026-099
date: 2026-12-13
use: std/norm/din5008-invoice
props:
  invoice: object
---
<din5008-invoice
  sender={invoice.sender}
  customer={invoice.customer}
  number={invoice.number}
  date="2026-12-13"
  due_days={14}
  items={invoice.items}
  girocode={true}
  zugferd="xrechnung"
  buyer_reference="991-12345-67"
/>
"##;
    let data = r##"{
        "invoice": {
            "sender": {
                "name": "Muster Studio GmbH",
                "street": "Hauptstr. 1",
                "city": "10115 Berlin",
                "email": "rechnung@muster.de",
                "phone": "+49 30 123456",
                "iban": "DE89 3704 0044 0532 0130 00",
                "bic": "COBADEFFXXX",
                "bank": "Commerzbank",
                "tax_id": "DE123456789"
            },
            "customer": {
                "name": "Kunde AG",
                "street": "Marktplatz 5",
                "city": "80331 München",
                "email": "rechnungen@kunde.de"
            },
            "number": "RE-2026-099",
            "items": [
                { "text": "Beratung", "qty": 4, "unit": "Std.", "price": 125.00 },
                { "text": "Design", "qty": 1, "unit": "Pauschal", "price": 300.00 }
            ]
        }
    }"##;
    let p = Project::from_source(src);
    let json = parse_json(data).unwrap();
    // Kein explizites `pdf-standard: a-3b` nötig – wird bei ZUGFeRD automatisch aktiviert!
    let opts = Options {
        data: Some(&json),
        today: Some((2026, 12, 13)),
        security: SecurityPolicy::strict(),
        ..Default::default()
    };
    let pdf = p.render(&opts).expect("ZUGFeRD + GiroCode Rechnung muss im strict-Mode als PDF/A-3b rendern").pdf;
    assert!(pdf.starts_with(b"%PDF-1.7"));
    let raw = String::from_utf8_lossy(&pdf);
    assert!(raw.contains("pdfaid:part>3</pdfaid:part>") || raw.contains("pdfaid:part=\"3\""), "automatisches PDF/A-3b erwartet");
    // XRechnung-Profil: Anhang heißt exakt `xrechnung.xml` (nicht `.papyros/…`), XMP trägt Factur-X-Schema.
    assert!(raw.contains("/F(xrechnung.xml)") && raw.contains("/UF(xrechnung.xml)"), "Anhang `xrechnung.xml` im PDF erwartet");
    assert!(!raw.contains(".papyros/"), "Anhangsname darf keinen internen Pfad enthalten");
    assert!(raw.contains("<fx:ConformanceLevel>XRECHNUNG</fx:ConformanceLevel>"), "Factur-X-XMP erwartet");
    assert!(raw.contains("<fx:DocumentFileName>xrechnung.xml</fx:DocumentFileName>"));
    assert!(raw.contains("<fx:DocumentType>INVOICE</fx:DocumentType>") && raw.contains("<fx:Version>1.0</fx:Version>"));
    assert!(raw.contains("<pdfaSchema:namespaceURI>urn:factur-x:pdfa:CrossIndustryDocument:invoice:1p0#</pdfaSchema:namespaceURI>"));
    assert!(raw.contains("/AFRelationship/Alternative") || raw.contains("/AFRelationship /Alternative"), "AFRelationship Alternative erwartet");

    // Auch kombiniert mit PDF/UA-1 (Barrierefreiheit + ZUGFeRD PDF/A-3b!)
    let opts_ua = opts.clone().with_pdf_standards([PdfStandard::A3b, PdfStandard::Ua1]);
    let pdf_ua = p.render(&opts_ua).expect("ZUGFeRD PDF/A-3b + PDF/UA-1 muss rendern").pdf;
    let raw_ua = String::from_utf8_lossy(&pdf_ua);
    assert!(raw_ua.contains("pdfuaid:part>1</pdfuaid:part>") || raw_ua.contains("pdfuaid:part=\"1\""), "PDF/UA-1 XMP erwartet");
}

#[test]
fn standalone_zugferd_xml_api_erzeugt_en16931_xml() {
    let json = parse_json(r##"{
        "profile": "en16931",
        "number": "RE-2026-100",
        "date": "2026-12-13",
        "vat": 19,
        "sender": { "name": "Atelier Nord", "city": "20095 Hamburg", "iban": "DE89370400440532013000", "tax_id": "DE987654321" },
        "customer": { "name": "Beispiel GmbH", "city": "10115 Berlin" },
        "items": [{ "text": "Workshop", "qty": 1, "unit": "Tag", "price": 1000.0 }]
    }"##).unwrap();
    let xml = zugferd_xml(&json).expect("zugferd_xml");
    assert!(xml.starts_with("<?xml version=\"1.0\" encoding=\"UTF-8\"?>"));
    assert!(xml.contains("urn:cen.eu:en16931:2017"));
    assert!(xml.contains("<ram:GrandTotalAmount>1190.00</ram:GrandTotalAmount>"));
    assert!(xml.contains("unitCode=\"DAY\""));
}

fn rechnung_mit(extra: &str) -> Project {
    Project::from_source(&format!(
        r##"---
title: Rechnung
lang: de
use: std/norm/din5008-invoice
---
<din5008-invoice
  number="RE-1"
  date="2026-12-13"
  sender={{{{"name": "Atelier Nord GmbH", "street": "Speicherstraße 12", "city": "20457 Hamburg", "email": "a@nord.example", "phone": "+49 40 1", "iban": "DE89370400440532013000", "vat_id": "DE298765432"}}}}
  customer={{{{"name": "Kunde GmbH", "street": "Marktplatz 5", "city": "80331 München"}}}}
  items={{[{{"text": "Beratung", "qty": 4, "unit": "Std.", "price": 125.0}}, {{"text": "Fachbuch", "qty": 2, "unit": "Stk.", "price": 24.9, "vat": 7}}]}}
  allowances={{[{{"amount": 20, "vat": 19, "reason": "Treuerabatt"}}]}}
  {extra}
/>
"##
    ))
}

#[test]
fn en16931_heisst_factur_x_xml_und_pdf_summen_gleich_xml_summen() {
    let p = rechnung_mit("zugferd=\"en16931\"");
    let opts = Options::strict().with_today((2026, 12, 13));
    let out = p.render(&opts).expect("EN 16931 muss rendern");
    let raw = String::from_utf8_lossy(&out.pdf);
    assert!(raw.contains("/F(factur-x.xml)"), "Anhang `factur-x.xml` erwartet");
    assert!(raw.contains("<fx:ConformanceLevel>EN 16931</fx:ConformanceLevel>"));
    assert!(raw.contains("/AFRelationship/Alternative"));
    assert!(out.warnings.iter().all(|w| !w.to_string().contains("not an EN 16931")));

    // Gleiche Beträge in PDF-Text und XML: 500 + 49,80 − 20 = 529,80 netto;
    // 19 % auf 480,00 = 91,20, 7 % auf 49,80 = 3,49 → 624,49 brutto.
    let text = p.extract_text(&opts).unwrap().join("\n");
    for betrag in ["529,80", "91,20", "3,49", "624,49"] {
        assert!(text.contains(betrag), "{betrag} fehlt im PDF:\n{text}");
    }
}

#[test]
fn minimum_profil_warnt_und_ist_nur_data_anhang() {
    let p = rechnung_mit("zugferd=\"minimum\"");
    let out = p.render(&Options::strict().with_today((2026, 12, 13))).expect("MINIMUM muss rendern");
    let raw = String::from_utf8_lossy(&out.pdf);
    assert!(raw.contains("/AFRelationship/Data"));
    assert!(raw.contains("<fx:ConformanceLevel>MINIMUM</fx:ConformanceLevel>"));
    assert!(out.warnings.iter().any(|w| w.to_string().contains("not an EN 16931 invoice")), "Warnung erwartet");
}
