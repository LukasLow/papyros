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
        "{SEITEN}<cmp style=\"padding: 2mm\">\n<Header>KOPF</Header>\n</cmp>\nSeite 1\n<page-break/>\nSeite 2\n"
    ));
    let seiten = pages(&p);
    assert_eq!(seiten.len(), 2);
    assert!(seiten[0].contains("KOPF") && seiten[1].contains("KOPF"), "Kopfzeile fehlt: {seiten:?}");
    assert!(!warnings(&p).contains("ganze Dokument"), "in `<cmp>` geht keine Bedingung verloren");

    let p = project(&[
        (
            "+document.prs",
            &format!("{SEITEN}<include src=\"kopf.prs\"/>\nSeite 1\n<page-break/>\nSeite 2\n"),
        ),
        ("kopf.prs", "<Header>KOPF</Header>\n"),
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
            "+document.prs",
            "---\nuse:\n  - std/paper/a5\n  - rahmen.prs\n---\n<rahmen>\nText\n</rahmen>\n",
        ),
        (
            "rahmen.prs",
            "<style>\n@page { size: A5; margin: 2cm; }\n</style>\n<cmp style=\"position: fixed; top: 0; left: 0\">ECKE</cmp>\n<slot/>\n",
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
        "---\nuse: std/paper/a5\n---\n<style>\n@page { margin-top: 2cm; }\n</style>\n<cmp style=\"position: fixed; top: 0; left: 0\">ECKE</cmp>\nText\n",
    );
    let src = typst(&p);
    assert!(!src.contains("- (auto)"), "kein `auto` in der Verschiebung:\n{src}");
    let svg = p
        .render_svg(&Options::default())
        .unwrap_or_else(|e| panic!("Fehler: {}", e.iter().map(|d| d.to_string()).collect::<Vec<_>>().join("\n")));
    // `margin-top` gilt, links bleibt der Standardrand (20mm) → x bleibt dort.
    let x = glyphen(&svg.pages[0])[0].0;
    assert!(x > 1.0, "ohne festen linken Rand bleibt der Text im Satzspiegel (x = {x}pt)");
}

// ── Grid/Flex ─────────────────────────────────────────────────────

#[test]
fn einzeilige_schleife_im_grid_ergibt_zellen() {
    // Eine einzeilige `{#each}` landete als eine einzige Zelle im Grid; die
    // Einträge standen dann untereinander statt nebeneinander.
    let p = Project::from_source(
        "---\nuse: std/paper/a5\n---\n<a5 margin=\"10mm\">\n<cmp style=\"display: grid; grid-template-columns: repeat(3, 1fr); width: 90mm\">\n{#each [\"A\", \"B\", \"C\"] as n}<cmp>{n}</cmp>{/each}\n</cmp>\n</a5>\n",
    );
    let src = typst(&p);
    assert!(src.contains("..for"), "die Schleife muss ihre Zellen auspacken:\n{src}");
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
        "---\nuse: std/paper/a5\n---\n<a5 margin=\"10mm\">\n<cmp style=\"display: flex; justify-content: space-around; gap: 4mm; width: 100mm\">\n<cmp style=\"width: 10mm\">A</cmp>\n<cmp style=\"width: 10mm\">B</cmp>\n<cmp style=\"width: 10mm\">C</cmp>\n</cmp>\n</a5>\n",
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
        "---\nuse: std/paper/a5\n---\n<a5 margin=\"10mm\">\n<cmp style=\"display: flex; justify-content: space-between; gap: 4mm; width: 100mm\">\n<cmp style=\"width: 10mm\">A</cmp>\n<cmp style=\"width: 10mm\">B</cmp>\n<cmp style=\"width: 10mm\">C</cmp>\n</cmp>\n</a5>\n",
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
