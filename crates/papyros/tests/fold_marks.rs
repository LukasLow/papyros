//! Falz-/Schnittmarken der Bogen-Komponenten sitzen am Bogenrand.
//!
//! Die Marken werden über ihre Ausrichtung am Bogen verankert: oben
//! `std.top + std.left` (die Marke beginnt am oberen Bogenrand), unten
//! `std.bottom + std.left` (die Unterkante des 4-mm-Rahmens liegt auf der
//! Bogenunterkante). Ein `dy` verschiebt sie aus dem Bogen heraus – das frühere
//! `dy: -4mm` schob die untere Marke 4 mm nach innen. Analog muss die rechte
//! Quermarke mit `std.top + std.right` ohne `dx` an der rechten Bogenkante enden.

use papyros::{Options, Project};

/// Bogen-Komponenten mit Falzmarken: (Komponente, Breite, Höhe des Bogens).
const BOGEN: &[(&str, &str, &str)] = &[
    ("bifold", "297mm", "210mm"),
    ("trifold-wrap", "297mm", "210mm"),
    ("trifold-z", "297mm", "210mm"),
    ("flyer-half", "297mm", "210mm"),
    ("flyer-third", "297mm", "210mm"),
    ("flyer-quarter", "210mm", "297mm"),
];

fn quelle(name: &str) -> String {
    format!("---\nuse: std/paper/{name}\n---\n<{name}>Inhalt</{name}>\n")
}

/// Typst-Code der Komponente (nur deren Definition) für ein Dokument, das sie benutzt.
fn typst_code(name: &str) -> String {
    let projekt = Project::from_source(&quelle(name));
    let src = projekt
        .typst_source(&Options::default())
        .unwrap_or_else(|e| panic!("{name}: {}", e.iter().map(|d| d.to_string()).collect::<Vec<_>>().join("\n")));
    let start = src
        .find(&format!("#let __c_{}(", komponenten_fn(name)))
        .unwrap_or_else(|| panic!("{name}: keine Komponenten-Definition im Typst-Code:\n{src}"));
    let rest = &src[start..];
    let ende = rest[1..].find("#let __c_").map_or(rest.len(), |i| i + 1);
    rest[..ende].to_string()
}

/// Komponentenname → Typst-Funktionsname (`trifold-wrap` → `TrifoldWrap`).
fn komponenten_fn(name: &str) -> String {
    name.split(['-', '_'])
        .map(|t| {
            let mut c = t.chars();
            c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
        })
        .collect()
}

fn zeilen<'a>(code: &'a str, muster: &str) -> Vec<&'a str> {
    code.lines().map(str::trim).filter(|l| l.contains(muster)).collect()
}

/// Millimeterwert eines Typst-Längenliterals (`148.5mm`, `-4mm`, `0pt`).
fn mm_wert(wert: &str) -> f64 {
    let wert = wert.trim();
    if let Some(mm) = wert.strip_suffix("mm") {
        mm.parse().unwrap_or(f64::NAN)
    } else if let Some(cm) = wert.strip_suffix("cm") {
        cm.parse::<f64>().map_or(f64::NAN, |v| v * 10.0)
    } else if let Some(pt) = wert.strip_suffix("pt") {
        pt.parse::<f64>().map_or(f64::NAN, |v| v * 25.4 / 72.0)
    } else {
        wert.parse().unwrap_or(f64::NAN)
    }
}

/// Millimeterwert eines `dx:`/`dy:`-Offsets in einer Code-Zeile.
fn offset(zeile: &str, name: &str) -> Option<f64> {
    let start = zeile.find(&format!("{name}:"))? + name.len() + 1;
    let rest = zeile[start..].trim_start();
    let ende = rest.find([',', ')']).unwrap_or(rest.len());
    Some(mm_wert(&rest[..ende]))
}

/// Code-Form: Die Marken werden ohne `dy` über `top`/`bottom` am Bogen ausgerichtet.
#[test]
fn falzmarken_liegen_am_bogenrand() {
    for (name, breite, _) in BOGEN {
        let code = typst_code(name);
        for ausrichtung in ["std.top + std.left", "std.bottom + std.left"] {
            let treffer = zeilen(&code, ausrichtung);
            assert!(!treffer.is_empty(), "{name}: keine Marke mit `{ausrichtung}` gefunden:\n{code}");
            for z in &treffer {
                // Die Quermarke von flyer-quarter wird absichtlich per `dy` auf die
                // halbe Bogenhöhe geschoben (Viertelfalz) – alles andere gehört an
                // den Rand und braucht daher kein `dy`.
                let quermarke = offset(z, "dx").is_none() && offset(z, "dy").is_some();
                if quermarke {
                    continue;
                }
                assert!(offset(z, "dy").is_none(), "{name}: `{ausrichtung}` braucht kein `dy`, sonst schwebt die Marke:\n  {z}");
            }
        }
        // Rechte Quermarke (nur flyer-quarter): ohne `dx` endet sie an der Bogenkante.
        for z in zeilen(&code, "std.top + std.right") {
            assert!(offset(z, "dx").is_none(), "{name}: rechte Marke braucht kein `dx`, sonst endet sie vor dem Bogenrand:\n  {z}");
        }
        assert!(code.contains(breite), "{name}: Bogenbreite {breite} fehlt im Code:\n{code}");
    }
}

#[test]
fn alle_bogen_komponenten_kompilieren() {
    for (name, _, _) in BOGEN {
        let projekt = Project::from_source(&quelle(name));
        let out = projekt
            .render(&Options::default())
            .unwrap_or_else(|e| panic!("{name}: {}", e.iter().map(|d| d.to_string()).collect::<Vec<_>>().join("\n")));
        assert!(out.pdf.starts_with(b"%PDF"), "{name}: kein PDF");
        assert!(out.pages >= 1, "{name}: keine Seite");
    }
}

#[test]
fn falzmarken_werden_mit_marks_abgeschaltet() {
    for (name, _, _) in BOGEN {
        let projekt = Project::from_source(&format!("---\nuse: std/paper/{name}\n---\n<{name} marks={{false}}>Inhalt</{name}>\n"));
        let svg = projekt
            .render_svg(&Options::default())
            .unwrap_or_else(|e| panic!("{name}: {}", e.iter().map(|d| d.to_string()).collect::<Vec<_>>().join("\n")));
        assert!(marken_im_svg(&svg.pages[0]).is_empty(), "{name}: Marken trotz marks=false gerendert");
    }
}

/// Geometrie: Die Marken sitzen am Bogenrand und bleiben vollständig auf dem Bogen.
/// Senkrechte Marken oben beginnen bei y = 0, unten enden sie bei y = Bogenhöhe;
/// waagerechte Quermarken (Viertelfalz) beginnen links bei x = 0 bzw. enden rechts
/// an der Bogenbreite.
#[test]
fn marken_sitzen_am_bogenrand() {
    // Toleranz für Rundung und Strichstärke.
    let toleranz = 1.0;
    for (name, breite, hoehe) in BOGEN {
        let projekt = Project::from_source(&quelle(name));
        let svg = projekt
            .render_svg(&Options::default())
            .unwrap_or_else(|e| panic!("{name}: {}", e.iter().map(|d| d.to_string()).collect::<Vec<_>>().join("\n")));
        let seite = &svg.pages[0];
        let page = svg_mass(seite, "width", name);
        let height = svg_mass(seite, "height", name);
        let erwartet = mm_wert(breite) * 72.0 / 25.4;
        assert!((page - erwartet).abs() < 1.0, "{name}: Seitenbreite {page}pt, erwartet {erwartet}pt");
        assert!((height - mm_wert(hoehe) * 72.0 / 25.4).abs() < 1.0, "{name}: Seitenhöhe {height}pt passt nicht zu {hoehe}");

        let marken = marken_im_svg(seite);
        assert!(!marken.is_empty(), "{name}: keine Falzmarke im SVG gefunden");
        let laenge = 4.0 * 72.0 / 25.4;
        let senkrecht: Vec<_> = marken.iter().filter(|m| m.richtung == 'v').collect();
        let waagerecht: Vec<_> = marken.iter().filter(|m| m.richtung == 'h').collect();
        assert!(senkrecht.len() >= 2, "{name}: zu wenige senkrechte Falzmarken:\n{marken:?}");

        for m in &senkrecht {
            assert!((m.laenge - laenge).abs() <= toleranz, "{name}: Marke ist nicht 4 mm lang:\n{m:?}");
            assert!(m.von >= -toleranz && m.bis <= height + toleranz, "{name}: Marke ragt über den Bogen:\n{m:?}");
        }
        let oben = senkrecht.iter().map(|m| m.von).fold(f64::INFINITY, f64::min);
        let unten = senkrecht.iter().map(|m| m.bis).fold(f64::NEG_INFINITY, f64::max);
        assert!(oben.abs() <= toleranz, "{name}: obere Falzmarke beginnt bei y={oben}pt statt am Bogenrand:\n{marken:?}");
        assert!((unten - height).abs() <= toleranz, "{name}: untere Falzmarke endet bei y={unten}pt statt am Bogenrand ({height}pt):\n{marken:?}");

        for m in &waagerecht {
            assert!((m.laenge - laenge).abs() <= toleranz, "{name}: Quermarke ist nicht 4 mm lang:\n{m:?}");
            assert!(m.von.abs() <= toleranz, "{name}: linke Quermarke beginnt bei x={}pt statt am Bogenrand:\n{marken:?}", m.von);
            assert!((m.bis - page).abs() <= toleranz, "{name}: rechte Quermarke endet bei x={}pt statt am Bogenrand ({page}pt):\n{marken:?}", m.bis);
        }
    }
}

/// Maße der SVG-Seite in pt (Wurzelelement-Attribut `width`/`height`).
fn svg_mass(svg: &str, attr: &str, name: &str) -> f64 {
    let wert = attr_text(svg, attr).unwrap_or_else(|| panic!("{name}: SVG ohne `{attr}`"));
    wert.trim_end_matches("pt").parse().unwrap_or_else(|_| panic!("{name}: `{attr}` unlesbar: {wert}"))
}

/// Eine Marke im SVG: Anfang, Ende, Richtung (`v`/`h`) und Länge in pt.
#[derive(Debug)]
struct Marke {
    von: f64,
    bis: f64,
    richtung: char,
    laenge: f64,
}

/// Alle Marken im SVG (Ursprung oben links). Typst schreibt jede Marke als
/// `<path … transform="translate(x y)" d="M 0 0l 0 11.34"/>` (senkrecht) bzw.
/// `d="M 0 0l 11.34 0"` (waagerecht).
fn marken_im_svg(svg: &str) -> Vec<Marke> {
    let mut marken = vec![];
    let mut rest = svg;
    while let Some(i) = rest.find("<path") {
        rest = &rest[i..];
        let ende = rest.find("/>").unwrap_or(rest.len());
        let el = &rest[..ende];
        rest = &rest[ende..];
        let Some((x, y)) = translate(el) else { continue };
        let Some(d) = attr_text(el, "d") else { continue };
        let Some((dx, dy)) = strich(d) else { continue };
        // Nur Marken der Länge 4 mm (≈ 11.34 pt, Strichstärke 0.3–0.35 pt).
        if dx.abs() < 0.5 && (10.0..13.0).contains(&dy) {
            marken.push(Marke { von: y, bis: y + dy, richtung: 'v', laenge: dy });
        } else if dy.abs() < 0.5 && (10.0..13.0).contains(&dx) {
            marken.push(Marke { von: x, bis: x + dx, richtung: 'h', laenge: dx });
        }
    }
    marken
}

/// `transform="translate(x y)"` – fehlendes y bedeutet 0.
fn translate(el: &str) -> Option<(f64, f64)> {
    let t = attr_text(el, "transform")?;
    let inner = t.trim().strip_prefix("translate(")?.trim_end_matches(')');
    let mut teile = inner.split_whitespace();
    let x: f64 = teile.next()?.parse().ok()?;
    let y: f64 = teile.next().map_or(Some(0.0), |v| v.parse().ok())?;
    Some((x, y))
}

/// Vektor einer Typst-Pfadbeschreibung `M 0 0l 0 11.34`.
fn strich(d: &str) -> Option<(f64, f64)> {
    let rel = d.split_once('l')?.1.trim();
    let mut teile = rel.split_whitespace();
    let dx: f64 = teile.next()?.parse().ok()?;
    let dy: f64 = teile.next()?.parse().ok()?;
    Some((dx, dy))
}

fn attr_text<'a>(el: &'a str, name: &str) -> Option<&'a str> {
    let start = el.find(&format!("{name}=\""))? + name.len() + 2;
    let rest = &el[start..];
    let ende = rest.find('"')?;
    Some(&rest[..ende])
}
