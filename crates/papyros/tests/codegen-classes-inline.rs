//! Regressionstests für Codegen-Punkte aus `todo.md` (Runde 1, Klassen/Element-CSS):
//! doppelte & leckende `+document.ppr`-Klassen, Inline-Elemente in `std.box` statt
//! `std.block` sowie Tabellen- und Absatz-Element-CSS.

use papyros::{Options, Project};

fn files(list: &[(&str, &str)]) -> Project {
    Project::from_files(list.iter().map(|(k, v)| (k.to_string(), v.as_bytes().to_vec()))).expect("Projekt")
}

/// Erzeugter Typst-Code; Codegen-Fehler als Panik.
fn typst(p: &Project) -> String {
    p.typst_source(&Options::default())
        .unwrap_or_else(|e| panic!("Codegen-Fehler:\n{}", e.iter().map(|d| d.to_string()).collect::<Vec<_>>().join("\n")))
}

fn source_typst(src: &str) -> String {
    typst(&Project::from_source(src))
}

/// Codegen-Fehler einer Quelle (leer, wenn sie durchläuft).
#[allow(dead_code)]
fn errors(src: &str) -> String {
    match Project::from_source(src).typst_source(&Options::default()) {
        Ok(_) => String::new(),
        Err(e) => e.iter().map(|d| d.to_string()).collect::<Vec<_>>().join("\n"),
    }
}

/// Gerenderter Text einer Quelle (eine Seite, Zeilen mit `\n` verbunden).
fn text(src: &str) -> String {
    let p = Project::from_source(src);
    match p.extract_text(&Options::default()) {
        Ok(pages) => pages.join("\n"),
        Err(e) => {
            let code = p.typst_source(&Options::default()).unwrap_or_default();
            panic!("Render-Fehler:\n{}\n--- Typst ---\n{code}", e.iter().map(|d| d.to_string()).collect::<Vec<_>>().join("\n"))
        }
    }
}

fn count(hay: &str, needle: &str) -> usize {
    hay.matches(needle).count()
}

/// y-Positionen der Textzeilen einer Seite aus den SVG-Gruppen (`matrix(1 0 0 -1 x y)`).
fn zeilen_y(src: &str) -> Vec<String> {
    let p = Project::from_source(src);
    let svg = match p.render_svg(&Options::default()) {
        Ok(svg) => svg.pages.into_iter().next().unwrap_or_default(),
        Err(e) => panic!("Render-Fehler:\n{}", e.iter().map(|d| d.to_string()).collect::<Vec<_>>().join("\n")),
    };
    let mut ys: Vec<String> = vec![];
    let (mut depth, mut i) = (0usize, 0usize);
    while i < svg.len() {
        let Some(rest) = svg.get(i..) else {
            i += 1;
            continue;
        };
        if rest.starts_with("</g>") {
            depth = depth.saturating_sub(1);
            i += 4;
            continue;
        }
        if rest.starts_with("<g>") || rest.starts_with("<g ") {
            depth += 1;
            let tag_end = rest.find('>').map_or(rest.len(), |e| e + 1);
            // Nur Textläufe der obersten Ebene tragen Seitenkoordinaten; Kästen
            // (`transform="translate(…)"`) haben eine eigene Gruppe ohne `matrix`.
            if depth == 1 {
                let tag = &rest[..tag_end];
                if let Some(pos) = tag.find("matrix(1 0 0 -1 ")
                    && let Some(end) = tag[pos..].find(')')
                {
                    let numbers = &tag[pos + "matrix(1 0 0 -1 ".len()..pos + end];
                    if let Some(y) = numbers.split_whitespace().nth(1)
                        && !ys.iter().any(|v| v == y)
                    {
                        ys.push(y.to_string());
                    }
                }
            }
            i += tag_end;
            continue;
        }
        i += 1;
    }
    ys
}

// ── Doppelte Anwendung & Leaking von Dokument-Klassen ──────────────

#[test]
fn dokumentklassen_werden_nur_einmal_angewendet() {
    // `entry.rules` landeten gleichzeitig in `global_classes` und in `ctx.file.rules`,
    // dadurch wurden Werfer (`underline`, `rotate`) doppelt angewendet.
    let code = source_typst(
        "<style>\n.gross { font-size: 14pt; text-decoration: underline; transform: rotate(3deg); }\n</style>\n\n\
         <comp class=\"gross\">A</comp>\n",
    );
    assert_eq!(count(&code, "std.underline("), 1, "underline nur einmal:\n{code}");
    assert_eq!(count(&code, "std.rotate(3deg"), 1, "rotate nur einmal:\n{code}");
    assert_eq!(count(&code, "size: 14pt"), 1, "font-size nur einmal:\n{code}");
}

#[test]
fn dokumentklassen_gelten_nicht_in_komponenten() {
    // Klassen aus `<style>` sind datei-lokal: `.rot` im Dokument darf die gleichnamige
    // Klasse einer Komponente nicht überschreiben.
    let p = files(&[
        (
            "+document.ppr",
            "---\nuse: comp/*.ppr\n---\n<style>\n.rot { background: #ff00fe; }\n</style>\n\n<Karte/>\n",
        ),
        ("comp/karte.ppr", "<style>\n.rot { background: #eeeeee; }\n</style>\n\n<comp class=\"rot\">Karte</comp>\n"),
    ]);
    let code = typst(&p);
    assert!(!code.contains("#ff00fe"), "Dokument-Klasse darf nicht in die Komponente lecken:\n{code}");
    assert!(code.contains("#eeeeee"), "die lokale Klasse gilt weiter:\n{code}");
}

#[test]
fn komponentenklassen_gelten_nicht_im_dokument() {
    let p = files(&[
        ("+document.ppr", "---\nuse: comp/*.ppr\n---\n<Karte/>\n\n<comp class=\"lokal\">X</comp>\n"),
        ("comp/karte.ppr", "<style>\n.lokal { color: #ff0000; }\n</style>\n\n<comp class=\"lokal\">Karte</comp>\n"),
    ]);
    let err = match p.typst_source(&Options::default()) {
        Ok(code) => panic!("`lokal` ist nur in der Komponente definiert:\n{code}"),
        Err(e) => e.iter().map(|d| d.to_string()).collect::<Vec<_>>().join("\n"),
    };
    assert!(err.contains("lokal"), "{err}");
}

#[test]
fn dokumentklassen_gelten_in_eingebundenen_dateien() {
    // `<Include>`-Dateien gehören zum Dokument (kein eigener Komponenten-Scope).
    let p = files(&[
        ("+document.ppr", "<style>\n.warn { color: #ff00fe; }\n</style>\n\n<include src=\"kapitel/*.ppr\"/>\n"),
        ("kapitel/01.ppr", "<comp class=\"warn\">Achtung</comp>\n"),
    ]);
    let code = typst(&p);
    assert!(code.contains("#ff00fe"), "Dokument-Klasse gilt auch im Include:\n{code}");
}

// ── Inline-Elemente: `std.box` statt `std.block` ───────────────────

#[test]
fn inline_elemente_bekommen_box_statt_block() {
    let code = source_typst(
        "<style>\n\
         strong { background: #ffff00; padding: 1pt; }\n\
         code { background: #eeeeee; }\n\
         em { border-bottom: 1pt solid #333333; }\n\
         a { background: #eeeeee; }\n\
         sup { background: #ffff00; }\n\
         sub { background: #ffff00; }\n\
         img { border-radius: 2pt; }\n\
         </style>\n\nEin **fetter** und `Code` und *kursiver* [Link](https://example.com) Text.\n",
    );
    for sel in ["std.strong", "std.raw.where(block: false)", "std.emph", "std.link", "std.super", "std.sub", "std.image"] {
        let block = format!("#show {sel}: it => {{ std.block(");
        assert!(!code.contains(&block), "`{sel}` darf nicht in std.block landen:\n{code}");
    }
    assert!(code.contains("#show std.strong: it => { std.box("), "{code}");
    assert!(code.contains("#show std.raw.where(block: false): it => { std.box("), "{code}");
}

#[test]
fn inline_elemente_brechen_den_absatz_nicht() {
    // `std.block` um `strong`/`code` schiebt das Element in eine eigene Zeile; die
    // y-Positionen der Textläufe im SVG zeigen, ob der Absatz eine Zeile bleibt.
    let ys = zeilen_y(
        "<style>\nstrong { background: #ffff00; }\ncode { background: #eeeeee; }\n</style>\n\n\
         Ein **fetter** und `feiner` Text im Satz.\n",
    );
    assert_eq!(ys.len(), 1, "der Absatz bleibt eine Zeile, war {ys:?}");

    // Kontrolle: ohne Styling ist es ebenfalls genau eine Zeile.
    assert_eq!(zeilen_y("Ein **fetter** und `feiner` Text im Satz.\n").len(), 1);
}

// ── Tabellen-CSS ──────────────────────────────────────────────────

#[test]
fn th_und_td_regeln_treffen_nur_ihre_zeilen() {
    let src = "<style>\nth { background: #112233; color: #ffffff; padding: 2pt; border: 1pt solid #333333; }\n\
         td { background: #eeeeee; color: #222222; padding: 1pt; border: 1pt solid #999999; }\n</style>\n\n\
         | A | B |\n|---|---|\n| 1 | 2 |\n";
    let code = source_typst(src);
    // Kombinierte `#set std.table(...)`-Regel: `th` und `td` überschreiben sich nicht mehr!
    assert!(
        code.contains("fill: (x, y) => if y == 0 { std.rgb(\"#112233\") } else { std.rgb(\"#eeeeee\") }"),
        "th+td fill kombiniert:\n{code}"
    );
    assert!(code.contains("inset: (x, y) => if y == 0 {"), "th+td padding kombiniert:\n{code}");
    assert!(code.contains("stroke: (x, y) => if y == 0 {"), "th+td border kombiniert:\n{code}");
    assert!(code.contains("std.table.cell.where(y: 0): set std.text("), "th-Textfarbe nur auf Kopfzeile:\n{code}");

    // Im gerenderten SVG tauchen tatsächlich BEIDE Hintergrund- und Textfarben auf.
    let svg = Project::from_source(src).render_svg(&Options::default()).unwrap().pages[0].to_lowercase();
    assert!(svg.contains("#112233"), "th-Hintergrund muss im SVG ankommen");
    assert!(svg.contains("#eeeeee"), "td-Hintergrund muss im SVG ankommen");
    assert!(svg.contains("#ffffff"), "th-Textfarbe muss im SVG ankommen");
    assert!(svg.contains("#222222"), "td-Textfarbe muss im SVG ankommen");

    // `text-align` auf `td` darf die Kopfzellen nicht mitzentrieren.
    let code = source_typst("<style>\ntd { text-align: right; }\n</style>\n\n| A |\n|---|\n| 1 |\n");
    assert!(code.contains("align: (x, y) => if y > 0 { std.right } else { auto }"), "{code}");
}

#[test]
fn markdown_tabelle_spaltenbreiten_zebra_und_kopf_wiederholung() {
    let mut rows = String::new();
    for i in 1..=45 {
        rows.push_str(&format!("| R{i} | Wert {i} |\n"));
    }
    let mk = |rep: &str| {
        Project::from_source(&format!(
            "<style>\n@page {{ size: A5; margin: 15mm; }}\n\
             table {{ table-columns: 25mm 1fr; column-align: right left; repeat-header: {rep}; }}\n\
             tr:nth-child(even) {{ background: #f1f5f9; }}\n\
             </style>\n\n| KOPF_ID | KOPF_WERT |\n|---|---|\n{rows}"
        ))
    };
    let p_rep = mk("true");
    let pages_rep = p_rep.extract_text(&Options::default()).unwrap();
    assert!(pages_rep.len() >= 2, "lange Tabelle braucht >=2 Seiten: {pages_rep:?}");
    assert!(pages_rep[0].contains("KOPF_ID") && pages_rep[1].contains("KOPF_ID"), "Kopf muss auf Seite 2 wiederholt werden: {pages_rep:?}");
    let svg = p_rep.render_svg(&Options::default()).unwrap().pages[0].to_lowercase();
    assert!(svg.contains("#f1f5f9"), "Zebra-Streifenfarbe fehlt im SVG");

    let pages_no = mk("false").extract_text(&Options::default()).unwrap();
    assert!(pages_no.len() >= 2);
    assert!(pages_no[0].contains("KOPF_ID") && !pages_no[1].contains("KOPF_ID"), "repeat-header: false darf auf Seite 2 nicht wiederholen: {pages_no:?}");
}

#[test]
fn native_html_table_each_colspan_tfoot_und_wiederholter_kopf() {
    let src = "<style>\n@page { size: A5; margin: 15mm; }\n\
        .dat { table-columns: 18mm 1fr 22mm; column-align: right left right; border: none; padding: 4pt; }\n\
        .dat th { background: #1e293b; color: #ffffff; border-bottom: 1pt solid #000000; }\n\
        .dat td { border-bottom: 0.3pt solid #cbd5e1; }\n\
        .dat tr:nth-child(even) { background: #f8fafc; }\n\
        .sum td { font-weight: bold; }\n\
        </style>\n\
        <table class=\"dat\">\n\
          <thead>\n\
            <tr><th>NR_HDR</th><th>TEXT_HDR</th><th>BETRAG_HDR</th></tr>\n\
          </thead>\n\
          <tbody>\n\
            {#each range(1, 36) as i}\n\
            {@let val = i * 10}\n\
            <tr><td>{i}</td><td>Eintrag {i}</td><td>{val}</td></tr>\n\
            {/each}\n\
          </tbody>\n\
          <tfoot>\n\
            <tr class=\"sum\"><td colspan={2}>GESAMT_FUSS</td><td>999</td></tr>\n\
          </tfoot>\n\
        </table>\n";
    let p = Project::from_source(src);
    let pages = p.extract_text(&Options::default()).unwrap();
    assert!(pages.len() >= 2, "35 Zeilen auf A5 müssen umbrechen: {pages:?}");
    assert!(pages[0].contains("NR_HDR") && pages[1].contains("NR_HDR"), "thead muss auf Seite 2 wiederholt werden: {pages:?}");
    assert!(pages.last().unwrap().contains("GESAMT_FUSS") && pages.last().unwrap().contains("999"), "tfoot fehlt: {pages:?}");

    let svg = p.render_svg(&Options::default()).unwrap().pages[0].to_lowercase();
    assert!(svg.contains("#1e293b") && svg.contains("#f8fafc"), "th- und Zebra-Farbe fehlen im SVG");

    // `<thead repeat={false}>` schaltet die Wiederholung ab.
    let no_rep = Project::from_source(&src.replace("<thead>", "<thead repeat={false}>"));
    let pages_no = no_rep.extract_text(&Options::default()).unwrap();
    assert!(pages_no.len() >= 2);
    assert!(pages_no[0].contains("NR_HDR") && !pages_no[1].contains("NR_HDR"), "repeat=false ignoriert: {pages_no:?}");

    // `<tr>` außerhalb von `<table>` ergibt eine klare Fehlermeldung.
    let bad = Project::from_source("<tr><td>Frei</td></tr>\n");
    let err = bad.check(&Options::default()).unwrap_err().iter().map(ToString::to_string).collect::<Vec<_>>().join("\n");
    assert!(err.contains("only allowed inside <table>"), "{err}");
}

#[test]
fn din5008_invoice_und_mehrseitige_line_items_im_strict_mode() {
    let data = papyros::parse_json(
        r#"{"sender":{"name":"Muster GmbH","street":"Weg 1","city":"10115 Berlin","iban":"DE00 1111"},"customer":{"name":"Kunde AG","street":"Str. 2","city":"80331 München"},"items":[{"text":"Beratung","qty":2,"unit":"Std.","price":100.0}]}"#,
    )
    .unwrap();
    let inv = Project::from_source(
        "---\nuse: std/norm/din5008-invoice\nprops:\n\
          sender: { name: string, street: string, city: string, email: string?, phone: string?, iban: string, bic: string?, bank: string?, tax_id: string? }\n\
          customer: { name: string, street: string, city: string, number: string? }\n\
          items: [{ text: string, qty: number = 1, unit: string?, price: number }]\n\
         ---\n\
         <din5008-invoice number=\"2026-42\" date=\"2026-12-06\" sender={sender} customer={customer} items={items}/>\n",
    );
    // Der gesamte Rechnungs-Stack braucht jetzt kein `<typst>` mehr!
    let opts = Options { data: Some(&data), today: Some((2026, 12, 6)), security: papyros::SecurityPolicy::strict(), ..Default::default() };
    let pdf = inv.render(&opts).expect("din5008-invoice muss unter SecurityPolicy::strict() rendern").pdf;
    assert!(pdf.starts_with(b"%PDF"));

    // Mehrseitige Positionstabelle wiederholt den Tabellenkopf auf Seite 2.
    let many = Project::from_source(
        "---\nlang: de\nuse: std/comp/line-items\n---\n\
         {@let posten = [{\"text\": f\"Leistung Nr. {i}\", \"qty\": 1, \"price\": 10.0} for i in range(1, 45)]}\n\
         <line-items items={posten}/>\n",
    );
    let pages = many.extract_text(&Options::strict()).unwrap();
    assert!(pages.len() >= 2, "44 Positionen müssen umbrechen: {pages:?}");
    assert!(pages[0].contains("Einzelpreis") && pages[1].contains("Einzelpreis"), "Kopf der Positionstabelle fehlt auf Seite 2: {pages:?}");
}

#[test]
fn tabellen_css_rendert() {
    // Die Zeilen-Funktionen müssen gültiges Typst sein.
    let t = text(
        "<style>\nth { background: #dddddd; padding: 2pt; border: 1pt solid #333333; }\n\
         td { background: #ffffff; padding: 1pt; border: 1pt solid #999999; text-align: right; }\n</style>\n\n\
         | A | B |\n|---|---|\n| 1 | 2 |\n",
    );
    assert!(t.contains('A') && t.contains('1'), "{t}");
}

#[test]
fn markdown_ausrichtung_hebelt_css_text_align_nicht_aus() {
    // Ohne Angabe im Trennstrich gilt CSS (`td { text-align: center }`); die Vorgabe
    // `left` in der Markdown-Tabelle darf das nicht überschreiben.
    let code = source_typst("<style>\ntd { text-align: center; }\n</style>\n\n| A | B |\n|---|---|\n| 1 | 2 |\n");
    assert!(
        code.contains("align: (x, y) => if y > 0 { std.center } else { auto }"),
        "CSS-Align kommt beim Table an:\n{code}"
    );
    assert!(!code.contains("align: (left, left,)") && !code.contains("align: (std.left, std.left,)"), "kein explizites left aus Markdown:\n{code}");
    assert!(!code.contains("cell(align: std.left)"), "{code}");

    // Explizit gesetzte Ausrichtung (`--:`) bleibt erhalten.
    let code = source_typst("<style>\ntd { text-align: center; }\n</style>\n\n| A | B |\n|---|--:|\n| 1 | 2 |\n");
    assert!(code.contains("cell(align: std.right)"), "explizite Ausrichtung bleibt:\n{code}");
    assert!(!code.contains("cell(align: std.left)"), "{code}");
}

#[test]
fn tabelle_und_absatz_verschlucken_keine_eigenschaften() {
    // `table { margin }` wurde still ignoriert.
    let code = source_typst("<style>\ntable { margin: 4mm 0; }\n</style>\n\n| A |\n|---|\n| 1 |\n");
    assert!(code.contains("above: 4mm"), "table-margin-top kommt an:\n{code}");
    assert!(code.contains("below: 4mm"), "table-margin-bottom kommt an:\n{code}");

    // `p { text-transform }` (Werfer) und `break-before` fielen bei `p` weg.
    let code = source_typst("<style>\np { text-transform: uppercase; text-decoration: underline; }</style>\n\nHallo Welt.\n");
    assert!(code.contains("std.upper("), "text-transform bei `p`:\n{code}");
    assert!(code.contains("std.underline("), "text-decoration bei `p`:\n{code}");

    let code = source_typst("<style>\np { break-before: page; }</style>\n\nHallo Welt.\n");
    assert!(code.contains("std.pagebreak("), "break-before bei `p`:\n{code}");
}

#[test]
fn tabelle_und_absatz_css_rendert() {
    let t = text("<style>\ntable { margin: 4mm 0; }\np { text-transform: uppercase; }\n</style>\n\nHallo Welt.\n\n| A |\n|---|\n| 1 |\n");
    assert!(t.contains("HALLO WELT"), "text-transform wirkt gerendert:\n{t}");
    assert!(t.contains('1'), "{t}");
}

#[test]
fn absatz_mit_rand_bleibt_erhalten() {
    // Kontrolle: das bisherige Verhalten von `p { margin }` bleibt (spacing/above).
    let code = source_typst("<style>\np { margin-top: 5mm; }</style>\n\nAbsatz.\n");
    assert!(code.contains("above: 5mm"), "{code}");
}
