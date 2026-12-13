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
    let code = source_typst(
        "<style>\nth { background: #dddddd; padding: 2pt; border: 1pt solid #333333; }\n\
         td { background: #ffffff; padding: 1pt; border: 1pt solid #999999; }\n</style>\n\n\
         | A | B |\n|---|---|\n| 1 | 2 |\n",
    );
    assert!(code.contains("fill: (x, y) => if y == 0 { std.rgb(\"#dddddd\") } else { none }"), "th-fill nur im Kopf:\n{code}");
    assert!(code.contains("inset: (x, y) => if y == 0 {"), "th-padding nur im Kopf:\n{code}");
    assert!(code.contains("stroke: (x, y) => if y == 0 {"), "th-border nur im Kopf:\n{code}");
    assert!(code.contains("fill: (x, y) => if y > 0 {"), "td-fill nur im Rumpf:\n{code}");
    assert!(code.contains("inset: (x, y) => if y > 0 {"), "td-padding nur im Rumpf:\n{code}");

    // `text-align` auf `td` darf die Kopfzellen nicht mitzentrieren.
    let code = source_typst("<style>\ntd { text-align: right; }\n</style>\n\n| A |\n|---|\n| 1 |\n");
    assert!(code.contains("align: (x, y) => if y > 0 { std.right } else { auto }"), "{code}");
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
