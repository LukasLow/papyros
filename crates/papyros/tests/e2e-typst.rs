//! End-to-End: Was bisher nur im erzeugten Typst-Code geprüft wurde, muss
//! tatsächlich im PDF stehen.
//!
//! Die reinen Codegen-Snapshots (`snapshots.rs`) und die Unit-Tests in
//! `expr.rs` prüfen Zeichenketten – hier wird kompiliert und der Text der Seiten
//! ausgelesen. Nur so fällt auf, wenn eine Typst-Funktion anders heißt als
//! gedacht oder ein `#set` in einem Block verpufft.

use papyros::{Options, Project};

fn projekt(quelle: &str) -> Project {
    Project::from_source(quelle)
}

/// Text einer jeden Seite; panikt mit dem Typst-Code, falls die Kompilierung scheitert.
fn seiten(p: &Project) -> Vec<String> {
    let opts = Options { data: None, today: Some((2026, 12, 6)) };
    match p.extract_text(&opts) {
        Ok(seiten) => seiten,
        Err(errors) => {
            let src = p.typst_source(&opts).unwrap_or_default();
            panic!("\n{}\n--- Typst ---\n{src}", errors.iter().map(|e| e.to_string()).collect::<Vec<_>>().join("\n"))
        }
    }
}

/// Seiten ohne Leerraum – Seitenzahlen landen je nach Satz mit oder ohne
/// Abstand im Text („1 / 3“ vs. „1/3“).
fn kompakt(seite: &str) -> String {
    seite.chars().filter(|c| !c.is_whitespace()).collect()
}

#[test]
fn comprehension_rendert_die_berechneten_werte() {
    // Bisher nur als Typst-String geprüft (`.map(x => …)`) – hier muss das
    // Ergebnis auch ankommen.
    let p = projekt(
        "---\nuse: std/paper/a5\n---\n\
         {#each [x * 2 for x in [1, 2, 3]] as n}\n- Wert {n}\n{/each}\n",
    );
    let text = seiten(&p).join("\n");
    for erwartet in ["Wert 2", "Wert 4", "Wert 6"] {
        assert!(text.contains(erwartet), "„{erwartet}“ fehlt im gerenderten Text: {text}");
    }
}

#[test]
#[ignore = "wartet auf fix/todo-fixes bzw. fix/std-comp"]
fn comprehension_mit_tuple_unpacking_rendert_index_und_wert() {
    // `[i + x for i, x in enumerate(xs)]` erzeugt derzeit `.map((i, x) => …)`
    // statt `.map(((i, x)) => …)` – Typst meldet dann „missing argument: x“.
    let p = projekt(
        "---\nuse: std/paper/a5\n---\n\
         {#each [i + x for i, x in enumerate([10, 20, 30])] as n}\n- Ergebnis {n}\n{/each}\n",
    );
    let text = seiten(&p).join("\n");
    for erwartet in ["Ergebnis 10", "Ergebnis 21", "Ergebnis 32"] {
        assert!(text.contains(erwartet), "„{erwartet}“ fehlt im gerenderten Text: {text}");
    }
}

#[test]
#[ignore = "wartet auf fix/todo-fixes bzw. fix/std-comp"]
fn page_number_komponente_rendert_seitenzahlen() {
    // `<page-number format="1 / 1"/>` setzt `#set std.page(numbering: …)` in einem
    // leeren Komponenten-Block; das `#set` verpufft und es erscheint keine Zahl.
    let p = projekt(
        "---\nuse:\n  - std/paper/a5\n  - std/comp/page-number\n---\n\
         <page-number format=\"1 / 1\"/>\n\n# Seite eins\n\n\
         <cmp style=\"break-before: page\">Seite zwei</cmp>\n\n\
         <cmp style=\"break-before: page\">Seite drei</cmp>\n",
    );
    let seiten = seiten(&p);
    assert_eq!(seiten.len(), 3, "drei Seiten erwartet: {seiten:?}");
    for (i, seite) in seiten.iter().enumerate() {
        // Format „1 / 1“ meint „Seite / Seitenzahl gesamt“.
        let erwartet = format!("{}/3", i + 1);
        let text = kompakt(seite);
        assert!(text.contains(&erwartet), "Seitenzahl „{erwartet}“ fehlt auf Seite {}: {text:?}", i + 1);
    }
}

#[test]
#[ignore = "wartet auf fix/todo-fixes bzw. fix/std-comp"]
fn page_number_format_und_start_werden_angewendet() {
    // `format` und `start` der Komponente müssen die Nummerierung wirklich setzen:
    // römische Ziffern ab 5 auf der ersten Seite.
    let p = projekt(
        "---\nuse:\n  - std/paper/a5\n  - std/comp/page-number\n---\n\
         <page-number format=\"i\" start={5}/>\n\n# Seite eins\n\n\
         <cmp style=\"break-before: page\">Seite zwei</cmp>\n",
    );
    let seiten = seiten(&p);
    assert_eq!(seiten.len(), 2, "zwei Seiten erwartet: {seiten:?}");
    assert!(kompakt(&seiten[0]).contains('v'), "Seite 1 muss die Nummer v tragen: {:?}", seiten[0]);
    assert!(kompakt(&seiten[1]).contains("vi"), "Seite 2 muss die Nummer vi tragen: {:?}", seiten[1]);
}
