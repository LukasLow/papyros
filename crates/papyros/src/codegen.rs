//! Übersetzung des Syntaxbaums in Typst-Code.
//!
//! Alle eingebauten Typst-Funktionen werden als `std.…` angesprochen, damit
//! Props oder Daten mit Namen wie `page` oder `image` nichts kaputt machen.

use std::collections::{BTreeMap, HashMap};

use akku::json::Value as Json;

use crate::ast::{Align, AttrValue, Block, Element, Inline, Item};
use crate::compiler::{Component, PrsFile, Unit, join, norm_key};
use crate::css::{self, Display, Position, Rule, Selector, Styled, Wrapper};
use crate::diag::{Diagnostic, suggest};
use crate::expr::quote;
use crate::front::{self, Prop, Ty};

const PRELUDE: &str = include_str!("prelude.typ");

pub const BUILTIN_ELEMENTS: &[&str] = &["cmp", "slot", "br", "hr", "Include", "Header", "Footer"];

/// Platzhalter im erzeugten Typst-Code für die automatische Bibliografie; wird
/// nach dem Durchlauf durch den echten Aufruf (oder nichts) ersetzt.
const BIB_PLATZHALTER: &str = "\u{0}__pp_bib_platzhalter__\u{0}";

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
}

#[derive(Clone, Copy)]
struct Ctx<'a> {
    file: &'a PrsFile,
    comp: Option<&'a Component>,
    pre_line: bool,
    /// Innerhalb einer flex-Zeile: Blöcke nicht auf volle Breite ziehen.
    in_flex: bool,
    skip_first_header: bool,
    skip_first_footer: bool,
    /// `#set std.page(…)` erreicht von hier aus keine Seite: Container (Block, Grid,
    /// Box), `{#if}`/`{#each}`, `<slot/>` und `<Include>` kapseln die Einstellung.
    in_container: bool,
    /// Innerhalb von `{#if}`/`{#each}`: Bedingungen und Schleifenvariablen stehen
    /// nicht zur Verfügung, wenn Kopf-/Fußzeilen auf Dokumentebene wandern.
    in_conditional: bool,
}

impl<'a> Ctx<'a> {
    /// Kontext innerhalb eines Containers: Seiten-Einstellungen greifen dort nicht.
    fn contained(&self) -> Ctx<'a> {
        Ctx { in_container: true, ..*self }
    }

    /// Kontext innerhalb einer Bedingung/Schleife (dito, plus Bedingung geht verloren).
    fn conditional(&self) -> Ctx<'a> {
        Ctx { in_container: true, in_conditional: true, ..*self }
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
    /// Klassen aus `<style>` des Dokuments (`+document.prs`): `(Name, Deklarationen, Datei)`.
    /// Sie gelten nur im Dokument selbst und in `<Include>`-Dateien, nicht in Komponenten.
    doc_classes: Vec<(String, Vec<css::Decl>, String)>,
    doc_class_elements: Vec<(String, String, Vec<css::Decl>, String)>,
    theme_vars: css::Vars,
    page_margin: Option<[String; 4]>,
    used_cite: bool,
    used_bibliography: bool,
    /// Gerade gerenderte `<Include>`-Dateien (Zyklusschutz, Pfadkette).
    inc_stack: Vec<String>,
    /// Gerade expandierte Fußnoten als (Datei, `[^id]`) – Zyklusschutz.
    fn_stack: Vec<(String, String)>,
    /// Puffer für `#set std.page(…)`-Code je offener Ebene (Dokument, Komponente).
    hoists: Vec<Vec<Hoisted>>,
}

/// Ergebnis der Auswertung von `skip-first` an `<Header>`/`<Footer>`.
enum SkipFirst {
    Ja,
    Nein,
    /// Ausdruck: entscheidet erst zur Laufzeit (Typst-Bedingung im Kopf/Footer).
    Dynamisch(String),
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
        page_margin: None,
        used_cite: false,
        used_bibliography: false,
        inc_stack: vec![],
        fn_stack: vec![],
        hoists: vec![],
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

/// Gleiche Meldungen (Datei, Zeile, Text) nur einmal behalten.
fn dedupe(list: &mut Vec<Diagnostic>) {
    let mut seen: Vec<(Option<String>, Option<usize>, String)> = vec![];
    list.retain(|d| {
        let key = (d.file.clone(), d.line, d.message.clone());
        if seen.contains(&key) {
            return false;
        }
        seen.push(key);
        true
    });
}

/// Text für Typst-Markup escapen.
fn escape(s: &str, at_start: bool) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    let chars: Vec<char> = s.chars().collect();
    let mut only_digits = at_start;
    for (i, &c) in chars.iter().enumerate() {
        let prev_ws = if i == 0 { at_start } else { chars[i - 1].is_whitespace() };
        let next = chars.get(i + 1).copied();
        match c {
            '\\' | '#' | '*' | '_' | '`' | '$' | '<' | '>' | '@' | '[' | ']' | '~' | '{' | '}' => {
                out.push('\\');
                out.push(c);
            }
            '/' if prev_ws || matches!(next, Some('/' | '*')) => out.push_str("\\/"),
            '-' | '+' | '=' if prev_ws => {
                out.push('\\');
                out.push(c);
            }
            '.' | ')' if only_digits && i > 0 => {
                out.push('\\');
                out.push(c);
            }
            _ => out.push(c),
        }
        if !c.is_ascii_digit() {
            only_digits = false;
        }
    }
    out
}

/// Taugt der Name als Typst-Variable? `#let`-Bezeichner kennen kein `-` (das wäre
/// eine Subtraktion) und keine Schlüsselwörter (`in`, `for`, `none` …).
fn typst_ident_ok(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(|c| c.is_alphabetic() || c == '_')
        && chars.all(|c| c.is_alphanumeric() || c == '_')
        && !front::is_keyword(name)
}

/// Elemente mit `slot="…"` in einem Teilbaum einsammeln – sie sind keine direkten
/// Kinder des Komponentenaufrufs und damit keine benannten Slots.
fn nested_slots(blocks: &[Block], out: &mut Vec<(usize, String, String)>) {
    let mut look = |item: &Item| {
        if let Item::Element(el) = item
            && let Some(slot) = el.attr_str("slot")
        {
            out.push((el.line, el.name.clone(), slot.to_string()));
        }
    };
    crate::compiler::walk_blocks(blocks, &mut look);
}

fn label_ok(label: &str) -> bool {
    !label.is_empty() && label.chars().all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | ':' | '.'))
}

/// Seitenrand-Dict für Typst; ungesetzte Seiten (`auto`) fallen weg, damit
/// `@page { margin-top: 10mm }` keine `auto`-Werte nach Typst schickt.
fn page_margin_dict(sides: &[String; 4], names: [&str; 4]) -> String {
    let parts: Vec<String> = sides
        .iter()
        .zip(names)
        .filter(|(v, _)| v.as_str() != "auto")
        .map(|(v, n)| format!("{n}: {v}"))
        .collect();
    format!("({})", parts.join(", "))
}

/// Ausrichtung, Richtung oder Basispunkt (`left`, `center`, `top`, `ttb`, …) mit
/// `std.`-Präfix: ein Prop oder Datenfeld gleichen Namens (`left`, `center`, …)
/// darf den erzeugten Wert nicht überschreiben.
fn align_kw(a: &str) -> String {
    match a {
        "left" | "right" | "center" | "top" | "bottom" | "horizon" | "start" | "end" | "ttb" | "btt" | "ltr" | "rtl" => format!("std.{a}"),
        other => other.to_string(),
    }
}

/// Enthält der Typ – auch verschachtelt – einen Dateipfad?
fn hat_pfad(ty: &Ty) -> bool {
    match ty {
        Ty::Path => true,
        Ty::List(inner) => hat_pfad(inner),
        Ty::Object(fields) => fields.iter().any(|f| hat_pfad(&f.ty)),
        _ => false,
    }
}

/// Typst-Code, der alle Pfadwerte in `value` relativ zu `dir` auflöst – auch in
/// Objekten und Objektlisten. Attributwerte gelten relativ zur aufrufenden Datei,
/// Standardwerte relativ zur Datei der Komponente.
fn resolve_paths(ty: &Ty, value: &str, dir: &str, depth: usize) -> Option<String> {
    if !hat_pfad(ty) {
        return None;
    }
    Some(match ty {
        Ty::Path => format!("__pp_resolve({}, {value})", quote(dir)),
        Ty::List(inner) => {
            let item = resolve_paths(inner, &format!("__q{depth}"), dir, depth + 1)?;
            format!("if {value} == none {{ none }} else {{ __pp_iter({value}).map(__q{depth} => {item}) }}")
        }
        Ty::Object(fields) => {
            let updates: Vec<String> = fields
                .iter()
                .filter_map(|f| {
                    let v = format!("__o{depth}.at({}, default: none)", quote(&f.name));
                    resolve_paths(&f.ty, &v, dir, depth + 1).map(|code| format!("{}: {code}", quote(&f.name)))
                })
                .collect();
            if updates.is_empty() {
                value.to_string()
            } else {
                format!(
                    "{{ let __o{depth} = {value}; if __o{depth} == none {{ none }} else {{ __o{depth} + ({}) }} }}",
                    updates.join(", ")
                )
            }
        }
        _ => value.to_string(),
    })
}

/// Theme-Wert für `__pp_theme`: Farben werden zu Hex (`std.rgb(…)` in
/// `__pp_color` versteht nur Hex), alles andere bleibt unverändert.
fn theme_value(v: &str) -> String {
    css::color_hex(v).unwrap_or_else(|| v.to_string())
}

fn args(list: &[(String, String)]) -> String {
    // Spätere Einträge überschreiben frühere
    let mut seen: Vec<(String, String)> = vec![];
    for (k, v) in list {
        if let Some(e) = seen.iter_mut().find(|(sk, _)| sk == k) {
            e.1 = v.clone();
        } else {
            seen.push((k.clone(), v.clone()));
        }
    }
    seen.iter().map(|(k, v)| format!("{k}: {v}")).collect::<Vec<_>>().join(", ")
}

/// Box-Argumente eines Styles: `above`/`below` gelten nur für Blöcke, `clip` auch für
/// ein Hintergrundbild (sonst ragt es über den Rahmen).
fn box_dict(st: &Styled, is_block: bool) -> Vec<(String, String)> {
    let mut b = st.block.clone();
    if let Some(w) = &st.width {
        b.push(("width".into(), w.clone()));
    }
    if let Some(h) = &st.height {
        b.push(("height".into(), h.clone()));
    }
    if st.background_image.is_some() && !b.iter().any(|(k, _)| k == "clip") {
        b.push(("clip".into(), "true".into()));
    }
    if is_block {
        // Nur gesetzte Ränder wirken – ein fehlendes `margin-bottom` darf die Gegenseite
        // nicht auf `0` ziehen.
        if let Some([t, _, bot, _]) = &st.margin {
            if st.margin_set[0] {
                b.push(("above".into(), t.clone()));
            }
            if st.margin_set[2] {
                b.push(("below".into(), bot.clone()));
            }
        }
    } else {
        b.retain(|(k, _)| k != "breakable");
    }
    b
}

/// Seitenränder eines Styles: `(oben, rechts, unten, links)`; nicht gesetzte Seiten sind `0pt`.
fn margin_sides(st: &Styled) -> (Option<String>, String, Option<String>, String) {
    match &st.margin {
        Some([t, r, b, l]) => (
            st.margin_set[0].then(|| t.clone()),
            if st.margin_set[1] { r.clone() } else { "0pt".into() },
            st.margin_set[2].then(|| b.clone()),
            if st.margin_set[3] { l.clone() } else { "0pt".into() },
        ),
        None => (None, "0pt".into(), None, "0pt".into()),
    }
}

/// Layout-Wirkung einer Klasse über die Basis legen. Das `style`-Attribut (Basis) hat
/// Vorrang wie in der Kaskade – gesetzte Basiswerte bleiben also stehen.
fn merge_layout(base: &Styled, cls: &Styled) -> Styled {
    let mut s = base.clone();
    if cls.display_set && !base.display_set {
        s.display = cls.display.clone();
        s.display_set = true;
    }
    if base.grid_columns.is_none() && cls.grid_columns.is_some() {
        s.grid_columns = cls.grid_columns.clone();
    }
    if base.row_gap.is_none() && cls.row_gap.is_some() {
        s.row_gap = cls.row_gap.clone();
    }
    if base.col_gap.is_none() && cls.col_gap.is_some() {
        s.col_gap = cls.col_gap.clone();
    }
    if base.justify.is_none() && cls.justify.is_some() {
        s.justify = cls.justify.clone();
    }
    if base.align_items.is_none() && cls.align_items.is_some() {
        s.align_items = cls.align_items.clone();
    }
    s.flex_column |= cls.flex_column;
    s.flex_wrap |= cls.flex_wrap;
    s.pre_line |= cls.pre_line;
    if base.columns.is_none() && cls.columns.is_some() {
        s.columns = cls.columns.clone();
    }
    if base.break_before.is_none() && cls.break_before.is_some() {
        s.break_before = cls.break_before.clone();
    }
    if base.break_after.is_none() && cls.break_after.is_some() {
        s.break_after = cls.break_after.clone();
    }
    if base.max_width.is_none() && cls.max_width.is_some() {
        s.max_width = cls.max_width.clone();
    }
    if base.max_height.is_none() && cls.max_height.is_some() {
        s.max_height = cls.max_height.clone();
    }
    s
}

/// Wirken zwei Styles gleich aufs Layout? Dann genügt eine Variante im erzeugten Code.
fn same_layout(a: &Styled, b: &Styled) -> bool {
    a.display == b.display
        && a.grid_columns == b.grid_columns
        && a.row_gap == b.row_gap
        && a.col_gap == b.col_gap
        && a.justify == b.justify
        && a.align_items == b.align_items
        && a.flex_column == b.flex_column
        && a.flex_wrap == b.flex_wrap
        && a.pre_line == b.pre_line
        && a.columns == b.columns
        && a.break_before == b.break_before
        && a.break_after == b.break_after
        && a.max_width == b.max_width
        && a.max_height == b.max_height
}

/// Layout-Varianten eines Elements: je dynamischer Klasse mit eigener Layout-Wirkung eine,
/// in umgekehrter Kaskaden-Reihenfolge (die zuletzt passende Klasse gewinnt), die Basis zuletzt.
fn layout_variants(s: &Styled, dyn_class: Option<&DynClass>) -> Vec<(Option<String>, Styled)> {
    let mut out: Vec<(Option<String>, Styled)> = vec![];
    if let Some(dy) = dyn_class {
        for (name, st) in dy.rules.iter().rev() {
            let st = merge_layout(s, st);
            if same_layout(&st, s) || out.iter().any(|(_, v)| same_layout(v, &st)) {
                continue;
            }
            out.push((Some(name.clone()), st));
        }
    }
    out.push((None, s.clone()));
    out
}

/// Code samt Marks an einen Puffer anhängen (Marks bleiben relativ zum Puffer).
fn push_captured(buf: &mut String, marks: &mut Vec<(usize, String, usize)>, code: &str, src: &[(usize, String, usize)]) {
    let base = buf.len();
    buf.push_str(code);
    for (off, file, line) in src {
        marks.push((base + off, file.clone(), *line));
    }
}

/// Typst-Name für einen Zitierstil. Groß-/Kleinschreibung ist egal (`APA` = `apa`),
/// unbekannte Namen reicht Typst selbst durch und prüft sie dort.
fn cite_style(name: &str) -> String {
    let key = name.trim().to_lowercase();
    match key.as_str() {
        "apa" => "apa",
        "ieee" => "ieee",
        "iso-690" | "iso690" | "din-1505" | "din" => "iso-690-author-date",
        "iso-690-numeric" => "iso-690-numeric",
        "harvard" => "harvard-cite-them-right",
        "chicago" => "chicago-author-date",
        "chicago-notes" => "chicago-notes",
        "mla" => "mla",
        other => other,
    }
    .to_string()
}

impl<'a> Gen<'a> {
    fn mark(&mut self, file: &PrsFile, line: usize) {
        self.mark_path(&file.path, line);
    }

    /// Marke für Code, der nicht direkt aus einer `.prs`-Zeile stammt.
    fn mark_path(&mut self, path: &str, line: usize) {
        if line > 0 {
            self.marks.push((self.out.len(), path.to_string(), line));
        }
    }

    fn w(&mut self, s: &str) {
        self.out.push_str(s);
    }

    fn err(&mut self, file: &PrsFile, line: usize, msg: impl Into<String>) {
        self.errors.push(Diagnostic::error(msg).at(&file.path, line));
    }

    /// Standardwert eines Props als Typst-Code – Literale werden typspezifisch
    /// übersetzt (`color = navy`, `date = 2026-01-01`, `width = 3cm`), alles andere
    /// ist ein papyros-Ausdruck.
    fn prop_default(&mut self, file: &PrsFile, line: usize, p: &Prop) -> String {
        let Some(d) = p.default.as_deref() else { return "none".into() };
        let mut problems = vec![];
        let code = front::default_to_typst(d, &p.ty, &p.name, &mut problems);
        for msg in problems {
            self.err(file, line, msg);
        }
        code
    }

    /// Sprache einer Datei: eigenes `lang:` oder die des Dokuments.
    fn lang_of(&self, file: &PrsFile) -> String {
        file.front.lang.clone().unwrap_or_else(|| self.unit.entry.front.lang.clone().unwrap_or_else(|| "de".into()))
    }

    fn expr(&mut self, file: &PrsFile, line: usize, e: &str) -> String {
        let lang = self.lang_of(file);
        match crate::expr::translate_lang(e, &lang) {
            Ok(t) => t,
            Err(msg) => {
                self.err(file, line, format!("Ausdruck `{e}`: {msg}"));
                "none".into()
            }
        }
    }

    /// Projektpfad prüfen und als absoluten Pfad liefern. Groß-/Kleinschreibung ist
    /// egal (`Bilder/Logo.PNG` findet `bilder/logo.png`), ausgegeben wird der echte Pfad.
    fn resolve_path(&mut self, file: &PrsFile, line: usize, src: &str) -> String {
        if src.starts_with("http://") || src.starts_with("https://") {
            self.err(file, line, format!("`{src}`: Dateien aus dem Netz werden nicht geladen – lege die Datei ins Projekt"));
            return "\"\"".into();
        }
        let path = join(&file.dir, src);
        let Some(real) = crate::compiler::find_path(self.files.keys(), &path) else {
            let hint = suggest(&path, self.files.keys().map(String::as_str));
            let mut d = Diagnostic::error(format!("Datei `{path}` nicht gefunden")).at(&file.path, line);
            if let Some(h) = hint {
                d = d.hint(format!("meintest du `{h}`?"));
            }
            self.errors.push(d);
            return quote(&format!("/{path}"));
        };
        quote(&format!("/{real}"))
    }

    // ── Programm ──────────────────────────────────────────────────

    fn program(&mut self, data: Option<&Json>, today: Option<(i32, u8, u8)>) {
        let unit = self.unit;
        let entry = unit.entry.clone();

        let lang = entry.front.lang.clone().unwrap_or_else(|| "de".into());
        self.w(&format!("#let __pp_lang = {}\n", quote(&lang)));
        // Farbtabelle aus `value.rs` – eine Quelle für Rust und Typst.
        self.w(&crate::value::typst_named_colors());
        self.w(PRELUDE);
        self.w("\n");

        // meta aus dem Dokument-Kopf
        let mut meta: Vec<(String, Json)> = vec![];
        for (k, v) in &entry.front.meta {
            if matches!(k.as_str(), "props" | "use") {
                continue;
            }
            meta.retain(|(mk, _)| mk != k);
            meta.push((k.clone(), v.clone()));
        }
        let meta_parts: Vec<String> = meta.iter().map(|(k, v)| format!("{}: {}", quote(k), front::json_to_typst(v))).collect();
        self.w(&format!("#let meta = ({})\n", if meta_parts.is_empty() { ":".to_string() } else { meta_parts.join(", ") }));
        // `today` ist immer definiert, damit `{#if today}` auch ohne Datumsangabe funktioniert.
        match today {
            Some((y, m, d)) => self.w(&format!("#let today = std.datetime(year: {y}, month: {m}, day: {d})\n")),
            None => self.w("#let today = none\n"),
        }
        let bibs: Vec<String> = unit.bibs.iter().map(|b| quote(&format!("/{b}"))).collect();
        self.w(&format!("#let __pp_bib = ({})\n", if bibs.is_empty() { String::new() } else { format!("{},", bibs.join(", ")) }));
        // Zitierstil: Groß-/Kleinschreibung ist egal, eigene `.csl`-Dateien werden
        // vorab geprüft (sonst scheitert erst Typst mit einer kryptischen Meldung).
        let style = match entry.front.citation_style.as_deref() {
            Some(s) if s.to_lowercase().ends_with(".csl") => self.resolve_path(&entry, 0, s),
            Some(s) => quote(&cite_style(s)),
            None => quote("apa"),
        };
        self.w(&format!("#let __pp_cite_style = {style}\n"));

        // Globale Klassen und Theme-Variablen sammeln (CSS-Dateien, Dokument)
        let mut global_rules: Vec<(Rule, String)> = unit.global_css.clone();
        global_rules.extend(entry.rules.iter().cloned().map(|r| (r, entry.path.clone())));
        // `url(…)` in globalen `.css`-Dateien relativ zur `.css`-Datei auflösen – bisher
        // wurde es relativ zum Dokument gesucht.
        for (r, f) in &mut global_rules {
            if f.ends_with(".css") {
                css::absolutize_urls(&mut r.decls, &crate::compiler::dir_of(f));
            }
        }
        for (r, f) in &global_rules {
            // Nur `.css`-Dateien sind global; `<style>`-Klassen (auch im Dokument) sind
            // datei-lokal und dürfen gleichnamige Klassen in Komponenten nicht überschreiben.
            let global = f.ends_with(".css");
            match &r.selector {
                Selector::Root => css::collect_vars(&r.decls, &mut self.theme_vars),
                Selector::Class(c) if global => self.global_classes.push((c.clone(), r.decls.clone(), f.clone())),
                Selector::Class(c) => self.doc_classes.push((c.clone(), r.decls.clone(), f.clone())),
                Selector::ClassElement(c, e) if global => {
                    self.global_class_elements.push((c.clone(), e.clone(), r.decls.clone(), f.clone()));
                }
                Selector::ClassElement(c, e) => self.doc_class_elements.push((c.clone(), e.clone(), r.decls.clone(), f.clone())),
                _ => {}
            }
        }
        let mut theme_entries = vec![];
        for (k, v) in &self.theme_vars {
            let resolved = css::resolve_vars(v, &self.theme_vars).unwrap_or_else(|_| v.clone());
            let name = k.trim_start_matches("--");
            theme_entries.push(format!("{}: {}", quote(name), quote(&theme_value(&resolved))));
        }
        self.w(&format!(
            "#let __pp_theme = ({})\n#let __pp_var(name, default) = __pp_theme.at(name, default: default)\n#let __pp_color(name, default) = __pp_color_val(__pp_theme.at(name, default: default))\n",
            if theme_entries.is_empty() { ":".to_string() } else { theme_entries.join(", ") }
        ));

        // Feste Seitenränder für `position: fixed` sammeln: zuerst die Komponenten
        // (`<A4>`, `<Report>`, `<Din5008B>` … setzen sie im eigenen `@page`), dann
        // Dokument und `.css` – die globalen Regeln gewinnen.
        let comp_margins: Vec<(Rule, String)> = unit
            .components
            .iter()
            .flat_map(|c| {
                c.file
                    .rules
                    .iter()
                    .filter(|r| r.selector == Selector::Page(None))
                    .map(|r| (r.clone(), c.file.path.clone()))
            })
            .collect();
        self.take_page_margins(&comp_margins);
        self.take_page_margins(&global_rules);

        // Komponenten
        for comp in &unit.components {
            self.component_def(comp);
        }

        // Daten: Marke setzen, damit Fehler hier nicht auf die zuletzt geladene
        // Komponente zeigen.
        self.mark(&entry, 1);
        self.data_bindings(&entry, data);

        // Globale Einstellungen
        self.mark(&entry, 1);
        let lang = entry.front.lang.clone().unwrap_or_else(|| "de".into());
        self.w(&format!("#set std.text(lang: {})\n", quote(&lang)));
        let mut doc_args = vec![];
        if let Some(t) = &entry.front.title {
            doc_args.push(format!("title: {}", quote(t)));
        }
        if let Some(a) = &entry.front.author {
            doc_args.push(format!("author: {}", quote(a)));
        }
        // Beschreibung, Schlüsselwörter und Datum landen als PDF-Metadaten im Dokument.
        if let Some(d) = &entry.front.description {
            doc_args.push(format!("description: {}", quote(d)));
        }
        if !entry.front.keywords.is_empty() {
            let list: Vec<String> = entry.front.keywords.iter().map(|k| quote(k)).collect();
            doc_args.push(format!("keywords: ({},)", list.join(", ")));
        }
        if let Some(d) = &entry.front.date {
            match crate::value::parse_date(d) {
                Some((y, m, day)) => doc_args.push(format!("date: std.datetime(year: {y}, month: {m}, day: {day})")),
                None => self.errors.push(
                    Diagnostic::error(format!("`date: {d}` ist kein Datum (erwartet JJJJ-MM-TT)"))
                        .in_file(&entry.path)
                        .hint("Beispiel: `date: 2026-01-02`"),
                ),
            }
        }
        if !doc_args.is_empty() {
            self.w(&format!("#set std.document({})\n", doc_args.join(", ")));
        }
        if let Some(n) = &entry.front.numbering {
            self.w(&format!("#set std.heading(numbering: {})\n", quote(n)));
        }
        if let Some(f) = &entry.front.page_numbering {
            // Seitenzahlen laufen über den Prelude-State: `#set std.page(numbering: …)`
            // hier im Dokument erreicht nicht zuverlässig jede Seite.
            self.w(&format!("#__pp_page_fmt.update({})\n", quote(f)));
        }

        // Globale Styles
        let (skip_first_header, skip_first_footer) = self.page_rules(&global_rules);
        for (r, path) in &global_rules {
            let file = self.file_for(path);
            if let Some(file) = file {
                self.element_rule(&file, r, None);
            } else {
                // .css-Datei: Pseudo-Datei für Fehlermeldungen
                let pseudo = pseudo_file(path);
                self.element_rule(&pseudo, r, None);
            }
        }

        // Inhalt; der Platzhalter für die automatische Bibliografie steht schon
        // an der richtigen Stelle im Baum (siehe `bib_platzhalter`).
        let mut blocks = entry.body.blocks.clone();
        self.bib_platzhalter(&mut blocks);
        let ctx = Ctx {
            file: &entry,
            comp: None,
            pre_line: false,
            in_flex: false,
            skip_first_header,
            skip_first_footer,
            in_container: false,
            in_conditional: false,
        };
        let hoisted = self.hoist_open();
        self.blocks(&ctx, &blocks);

        if self.used_bibliography && unit.bibs.is_empty() {
            self.errors.push(
                Diagnostic::error("<Bibliography/> ohne Literaturdatei")
                    .in_file(&entry.path)
                    .hint("füge im Kopf `use: literatur.bib` hinzu (BibTeX oder Hayagriva-YAML)"),
            );
        }
        let mut bib = String::new();
        if self.used_cite && !self.used_bibliography {
            if unit.bibs.is_empty() {
                self.errors.push(
                    Diagnostic::error("Zitate ohne Literaturdatei")
                        .in_file(&entry.path)
                        .hint("füge im Kopf `use: literatur.bib` hinzu (BibTeX oder Hayagriva-YAML)"),
                );
            } else {
                bib = "\n#std.bibliography(__pp_bib, style: __pp_cite_style)\n".to_string();
            }
        }
        // Platzhalter ersetzen; ein Platzhalter in nie gerendertem Code wird
        // entfernt, statt im Typst-Quelltext zu landen.
        let mut ersatz = bib;
        while let Some(pos) = self.out.find(BIB_PLATZHALTER) {
            let ende = pos + BIB_PLATZHALTER.len();
            let text = std::mem::take(&mut ersatz);
            self.out.replace_range(pos..ende, &text);
        }
        if !ersatz.is_empty() {
            self.w(&ersatz);
        }
        self.hoist_close(hoisted);
    }

    /// Platzhalter für die automatische Bibliografie ans Ende des Dokumentinhalts
    /// hängen – und zwar innerhalb der letzten umschließenden Komponente
    /// (`<A4>`, `<Report>`, `<Thesis>` …). Sonst gilt deren `@page` (Format,
    /// Kopf-/Fußzeile) für die Bibliografie nicht mehr und sie landet auf einer
    /// US-Letter-Seite ohne Kopf und Fuß.
    fn bib_platzhalter(&self, blocks: &mut Vec<Block>) {
        if let Some(Block::Item(item)) = blocks.last_mut()
            && let Item::Element(el) = item.as_mut()
            && self.umschliessende_komponente(el)
        {
            self.bib_platzhalter(&mut el.children);
            return;
        }
        blocks.push(Block::Item(Box::new(Item::Raw { code: BIB_PLATZHALTER.to_string(), line: 0 })));
    }

    /// Rendert die Komponente ihren Inhalt an genau dieser Stelle (`<slot/>` oder
    /// `#__body` auf oberster Ebene)? Nur dann darf die Bibliografie hinein.
    fn umschliessende_komponente(&self, el: &Element) -> bool {
        let key = norm_key(&el.name);
        if BUILTIN_ELEMENTS.iter().any(|b| norm_key(b) == key) {
            return false;
        }
        let Some(comp) = self.comps.get(&key) else { return false };
        comp.file.body.blocks.iter().any(|b| match b {
            Block::Item(item) => match item.as_ref() {
                Item::Element(e) => norm_key(&e.name) == "slot",
                Item::Raw { code, .. } => code.contains("__body"),
                _ => false,
            },
            _ => false,
        })
    }

    /// Feste Seitenränder aus `@page`-Regeln übernehmen (für `position: fixed`).
    fn take_page_margins(&mut self, rules: &[(Rule, String)]) {
        for (r, path) in rules {
            if r.selector != Selector::Page(None) {
                continue;
            }
            let vars = match self.file_for(path) {
                Some(file) => self.vars_for(&file),
                // `.css`-Datei: nur Theme-Variablen
                None => self.theme_vars.clone(),
            };
            let resolve = |_: &str| Ok(String::new());
            if let Ok(s) = css::compute_page(&r.decls, path, &vars, &resolve)
                && s.page_margin.is_some()
            {
                self.page_margin = s.page_margin;
            }
        }
    }

    // ── Seiten-Einstellungen auf Dokumentebene ────────────────────

    /// Puffer für `#set std.page(…)` öffnen, das auf diese Ebene gehört.
    /// Liefert die Einfügestelle (Position im Code, Anzahl Marks) für `hoist_close`.
    fn hoist_open(&mut self) -> (usize, usize) {
        self.hoists.push(vec![]);
        (self.out.len(), self.marks.len())
    }

    /// Puffer schließen und den gesammelten Code an der gemerkten Stelle einsetzen.
    fn hoist_close(&mut self, start: (usize, usize)) {
        let Some(items) = self.hoists.pop() else { return };
        if items.is_empty() {
            return;
        }
        let (at, marks_ab) = start;
        let tail = self.out.split_off(at);
        let mut tail_marks = self.marks.split_off(marks_ab);
        for m in &mut tail_marks {
            m.0 -= at;
        }
        let mut code = String::new();
        let mut hoisted = vec![];
        for h in items {
            let base = code.len();
            code.push_str(&h.code);
            for (off, file, line) in h.marks {
                hoisted.push((base + off, file, line));
            }
        }
        self.out.push_str(&code);
        for (off, file, line) in hoisted {
            self.marks.push((at + off, file, line));
        }
        let base = self.out.len();
        for (off, file, line) in tail_marks {
            self.marks.push((base + off, file, line));
        }
        self.out.push_str(&tail);
    }

    /// Code in einen eigenen Puffer schreiben; Marks bleiben relativ zu diesem Puffer.
    fn capture(&mut self, f: impl FnOnce(&mut Self)) -> (String, Vec<(usize, String, usize)>) {
        let out = std::mem::take(&mut self.out);
        let marks = std::mem::take(&mut self.marks);
        f(self);
        let inner = std::mem::replace(&mut self.out, out);
        let inner_marks = std::mem::replace(&mut self.marks, marks);
        (inner, inner_marks)
    }

    /// Bereits erzeugten Code mit seinen Marks an der aktuellen Stelle einsetzen.
    fn splice(&mut self, code: &str, marks: Vec<(usize, String, usize)>) {
        let base = self.out.len();
        self.out.push_str(code);
        for (off, file, line) in marks {
            self.marks.push((base + off, file, line));
        }
    }

    fn file_for(&self, path: &str) -> Option<std::rc::Rc<PrsFile>> {
        if self.unit.entry.path == path {
            return Some(self.unit.entry.clone());
        }
        if let Some(c) = self.unit.components.iter().find(|c| c.file.path == path) {
            return Some(c.file.clone());
        }
        if let Some(i) = self.unit.includes.get(path) {
            return Some(i.clone());
        }
        None
    }

    fn data_bindings(&mut self, entry: &PrsFile, data: Option<&Json>) {
        let mut problems = vec![];
        let obj = match data {
            Some(Json::Object(o)) => Some(o),
            Some(Json::Null) | None => None,
            Some(other) => {
                self.errors.push(Diagnostic::error(format!("Daten müssen ein JSON-Objekt sein, gefunden {}", other.type_name())));
                return;
            }
        };
        let props = &entry.front.props;
        if props.is_empty() {
            if let Some(o) = obj {
                for (k, v) in o.iter() {
                    if typst_ident_ok(k) {
                        self.mark(entry, 1);
                        self.w(&format!("#let {k} = {}\n", front::json_to_typst(v)));
                    } else {
                        // Kein gültiger Bezeichner (`in`, `first-name`, …): stilles Weglassen
                        // sähe wie ein Tippfehler im Code aus – die Daten bleiben über `data` erreichbar.
                        self.warnings.push(
                            Diagnostic::warning(format!("Datenfeld `{k}` ist kein Typst-Name und wird nicht als Variable gesetzt"))
                                .in_file(&entry.path)
                                .hint(format!("nutze `data.at({})` oder benenne das Feld um (erlaubt sind Buchstaben, Ziffern und `_`)", quote(k))),
                        );
                    }
                }
            }
        } else {
            for p in props {
                self.mark(entry, p.line);
                // Schlüssel wie Attributnamen vergleichen: `first_name`, `first-name` und
                // `firstName` treffen dieselbe Prop (`norm_key`).
                let value = obj.and_then(|o| o.iter().find(|(k, _)| norm_key(k) == norm_key(&p.name)).map(|(_, v)| v));
                let code = match value {
                    // `null` erfüllt ein Pflichtfeld nicht – stilles `none` würde den Fehler verdecken.
                    Some(Json::Null) if p.required => {
                        problems.push(format!("`{}`: null ist kein gültiger Wert (erwartet {})", p.name, p.ty.name()));
                        "none".into()
                    }
                    Some(v) => front::value_to_typst(v, &p.ty, &p.name, &mut problems),
                    None => match &p.default {
                        Some(_) => self.prop_default(entry, p.line, p),
                        None if p.required => {
                            let msg = if data.is_none() {
                                format!("Pflichtfeld `{}` fehlt – keine Daten angegeben", p.name)
                            } else {
                                format!("Feld `{}` fehlt in den Daten (erwartet {})", p.name, p.ty.name())
                            };
                            self.errors.push(
                                Diagnostic::error(msg)
                                    .at(&entry.path, p.line)
                                    .hint("Daten mit `--data datei.json` oder im Kopf `data: beispiel.json` angeben, oder einen Standardwert setzen: `name: typ = wert`"),
                            );
                            "none".into()
                        }
                        None => "none".into(),
                    },
                };
                self.w(&format!("#let {} = {code}\n", p.name));
            }
            if let Some(o) = obj {
                for (k, _) in o.iter() {
                    if !props.iter().any(|p| norm_key(&p.name) == norm_key(k)) {
                        let hint = suggest(k, props.iter().map(|p| p.name.as_str()));
                        let mut d = Diagnostic::warning(format!("Datenfeld `{k}` ist in props nicht deklariert und wird ignoriert")).in_file(&entry.path);
                        if let Some(h) = hint {
                            d = d.hint(format!("meintest du `{h}`?"));
                        }
                        self.warnings.push(d);
                    }
                }
            }
        }
        for p in problems {
            self.errors.push(Diagnostic::error(format!("Daten: {p}")).in_file(&entry.path));
        }
        let all = obj.map_or("(:)".to_string(), |o| front::json_to_typst(&Json::Object(o.clone())));
        self.w(&format!("#let data = {all}\n"));
    }

    fn page_rules(&mut self, rules: &[(Rule, String)]) -> (bool, bool) {
        let mut page_args: Vec<(String, String)> = vec![];
        let mut margin: Option<[String; 4]> = None;
        let mut left: Option<[String; 4]> = None;
        let mut right: Option<[String; 4]> = None;
        let mut bg: Option<(String, String)> = None;
        let mut skip_first_header = false;
        let mut skip_first_footer = false;
        for (r, path) in rules {
            let Selector::Page(pseudo) = &r.selector else { continue };
            let file = self.file_for(path).unwrap_or_else(|| std::rc::Rc::new(pseudo_file(path)));
            // `#set std.page` wird erst nach der Schleife geschrieben: die Marke
            // zeigt deshalb auf die zuletzt ausgewertete Regel.
            self.mark(&file, r.line);
            let files = self.files;
            let dir = file.dir.clone();
            let resolve = |u: &str| -> Result<String, String> {
                let p = join(&dir, u);
                match crate::compiler::find_path(files.keys(), &p) {
                    Some(real) => Ok(quote(&format!("/{real}"))),
                    None => Err(format!("Datei `{p}` nicht gefunden")),
                }
            };
            let vars = self.vars_for(&file);
            match css::compute_page(&r.decls, path, &vars, &resolve) {
                Ok(s) => match pseudo.as_deref() {
                    None => {
                        page_args.extend(s.page);
                        if s.page_margin.is_some() {
                            margin = s.page_margin;
                        }
                        if s.page_background_image.is_some() {
                            bg = s.page_background_image;
                        }
                        if s.page_hide_header {
                            page_args.push(("header".into(), "none".into()));
                        }
                        if s.page_hide_footer {
                            page_args.push(("footer".into(), "none".into()));
                        }
                    }
                    Some("left") => left = s.page_margin,
                    Some("right") => right = s.page_margin,
                    Some("first") => {
                        if s.page_hide_header {
                            skip_first_header = true;
                        }
                        if s.page_hide_footer {
                            skip_first_footer = true;
                        }
                        // Ränder und Hintergrund nur für die erste Seite kennt Typst
                        // nicht – das darf nicht still verschwinden.
                        if s.page_margin.is_some() {
                            self.warnings.push(
                                Diagnostic::warning("`@page :first { margin: … }` wird nicht unterstützt – Typst kennt keine eigenen Ränder für die erste Seite")
                                    .at(&file.path, r.line),
                            );
                        }
                        if !s.page.is_empty() || s.page_background_image.is_some() {
                            self.warnings.push(
                                Diagnostic::warning("`@page :first { background: … }`/`size` wird nicht unterstützt – Typst kennt nur einen Seitenhintergrund und ein Format für alle Seiten")
                                    .at(&file.path, r.line),
                            );
                        }
                    }
                    Some(other) => self.err(&file, r.line, format!("`@page :{other}` wird noch nicht unterstützt")),
                },
                Err(mut e) => self.errors.append(&mut e),
            }
        }
        // Partielle `@page :left`/`:right`-Ränder erben die Seiten der Basis-`@page`-Regel
        // (CSS-Kaskade): `@page :left { margin-left: 30mm }` behält die übrigen Ränder.
        let inherit = |side: Option<[String; 4]>| -> Option<[String; 4]> {
            side.map(|s| std::array::from_fn(|i| if s[i] == "auto" { margin.as_ref().map_or("auto".into(), |m| m[i].clone()) } else { s[i].clone() }))
        };
        let left = inherit(left);
        let right = inherit(right);

        if let Some(m) = &margin {
            let dict = page_margin_dict(m, ["top", "right", "bottom", "left"]);
            if dict != "()" {
                page_args.push(("margin".into(), dict));
            }
        }
        if let Some([t, r, b, l]) = right.or(left.clone().map(|[t, r, b, l]| [t, l, b, r])) {
            // `inside` ist der Bundrand: bei `binding: left` liegt der linke Rand einer
            // linken Seite außen (CSS: `@page :left { margin-left }`).
            let dict = page_margin_dict(&[t, b, l, r], ["top", "bottom", "inside", "outside"]);
            page_args.push(("binding".into(), align_kw("left")));
            if dict != "()" {
                page_args.push(("margin".into(), dict));
            }
        }
        if let Some((src, fit)) = bg {
            let fit = if fit == "contain" { "contain" } else { "cover" };
            page_args.push(("background".into(), format!("std.image({src}, width: 100%, height: 100%, fit: {})", quote(fit))));
        }
        if !page_args.is_empty() {
            self.w(&format!("#set std.page({})\n", args(&page_args)));
        }
        (skip_first_header, skip_first_footer)
    }

    /// Element-/Root-Regel als show/set ausgeben. `class_scope`: nur Regeln für diese Klasse.
    fn element_rule(&mut self, file: &PrsFile, rule: &Rule, class_scope: Option<&str>) {
        let elem = match (&rule.selector, class_scope) {
            (Selector::Root, None) => None,
            (Selector::Element(e), None) => Some(e.clone()),
            (Selector::ClassElement(c, e), Some(scope)) if c == scope => Some(e.clone()),
            _ => return,
        };
        let styled = match self.compute(file, &rule.decls) {
            Some(s) => s,
            None => return,
        };
        self.mark(file, rule.line);
        let Some(elem) = elem else {
            // body / :root
            if !styled.text.is_empty() {
                self.w(&format!("#set std.text({})\n", args(&styled.text)));
            }
            if !styled.par.is_empty() {
                self.w(&format!("#set std.par({})\n", args(&styled.par)));
            }
            if let Some(a) = &styled.align {
                self.w(&format!("#set std.align({})\n", align_kw(a)));
            }
            for wr in &styled.wrappers {
                self.w(&format!("#show: it => {}\n", wrap_expr(wr, "it")));
            }
            if styled.pre_line {
                self.err(file, rule.line, "white-space bei body wird nicht unterstützt – nutze es an <cmp>");
            }
            return;
        };
        let selectors: Vec<String> = match elem.as_str() {
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => vec![format!("std.heading.where(level: {})", &elem[1..])],
            "p" => vec!["std.par".into()],
            "strong" | "b" => vec!["std.strong".into()],
            "em" | "i" => vec!["std.emph".into()],
            "a" => vec!["std.link".into()],
            "code" => vec!["std.raw.where(block: false)".into()],
            "pre" => vec!["std.raw.where(block: true)".into()],
            "table" | "th" | "td" => vec!["std.table".into()],
            // `li` stylt die Einträge, nicht die ganze Liste (sonst wirkt `padding` auf
            // jeden Punkt doppelt bzw. auf den Listen-Block statt auf die Zeile).
            "li" => vec!["std.list.item".into(), "std.enum.item".into()],
            "ul" => vec!["std.list".into()],
            "ol" => vec!["std.enum".into()],
            "blockquote" => vec!["std.quote".into()],
            "img" => vec!["std.image".into()],
            "figure" => vec!["std.figure".into()],
            "figcaption" => vec!["std.figure.caption".into()],
            "sup" => vec!["std.super".into()],
            "sub" => vec!["std.sub".into()],
            "hr" => vec!["std.line".into()],
            _ => vec![],
        };
        let is_heading = elem.starts_with('h') && elem.len() == 2 && elem != "hr";
        // Inline-Elemente (`code`, `strong`, `a`, …) stecken mitten im Absatz: in
        // `std.block` gewickelt würden sie den Satz umbrechen – `std.box` bleibt inline.
        let is_inline = matches!(elem.as_str(), "code" | "strong" | "b" | "em" | "i" | "a" | "sup" | "sub" | "img");
        self.warn_element_unsupported(file, &styled, rule.line, &elem);
        for sel in selectors {
            if styled.display == Display::None {
                self.w(&format!("#show {sel}: none\n"));
                continue;
            }
            if !styled.text.is_empty() {
                self.w(&format!("#show {sel}: set std.text({})\n", args(&styled.text)));
            }
            if elem == "table" || elem == "th" || elem == "td" {
                // `th` stylt nur die Kopfzeile, `td` nur den Rumpf. Sonst überschreiben sich
                // die `#set`-Regeln (`td` killt das `fill` von `th`) und `th`-`padding`/`border`
                // träfe alle Zellen. Typst nimmt bei `inset` nur Längen/Dicts (kein `none`),
                // bei `stroke`/`fill` dagegen `none`, bei `align` `auto`.
                let zeilen = |v: &str, leer: &str| match elem.as_str() {
                    "th" => format!("(x, y) => if y == 0 {{ {v} }} else {{ {leer} }}"),
                    "td" => format!("(x, y) => if y > 0 {{ {v} }} else {{ {leer} }}"),
                    _ => v.to_string(),
                };
                let mut t = vec![];
                for (k, v) in &styled.block {
                    match k.as_str() {
                        "stroke" => t.push(("stroke".to_string(), zeilen(v, "none"))),
                        "inset" => t.push(("inset".to_string(), zeilen(v, "(top: 0pt, right: 0pt, bottom: 0pt, left: 0pt)"))),
                        "fill" => t.push(("fill".to_string(), zeilen(v, "none"))),
                        _ => {}
                    }
                }
                if let Some(a) = &styled.align {
                    t.push(("align".into(), zeilen(&align_kw(a), "auto")));
                }
                if !t.is_empty() {
                    self.w(&format!("#set std.table({})\n", args(&t)));
                }
                // `width`, `height` und `margin` brauchen einen Block um die Tabelle –
                // Typsts `table` kennt sie nicht (und `margin` fiel bisher weg).
                let mut tbl = vec![];
                if let Some(w) = &styled.width {
                    tbl.push(("width".to_string(), w.clone()));
                }
                if let Some(h) = &styled.height {
                    tbl.push(("height".to_string(), h.clone()));
                }
                if let Some([top, _, bottom, _]) = &styled.margin {
                    if styled.margin_set[0] {
                        tbl.push(("above".into(), top.clone()));
                    }
                    if styled.margin_set[2] {
                        tbl.push(("below".into(), bottom.clone()));
                    }
                }
                if !tbl.is_empty() {
                    self.w(&format!("#show std.table: it => std.block({}, it)\n", args(&tbl)));
                }
                continue;
            }
            if elem == "p" {
                let mut par = styled.par.clone();
                let mut p_block: Vec<(String, String)> = styled.block.clone();
                if let Some([t, _, b, _]) = &styled.margin {
                    // Beide Seiten gesetzt → Typsts `spacing`; nur eine Seite → `above`/`below`,
                    // damit die Gegenseite ihren Standard behält.
                    if styled.margin_set[0] && styled.margin_set[2] {
                        par.push(("spacing".into(), format!("std.calc.max({t}, {b})")));
                    } else {
                        if styled.margin_set[0] {
                            p_block.push(("above".into(), t.clone()));
                        }
                        if styled.margin_set[2] {
                            p_block.push(("below".into(), b.clone()));
                        }
                    }
                }
                if let Some(w) = &styled.width {
                    p_block.push(("width".into(), w.clone()));
                }
                if let Some(h) = &styled.height {
                    p_block.push(("height".into(), h.clone()));
                }
                if !par.is_empty() {
                    self.w(&format!("#set std.par({})\n", args(&par)));
                }
                if let Some(a) = &styled.align {
                    self.w(&format!("#show std.par: set std.align({})\n", align_kw(a)));
                }
                // Werfer (`text-transform`, `text-decoration`, …) galten bei `p` bisher nicht.
                let mut p_body = "it".to_string();
                for wr in &styled.wrappers {
                    p_body = wrap_expr(wr, &p_body);
                }
                if styled.center_block {
                    // Ohne feste Breite gibt es nichts zu zentrieren – volle Breite.
                    if styled.width.is_none() {
                        p_block.push(("width".into(), "100%".into()));
                    }
                    if !p_block.is_empty() {
                        p_body = format!("std.block({}, {p_body})", args(&p_block));
                    }
                    p_body = format!("std.align(std.center, {p_body})");
                } else if !p_block.is_empty() {
                    p_body = format!("std.block({}, {p_body})", args(&p_block));
                }
                if p_body != "it" || styled.break_before.is_some() || styled.break_after.is_some() {
                    let mut stmts = vec![];
                    if let Some(b) = &styled.break_before {
                        stmts.push(pagebreak(b));
                    }
                    stmts.push(p_body);
                    if let Some(b) = &styled.break_after {
                        stmts.push(pagebreak(b));
                    }
                    self.w(&format!("#show std.par: it => {{ {} }}\n", stmts.join("; ")));
                }
                continue;
            }
            if !styled.par.is_empty() {
                self.w(&format!("#show {sel}: set std.par({})\n", args(&styled.par)));
            }
            if let Some(a) = &styled.align {
                self.w(&format!("#show {sel}: set std.align({})\n", align_kw(a)));
            }
            let mut block_args = styled.block.clone();
            if is_inline {
                // `std.box` kennt kein `breakable`; vertikale Ränder wirken in CSS bei
                // Inline-Elementen ebenfalls nicht.
                block_args.retain(|(k, _)| k != "breakable");
            }
            if let Some(w) = &styled.width {
                block_args.push(("width".into(), w.clone()));
            }
            if let Some(h) = &styled.height {
                block_args.push(("height".into(), h.clone()));
            }
            if let Some([t, _, b, _]) = &styled.margin {
                // Nur gesetzte Seiten wirken – die Gegenseite behält ihren Standard.
                let (above, below) = (styled.margin_set[0], styled.margin_set[2]);
                if is_heading {
                    let mut sides = vec![];
                    if above {
                        sides.push(format!("above: {t}"));
                    }
                    if below {
                        sides.push(format!("below: {b}"));
                    }
                    if !sides.is_empty() {
                        self.w(&format!("#show {sel}: set std.block({})\n", sides.join(", ")));
                    }
                } else if !is_inline {
                    if above {
                        block_args.push(("above".into(), t.clone()));
                    }
                    if below {
                        block_args.push(("below".into(), b.clone()));
                    }
                }
            }
            let mut body = "it".to_string();
            for wr in &styled.wrappers {
                body = wrap_expr(wr, &body);
            }
            if !block_args.is_empty() {
                let f = if is_inline { "std.box" } else { "std.block" };
                body = format!("{f}({}, {body})", args(&block_args));
            }
            if styled.center_block {
                // `margin: 0 auto` gibt es in Typst nicht – der Block wird zentriert.
                body = format!("std.align(std.center, {body})");
            }
            let mut stmts = vec![];
            if let Some(b) = &styled.break_before {
                stmts.push(pagebreak(b));
            }
            stmts.push(body.clone());
            if let Some(b) = &styled.break_after {
                stmts.push(pagebreak(b));
            }
            if body != "it" || stmts.len() > 1 {
                self.w(&format!("#show {sel}: it => {{ {} }}\n", stmts.join("; ")));
            }
        }
    }

    /// Eigenschaften, die ein Element-Selektor (`p`, `h1`, `.klasse p`) nicht abbilden
    /// kann, melden statt sie still zu schlucken.
    fn warn_element_unsupported(&mut self, file: &PrsFile, styled: &Styled, line: usize, elem: &str) {
        if let Some([_, r, _, l]) = &styled.margin {
            // Seitenränder von 0 (z. B. `margin: 7mm 0 3mm 0`) ändern nichts – keine Warnung.
            let null = |v: &str| matches!(v.trim(), "0" | "0pt" | "(0pt)" | "0mm" | "0cm" | "0em" | "0in");
            let mut parts = vec![];
            if styled.margin_set[1] && !null(r) {
                parts.push(format!("margin-right: {r}"));
            }
            if styled.margin_set[3] && !null(l) {
                parts.push(format!("margin-left: {l}"));
            }
            if !parts.is_empty() {
                self.warnings.push(
                    Diagnostic::warning(format!(
                        "{} bei `{elem}` wird nicht unterstützt – nutze eine Klasse (`<cmp class=\"…\">`) oder `padding`",
                        parts.join(", ")
                    ))
                    .at(&file.path, line),
                );
            }
        }
        for (what, gesetzt) in [
            ("position", styled.position.is_some()),
            ("background-image", styled.background_image.is_some()),
            ("max-width/max-height", styled.max_width.is_some() || styled.max_height.is_some()),
            ("flex-wrap", styled.flex_wrap),
        ] {
            if gesetzt {
                self.warnings.push(
                    Diagnostic::warning(format!(
                        "{what} bei `{elem}` wird nicht unterstützt – nutze eine Klasse (`<cmp class=\"…\">`)"
                    ))
                    .at(&file.path, line),
                );
            }
        }
    }

    /// Klassen aus anderen Dateien, die im aktuellen Kontext gelten: `.css`-Dateien
    /// überall, `<style>`-Klassen des Dokuments nur im Dokument und in `<Include>`
    /// (also außerhalb von Komponenten). Die Klassen der eigenen Datei kommen aus
    /// `ctx.file.rules` und sind hier bewusst nicht enthalten – sonst wirken sie doppelt.
    fn scoped_classes(&self, ctx: &Ctx) -> Vec<(String, Vec<css::Decl>, String)> {
        let mut out = self.global_classes.clone();
        if self.doc_class_scope(ctx) {
            out.extend(self.doc_classes.iter().cloned());
        }
        out
    }

    /// Wie `scoped_classes`, für Nachfahren-Regeln (`.klasse element`).
    fn scoped_class_elements(&self, ctx: &Ctx) -> Vec<(String, String, Vec<css::Decl>, String)> {
        let mut out = self.global_class_elements.clone();
        if self.doc_class_scope(ctx) {
            out.extend(self.doc_class_elements.iter().cloned());
        }
        out
    }

    /// Gelten die Dokument-Klassen (`+document.prs`) im aktuellen Kontext?
    fn doc_class_scope(&self, ctx: &Ctx) -> bool {
        ctx.comp.is_none() && ctx.file.path != self.unit.entry.path
    }

    fn vars_for(&self, file: &PrsFile) -> css::Vars {
        let has_local = file.rules.iter().any(|r| r.selector == Selector::Root && r.decls.iter().any(|d| d.prop.starts_with("--")));
        if !has_local {
            return self.theme_vars.clone();
        }
        let mut vars = self.theme_vars.clone();
        for r in &file.rules {
            if r.selector == Selector::Root {
                css::collect_vars(&r.decls, &mut vars);
            }
        }
        vars
    }

    /// Nur die `:root`-Tokens dieser Datei – aufgelöst mit allen geltenden
    /// Variablen, damit `var(--…)` in einem lokalen Token auf globale zeigen darf.
    fn local_theme_vars(&self, file: &PrsFile) -> css::Vars {
        let mut own = css::Vars::new();
        for r in &file.rules {
            if r.selector == Selector::Root {
                css::collect_vars(&r.decls, &mut own);
            }
        }
        if own.is_empty() {
            return own;
        }
        let all = self.vars_for(file);
        own.into_iter().map(|(k, v)| (k, theme_value(&css::resolve_vars(&v, &all).unwrap_or(v)))).collect()
    }

    fn compute(&mut self, file: &PrsFile, decls: &[css::Decl]) -> Option<Styled> {
        let files = self.files;
        let dir = file.dir.clone();
        let vars = self.vars_for(file);
        let resolve = |u: &str| -> Result<String, String> {
            let p = join(&dir, u);
            match crate::compiler::find_path(files.keys(), &p) {
                Some(real) => Ok(quote(&format!("/{real}"))),
                None => Err(format!("Datei `{p}` nicht gefunden")),
            }
        };
        match css::compute(decls, &file.path, &vars, &resolve) {
            Ok(s) => Some(s),
            Err(mut e) => {
                self.errors.append(&mut e);
                None
            }
        }
    }

    // ── Komponenten ───────────────────────────────────────────────

    fn component_def(&mut self, comp: &'a Component) {
        let file = &comp.file;
        self.mark(file, 1);
        let mut params = vec![];
        for p in &file.front.props {
            if !typst_ident_ok(&p.name) {
                self.err(file, p.line, format!("Prop-Name `{}` ist ungültig (nur Buchstaben, Ziffern und _)", p.name));
                continue;
            }
            let mut default = self.prop_default(file, p.line, p);
            // Standardwerte gelten relativ zur Datei der Komponente – auch in Objekten/Listen.
            if let Some(code) = resolve_paths(&p.ty, &default, &file.dir, 0) {
                default = code;
            }
            params.push(format!("{}: {default}", p.name));
        }
        params.push("__slots: (:)".into());
        params.push("__body: none".into());
        self.w(&format!("#let __c_{}({}) = [", comp.name, params.join(", ")));
        self.w("#let slots = __slots;");
        // Komponenten-lokales `:root` gilt auch für `__pp_var`/`__pp_color(…)` im
        // `<typst>`-Block derselben Datei – gleiche Werte wie `var(--…)` im CSS
        // (Scoping siehe docs/DESIGN.md).
        let local = self.local_theme_vars(file);
        if !local.is_empty() {
            let entries: Vec<String> =
                local.iter().map(|(k, v)| format!("{}: {}", quote(k.trim_start_matches("--")), quote(v))).collect();
            self.w(&format!("#let __pp_theme = __pp_theme + ({});", entries.join(", ")));
        }
        // Objekt-Props: fehlende optionale Felder mit Standardwerten auffüllen
        for p in &file.front.props {
            if let Some(code) = self.shape(file, &p.name, &p.ty, &p.name, p.line) {
                self.w(&format!("#let {} = {code};", p.name));
            }
        }
        // Optionen aus dem Komponenten-Kopf (z. B. numbering, lang)
        if let Some(l) = &file.front.lang {
            self.w(&format!("#set std.text(lang: {});", quote(l)));
        }
        if let Some(n) = &file.front.numbering {
            self.w(&format!("#set std.heading(numbering: {});", quote(n)));
        }
        // Scoped Styles inkl. @page (gilt genau innerhalb dieser Komponente und ihres <slot/>)
        let page_rules: Vec<(Rule, String)> = file
            .rules
            .iter()
            .filter(|r| matches!(r.selector, Selector::Page(_)))
            .map(|r| (r.clone(), file.path.clone()))
            .collect();
        let (skip_first_header, skip_first_footer) = if !page_rules.is_empty() {
            self.page_rules(&page_rules)
        } else {
            (false, false)
        };
        for r in &file.rules {
            if !matches!(r.selector, Selector::Page(_)) {
                self.element_rule(file, r, None);
            }
        }
        let ctx = Ctx {
            file,
            comp: Some(comp),
            pre_line: false,
            in_flex: false,
            skip_first_header,
            skip_first_footer,
            in_container: false,
            in_conditional: false,
        };
        // Kopf-/Fußzeilen aus Containern/Bedingungen gehören an den Anfang des
        // Komponenten-Blocks – von dort erreichen sie die Seiten.
        let hoisted = self.hoist_open();
        self.blocks(&ctx, &file.body.blocks);
        self.hoist_close(hoisted);
        self.w("]\n");
    }

    /// Typst-Code, der einen Wert gemäß Schema normalisiert – verschachtelte Objekte
    /// und Objektlisten rekursiv, damit auch `user.addr.city` seine Standardwerte bekommt.
    fn shape(&mut self, file: &PrsFile, value: &str, ty: &Ty, name: &str, line: usize) -> Option<String> {
        let mut problems = vec![];
        let code = self.shape_code(&mut problems, value, ty, name, 0);
        for msg in problems {
            self.err(file, line, msg);
        }
        code
    }

    /// Wie [`Gen::shape`], meldet Feld-Standardwerte aber in `problems` (die Felder
    /// verschachtelter Objekte kennen keine eigene Zeile).
    fn shape_code(
        &mut self,
        problems: &mut Vec<String>,
        value: &str,
        ty: &Ty,
        name: &str,
        depth: usize,
    ) -> Option<String> {
        match ty {
            Ty::List(inner) => match inner.as_ref() {
                Ty::Object(fields) if !fields.is_empty() => {
                    let item = self.shape_code(problems, &format!("__x{depth}"), inner, name, depth + 1)?;
                    Some(format!("if {value} == none {{ none }} else {{ __pp_iter({value}).map(__x{depth} => {item}) }}"))
                }
                _ => None,
            },
            Ty::Object(fields) if !fields.is_empty() => {
                let mut defaults: Vec<String> = vec![];
                let mut required: Vec<String> = vec![];
                let mut updates: Vec<String> = vec![];
                for f in fields {
                    if f.required {
                        required.push(quote(&f.name));
                    }
                    let sub = format!("{name}.{}", f.name);
                    let nested = match &f.ty {
                        Ty::Object(inner) => !inner.is_empty(),
                        Ty::List(inner) => matches!(inner.as_ref(), Ty::Object(o) if !o.is_empty()),
                        _ => false,
                    };
                    if nested {
                        // Standardwert des Feldes normalisieren, sonst die Standardwerte der
                        // verschachtelten Struktur – ein fehlendes Objekt bleibt so vollständig.
                        let fallback = match &f.default {
                            Some(d) => front::default_to_typst(d, &f.ty, &sub, problems),
                            None => match &f.ty {
                                Ty::Object(inner) => front::object_defaults(inner, &sub, problems),
                                _ => "none".to_string(),
                            },
                        };
                        defaults.push(format!("{}: {fallback}", quote(&f.name)));
                        let value = format!("__o{depth}.at({}, default: none)", quote(&f.name));
                        let code = self.shape_code(problems, &value, &f.ty, &sub, depth + 1).unwrap_or(value);
                        updates.push(format!("{}: {code}", quote(&f.name)));
                    } else if !f.required {
                        let d = match &f.default {
                            Some(d) => front::default_to_typst(d, &f.ty, &sub, problems),
                            None => "none".to_string(),
                        };
                        defaults.push(format!("{}: {d}", quote(&f.name)));
                    }
                }
                let req = if required.is_empty() { String::new() } else { format!("{},", required.join(", ")) };
                // Leere Standardwerte sind `(:)` (Dict), nicht `()` (leeres Array) –
                // `__pp_obj` muss `defaults + werte` rechnen können.
                let d = if defaults.is_empty() { "(:)".to_string() } else { format!("({})", defaults.join(", ")) };
                let obj = format!("__pp_obj({value}, {d}, ({req}), {})", quote(name));
                Some(if updates.is_empty() {
                    obj
                } else {
                    format!(
                        "{{ let __o{depth} = {obj}; if __o{depth} == none {{ none }} else {{ __o{depth} + ({}) }} }}",
                        updates.join(", ")
                    )
                })
            }
            _ => None,
        }
    }

    fn component_call(&mut self, ctx: &Ctx, el: &Element, comp: &Component) {
        let props = &comp.file.front.props;
        let mut call_args: Vec<(String, String, String)> = vec![];
        for a in &el.attrs {
            let akey = norm_key(&a.name);
            if matches!(akey.as_str(), "class" | "style" | "slot") {
                continue;
            }
            // `first-name` und `first_name` treffen dieselbe Prop – stilles Überschreiben vermeiden.
            if let Some((_, prev, _)) = call_args.iter().find(|(k, ..)| *k == akey) {
                self.err(
                    ctx.file,
                    a.line,
                    format!("<{}> hat das Attribut `{}` doppelt (schon als `{prev}` gesetzt)", el.name, a.name),
                );
            }
            let Some(p) = props.iter().find(|p| norm_key(&p.name) == akey) else {
                let hint = suggest(&a.name, props.iter().map(|p| p.name.as_str()));
                let known = props.iter().map(|p| p.name.as_str()).collect::<Vec<_>>().join(", ");
                let mut d = Diagnostic::error(format!("<{}> hat kein Attribut `{}`", el.name, a.name)).at(&ctx.file.path, a.line);
                d = match hint {
                    Some(h) => d.hint(format!("meintest du `{h}`?")),
                    None if known.is_empty() => d.hint(format!("<{}> erwartet keine Attribute", el.name)),
                    None => d.hint(format!("erlaubt: {known}")),
                };
                self.errors.push(d);
                continue;
            };
            let v = self.attr_value(ctx, el, a, p);
            let entry = (akey, a.name.clone(), format!("{}: {v}", p.name));
            match call_args.iter_mut().find(|(k, ..)| *k == entry.0) {
                // Späteres Attribut gewinnt (der Fehler oben sagt es bereits).
                Some(e) => *e = entry,
                None => call_args.push(entry),
            }
        }
        for p in props {
            if p.required && el.attr(&p.name).is_none() {
                self.err(
                    ctx.file,
                    el.line,
                    format!("<{}> braucht das Attribut `{}` ({}), deklariert in {}", el.name, p.name, p.ty.name(), comp.file.path),
                );
            }
        }
        // Slots (Schlüssel normalisiert, damit slot="Inside-Left" und slot="inside-left" gleich sind)
        let mut named: Vec<(String, &Block)> = vec![];
        let mut rest: Vec<Block> = vec![];
        // `slot="…"`, das kein direktes Kind ist (`{#if}`, `{#each}`, Absatz, Element
        // drumherum): Es landet im `__body` und ist dort wirkungslos.
        let mut verlegt: Vec<(usize, String, String)> = vec![];
        for child in &el.children {
            if let Block::Item(item) = child
                && let Item::Element(ch) = item.as_ref()
                && let Some(slot) = ch.attr_str("slot")
            {
                let key = norm_key(slot);
                if let Some(e) = named.iter_mut().find(|(k, _)| *k == key) {
                    // Zwei Elemente mit demselben Slot: der letzte gewinnt, der Fehler bleibt sichtbar.
                    self.err(ctx.file, ch.line, format!("Slot `{slot}` ist in <{}> doppelt vergeben", el.name));
                    e.1 = child;
                } else {
                    named.push((key, child));
                }
                // Auch innerhalb eines Slot-Inhalts darf kein weiteres `slot=` stecken.
                nested_slots(&ch.children, &mut verlegt);
                continue;
            }
            nested_slots(std::slice::from_ref(child), &mut verlegt);
            rest.push(child.clone());
        }
        for (line, name, slot) in verlegt {
            self.warnings.push(
                Diagnostic::warning(format!("`slot=\"{slot}\"` an <{name}> wird nicht als Slot von <{}> erkannt", el.name))
                    .at(&ctx.file.path, line)
                    .hint("ein benannter Slot muss ein direktes Kind der Komponente sein – ohne `{#if}`/`{#each}`/Element drumherum")
                    .hint("der Inhalt landet sonst im normalen Inhalt (`__body`)"),
            );
        }
        if matches!(norm_key(&el.name).as_str(), "bibliography" | "literaturverzeichnis") {
            self.used_bibliography = true;
        }
        self.w(&format!("__c_{}(", comp.name));
        for (_, _, code) in &call_args {
            self.w(code);
            self.w(", ");
        }
        if !named.is_empty() {
            self.w("__slots: (");
            for (name, block) in named {
                self.w(&format!("{}: [", quote(&name)));
                if let Block::Item(item) = block
                    && let Item::Element(ch) = item.as_ref()
                {
                    // Slot-Element ohne das slot-Attribut ausgeben
                    let mut ch = ch.clone();
                    ch.attrs.retain(|a| norm_key(&a.name) != "slot");
                    if ch.name.eq_ignore_ascii_case("cmp") && ch.attrs.is_empty() {
                        self.children(ctx, &ch.children, true);
                    } else {
                        self.element_markup(ctx, &ch);
                    }
                }
                self.w("], ");
            }
            self.w("), ");
        }
        if !rest.is_empty() {
            self.w("__body: [");
            self.children(ctx, &rest, el.block);
            self.w("]");
        }
        self.w(")");
    }

    fn attr_value(&mut self, ctx: &Ctx, el: &Element, a: &crate::ast::Attr, p: &Prop) -> String {
        let file = ctx.file;
        match &a.value {
            AttrValue::Flag => {
                if matches!(p.ty, Ty::Bool | Ty::Any) {
                    "true".into()
                } else {
                    self.err(file, a.line, format!("`{}` braucht einen Wert ({})", a.name, p.ty.name()));
                    "none".into()
                }
            }
            AttrValue::Expr(e) => {
                let t = self.expr(file, a.line, e);
                // Dynamische Werte typspezifisch konvertieren, damit `color={hex}`,
                // `date={iso}` und `width={len}` auch mit Text-Daten funktionieren.
                match &p.ty {
                    Ty::Color => format!("__pp_color_val(({t}))"),
                    Ty::Length => format!("__pp_len_val(({t}))"),
                    Ty::Date => format!("__pp_date(({t}))"),
                    ty => match resolve_paths(ty, &format!("({t})"), &file.dir, 0) {
                        // Pfade in Objekten/Listen gelten ebenfalls relativ zur aufrufenden Datei.
                        Some(code) => code,
                        None => format!("({t})"),
                    },
                }
            }
            AttrValue::Str(s) => {
                let bad = |g: &mut Self, what: &str| {
                    g.err(file, a.line, format!("<{}>: `{}` erwartet {what}, gefunden \"{s}\"", el.name, a.name));
                    "none".to_string()
                };
                match &p.ty {
                    Ty::String | Ty::Any => quote(s),
                    // Eine Liste oder ein Objekt ist als Text nicht darstellbar – als String
                    // durchgereicht würde `__pp_iter`/`__pp_obj` erst zur Laufzeit scheitern.
                    Ty::List(_) => bad(self, "eine Liste als Ausdruck, z. B. items={[\"a\", \"b\"]}"),
                    Ty::Object(_) => bad(self, "ein Objekt als Ausdruck, z. B. kunde={name: \"…\"}"),
                    Ty::Content => format!("[{}]", escape(s, true)),
                    Ty::Path => self.resolve_path(file, a.line, s),
                    Ty::Number => match s.trim().replace(',', ".").parse::<f64>() {
                        Ok(n) if n.is_finite() => format!("{n:?}"),
                        // `NaN`/`inf` parsen erfolgreich, sind in Typst aber kein Zahlenliteral.
                        Ok(_) => bad(self, "eine endliche Zahl"),
                        Err(_) => bad(self, "eine Zahl"),
                    },
                    Ty::Int => match s.trim().parse::<i64>() {
                        Ok(n) => n.to_string(),
                        Err(_) => bad(self, "eine ganze Zahl"),
                    },
                    Ty::Bool => match s.trim().to_lowercase().as_str() {
                        "true" | "ja" | "wahr" => "true".into(),
                        "false" | "nein" | "falsch" => "false".into(),
                        _ => bad(self, "true oder false"),
                    },
                    Ty::Length => css::length(s).unwrap_or_else(|_| bad(self, "eine Länge wie 3cm")),
                    Ty::Color => front::color_to_typst(s).unwrap_or_else(|_| bad(self, "eine Farbe wie #e63946")),
                    Ty::Date => match crate::value::parse_date(s) {
                        Some((y, m, d)) => format!("std.datetime(year: {y}, month: {m}, day: {d})"),
                        None => bad(self, "ein Datum JJJJ-MM-TT"),
                    },
                }
            }
        }
    }

    // ── Blöcke ────────────────────────────────────────────────────

    fn blocks(&mut self, ctx: &Ctx, blocks: &[Block]) {
        for b in blocks {
            self.block(ctx, b);
            self.w("\n\n");
        }
    }

    /// Inhalt eines Elements: inline (ein Absatz → nur Inlines) oder als Blöcke.
    fn children(&mut self, ctx: &Ctx, children: &[Block], block: bool) {
        if !block && let [Block::Paragraph { body, .. }] = children {
            self.inlines(ctx, body, true);
            return;
        }
        if let [Block::Paragraph { body, .. }] = children
            && !block
        {
            self.inlines(ctx, body, true);
            return;
        }
        for (i, b) in children.iter().enumerate() {
            if i > 0 {
                self.w("\n\n");
            }
            self.block(ctx, b);
        }
    }

    fn block(&mut self, ctx: &Ctx, b: &Block) {
        self.block_styled(ctx, b, None)
    }

    /// Wie [`Self::block`], aber mit bereits ausgewertetem Element-Stil (Grid/Flex-Zellen
    /// haben ihn schon für `display: none`/colspan bestimmt).
    fn block_styled(&mut self, ctx: &Ctx, b: &Block, styled: Option<&Styled>) {
        match b {
            Block::Heading { level, body, label, line } => {
                self.mark(ctx.file, *line);
                self.w(&format!("#std.heading(level: {level})["));
                self.inlines(ctx, body, true);
                self.w("]");
                if let Some(l) = label {
                    if label_ok(l) {
                        self.w(&format!(" <{l}>"));
                    } else {
                        self.err(ctx.file, *line, format!("ungültiges Label `{l}`"));
                    }
                }
            }
            Block::Paragraph { body, line } => {
                self.mark(ctx.file, *line);
                self.inlines(ctx, body, true);
            }
            Block::List { ordered, start, items, line } => {
                self.mark(ctx.file, *line);
                if *ordered {
                    self.w(&format!("#std.enum(start: {start}, tight: true"));
                } else {
                    self.w("#std.list(tight: true");
                }
                for item in items {
                    self.w(", [");
                    self.children(ctx, item, false);
                    self.w("]");
                }
                self.w(");");
            }
            Block::Quote { body, line } => {
                self.mark(ctx.file, *line);
                self.w("#std.quote(block: true)[");
                self.children(ctx, body, true);
                self.w("];");
            }
            Block::Code { lang, text, line } => {
                self.mark(ctx.file, *line);
                let lang = lang.as_ref().map(|l| format!(", lang: {}", quote(l))).unwrap_or_default();
                self.w(&format!("#std.raw(block: true{lang}, {});", quote(text)));
            }
            Block::Math { tex, label, line } => {
                self.mark(ctx.file, *line);
                self.w(&format!("$ {tex} $"));
                if let Some(l) = label
                    && label_ok(l)
                {
                    self.w(&format!(" <{l}>"));
                }
            }
            Block::Table { aligns, header, rows, line } => {
                self.mark(ctx.file, *line);
                let cols = header.len().max(rows.iter().map(Vec::len).max().unwrap_or(0)).max(1);
                // Nur Spalten mit ausdrücklicher Angabe (`:--`, `--:`, `:-:`) bekommen eine
                // Ausrichtung. Ohne Angabe gilt CSS (`td { text-align: … }`) – ein festes
                // `left` würde die CSS-Vorgabe aushebeln.
                let al: Vec<Option<&str>> = (0..cols)
                    .map(|i| match aligns.get(i) {
                        Some(Align::Center) => Some("std.center"),
                        Some(Align::Right) => Some("std.right"),
                        Some(Align::Left) => Some("std.left"),
                        _ => None,
                    })
                    .collect();
                self.w(&format!("#std.table(columns: {cols}, std.table.header("));
                // Kopfzeile auf die Spaltenzahl auffüllen – sonst fehlt der letzten
                // Spalte die Überschrift und die Zellen verrutschen.
                for i in 0..cols {
                    if i > 0 {
                        self.w(", ");
                    }
                    self.cell_align(al[i]);
                    self.w("[#std.strong[");
                    if let Some(c) = header.get(i) {
                        self.inlines(ctx, c, true);
                    }
                    self.w("]]");
                }
                self.w(")");
                for row in rows {
                    for i in 0..cols {
                        self.w(", ");
                        self.cell_align(al[i]);
                        self.w("[");
                        if let Some(c) = row.get(i) {
                            self.inlines(ctx, c, true);
                        }
                        self.w("]");
                    }
                }
                self.w(");");
            }
            Block::Rule { line } => {
                self.mark(ctx.file, *line);
                self.w("#std.line(length: 100%);");
            }
            Block::Item(item) => self.item_styled(ctx, item, true, styled),
        }
    }

    /// Ausrichtung einer Tabellenzelle aus der Markdown-Trennzeile. Ohne ausdrückliche
    /// Angabe bleibt die Zelle unangetastet, damit CSS (`td { text-align: … }`) greift.
    fn cell_align(&mut self, align: Option<&str>) {
        if let Some(a) = align {
            self.w(&format!("std.table.cell(align: {a})"));
        }
    }

    fn inlines(&mut self, ctx: &Ctx, inlines: &[Inline], at_start: bool) {
        let mut start = at_start;
        for i in inlines {
            self.inline(ctx, i, start);
            start = matches!(i, Inline::LineBreak) || (matches!(i, Inline::SoftBreak) && ctx.pre_line);
        }
    }

    fn inline(&mut self, ctx: &Ctx, i: &Inline, at_start: bool) {
        match i {
            Inline::Text(t) => {
                let e = escape(t, at_start);
                self.w(&e);
            }
            Inline::Strong(b) => {
                self.w("#std.strong[");
                self.inlines(ctx, b, true);
                self.w("];");
            }
            Inline::Emph(b) => {
                self.w("#std.emph[");
                self.inlines(ctx, b, true);
                self.w("];");
            }
            Inline::Strike(b) => {
                self.w("#std.strike[");
                self.inlines(ctx, b, true);
                self.w("];");
            }
            Inline::Code(c) => self.w(&format!("#std.raw({});", quote(c))),
            Inline::Math(m) => self.w(&format!("${m}$")),
            Inline::Link { url, body } => {
                self.w(&format!("#std.link({})[", quote(url)));
                self.inlines(ctx, body, true);
                self.w("];");
            }
            Inline::Image { src, alt, width, line } => {
                let path = self.resolve_path(ctx.file, *line, src);
                let mut a = format!("{path}, alt: {}", quote(alt));
                if let Some(w) = width {
                    match css::length(w) {
                        Ok(l) => a.push_str(&format!(", width: {l}")),
                        Err(e) => self.err(ctx.file, *line, e),
                    }
                }
                self.w(&format!("#std.box(std.image({a}));"));
            }
            Inline::Cite(cites) => {
                self.used_cite = true;
                for (key, supp) in cites {
                    match supp {
                        Some(s) => self.w(&format!("#std.cite(std.label({}), supplement: [{}]);", quote(key), escape(s, true))),
                        None => self.w(&format!("#std.cite(std.label({}));", quote(key))),
                    }
                }
            }
            Inline::Ref(label) => self.w(&format!("#std.ref(std.label({}));", quote(label))),
            Inline::Footnote(body) => {
                self.w("#std.footnote[");
                self.inlines(ctx, body, true);
                self.w("];");
            }
            Inline::FootnoteRef { id, line } => {
                let Some((file, body)) = self.footnote_body(ctx, id) else {
                    self.err(ctx.file, *line, format!("Fußnote [^{id}] hat keine Definition `[^{id}]: …`"));
                    return;
                };
                // Zyklusschutz: `[^1]: siehe [^1]` würde sonst endlos expandieren.
                let key = (file.path.clone(), id.clone());
                if let Some(start) = self.fn_stack.iter().position(|k| *k == key) {
                    let mut kette: Vec<String> = self.fn_stack[start..].iter().map(|(_, i)| format!("[^{i}]")).collect();
                    kette.push(format!("[^{id}]"));
                    self.err(ctx.file, *line, format!("Fußnoten verweisen im Kreis: {}", kette.join(" → ")));
                    return;
                }
                let fctx = Ctx {
                    file: &file,
                    comp: ctx.comp,
                    pre_line: false,
                    in_flex: ctx.in_flex,
                    skip_first_header: ctx.skip_first_header,
                    skip_first_footer: ctx.skip_first_footer,
                    in_container: true,
                    in_conditional: ctx.in_conditional,
                };
                self.fn_stack.push(key);
                self.w("#std.footnote[");
                self.inlines(&fctx, &body, true);
                self.w("];");
                self.fn_stack.pop();
            }
            Inline::LineBreak => self.w("#std.linebreak();"),
            Inline::SoftBreak => {
                if ctx.pre_line {
                    self.w("#std.linebreak();");
                } else {
                    self.w(" ");
                }
            }
            Inline::Item(item) => self.item(ctx, item, false),
        }
    }

    fn item(&mut self, ctx: &Ctx, item: &Item, block: bool) {
        self.item_styled(ctx, item, block, None)
    }

    fn item_styled(&mut self, ctx: &Ctx, item: &Item, block: bool, styled: Option<&Styled>) {
        match item {
            Item::Element(el) => {
                self.mark(ctx.file, el.line);
                self.element_markup_styled(ctx, el, styled);
            }
            Item::Expr { expr, line } => {
                self.mark(ctx.file, *line);
                let e = self.expr(ctx.file, *line, expr);
                self.w(&format!("#({e});"));
            }
            Item::Let { name, expr, line } => {
                self.mark(ctx.file, *line);
                if !typst_ident_ok(name) {
                    self.err(ctx.file, *line, format!("ungültiger Name `{name}`"));
                    return;
                }
                let e = self.expr(ctx.file, *line, expr);
                self.w(&format!("#let {name} = ({e});"));
            }
            Item::Svg { source, attrs, line } => {
                self.mark(ctx.file, *line);
                self.svg_styled(ctx, source, attrs, *line, block, styled);
            }
            Item::Raw { code, line } => {
                self.mark(ctx.file, *line);
                self.w(code);
                if block {
                    self.w("\n");
                }
            }
            Item::If { branches, otherwise, line } => {
                self.mark(ctx.file, *line);
                // Im Block greifen Seiten-Einstellungen nicht (Kopf-/Fußzeilen werden gehoistet).
                let inner = ctx.conditional();
                for (i, (cond, body)) in branches.iter().enumerate() {
                    let c = self.expr(ctx.file, *line, cond);
                    if i == 0 {
                        self.w(&format!("#if __pp_truthy({c}) ["));
                    } else {
                        self.w(&format!(" else if __pp_truthy({c}) ["));
                    }
                    self.children(&inner, body, block);
                    self.w("]");
                }
                if let Some(o) = otherwise {
                    self.w(" else [");
                    self.children(&inner, o, block);
                    self.w("]");
                }
                self.w(";");
            }
            Item::Each { list, item: var, index, body, line } => {
                self.mark(ctx.file, *line);
                let l = self.expr(ctx.file, *line, list);
                if !typst_ident_ok(var) || index.as_ref().is_some_and(|i| !typst_ident_ok(i)) {
                    self.err(ctx.file, *line, "ungültiger Variablenname in {#each}");
                    return;
                }
                match index {
                    Some(i) => self.w(&format!("#for ({i}, {var}) in __pp_iter({l}).enumerate() [")),
                    None => self.w(&format!("#for {var} in __pp_iter({l}) [")),
                }
                self.children(&ctx.conditional(), body, block);
                self.w("];");
            }
        }
    }

    /// Element als Markup (`#…;`) ausgeben.
    fn element_markup(&mut self, ctx: &Ctx, el: &Element) {
        self.element_markup_styled(ctx, el, None)
    }

    /// Stil eines Elements: schon ausgewertet (aus einer Grid/Flex-Zelle) oder jetzt.
    fn style_of(&mut self, ctx: &Ctx, el: &Element, pre: Option<&Styled>) -> Option<Styled> {
        match pre {
            Some(s) => Some(s.clone()),
            None => self.element_style(ctx, el),
        }
    }

    fn element_markup_styled(&mut self, ctx: &Ctx, el: &Element, pre: Option<&Styled>) {
        let lower = el.name.to_ascii_lowercase();
        match lower.as_str() {
            "cmp" => {
                // `class={ausdruck}`: die Klassen stehen erst zur Laufzeit fest.
                let dyn_class = self.dyn_class_attr(ctx, el);
                let styled = match &dyn_class {
                    // Bei dynamischen Klassen ist nur das `style`-Attribut statisch bekannt.
                    Some(_) => match self.inline_style(ctx, el) {
                        Some(s) => s,
                        None => return,
                    },
                    None => match self.style_of(ctx, el, pre) {
                        Some(s) => s,
                        None => return,
                    },
                };
                if dyn_class.is_none() && styled.display == Display::None {
                    return;
                }
                self.w("#");
                self.boxed(ctx, el, &styled, dyn_class.as_ref(), &|g: &mut Gen, ctx: &Ctx, inner_block: bool| {
                    g.children(ctx, &el.children, inner_block)
                });
                self.w(";");
            }
            "slot" => self.slot(ctx, el),
            "br" => self.w("#std.linebreak();"),
            "hr" => self.w("#std.line(length: 100%);"),
            "include" => self.include(ctx, el),
            "header" | "footer" => {
                let key = if lower == "header" { "header" } else { "footer" };
                let Some(styled) = self.style_of(ctx, el, pre) else { return };
                let skip_first = self.skip_first(ctx, el, &lower);
                // Inhalt in einen eigenen Puffer: er landet ggf. auf Dokumentebene.
                let (content, marks) = self.capture(|g| {
                    g.boxed(ctx, el, &styled, None, &|g: &mut Gen, ctx: &Ctx, inner_block: bool| {
                        g.children(ctx, &el.children, inner_block)
                    });
                });
                let value = match skip_first {
                    SkipFirst::Nein => content,
                    SkipFirst::Ja => format!("context if std.counter(std.page).get().first() > 1 {content}"),
                    // Ausdruck: entscheidet erst zur Laufzeit, ob die erste Seite ausbleibt.
                    SkipFirst::Dynamisch(e) => {
                        format!("context if not __pp_truthy({e}) or std.counter(std.page).get().first() > 1 {content}")
                    }
                };
                // `;`/Zeilenumbruch: ohne Abschluss meldet Typst „expected semicolon or line break“.
                let line = format!("#set std.page({key}: {value});\n");
                if ctx.in_container && !self.hoists.is_empty() {
                    // In einem Container/einer Bedingung würde `#set std.page(…)` die Seite
                    // nie erreichen – deshalb nach oben hoisten.
                    if ctx.in_conditional {
                        self.warnings.push(
                            Diagnostic::warning(
                                "Kopf-/Fußzeile aus `{#if}`/`{#each}` gilt für das ganze Dokument – Bedingung und Schleifenvariablen werden nicht ausgewertet",
                            )
                            .at(&ctx.file.path, el.line),
                        );
                    }
                    if let Some(buf) = self.hoists.last_mut() {
                        buf.push(Hoisted { code: line, marks });
                    }
                    return;
                }
                let base = self.out.len();
                self.out.push_str(&line);
                for (off, file, l) in marks {
                    self.marks.push((base + off, file, l));
                }
            }
            _ => {
                let key = norm_key(&el.name);
                let Some(comp) = self.comps.get(&key).copied() else {
                    self.unknown_element(ctx, el);
                    return;
                };
                // `class={ausdruck}` gilt auch für eigene Komponenten (Klassen zur Laufzeit).
                let dyn_class = self.dyn_class_attr(ctx, el);
                let styled = if dyn_class.is_some() {
                    // Bei dynamischen Klassen ist nur das `style`-Attribut statisch bekannt.
                    match self.inline_style(ctx, el) {
                        Some(s) => Some(s),
                        None => return,
                    }
                } else if pre.is_some() {
                    pre.map(|s| s.clone())
                } else if el.attr("class").is_some() || el.attr("style").is_some() {
                    match self.element_style(ctx, el) {
                        Some(s) => Some(s),
                        None => return,
                    }
                } else {
                    None
                };
                match styled {
                    // `display: none` gilt genauso für eigene Komponenten wie für <cmp>.
                    Some(s) if s.display == Display::None && dyn_class.is_none() => {}
                    Some(styled) => {
                        self.w("#");
                        self.boxed(ctx, el, &styled, dyn_class.as_ref(), &|g: &mut Gen, ctx: &Ctx, _| {
                            g.w("#");
                            g.component_call(ctx, el, comp);
                            g.w(";");
                        });
                        self.w(";");
                    }
                    None => {
                        self.w("#");
                        self.component_call(ctx, el, comp);
                        self.w(";");
                    }
                }
            }
        }
    }

    /// `<svg>` inline oder aus Datei; `currentColor` folgt der Textfarbe.
    fn svg_styled(&mut self, ctx: &Ctx, source: &str, attrs: &[crate::ast::Attr], line: usize, block: bool, pre: Option<&Styled>) {
        let el = Element { name: "svg".into(), attrs: attrs.to_vec(), children: vec![], self_closing: true, block, line };
        // src={ausdruck}: Datei erst zur Laufzeit lesen
        let dynamic_src = match el.attr("src").map(|a| &a.value) {
            Some(AttrValue::Expr(e)) => Some(self.expr(ctx.file, line, e)),
            _ => None,
        };
        let mut svg = if dynamic_src.is_some() {
            String::new()
        } else if source.is_empty() {
            let Some(src) = el.attr_str("src") else {
                self.err(ctx.file, line, "<svg/> braucht Inhalt oder src=\"datei.svg\"");
                return;
            };
            let path = join(&ctx.file.dir, src);
            let gefunden = crate::compiler::find_path(self.files.keys(), &path).and_then(|real| self.files.get(real));
            match gefunden.map(|b| String::from_utf8_lossy(b).to_string()) {
                Some(s) => s,
                None => {
                    self.resolve_path(ctx.file, line, src);
                    return;
                }
            }
        } else {
            source.to_string()
        };
        let source_code = if dynamic_src.is_some() {
            // `__pp_svg_src` wird unten gesetzt – inklusive Null-Prüfung.
            format!("std.read(__pp_resolve({}, __pp_svg_src))", quote(&ctx.file.dir))
        } else {
            // XML-Deklaration entfernen, Wurzel-Tag auf `<svg` normalisieren (`<SVG>` ist
            // im XML nicht dasselbe) und Attribute entfernen, die papyros übernimmt.
            if let Some(start) = find_ci(&svg, "<svg") {
                svg = svg[start..].to_string();
                svg.replace_range(..4, "<svg");
                svg = strip_root_attrs(&svg, &["width", "height", "class", "style", "src"]);
                if !svg.contains("xmlns=") {
                    svg.insert_str(4, " xmlns=\"http://www.w3.org/2000/svg\"");
                }
            }
            quote(&svg)
        };
        let size = |name: &str, g: &mut Self| -> Option<String> {
            // Dynamische Größen sind Zahlen oder Text (`{20}`, `{"5mm"}`) → über
            // `__pp_len_val` in eine Typst-Länge übersetzen.
            if let Some(AttrValue::Expr(e)) = el.attr(name).map(|a| &a.value) {
                return Some(format!("__pp_len_val(({}))", g.expr(ctx.file, line, e)));
            }
            let v = el.attr_str(name)?;
            let v = if v.chars().all(|c| c.is_ascii_digit() || c == '.') { format!("{v}px") } else { v.to_string() };
            match css::length(&v) {
                Ok(l) => Some(l),
                Err(e) => {
                    g.err(ctx.file, line, format!("<svg {name}>: {e}"));
                    None
                }
            }
        };
        let w = size("width", self);
        let h = size("height", self);
        let mut img_args = vec![];
        if let Some(w) = &w {
            img_args.push(format!("width: {w}"));
        }
        if let Some(h) = &h {
            img_args.push(format!("height: {h}"));
        }
        if w.is_none() && h.is_none() {
            img_args.push("height: 1em".into());
        }
        let image = format!(
            "std.image(std.bytes({}.replace(\"currentColor\", __pp_fill()).replace(\"currentcolor\", __pp_fill())), format: \"svg\", {})",
            source_code,
            img_args.join(", ")
        );
        // `baseline: 12%` hängt ein Bild an die Textgrundlinie – ein Block-SVG steht
        // allein und bräuchte das nicht.
        let mut img = if block { format!("context {image}") } else { format!("context std.box(baseline: 12%, {image})") };
        if let Some(e) = &dynamic_src {
            // `src={ausdruck}` kann `none` liefern: dann entfällt das Bild, statt dass
            // `std.read(none)` die Kompilierung abbricht.
            img = format!("context {{ let __pp_svg_src = ({e}); if __pp_svg_src == none {{ none }} else {{ {img} }} }}");
        }
        // Klassen/Style wie bei <cmp> (Farbe, Abstände, Position …); Größe steuern width/height
        let mut styled_el = el.clone();
        styled_el.attrs.retain(|a| !matches!(a.name.as_str(), "width" | "height" | "src" | "viewBox" | "xmlns" | "fill" | "stroke"));
        let has_style = styled_el.attr("class").is_some() || styled_el.attr("style").is_some();
        if !has_style {
            self.w(&format!("#{img};"));
            return;
        }
        // `class={ausdruck}`: Klassen wie bei <cmp> zur Laufzeit mischen
        let dyn_class = self.dyn_class_attr(ctx, &styled_el);
        let mut styled = match &dyn_class {
            Some(_) => match self.inline_style(ctx, &styled_el) {
                Some(s) => s,
                None => return,
            },
            None => match self.style_of(ctx, &styled_el, pre) {
                Some(s) => s,
                None => return,
            },
        };
        // `display: none` gilt auch für <svg>.
        if styled.display == Display::None && dyn_class.is_none() {
            return;
        }
        if styled.display == Display::Default && !block {
            styled.display = Display::Inline;
        }
        self.w("#");
        self.boxed(ctx, &styled_el, &styled, dyn_class.as_ref(), &|g: &mut Gen, _ctx: &Ctx, _| g.w(&format!("#{img};")));
        self.w(";");
    }

    fn unknown_element(&mut self, ctx: &Ctx, el: &Element) {
        let mut names: Vec<&str> = self.comps.values().map(|c| c.name.as_str()).collect();
        names.extend(BUILTIN_ELEMENTS);
        let mut d = Diagnostic::error(format!("unbekannte Komponente <{}>", el.name)).at(&ctx.file.path, el.line);
        if let Some(s) = suggest(&el.name, names.iter().copied()) {
            d = d.hint(format!("meintest du <{s}>?"));
        }
        let wanted = norm_key(&el.name);
        let file_match = self.files.keys().find(|k| {
            k.to_lowercase().ends_with(".prs") && norm_key(&crate::compiler::component_name(k)) == wanted
        });
        if let Some(f) = file_match {
            d = d.hint(format!("die Datei `{f}` gibt es – füge sie im Kopf hinzu: `use: {f}`"));
        } else if let Some((std_path, _)) = crate::stdlib::FILES
            .iter()
            .find(|(p, _)| norm_key(&crate::compiler::component_name(p)) == wanted)
        {
            let short = std_path.strip_suffix(".prs").unwrap_or(std_path);
            d = d.hint(format!("<{}> gibt es in der Standardbibliothek – füge im Kopf hinzu: `use: {short}`", el.name));
        }
        self.errors.push(d);
    }

    fn slot(&mut self, ctx: &Ctx, el: &Element) {
        if ctx.comp.is_none() {
            self.err(ctx.file, el.line, "<slot/> ist nur in Komponenten erlaubt");
            return;
        }
        let inner = ctx.contained();
        match el.attr_str("name") {
            Some(name) => {
                self.w(&format!("#if {q} in __slots {{ __slots.at({q}) }} else [", q = quote(&norm_key(name))));
                self.children(&inner, &el.children, el.block);
                self.w("];");
            }
            None => {
                self.w("#if __body != none { __body } else [");
                self.children(&inner, &el.children, el.block);
                self.w("];");
            }
        }
    }

    fn include(&mut self, ctx: &Ctx, el: &Element) {
        let Some(src) = el.attr_str("src") else {
            self.err(ctx.file, el.line, "<Include> braucht src=\"…\"");
            return;
        };
        let full = join(&ctx.file.dir, src);
        let full_lower = full.to_lowercase();
        let mut paths: Vec<String> = match akku::fs::GlobMatcher::new(&full_lower) {
            Ok(m) => self.unit.includes.keys().filter(|k| m.is_match(&k.to_lowercase())).cloned().collect(),
            Err(_) => vec![full],
        };
        paths.sort();
        for p in paths {
            let Some(file) = self.unit.includes.get(&p).cloned() else { continue };
            // Zyklusschutz: a.prs → b.prs → a.prs würde sonst endlos einbinden.
            if let Some(start) = self.inc_stack.iter().position(|s| *s == p) {
                let mut kette: Vec<&str> = self.inc_stack[start..].iter().map(String::as_str).collect();
                kette.push(&p);
                self.errors.push(
                    Diagnostic::error(format!("`<Include>` läuft im Kreis: {}", kette.join(" → ")))
                        .at(&ctx.file.path, el.line)
                        .hint("eine der eingebundenen Dateien darf die andere nicht wieder einbinden"),
                );
                continue;
            }
            self.w("#[\n");
            // Kopf der Include-Datei gilt für den eingebundenen Abschnitt: `lang:` für
            // Silbentrennung und Filter, `numbering:` für die Überschriften darin.
            if let Some(l) = &file.front.lang {
                self.w(&format!("#set std.text(lang: {});\n", quote(l)));
            }
            if let Some(n) = &file.front.numbering {
                self.w(&format!("#set std.heading(numbering: {});\n", quote(n)));
            }
            for r in &file.rules {
                if !matches!(r.selector, Selector::Page(_)) {
                    self.element_rule(&file, r, None);
                }
            }
            // `@page` aus einer Include-Datei: Set-Regeln erreichen von einem `#[…]`-
            // Block aus keine Seite – deshalb auf die umgebende Ebene heben (wie
            // Kopf-/Fußzeilen). Sie gelten dann für das ganze Dokument.
            let page_rules: Vec<(Rule, String)> = file
                .rules
                .iter()
                .filter(|r| matches!(r.selector, Selector::Page(_)))
                .map(|r| (r.clone(), file.path.clone()))
                .collect();
            if !page_rules.is_empty() {
                let (code, marks) = self.capture(|g| {
                    g.page_rules(&page_rules);
                });
                if !code.is_empty() {
                    match self.hoists.last_mut() {
                        Some(buf) => buf.push(Hoisted { code, marks }),
                        None => {
                            let base = self.out.len();
                            self.out.push_str(&code);
                            for (off, pfad, line) in marks {
                                self.marks.push((base + off, pfad, line));
                            }
                        }
                    }
                }
            }
            // `#[…]` kapselt Seiten-Einstellungen: Kopf-/Fußzeilen darin werden gehoistet.
            let ictx = Ctx { file: &file, comp: None, pre_line: false, in_flex: false, in_container: true, ..*ctx };
            self.inc_stack.push(p.clone());
            self.blocks(&ictx, &file.body.blocks);
            self.inc_stack.pop();
            self.w("]\n\n");
        }
    }

    /// Fußnotentext zu `[^id]`: erst in der aktuellen Datei, dann in der
    /// Einstiegsdatei, den Includes und Komponenten – Fußnoten gelten projektweit,
    /// damit eine Fußnote auch über eine `<Include>`-Grenze hinweg funktioniert.
    fn footnote_body(&self, ctx: &Ctx, id: &str) -> Option<(std::rc::Rc<PrsFile>, Vec<Inline>)> {
        let mut kandidaten: Vec<std::rc::Rc<PrsFile>> = vec![];
        if let Some(f) = self.file_for(&ctx.file.path) {
            kandidaten.push(f);
        }
        kandidaten.push(self.unit.entry.clone());
        let mut include_pfade: Vec<String> = self.unit.includes.keys().cloned().collect();
        include_pfade.sort();
        for p in include_pfade {
            if let Some(f) = self.unit.includes.get(&p) {
                kandidaten.push(f.clone());
            }
        }
        for c in &self.unit.components {
            kandidaten.push(c.file.clone());
        }
        kandidaten.iter().find_map(|f| f.body.footnotes.get(id).map(|body| (f.clone(), body.clone())))
    }

    /// `skip-first` auswerten: das Attribut schlägt `@page :first { header: none }`.
    fn skip_first(&mut self, ctx: &Ctx, el: &Element, kind: &str) -> SkipFirst {
        let erbe = if kind == "header" { ctx.skip_first_header } else { ctx.skip_first_footer };
        let Some(a) = el.attr("skip-first") else {
            return if erbe { SkipFirst::Ja } else { SkipFirst::Nein };
        };
        match &a.value {
            AttrValue::Flag => SkipFirst::Ja,
            AttrValue::Str(s) => match s.trim().to_lowercase().as_str() {
                "true" | "ja" | "1" => SkipFirst::Ja,
                "false" | "nein" | "0" => SkipFirst::Nein,
                _ => {
                    self.err(ctx.file, a.line, format!("`skip-first` erwartet true oder false, gefunden \"{s}\""));
                    SkipFirst::Nein
                }
            },
            AttrValue::Expr(e) => match e.trim() {
                "true" | "True" | "1" => SkipFirst::Ja,
                "false" | "False" | "0" | "none" | "None" => SkipFirst::Nein,
                _ => {
                    let code = self.expr(ctx.file, a.line, e);
                    SkipFirst::Dynamisch(code)
                }
            },
        }
    }

    /// Stil eines Elements aus Klassen + style-Attribut.
    fn element_style(&mut self, ctx: &Ctx, el: &Element) -> Option<Styled> {
        let mut decls = vec![];
        if let Some(classes) = el.attr_str("class") {
            let fremde = self.scoped_classes(ctx);
            let fremde_elemente = self.scoped_class_elements(ctx);
            for cls in classes.split_whitespace() {
                let mut found = false;
                for (c, d, _) in &fremde {
                    if c == cls {
                        decls.extend(d.iter().cloned());
                        found = true;
                    }
                }
                for r in &ctx.file.rules {
                    if r.selector == Selector::Class(cls.to_string()) {
                        decls.extend(r.decls.iter().cloned());
                        found = true;
                    }
                    if matches!(&r.selector, Selector::ClassElement(c, _) if c == cls) {
                        found = true;
                    }
                }
                if fremde_elemente.iter().any(|(c, ..)| c == cls) {
                    found = true;
                }
                if !found {
                    let mut known: Vec<&str> = fremde.iter().map(|(c, ..)| c.as_str()).collect();
                    known.extend(ctx.file.rules.iter().filter_map(|r| match &r.selector {
                        Selector::Class(c) => Some(c.as_str()),
                        _ => None,
                    }));
                    let mut d = Diagnostic::error(format!("Klasse `.{cls}` ist nicht definiert")).at(&ctx.file.path, el.line);
                    if let Some(s) = suggest(cls, known) {
                        d = d.hint(format!("meintest du `.{s}`?"));
                    } else {
                        d = d.hint(format!("lege sie in <style> an: .{cls} {{ … }}"));
                    }
                    self.errors.push(d);
                }
            }
        }
        self.style_decls(ctx, el, &mut decls);
        self.compute(ctx.file, &decls)
    }

    /// `style="…"` eines Elements als CSS-Deklarationen.
    fn style_decls(&mut self, ctx: &Ctx, el: &Element, decls: &mut Vec<css::Decl>) {
        if let Some(a) = el.attr("style") {
            match &a.value {
                AttrValue::Str(s) => {
                    let mut errs = vec![];
                    decls.extend(css::parse_decls_checked(s, a.line, &ctx.file.path, &mut errs));
                    self.errors.append(&mut errs);
                }
                _ => self.err(ctx.file, a.line, "style=\"…\" erwartet CSS als Text"),
            }
        }
    }

    /// Nur das `style`-Attribut auswerten – bei `class={ausdruck}` ist es die einzige
    /// statisch bekannte Stilquelle.
    fn inline_style(&mut self, ctx: &Ctx, el: &Element) -> Option<Styled> {
        let mut decls = vec![];
        self.style_decls(ctx, el, &mut decls);
        self.compute(ctx.file, &decls)
    }

    /// `class={ausdruck}`: Klassen und Ausdruck, sonst `None`.
    fn dyn_class_attr(&mut self, ctx: &Ctx, el: &Element) -> Option<DynClass> {
        let Some(AttrValue::Expr(class_expr)) = el.attr("class").map(|a| &a.value) else {
            return None;
        };
        let class_expr = class_expr.clone();
        Some(self.dyn_class(ctx, el, &class_expr))
    }

    /// Alle im Scope gültigen Klassen samt Ausdruck, der die Klassen zur Laufzeit liefert.
    fn dyn_class(&mut self, ctx: &Ctx, el: &Element, class_expr: &str) -> DynClass {
        let expr = self.expr(ctx.file, el.line, class_expr);
        // Kaskaden-Reihenfolge: global (`.css`) → Dokument → Datei.
        let mut rules: Vec<(String, Styled)> = vec![];
        for (name, decls, path) in self.scoped_classes(ctx) {
            let file = self.file_for(&path).unwrap_or_else(|| std::rc::Rc::new(pseudo_file(&path)));
            if let Some(st) = self.compute(&file, &decls) {
                rules.push((name, st));
            }
        }
        for r in &ctx.file.rules {
            if let Selector::Class(name) = &r.selector
                && let Some(st) = self.compute(ctx.file, &r.decls)
            {
                rules.push((name.clone(), st));
            }
        }
        let mut elements = self.scoped_class_elements(ctx);
        for r in &ctx.file.rules {
            if let Selector::ClassElement(c, e) = &r.selector {
                elements.push((c.clone(), e.clone(), r.decls.clone(), ctx.file.path.clone()));
            }
        }
        DynClass { expr, rules, elements }
    }

    /// Gestylten Container als Typst-Code-Block `{ … }` ausgeben.
    ///
    /// Ein Pfad für `class="…"` und `class={ausdruck}`: bei dynamischen Klassen werden
    /// die Klassen erst zur Laufzeit ausgewertet. Das Layout (`display`, Raster, `columns`,
    /// `max-width`, Umbruch) wählt die zuletzt passende Klasse, alle übrigen Werte werden
    /// zur Laufzeit gemischt – das `style`-Attribut gewinnt dabei wie in der Kaskade.
    fn boxed(
        &mut self,
        ctx: &Ctx,
        el: &Element,
        s: &Styled,
        dyn_class: Option<&DynClass>,
        content: &dyn Fn(&mut Gen, &Ctx, bool),
    ) {
        let variants = layout_variants(s, dyn_class);
        if variants.len() == 1 && variants[0].1.display == Display::None {
            // `display: none` – das Element verschwindet ganz (auch bei dynamischer Klasse,
            // dann entscheidet die Bedingung im erzeugten Code).
            self.w("{}");
            return;
        }
        self.w("{\n");
        if let Some(dy) = dyn_class {
            self.w(&format!("let __cls = __pp_str(({})).split(\" \").filter(x => x != \"\")\n", dy.expr));
        }
        if variants.len() == 1 {
            self.boxed_body(ctx, el, s, dyn_class, &variants[0].1, content);
        } else {
            let mut parts = vec![];
            for (cls, layout) in &variants {
                let (code, marks) = self.capture(|g| g.boxed_body(ctx, el, s, dyn_class, layout, content));
                parts.push((cls.clone(), code, marks));
            }
            // Zur Laufzeit gewinnt die zuletzt passende Klasse; die Basis ist das `else`.
            let mut chain = String::new();
            let mut marks = vec![];
            for (i, (cls, code, mk)) in parts.iter().enumerate() {
                let head = match cls {
                    Some(c) if i == 0 => format!("if {} in __cls {{", quote(c)),
                    Some(c) => format!(" else if {} in __cls {{", quote(c)),
                    None => " else {".to_string(),
                };
                push_captured(&mut chain, &mut marks, &head, &[]);
                push_captured(&mut chain, &mut marks, code, mk);
                chain.push('}');
            }
            self.splice(&format!("{chain}\n"), marks);
        }
        self.w("}");
    }

    /// Körper einer Layout-Variante.
    ///
    /// `s` ist das statisch bekannte Styling, `l` die Layout-Variante aus Basis und
    /// dynamischer Klasse (bei statischen Klassen sind beide gleich).
    fn boxed_body(
        &mut self,
        ctx: &Ctx,
        el: &Element,
        s: &Styled,
        dyn_class: Option<&DynClass>,
        l: &Styled,
        content: &dyn Fn(&mut Gen, &Ctx, bool),
    ) {
        let is_block = match l.display {
            Display::Inline => false,
            Display::Block | Display::Grid | Display::Flex => true,
            _ => el.block || el.name.eq_ignore_ascii_case("header") || el.name.eq_ignore_ascii_case("footer"),
        };
        let in_flex = ctx.in_flex || (l.display == Display::Flex && !l.flex_column);
        let inner_ctx = Ctx { pre_line: l.pre_line || ctx.pre_line, in_flex, in_container: true, ..*ctx };
        if l.display == Display::None {
            // Dynamische Klasse mit `display: none`: dieser Zweig gibt nichts aus
            // (statisch erkennt `element_markup` das schon vorher).
            return;
        }
        self.warn_flex_wrap(ctx, el, l);
        if let Some(dy) = dyn_class {
            self.dyn_values(s, dy, is_block);
        }
        match l.display {
            // `flex-wrap: wrap`: die Zellen fließen als Boxen und brechen am Zeilenende um
            // (wie inline-Blöcke) – ein Raster mit einer Zeile kann das nicht.
            Display::Flex if l.flex_wrap && !l.flex_column => {
                self.w("let cells = (");
                if self.comps.contains_key(&norm_key(&el.name)) {
                    self.w("[");
                    content(self, &inner_ctx, true);
                    self.w("],");
                } else {
                    self.cells(&inner_ctx, &el.children);
                }
                self.w(")\n");
                let gap = l.col_gap.clone().or_else(|| l.row_gap.clone()).unwrap_or_else(|| "0pt".into());
                self.w("let c = std.block(width: 100%, {\n");
                match l.justify.as_deref() {
                    Some("center") => self.w("set std.align(std.center)\n"),
                    Some("end") => self.w("set std.align(std.right)\n"),
                    _ => {}
                }
                self.w(&format!(
                    "for (__i, __zelle) in cells.enumerate() {{\n  if __i > 0 {{ std.box(width: {gap}) }}\n  std.box(__zelle)\n}}\n"
                ));
                self.w("})\n");
            }
            Display::Grid | Display::Flex => {
                // `{@let}` direkt im Container gilt für alle Zellen und kann im
                // Zellen-Array nicht stehen – deshalb davor hoisten.
                let mut children: Vec<Block> = Vec::with_capacity(el.children.len());
                for child in &el.children {
                    let hoisted = match child {
                        Block::Item(item) => match item.as_ref() {
                            Item::Let { name, expr, line } => {
                                self.mark(ctx.file, *line);
                                if !typst_ident_ok(name) {
                                    self.err(ctx.file, *line, format!("ungültiger Name `{name}`"));
                                } else {
                                    let e = self.expr(ctx.file, *line, expr);
                                    self.w(&format!("let {name} = ({e});\n"));
                                }
                                true
                            }
                            _ => false,
                        },
                        _ => false,
                    };
                    if !hoisted {
                        children.push(child.clone());
                    }
                }
                self.w("let cells = (");
                // Eigene Komponenten sind eine Zelle: ihre Kinder sind Slots/Props, keine
                // Grid-Kinder – sonst verschluckt das Raster den Komponentenaufruf ganz.
                if self.comps.contains_key(&norm_key(&el.name)) {
                    self.w("[");
                    content(self, &inner_ctx, true);
                    self.w("],");
                } else {
                    self.cells(&inner_ctx, &children);
                }
                self.w(")\n");
                let gap_c = l.col_gap.clone().unwrap_or_else(|| "0pt".into());
                let gap_r = l.row_gap.clone().unwrap_or_else(|| "0pt".into());
                let align = align_kw(&l.align_items.clone().unwrap_or_else(|| "top".into()));
                if l.display == Display::Grid {
                    let cols = l.grid_columns.clone().unwrap_or_else(|| "(1fr,)".into());
                    self.w(&format!(
                        "let c = std.grid(columns: {cols}, column-gutter: {gap_c}, row-gutter: {gap_r}, align: {align}, ..cells)\n"
                    ));
                } else if l.flex_column {
                    let map = match l.align_items.as_deref() {
                        Some("horizon") => ".map(x => std.align(std.center, x))",
                        Some("bottom") => ".map(x => std.align(std.right, x))",
                        _ => "",
                    };
                    self.w(&format!("let c = std.stack(dir: std.ttb, spacing: {gap_r}, ..cells{map})\n"));
                } else {
                    // `justify-content`: der Freiraum steckt in dehnbaren Spalten, die leere
                    // Zellen belegen. Die Lücken (`gap`) dürfen deshalb nur zwischen zwei
                    // echten Zellen stehen: ein pauschales `column-gutter` erzeugt sonst
                    // doppelte Abstände und am Rand einen sichtbaren Gutter. Die Gutter
                    // bekommen dafür einen Wert je Spalte (0pt an den dehnbaren Spalten).
                    let n = "cells.len()";
                    let (cols, cells, gutters) = match l.justify.as_deref() {
                        // rechtsbündig: dehnbare Spalte links
                        Some("end") => (
                            format!("(1fr,) + (auto,) * {n}"),
                            "([], ..cells)".to_string(),
                            format!("(0pt,) + ({gap_c},) * ({n} - 1)"),
                        ),
                        // mittig: je eine dehnbare Spalte außen
                        Some("center") => (
                            format!("(1fr,) + (auto,) * {n} + (1fr,)"),
                            "([], ..cells, [])".to_string(),
                            format!("(0pt,) + ({gap_c},) * ({n} - 1) + (0pt,)"),
                        ),
                        // space-between: dehnbare Spalte zwischen den Zellen
                        Some("between") => (
                            format!("((auto,) * {n}).intersperse(1fr)"),
                            "cells.intersperse([])".to_string(),
                            format!("({gap_c}, 0pt) * ({n} - 1) + (0pt,)"),
                        ),
                        // space-around/space-evenly: halbe Luft außen (0.5fr), volle dazwischen
                        Some("around") => (
                            format!("(0.5fr,) + ((auto,) * {n}).intersperse(1fr) + (0.5fr,)"),
                            "([], ..cells.intersperse([]), [])".to_string(),
                            format!("(0pt,) + ({gap_c}, 0pt) * ({n} - 1) + (0pt,)"),
                        ),
                        _ => (format!("(auto,) * {n}"), "cells".to_string(), gap_c.clone()),
                    };
                    self.w(&format!("let c = std.grid(columns: {cols}, column-gutter: {gutters}, align: {align}, ..{cells})\n"));
                }
            }
            _ => {
                self.w("let c = [");
                content(self, &inner_ctx, is_block);
                self.w("]\n");
            }
        }

        // Textstile und Klassen-Nachfahren-Regeln
        let mut sets = String::new();
        let mut classes: Vec<String> = vec![];
        if dyn_class.is_some() {
            // Text-/Absatzwerte stehen bei dynamischen Klassen in `__t`/`__p`.
            sets.push_str("#set std.text(..__t);#set std.par(..__p);");
        } else {
            if !s.text.is_empty() {
                sets.push_str(&format!("#set std.text({});", args(&s.text)));
            }
            if !s.par.is_empty() {
                sets.push_str(&format!("#set std.par({});", args(&s.par)));
            }
            if let Some(a) = &s.align {
                sets.push_str(&format!("#set std.align({});", align_kw(a)));
            } else if s.center_block {
                sets.push_str("#set std.align(std.start);");
            }
            classes = el.attr_str("class").map(|c| c.split_whitespace().map(str::to_string).collect()).unwrap_or_default();
        }
        let fremde_elemente = if classes.is_empty() { vec![] } else { self.scoped_class_elements(ctx) };
        let has_desc = classes.iter().any(|c| {
            fremde_elemente.iter().any(|(gc, ..)| gc == c)
                || ctx.file.rules.iter().any(|r| matches!(&r.selector, Selector::ClassElement(rc, _) if rc == c))
        });
        if !sets.is_empty() || has_desc {
            self.w("c = [");
            self.w(&sets);
            for cls in &classes {
                let global: Vec<(String, String, Vec<css::Decl>, String)> =
                    fremde_elemente.iter().filter(|(c, ..)| c == cls).cloned().collect();
                for (c, e, decls, path) in global {
                    let rule = Rule { selector: Selector::ClassElement(c, e), decls, line: 0 };
                    let file = self.file_for(&path).unwrap_or_else(|| std::rc::Rc::new(pseudo_file(&path)));
                    self.w("\n");
                    self.element_rule(&file, &rule, Some(cls));
                }
                let local: Vec<Rule> =
                    ctx.file.rules.iter().filter(|r| matches!(&r.selector, Selector::ClassElement(c, _) if c == cls)).cloned().collect();
                for rule in local {
                    self.w("\n");
                    self.element_rule(ctx.file, &rule, Some(cls));
                }
            }
            self.w("#c]\n");
        }
        if let Some(dy) = dyn_class {
            // `text-align` wirkt nur als `align` um den Inhalt: ein `#set` in einem `if`
            // erreicht den Inhalt nicht.
            self.w("if __a != none { c = std.align(__a, c) }\n");
            if s.center_block {
                self.w("if __a == none { c = std.align(std.center, c) }\n");
            }
            // Klassen-Element-Regeln (`.karte h2`) gelten nur, wenn die Klasse gesetzt ist.
            let mut gesehen: Vec<&str> = vec![];
            for (cls, _, _, _) in &dy.elements {
                if gesehen.contains(&cls.as_str()) {
                    continue;
                }
                gesehen.push(cls);
                self.w(&format!("if {} in __cls {{ c = [", quote(cls)));
                for (c, e, decls, path) in dy.elements.iter().filter(|(c, ..)| c == cls) {
                    let rule = Rule { selector: Selector::ClassElement(c.clone(), e.clone()), decls: decls.clone(), line: 0 };
                    let file = self.file_for(path).unwrap_or_else(|| std::rc::Rc::new(pseudo_file(path)));
                    self.w("\n");
                    self.element_rule(&file, &rule, Some(cls));
                }
                self.w("#c] }\n");
            }
        }
        let is_transform = |w: &Wrapper| matches!(w, Wrapper::Rotate(_) | Wrapper::Scale(_));
        if let Some(dy) = dyn_class {
            for (name, st) in &dy.rules {
                for wr in st.wrappers.iter().filter(|w| !is_transform(w)) {
                    self.w(&format!("if {} in __cls {{ c = {} }}\n", quote(name), wrap_expr(wr, "c")));
                }
            }
        }
        for wr in s.wrappers.iter().filter(|w| !is_transform(w)) {
            self.w(&format!("c = {}\n", wrap_expr(wr, "c")));
        }
        if let Some((n, gap)) = &l.columns {
            let gap = gap.as_ref().map(|g| format!(", gutter: {g}")).unwrap_or_default();
            self.w(&format!("c = std.columns({n}{gap}, c)\n"));
        }

        // Box
        if let Some(dy) = dyn_class {
            // Typst nimmt die Box-Werte als Dict: Klassen zuerst, `style` zuletzt.
            if is_block {
                // Wie in CSS füllen gestylte Blöcke die Breite (außer frei platziert,
                // zentriert oder in einer flex-Zeile).
                if !ctx.in_flex && s.position.is_none() && !s.center_block {
                    self.w("if __b.len() > 0 and \"width\" not in __b { __b = __b + (width: 100%) }\n");
                }
                self.w("if __b.len() > 0 { c = std.block(..__b, c) }");
                if !el.children.is_empty() {
                    // Leere Elemente nicht in einen Block packen: hinter `pagebreak(weak: true)`
                    // entstünde daraus eine leere Folgeseite.
                    self.w(" else { c = std.block(c) }");
                }
                self.w("\n");
            } else {
                self.w("if __b.len() > 0 { c = std.box(..__b, c) }\n");
            }
            for (name, st) in &dy.rules {
                if st.background_image.is_some() {
                    let b = box_dict(st, is_block);
                    self.w(&format!("if {} in __cls {{\n", quote(name)));
                    self.background(st, &b);
                    self.w("}\n");
                }
            }
            for (name, st) in &dy.rules {
                let (_, mr, _, ml) = margin_sides(st);
                if is_block && (mr != "0pt" || ml != "0pt") {
                    self.w(&format!("if {} in __cls {{ c = std.pad(left: {ml}, right: {mr}, c) }}\n", quote(name)));
                }
            }
            for (name, st) in &dy.rules {
                if let Some(pos) = &st.position {
                    self.w(&format!("if {} in __cls {{\n", quote(name)));
                    self.place(ctx, el, pos);
                    self.w("}\n");
                }
            }
        } else {
            let mut box_args = box_dict(s, is_block);
            if s.background_image.is_some() {
                self.background(s, &box_args);
            }
            // Wie in CSS: gestylte Blöcke füllen die Breite (außer frei platziert, zentriert oder in einer flex-Zeile);
            // ungestylte Wrapper bleiben auto, damit auto-Spalten im Grid Nachbar-fr-Spalten nicht verdrängen.
            let fill_width = !box_args.is_empty() || s.background_image.is_some() || s.align.is_some();
            if is_block && fill_width && s.width.is_none() && s.position.is_none() && !s.center_block && !ctx.in_flex {
                box_args.push(("width".into(), "100%".into()));
            }
            if !box_args.is_empty() {
                let f = if is_block { "std.block" } else { "std.box" };
                self.w(&format!("c = {f}({}, c)\n", args(&box_args)));
            } else if is_block && !el.children.is_empty() {
                self.w("c = std.block(c)\n");
            }
            let (_, mr, _, ml) = margin_sides(s);
            if is_block && (mr != "0pt" || ml != "0pt") {
                self.w(&format!("c = std.pad(left: {ml}, right: {mr}, c)\n"));
            }
        }
        // `max-width`/`max-height` gibt es in Typst nicht: die Obergrenze wird gegen den
        // verfügbaren Platz gemessen und erst dann als Breite/Höhe gesetzt.
        if l.max_width.is_some() || l.max_height.is_some() {
            if !is_block {
                self.warnings.push(
                    Diagnostic::warning("`max-width`/`max-height` bei Inline-Elementen wird nicht unterstützt – nutze ein Block-Element")
                        .at(&ctx.file.path, el.line),
                );
            } else {
                let mut a = vec![];
                if let Some(w) = &l.max_width {
                    if let Some(b) = &l.width {
                        self.warnings.push(
                            Diagnostic::warning(format!("`width: {b}` wird von `max-width: {w}` nach unten begrenzt – der kleinere Wert gilt"))
                                .at(&ctx.file.path, el.line),
                        );
                    }
                    a.push(format!("width: std.calc.min(size.width, {w})"));
                }
                if let Some(h) = &l.max_height {
                    a.push(format!("height: std.calc.min(size.height, {h})"));
                }
                if l.block.iter().any(|(k, v)| k == "clip" && v == "true") {
                    // `overflow: hidden` schneidet auch das ab, was über `max-height` hinausgeht.
                    a.push("clip: true".into());
                }
                self.w(&format!("c = std.layout(size => std.block({}, c))\n", a.join(", ")));
            }
        }
        for wr in s.wrappers.iter().filter(|w| is_transform(w)) {
            self.w(&format!("c = {}\n", wrap_expr(wr, "c")));
        }
        if let Some(dy) = dyn_class {
            for (name, st) in &dy.rules {
                for wr in st.wrappers.iter().filter(|w| is_transform(w)) {
                    self.w(&format!("if {} in __cls {{ c = {} }}\n", quote(name), wrap_expr(wr, "c")));
                }
            }
        }
        if s.center_block {
            self.w("c = std.align(std.center, c)\n");
        }
        if let Some(pos) = &s.position {
            self.place(ctx, el, pos);
        }
        if let Some(b) = &l.break_before {
            self.w(&format!("{}\n", pagebreak(b)));
        }
        self.w("c\n");
        if let Some(b) = &l.break_after {
            self.w(&format!("{}\n", pagebreak(b)));
        }
    }

    /// `flex-wrap: wrap` kann `justify-content` nicht verteilen – warnen statt schlucken.
    fn warn_flex_wrap(&mut self, ctx: &Ctx, el: &Element, l: &Styled) {
        if !l.flex_wrap || l.display != Display::Flex {
            return;
        }
        if l.flex_column {
            self.warnings.push(
                Diagnostic::warning("`flex-wrap: wrap` wirkt nur bei `flex-direction: row` – bei `column` stapeln die Zellen ohnehin")
                    .at(&ctx.file.path, el.line),
            );
        } else if matches!(l.justify.as_deref(), Some("between") | Some("around")) {
            self.warnings.push(
                Diagnostic::warning(format!(
                    "`justify-content: {}` lässt sich mit `flex-wrap: wrap` nicht verteilen – die Zellen brechen links um",
                    l.justify.clone().unwrap_or_default()
                ))
                .at(&ctx.file.path, el.line),
            );
        }
    }

    /// Laufzeitwerte der dynamischen Klassen sammeln: Text (`__t`), Absatz (`__p`),
    /// Ausrichtung (`__a`) und Box-Argumente (`__b`). Reihenfolge = Kaskade, `style` zuletzt.
    fn dyn_values(&mut self, s: &Styled, dy: &DynClass, is_block: bool) {
        self.w("let __t = (:)\nlet __p = (:)\nlet __a = none\nlet __b = (:)\n");
        for (name, st) in &dy.rules {
            let b = box_dict(st, is_block);
            if st.text.is_empty() && st.par.is_empty() && st.align.is_none() && b.is_empty() {
                continue;
            }
            self.w(&format!("if {} in __cls {{\n", quote(name)));
            if !st.text.is_empty() {
                self.w(&format!("  __t += ({})\n", args(&st.text)));
            }
            if !st.par.is_empty() {
                self.w(&format!("  __p += ({})\n", args(&st.par)));
            }
            if let Some(a) = &st.align {
                self.w(&format!("  __a = {}\n", align_kw(a)));
            }
            if !b.is_empty() {
                self.w(&format!("  __b += ({})\n", args(&b)));
            }
            self.w("}\n");
        }
        // Das `style`-Attribut überschreibt Klassen.
        if !s.text.is_empty() {
            self.w(&format!("__t += ({})\n", args(&s.text)));
        }
        if !s.par.is_empty() {
            self.w(&format!("__p += ({})\n", args(&s.par)));
        }
        if let Some(a) = &s.align {
            self.w(&format!("__a = {}\n", align_kw(a)));
        }
        let b = box_dict(s, is_block);
        if !b.is_empty() {
            self.w(&format!("__b += ({})\n", args(&b)));
        }
    }

    /// `background: url(…)` hinter den Inhalt legen (`background-size: cover|contain`).
    fn background(&mut self, st: &Styled, box_args: &[(String, String)]) {
        let Some((src, fit)) = &st.background_image else { return };
        let inset = box_args.iter().find(|(k, _)| k == "inset").map(|(_, v)| v.clone());
        let (it, ir, ib, il) = inset_sides(inset.as_deref());
        let height = if st.height.is_some() { format!("100% + {it} + {ib}") } else { "auto".into() };
        let fit = if fit == "contain" { "contain" } else { "cover" };
        self.w(&format!(
            "c = {{ std.place(std.top + std.left, dx: -({il}), dy: -({it}), std.image({src}, width: 100% + {il} + {ir}, height: {height}, fit: {})); c }}\n",
            quote(fit)
        ));
    }

    /// `position: absolute|fixed` in `std.place` übersetzen.
    fn place(&mut self, ctx: &Ctx, el: &Element, pos: &Position) {
        let v = if pos.bottom.is_some() && pos.top.is_none() { "bottom" } else { "top" };
        let h = if pos.right.is_some() && pos.left.is_none() { "right" } else { "left" };
        let mut dx = match (&pos.left, &pos.right) {
            (Some(l), _) => l.clone(),
            (None, Some(r)) => format!("-({r})"),
            _ => "0pt".into(),
        };
        let mut dy = match (&pos.top, &pos.bottom) {
            (Some(t), _) => t.clone(),
            (None, Some(b)) => format!("-({b})"),
            _ => "0pt".into(),
        };
        if pos.fixed {
            match self.page_margin.clone() {
                Some([t, r, b, l]) => {
                    // `auto` (z. B. bei nur `margin-top`) hat keinen Zahlenwert – dann
                    // bleibt der Versatz 0, statt `(0pt) - (auto)` zu erzeugen.
                    let fest = |m: &str| m != "auto";
                    if h == "left" && fest(&l) {
                        dx = format!("({dx}) - ({l})");
                    } else if h == "right" && fest(&r) {
                        dx = format!("({dx}) + ({r})");
                    }
                    if v == "top" && fest(&t) {
                        dy = format!("({dy}) - ({t})");
                    } else if v == "bottom" && fest(&b) {
                        dy = format!("({dy}) + ({b})");
                    }
                }
                None => self.warnings.push(
                    Diagnostic::warning("position: fixed braucht feste Seitenränder in @page { margin: … } – wird wie absolute behandelt")
                        .at(&ctx.file.path, el.line),
                ),
            }
        }
        self.w(&format!("c = std.place({} + {}, dx: {dx}, dy: {dy}, c)\n", align_kw(v), align_kw(h)));
    }

    /// Kinder eines Grid/Flex-Containers als Array-Elemente.
    fn cells(&mut self, ctx: &Ctx, children: &[Block]) {
        for child in children {
            // Wie in CSS: in einer Zeile wird jedes Element eine Zelle,
            // zusammenhängender Text dazwischen eine eigene (anonyme) Zelle.
            if let Block::Paragraph { body, line } = child {
                let is_cell_item = |i: &Inline| match i {
                    Inline::Item(it) => matches!(it.as_ref(), Item::Element(_) | Item::If { .. } | Item::Each { .. } | Item::Svg { .. }),
                    _ => false,
                };
                let items = body.iter().filter(|i| is_cell_item(i)).count();
                // Auch ein einzelnes Element/`{#each}`/`{#if}` auspacken: sonst landet eine
                // einzeilige Schleife als eine einzige Zelle im Grid statt als echte Zellen.
                if items > 0 {
                    let mut blocks: Vec<Block> = vec![];
                    let mut run: Vec<Inline> = vec![];
                    let flush = |run: &mut Vec<Inline>, blocks: &mut Vec<Block>| {
                        let meaningful = run.iter().any(|i| !matches!(i, Inline::SoftBreak) && !matches!(i, Inline::Text(t) if t.trim().is_empty()));
                        if meaningful {
                            if let Some(Inline::Text(t)) = run.first_mut() {
                                *t = t.trim_start().to_string();
                            }
                            if let Some(Inline::Text(t)) = run.last_mut() {
                                *t = t.trim_end().to_string();
                            }
                            blocks.push(Block::Paragraph { body: std::mem::take(run), line: *line });
                        }
                        run.clear();
                    };
                    for i in body {
                        if is_cell_item(i) {
                            flush(&mut run, &mut blocks);
                            if let Inline::Item(it) = i {
                                blocks.push(Block::Item(it.clone()));
                            }
                        } else {
                            run.push(i.clone());
                        }
                    }
                    flush(&mut run, &mut blocks);
                    self.cells(ctx, &blocks);
                    continue;
                }
            }
            match child {
                Block::Item(item) => match item.as_ref() {
                    Item::Each { list, item: var, index, body, line } => {
                        self.mark(ctx.file, *line);
                        // Wie in `item()`: Namen müssen gültige Typst-Bezeichner sein.
                        if !typst_ident_ok(var) || index.as_ref().is_some_and(|i| !typst_ident_ok(i)) {
                            self.err(ctx.file, *line, "ungültiger Variablenname in {#each}");
                            continue;
                        }
                        let l = self.expr(ctx.file, *line, list);
                        match index {
                            Some(i) => self.w(&format!("..for ({i}, {var}) in __pp_iter({l}).enumerate() {{ ")),
                            None => self.w(&format!("..for {var} in __pp_iter({l}) {{ ")),
                        }
                        self.cell_body(ctx, body);
                        self.w(" }, ");
                    }
                    Item::If { branches, otherwise, line } => {
                        self.mark(ctx.file, *line);
                        self.w("..");
                        for (i, (cond, body)) in branches.iter().enumerate() {
                            let c = self.expr(ctx.file, *line, cond);
                            if i > 0 {
                                self.w(" else ");
                            }
                            self.w(&format!("if __pp_truthy({c}) {{ "));
                            self.cell_body(ctx, body);
                            self.w(" }");
                        }
                        self.w(" else { ");
                        match otherwise {
                            Some(o) => self.cell_body(ctx, o),
                            None => self.w("()"),
                        }
                        self.w(" }, ");
                    }
                    Item::Let { line, .. } => {
                        self.err(ctx.file, *line, "{@let} direkt in einem grid/flex-Container ist nicht erlaubt – setze es davor");
                    }
                    Item::Element(el) => {
                        // Stil genau einmal auswerten: er entscheidet über `display: none`,
                        // colspan/rowspan und wird an die Ausgabe weitergegeben.
                        let styled = if el.attr("class").is_some() || el.attr("style").is_some() {
                            match self.element_style(ctx, el) {
                                Some(s) => Some(s),
                                None => continue,
                            }
                        } else {
                            None
                        };
                        // `display: none` belegt keine Zelle (sonst entsteht eine Lücke).
                        if styled.as_ref().is_some_and(|s| s.display == Display::None) {
                            continue;
                        }
                        let span = if el.name.eq_ignore_ascii_case("cmp") { styled.as_ref() } else { None };
                        let colspan = span.and_then(|s| s.colspan.clone());
                        let rowspan = span.and_then(|s| s.rowspan.clone());
                        if colspan.is_some() || rowspan.is_some() {
                            let mut a = vec![];
                            if let Some(c) = colspan {
                                a.push(format!("colspan: {c}"));
                            }
                            if let Some(r) = rowspan {
                                a.push(format!("rowspan: {r}"));
                            }
                            self.w(&format!("std.grid.cell({})[", a.join(", ")));
                        } else {
                            self.w("[");
                        }
                        self.block_styled(ctx, child, styled.as_ref());
                        self.w("], ");
                    }
                    // Ein <svg> mit `display: none` belegt ebenfalls keine Zelle.
                    Item::Svg { attrs, line, .. } => {
                        let el = Element { name: "svg".into(), attrs: attrs.clone(), children: vec![], self_closing: true, block: false, line: *line };
                        let styled = if el.attr("class").is_some() || el.attr("style").is_some() {
                            match self.element_style(ctx, &el) {
                                Some(s) => Some(s),
                                None => continue,
                            }
                        } else {
                            None
                        };
                        if styled.as_ref().is_some_and(|s| s.display == Display::None) {
                            continue;
                        }
                        self.w("[");
                        self.block_styled(ctx, child, styled.as_ref());
                        self.w("], ");
                    }
                    _ => {
                        self.w("[");
                        self.block(ctx, child);
                        self.w("], ");
                    }
                },
                _ => {
                    self.w("[");
                    self.block(ctx, child);
                    self.w("], ");
                }
            }
        }
    }

    /// Körper eines each/if in einem Container: Lets + Zellen-Array.
    fn cell_body(&mut self, ctx: &Ctx, body: &[Block]) {
        for b in body {
            if let Block::Item(item) = b
                && let Item::Let { name, expr, line } = item.as_ref()
            {
                if !typst_ident_ok(name) {
                    self.err(ctx.file, *line, format!("ungültiger Name `{name}`"));
                    continue;
                }
                let e = self.expr(ctx.file, *line, expr);
                self.w(&format!("let {name} = ({e}); "));
            }
        }
        self.w("(");
        let cells: Vec<Block> = body.iter().filter(|b| !matches!(b, Block::Item(i) if matches!(i.as_ref(), Item::Let { .. }))).cloned().collect();
        self.cells(ctx, &cells);
        self.w(")");
    }
}

/// Position von `pat` (ASCII) in `s` – Groß-/Kleinschreibung egal.
fn find_ci(s: &str, pat: &str) -> Option<usize> {
    let b = s.as_bytes();
    let p = pat.as_bytes();
    if p.is_empty() || b.len() < p.len() {
        return None;
    }
    (0..=b.len() - p.len()).find(|&i| b[i..i + p.len()].eq_ignore_ascii_case(p))
}

/// Attribute aus dem `<svg …>`-Wurzeltag entfernen (Größe steuert papyros).
fn strip_root_attrs(svg: &str, remove: &[&str]) -> String {
    let Some(start) = find_ci(svg, "<svg") else { return svg.to_string() };
    let bytes = svg.as_bytes();
    let mut i = start + 4;
    let mut kept = svg[start..start + 4].to_string();
    loop {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            return svg.to_string();
        }
        if bytes[i] == b'>' || (bytes[i] == b'/' && bytes.get(i + 1) == Some(&b'>')) {
            break;
        }
        let name_start = i;
        while i < bytes.len() && !bytes[i].is_ascii_whitespace() && !matches!(bytes[i], b'=' | b'>' | b'/') {
            i += 1;
        }
        // Kein Attributname an dieser Stelle (z. B. das `/` in `<svg / >`): Zeichen
        // überspringen, sonst macht die Schleife keinen Fortschritt und läuft endlos.
        if i == name_start {
            i += 1;
            continue;
        }
        let name = &svg[name_start..i];
        let mut attr_end = i;
        if bytes.get(i) == Some(&b'=') {
            i += 1;
            if let Some(&q) = bytes.get(i).filter(|q| **q == b'"' || **q == b'\'') {
                let close = svg[i + 1..].find(q as char).map_or(bytes.len(), |e| i + 1 + e);
                i = close + 1;
            } else {
                while i < bytes.len() && !bytes[i].is_ascii_whitespace() && bytes[i] != b'>' {
                    i += 1;
                }
            }
            attr_end = i.min(bytes.len());
        }
        if !remove.contains(&name) {
            kept.push(' ');
            kept.push_str(&svg[name_start..attr_end]);
        }
    }
    format!("{kept}{}", &svg[i..])
}

fn inset_sides(inset: Option<&str>) -> (String, String, String, String) {
    let zero = || "0pt".to_string();
    let Some(i) = inset else { return (zero(), zero(), zero(), zero()) };
    let get = |k: &str| {
        i.split(',').find_map(|p| p.trim().trim_matches(['(', ')']).strip_prefix(&format!("{k}:")).map(|v| v.trim().to_string()))
    };
    (get("top").unwrap_or_else(zero), get("right").unwrap_or_else(zero), get("bottom").unwrap_or_else(zero), get("left").unwrap_or_else(zero))
}

fn wrap_expr(w: &Wrapper, inner: &str) -> String {
    match w {
        Wrapper::Upper => format!("std.upper({inner})"),
        Wrapper::Lower => format!("std.lower({inner})"),
        Wrapper::Underline => format!("std.underline({inner})"),
        Wrapper::Strike => format!("std.strike({inner})"),
        Wrapper::Overline => format!("std.overline({inner})"),
        Wrapper::SmallCaps => format!("std.smallcaps({inner})"),
        Wrapper::Rotate(a) => format!("std.rotate({}, reflow: true, {inner})", angle(a)),
        Wrapper::Scale(f) => format!("std.scale({f}, reflow: true, {inner})"),
        Wrapper::Hide => format!("std.hide({inner})"),
    }
}

fn angle(a: &str) -> String {
    let a = a.trim();
    if let Some(t) = a.strip_suffix("turn").and_then(|n| n.parse::<f64>().ok()) {
        return format!("{}deg", t * 360.0);
    }
    a.to_string()
}

fn pagebreak(kind: &str) -> String {
    match kind {
        "even" => "std.pagebreak(weak: true, to: \"even\")".into(),
        "odd" => "std.pagebreak(weak: true, to: \"odd\")".into(),
        _ => "std.pagebreak(weak: true)".into(),
    }
}

fn pseudo_file(path: &str) -> PrsFile {
    PrsFile {
        path: path.to_string(),
        dir: crate::compiler::dir_of(path),
        front: Default::default(),
        body: crate::parse::Body { blocks: vec![], styles: vec![], footnotes: HashMap::new() },
        rules: vec![],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typst_escaping_und_ident() {
        assert_eq!(escape("a # b $ c * d _ e <f> @g", false), r"a \# b \$ c \* d \_ e \<f\> \@g");
        assert_eq!(escape("- liste", true), r"\- liste");
        assert_eq!(escape("1. punkt", true), r"1\. punkt");
        assert_eq!(escape("+ plus", true), r"\+ plus");
        assert!(typst_ident_ok("mein_feld"));
        // `-` wäre in `#let mein-feld = …` eine Subtraktion und ist deshalb kein Bezeichner.
        assert!(!typst_ident_ok("mein-feld"));
        assert!(!typst_ident_ok("in"));
        assert!(!typst_ident_ok("none"));
        assert!(!typst_ident_ok("123abc"));
        assert!(!typst_ident_ok("a b"));
        assert!(label_ok("kap-einleitung"));
        assert!(!label_ok("a b"));
    }

    #[test]
    fn strip_svg_attrs() {
        let svg = r#"<svg width="24" height="24" class="icon" viewBox="0 0 24 24"><path/></svg>"#;
        let out = strip_root_attrs(svg, &["width", "height", "class"]);
        assert!(!out.contains("width="));
        assert!(!out.contains("class="));
        assert!(out.contains("viewBox=\"0 0 24 24\""));
    }

    /// `strip_root_attrs` in einem Thread mit Zeitlimit ausführen, damit eine
    /// Regression (Endlosschleife) den Test rot statt ewig laufen lässt.
    fn strip_mit_limit(svg: &str, remove: &[&str]) -> String {
        let (tx, rx) = std::sync::mpsc::channel();
        let (svg, remove) = (svg.to_string(), remove.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        std::thread::spawn(move || {
            let remove: Vec<&str> = remove.iter().map(|s| s.as_str()).collect();
            let _ = tx.send(strip_root_attrs(&svg, &remove));
        });
        rx.recv_timeout(std::time::Duration::from_secs(5)).expect("strip_root_attrs hängt (Endlosschleife)")
    }

    #[test]
    fn strip_svg_attrs_ohne_haenger() {
        // Ein einzelnes `/` (ohne direkt folgendes `>`) begann kein Attribut und
        // rückte `i` nicht weiter -> Endlosschleife/OOM. Es wird übersprungen.
        assert_eq!(strip_mit_limit("<svg / ><path/></svg>", &["width"]), "<svg><path/></svg>");
        assert_eq!(
            strip_mit_limit(r#"<svg / viewBox="0 0 24 24"><path/></svg>"#, &["width", "height"]),
            r#"<svg viewBox="0 0 24 24"><path/></svg>"#
        );
        assert_eq!(strip_mit_limit(r#"<svg /foo width="9" height="9"></svg>"#, &["width", "height"]), "<svg foo></svg>");
        // Unvollständiges Tag bleibt unverändert.
        assert_eq!(strip_mit_limit("<svg /", &["width"]), "<svg /");
    }
}
