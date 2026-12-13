//! Regressionstests zu todo.md: erzeugter Typst-Code ruft eingebaute Typst-Namen
//! (`rgb`, `left`, `range`, `datetime`, `calc`, `black` …) immer über `std.` auf –
//! Props, Daten und Slots mit gleichem Namen dürfen das Rendern nicht kaputt machen.
//!
//! Dazu das gemeinsame CSS-Variablen-Modell: `var(--…)` (Compile-Zeit aufgelöst) und
//! `__pp_color(…)` (Laufzeit in `<typst>`) liefern dieselben Werte – auch bei
//! nicht-Hex-Farben (`gray`, `rgb(…)`) und komponenten-lokalem `:root`.

use papyros::{Json, Options, Project, parse_json};

const PRELUDE_ENDE: &str = "// ── Ende Prelude ─────────────────────────────────────────────────\n";

fn optionen(data: &Option<Json>) -> Options<'_> {
    Options { data: data.as_ref(), today: Some((2026, 12, 6)), ..Default::default() }
}

/// Rendern; bei Fehlern den erzeugten Typst-Code mit ausgeben.
fn rendern(p: &Project, json: Option<&str>) {
    let data = json.map(|d| parse_json(d).unwrap());
    if let Err(errors) = p.render(&optionen(&data)) {
        panic!(
            "Rendern fehlgeschlagen:\n{}\n--- Typst ---\n{}",
            errors.iter().map(|e| e.to_string()).collect::<Vec<_>>().join("\n"),
            p.typst_source(&optionen(&data)).unwrap_or_default()
        );
    }
}

/// Erzeugter Typst-Code ohne Prelude.
fn body_mit(p: &Project, json: Option<&str>) -> String {
    let data = json.map(|d| parse_json(d).unwrap());
    let src = p
        .typst_source(&optionen(&data))
        .unwrap_or_else(|e| panic!("Codegen-Fehler:\n{}", e.iter().map(|d| d.to_string()).collect::<Vec<_>>().join("\n")));
    src.split_once(PRELUDE_ENDE).map_or(src.clone(), |(_, r)| r.to_string())
}

// ── (1) Builtins mit `std.`-Präfix ───────────────────────────────

/// CSS und Inhalt, die alle Builtin-Aufrufe im erzeugten Typst-Code auslösen:
/// Farben (Hex, Farbname, `rgb()`), Ausrichtung, Tabellen, flex/grid, `position`,
/// `cards-sheet` (`range`) und ein Datum (`datetime`).
const INHALT: &str = r##"<style>
@page { size: A4; margin: 2cm 2cm 2cm 3cm; }
@page :left { margin-left: 3.5cm; }
body { font-size: 9pt; }
h1 { color: black; text-align: center; }
p { margin: 1mm 0; }
.note { color: gray; padding: 2mm; border-left: 1mm solid rgb(10, 20, 30); background: whitesmoke; }
.kasten { border: 0.5pt solid; padding: 1mm; }
.badge { position: absolute; top: 1cm; right: 1cm; color: rgb(255, 0, 0); }
.reihe { display: flex; align-items: center; gap: 2mm; }
.spalte { display: grid; grid-template-columns: 1fr 1fr; align-items: center; }
.zentriert { margin: 0 auto; width: 5cm; }
.rechts { text-align: right; }
.unten { position: absolute; bottom: 1cm; left: 1cm; }
</style>

# Überschrift

Datum: {datum | date("D. MMMM YYYY")}

| Links | Mitte | Rechts |
|:------|:-----:|-------:|
| a     | b     | c      |

<comp class="note">Hinweis mit **Fett**</comp>

<comp class="kasten">Kasten ohne Randfarbe</comp>

<comp class="badge">Störer</comp>

<comp class="reihe"><comp>A</comp><comp>B</comp></comp>

<comp class="spalte"><comp>1</comp><comp>2</comp></comp>

<comp class="zentriert">Zentriert</comp>

<comp class="rechts">Rechtsbündig</comp>

<comp class="unten">Unten</comp>

<cards-sheet>
<typst>#std.text(fill: __pp_color("accent", "#1d4e89"))[Karte]</typst>
</cards-sheet>
"##;

/// Props, die wie Typst-Builtins heißen – ein Prop `rgb` darf die gleichnamige
/// Funktion im erzeugten Code nicht verdecken.
const BUILTIN_PROPS: &str = r##"  rgb: string = "rot"
  left: string = "links"
  right: string = "rechts"
  center: string = "mitte"
  top: string = "oben"
  bottom: string = "unten"
  black: string = "schwarz"
  range: number = 3
  datetime: string = "heute"
  calc: number = 4
"##;

/// Dokument mit `INHALT`; `props` landet im Kopf, `extra` im Inhalt.
fn dokument(props: &str, extra: &str) -> Project {
    Project::from_source(&format!("---\nuse:\n  - std/paper/cards-sheet\nprops:\n{props}  datum: date\n---\n{INHALT}\n{extra}\n"))
}

const DATEN: &str = r##"{"datum":"2026-12-06"}"##;

/// Props mit Builtin-Namen: der Codegen muss trotzdem rendern (CSS-Farben,
/// Ausrichtung, Tabelle, Datum, `cards-sheet`).
#[test]
fn props_mit_builtin_namen_render_trotzdem() {
    let p = dokument(BUILTIN_PROPS, "Props: {rgb} {left} {right} {center} {top} {bottom} {black} {range} {datetime} {calc}");
    rendern(&p, Some(DATEN));
}

/// Props einer Komponente gelten in ihrem ganzen Körper – dort erzeugter Code
/// (`<style>`, `<typst>`) darf die gleichnamigen Builtins nicht verdecken.
#[test]
fn komponenten_props_mit_builtin_namen() {
    let p = Project::from_files(
        [
            ("+document.ppr", "---\nuse: karte.ppr\n---\n\n<karte/>\n"),
            (
                "karte.ppr",
                r##"---
props:
  rgb: string = "rot"
  left: length = 3mm
  black: string = "schwarz"
  center: string = "mitte"
  range: number = 3
  datetime: string = "heute"
  calc: number = 2
---
<style>
.box { color: black; text-align: center; border-left: 1mm solid rgb(10, 20, 30); padding: {left}; }
p { margin: 1mm 0; }
.reihe { display: flex; align-items: center; gap: 1mm; }
</style>

<comp class="box">Karte {rgb}</comp>

<comp class="reihe"><comp>A</comp><comp>B</comp></comp>

<typst>#std.text(str(calc) + "/" + str(range) + "/" + str(datetime))</typst>
"##,
            ),
        ]
        .iter()
        .map(|(k, v)| (k.to_string(), v.as_bytes().to_vec())),
    )
    .expect("Projekt");
    rendern(&p, None);
}

/// Im erzeugten Code darf keiner der Builtin-Namen unpräfixiert stehen.
#[test]
fn erzeugter_code_praefixt_builtins() {
    // Ohne Props gleichen Namens: hier zählt nur, was der Codegen selbst erzeugt.
    let p = dokument("", "");
    let code = body_mit(&p, Some(DATEN));
    // Farb-Props aus Daten werden zu Typst-Farben, nicht zu Strings hinter `std.rgb`.
    assert!(code.contains(r##"#let datum = std.datetime(year: 2026, month: 12, day: 6)"##), "Datum als std.datetime:\n{code}");
    pruefe_praefixe(&code);
}

/// Auch die Beispielprojekte (CSS, `std/`-Komponenten, Bibliografie) dürfen keine
/// unpräfixierten Builtins erzeugen.
#[test]
fn beispiele_praefixen_builtins() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    let mut geprueft = 0;
    for entry in std::fs::read_dir(&dir).expect("examples/") {
        let path = entry.expect("Eintrag").path();
        if !path.is_dir() || path.extension().is_none_or(|e| e != "papyros") {
            continue;
        }
        let p = Project::open(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let code = p
            .typst_source(&Options::default())
            .unwrap_or_else(|e| panic!("{}:\n{}", path.display(), e.iter().map(|d| d.to_string()).collect::<Vec<_>>().join("\n")));
        pruefe_praefixe(&code);
        geprueft += 1;
    }
    assert!(geprueft >= 3, "nur {geprueft} Beispiele gefunden");
}

/// Sucht die Builtin-Namen im erzeugten Typst-Code und meldet unpräfixierte Treffer.
fn pruefe_praefixe(code: &str) {
    for name in ["rgb", "cmyk", "calc", "datetime", "range", "left", "right", "center", "top", "bottom", "black", "ttb", "horizon"] {
        // `std.name` ist erlaubt, `name` allein (als Wert oder Aufruf) nicht.
        let mut ab = 0;
        while let Some(rel) = code[ab..].find(name) {
            let pos = ab + rel;
            let before = &code[..pos];
            let after = &code[pos + name.len()..];
            let prev = before.chars().next_back();
            let next = after.chars().next();
            // Treffer nur als ganzes Wort zählen.
            let wort_anfang = prev.is_none_or(|c| !(c.is_alphanumeric() || c == '_' || c == '-'));
            let wort_ende = next.is_none_or(|c| !(c.is_alphanumeric() || c == '_' || c == '-'));
            if wort_anfang && wort_ende && !ist_erlaubt(before, after) && !ist_kommentar(before) {
                panic!("`{name}` steht unpräfixiert im erzeugten Code:\n{}", zeile(code, pos));
            }
            ab = pos + name.len();
        }
    }
}

/// Steht die Stelle in einem `//`-Kommentar (Prosa aus `<typst>`-Blöcken)?
fn ist_kommentar(before: &str) -> bool {
    let zeilen_start = before.rfind('\n').map_or(0, |i| i + 1);
    before[zeilen_start..].contains("//")
}

/// Stellen, an denen ein Builtin-Name nackt stehen darf: `std.name`, String-Literale,
/// Dictionary-Schlüssel/benannte Argumente (`name:`) und die `#let`-Bindung eines
/// Props oder Datenfelds mit genau diesem Namen (die soll es ja geben).
fn ist_erlaubt(before: &str, after: &str) -> bool {
    let prev = before.chars().next_back();
    let next = after.chars().next();
    if before.ends_with("std.") {
        return true;
    }
    // `..range(…)` ist ein Spread, kein Pfadzugriff.
    if prev == Some('.') && !before.ends_with("..") {
        return true;
    }
    if prev == Some('#') || before.ends_with("#let ") || before.ends_with("#let") {
        return true;
    }
    next == Some(':') || prev == Some('"') || next == Some('"')
}

/// Zeile um `pos` herum (für Fehlermeldungen).
fn zeile(code: &str, pos: usize) -> String {
    let start = code[..pos].rfind('\n').map_or(0, |i| i + 1);
    let ende = code[pos..].find('\n').map_or(code.len(), |i| pos + i);
    code[start..ende].to_string()
}

// ── (2) `var(--…)` und `__pp_color(…)` ───────────────────────────

const THEME_DOKUMENT: &str = r##"---
use:
  - karte.ppr
props:
  farbe: color
---
<style>
:root { --accent: gray; --brand: rgb(10, 20, 30); --radius: 2mm; }
.kasten { color: var(--accent); border: 1pt solid var(--brand); border-radius: var(--radius); }
</style>

<comp class="kasten">Kasten</comp>

<karte>Inhalt</karte>

<typst>#let __c = __pp_color("accent", "#000000")</typst>
"##;

const THEME_KARTE: &str = r##"---
props:
  titel: string = "Karte"
---
<style>
:root { --accent: red; }
.karte { color: var(--accent); }
</style>

<comp class="karte">{titel}</comp>

<typst>#let __c = __pp_color("accent", "#000000")</typst>
"##;

const THEME_DATEN: &str = r##"{"farbe":"gray"}"##;

fn theme_projekt() -> Project {
    Project::from_files(
        [("+document.ppr", THEME_DOKUMENT), ("karte.ppr", THEME_KARTE)]
            .iter()
            .map(|(k, v)| (k.to_string(), v.as_bytes().to_vec())),
    )
    .expect("Projekt")
}

/// `gray`, `rgb(…)` und Hex landen als Hex in `__pp_theme` – nur so kann
/// `__pp_color` daraus mit `std.rgb(…)` eine Farbe machen.
#[test]
fn theme_tokens_sind_hex_normalisiert() {
    let code = body_mit(&theme_projekt(), Some(THEME_DATEN));
    assert!(code.contains(r##""accent": "#808080""##), "`gray` muss als Hex im Theme stehen:\n{code}");
    assert!(code.contains(r##""brand": "#0a141e""##), "`rgb(10, 20, 30)` muss als Hex im Theme stehen:\n{code}");
    assert!(code.contains(r##""radius": "2mm""##), "Längen bleiben unverändert:\n{code}");
}

/// Compile-Zeit (`var(--…)`) und Laufzeit (`__pp_color`) müssen dieselbe Farbe
/// liefern: `__pp_color` geht über `__pp_color_val` statt direkt über `std.rgb`.
#[test]
fn pp_color_nutzt_normierte_werte() {
    let code = body_mit(&theme_projekt(), Some(THEME_DATEN));
    assert!(
        code.contains("#let __pp_color(name, default) = __pp_color_val(__pp_theme.at(name, default: default))"),
        "`__pp_color` muss nicht-Hex-Werte normalisieren:\n{code}"
    );
    assert!(code.contains(r##"fill: std.rgb("#808080")"##), "`var(--accent)` wird zu Hex aufgelöst:\n{code}");
}

/// Komponenten-lokales `:root` gilt auch für `__pp_color(…)` im `<typst>`-Block
/// (Scoping wie bei `var(--…)`, siehe docs/DESIGN.md) und bleibt lokal.
#[test]
fn lokales_root_gilt_auch_fuer_pp_color() {
    let code = body_mit(&theme_projekt(), Some(THEME_DATEN));
    assert!(
        code.contains(r##"#let __pp_theme = __pp_theme + ("accent": "#ff0000")"##),
        "lokales `:root` fehlt in der Komponente:\n{code}"
    );
    assert_eq!(
        code.matches("#let __pp_theme = __pp_theme + ").count(),
        1,
        "nur die Komponente mit eigenem `:root` bekommt ein lokales Theme:\n{code}"
    );
    // Das globale Theme bleibt beim Dokumentwert.
    let global = code.lines().find(|l| l.contains("#let __pp_theme = (")).expect("globales Theme");
    assert!(global.contains(r##""accent": "#808080""##), "globales Theme verändert: {global}");
    assert!(!global.contains("#ff0000"), "lokales `:root` darf nicht global gelten: {global}");
}

/// `<typst>#__pp_color(…)</typst>` mit einer Farbnamen-`var` rendert (vorher:
/// `std.rgb("gray")` → Typst-Fehler).
#[test]
fn pp_color_mit_farbnamen_rendert() {
    let p = Project::from_source(
        "<style>\n:root { --accent: gray; }\n</style>\n\n<typst>#std.block(fill: __pp_color(\"accent\", \"#000000\"))[Grau]</typst>\n",
    );
    rendern(&p, None);
}
