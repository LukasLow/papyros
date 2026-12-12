//! Struktur-Parser (`parse.rs`): Tag-Erkennung, `$`-Mathe, HTML-Kommentare,
//! verschachteltes `<svg>`, selbstschließende `<style/>`/`<typst/>` und
//! Block-Tippfehler.

use papyros::ast::{Block, Inline, Item};
use papyros::parse::{Body, parse_body};

fn ok(src: &str) -> Body {
    parse_body(src, 1, "t.prs").unwrap_or_else(|e| panic!("unerwarteter Fehler in {src:?}: {e:?}"))
}

fn fehler(src: &str) -> String {
    let e = parse_body(src, 1, "t.prs").expect_err(src);
    e.iter().map(|d| format!("{} | {}", d.message, d.hints.join(" | "))).collect::<Vec<_>>().join("\n")
}

fn absatz(body: &Body) -> &[Inline] {
    match &body.blocks[0] {
        Block::Paragraph { body: inl, .. } => inl,
        other => panic!("Absatz erwartet: {other:?}"),
    }
}

/// Sichtbarer Text eines Absatzes (ohne Strukturknoten).
fn text(inlines: &[Inline]) -> String {
    let mut out = String::new();
    for i in inlines {
        match i {
            Inline::Text(t) | Inline::Code(t) | Inline::Math(t) => out.push_str(t),
            Inline::Strong(v) | Inline::Emph(v) | Inline::Strike(v) => out.push_str(&text(v)),
            _ => {}
        }
    }
    out
}

/// Strukturknoten innerhalb eines Absatzes (Ausdrücke, Elemente …).
fn knoten_inline<'a>(inlines: &'a [Inline], out: &mut Vec<&'a Item>) {
    for i in inlines {
        match i {
            Inline::Item(item) => {
                out.push(item.as_ref());
                knoten_item(item, out);
            }
            Inline::Strong(v) | Inline::Emph(v) | Inline::Strike(v) => knoten_inline(v, out),
            Inline::Link { body, .. } | Inline::Footnote(body) => knoten_inline(body, out),
            _ => {}
        }
    }
}

fn knoten_item<'a>(item: &'a Item, out: &mut Vec<&'a Item>) {
    match item {
        Item::Element(e) => out.extend(knoten(&e.children)),
        Item::If { branches, otherwise, .. } => {
            for (_, body) in branches {
                out.extend(knoten(body));
            }
            if let Some(body) = otherwise {
                out.extend(knoten(body));
            }
        }
        Item::Each { body, .. } => out.extend(knoten(body)),
        _ => {}
    }
}

/// Alle Strukturknoten, rekursiv über Blöcke, Absätze und Elementkinder.
fn knoten(blocks: &[Block]) -> Vec<&Item> {
    let mut out = vec![];
    for b in blocks {
        match b {
            Block::Item(item) => {
                out.push(item.as_ref());
                knoten_item(item, &mut out);
            }
            Block::Heading { body, .. } | Block::Paragraph { body, .. } => knoten_inline(body, &mut out),
            Block::Quote { body, .. } => out.extend(knoten(body)),
            Block::List { items, .. } => {
                for item in items {
                    out.extend(knoten(item));
                }
            }
            _ => {}
        }
    }
    out
}

fn elementnamen(body: &Body) -> Vec<String> {
    knoten(&body.blocks)
        .into_iter()
        .filter_map(|i| match i {
            Item::Element(e) => Some(e.name.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn spitze_klammern_im_fliessetext_sind_kein_tag() {
    let body = ok("Ersetze <name> durch deinen Namen.\n");
    assert_eq!(body.blocks.len(), 1, "{:?}", body.blocks);
    assert!(text(absatz(&body)).contains("<name>"), "{:?}", body.blocks);
    assert!(elementnamen(&body).is_empty(), "{:?}", body.blocks);
}

#[test]
fn bekannte_und_paarige_tags_bleiben_tags() {
    let body = ok(
        "<cmp>a</cmp>\n\n<callout title=\"x\">b</callout>\n\n<toc/>\n\n<spacer size={gap}/>\n\n<Logo/>\n\n<br/>\n",
    );
    assert_eq!(elementnamen(&body), ["cmp", "callout", "toc", "spacer", "Logo", "br"]);
}

#[test]
fn grossgeschriebene_komponente_ohne_schliesstag_ist_ein_fehler() {
    let e = fehler("<Logo>Hallo\n");
    assert!(e.contains("<Logo>") && e.contains("nicht geschlossen"), "{e}");
}

#[test]
fn mathe_erkennt_leerzeichen_wie_markdown() {
    // `$ 5 … $` ist laut markdown.rs keine Formel – `{preis}` muss ein Ausdruck bleiben.
    let body = ok("Kostet $ 5 oder mehr, siehe {preis} $.\n");
    assert!(
        knoten(&body.blocks).iter().any(|i| matches!(i, Item::Expr { expr, .. } if expr == "preis")),
        "{:?}",
        body.blocks
    );
}

#[test]
fn escaptes_dollar_schliesst_die_formel_nicht() {
    // `\$` gehört zur Formel (wie in markdown.rs): `<cmp>` darin ist Text, kein Tag.
    let body = ok("Bleibt $a \\$ b <cmp>kein Tag</cmp>$ Text.\n");
    assert!(elementnamen(&body).is_empty(), "{:?}", body.blocks);
    assert!(absatz(&body).iter().any(|i| matches!(i, Inline::Math(t) if t.contains("<cmp>"))), "{:?}", body.blocks);
}

#[test]
fn formel_ueber_zeilenumbruch_bleibt_formel() {
    // Wie in markdown.rs endet die Formel erst am schließenden `$` im Absatz.
    let body = ok("Der Term $a +\n<cmp>b</cmp>$ ist Text.\n");
    assert!(elementnamen(&body).is_empty(), "{:?}", body.blocks);
}

#[test]
fn selbstschliessend_mit_ausdruck_im_attribut() {
    // `>` innerhalb von `{…}` beendet das Tag nicht.
    let body = ok("<spacer size={a > b}/>\n");
    assert_eq!(elementnamen(&body), ["spacer"]);
}

#[test]
fn mehrzeiliger_kommentar_zerreisst_den_block_nicht() {
    let body = ok("Absatz eins <!-- Kommentar\n\nmit Leerzeile\n--> Absatz eins weiter.\n");
    assert_eq!(body.blocks.len(), 1, "{:?}", body.blocks);
    let t = text(absatz(&body));
    assert!(t.contains("Absatz eins") && t.contains("weiter"), "{t:?}");
    assert!(!t.contains("Kommentar") && !t.contains("-->"), "{t:?}");
}

#[test]
fn leerer_kommentar_verschwindet() {
    let body = ok("a <!--> b\n");
    assert_eq!(body.blocks.len(), 1, "{:?}", body.blocks);
    let t = text(absatz(&body));
    assert!(t.contains('a') && t.contains('b') && !t.contains('>'), "{t:?}");
}

#[test]
fn kommentarblock_zwischen_absaetzen() {
    let body = ok("Text davor.\n\n<!--\nKommentar\n-->\n\nText danach.\n");
    assert_eq!(body.blocks.len(), 2, "{:?}", body.blocks);
}

#[test]
fn verschachteltes_svg_zaehlt_die_tiefe() {
    let src = "<svg viewBox=\"0 0 10 10\">\n<svg viewBox=\"0 0 1 1\"><rect width=\"1\" height=\"1\"/></svg>\n</svg>\n";
    let body = ok(src);
    let svgs: Vec<&Item> = knoten(&body.blocks).into_iter().filter(|i| matches!(i, Item::Svg { .. })).collect();
    assert_eq!(svgs.len(), 1, "{:?}", body.blocks);
    let Item::Svg { source, .. } = svgs[0] else { unreachable!() };
    assert!(source.contains("rect"), "{source}");
    assert_eq!(source.matches("</svg>").count(), 2, "{source}");
}

#[test]
fn verschachteltes_selbstschliessendes_svg() {
    // `<svg …/>` zählt nicht als Verschachtelungstiefe.
    let body = ok("<svg viewBox=\"0 0 10 10\">\n<svg src=\"pfeil.svg\"/>\n</svg>\n");
    let svgs: Vec<&Item> = knoten(&body.blocks).into_iter().filter(|i| matches!(i, Item::Svg { .. })).collect();
    assert_eq!(svgs.len(), 1, "{:?}", body.blocks);
    let Item::Svg { source, .. } = svgs[0] else { unreachable!() };
    assert!(source.contains("pfeil.svg") && source.ends_with("</svg>"), "{source}");
}

#[test]
fn selbstschliessendes_style_und_typst() {
    let body = ok("<style/>\n\n<typst/>\n\nText.\n");
    assert!(body.styles.is_empty(), "{:?}", body.styles);
    assert_eq!(body.blocks.len(), 1, "{:?}", body.blocks);
}

#[test]
fn block_tippfehler_werden_gemeldet() {
    for (src, erwartet) in [
        ("{#if a}\nx\n{#else}\ny\n{/if}\n", "{:else}"),
        ("{#if a}\nx\n{#endif}\ny\n{/if}\n", "{/if}"),
        ("{#for x in xs}\n", "{#each"),
    ] {
        let e = fehler(src);
        assert!(e.contains(erwartet), "{src:?} -> {e}");
    }
}

#[test]
fn wortgrenzen_bei_else_und_let() {
    let e = fehler("{#if a}\nx\n{:elsewhere}\ny\n{/if}\n");
    assert!(e.contains("{:else"), "{e}");
    let e = fehler("{#if a}\nx\n{:else foo}\ny\n{/if}\n");
    assert!(e.contains("{:else"), "{e}");
    let e = fehler("{@letter x = 1}\n");
    assert!(e.contains("{@let"), "{e}");
}

#[test]
fn bloecke_und_labels_funktionieren_weiter() {
    let body = ok("# Kapitel {#kap-1}\n\n{#if a}\nx\n{:else if b}\ny\n{:else}\nz\n{/if}\n\n{@let summe = 1 + 1}\n");
    let Block::Heading { label, .. } = &body.blocks[0] else { panic!("{:?}", body.blocks[0]) };
    assert_eq!(label.as_deref(), Some("kap-1"));
    let ifs: Vec<&Item> = knoten(&body.blocks).into_iter().filter(|i| matches!(i, Item::If { .. })).collect();
    assert_eq!(ifs.len(), 1, "{:?}", body.blocks);
    assert!(knoten(&body.blocks).iter().any(|i| matches!(i, Item::Let { name, .. } if name == "summe")), "{:?}", body.blocks);
}
