//! Regressionstests für alle 8 Punkte aus `feedback.md` (Papyros 0.0.2).

use papyros::{Options, Project, SecurityPolicy, parse_json};

fn render_text(src: &str, json: Option<&str>) -> String {
    let p = Project::from_source(src);
    let data = json.map(|d| parse_json(d).unwrap());
    let opts = Options {
        data: data.as_ref(),
        today: Some((2026, 12, 14)),
        security: SecurityPolicy::strict(),
        ..Default::default()
    };
    let warnings = p.check(&opts).unwrap_or_else(|errs| {
        panic!("strict check Fehler:\n{}", errs.iter().map(|d| d.to_string()).collect::<Vec<_>>().join("\n"))
    });
    assert!(
        warnings.is_empty(),
        "strict check Warnungen:\n{}",
        warnings.iter().map(|d| d.to_string()).collect::<Vec<_>>().join("\n")
    );
    p.extract_text(&opts).unwrap().join("\n")
}

// ── 1. din5008-invoice / bank-details: kein Text-Überlapp bei girocode={true} ──

#[test]
fn issue1_bank_details_girocode_kein_width_100_in_auto_spalte() {
    let src = r##"---
use: std/norm/din5008-invoice
props:
  invoice: object
---
<din5008-invoice
  sender={invoice.sender}
  customer={invoice.customer}
  number={invoice.number}
  date="2026-12-14"
  due_days={14}
  items={invoice.items}
  girocode={true}
/>
"##;
    let data = r##"{
        "invoice": {
            "sender": {
                "name": "Weber Beratung GmbH",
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
            "items": [{ "text": "Beratung", "qty": 2, "price": 150.00 }]
        }
    }"##;
    let p = Project::from_source(src);
    let json = parse_json(data).unwrap();
    let opts = Options {
        data: Some(&json),
        today: Some((2026, 12, 14)),
        security: SecurityPolicy::strict(),
        ..Default::default()
    };
    let text = p.extract_text(&opts).unwrap().join("\n");
    // Zahlungshinweis darf nicht in 1-Wort-Zeilen zerquetscht sein.
    assert!(
        text.contains("Bitte überweisen Sie den Betrag innerhalb von 14 Tagen"),
        "Zahlungshinweis wurde falsch umbrochen:\n{text}"
    );
    assert!(text.contains("GiroCode"), "GiroCode fehlt:\n{text}");
    assert!(text.contains("Weber Beratung GmbH"), "Kontoinhaber fehlt:\n{text}");

    // Auch bei gestyltem Block mit Hintergrund/Padding in einer `auto`-Grid-Spalte darf
    // kein synthetisches `width: 100%` die `1fr`-Spalte zerquetschen.
    let grid = Project::from_source(
        r##"<style>
.row { display: grid; grid-template-columns: 1fr auto; column-gap: 4mm; }
.badge { background: #eef4fa; padding: 2mm; }
</style>
<comp class="row">
  <comp>Langer Fließtext in der linken flexiblen Spalte der nicht in einzelne Wörter zerbrechen darf.</comp>
  <comp class="badge">OK</comp>
</comp>
"##,
    );
    let typst = grid.typst_source(&Options::default()).unwrap();
    // Das `.badge`-Element liegt in der `auto`-Spalte und darf kein `width: 100%` bekommen.
    let badge_line = typst.lines().find(|l| l.contains("fill: std.rgb(\"#eef4fa\")")).expect("badge block");
    assert!(!badge_line.contains("width: 100%"), "auto-Spalte bekam width: 100%: {badge_line}");
    let gtext = grid.extract_text(&Options::default()).unwrap().join("\n");
    assert!(
        gtext.contains("Langer Fließtext in der linken flexiblen Spalte"),
        "1fr-Spalte wurde zerquetscht:\n{gtext}"
    );
}

// ── 2. std/comp/callout + User-Prop `accent_color` & dynamisches `:root` ──

#[test]
fn issue2_callout_mit_user_prop_accent_color_und_dynamischem_root() {
    let src = r##"---
use: std/comp/callout
props:
  accent_color: color = "#1d4e89"
---
<style>
:root { --accent: {accent_color}; }
</style>

<callout title="Hinweis" tone="info">Alles funktioniert sauber.</callout>
"##;
    let text = render_text(src, None);
    assert!(text.contains("Hinweis") && text.contains("Alles funktioniert sauber."), "{text}");

    // Auch mit explizitem Farb-Override aus Daten
    let text2 = render_text(src, Some(r##"{"accent_color": "#0f766e"}"##));
    assert!(text2.contains("Hinweis"), "{text2}");
}

#[test]
fn issue2_dynamisches_root_kollidiert_nicht_mit_gleichnamigem_komponenten_prop() {
    let p = Project::from_files([
        (
            "+document.ppr".into(),
            r##"---
use: box.ppr
props:
  accent_color: color = "#1d4e89"
---
<style>
:root { --accent: {accent_color}; }
</style>
<Box accent_color="#ff0000">Inhalt</Box>
"##
            .as_bytes()
            .to_vec(),
        ),
        (
            "box.ppr".into(),
            r##"---
props:
  accent_color: color = "#000000"
---
<style>
.wrap { border-left: 1mm solid var(--accent); color: {accent_color}; }
</style>
<comp class="wrap"><slot/></comp>
"##
            .as_bytes()
            .to_vec(),
        ),
    ])
    .unwrap();
    let opts = Options { security: SecurityPolicy::strict(), ..Default::default() };
    let text = p.extract_text(&opts).unwrap().join("\n");
    assert!(text.contains("Inhalt"), "{text}");
}

// ── 3. std/comp/letter-footer: `[string]`, `[[string]]` und `{title, lines}` ──

#[test]
fn issue3_letter_footer_akzeptiert_strings_und_spalten_arrays() {
    let src = r##"---
use: std/comp/letter-footer
---
<letter-footer columns={["Firma GmbH\nMusterstr. 1", "Tel. 030 123\nhallo@example.com"]}/>
<letter-footer columns={[["Alpha AG", "Weg 2"], ["IBAN DE89...", "BIC COBADEFFXXX"], []]}/>
<letter-footer columns={[{"title": "Register", "lines": ["HRB 12345", "AG Berlin"]}]}/>
"##;
    let text = render_text(src, None);
    for expected in ["Firma GmbH", "Musterstr. 1", "Alpha AG", "IBAN DE89...", "Register", "HRB 12345"] {
        assert!(text.contains(expected), "fehlt `{expected}`:\n{text}");
    }
}

// ── 4. din5008-b: Absätze in `{#each paragraphs as p}` nicht zusammengeklebt ──

#[test]
fn issue4_each_absaetze_getrennt_und_inline_each_bleibt_inline() {
    let src = r##"---
use: std/norm/din5008-b
props:
  paragraphs: [string] = ["Ihr Antrag wurde bewilligt.", "Etwaige Rückfragen richten Sie bitte an uns."]
  tags: [string] = ["Alpha", "Beta", "Gamma"]
---
<din5008-b sender="Amt · Str. 1 · 10115 Berlin" recipient="Max Muster\nWeg 2\n10115 Berlin" subject="Bescheid" greeting="">
  {#each paragraphs as p}
    {p}

  {/each}

  Tags: {#each tags as t}[{t}] {/each}
</din5008-b>
"##;
    let text = render_text(src, None);
    assert!(
        !text.contains("bewilligt.Etwaige"),
        "Absätze aus {{#each}} dürfen nicht aneinandergeklebt sein:\n{text}"
    );
    assert!(text.contains("Ihr Antrag wurde bewilligt."), "{text}");
    assert!(text.contains("Etwaige Rückfragen richten Sie bitte an uns."), "{text}");
    assert!(text.contains("Tags: [Alpha] [Beta] [Gamma]"), "Inline-{{#each}} kaputt:\n{text}");
}

// ── 5. Frontmatter-YAML: Doppelpunkt in Default-Strings & Inline-Objekten ──

#[test]
fn issue5_frontmatter_defaults_mit_doppelpunkt_und_inline_objekt() {
    let src = r##"---
props:
  signer_name: string = "Im Auftrag: K. Meier"
  website: string = "https://example.com:8443/docs"
  note: string = "Hinweis: Wichtig" # Kommentar am Zeilenende
  sender: object = { name: "Muster GmbH", city: "Berlin" }
  contact: object = {"email": "info@example.com", "label": "Kontakt: Zentrale"}
---
{signer_name} | {website} | {note} | {sender.name} ({sender.city}) | {contact.label}
"##;
    let text = render_text(src, None);
    assert!(text.contains("Im Auftrag: K. Meier"), "{text}");
    assert!(text.contains("https://example.com:8443/docs"), "{text}");
    assert!(text.contains("Hinweis: Wichtig"), "{text}");
    assert!(text.contains("Muster GmbH (Berlin)"), "{text}");
    assert!(text.contains("Kontakt: Zentrale"), "{text}");
}

// ── 6. HTML-Entities in Text-Knoten ──

#[test]
fn issue6_html_entities_in_text_knoten() {
    let src = r##"<comp>&lt;&lt;P&lt;D&lt;&lt;</comp>

A &amp; B &ndash; C &mdash; 10&nbsp;&euro; &#65; &#x3C; R&D \&lt;literal&gt; `&lt;code&gt;`
"##;
    let text = render_text(src, None);
    assert!(text.contains("<<P<D<<"), "Spitze Klammern aus Entities erwartet:\n{text}");
    assert!(text.contains("A & B – C — 10\u{a0}€ A < R&D &lt;literal>"), "Entities falsch decodiert:\n{text}");
    assert!(text.contains("&lt;code&gt;"), "Inline-Code darf Entities nicht decodieren:\n{text}");
}

// ── 7. Inline `<svg>`: `{prop}`-Interpolation (inkl. XML-Escape & `<style>`-Schutz) ──

#[test]
fn issue7_inline_svg_interpoliert_props_und_schuetzt_style_block() {
    let src = r##"---
props:
  bg: color = "#1d4e89"
  seal_label: string = "Amt & Siegel <DE>"
---
<svg viewBox="0 0 160 50" width="50mm" height="16mm">
  <style>.frame { stroke: #111111; fill: none; }</style>
  <rect class="frame" x="1" y="1" width="158" height="48"/>
  <rect x="4" y="4" width="152" height="42" fill="{bg}"/>
  <text x="12" y="30" fill="#ffffff" font-size="12">{seal_label}</text>
</svg>
"##;
    let p = Project::from_source(src);
    let opts = Options { security: SecurityPolicy::strict(), ..Default::default() };
    let typst = p.typst_source(&opts).unwrap();
    assert!(typst.contains("__pp_svg_val((bg))"), "bg nicht interpoliert:\n{typst}");
    assert!(typst.contains("__pp_svg_val((seal_label))"), "seal_label nicht interpoliert:\n{typst}");
    assert!(typst.contains(".frame { stroke: #111111; fill: none; }"), "<style> im SVG wurde verändert:\n{typst}");

    let pdf = p.render(&opts).unwrap().pdf;
    assert!(pdf.starts_with(b"%PDF-"));
    let svgs = p.render_svg(&opts).unwrap();
    assert_eq!(svgs.pages.len(), 1);
    assert!(!svgs.pages[0].contains("{seal_label}"), "Platzhalter wurde wörtlich gerendert:\n{}", svgs.pages[0]);
}

// ── 8. `{#each}` innerhalb von `<tr>` erzeugt echte mehrspaltige Tabelle ──

#[test]
fn issue8_each_in_tr_erzeugt_mehrspaltige_tabelle() {
    let src = r##"---
props:
  headers: [string] = ["SpalteA", "SpalteB", "SpalteC"]
  rows: [[string]] = [["A1", "B1", "C1"], ["A2", "B2", "C2"]]
---
<table>
  <thead repeat>
    <tr>{#each headers as h}<th>{h}</th>{/each}</tr>
  </thead>
  <tbody>
    {#each rows as row}
      <tr>{#each row as cell}<td>{cell}</td>{/each}</tr>
    {/each}
  </tbody>
</table>
"##;
    let p = Project::from_source(src);
    let opts = Options { security: SecurityPolicy::strict(), ..Default::default() };
    let typst = p.typst_source(&opts).unwrap();
    assert!(
        typst.contains("__pp_iter(headers, budget: __pp_budget).len()"),
        "Dynamische Spaltenzahl fehlt im Typst-Code:\n{typst}"
    );
    let text = p.extract_text(&opts).unwrap().join("\n");
    for s in ["SpalteA", "SpalteB", "SpalteC", "A1", "B1", "C1", "A2", "B2", "C2"] {
        assert!(text.contains(s), "Zelle `{s}` fehlt:\n{text}");
    }
    // In einer 3-spaltigen Tabelle stehen die 3 Kopfzellen in einer gemeinsamen Zeile (also
    // enthält eine Textzeile oder die SVG-Ausgabe alle drei Spalten nebeneinander, nicht 9 Zeilen).
    let lines: Vec<&str> = text.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    assert!(
        lines.len() <= 4,
        "Tabelle kollabierte in zu viele Zeilen (vermutlich 1 Spalte): {lines:?}"
    );
}

#[test]
fn issue8_each_in_tbody_tr_ohne_thead_und_gemischt_mit_if() {
    let src = r##"---
props:
  show_id: bool = true
  extra: [string] = ["E1", "E2"]
  rows: [[string]] = [["X1", "Y1", "Z1"], ["X2", "Y2", "Z2"]]
---
<table>
  <tbody>
    {#each rows as row}
      <tr>{#each row as cell}<td>{cell}</td>{/each}</tr>
    {/each}
  </tbody>
</table>

<table>
  <thead>
    <tr>{#if show_id}<th>ID</th>{/if}<th>Name</th>{#each extra as e}<th>{e}</th>{/each}</tr>
  </thead>
  <tbody>
    <tr>{#if show_id}<td>1</td>{/if}<td>Test</td>{#each extra as e}<td>{e}-val</td>{/each}</tr>
  </tbody>
</table>
"##;
    let text = render_text(src, None);
    for s in ["X1", "Y1", "Z1", "ID", "Name", "E1", "E2", "E1-val", "E2-val"] {
        assert!(text.contains(s), "fehlt `{s}`:\n{text}");
    }
    let lines: Vec<&str> = text.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    // 2 Zeilen für Tabelle 1 + 2 Zeilen für Tabelle 2 = 4 Zeilen (bei 1-Spalten-Bug wären es 14!).
    assert!(
        lines.len() <= 5,
        "Dynamische Tabellen kollabierten in zu viele Zeilen: {lines:?}"
    );
}
