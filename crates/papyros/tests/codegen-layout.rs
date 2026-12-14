//! Layout-Punkte aus todo.md: Kopf-/Fußzeilen-Scoping, `position: fixed` mit
//! Komponenten-`@page`, einzeilige Schleifen in Grid/Flex und `justify-content`
//! ohne doppelte Gutter.

use papyros::{Options, Project, parse_json};

fn project(files: &[(&str, &str)]) -> Project {
    Project::from_files(files.iter().map(|(k, v)| (k.to_string(), v.as_bytes().to_vec()))).expect("Projekt")
}

fn pages(p: &Project) -> Vec<String> {
    p.extract_text(&Options::default())
        .unwrap_or_else(|e| panic!("Fehler: {}", e.iter().map(|d| d.to_string()).collect::<Vec<_>>().join("\n")))
}

fn warnings(p: &Project) -> String {
    match p.check(&Options::default()) {
        Ok(w) => w.iter().map(|d| d.to_string()).collect::<Vec<_>>().join("\n"),
        Err(e) => panic!("Fehler: {}", e.iter().map(|d| d.to_string()).collect::<Vec<_>>().join("\n")),
    }
}

fn typst(p: &Project) -> String {
    p.typst_source(&Options::default())
        .unwrap_or_else(|e| panic!("Fehler: {}", e.iter().map(|d| d.to_string()).collect::<Vec<_>>().join("\n")))
}

const SEITEN: &str = "---\nuse: std/comp/page-break\n---\n";

// ── Kopf-/Fußzeilen ───────────────────────────────────────────────

#[test]
fn kopfzeile_aus_bedingung_gilt_dokumentweit() {
    // `#set std.page(header: …)` in `{#if}` erreichte die Seite bisher gar nicht.
    let p = Project::from_source(&format!("{SEITEN}{{#if true}}\n<Header>KOPF</Header>\n{{/if}}\nSeite 1\n<page-break/>\nSeite 2\n"));
    let seiten = pages(&p);
    assert_eq!(seiten.len(), 2);
    assert!(seiten[0].contains("KOPF"), "Seite 1 braucht die Kopfzeile: {:?}", seiten[0]);
    assert!(seiten[1].contains("KOPF"), "Seite 2 braucht die Kopfzeile: {:?}", seiten[1]);
    let w = warnings(&p);
    assert!(w.contains("whole document"), "das Hoisten aus `{{#if}}` muss gewarnt werden: {w}");
}

#[test]
fn kopfzeile_in_cmp_und_include() {
    // In einem Container (`std.block`) verweigerte Typst die Einstellung ganz,
    // in einem `<Include>` verpuffte sie.
    let p = Project::from_source(&format!(
        "{SEITEN}<comp style=\"padding: 2mm\">\n<Header>KOPF</Header>\n</comp>\nSeite 1\n<page-break/>\nSeite 2\n"
    ));
    let seiten = pages(&p);
    assert_eq!(seiten.len(), 2);
    assert!(seiten[0].contains("KOPF") && seiten[1].contains("KOPF"), "Kopfzeile fehlt: {seiten:?}");
    assert!(!warnings(&p).contains("ganze Dokument"), "in `<comp>` geht keine Bedingung verloren");

    let p = project(&[
        (
            "+document.ppr",
            &format!("{SEITEN}<include src=\"kopf.ppr\"/>\nSeite 1\n<page-break/>\nSeite 2\n"),
        ),
        ("kopf.ppr", "<Header>KOPF</Header>\n"),
    ]);
    let seiten = pages(&p);
    assert_eq!(seiten.len(), 2);
    assert!(seiten[0].contains("KOPF") && seiten[1].contains("KOPF"), "Kopfzeile aus `<Include>` fehlt: {seiten:?}");
}

#[test]
fn skip_first_wert_wird_ausgewertet() {
    let fuss = |attr: &str| {
        let p = Project::from_source(&format!("{SEITEN}<Footer{attr}>FUSS</Footer>\nSeite 1\n<page-break/>\nSeite 2\n"));
        pages(&p)
    };
    for attr in [" skip-first=\"false\"", " skip-first={false}", " skip-first=\"nein\""] {
        let seiten = fuss(attr);
        assert!(seiten[0].contains("FUSS"), "`{attr}` darf die erste Seite nicht ausblenden: {:?}", seiten[0]);
        assert!(seiten[1].contains("FUSS"), "Fußzeile fehlt auf Seite 2: {:?}", seiten[1]);
    }
    for attr in [" skip-first", " skip-first={true}", " skip-first=\"ja\""] {
        let seiten = fuss(attr);
        assert!(!seiten[0].contains("FUSS"), "`{attr}` muss die erste Seite ausblenden: {:?}", seiten[0]);
        assert!(seiten[1].contains("FUSS"), "Fußzeile fehlt auf Seite 2: {:?}", seiten[1]);
    }
    // `@page :first { header: none }` bleibt als Vorgabe bestehen.
    let p = Project::from_source(&format!(
        "{SEITEN}<style>\n@page :first {{ header: none; }}\n</style>\n<Header>KOPF</Header>\nSeite 1\n<page-break/>\nSeite 2\n"
    ));
    let seiten = pages(&p);
    assert!(!seiten[0].contains("KOPF"), "`@page :first` muss die erste Seite ausblenden: {:?}", seiten[0]);
    assert!(seiten[1].contains("KOPF"), "Seite 2 braucht die Kopfzeile: {:?}", seiten[1]);
}

#[test]
fn skip_first_ausdruck_entscheidet_zur_laufzeit() {
    let p = Project::from_source(&format!(
        "---\nuse: std/comp/page-break\nprops:\n  mit_kopf: bool = false\n---\n<Header skip-first={{mit_kopf}}>KOPF</Header>\nSeite 1\n<page-break/>\nSeite 2\n"
    ));
    for (wert, erste_seite) in [("false", true), ("true", false)] {
        let data = parse_json(&format!("{{\"mit_kopf\": {wert}}}")).unwrap();
        let seiten = p.extract_text(&Options { data: Some(&data), today: None , ..Default::default() }).unwrap();
        assert_eq!(seiten.len(), 2);
        assert_eq!(seiten[0].contains("KOPF"), erste_seite, "skip-first={wert}: {:?}", seiten[0]);
        assert!(seiten[1].contains("KOPF"), "Seite 2 braucht die Kopfzeile: {:?}", seiten[1]);
    }
}

// ── `position: fixed` ─────────────────────────────────────────────

#[test]
fn fixed_nutzt_seitenraender_der_komponente() {
    // `<rahmen>` setzt die Seitenränder in seinem eigenen `@page`; `position: fixed`
    // muss sie kennen, sonst sitzt das Element eine Randbreite zu weit innen.
    let p = project(&[
        (
            "+document.ppr",
            "---\nuse:\n  - std/paper/a5\n  - rahmen.ppr\n---\n<rahmen>\nText\n</rahmen>\n",
        ),
        (
            "rahmen.ppr",
            "<style>\n@page { size: A5; margin: 2cm; }\n</style>\n<comp style=\"position: fixed; top: 0; left: 0\">ECKE</comp>\n<slot/>\n",
        ),
    ]);
    assert!(!warnings(&p).contains("feste Seitenränder"), "Seitenränder aus der Komponente müssen erkannt werden");
    let svg = p.render_svg(&Options::default()).unwrap();
    let x = glyphen(&svg.pages[0])[0].0;
    assert!(x < 2.0, "`position: fixed` muss an der Seitenkante sitzen, nicht im Satzspiegel (x = {x}pt)");
}

#[test]
fn partielle_seitenraender_ohne_auto_arithmetik() {
    // Nur `margin-top`: die übrigen Seiten bleiben `auto` und dürfen nicht in
    // `(0pt) - (auto)` landen (Typst-Fehler „cannot subtract auto from length“).
    let p = Project::from_source(
        "---\nuse: std/paper/a5\n---\n<style>\n@page { margin-top: 2cm; }\n</style>\n<comp style=\"position: fixed; top: 0; left: 0\">ECKE</comp>\nText\n",
    );
    let src = typst(&p);
    assert!(!src.contains("- (auto)"), "kein `auto` in der Verschiebung:\n{src}");
    let svg = p
        .render_svg(&Options::default())
        .unwrap_or_else(|e| panic!("Fehler: {}", e.iter().map(|d| d.to_string()).collect::<Vec<_>>().join("\n")));
    // Mit Laufzeit-Seitenrändern (`__pp_page_margin`) sitzt `left: 0` auch bei
    // partiellem `@page { margin-top: 2cm; }` exakt an der linken Papierkante.
    let x = glyphen(&svg.pages[0])[0].0;
    assert!(x < 2.0, "`position: fixed; left: 0` muss auch ohne explizites `margin-left` an der Papierkante sitzen (x = {x}pt)");
}

// ── Grid/Flex ─────────────────────────────────────────────────────

#[test]
fn einzeilige_schleife_im_grid_ergibt_zellen() {
    // Eine einzeilige `{#each}` landete als eine einzige Zelle im Grid; die
    // Einträge standen dann untereinander statt nebeneinander.
    let p = Project::from_source(
        "---\nuse: std/paper/a5\n---\n<a5 margin=\"10mm\">\n<comp style=\"display: grid; grid-template-columns: repeat(3, 1fr); width: 90mm\">\n{#each [\"A\", \"B\", \"C\"] as n}<comp>{n}</comp>{/each}\n</comp>\n</a5>\n",
    );
    let src = typst(&p);
    assert!(src.contains("..{ let __pp_s"), "die Schleife muss ihre Zellen auspacken:\n{src}");
    let svg = p.render_svg(&Options::default()).unwrap();
    let pos: Vec<(f64, f64)> = glyphen(&svg.pages[0]);
    assert_eq!(pos.len(), 3, "drei Zellen erwartet: {pos:?}");
    assert!((pos[0].1 - pos[2].1).abs() < 1.0, "die Zellen müssen in einer Zeile stehen: {pos:?}");
    assert!(pos[1].0 > pos[0].0 + 10.0 && pos[2].0 > pos[1].0 + 10.0, "die Zellen müssen nebeneinander stehen: {pos:?}");
}

#[test]
fn space_around_ohne_doppelte_gutter() {
    // Drei gleich breite Zellen (10 mm) in 100 mm, `gap: 4mm`, verteilt mit
    // space-around: außen je ein Sechstel des Freiraums, dazwischen der Rest.
    let p = Project::from_source(
        "---\nuse: std/paper/a5\n---\n<a5 margin=\"10mm\">\n<comp style=\"display: flex; justify-content: space-around; gap: 4mm; width: 100mm\">\n<comp style=\"width: 10mm\">A</comp>\n<comp style=\"width: 10mm\">B</comp>\n<comp style=\"width: 10mm\">C</comp>\n</comp>\n</a5>\n",
    );
    let svg = p.render_svg(&Options::default()).unwrap();
    let pos: Vec<(f64, f64)> = glyphen(&svg.pages[0]);
    assert_eq!(pos.len(), 3, "drei Zellen erwartet: {pos:?}");

    let (breite, zelle, luecke) = (mm(100.0), mm(10.0), mm(4.0));
    let frei = breite - 3.0 * zelle - 2.0 * luecke;
    let aussen = frei / 6.0;
    let abstand = zelle + luecke + frei / 3.0;
    let rand = mm(10.0);
    let x: Vec<f64> = pos.iter().map(|(x, _)| x - rand).collect();
    assert!((x[0] - aussen).abs() < 1.0, "linker Rand: {x:?} (erwartet {aussen}pt)");
    assert!(((x[1] - x[0]) - abstand).abs() < 1.0, "Abstand 1: {x:?} (erwartet {abstand}pt)");
    assert!(((x[2] - x[1]) - abstand).abs() < 1.0, "Abstand 2: {x:?} (erwartet {abstand}pt)");
    let rechts = breite - (x[2] + zelle);
    assert!((rechts - aussen).abs() < 1.0, "rechter Rand: {rechts}pt (erwartet {aussen}pt)");
}

#[test]
fn space_between_ohne_doppelte_gutter() {
    // Drei gleich breite Zellen (10 mm) in 100 mm, `gap: 4mm`, verteilt mit
    // space-between: erste Zelle am Rand, letzte am anderen Rand, gleiche Abstände.
    let p = Project::from_source(
        "---\nuse: std/paper/a5\n---\n<a5 margin=\"10mm\">\n<comp style=\"display: flex; justify-content: space-between; gap: 4mm; width: 100mm\">\n<comp style=\"width: 10mm\">A</comp>\n<comp style=\"width: 10mm\">B</comp>\n<comp style=\"width: 10mm\">C</comp>\n</comp>\n</a5>\n",
    );
    let svg = p.render_svg(&Options::default()).unwrap();
    let pos: Vec<(f64, f64)> = glyphen(&svg.pages[0]);
    assert_eq!(pos.len(), 3, "drei Zellen erwartet: {pos:?}");

    let (breite, zelle, luecke) = (mm(100.0), mm(10.0), mm(4.0));
    let abstand = zelle + luecke + (breite - 3.0 * zelle - 2.0 * luecke) / 2.0;
    let rand = mm(10.0);
    let x: Vec<f64> = pos.iter().map(|(x, _)| x - rand).collect();
    assert!(x[0].abs() < 1.0, "erste Zelle muss am linken Rand stehen: {x:?}");
    assert!(((x[1] - x[0]) - abstand).abs() < 1.0, "Abstand 1: {x:?} (erwartet {abstand}pt)");
    assert!(((x[2] - x[1]) - abstand).abs() < 1.0, "Abstand 2: {x:?} (erwartet {abstand}pt)");
    assert!((breite - (x[2] + zelle)).abs() < 1.0, "letzte Zelle muss am rechten Rand enden: {x:?}");
}

fn mm(v: f64) -> f64 {
    v * 72.0 / 25.4
}

// ── SVG-Geometrie ─────────────────────────────────────────────────

/// Absolute Position (x, y) jedes Glyphen im SVG (Ursprung oben links, in pt).
fn glyphen(svg: &str) -> Vec<(f64, f64)> {
    let mut stapel = vec![(0.0, 0.0)];
    let mut out = vec![];
    let mut rest = svg;
    while let Some(i) = rest.find('<') {
        rest = &rest[i..];
        let Some(ende) = rest.find('>') else { break };
        let tag = &rest[..ende + 1];
        rest = &rest[ende + 1..];
        if tag.starts_with("<g ") || tag.starts_with("<g>") {
            let (x, y) = *stapel.last().unwrap();
            let (dx, dy) = transform(tag).unwrap_or((0.0, 0.0));
            stapel.push((x + dx, y + dy));
        } else if tag.starts_with("</g") {
            if stapel.len() > 1 {
                stapel.pop();
            }
        } else if tag.starts_with("<use") {
            out.push(*stapel.last().unwrap());
        }
    }
    out
}

/// Verschiebung aus `transform="translate(x[ y])"` bzw. `matrix(a b c d e f)`.
fn transform(tag: &str) -> Option<(f64, f64)> {
    let start = tag.find("transform=\"")? + "transform=\"".len();
    let wert = &tag[start..start + tag[start..].find('"')?];
    if let Some(inner) = wert.strip_prefix("translate(").and_then(|v| v.strip_suffix(')')) {
        let mut teile = inner.split_whitespace();
        let x: f64 = teile.next()?.parse().ok()?;
        let y: f64 = teile.next().map_or(Some(0.0), |v| v.parse().ok())?;
        return Some((x, y));
    }
    let teile: Vec<f64> = inner_zahlen(wert.strip_prefix("matrix(")?.strip_suffix(')')?);
    if teile.len() == 6 { Some((teile[4], teile[5])) } else { None }
}

fn inner_zahlen(text: &str) -> Vec<f64> {
    text.split_whitespace().filter_map(|t| t.parse().ok()).collect()
}

// ── Seiten-Header/-Footer & Layer pro Seitentyp ───────────────────

#[test]
fn header_footer_pro_seitentyp_und_let_davor() {
    let p = Project::from_source(&format!(
        "{SEITEN}{{@let titel = \"Bericht 2026\"}}\n\
         <Header page=\"first\">TITELKOPF</Header>\n\
         <Header page=\"rest\">FOLGE: {{titel}}</Header>\n\
         <Footer page=\"even\">LINKS</Footer>\n\
         <Footer page=\"odd\">RECHTS</Footer>\n\
         Seite eins\n<page-break/>\nSeite zwei\n<page-break/>\nSeite drei\n"
    ));
    let s = pages(&p);
    assert_eq!(s.len(), 3, "{s:?}");
    assert!(s[0].contains("TITELKOPF") && !s[0].contains("FOLGE:"), "Seite 1 Header: {:?}", s[0]);
    assert!(s[1].contains("FOLGE: Bericht 2026") && !s[1].contains("TITELKOPF"), "Seite 2 Header: {:?}", s[1]);
    assert!(s[2].contains("FOLGE: Bericht 2026") && !s[2].contains("TITELKOPF"), "Seite 3 Header: {:?}", s[2]);
    assert!(s[0].contains("RECHTS") && !s[0].contains("LINKS"), "Seite 1 Footer: {:?}", s[0]);
    assert!(s[1].contains("LINKS") && !s[1].contains("RECHTS"), "Seite 2 Footer: {:?}", s[1]);
    assert!(s[2].contains("RECHTS") && !s[2].contains("LINKS"), "Seite 3 Footer: {:?}", s[2]);

    // Kombination `page` + `skip-first` ergibt einen Fehler.
    let bad = Project::from_source("<Header page=\"rest\" skip-first>X</Header>\nHallo\n");
    let err = bad.check(&Options::default()).unwrap_err().iter().map(ToString::to_string).collect::<Vec<_>>().join("\n");
    assert!(err.contains("cannot be combined"), "{err}");
}

#[test]
fn footer_page_count_und_formatierte_seitenzahl() {
    let src_one = "---\nuse:\n  - std/comp/page-number\n---\n\
        <page-number format=\"I\"/>\n\
        <Footer>{#if page_count > 1}Seite {page} von {pages}{/if}</Footer>\n\
        Nur ein Blatt.\n";
    let s1 = pages(&Project::from_source(src_one));
    assert_eq!(s1.len(), 1);
    assert!(!s1[0].contains("Seite"), "einseitig darf keine Seitenzahl zeigen: {:?}", s1[0]);

    let src_two = "---\nuse:\n  - std/comp/page-break\n  - std/comp/page-number\n---\n\
        <page-number format=\"I\"/>\n\
        <Footer>{#if page_count > 1}Seite {page} von {pages}{/if}</Footer>\n\
        Eins\n<page-break/>\nZwei\n";
    let s2 = pages(&Project::from_source(src_two));
    assert_eq!(s2.len(), 2);
    assert!(s2[0].contains("Seite I von II"), "römische Seitenzahl auf Seite 1 fehlt: {:?}", s2[0]);
    assert!(s2[1].contains("Seite II von II"), "römische Seitenzahl auf Seite 2 fehlt: {:?}", s2[1]);
}

#[test]
fn background_und_foreground_layer_pro_seitentyp() {
    let p = Project::from_source(&format!(
        "{SEITEN}\
         <Background page=\"all\">BG_ALLE</Background>\n\
         <Background page=\"first\">BG_ERSTE</Background>\n\
         <Foreground page=\"rest\">FG_FOLGE</Foreground>\n\
         Inhalt 1\n<page-break/>\nInhalt 2\n"
    ));
    let s = pages(&p);
    assert_eq!(s.len(), 2, "{s:?}");
    assert!(s[0].contains("BG_ALLE") && s[0].contains("BG_ERSTE") && !s[0].contains("FG_FOLGE"), "Seite 1: {:?}", s[0]);
    assert!(s[1].contains("BG_ALLE") && !s[1].contains("BG_ERSTE") && s[1].contains("FG_FOLGE"), "Seite 2: {:?}", s[1]);
}

// ── Laufzeit-`position: fixed` & Slots ────────────────────────────

#[test]
fn fixed_mit_dynamischem_und_gespiegeltem_rand_aus_unterkomponente() {
    // Dynamischer Rand per Prop in `<a5>` + Unterkomponente ohne `page_left`/`page_top`.
    let p = project(&[
        (
            "+document.ppr",
            "---\nuse:\n  - std/paper/a5\n  - ecke.ppr\nprops:\n  r: length = 25mm\n---\n<a5 margin={r}>\n<ecke/>\nText\n</a5>\n",
        ),
        (
            "ecke.ppr",
            "<comp style=\"position: fixed; top: 0; left: 0\">ECKE</comp>\n",
        ),
    ]);
    let svg = p.render_svg(&Options::default()).unwrap();
    let (x, y) = glyphen(&svg.pages[0])[0];
    assert!(x < 2.0, "dynamischer linker Rand nicht ausgeglichen (x = {x}pt)");
    assert!(y < 15.0, "dynamischer oberer Rand nicht ausgeglichen (y = {y}pt)");

    // Gespiegelte Ränder (`@page :left` / `@page :right`): `left: 0` trifft auf beiden Seiten x = 0.
    let mirrored = Project::from_source(
        "---\nuse: std/comp/page-break\n---\n\
         <style>\n@page { size: A5; margin: 15mm; }\n@page :left { margin-left: 30mm; }\n@page :right { margin-left: 10mm; }\n</style>\n\
         <comp style=\"position: fixed; top: 0; left: 0\">EINS</comp>\nA\n<page-break/>\n\
         <comp style=\"position: fixed; top: 0; left: 0\">ZWEI</comp>\nB\n",
    );
    let svg = mirrored.render_svg(&Options::default()).unwrap();
    assert_eq!(svg.pages.len(), 2);
    assert!(glyphen(&svg.pages[0])[0].0 < 2.0, "Seite 1 (right) nicht am linken Rand");
    assert!(glyphen(&svg.pages[1])[0].0 < 2.0, "Seite 2 (left) nicht am linken Rand");
}

#[test]
fn has_slot_und_dynamischer_slot_name() {
    let p = project(&[
        (
            "+document.ppr",
            "---\nuse: karte.ppr\n---\n<karte>\n<comp slot=\"back-left\">HINT_L</comp>\nVORNE\n</karte>\n",
        ),
        (
            "karte.ppr",
            "{#if has_slot()}BODY:<slot/>{/if}\n\
             {#if has_slot(\"back-left\")}HAT_BL{/if}\n\
             {#if has_slot(\"missing\")}FEHLT{/if}\n\
             {#each [\"back-left\", \"missing\"] as n}[<slot name={n}>FALLBACK</slot>]{/each}\n",
        ),
    ]);
    let s = pages(&p);
    assert!(s[0].contains("BODY:VORNE"), "{:?}", s[0]);
    assert!(s[0].contains("HAT_BL"), "{:?}", s[0]);
    assert!(!s[0].contains("FEHLT"), "{:?}", s[0]);
    assert!(s[0].contains("[HINT_L]"), "{:?}", s[0]);
    assert!(s[0].contains("[FALLBACK]"), "{:?}", s[0]);
}

// ── DIN-5008-Geometrie & Strict Safe Mode ─────────────────────────

#[test]
fn din5008_falzmarken_geometrie_und_mehrseitige_fusszeile() {
    for (norm, ys) in [("din5008-a", [87.0, 148.5, 192.0]), ("din5008-b", [105.0, 148.5, 210.0])] {
        let one = Project::from_source(&format!(
            "---\nuse: std/norm/{norm}\n---\n<{norm} recipient=\"Frau Muster\\nWeg 1\\n10115 Berlin\" subject=\"Betreff\">Hallo.</{norm}>\n"
        ));
        let txt1 = pages(&one);
        assert_eq!(txt1.len(), 1, "{norm}: einseitig erwartet: {txt1:?}");
        assert!(!txt1[0].contains("Seite 1 von"), "{norm}: einseitiger Brief darf kein 'Seite 1 von 1' zeigen: {:?}", txt1[0]);

        // Falz- und Lochmarken im SVG: horizontale Linien bei x = 5 mm und y = ys.
        let svg = one.render_svg(&Options::default()).unwrap();
        let mut found_ys = vec![];
        let mut rest = svg.pages[0].as_str();
        while let Some(i) = rest.find("<path") {
            rest = &rest[i..];
            let end = rest.find("/>").unwrap_or(rest.len());
            let el = &rest[..end];
            rest = &rest[end..];
            if let Some((x, y)) = transform(el)
                && (x - mm(5.0)).abs() < 1.5
            {
                found_ys.push(y);
            }
        }
        for target in ys {
            assert!(
                found_ys.iter().any(|&y| (y - mm(target)).abs() < 1.5),
                "{norm}: Marke bei y={target}mm ({}pt) fehlt in {found_ys:?}",
                mm(target)
            );
        }

        // Mehrseitiger Brief zeigt 'Seite 1 von 2' / 'Seite 2 von 2'.
        let two = Project::from_source(&format!(
            "---\nuse:\n  - std/norm/{norm}\n  - std/comp/page-break\n---\n\
             <{norm} recipient=\"Frau Muster\">Seite 1\n<page-break/>\nSeite 2</{norm}>\n"
        ));
        let txt2 = pages(&two);
        assert_eq!(txt2.len(), 2, "{norm}: zweiseitig erwartet: {txt2:?}");
        assert!(txt2[0].contains("Seite 1 von 2"), "{norm} Seite 1: {:?}", txt2[0]);
        assert!(txt2[1].contains("Seite 2 von 2"), "{norm} Seite 2: {:?}", txt2[1]);
    }
}

#[test]
fn migrierte_std_komponenten_laufen_im_strict_safe_mode() {
    let cases = [
        ("std/norm/report", "<report title=\"R\"># Kap\nText</report>"),
        ("std/norm/thesis", "<thesis title=\"T\"># Kap\nText</thesis>"),
        ("std/norm/din5008-a", "<din5008-a recipient=\"Empf\" subject=\"Sub\">Text</din5008-a>"),
        ("std/norm/din5008-b", "<din5008-b recipient=\"Empf\" subject=\"Sub\">Text</din5008-b>"),
        ("std/comp/fold-marks", "<fold-marks/>"),
        ("std/comp/german-letterwindow", "<german-letterwindow recipient=\"Empf\" positioned={true}/>"),
        ("std/comp/letter-infoblock", "<letter-infoblock date=\"01.01.2026\" positioned={true}/>"),
        ("std/paper/bifold", "<bifold><comp slot=\"cover\">C</comp></bifold>"),
        ("std/paper/trifold-wrap", "<trifold-wrap><comp slot=\"cover\">C</comp></trifold-wrap>"),
        ("std/paper/trifold-z", "<trifold-z><comp slot=\"cover\">C</comp></trifold-z>"),
        ("std/paper/flyer-half", "<flyer-half>F</flyer-half>"),
        ("std/paper/flyer-third", "<flyer-third>F</flyer-third>"),
        ("std/paper/flyer-quarter", "<flyer-quarter>F</flyer-quarter>"),
        ("std/paper/cards-sheet", "<cards-sheet>K</cards-sheet>"),
    ];
    for (imp, body) in cases {
        let p = Project::from_source(&format!("---\nuse: {imp}\n---\n{body}\n"));
        let out = p
            .render(&Options::strict())
            .unwrap_or_else(|e| panic!("{imp} muss ohne <typst> im strict()-Modus rendern:\n{}", e.iter().map(ToString::to_string).collect::<Vec<_>>().join("\n")));
        assert!(out.pdf.starts_with(b"%PDF"), "{imp}: kein PDF");
    }
}
