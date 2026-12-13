
//! Pfad-/Key-Konsistenz, verschachtelte `Ty::Path`, `page`/`pages`-Formatierung,
//! fehlplatzierte benannte Slots und `<Include>`-Frontmatter (todo.md, Runde 4/5).
//!
//! Eine Regel für alle Dateipfade: Groß-/Kleinschreibung ist egal (`Bilder/Logo.PNG`
//! findet `bilder/logo.png`). Schlüssel aus JSON-Daten werden wie Komponenten-Attribute
//! normalisiert (`first_name` = `first-name` = `firstName`).

use papyros::{Options, Project, parse_json};

fn files(list: &[(&str, &str)]) -> Project {
    Project::from_files(list.iter().map(|(k, v)| (k.to_string(), v.as_bytes().to_vec()))).expect("Projekt")
}

fn opts<'a>(data: &'a Option<papyros::Json>) -> Options<'a> {
    Options { data: data.as_ref(), today: Some((2026, 1, 2)), ..Default::default() }
}

fn parse(data: Option<&str>) -> Option<papyros::Json> {
    data.map(|d| parse_json(d).unwrap())
}

/// Erzeugter Typst-Code (Codegen-Fehler sind hier ein Testfehler).
fn code(p: &Project, data: Option<&str>) -> String {
    let json = parse(data);
    match p.typst_source(&opts(&json)) {
        Ok(c) => c,
        Err(e) => panic!("Codegen-Fehler:\n{}", fehler(&e)),
    }
}

fn fehler(e: &[papyros::Diagnostic]) -> String {
    e.iter().map(|d| d.to_string()).collect::<Vec<_>>().join("\n")
}

fn text(p: &Project, data: Option<&str>) -> String {
    let json = parse(data);
    match p.extract_text(&opts(&json)) {
        Ok(pages) => pages.join("\n"),
        Err(e) => panic!("Render-Fehler:\n{}", fehler(&e)),
    }
}

/// Alle Meldungen (Warnungen und Fehler) – damit Tests nicht davon abhängen,
/// ob ein Fall als Warnung oder als Fehler gemeldet wird.
fn meldungen(p: &Project, data: Option<&str>) -> String {
    let json = parse(data);
    let prep = p.prepare().unwrap_or_else(|e| panic!("Projekt-Fehler:\n{}", fehler(&e)));
    match prep.check(&opts(&json)) {
        Ok(w) => w.iter().map(|d| d.to_string()).collect::<Vec<_>>().join("\n"),
        Err(e) => fehler(&e),
    }
}

// ── (1) Groß-/Kleinschreibung von Dateipfaden ────────────────────

#[test]
fn pfad_attribut_ist_case_insensitiv() {
    let p = files(&[
        ("+document.prs", "---\nuse: cmp/*.prs\n---\n<Bild src=\"Bilder/Logo.PNG\"/>\n"),
        ("bilder/logo.png", "\u{89}PNG"),
        ("cmp/bild.prs", "---\nprops:\n  src: image\n---\n{src}\n"),
    ]);
    let c = code(&p, None);
    assert!(c.contains("/bilder/logo.png"), "Attribute-Pfad wird nicht case-insensitiv aufgelöst:\n{c}");
    assert!(text(&p, None).contains("/bilder/logo.png"), "Pfad fehlt in der Ausgabe");
}

#[test]
fn css_url_ist_case_insensitiv() {
    let p = files(&[
        ("+document.prs", "---\nuse: styles/base.css\n---\n<cmp class=\"foto\">Bild</cmp>\n"),
        ("styles/base.css", ".foto { background-image: url(\"BILD.png\"); width: 20mm; height: 5mm; }\n"),
        ("styles/bild.png", "\u{89}PNG"),
    ]);
    let c = code(&p, None);
    assert!(c.contains("/styles/bild.png"), "`url(…)` wird nicht case-insensitiv aufgelöst:\n{c}");
}

#[test]
fn beispieldaten_sind_case_insensitiv() {
    let p = files(&[
        ("+document.prs", "---\ndata: Beispiel.JSON\nprops:\n  name: string\n---\n{name}\n"),
        ("beispiel.json", r#"{"name": "Max"}"#),
    ]);
    assert!(p.default_data().expect("Beispieldaten").is_some(), "`data:` findet die Datei nur mit exakter Schreibweise");
    assert!(text(&p, None).contains("Max"));
}

#[test]
fn include_ist_case_insensitiv() {
    let p = files(&[
        ("+document.prs", "---\n---\n<Include src=\"Kapitel/Eins.prs\"/>\n"),
        ("kapitel/eins.prs", "Aus dem Kapitel.\n"),
    ]);
    assert!(text(&p, None).contains("Aus dem Kapitel"));
}

// ── (1) Key-Normalisierung zwischen Attributen und JSON-Daten ────

#[test]
fn daten_schluessel_werden_wie_attribute_normalisiert() {
    let p = files(&[
        (
            "+document.prs",
            "---\nuse: cmp/*.prs\nprops:\n  first_name: string\n  user: { first_name: string }\n---\n<Gruss vorname={first_name} user={user}/>\n",
        ),
        ("cmp/gruss.prs", "---\nprops:\n  vorname: string\n  user: { first_name: string }\n---\n{vorname}|{user.first_name}\n"),
    ]);
    let daten = r#"{"firstName": "Max", "user": {"firstName": "Erika"}}"#;
    assert!(text(&p, Some(daten)).contains("Max|Erika"), "JSON-Schlüssel `firstName` erreicht `first_name` nicht: {}", text(&p, Some(daten)));
    let m = meldungen(&p, Some(daten));
    assert!(!m.contains("ignoriert"), "gültige Daten werden als unbekannt gemeldet:\n{m}");
}

#[test]
fn objekt_schluessel_werden_zur_laufzeit_normalisiert() {
    // Der Aufrufer schreibt den Schlüssel selbst – das Objekt wird erst zur Laufzeit
    // (`__pp_obj`) an die deklarierten Feldnamen angepasst.
    let p = files(&[
        ("+document.prs", "---\nuse: cmp/*.prs\n---\n<Gruss user={{\"first-name\": \"Erika\"}}/>\n"),
        ("cmp/gruss.prs", "---\nprops:\n  user: { first_name: string = \"—\" }\n---\n{user.first_name}\n"),
    ]);
    assert!(text(&p, None).contains("Erika"), "`first-name` erreicht das Feld `first_name` nicht");
}

// ── (1) verschachtelte `Ty::Path`-Props ──────────────────────────

#[test]
fn verschachtelte_pfade_gelten_relativ_zum_aufrufer() {
    let p = files(&[
        ("+document.prs", "---\nuse: cmp/*.prs\n---\n<Include src=\"kapitel/*.prs\"/>\n"),
        ("kapitel/eins.prs", "<Bild portrait={{src: \"foto.png\"}} galerie={[{src: \"zwei.png\"}]}/>\n"),
        ("kapitel/foto.png", "\u{89}PNG"),
        ("kapitel/zwei.png", "\u{89}PNG"),
        (
            "cmp/bild.prs",
            "---\nprops:\n  portrait: { src: image }\n  galerie: [{ src: image }]\n---\n{portrait.src}|{galerie[0].src}\n",
        ),
    ]);
    let t = text(&p, None);
    assert!(t.contains("/kapitel/foto.png"), "verschachtelter Objekt-Pfad wird nicht beim Aufrufer aufgelöst: {t}");
    assert!(t.contains("/kapitel/zwei.png"), "Pfad in der Objektliste wird nicht beim Aufrufer aufgelöst: {t}");
}

// ── (1) `page`/`pages`-Formatierung ──────────────────────────────

#[test]
fn pages_wird_wie_page_formatiert() {
    for (format, aktuell, gesamt) in [("1", "1", "2"), ("I", "I", "II"), ("001", "001", "002"), ("1 / 1", "1", "2")] {
        let src = format!(
            "---\nuse:\n  - std/paper/a5\n  - std/comp/page-number\n---\n<page-number format=\"{format}\"/>\n\n<Footer>Seite {{page}} von {{pages}}</Footer>\n\nEins\n\n<typst>#std.pagebreak()</typst>\n\nZwei\n"
        );
        let p = Project::from_source(&src);
        let t = text(&p, None);
        assert!(t.contains(&format!("Seite {aktuell} von {gesamt}")), "Muster `{format}`: {t}");
    }
}

// ── (2) fehlplatzierte Slots ─────────────────────────────────────

#[test]
fn fehlplatzierter_slot_wird_gemeldet() {
    let p = files(&[
        (
            "+document.prs",
            "---\nuse: cmp/*.prs\n---\n<Karte>{#if true}<cmp slot=\"fuss\">Fuß</cmp>{/if}Text</Karte>\n",
        ),
        ("cmp/karte.prs", "---\n---\n<cmp><slot/></cmp>\n\n<cmp><slot name=\"fuss\">Standard</slot></cmp>\n"),
    ]);
    let m = meldungen(&p, None);
    assert!(m.contains("slot") || m.contains("Slot"), "fehlplatzierter Slot wird still verschluckt:\n{m}");
    assert!(m.contains("fuss"), "Meldung ohne Slot-Namen:\n{m}");
}

#[test]
fn direkter_slot_bleibt_ohne_meldung() {
    // Ein Slot-Element auf eigener Zeile ist ein direktes Kind – keine Meldung.
    let p = files(&[
        ("+document.prs", "---\nuse: cmp/*.prs\n---\n<Karte>\n<cmp slot=\"fuss\">Fuß</cmp>\n\nText\n</Karte>\n"),
        ("cmp/karte.prs", "---\n---\n<cmp><slot/></cmp>\n\n<cmp><slot name=\"fuss\">Standard</slot></cmp>\n"),
    ]);
    let m = meldungen(&p, None);
    assert!(m.trim().is_empty(), "erwartete keine Meldung, bekam:\n{m}");
    assert!(text(&p, None).contains("Fuß"));
}

// ── (2) `<Include>`-Frontmatter ──────────────────────────────────

#[test]
fn include_lang_gilt_fuer_filter() {
    let p = files(&[
        ("+document.prs", "---\n---\n<Include src=\"kapitel/*.prs\"/>\n"),
        ("kapitel/eins.prs", "---\nlang: en\n---\n{d | date(\"MMMM\")}|{1234.5 | eur}\n"),
    ]);
    let t = text(&p, Some(r#"{"d": "2026-12-06"}"#));
    assert!(t.contains("December"), "`lang: en` der Include-Datei erreicht den `date`-Filter nicht: {t}");
    assert!(t.contains("€1,234.50"), "`lang: en` der Include-Datei erreicht `eur` nicht: {t}");
}

#[test]
fn include_numbering_gilt_fuer_ueberschriften() {
    let p = files(&[
        ("+document.prs", "---\n---\n<Include src=\"kapitel/*.prs\"/>\n"),
        ("kapitel/eins.prs", "---\nnumbering: \"1.1\"\n---\n# Eins\n\nText\n"),
    ]);
    // Muster `1.1` nummeriert eine `#`-Überschrift (Ebene 1) als `1`.
    assert!(text(&p, None).contains("1 Eins"), "`numbering:` der Include-Datei wird ignoriert: {}", text(&p, None));
}

#[test]
fn include_page_regel_gilt() {
    let p = files(&[
        ("+document.prs", "---\n---\n<Include src=\"kapitel/*.prs\"/>\n"),
        ("kapitel/eins.prs", "---\n---\n<style>\n@page { size: A5; margin: 2cm; }\n</style>\n\nText\n"),
    ]);
    let c = code(&p, None);
    assert!(c.contains("#set std.page("), "`@page` der Include-Datei wird still ignoriert:\n{c}");
    assert!(c.contains("\"a5\""), "Seitenformat aus der Include-Datei fehlt:\n{c}");
}

// ── (2) komponenten-lokales `lang:` für Filter ───────────────────

#[test]
fn komponenten_lang_gilt_fuer_filter() {
    let p = files(&[
        ("+document.prs", "---\nlang: de\nuse: cmp/*.prs\n---\n<En/>\n\n<De/>\n"),
        ("cmp/en.prs", "---\nlang: en\n---\nA:[{1234.5 | eur}][{today | date(\"MMMM\")}]\n"),
        ("cmp/de.prs", "---\n---\nB:[{1234.5 | eur}][{today | date(\"MMMM\")}]\n"),
    ]);
    let t = text(&p, None);
    assert!(t.contains("A:[€1,234.50][January]"), "komponenten-lokales `lang: en` erreicht die Filter nicht: {t}");
    assert!(t.contains("B:[1.234,50\u{a0}€][Januar]"), "Dokumentsprache gilt nicht mehr für Komponenten ohne `lang:`: {t}");
}
