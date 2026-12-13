//! Rechnungs-Rundung (§ 14 UStG) & Währung (`std/comp/line-items.prs`)
//! sowie Theme-Tokens in den Standardkomponenten.

use papyros::{Options, Project, parse_json};

const PRELUDE_ENDE: &str = "// ── Ende Prelude ─────────────────────────────────────────────────\n";

const SVG_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10"><rect width="10" height="10" fill="currentColor"/></svg>"#;

fn dokument(src: &str) -> Project {
    Project::from_source(src)
}

fn dateien(list: &[(&str, &str)]) -> Project {
    Project::from_files(list.iter().map(|(k, v)| (k.to_string(), v.as_bytes().to_vec()))).expect("Projekt")
}

fn optionen(data: &Option<papyros::Json>) -> Options<'_> {
    Options { data: data.as_ref(), today: Some((2026, 12, 6)), ..Default::default() }
}

/// Gerenderter Text aller Seiten.
fn text(p: &Project, json: Option<&str>) -> String {
    let data = json.map(|d| parse_json(d).unwrap());
    match p.extract_text(&optionen(&data)) {
        Ok(pages) => pages.join("\n"),
        Err(errors) => panic!(
            "Rendern fehlgeschlagen:\n{}\n--- Typst ---\n{}",
            errors.iter().map(|e| e.to_string()).collect::<Vec<_>>().join("\n"),
            p.typst_source(&optionen(&data)).unwrap_or_default()
        ),
    }
}

/// Erzeugter Typst-Code ohne Prelude.
fn body(p: &Project) -> String {
    let src = p.typst_source(&Options::default()).unwrap();
    src.split_once(PRELUDE_ENDE).map_or(src.clone(), |(_, r)| r.to_string())
}

fn svg(p: &Project) -> String {
    match p.render_svg(&Options::default()) {
        Ok(out) => out.pages.first().cloned().unwrap_or_default().to_lowercase(),
        Err(errors) => panic!("SVG fehlgeschlagen:\n{}", errors.iter().map(|e| e.to_string()).collect::<Vec<_>>().join("\n")),
    }
}

// ── Rechnung: Rundung, Währung, Lokalisierung ───────────────────────────────

/// Dokument mit einer `<line-items>`-Tabelle, deren Positionen aus den Daten kommen.
fn rechnung(extra: &str) -> Project {
    dokument(&format!(
        "---\nlang: de\nuse: std/comp/line-items\nprops:\n  posten: list\n---\n<line-items items={{posten}} {extra}/>\n"
    ))
}

#[test]
fn netto_ist_summe_der_gerundeten_positionen() {
    // 3 × 0,333 € → je 0,33 €; Brutto aus gerundetem Netto, nicht aus 0,999 €.
    let p = rechnung("vat={19}");
    let t = text(&p, Some(r#"{"posten":[{"text":"Seite","price":0.333},{"text":"Seite","price":0.333},{"text":"Seite","price":0.333}]}"#));
    assert!(t.contains("0,33\u{a0}€"), "Positionen müssen auf Cent gerundet sein:\n{t}");
    assert!(t.contains("0,99\u{a0}€"), "Netto = Summe der gerundeten Positionen:\n{t}");
    assert!(!t.contains("1,00\u{a0}€"), "Netto darf nicht aus der ungerundeten Summe stammen:\n{t}");
    assert!(t.contains("0,19\u{a0}€"), "MwSt auf gerundetes Netto:\n{t}");
    assert!(t.contains("1,18\u{a0}€"), "Brutto = gerundetes Netto + MwSt:\n{t}");
}

#[test]
fn runden_halbe_cent_kaufmaennisch() {
    // 0,125 € ist genau ein halber Cent → kaufmännisch auf 0,13 € aufrunden.
    let p = rechnung("vat={19}");
    let t = text(&p, Some(r#"{"posten":[{"text":"Seite","price":0.125}]}"#));
    assert!(t.contains("0,13\u{a0}€"), "0,125 € muss auf 0,13 € aufrunden:\n{t}");
    assert!(!t.contains("0,12\u{a0}€"), "nicht abrunden:\n{t}");
}

#[test]
fn runden_trotz_float_darstellung() {
    // 2,675 ist als f64 2,67499999…; kaufmännisch trotzdem 2,68 € (und −2,68 € bei Gutschriften).
    let p = rechnung("vat={19}");
    let t = text(&p, Some(r#"{"posten":[{"text":"A","price":2.675}]}"#));
    assert!(t.contains("2,68\u{a0}€"), "2,675 € muss auf 2,68 € aufrunden:\n{t}");
    let t = text(&p, Some(r#"{"posten":[{"text":"Gutschrift","price":-2.675}]}"#));
    assert!(t.contains("2,68\u{a0}€") && !t.contains("2,67\u{a0}€"), "−2,675 € muss auf −2,68 € runden:\n{t}");
}

#[test]
fn mwst_auf_krumme_betraege() {
    // 3 × 1,111 € → je 1,11 €, Netto 3,33 €, 19 % = 0,6327 € → 0,63 €, Brutto 3,96 €.
    let p = rechnung("vat={19}");
    let t = text(&p, Some(r#"{"posten":[{"text":"A","price":1.111},{"text":"B","price":1.111},{"text":"C","price":1.111}]}"#));
    assert!(t.contains("3,33\u{a0}€"), "Netto:\n{t}");
    assert!(t.contains("0,63\u{a0}€"), "MwSt:\n{t}");
    assert!(t.contains("3,96\u{a0}€"), "Brutto:\n{t}");
}

#[test]
fn currency_prop_statt_hartcodiertem_euro() {
    let de = rechnung("currency=\"CHF\"");
    let t = text(&de, Some(r#"{"posten":[{"text":"Beratung","price":1234.5}]}"#));
    assert!(t.contains("1.234,50\u{a0}CHF"), "deutsche CHF-Formatierung erwartet:\n{t}");
    assert!(!t.contains('€'), "kein hartcodiertes Euro-Zeichen:\n{t}");

    let en = dokument("---\nlang: en\nuse: std/comp/line-items\nprops:\n  posten: list\n---\n<line-items items={posten} currency=\"USD\"/>\n");
    let t = text(&en, Some(r#"{"posten":[{"text":"Consulting","price":1234.5}]}"#));
    assert!(t.contains("$1,234.50"), "englische USD-Formatierung erwartet:\n{t}");
    assert!(!t.contains('€'), "kein hartcodiertes Euro-Zeichen:\n{t}");
}

#[test]
fn beschreibung_ueber_alternative_keys() {
    let p = rechnung("");
    let t = text(
        &p,
        Some(
            r#"{"posten":[{"text":"Text A","price":1},
               {"description":"Description B","price":1},
               {"name":"Name C","price":1},
               {"title":"Titel D","price":1}]}"#,
        ),
    );
    for erwartet in ["Text A", "Description B", "Name C", "Titel D"] {
        assert!(t.contains(erwartet), "`{erwartet}` fehlt:\n{t}");
    }
}

#[test]
fn mwst_satz_lokal_formatiert() {
    let p = rechnung("vat={8.1}");
    let t = text(&p, Some(r#"{"posten":[{"text":"A","price":10}]}"#));
    assert!(t.contains("8,1\u{a0}% MwSt."), "`8,1 %` statt `8.1 %` erwartet:\n{t}");

    let q = rechnung("vat={19}");
    let t = text(&q, Some(r#"{"posten":[{"text":"A","price":10}]}"#));
    assert!(t.contains("19\u{a0}% MwSt."), "volle Prozentzahl ohne Nachkommastellen:\n{t}");
}

#[test]
fn kleinunternehmer_hinweis_zweisprachig() {
    let de = rechnung("small_business={true}");
    let t = text(&de, Some(r#"{"posten":[{"text":"A","price":10}]}"#));
    assert!(t.contains("Gemäß § 19 UStG"), "deutscher Hinweis fehlt:\n{t}");
    assert!(!t.contains("MwSt."), "ohne Umsatzsteuer keine MwSt-Zeile:\n{t}");

    let en = dokument("---\nlang: en\nuse: std/comp/line-items\nprops:\n  posten: list\n---\n<line-items items={posten} small_business={true}/>\n");
    let t = text(&en, Some(r#"{"posten":[{"text":"A","price":10}]}"#));
    assert!(t.contains("§ 19 UStG") && t.contains("no VAT"), "englischer Hinweis fehlt:\n{t}");
    assert!(!t.contains("Gemäß"), "kein deutscher Hinweis bei lang=en:\n{t}");
}

// ── Theme-Tokens in den Standardkomponenten ─────────────────────────────────

/// Standardkomponenten dürfen im `<typst>`-Block keine Farbe hart hinschreiben: sie
/// kommt über `__pp_color("token", …)` (bzw. im CSS über `var(--…)`), damit
/// `:root { --muted: … }` wirkt. CSS-Farben aus `var(--…)` stehen im erzeugten Code
/// ebenfalls als Hex – deshalb wird die Komponentenquelle geprüft, nicht die Ausgabe.
fn ohne_hartcodierte_farbe(p: &Project, name: &str) {
    let src = papyros::stdlib::get(&format!("std/{}", name.trim_start_matches("std/"))).unwrap_or_else(|| panic!("{name} nicht gefunden"));
    for (i, block) in src.split("<typst>").skip(1).enumerate() {
        let block = block.split("</typst>").next().unwrap_or_default();
        for line in block.lines().filter(|l| !l.trim_start().starts_with("//")) {
            assert!(
                !line.contains("std.rgb(\"#") && !line.contains("std.cmyk("),
                "{name}: hartcodierte Farbe im <typst>-Block (Zeile {}): {line}",
                i + 1
            );
        }
    }
    let b = body(p);
    assert!(b.contains("__pp_color("), "{name} sollte Theme-Tokens nutzen:\n{b}");
}

#[test]
fn std_komponenten_nutzen_theme_tokens() {
    let titelseite = dokument(
        "---\nuse: std/comp/title-page\n---\n<title-page title=\"Titel\" subtitle=\"Untertitel\" author=\"Autor\" date=\"2026\"/>\n",
    );
    ohne_hartcodierte_farbe(&titelseite, "comp/title-page");

    let thesis = dokument("---\nuse: std/norm/thesis\n---\n<thesis title=\"Arbeit\"># Kapitel\n\nText\n</thesis>\n");
    ohne_hartcodierte_farbe(&thesis, "norm/thesis");

    let din = dokument(
        "---\nuse: std/norm/din5008-a\n---\n<din5008-a sender=\"A · B\" recipient=\"X\nY\" subject=\"Test\" date=\"06.12.2026\">Hallo</din5008-a>\n",
    );
    ohne_hartcodierte_farbe(&din, "norm/din5008-a");

    let figure = dateien(&[
        (
            "+document.prs",
            "---\nuse: std/comp/figure\n---\n<figure src=\"icon.svg\" caption=\"Abbildung\" credit=\"Quelle\"/>\n",
        ),
        ("icon.svg", SVG_ICON),
    ]);
    ohne_hartcodierte_farbe(&figure, "comp/figure");

    let infoblock = dokument(
        "---\nuse: std/comp/letter-infoblock\n---\n<letter-infoblock date=\"06.12.2026\" info={{\"Zeichen\": \"AB-1\"}}/>\n",
    );
    ohne_hartcodierte_farbe(&infoblock, "comp/letter-infoblock");

    let fenster = dokument(
        "---\nuse: std/comp/german-letterwindow\n---\n<german-letterwindow sender=\"A · B\" recipient=\"Firma\nStraße 2\" note=\"Vermerk\"/>\n",
    );
    ohne_hartcodierte_farbe(&fenster, "comp/german-letterwindow");
}

#[test]
fn accent_token_wirkt_auf_titelseite() {
    let p = dokument(
        "---\nuse: std/comp/title-page\n---\n<style>\n:root { --accent: #b91c1c; }\n</style>\n<title-page title=\"Titel\"/>\n",
    );
    let s = svg(&p);
    assert!(s.contains("#b91c1c"), "Titellinien sollten `--accent` nutzen:\n{s}");
    assert!(!s.contains("#2b3a4a"), "keine hartcodierte Linienfarbe mehr:\n{s}");
}

#[test]
fn muted_token_wirkt_auf_abbildungsquelle() {
    let p = dateien(&[
        (
            "+document.prs",
            "---\nuse: std/comp/figure\n---\n<style>\n:root { --muted: #c026d3; }\n</style>\n<figure src=\"icon.svg\" credit=\"Quelle\"/>\n",
        ),
        ("icon.svg", SVG_ICON),
    ]);
    let s = svg(&p);
    assert!(s.contains("#c026d3"), "Bildquelle sollte `--muted` nutzen:\n{s}");
    assert!(!s.contains("#6b7280"), "keine hartcodierte Graufarbe mehr:\n{s}");
}

#[test]
fn muted_token_wirkt_auf_thesis_fusszeile() {
    // Kopf- und Fußzeile erscheinen ab Seite 2 → zwei Kapitel (h1 bricht um).
    let p = dokument(
        "---\nuse: std/norm/thesis\n---\n<style>\n:root { --muted: #c026d3; }\n</style>\n<thesis title=\"Arbeit\"># Erstes Kapitel\n\nText.\n\n# Zweites Kapitel\n\nNoch ein Text.\n</thesis>\n",
    );
    match p.render_svg(&Options::default()) {
        Ok(out) => {
            let alle = out.pages.join("\n").to_lowercase();
            assert!(alle.contains("#c026d3"), "Fußzeile sollte `--muted` nutzen");
            assert!(!alle.contains("#4b5563"), "keine hartcodierte Graufarbe mehr");
        }
        Err(errors) => panic!("SVG fehlgeschlagen:\n{}", errors.iter().map(|e| e.to_string()).collect::<Vec<_>>().join("\n")),
    }
}
