//! Übersetzung des Syntaxbaums in Typst-Code.
//!
//! Alle eingebauten Typst-Funktionen werden als `std.…` angesprochen, damit
//! Props oder Daten mit Namen wie `page` oder `image` nichts kaputt machen.
//!
//! Aufgeteilt nach Aufgabe: `program` (Kopf, Theme, Bibliografie), `styling`
//! (Element- und Klassenregeln), `components` (eigene Komponenten), `elements`
//! (Elemente, Slots, Includes), `blocks`/`inlines` (Markdown-Knoten), `layout`
//! (Box, Grid, Flex), `table` (Zellen), `svg` und `util` (Helfer).

mod blocks;
mod components;
mod elements;
mod inlines;
mod layout;
mod program;
mod styling;
mod svg;
mod table;
mod util;

use std::collections::{BTreeMap, HashMap};

use akku::json::Value as Json;

use crate::ast::{Align, AttrValue, Block, Element, Inline, Item};
use crate::compiler::{Component, PprFile, Unit, join, norm_key};
use crate::css::{self, Display, Position, Rule, Selector, Styled, Wrapper};
use crate::diag::{Diagnostic, suggest};
use crate::expr::quote;
use crate::front::{self, Prop, Ty};
use crate::security::{SecurityPolicy, is_std_path, math_has_code};
use util::dedupe;

const PRELUDE: &str = include_str!("../prelude.typ");

pub const BUILTIN_ELEMENTS: &[&str] = &["comp", "slot", "br", "hr", "img", "attach", "Include", "Header", "Footer", "Background", "Foreground", "table", "thead", "tbody", "tfoot", "tr", "th", "td"];

/// Marke in `Gen::marks` für die Stelle der automatischen Bibliografie. Sie steht
/// nie im erzeugten Code; Marks wandern durch Captures und Hoisting mit, deshalb
/// bleibt die Stelle auch in einer Layout-Variante richtig.
const BIB_MARKE: &str = "$pp_bibliografie";

pub struct Generated {
    pub code: String,
    /// (Byte-Offset im Code, Datei, Zeile)
    pub marks: Vec<(usize, String, usize)>,
    pub warnings: Vec<Diagnostic>,
}

pub struct Input<'a> {
    pub unit: &'a Unit,
    pub files: &'a BTreeMap<String, Vec<u8>>,
    pub data: Option<&'a Json>,
    pub today: Option<(i32, u8, u8)>,
    pub security: SecurityPolicy,
}

#[derive(Clone, Copy)]
struct Ctx<'a> {
    file: &'a PprFile,
    comp: Option<&'a Component>,
    pre_line: bool,
    /// Innerhalb einer flex-Zeile: Blöcke nicht auf volle Breite ziehen.
    in_flex: bool,
    /// Innerhalb von `{#if}`/`{#each}`: Bedingungen und Schleifenvariablen stehen
    /// nicht zur Verfügung, wenn Kopf-/Fußzeilen auf Dokumentebene wandern.
    in_conditional: bool,
}

impl<'a> Ctx<'a> {
    /// Kontext innerhalb einer Bedingung/Schleife (Bedingung/Schleifenvariable geht beim Hoisten verloren).
    fn conditional(&self) -> Ctx<'a> {
        Ctx { in_conditional: true, ..*self }
    }
}

struct Gen<'a> {
    out: String,
    marks: Vec<(usize, String, usize)>,
    unit: &'a Unit,
    files: &'a BTreeMap<String, Vec<u8>>,
    comps: HashMap<String, &'a Component>,
    errors: Vec<Diagnostic>,
    warnings: Vec<Diagnostic>,
    /// Klassen aus globalen `.css`-Dateien: Name → (Deklarationen, Datei). Sie gelten
    /// überall (Dokument, Komponenten, Includes).
    global_classes: Vec<(String, Vec<css::Decl>, String)>,
    global_class_elements: Vec<(String, String, Vec<css::Decl>, String)>,
    /// Klassen aus `<style>` des Dokuments (`+document.ppr`): `(Name, Deklarationen, Datei)`.
    /// Sie gelten nur im Dokument selbst und in `<Include>`-Dateien, nicht in Komponenten.
    doc_classes: Vec<(String, Vec<css::Decl>, String)>,
    doc_class_elements: Vec<(String, String, Vec<css::Decl>, String)>,
    theme_vars: css::Vars,
    used_cite: bool,
    used_bibliography: bool,
    has_table_cols: bool,
    /// Gerade gerenderte `<Include>`-Dateien (Zyklusschutz, Pfadkette).
    inc_stack: Vec<String>,
    /// Gerade expandierte Fußnoten als (Datei, `[^id]`) – Zyklusschutz.
    fn_stack: Vec<(String, String)>,
    security: SecurityPolicy,
    /// Seiten-Scopes je offener Ebene (Dokument, Komponente) für `<Header>`, `<Footer>`,
    /// `<Background>`, `<Foreground>` sowie gehoistete `@page`-Regeln aus `<Include>`.
    page_scopes: Vec<PageScope>,
}

/// Seitentyp-Auswahl an `<Header>`, `<Footer>`, `<Background>` und `<Foreground>`.
#[derive(Clone)]
enum PageTarget {
    /// Alle Seiten (`explicit: true` bei explizitem `page="all"` oder `skip-first="false"`).
    All { explicit: bool },
    First,
    Rest,
    Even,
    Odd,
    /// Laufzeit-Ausdruck aus `skip-first={expr}`.
    SkipFirstDyn(String),
}

struct PageSlotEntry {
    target: PageTarget,
    code: String,
    marks: Vec<(usize, String, usize)>,
}

struct PageScope {
    insert_at: (usize, usize),
    saw_content: bool,
    skip_first_header: bool,
    skip_first_footer: bool,
    page_bg_image: Option<String>,
    raw_hoists: Vec<Hoisted>,
    headers: Vec<PageSlotEntry>,
    footers: Vec<PageSlotEntry>,
    backgrounds: Vec<PageSlotEntry>,
    foregrounds: Vec<PageSlotEntry>,
}

pub(super) struct PageRulesInfo {
    pub skip_first_header: bool,
    pub skip_first_footer: bool,
    pub bg_image: Option<String>,
}

/// Klassen eines Elements, die erst zur Laufzeit feststehen (`class={ausdruck}`).
struct DynClass {
    /// Typst-Ausdruck, der die Klassennamen liefert.
    expr: String,
    /// Geltende Klassenregeln in Kaskaden-Reihenfolge (global → Dokument → Datei).
    rules: Vec<(String, Styled)>,
    /// Nachfahren-Regeln (`.klasse element`) in Kaskaden-Reihenfolge.
    elements: Vec<(String, String, Vec<css::Decl>, String)>,
}

/// `#set std.page(…)`-Zeile, die erst auf Dokument- bzw. Komponentenebene eingesetzt wird.
struct Hoisted {
    code: String,
    /// Marks relativ zum Anfang von `code`.
    marks: Vec<(usize, String, usize)>,
}

pub fn generate(input: Input) -> Result<Generated, Vec<Diagnostic>> {
    let unit = input.unit;
    let mut g = Gen {
        out: String::with_capacity(16 * 1024),
        marks: vec![],
        unit,
        files: input.files,
        comps: unit.components.iter().map(|c| (norm_key(&c.name), c)).collect(),
        errors: vec![],
        warnings: vec![],
        global_classes: vec![],
        global_class_elements: vec![],
        doc_classes: vec![],
        doc_class_elements: vec![],
        theme_vars: css::default_vars(),
        used_cite: false,
        used_bibliography: false,
        has_table_cols: false,
        inc_stack: vec![],
        fn_stack: vec![],
        security: input.security,
        page_scopes: vec![],
    };
    g.program(input.data, input.today);
    // Dynamische Klassen erzeugen den Elementkörper je Layout-Variante – identische
    // Meldungen aus diesen Varianten sind dieselbe Meldung.
    dedupe(&mut g.errors);
    dedupe(&mut g.warnings);
    if g.errors.is_empty() {
        Ok(Generated { code: g.out, marks: g.marks, warnings: g.warnings })
    } else {
        Err(g.errors)
    }
}
