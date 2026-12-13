//! Dynamische Klassen und fehlende Druck-/Layout-Eigenschaften (todo.md):
//! ein gemeinsamer Styling-Pfad für `class="…"` und `class={…}` (Grid/Flex, `position`,
//! `transform`, `columns`, Seitenränder, `break-before`, `.cls element`), dazu
//! `overflow: hidden`, `flex-wrap: wrap`, `max-width`/`max-height` und PDF-Metadaten
//! (`description`, `keywords`, `date`) aus dem Kopf.

use papyros::{Diagnostic, Options, Project};

fn files(list: &[(&str, &str)]) -> Project {
    Project::from_files(list.iter().map(|(k, v)| (k.to_string(), v.as_bytes().to_vec()))).expect("Projekt")
}

fn fehler_text(e: &[Diagnostic]) -> String {
    e.iter().map(|d| d.to_string()).collect::<Vec<_>>().join("\n")
}

/// Erzeugter Typst-Code (Codegen-Fehler sind hier ein Testfehler).
fn code(p: &Project) -> String {
    match p.typst_source(&Options::default()) {
        Ok(c) => c,
        Err(e) => panic!("Codegen-Fehler:\n{}", fehler_text(&e)),
    }
}

fn source_code(src: &str) -> String {
    code(&Project::from_source(src))
}

/// Gerenderter Text je Seite (Render-Fehler mit Typst-Code als Panik).
fn seiten(p: &Project) -> Vec<String> {
    match p.extract_text(&Options::default()) {
        Ok(s) => s,
        Err(e) => {
            let c = p.typst_source(&Options::default()).unwrap_or_default();
            panic!("Render-Fehler:\n{}\n--- Typst ---\n{c}", fehler_text(&e))
        }
    }
}

fn text(p: &Project) -> String {
    seiten(p).join("\n")
}

fn source_text(src: &str) -> String {
    text(&Project::from_source(src))
}

/// SVG der ersten Seite.
fn svg(p: &Project) -> String {
    match p.render_svg(&Options::default()) {
        Ok(s) => s.pages.into_iter().next().unwrap_or_default(),
        Err(e) => {
            let c = p.typst_source(&Options::default()).unwrap_or_default();
            panic!("Render-Fehler:\n{}\n--- Typst ---\n{c}", fehler_text(&e))
        }
    }
}

/// Warnungen eines Durchlaufs (Codegen + Typst).
fn warnings(p: &Project) -> String {
    match p.check(&Options::default()) {
        Ok(w) => fehler_text(&w),
        Err(e) => panic!("Fehler erwartet keine:\n{}", fehler_text(&e)),
    }
}

/// PDF-Bytes als durchsuchbarer Text (Metadaten stehen als ASCII im Info-Dict).
fn pdf_text(p: &Project) -> String {
    match p.render(&Options::default()) {
        Ok(o) => String::from_utf8_lossy(&o.pdf).to_string(),
        Err(e) => panic!("Render-Fehler:\n{}", fehler_text(&e)),
    }
}

// ── (1) Ein Styling-Pfad für `class="…"` und `class={…}` ──────────

/// Dokument mit einer Klasse `gitter` (Raster), die per Ausdruck gewählt wird.
fn grid_projekt() -> Project {
    files(&[(
        "+document.ppr",
        "---\nprops:\n  cls: string = \"gitter\"\n---\n<style>\n\
         .gitter { display: grid; grid-template-columns: 1fr 1fr; gap: 2mm; }\n</style>\n\n\
         <comp class={cls}>\n<comp>A</comp>\n<comp>B</comp>\n</comp>\n",
    )])
}

#[test]
fn dynamische_klasse_macht_grid() {
    let p = grid_projekt();
    let c = code(&p);
    assert!(c.contains("std.grid("), "dynamische Klasse ohne Raster:\n{c}");
    assert!(c.contains("columns: (1fr, 1fr)"), "Spalten fehlen:\n{c}");
    let t = text(&p);
    assert!(t.contains('A') && t.contains('B'), "{t}");
}

#[test]
fn dynamische_klasse_und_style_sind_kombinierbar() {
    // `style` (hier Flex) darf durch eine dynamische Klasse nicht verloren gehen.
    let p = files(&[(
        "+document.ppr",
        "---\nprops:\n  ton: string = \"laut\"\n---\n<style>\n.laut { color: #e63946; }\n</style>\n\n\
         <comp class={ton} style=\"display: flex; gap: 3mm; padding: 2mm\">\n<comp>A</comp>\n<comp>B</comp>\n</comp>\n",
    )]);
    let c = code(&p);
    assert!(c.contains("std.grid("), "Flex aus `style` verloren:\n{c}");
    assert!(c.contains("inset: (top: 2mm"), "Padding aus `style` verloren:\n{c}");
    assert!(c.contains("#e63946"), "Klassenfarbe fehlt:\n{c}");
    let t = text(&p);
    assert!(t.contains('A') && t.contains('B'), "{t}");
}

#[test]
fn dynamische_klasse_positioniert_absolut() {
    let c = source_code(
        "---\nprops:\n  cls: string = \"stempel\"\n---\n<style>\n\
         .stempel { position: absolute; top: 2mm; left: 3mm; }\n</style>\n\n\
         <comp class={cls}>Stempel</comp>\n",
    );
    assert!(c.contains("std.place(std.top + std.left"), "Positionierung verloren:\n{c}");
}

#[test]
fn dynamische_klasse_dreht() {
    let c = source_code(
        "---\nprops:\n  cls: string = \"gedreht\"\n---\n<style>\n.gedreht { transform: rotate(-8deg); }\n</style>\n\n\
         <comp class={cls}>Gedreht</comp>\n",
    );
    assert!(c.contains("std.rotate(-8deg"), "Drehung verloren:\n{c}");
}

#[test]
fn dynamische_klasse_setzt_spalten() {
    let c = source_code(
        "---\nprops:\n  cls: string = \"zwei\"\n---\n<style>\n.zwei { columns: 2; }\n</style>\n\n\
         <comp class={cls}>Absatz</comp>\n",
    );
    assert!(c.contains("std.columns(2"), "Spaltensatz verloren:\n{c}");
}

#[test]
fn dynamische_klasse_setzt_seitenraender() {
    let c = source_code(
        "---\nprops:\n  cls: string = \"versatz\"\n---\n<style>\n.versatz { margin-left: 5mm; }\n</style>\n\n\
         <comp class={cls}>Versatz</comp>\n",
    );
    assert!(c.contains("std.pad(left: 5mm"), "Seitenrand verloren:\n{c}");
}

#[test]
fn dynamische_klasse_bricht_die_seite() {
    let p = Project::from_source(
        "---\nprops:\n  cls: string = \"neu\"\n---\n<style>\n.neu { break-before: page; }\n</style>\n\n\
         Erste Seite\n\n<comp class={cls}>Zweite Seite</comp>\n",
    );
    let s = seiten(&p);
    assert_eq!(s.len(), 2, "Seitenumbruch fehlt: {s:?}");
    assert!(s[1].contains("Zweite Seite"), "{s:?}");
}

#[test]
fn dynamische_klasse_wirkt_auf_unterelemente() {
    // `.karte h2` (Klassen-Element-Regel) ging bei dynamischer Klasse still verloren.
    let p = Project::from_source(
        "---\nprops:\n  cls: string = \"karte\"\n---\n<style>\n.karte h2 { color: #ff00fe; }\n</style>\n\n\
         <comp class={cls}>\n## Titel\n</comp>\n",
    );
    let c = code(&p);
    assert!(c.contains("#ff00fe"), "Unterelement-Regel verloren:\n{c}");
    assert!(text(&p).contains("Titel"));
}

#[test]
fn dynamische_klasse_waehlt_das_layout_zur_laufzeit() {
    // Zwei Klassen mit unterschiedlichem Layout: welche gilt, entscheidet erst der Wert.
    let quelle = |cls: &str| {
        format!(
            "---\nprops:\n  cls: string = \"{cls}\"\n---\n<style>\n\
             .gitter {{ display: grid; grid-template-columns: 1fr 1fr; gap: 2mm; }}\n\
             .reihe {{ display: flex; justify-content: space-between; gap: 1mm; }}\n</style>\n\n\
             <comp class={{cls}}>\n<comp>Links</comp>\n<comp>Rechts</comp>\n</comp>\n"
        )
    };
    let raster = Project::from_source(&quelle("gitter"));
    let reihe = Project::from_source(&quelle("reihe"));
    let c1 = code(&raster);
    let c2 = code(&reihe);
    assert!(c1.contains("std.grid(columns: (1fr, 1fr)"), "Raster-Variante fehlt:\n{c1}");
    // `justify-content: space-between` verteilt den Freiraum über dehnbare Spalten.
    assert!(c2.contains(".intersperse(1fr)"), "Flex-Variante fehlt:\n{c2}");
    // Wie in der Kaskade gewinnt die später definierte Klasse (`.reihe`), deshalb wird
    // sie zuerst geprüft.
    assert!(
        c1.contains("if \"reihe\" in __cls") && c1.contains("else if \"gitter\" in __cls"),
        "Auswahl zur Laufzeit fehlt:\n{c1}"
    );
    for p in [&raster, &reihe] {
        let t = text(p);
        assert!(t.contains("Links") && t.contains("Rechts"), "{t}");
    }
}

#[test]
fn dynamische_klasse_ohne_layout_bleibt_block() {
    // Nur Farbe: kein Raster, kein zusätzlicher Layout-Zweig.
    let p = Project::from_source(
        "---\nprops:\n  cls: string = \"rot\"\n---\n<style>\n.rot { color: #e63946; }\n</style>\n\n\
         <comp class={cls}>Hallo</comp>\n",
    );
    let c = code(&p);
    assert!(c.contains("if \"rot\" in __cls"), "Klassenprüfung fehlt:\n{c}");
    assert!(!c.contains("std.grid("), "unerwartetes Raster:\n{c}");
    assert!(text(&p).contains("Hallo"));
}

#[test]
fn dynamische_klasse_mit_statischem_anteil() {
    // `class="box {ton}"`: der feste Anteil bringt Abstände, der Ausdruck die Farbe.
    let p = Project::from_source(
        "---\nprops:\n  ton: string = \"rot\"\n---\n<style>\n\
         .box { padding: 2mm; }\n.rot { color: #e63946; }\n</style>\n\n\
         <comp class=\"box {ton}\">Hallo</comp>\n",
    );
    let c = code(&p);
    assert!(c.contains("inset: (top: 2mm"), "fester Klassenanteil fehlt:\n{c}");
    assert!(c.contains("#e63946"), "dynamischer Klassenanteil fehlt:\n{c}");
    assert!(text(&p).contains("Hallo"));
}

#[test]
fn dynamische_klasse_blendet_aus() {
    let p = Project::from_source(
        "---\nprops:\n  cls: string = \"weg\"\n---\n<style>\n.weg { display: none; }\n</style>\n\n\
         <comp class={cls}>Unsichtbar</comp>\n\nSichtbar\n",
    );
    let t = text(&p);
    assert!(!t.contains("Unsichtbar"), "`display: none` wirkt nicht: {t}");
    assert!(t.contains("Sichtbar"), "{t}");

    // Auch `style="display: none"` mit dynamischer Klasse bleibt unsichtbar.
    let q = Project::from_source(
        "---\nprops:\n  cls: string = \"rot\"\n---\n<style>\n.rot { color: #e63946; }\n</style>\n\n\
         <comp class={cls} style=\"display: none\">Weg</comp>\n\nDa\n",
    );
    let t = text(&q);
    assert!(!t.contains("Weg"), "`style`-`display: none` wirkt nicht: {t}");
    assert!(t.contains("Da"), "{t}");
}

#[test]
fn style_schlaegt_dynamische_klasse() {
    // Inline-`style` gewinnt gegen die Klasse – auch beim Layout.
    let p = Project::from_source(
        "---\nprops:\n  cls: string = \"gitter\"\n---\n<style>\n\
         .gitter { display: grid; grid-template-columns: 1fr 1fr; gap: 2mm; }\n</style>\n\n\
         <comp class={cls} style=\"display: flex; gap: 2mm\">\n<comp>A</comp>\n<comp>B</comp>\n</comp>\n",
    );
    let c = code(&p);
    assert!(!c.contains("std.grid(columns: (1fr, 1fr)"), "Klassen-Layout schlägt `style`:\n{c}");
    assert!(c.contains("std.grid("), "Flex aus `style` fehlt:\n{c}");
    let t = text(&p);
    assert!(t.contains('A') && t.contains('B'), "{t}");
}

// ── (2) Druck-/Layout-Eigenschaften ──────────────────────────────

#[test]
fn overflow_hidden_schneidet_ab() {
    let kachel = "---\n---\n<style>\n.kachel { height: 8mm; overflow: hidden; }\n</style>\n\n\
                  <comp class=\"kachel\">Ein sehr langer Text, der nicht in die Kachel passt und abgeschnitten wird.</comp>\n";
    let c = source_code(kachel);
    assert!(c.contains("clip: true"), "`overflow: hidden` wird nicht zu `clip`:\n{c}");
    let p = Project::from_source(kachel);
    let svg = svg(&p);
    assert!(svg.contains("clipPath") || svg.contains("clip-path"), "im SVG wird nicht geklippt");
    // Kontrolle: ohne `overflow` kein Clip.
    assert!(!source_code(&kachel.replace(" overflow: hidden;", "")).contains("clip: true"));
}

#[test]
fn flex_wrap_bricht_in_zeilen_um() {
    // Zellen sind 40mm breit, der Rahmen nur 60mm: ohne Umbruch steht alles in einer
    // Zeile, mit Umbruch braucht jede Zelle ihre eigene Zeile (und damit mehr Seiten).
    let zellen: String = (1..=60).map(|i| format!("<comp style=\"width: 40mm\">K{i}</comp>\n")).collect();
    let projekt = |wrap: &str| {
        Project::from_source(&format!(
            "---\n---\n<style>\n.reihe {{ display: flex; {wrap}gap: 3mm; }}\n</style>\n\n\
             <comp class=\"reihe\" style=\"width: 60mm\">\n{zellen}</comp>\n"
        ))
    };
    let ohne = projekt("");
    let mit = projekt("flex-wrap: wrap; ");
    assert_eq!(seiten(&ohne).len(), 1, "ohne Umbruch bleibt eine Zeile");
    let s = seiten(&mit);
    assert!(s.len() > 1, "die Zellen brechen nicht um (Seiten: {})", s.len());
    assert!(s[0].contains("K1") && s.join(" ").contains("K60"), "Zellen fehlen: {s:?}");
}

#[test]
fn max_width_und_max_height_begrenzen() {
    let c = source_code(
        "---\n---\n<comp style=\"max-width: 40mm; max-height: 20mm; background: #eeeeee\">Kurz</comp>\n",
    );
    assert!(c.contains("std.calc.min(size.width, 40mm)"), "`max-width` wirkt nicht:\n{c}");
    assert!(c.contains("std.calc.min(size.height, 20mm)"), "`max-height` wirkt nicht:\n{c}");
    assert!(source_text("---\n---\n<comp style=\"max-width: 40mm\">Kurz</comp>\n").contains("Kurz"));
}

#[test]
fn flex_wrap_mit_space_between_warnt() {
    let p = Project::from_source(
        "---\n---\n<comp style=\"display: flex; flex-wrap: wrap; justify-content: space-between\">\n\
         <comp>A</comp>\n<comp>B</comp>\n</comp>\n",
    );
    let w = warnings(&p);
    assert!(w.contains("flex-wrap"), "keine Warnung für die nicht abbildbare Kombination:\n{w}");
    assert!(w.contains("justify-content"), "{w}");
}

#[test]
fn max_width_auf_element_regel_warnt() {
    // Element-Regeln (`p`, `h1`, …) können `max-width` nicht umsetzen – das darf nicht
    // still verschwinden.
    let p = Project::from_source("---\n---\n<style>\np { max-width: 10mm; }\n</style>\n\nHallo Welt.\n");
    let w = warnings(&p);
    assert!(w.contains("max-width"), "stumm geschluckt:\n{w}");
    assert!(w.contains('p'), "{w}");
}

// ── (2) PDF-Metadaten aus dem Kopf ───────────────────────────────

#[test]
fn pdf_metadaten_aus_dem_kopf() {
    let p = Project::from_source(
        "---\ntitle: Bericht\nauthor: Max Muster\ndescription: Kurz und knapp\n\
         keywords: [papyros, typst]\ndate: 2026-01-02\n---\n\nInhalt\n",
    );
    let c = code(&p);
    assert!(c.contains("#set std.document("), "`std.document` fehlt:\n{c}");
    assert!(c.contains("description:"), "Beschreibung fehlt:\n{c}");
    assert!(c.contains("keywords:"), "Schlüsselwörter fehlen:\n{c}");
    assert!(c.contains("std.datetime(year: 2026, month: 1, day: 2)"), "Datum fehlt:\n{c}");

    let pdf = pdf_text(&p);
    for erwartet in ["Kurz und knapp", "papyros", "typst", "20260102"] {
        assert!(pdf.contains(erwartet), "`{erwartet}` steht nicht in den PDF-Metadaten");
    }
}

#[test]
fn ungueltiges_datum_im_kopf_ist_ein_fehler() {
    let p = Project::from_source("---\ndate: 2026-13-99\n---\nInhalt\n");
    let e = match p.typst_source(&Options::default()) {
        Ok(c) => panic!("ungültiges Datum akzeptiert:\n{c}"),
        Err(e) => fehler_text(&e),
    };
    assert!(e.contains("date"), "Meldung ohne Feldnamen:\n{e}");
}
