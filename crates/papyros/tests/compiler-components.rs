//! Projekt-Laden: Komponentennamen, Duplikate, Reihenfolge, `use:` und `<Include>`.

use papyros::{Options, Project};

fn files(list: &[(&str, &str)]) -> Project {
    Project::from_files(list.iter().map(|(k, v)| (k.to_string(), v.as_bytes().to_vec()))).expect("Projekt")
}

/// Nur erzeugten Typst-Code (kein Typst-Lauf) – schnell.
fn source(p: &Project) -> Result<String, String> {
    p.typst_source(&Options::default()).map_err(|e| e.iter().map(|d| d.to_string()).collect::<Vec<_>>().join("\n"))
}

/// Wirklich kompilieren (für Fehler, die erst Typst sieht, z. B. Reihenfolge).
fn render(p: &Project) -> Result<usize, String> {
    p.render(&Options::default()).map(|o| o.pages).map_err(|e| e.iter().map(|d| d.to_string()).collect::<Vec<_>>().join("\n"))
}

fn must_fail(r: Result<impl std::fmt::Debug, String>) -> String {
    match r {
        Ok(v) => panic!("Fehler erwartet, bekam: {v:?}"),
        Err(e) => e,
    }
}

// ── Komponenten-Dateinamen ────────────────────────────────────────────

#[test]
fn komponentenname_mit_punkt_ist_ein_fehler() {
    let p = files(&[("+document.ppr", "---\nuse: comp/*.ppr\n---\n<CardV2/>\n"), ("comp/card.v2.ppr", "Karte")]);
    let e = must_fail(source(&p));
    assert!(e.contains("comp/card.v2.ppr"), "Datei fehlt in der Meldung: {e}");
    assert!(e.contains("Card.v2"), "Name fehlt in der Meldung: {e}");
    assert!(e.contains("rename the file"), "hint missing: {e}");
}

#[test]
fn komponentenname_ohne_buchstaben_ist_ein_fehler() {
    let p = files(&[("+document.ppr", "---\nuse: [comp/2karten.ppr]\n---\nText\n"), ("comp/2karten.ppr", "Karte")]);
    let e = must_fail(source(&p));
    assert!(e.contains("2karten"), "Datei fehlt in der Meldung: {e}");
}

// ── Duplikate ─────────────────────────────────────────────────────────

#[test]
fn duplikat_ueber_use_transitiv() {
    // `a/Card.ppr` zieht selbst `b/Card.ppr` herein – gleicher Komponentenname.
    let p = files(&[
        ("+document.ppr", "---\nuse: a/Card.ppr\n---\n<Card/>\n"),
        ("a/Card.ppr", "---\nuse: ../b/Card.ppr\n---\nA\n"),
        ("b/Card.ppr", "B\n"),
    ]);
    let e = must_fail(source(&p));
    assert!(e.contains("duplicate"), "unexpected message: {e}");
    assert!(e.contains("a/Card.ppr") && e.contains("b/Card.ppr"), "Pfade fehlen: {e}");
}

#[test]
fn duplikat_direkt() {
    let p = files(&[
        ("+document.ppr", "---\nuse: [a/Card.ppr, b/Card.ppr]\n---\n<Card/>\n"),
        ("a/Card.ppr", "A\n"),
        ("b/Card.ppr", "B\n"),
    ]);
    let e = must_fail(source(&p));
    assert!(e.contains("duplicate"), "unexpected message: {e}");
}

// ── Topologische Sortierung ───────────────────────────────────────────

#[test]
fn reihenfolge_ueber_fussnote() {
    let p = files(&[
        ("+document.ppr", "---\nuse: [a.ppr, b.ppr]\n---\n<A/>\n\n<B/>\n"),
        ("a.ppr", "Ein Satz mit Fußnote[^1].\n\n[^1]: Siehe <B/>.\n"),
        ("b.ppr", "<comp>B</comp>\n"),
    ]);
    let r = render(&p);
    assert!(r.is_ok(), "Fußnoten-Abhängigkeit nicht berücksichtigt: {r:?}");
}

#[test]
fn reihenfolge_ueber_typst_block() {
    let p = files(&[
        ("+document.ppr", "---\nuse: [a.ppr, b.ppr]\n---\n<A/>\n\n<B/>\n"),
        ("a.ppr", "<typst>#__c_B()</typst>\n\nText\n"),
        ("b.ppr", "<comp>B</comp>\n"),
    ]);
    let r = render(&p);
    assert!(r.is_ok(), "`__c_*`-Aufruf im <typst>-Block nicht berücksichtigt: {r:?}");
}

#[test]
fn reihenfolge_ueber_include_datei() {
    // `a.ppr` bindet eine Datei ein, die `<B/>` benutzt → B muss zuerst definiert sein.
    let p = files(&[
        ("+document.ppr", "---\nuse: [a.ppr, b.ppr]\n---\n<Include src=\"teil.ppr\"/>\n\n<A/>\n\n<B/>\n"),
        ("a.ppr", "<Include src=\"teil.ppr\"/>\n\nA\n"),
        ("teil.ppr", "Siehe <B/>.\n"),
        ("b.ppr", "<comp>B</comp>\n"),
    ]);
    let r = render(&p);
    assert!(r.is_ok(), "Abhängigkeit über <Include> nicht berücksichtigt: {r:?}");
}

// ── <Include>-Globs ──────────────────────────────────────────────────

#[test]
fn include_glob_ungueltig_ist_ein_fehler() {
    let p = files(&[("+document.ppr", "# Titel\n\n<Include src=\"kap[1.ppr\"/>\n"), ("kap/1.ppr", "eins\n")]);
    let e = must_fail(source(&p));
    assert!(e.contains("kap[1.ppr"), "Muster fehlt in der Meldung: {e}");
    assert!(e.contains("glob pattern"), "unexpected message: {e}");
}

#[test]
fn include_glob_ohne_treffer_ist_ein_fehler() {
    let p = files(&[("+document.ppr", "# Titel\n\n<Include src=\"kapitel/*.ppr\"/>\n"), ("kap/1.ppr", "eins\n")]);
    let e = must_fail(source(&p));
    assert!(e.contains("kapitel/*.ppr"), "Muster fehlt in der Meldung: {e}");
}

// ── `use:`-Ordner ────────────────────────────────────────────────────

#[test]
fn use_ordner_wie_use_glob() {
    let projekt = |use_zeile: &str| {
        files(&[
            ("+document.ppr", &format!("---\nuse: {use_zeile}\n---\n<comp class=\"karte\"><Card/></comp>\n")),
            ("comp/card.ppr", "<comp class=\"karte\">Karte</comp>\n"),
            ("comp/stil.css", ".karte { font-weight: bold; }\n"),
        ])
    };
    let ordner = source(&projekt("comp")).expect("use: comp");
    let glob = source(&projekt("comp/*")).expect("use: comp/*");
    assert_eq!(ordner, glob, "`use: comp` und `use: comp/*` erzeugen unterschiedlichen Code");
}

#[test]
fn use_ordner_meldet_unbekannten_dateityp() {
    let projekt = |use_zeile: &str| {
        files(&[
            ("+document.ppr", &format!("---\nuse: {use_zeile}\n---\n<Card/>\n")),
            ("comp/card.ppr", "Karte\n"),
            ("comp/notizen.txt", "intern\n"),
        ])
    };
    let ordner = must_fail(source(&projekt("comp")));
    let glob = must_fail(source(&projekt("comp/*")));
    assert!(ordner.contains("notizen.txt"), "Meldung unerwartet: {ordner}");
    assert!(glob.contains("notizen.txt"), "Meldung unerwartet: {glob}");
}
