//! Props-, Daten- & Komponenten-Aufruf-Edge-Cases (todo.md, Runde 4):
//! Typst-Schlüsselwörter und reservierte Prop-Namen, Bindestriche, Prop-Defaults
//! für `color`/`date`/`length`, rekursives `shape()`, Typprüfung von Attributen,
//! doppelte Attribute/Slots und `fill_template`.

use papyros::{Diagnostic, Options, Project, parse_json};

fn files(list: &[(&str, &str)]) -> Project {
    Project::from_files(list.iter().map(|(k, v)| (k.to_string(), v.as_bytes().to_vec()))).expect("Projekt")
}

fn fehler_text(e: &[Diagnostic]) -> String {
    e.iter().map(|d| d.to_string()).collect::<Vec<_>>().join("\n")
}

/// Erzeugter Typst-Code (Codegen-Fehler sind hier ein Testfehler).
fn code(p: &Project, data: Option<&str>) -> String {
    let json = data.map(|d| parse_json(d).unwrap());
    let opts = Options { data: json.as_ref(), today: Some((2026, 1, 2)), ..Default::default() };
    match p.typst_source(&opts) {
        Ok(c) => c,
        Err(e) => panic!("Codegen-Fehler:\n{}", fehler_text(&e)),
    }
}

/// Fehlermeldungen aus dem Codegen (oder Panik, wenn keine kommt).
fn code_fehler(p: &Project, data: Option<&str>) -> String {
    let json = data.map(|d| parse_json(d).unwrap());
    let opts = Options { data: json.as_ref(), today: Some((2026, 1, 2)), ..Default::default() };
    match p.typst_source(&opts) {
        Ok(c) => panic!("Fehler erwartet, Codegen lief aber durch:\n{c}"),
        Err(e) => fehler_text(&e),
    }
}

fn seiten(p: &Project, data: Option<&str>) -> Vec<String> {
    let json = data.map(|d| parse_json(d).unwrap());
    let opts = Options { data: json.as_ref(), today: Some((2026, 1, 2)), ..Default::default() };
    match p.extract_text(&opts) {
        Ok(pages) => pages,
        Err(e) => panic!("Render-Fehler:\n{}", fehler_text(&e)),
    }
}

fn text(p: &Project, data: Option<&str>) -> String {
    seiten(p, data).join("\n")
}

// ── (1) Schlüsselwörter, reservierte Namen, `data` ───────────────

#[test]
fn typst_schluesselwort_als_prop_ist_ein_fehler() {
    for kw in
        ["in", "for", "let", "context", "if", "else", "while", "return", "import", "include", "set", "show", "none", "auto"]
    {
        let src = format!("---\nprops:\n  {kw}: string\n---\nHallo\n");
        let e = code_fehler(&Project::from_source(&src), None);
        assert!(e.contains("keyword"), "`{kw}` must be reported as keyword: {e}");
        assert!(e.contains(kw), "Meldung ohne Namen `{kw}`: {e}");
    }
}

#[test]
fn schluesselwort_als_datenfeld_wird_gemeldet() {
    // Ohne `props:` werden die Datenfelder zu Variablen – `for` ist aber kein gültiger
    // Typst-Bezeichner und darf nicht als `#let for = …` im Code landen.
    let p = Project::from_source("---\n---\nX={ok}\n");
    let c = code(&p, Some(r#"{"for": 1, "ok": 2}"#));
    assert!(!c.contains("#let for"), "`for` landet als Variable im Code:\n{c}");
    assert!(c.contains("#let ok = 2"), "gültige Datenfelder müssen gebunden bleiben:\n{c}");
    assert!(text(&p, Some(r#"{"for": 1, "ok": 2}"#)).contains("X=2"));
}

#[test]
fn data_prop_wird_nicht_still_ueberschrieben() {
    // `data` enthält alle Datenfelder – eine gleichnamige Prop würde still überschrieben.
    let p = Project::from_source("---\nprops:\n  data: string\n---\n{data}\n");
    let e = code_fehler(&p, Some(r#"{"data": "wert"}"#));
    assert!(e.contains("reserved"), "`data` must be reported as reserved: {e}");
}

#[test]
fn reservierte_prop_namen_sind_fehler() {
    for name in ["class", "style", "slot", "slots", "__slots", "__body"] {
        let src = format!("---\nprops:\n  {name}: string\n---\nHallo\n");
        let e = code_fehler(&Project::from_source(&src), None);
        assert!(e.contains("reserved"), "`{name}` must be reported as reserved: {e}");
    }
}

#[test]
fn bindestrich_prop_wird_abgelehnt_attribut_bleibt_erlaubt() {
    // `{first-name}` wird im Ausdruck als Subtraktion geparst – im Kopf deshalb klar ablehnen.
    let p = Project::from_source("---\nprops:\n  first-name: string\n---\n{first-name}\n");
    let e = code_fehler(&p, None);
    assert!(e.contains("first_name"), "Hinweis auf `first_name` fehlt: {e}");

    // Attribute dürfen weiter `first-name` schreiben (`norm_key` vergleicht ohne `-`/`_`).
    let p = files(&[
        ("+document.ppr", "---\nuse: comp/*.ppr\n---\n<Gruss first-name=\"Max\"/>\n"),
        ("comp/gruss.ppr", "---\nprops:\n  first_name: string\n---\nHallo {first_name}\n"),
    ]);
    assert!(text(&p, None).contains("Hallo Max"), "Attribut `first-name` erreicht die Prop nicht");
}

#[test]
fn bindestrich_in_objektfeldern_wird_abgelehnt() {
    let p = Project::from_source("---\nprops:\n  user: { first-name: string }\n---\nHallo\n");
    let e = code_fehler(&p, None);
    assert!(e.contains("first_name"), "Hinweis auf `first_name` fehlt: {e}");
}

// ── (1) dynamische Klassen, doppelte Attribute & Slots ───────────

const KARTE: &str = "---\nprops:\n  titel: string = \"Karte\"\n---\n<comp style=\"padding: 1mm\"><slot/></comp>\n";

#[test]
fn dynamische_klasse_auf_custom_komponente() {
    let p = files(&[
        (
            "+document.ppr",
            "---\nuse: comp/*.ppr\nprops:\n  cls: string = \"rot\"\n---\n<style>\n.rot { color: #e63946; }\n</style>\n\n<Karte class={cls} titel=\"A\">Inhalt</Karte>\n",
        ),
        ("comp/karte.ppr", KARTE),
    ]);
    let c = code(&p, None);
    assert!(c.contains("__cls"), "dynamische Klasse wird nicht angewendet:\n{c}");
    assert!(c.contains("#__c_Karte("), "Komponentenaufruf fehlt:\n{c}");
    assert!(text(&p, None).contains("Inhalt"));
}

#[test]
fn display_grid_auf_custom_komponente_bleibt_erhalten() {
    let p = files(&[
        (
            "+document.ppr",
            "---\nuse: comp/*.ppr\n---\n<style>\n.gitter { display: grid; grid-template-columns: 1fr 1fr; gap: 2mm; }\n</style>\n\n<Karte class=\"gitter\" titel=\"A\">Inhalt</Karte>\n",
        ),
        ("comp/karte.ppr", KARTE),
    ]);
    let c = code(&p, None);
    assert!(c.contains("std.grid("), "Grid fehlt:\n{c}");
    assert!(c.contains("#__c_Karte("), "Komponentenaufruf wird von der Grid-Zelle verschluckt:\n{c}");
    let t = text(&p, None);
    assert!(t.contains("Inhalt"), "Komponenteninhalt fehlt in der Ausgabe: {t}");
}

#[test]
fn doppelte_attribute_werden_gemeldet() {
    let p = files(&[
        ("+document.ppr", "---\nuse: comp/*.ppr\n---\n<Karte titel=\"A\" titel=\"B\">x</Karte>\n"),
        ("comp/karte.ppr", KARTE),
    ]);
    let e = code_fehler(&p, None);
    assert!(e.contains("duplicate"), "duplicate attribute not reported: {e}");
    assert!(e.contains("titel"), "Meldung ohne Attributnamen: {e}");
}

#[test]
fn doppelte_benannte_slots_werden_gemeldet() {
    let p = files(&[
        (
            "+document.ppr",
            "---\nuse: comp/*.ppr\n---\n<Karte>\n<comp slot=\"fuss\">eins</comp>\n<comp slot=\"fuss\">zwei</comp>\n</Karte>\n",
        ),
        ("comp/karte.ppr", "---\n---\n<slot/>\n\n<slot name=\"fuss\"/>\n"),
    ]);
    let e = code_fehler(&p, None);
    assert!(e.contains("duplicate"), "duplicate slot not reported: {e}");
    assert!(e.contains("fuss"), "Meldung ohne Slot-Namen: {e}");
}

// ── (2) Prop-Defaults für date/color/length ──────────────────────

#[test]
fn farbname_als_default_und_attribut() {
    let p = Project::from_source("---\nprops:\n  akzent: color = navy\n---\nX\n");
    let c = code(&p, None);
    assert!(c.contains("std.rgb(\"#000080\")"), "Farbname `navy` wird nicht zur Farbe: {c}");

    // In Anführungszeichen darf der Farbname genauso funktionieren.
    let p = Project::from_source("---\nprops:\n  akzent: color = \"navy\"\n---\nX\n");
    assert!(code(&p, None).contains("std.rgb(\"#000080\")"));

    // Hex-Werte und String-Attribute ebenso.
    let p = Project::from_source("---\nprops:\n  akzent: color = \"#e63946\"\n---\nX\n");
    assert!(code(&p, None).contains("std.rgb(\"#e63946\")"));

    let p = files(&[
        ("+document.ppr", "---\nuse: comp/*.ppr\n---\n<Probe farbe=\"navy\"/>\n"),
        ("comp/probe.ppr", "---\nprops:\n  farbe: color\n---\nX\n"),
    ]);
    assert!(code(&p, None).contains("std.rgb(\"#000080\")"), "Attribut `farbe=\"navy\"` wird nicht zur Farbe");
    assert!(text(&p, None).contains("X"));
}

#[test]
fn datum_default_wird_nicht_als_subtraktion_geparst() {
    let p = Project::from_source("---\nprops:\n  start: date = 2026-01-01\n---\nX\n");
    let c = code(&p, None);
    assert!(c.contains("std.datetime(year: 2026, month: 1, day: 1)"), "Datum-Default falsch übersetzt: {c}");

    // Auch in Anführungszeichen (dann ist es kein YAML-Datum).
    let p = Project::from_source("---\nprops:\n  start: date = \"2026-01-01\"\n---\nX\n");
    assert!(code(&p, None).contains("std.datetime(year: 2026, month: 1, day: 1)"));
}

#[test]
fn laengen_default_bleibt_laenge() {
    let p = Project::from_source("---\nprops:\n  breite: length = 3cm\n  rand: length = \"10mm\"\n---\nX\n");
    let c = code(&p, None);
    assert!(c.contains("#let breite = 3cm"), "Längen-Default falsch: {c}");
    assert!(c.contains("#let rand = 10mm"), "Längen-Default in Anführungszeichen falsch: {c}");
}

#[test]
fn dynamische_attribute_werden_typspezifisch_konvertiert() {
    let p = files(&[
        (
            "+document.ppr",
            "---\nuse: comp/*.ppr\nprops:\n  hex: string = \"#e63946\"\n  iso: string = \"2026-01-02\"\n  laenge: string = \"3cm\"\n---\n<Probe farbe={hex} datum={iso} breite={laenge}/>\n",
        ),
        ("comp/probe.ppr", "---\nprops:\n  farbe: color\n  datum: date\n  breite: length\n---\nP\n"),
    ]);
    let c = code(&p, None);
    assert!(c.contains("__pp_color_val(("), "dynamische Farbe ohne Farb-Konvertierung:\n{c}");
    assert!(c.contains("__pp_date(("), "dynamisches Datum ohne Datums-Konvertierung:\n{c}");
    assert!(c.contains("__pp_len_val(("), "dynamische Länge ohne Längen-Konvertierung:\n{c}");
    assert!(text(&p, None).contains("P"), "dynamische Attribute lassen sich nicht rendern");
}

#[test]
fn fehler_in_verschachteltem_objekt_default_ist_ein_fehler() {
    let p = Project::from_source("---\nprops:\n  user: { name: string = 1 +, alter: number = 2 }\n---\n{user.name}\n");
    let e = code_fehler(&p, Some(r#"{"user": {}}"#));
    assert!(e.contains("name"), "verschachtelter Default-Fehler wird still verschluckt: {e}");
}

// ── (3) rekursives shape(), Attribut-Typprüfung ──────────────────

#[test]
fn verschachtelte_objekte_und_listen_werden_rekursiv_normalisiert() {
    // Verschachtelte Objekte sind optional (`?`), damit ihre Standardwerte greifen;
    // `?`/`=` gehen in YAML nur als Text, weil nach `{…}` kein `?` erlaubt ist.
    let struktur = "props:\n  user:\n    name: string\n    addr: \"{ city: string = \\\"Berlin\\\", zip: string = \\\"10115\\\" }?\"\n  posten:\n    - text: string\n      meta: \"{ note: string = \\\"—\\\" }?\"\n";
    let p = files(&[
        ("+document.ppr", &format!("---\nuse: comp/*.ppr\n{struktur}---\n<Karte user={{user}} posten={{posten}}/>\n")),
        (
            "comp/karte.ppr",
            &format!("---\n{struktur}---\n{{user.name}}|{{user.addr.city}}|{{user.addr.zip}}|{{#each posten as p}}{{p.text}}:{{p.meta.note}}{{/each}}\n"),
        ),
    ]);
    let daten = r#"{"user": {"name": "A"}, "posten": [{"text": "T"}]}"#;
    let c = code(&p, Some(daten));
    assert!(
        c.matches("__pp_obj(").count() >= 4,
        "verschachtelte Objekte werden nicht rekursiv normalisiert (nur {} Aufrufe):\n{c}",
        c.matches("__pp_obj(").count()
    );
    let t = text(&p, Some(daten));
    assert!(t.contains("A|Berlin|10115"), "verschachtelte Standardwerte fehlen: {t}");
    assert!(t.contains("T:—"), "Standardwert im Listeneintrag fehlt: {t}");
}

#[test]
fn liste_und_objekt_lehnen_string_attribut_ab() {
    let p = files(&[
        ("+document.ppr", "---\nuse: comp/*.ppr\n---\n<Probe liste=\"a, b\"/>\n"),
        ("comp/probe.ppr", "---\nprops:\n  liste: [string]\n---\nX\n"),
    ]);
    let e = code_fehler(&p, None);
    assert!(e.contains("list"), "string for list prop not reported: {e}");

    let p = files(&[
        ("+document.ppr", "---\nuse: comp/*.ppr\n---\n<Probe kunde=\"Max\"/>\n"),
        ("comp/probe.ppr", "---\nprops:\n  kunde: { name: string }\n---\nX\n"),
    ]);
    let e = code_fehler(&p, None);
    assert!(e.contains("object"), "string for object prop not reported: {e}");
}

#[test]
fn zahl_attribut_lehnt_nan_und_inf_ab() {
    for wert in ["NaN", "inf", "-inf", "Infinity"] {
        let p = files(&[
            ("+document.ppr", &format!("---\nuse: comp/*.ppr\n---\n<Probe wert=\"{wert}\"/>\n")),
            ("comp/probe.ppr", "---\nprops:\n  wert: number\n---\nX\n"),
        ]);
        let e = code_fehler(&p, None);
        assert!(e.contains("number"), "`{wert}` accepted as number: {e}");
    }
}

#[test]
fn bool_attribut_ist_case_insensitiv() {
    let p = files(&[
        ("+document.ppr", "---\nuse: comp/*.ppr\n---\n<Probe an=\"True\"/> <Probe an=\"False\"/>\n"),
        ("comp/probe.ppr", "---\nprops:\n  an: bool\n---\nAN={an}\n"),
    ]);
    let t = text(&p, None);
    assert!(t.contains("AN=true"), "{t}");
    assert!(t.contains("AN=false"), "{t}");
}

// ── (3) fill_template ────────────────────────────────────────────

#[test]
fn fill_template_verdoppelt_den_prefix_nicht() {
    // Ungeschlossenes `{` bleibt stehen – das Präfix darf nicht ein zweites Mal davor.
    let p = Project::from_source("---\noutput: \"Brief-{name\"\n---\nHallo\n");
    assert_eq!(p.output_name(None, None), "Brief-_name.pdf");

    // Normalfall bleibt: der Platzhalter wird aus den Daten gefüllt.
    let p = Project::from_source("---\noutput: \"Brief-{kunde.name}\"\n---\nHallo\n");
    let data = parse_json(r#"{"kunde": {"name": "Muster"}}"#).unwrap();
    assert_eq!(p.output_name(Some(&data), None), "Brief-Muster.pdf");
}