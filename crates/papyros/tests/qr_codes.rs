//! Integrationstests für die QR-Code-Standardkomponenten (`std/qr/*`),
//! Styling (Farben, Gradienten, Modul-/Finder-Formen, Rahmen), Logo & `<slot/>`,
//! sowie die optionale GiroCode-Integration in `bank-details` und `din5008-invoice`.

use std::collections::BTreeMap;
use papyros::{Options, Project, SecurityPolicy, parse_json};

fn decode_base64(input: &str) -> Vec<u8> {
    let val = |b: u8| -> Option<u8> {
        match b {
            b'A'..=b'Z' => Some(b - b'A'),
            b'a'..=b'z' => Some(b - b'a' + 26),
            b'0'..=b'9' => Some(b - b'0' + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    };
    let mut out = Vec::new();
    let mut buf = 0u32;
    let mut bits = 0u32;
    for &b in input.as_bytes() {
        if b == b'=' {
            break;
        }
        if let Some(v) = val(b) {
            buf = (buf << 6) | (v as u32);
            bits += 6;
            if bits >= 8 {
                bits -= 8;
                out.push(((buf >> bits) & 0xff) as u8);
            }
        }
    }
    out
}

/// Extrahiert alle von Typst als `data:image/svg+xml;base64,…` eingebetteten SVGs aus einer gerenderten Seite.
fn extract_embedded_svgs(page_svg: &str) -> Vec<String> {
    let prefix = "data:image/svg+xml;base64,";
    let mut out = Vec::new();
    let mut rest = page_svg;
    while let Some(pos) = rest.find(prefix) {
        let start = pos + prefix.len();
        let end = rest[start..].find('"').unwrap_or(rest.len() - start) + start;
        let decoded = decode_base64(&rest[start..end]);
        if let Ok(s) = String::from_utf8(decoded) {
            out.push(s);
        }
        rest = &rest[end..];
    }
    out
}

fn render_strict_svg(p: &Project, data: Option<&str>) -> Vec<String> {
    let json = data.map(|d| parse_json(d).unwrap());
    let opts = Options {
        data: json.as_ref(),
        today: Some((2026, 12, 13)),
        security: SecurityPolicy::strict(),
        ..Default::default()
    };
    match p.render_svg(&opts) {
        Ok(out) => out.pages,
        Err(e) => panic!(
            "Render-Fehler (strict):\n{}",
            e.iter().map(|d| d.to_string()).collect::<Vec<_>>().join("\n")
        ),
    }
}

fn render_strict_pdf(p: &Project, data: Option<&str>) -> Vec<u8> {
    let json = data.map(|d| parse_json(d).unwrap());
    let opts = Options {
        data: json.as_ref(),
        today: Some((2026, 12, 13)),
        security: SecurityPolicy::strict(),
        ..Default::default()
    };
    match p.render(&opts) {
        Ok(out) => out.pdf,
        Err(e) => panic!(
            "PDF-Render-Fehler (strict):\n{}",
            e.iter().map(|d| d.to_string()).collect::<Vec<_>>().join("\n")
        ),
    }
}

#[test]
fn alle_zehn_std_qr_komponenten_rendern_im_strict_mode() {
    let src = r##"---
use:
  - std/qr/qr-code
  - std/qr/link
  - std/qr/girocode
  - std/qr/wifi
  - std/qr/vcard
  - std/qr/email
  - std/qr/phone
  - std/qr/sms
  - std/qr/event
  - std/qr/geo
---
<qr-code value="Hallo Papyros!" size="22mm"/>
<link url="https://papyros.dev" label="Dokumentation" size="22mm"/>
<girocode name="Muster GmbH" iban="DE89370400440532013000" bic="COBADEFFXXX" amount={123.45} reference="RG-2026-001" size="22mm"/>
<wifi ssid="Studio-Gast" password="geheim" auth="WPA" size="22mm"/>
<vcard name="Anna Muster" org="Muster GmbH" email="anna@muster.de" phone="+49 30 123456" url="https://muster.de" size="22mm"/>
<email to="info@muster.de" subject="Anfrage" body="Hallo!" size="22mm"/>
<phone number="+49 30 123456" size="22mm"/>
<sms number="+49 170 9876543" text="Bitte zurückrufen" size="22mm"/>
<event title="Kickoff" start="2026-05-01T10:00" end="2026-05-01T11:30" location="Berlin" size="22mm"/>
<geo lat={52.5200} lon={13.4050} size="22mm"/>
"##;
    let p = Project::from_source(src);
    let pdf = render_strict_pdf(&p, None);
    assert!(pdf.starts_with(b"%PDF-"), "gültiges PDF erwartet");
    let pages = render_strict_svg(&p, None);
    assert!(!pages.is_empty());
    let text = p.extract_text(&Options::strict()).unwrap().join("\n");
    assert!(text.contains("GiroCode"), "GiroCode-Default-Label erwartet:\n{text}");
    assert!(text.contains("Dokumentation"), "Link-Label erwartet:\n{text}");
}

#[test]
fn qr_styling_gradient_theme_token_formen_und_rahmen() {
    let src = r##"---
use: std/qr/qr-code
---
<style>
:root { --accent: #1d4e89; --surface: #f8fafc; --border: #cbd5e1; }
</style>

<qr-code
  value="https://papyros.dev/stylish"
  size="36mm"
  gradient={["#f59e0b", "#1d4e89"]}
  gradient_angle={45}
  eye_color="var(--accent)"
  eye_dot_color="#f59e0b"
  shape="dots"
  eye_style="rounded"
  frame="badge"
  label="Papyros Styled"
/>

<qr-code
  value="https://papyros.dev/classy"
  size="30mm"
  color="var(--accent)"
  shape="classy"
  eye_style="circle"
  frame="card"
  label="Classy Card"
/>
"##;
    let p = Project::from_source(src);
    let pages = render_strict_svg(&p, None);
    assert_eq!(pages.len(), 1);
    let svgs = extract_embedded_svgs(&pages[0]);
    assert_eq!(svgs.len(), 2, "zwei gerenderte QR-SVGs erwartet");
    let first = svgs[0].to_lowercase();
    let second = svgs[1].to_lowercase();
    assert!(first.contains("<lineargradient id=\"g\""), "LinearGradient erwartet:\n{first}");
    assert!(first.contains("#f59e0b") && first.contains("#1d4e89"), "Gelb-Blau-Farbverlauf erwartet:\n{first}");
    assert!(first.contains("<circle "), "Dots-Module erwartet:\n{first}");
    assert!(second.contains("#1d4e89"), "Aufgelöstes Theme-Token var(--accent) erwartet:\n{second}");
    let text = p.extract_text(&Options::strict()).unwrap().join("\n");
    assert!(text.contains("Papyros Styled"), "Label erwartet:\n{text}");
    assert!(text.contains("Classy Card"), "Label erwartet:\n{text}");
}

#[test]
fn qr_mit_logo_bild_und_mit_slot_emblem_im_strict_mode() {
    let logo_svg = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><circle cx="12" cy="12" r="10" fill="#1d4e89"/></svg>"##;
    let doc = br##"---
use: std/qr/qr-code
---
<qr-code
  value="https://papyros.dev/with-logo"
  size="40mm"
  gradient={["#f59e0b", "#1d4e89"]}
  logo="assets/logo.svg"
  logo_shape="circle"
  label="Mit Logo"
/>

<qr-code
  value="https://papyros.dev/with-slot"
  size="40mm"
  color="#1d4e89"
  shape="rounded"
  logo_shape="rounded"
  label="Mit Slot"
>
  <comp style="font-weight: bold; color: #1d4e89; font-size: 9pt;">P</comp>
</qr-code>
"##;
    let mut files = BTreeMap::new();
    files.insert("+document.ppr".into(), doc.to_vec());
    files.insert("assets/logo.svg".into(), logo_svg.to_vec());
    let p = Project::from_files(files).unwrap();

    let pdf = render_strict_pdf(&p, None);
    assert!(pdf.starts_with(b"%PDF-"));
    let pages = render_strict_svg(&p, None);
    assert_eq!(pages.len(), 1);
}

#[test]
fn din5008_invoice_mit_optionalem_girocode_im_strict_mode() {
    let src = r##"---
use: std/norm/din5008-invoice
props:
  invoice: object
---
<din5008-invoice
  sender={invoice.sender}
  customer={invoice.customer}
  number={invoice.number}
  date="2026-12-13"
  items={invoice.items}
  girocode={true}
/>
"##;
    let data = r##"{
        "invoice": {
            "sender": {
                "name": "Muster Studio GmbH",
                "street": "Hauptstr. 1",
                "city": "10115 Berlin",
                "iban": "DE89 3704 0044 0532 0130 00",
                "bic": "COBADEFFXXX",
                "bank": "Commerzbank"
            },
            "customer": {
                "name": "Kunde AG",
                "street": "Marktplatz 5",
                "city": "80331 München"
            },
            "number": "RE-2026-042",
            "items": [
                { "text": "Beratung", "qty": 4, "price": 125.00 },
                { "text": "Design", "qty": 1, "price": 300.00 }
            ]
        }
    }"##;
    let p = Project::from_source(src);
    let pdf = render_strict_pdf(&p, Some(data));
    assert!(pdf.starts_with(b"%PDF-"));

    let json = parse_json(data).unwrap();
    let opts = Options {
        data: Some(&json),
        today: Some((2026, 12, 13)),
        security: SecurityPolicy::strict(),
        ..Default::default()
    };
    let text = p.extract_text(&opts).unwrap().join("\n");
    assert!(text.contains("GiroCode"), "Rechnung mit girocode=true muss GiroCode-Label zeigen:\n{text}");
    assert!(text.contains("DE89 3704 0044 0532 0130 00"), "IBAN muss sichtbar bleiben:\n{text}");
}

#[test]
fn girocode_lehnt_ungueltige_iban_ab() {
    let src = r##"---
use: std/qr/girocode
---
<girocode name="Muster GmbH" iban="DE00370400440532013000" amount={10.0}/>
"##;
    let p = Project::from_source(src);
    let err = p.render(&Options::strict()).err().expect("ungültige IBAN-Prüfziffer muss fehlschlagen");
    let msg = err.iter().map(|d| d.to_string()).collect::<Vec<_>>().join("\n");
    assert!(msg.contains("IBAN") || msg.contains("Prüfziffer") || msg.contains("check"), "Fehlermeldung sollte IBAN nennen: {msg}");
}

#[test]
fn qr_mit_dynamischer_each_schleife_rendert_alle_eintraege() {
    let src = r##"---
use: std/qr/link
props:
  links: [{ url: string, label: string, accent: string }]
---
{#each links as item}
<link url={item.url} label={item.label} color={item.accent} shape="rounded" size="24mm"/>
{/each}
"##;
    let data = r##"{
        "links": [
            { "url": "https://papyros.dev/a", "label": "Alpha", "accent": "#1d4e89" },
            { "url": "https://papyros.dev/b", "label": "Beta", "accent": "#f59e0b" }
        ]
    }"##;
    let p = Project::from_source(src);
    let pages = render_strict_svg(&p, Some(data));
    assert_eq!(pages.len(), 1);
    let svgs = extract_embedded_svgs(&pages[0]);
    assert_eq!(svgs.len(), 2, "zwei eingebettete QR-SVGs erwartet");
    let joined = svgs.join("\n").to_lowercase();
    assert!(joined.contains("#1d4e89") && joined.contains("#f59e0b"), "beide dynamischen Farben erwartet:\n{joined}");
}
