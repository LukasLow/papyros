//! CSS-Teilmenge: Parser und Übersetzung in Typst-Regeln.
//!
//! Eigenschaftsnamen sind echte CSS-Namen. Unbekannte Eigenschaften sind
//! Fehler, nicht still ignoriert.

use std::collections::BTreeMap;

use crate::diag::{Diagnostic, suggest};
use crate::expr::quote;

pub type Vars = BTreeMap<String, String>;

/// Eingebaute Standard-Theme-Tokens (über `:root { --accent: … }` überschreibbar).
pub fn default_vars() -> Vars {
    [
        ("--accent", "#1d4e89"),
        ("--accent-soft", "#eef4fa"),
        ("--text", "#111827"),
        ("--muted", "#6b7280"),
        ("--border", "#d1d5db"),
        ("--surface", "#f8fafc"),
        ("--success", "#15803d"),
        ("--success-soft", "#f0fdf4"),
        ("--warning", "#b45309"),
        ("--warning-soft", "#fffbeb"),
        ("--danger", "#b91c1c"),
        ("--danger-soft", "#fef2f2"),
        ("--radius", "1.5mm"),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), v.to_string()))
    .collect()
}

pub fn collect_vars(decls: &[Decl], vars: &mut Vars) {
    for d in decls {
        if d.prop.starts_with("--") && !d.value.is_empty() {
            vars.insert(d.prop.clone(), d.value.clone());
        }
    }
}

/// Löst `var(--name)` und `var(--name, fallback)` auf (inkl. Verschachtelung).
pub fn resolve_vars(input: &str, vars: &Vars) -> Result<String, String> {
    resolve_vars_depth(input, vars, 0)
}

fn resolve_vars_depth(input: &str, vars: &Vars, depth: usize) -> Result<String, String> {
    if !input.contains("var(") {
        return Ok(input.to_string());
    }
    if depth > 16 {
        return Err("CSS-Variablen verweisen im Kreis aufeinander".into());
    }
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(pos) = rest.find("var(") {
        out.push_str(&rest[..pos]);
        let after = &rest[pos + 4..];
        let mut paren = 1i32;
        let mut end = None;
        for (i, ch) in after.char_indices() {
            match ch {
                '(' => paren += 1,
                ')' => {
                    paren -= 1;
                    if paren == 0 {
                        end = Some(i);
                        break;
                    }
                }
                _ => {}
            }
        }
        let Some(end) = end else {
            return Err("`var(` wird nicht mit `)` geschlossen".into());
        };
        let inner = after[..end].trim();
        let (name, fallback) = match inner.find(',') {
            Some(c) => (inner[..c].trim(), Some(inner[c + 1..].trim())),
            None => (inner, None),
        };
        if !name.starts_with("--") {
            return Err(format!("CSS-Variablen müssen mit `--` beginnen, gefunden `{name}`"));
        }
        let resolved = if let Some(val) = vars.get(name) {
            resolve_vars_depth(val, vars, depth + 1)?
        } else if let Some(fb) = fallback {
            resolve_vars_depth(fb, vars, depth + 1)?
        } else {
            let hint = suggest(name, vars.keys().map(String::as_str)).map(|s| format!(" – meintest du `{s}`?")).unwrap_or_default();
            return Err(format!("CSS-Variable `{name}` ist nicht definiert{hint}"));
        };
        out.push_str(&resolved);
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    Ok(out)
}

#[derive(Debug, Clone)]
pub struct Decl {
    pub prop: String,
    pub value: String,
    pub line: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Selector {
    /// `@page`, `@page :left`
    Page(Option<String>),
    /// `body`, `html`, `:root`, `*`
    Root,
    /// `h1`, `p`, `strong` …
    Element(String),
    /// `.klasse`
    Class(String),
    /// `.klasse h2`
    ClassElement(String, String),
}

#[derive(Debug, Clone)]
pub struct Rule {
    pub selector: Selector,
    pub decls: Vec<Decl>,
    pub line: usize,
}

pub const ELEMENTS: &[&str] = &[
    "h1", "h2", "h3", "h4", "h5", "h6", "p", "strong", "b", "em", "i", "a", "code", "pre", "table", "th", "td", "li", "ul", "ol", "blockquote",
    "img", "figure", "figcaption", "hr", "sup", "sub",
];

pub fn parse_sheet(src: &str, first_line: usize, file: &str) -> Result<Vec<Rule>, Vec<Diagnostic>> {
    let src = strip_comments(src);
    let mut rules = vec![];
    let mut errors = vec![];
    let mut pos = 0;
    let mut line = first_line;
    let b = src.as_bytes();
    while pos < b.len() {
        let Some(open_rel) = src[pos..].find('{') else {
            if !src[pos..].trim().is_empty() {
                errors.push(Diagnostic::error("CSS: `{` erwartet").at(file, line));
            }
            break;
        };
        let open = pos + open_rel;
        let sel_text = &src[pos..open];
        let sel_line = line + sel_text.chars().take_while(|c| c.is_whitespace()).filter(|&c| c == '\n').count();
        line += sel_text.matches('\n').count();
        let mut depth = 0i32;
        let mut q: Option<u8> = None;
        let mut close = None;
        for (idx, &ch) in b[open..].iter().enumerate() {
            match ch {
                b'"' | b'\'' if q.is_none() => q = Some(ch),
                c if Some(c) == q => q = None,
                b'{' if q.is_none() => depth += 1,
                b'}' if q.is_none() => {
                    depth -= 1;
                    if depth == 0 {
                        close = Some(open + idx);
                        break;
                    }
                }
                _ => {}
            }
        }
        let Some(close) = close else {
            errors.push(Diagnostic::error("CSS: `}` fehlt").at(file, sel_line));
            break;
        };
        let body = &src[open + 1..close];
        let decls = parse_decls(body, line);
        line += body.matches('\n').count();
        pos = close + 1;
        for sel in sel_text.split(',') {
            match parse_selector(sel.trim()) {
                Ok(selector) => rules.push(Rule { selector, decls: decls.clone(), line: sel_line }),
                Err(msg) => errors.push(Diagnostic::error(msg).at(file, sel_line)),
            }
        }
    }
    if errors.is_empty() { Ok(rules) } else { Err(errors) }
}

fn strip_comments(src: &str) -> String {
    let mut out = String::with_capacity(src.len());
    let mut rest = src;
    while let Some(start) = rest.find("/*") {
        out.push_str(&rest[..start]);
        let end = rest[start..].find("*/").map_or(rest.len(), |e| start + e + 2);
        out.extend(rest[start..end].chars().filter(|&c| c == '\n'));
        rest = &rest[end..];
    }
    out.push_str(rest);
    out
}

pub fn parse_decls(body: &str, first_line: usize) -> Vec<Decl> {
    let mut decls = vec![];
    let mut line = first_line;
    let mut cur = String::new();
    let mut quote_ch: Option<char> = None;
    let mut depth = 0;
    let mut start_line = line;
    let push = |cur: &mut String, start_line: usize, decls: &mut Vec<Decl>| {
        let text = std::mem::take(cur);
        if let Some((p, v)) = text.split_once(':') {
            let value = v.trim().trim_end_matches("!important").trim().to_string();
            decls.push(Decl { prop: p.trim().to_lowercase(), value, line: start_line });
        }
    };
    for c in body.chars() {
        match c {
            '\n' => {
                line += 1;
                cur.push(' ');
                continue;
            }
            '"' | '\'' if quote_ch.is_none() => quote_ch = Some(c),
            q if Some(q) == quote_ch => quote_ch = None,
            '(' | '{' if quote_ch.is_none() => depth += 1,
            ')' | '}' if quote_ch.is_none() => depth -= 1,
            ';' if quote_ch.is_none() && depth == 0 => {
                push(&mut cur, start_line, &mut decls);
                start_line = line;
                continue;
            }
            _ => {}
        }
        if cur.trim().is_empty() {
            start_line = line;
        }
        cur.push(c);
    }
    if !cur.trim().is_empty() {
        push(&mut cur, start_line, &mut decls);
    }
    decls
}

fn parse_selector(s: &str) -> Result<Selector, String> {
    if let Some(rest) = s.strip_prefix("@page") {
        let pseudo = rest.trim();
        return match pseudo {
            "" => Ok(Selector::Page(None)),
            ":left" | ":right" | ":first" => Ok(Selector::Page(Some(pseudo[1..].to_string()))),
            other => Err(format!("CSS: `@page {other}` wird nicht unterstützt (erlaubt: :left, :right, :first)")),
        };
    }
    let parts: Vec<&str> = s.split_whitespace().collect();
    let unsupported = || format!("CSS: Selektor `{s}` wird nicht unterstützt (erlaubt: element, .klasse, .klasse element, body, @page)");
    let elem = |e: &str| -> Result<String, String> {
        let e = e.to_lowercase();
        if ELEMENTS.contains(&e.as_str()) {
            Ok(e)
        } else {
            let hint = suggest(&e, ELEMENTS.iter().copied()).map(|x| format!(" – meintest du `{x}`?")).unwrap_or_default();
            Err(format!("CSS: unbekanntes Element `{e}`{hint}"))
        }
    };
    match parts.as_slice() {
        [one] if matches!(*one, "body" | "html" | ":root" | "*") => Ok(Selector::Root),
        [one] if one.starts_with('.') => Ok(Selector::Class(one[1..].to_string())),
        [one] => Ok(Selector::Element(elem(one)?)),
        [cls, el] if cls.starts_with('.') => Ok(Selector::ClassElement(cls[1..].to_string(), elem(el)?)),
        _ => Err(unsupported()),
    }
}

// ── Werte ─────────────────────────────────────────────────────────

fn dyn_expr(v: &str) -> Option<Result<String, String>> {
    let t = v.trim();
    if t.starts_with('{') && t.ends_with('}') && t.len() >= 2 {
        // Prüfen, ob die äußerste `{` wirklich erst am Ende schließt
        let mut depth = 0i32;
        for (i, ch) in t.char_indices() {
            match ch {
                '{' => depth += 1,
                '}' => {
                    depth -= 1;
                    if depth == 0 && i + 1 < t.len() {
                        return None;
                    }
                }
                _ => {}
            }
        }
        let inner = t[1..t.len() - 1].trim();
        return Some(crate::expr::translate(inner));
    }
    None
}

pub fn length(v: &str) -> Result<String, String> {
    let v = v.trim();
    if let Some(res) = dyn_expr(v) {
        return res.map(|e| format!("__pp_len_val(({e}))"));
    }
    if v == "0" {
        return Ok("0pt".into());
    }
    if v == "auto" {
        return Ok("auto".into());
    }
    let num_end = v.find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-' || c == '+')).unwrap_or(v.len());
    let (num, unit) = v.split_at(num_end);
    let n: f64 = num.parse().map_err(|_| format!("Länge erwartet, gefunden `{v}`"))?;
    let fmt = |x: f64| {
        let s = format!("{x:.4}");
        let s = s.trim_end_matches('0').trim_end_matches('.');
        if s.is_empty() || s == "-" { "0".to_string() } else { s.to_string() }
    };
    Ok(match unit {
        "px" => format!("{}pt", fmt(n * 0.75)),
        "pt" | "mm" | "cm" | "in" | "em" | "fr" | "%" => format!("{}{unit}", fmt(n)),
        "rem" => format!("{}em", fmt(n)),
        "vw" | "vh" => format!("{}%", fmt(n)),
        "" if n == 0.0 => "0pt".into(),
        "" => return Err(format!("Länge `{v}` braucht eine Einheit (mm, cm, pt, em, %)")),
        other => return Err(format!("unbekannte Einheit `{other}` in `{v}`")),
    })
}

const NAMED_COLORS: &[(&str, &str)] = &[
    ("black", "#000000"),
    ("white", "#ffffff"),
    ("red", "#ff0000"),
    ("green", "#008000"),
    ("blue", "#0000ff"),
    ("gray", "#808080"),
    ("grey", "#808080"),
    ("silver", "#c0c0c0"),
    ("navy", "#000080"),
    ("teal", "#008080"),
    ("orange", "#ffa500"),
    ("yellow", "#ffff00"),
    ("purple", "#800080"),
    ("maroon", "#800000"),
    ("olive", "#808000"),
    ("lime", "#00ff00"),
    ("aqua", "#00ffff"),
    ("fuchsia", "#ff00ff"),
    ("pink", "#ffc0cb"),
    ("brown", "#a52a2a"),
    ("gold", "#ffd700"),
    ("darkgreen", "#006400"),
    ("darkblue", "#00008b"),
    ("darkred", "#8b0000"),
    ("darkgray", "#a9a9a9"),
    ("lightgray", "#d3d3d3"),
    ("whitesmoke", "#f5f5f5"),
    ("beige", "#f5f5dc"),
    ("ivory", "#fffff0"),
    ("tomato", "#ff6347"),
    ("crimson", "#dc143c"),
    ("forestgreen", "#228b22"),
    ("sienna", "#a0522d"),
    ("chocolate", "#d2691e"),
];

pub fn color(v: &str) -> Result<String, String> {
    let v = v.trim();
    if let Some(res) = dyn_expr(v) {
        return res.map(|e| format!("__pp_color_val(({e}))"));
    }
    if v == "transparent" || v == "none" {
        return Ok("none".into());
    }
    if let Some(hex) = v.strip_prefix('#') {
        if matches!(hex.len(), 3 | 4 | 6 | 8) && hex.chars().all(|c| c.is_ascii_hexdigit()) {
            return Ok(format!("rgb({})", quote(v)));
        }
        return Err(format!("ungültige Farbe `{v}`"));
    }
    let lower = v.to_lowercase();
    if let Some(args) = lower.strip_prefix("rgba(").or_else(|| lower.strip_prefix("rgb(")).and_then(|a| a.strip_suffix(')')) {
        let nums: Vec<&str> = args.split([',', ' ', '/']).filter(|s| !s.is_empty()).collect();
        if nums.len() == 3 {
            return Ok(format!("rgb({})", nums.join(", ")));
        }
        if nums.len() == 4 {
            let a: f64 = nums[3].trim_end_matches('%').parse().map_err(|_| format!("ungültige Farbe `{v}`"))?;
            let a = if nums[3].ends_with('%') { a / 100.0 } else { a };
            return Ok(format!("rgb({}, {}, {}, {}%)", nums[0], nums[1], nums[2], (a * 100.0).round()));
        }
    }
    if lower.starts_with("cmyk(") && lower.ends_with(')') {
        return Ok(lower);
    }
    if let Some((_, hex)) = NAMED_COLORS.iter().find(|(n, _)| *n == lower) {
        return Ok(format!("rgb({})", quote(hex)));
    }
    Err(format!("unbekannte Farbe `{v}` (erlaubt: #hex, rgb(), rgba(), cmyk(), Farbnamen)"))
}

/// CSS-`line-height` in Typst-`leading` umrechnen: CSS nennt die ganze Zeilenhöhe,
/// Typst nur den Zusatzabstand über der Zeilenbox (Standard 0.75em).
fn line_height(v: &str) -> Result<String, String> {
    let v = v.trim();
    if v == "normal" {
        return Ok("0.65em".into());
    }
    if let Some(res) = dyn_expr(v) {
        // Dynamische Werte sind – wie in CSS – ein Faktor der Schriftgröße.
        let e = res?;
        return Ok(format!("((({e}) * 1em) - 0.75em)"));
    }
    let (num, percent) = match v.strip_suffix('%') {
        Some(n) => (n.trim(), true),
        None => (v, false),
    };
    if let Ok(n) = num.parse::<f64>() {
        let factor = if percent { n / 100.0 } else { n };
        if !factor.is_finite() || factor < 0.0 {
            return Err(format!("line-height `{v}` muss eine endliche, nicht-negative Zahl sein"));
        }
        return Ok(format!("{:.3}em", (factor - 0.75).max(0.05)));
    }
    Ok(format!("{} - 0.75em", length(v)?))
}

fn sides(v: &str) -> Result<[String; 4], String> {
    let parts: Vec<String> = split_ws_outside_parens(v).iter().map(|s| length(s)).collect::<Result<_, _>>()?;
    Ok(match parts.as_slice() {
        [a] => [a.clone(), a.clone(), a.clone(), a.clone()],
        [a, b] => [a.clone(), b.clone(), a.clone(), b.clone()],
        [a, b, c] => [a.clone(), b.clone(), c.clone(), b.clone()],
        [a, b, c, d] => [a.clone(), b.clone(), c.clone(), d.clone()],
        _ => return Err(format!("1 bis 4 Werte erwartet, gefunden `{v}`")),
    })
}

fn stroke(v: &str) -> Result<String, String> {
    let v = v.trim();
    if v == "none" || v == "0" {
        return Ok("none".into());
    }
    let mut thickness = None;
    let mut paint = None;
    let mut dash = None;
    for tok in split_ws_outside_parens(v) {
        match tok.as_str() {
            "solid" => {}
            "dashed" => dash = Some("\"dashed\""),
            "dotted" => dash = Some("\"dotted\""),
            "none" => return Ok("none".into()),
            t if t.starts_with(|c: char| c.is_ascii_digit()) => thickness = Some(length(t)?),
            t => paint = Some(color(t)?),
        }
    }
    let mut parts = vec![];
    parts.push(format!("thickness: {}", thickness.unwrap_or_else(|| "1pt".into())));
    parts.push(format!("paint: {}", paint.unwrap_or_else(|| "black".into())));
    if let Some(d) = dash {
        parts.push(format!("dash: {d}"));
    }
    Ok(format!("({})", parts.join(", ")))
}

fn split_ws_outside_parens(v: &str) -> Vec<String> {
    let mut out = vec![];
    let mut cur = String::new();
    let mut depth = 0i32;
    for c in v.chars() {
        match c {
            '(' | '{' => depth += 1,
            ')' | '}' => depth -= 1,
            c if c.is_whitespace() && depth == 0 => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
                continue;
            }
            _ => {}
        }
        cur.push(c);
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

fn url(v: &str) -> Option<String> {
    let v = v.trim();
    let inner = v.strip_prefix("url(")?.strip_suffix(')')?;
    Some(inner.trim().trim_matches(['"', '\'']).to_string())
}

fn font_family(v: &str) -> String {
    let fonts: Vec<String> = v
        .split(',')
        .map(|f| f.trim().trim_matches(['"', '\'']))
        .filter_map(|f| match f {
            "serif" => Some("Libertinus Serif".to_string()),
            "monospace" => Some("DejaVu Sans Mono".to_string()),
            "sans-serif" | "system-ui" | "ui-sans-serif" => Some("Atkinson Hyperlegible".to_string()),
            "cursive" | "fantasy" => None,
            "" => None,
            f => Some(f.to_string()),
        })
        .collect();
    match fonts.as_slice() {
        [one] => quote(one),
        many => format!("({})", many.iter().map(|f| quote(f)).collect::<Vec<_>>().join(", ")),
    }
}

/// Obergrenze für `repeat(N, …)`: ohne Limit würde ein einziger CSS-Wert
/// Millionen Spalten materialisieren (OOM/DoS).
const MAX_REPEAT: usize = 256;

fn track_cols(v: &str) -> Result<String, String> {
    let mut cols = vec![];
    for tok in split_ws_outside_parens(v) {
        if let Some(args) = tok.strip_prefix("repeat(").and_then(|a| a.strip_suffix(')')) {
            let (n, what) = args.split_once(',').ok_or("repeat(anzahl, breite) erwartet")?;
            let n: usize = n.trim().parse().map_err(|_| "repeat: Anzahl erwartet".to_string())?;
            if n == 0 {
                return Err("repeat: Anzahl muss mindestens 1 sein".into());
            }
            if n > MAX_REPEAT {
                return Err(format!("repeat: höchstens {MAX_REPEAT} Wiederholungen erlaubt, gefunden `{n}`"));
            }
            let w = length(what.trim())?;
            cols.extend(std::iter::repeat_n(w, n));
        } else if tok == "auto" {
            cols.push("auto".into());
        } else {
            cols.push(length(&tok)?);
        }
    }
    Ok(match cols.len() {
        0 => return Err("mindestens eine Spalte erwartet".into()),
        1 => format!("({},)", cols[0]),
        _ => format!("({})", cols.join(", ")),
    })
}

// ── Gesammelte Wirkung einer Deklarationsliste ─────────────────────

#[derive(Debug, Clone, Default)]
pub struct Styled {
    pub text: Vec<(String, String)>,
    pub par: Vec<(String, String)>,
    pub align: Option<String>,
    pub block: Vec<(String, String)>,
    pub margin: Option<[String; 4]>,
    pub center_block: bool,
    pub wrappers: Vec<Wrapper>,
    pub display: Display,
    pub grid_columns: Option<String>,
    pub row_gap: Option<String>,
    pub col_gap: Option<String>,
    pub justify: Option<String>,
    pub align_items: Option<String>,
    pub flex_column: bool,
    pub position: Option<Position>,
    pub break_before: Option<String>,
    pub break_after: Option<String>,
    pub columns: Option<(String, Option<String>)>,
    pub pre_line: bool,
    pub background_image: Option<(String, String)>,
    pub colspan: Option<String>,
    pub rowspan: Option<String>,
    pub width: Option<String>,
    pub height: Option<String>,
    /// `@page`-Argumente
    pub page: Vec<(String, String)>,
    pub page_margin: Option<[String; 4]>,
    pub page_background_image: Option<(String, String)>,
    pub page_hide_header: bool,
    pub page_hide_footer: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Wrapper {
    Upper,
    Lower,
    Underline,
    Strike,
    Overline,
    SmallCaps,
    Rotate(String),
    Scale(String),
    Hide,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub enum Display {
    #[default]
    Default,
    Block,
    Inline,
    Grid,
    Flex,
    None,
}

#[derive(Debug, Clone, Default)]
pub struct Position {
    pub fixed: bool,
    pub top: Option<String>,
    pub left: Option<String>,
    pub right: Option<String>,
    pub bottom: Option<String>,
}

pub const PROPERTIES: &[&str] = &[
    "font-family", "font-size", "font-weight", "font-style", "font-variant", "color", "letter-spacing", "word-spacing", "line-height",
    "text-align", "text-transform", "text-decoration", "text-indent", "hyphens", "white-space", "lang", "background", "background-color",
    "background-image", "background-size", "border", "border-top", "border-right", "border-bottom", "border-left", "border-radius",
    "padding", "padding-top", "padding-right", "padding-bottom", "padding-left", "margin", "margin-top", "margin-right", "margin-bottom",
    "margin-left", "width", "height", "min-height", "display", "grid-template-columns", "gap", "row-gap", "column-gap", "justify-content",
    "align-items", "flex-direction", "position", "top", "left", "right", "bottom", "transform", "break-before", "break-after",
    "break-inside", "page-break-before", "page-break-after", "page-break-inside", "columns", "column-count", "grid-column", "grid-row",
    "size", "opacity", "visibility",
];

/// Deklarationen auswerten. `url_base` löst `url(…)` relativ zur Datei auf.
pub fn compute(decls: &[Decl], file: &str, vars: &Vars, resolve_url: &dyn Fn(&str) -> Result<String, String>) -> Result<Styled, Vec<Diagnostic>> {
    let mut s = Styled::default();
    let mut errors = vec![];
    let mut padding: [Option<String>; 4] = Default::default();
    let mut margin: [Option<String>; 4] = Default::default();
    let mut border: [Option<String>; 4] = Default::default();
    let mut bg_size = "cover".to_string();
    let has_local_vars = decls.iter().any(|d| d.prop.starts_with("--"));
    let local_vars;
    let active_vars = if has_local_vars {
        local_vars = {
            let mut v = vars.clone();
            collect_vars(decls, &mut v);
            v
        };
        &local_vars
    } else {
        vars
    };
    for d in decls {
        if d.prop.starts_with("--") {
            continue;
        }
        let resolved = match resolve_vars(&d.value, active_vars) {
            Ok(v) => v,
            Err(msg) => {
                errors.push(Diagnostic::error(msg).at(file, d.line));
                continue;
            }
        };
        let v = resolved.as_str();
        let r: Result<(), String> = (|| {
            match d.prop.as_str() {
                "font-family" => s.text.push(("font".into(), font_family(v))),
                "font-size" => {
                    let size = match v {
                        "xx-small" => "0.6em".into(),
                        "x-small" => "0.75em".into(),
                        "small" | "smaller" => "0.85em".into(),
                        "medium" => "1em".into(),
                        "large" | "larger" => "1.2em".into(),
                        "x-large" => "1.5em".into(),
                        "xx-large" => "2em".into(),
                        "xxx-large" => "3em".into(),
                        _ => length(v)?,
                    };
                    s.text.push(("size".into(), size));
                }
                "font-weight" => {
                    let w = match v {
                        "normal" => "\"regular\"".to_string(),
                        "bold" | "bolder" => "\"bold\"".to_string(),
                        "lighter" => "\"light\"".to_string(),
                        n if n.parse::<u16>().is_ok() => n.to_string(),
                        _ => return Err(format!("font-weight `{v}` unbekannt")),
                    };
                    s.text.push(("weight".into(), w));
                }
                "font-style" => s.text.push((
                    "style".into(),
                    match v {
                        "italic" => "\"italic\"".into(),
                        "oblique" => "\"oblique\"".into(),
                        "normal" => "\"normal\"".into(),
                        _ => return Err(format!("font-style `{v}` unbekannt")),
                    },
                )),
                "font-variant" => match v {
                    "small-caps" => s.wrappers.push(Wrapper::SmallCaps),
                    "normal" => {}
                    _ => return Err(format!("font-variant `{v}` unbekannt (erlaubt: small-caps)")),
                },
                "color" => s.text.push(("fill".into(), color(v)?)),
                "letter-spacing" => s.text.push(("tracking".into(), if v == "normal" { "0pt".into() } else { length(v)? })),
                "word-spacing" => s.text.push(("spacing".into(), if v == "normal" { "100%".into() } else { format!("100% + {}", length(v)?) })),
                "line-height" => s.par.push(("leading".into(), line_height(v)?)),
                "text-align" => match v {
                    "justify" => {
                        s.par.push(("justify".into(), "true".into()));
                        s.align = Some("left".into());
                    }
                    "left" | "start" => {
                        s.par.push(("justify".into(), "false".into()));
                        s.align = Some("left".into());
                    }
                    "right" | "end" => {
                        s.par.push(("justify".into(), "false".into()));
                        s.align = Some("right".into());
                    }
                    "center" => {
                        s.par.push(("justify".into(), "false".into()));
                        s.align = Some("center".into());
                    }
                    _ => return Err(format!("text-align `{v}` unbekannt")),
                },
                "text-transform" => match v {
                    "uppercase" => s.wrappers.push(Wrapper::Upper),
                    "lowercase" => s.wrappers.push(Wrapper::Lower),
                    "none" => {}
                    _ => return Err(format!("text-transform `{v}` unbekannt (erlaubt: uppercase, lowercase)")),
                },
                "text-decoration" => {
                    for t in v.split_whitespace() {
                        match t {
                            "underline" => s.wrappers.push(Wrapper::Underline),
                            "line-through" => s.wrappers.push(Wrapper::Strike),
                            "overline" => s.wrappers.push(Wrapper::Overline),
                            "none" => {}
                            _ => return Err(format!("text-decoration `{t}` unbekannt")),
                        }
                    }
                }
                "text-indent" => s.par.push(("first-line-indent".into(), length(v)?)),
                "hyphens" => s.text.push(("hyphenate".into(), (v == "auto").to_string())),
                "white-space" => match v {
                    "pre-line" | "pre-wrap" | "pre" => s.pre_line = true,
                    "normal" => s.pre_line = false,
                    "nowrap" => s.display = Display::Inline,
                    _ => return Err(format!("white-space `{v}` unbekannt")),
                },
                "lang" => s.text.push(("lang".into(), quote(v.trim_matches(['"', '\''])))),
                "background" | "background-color" | "background-image" => {
                    let mut rest = vec![];
                    for tok in split_ws_outside_parens(v) {
                        if let Some(u) = url(&tok) {
                            s.background_image = Some((resolve_url(&u)?, bg_size.clone()));
                        } else if matches!(tok.as_str(), "cover" | "contain" | "center" | "no-repeat") {
                            if tok == "cover" || tok == "contain" {
                                bg_size = tok.clone();
                                if let Some(bg) = s.background_image.as_mut() {
                                    bg.1 = tok.clone();
                                }
                            }
                        } else {
                            rest.push(tok);
                        }
                    }
                    if !rest.is_empty() {
                        s.block.push(("fill".into(), color(&rest.join(" "))?));
                    }
                }
                "background-size" => {
                    bg_size = v.to_string();
                    if let Some(bg) = s.background_image.as_mut() {
                        bg.1 = v.to_string();
                    }
                }
                "border" => {
                    let st = stroke(v)?;
                    border = [Some(st.clone()), Some(st.clone()), Some(st.clone()), Some(st)];
                }
                "border-top" => border[0] = Some(stroke(v)?),
                "border-right" => border[1] = Some(stroke(v)?),
                "border-bottom" => border[2] = Some(stroke(v)?),
                "border-left" => border[3] = Some(stroke(v)?),
                "border-radius" => {
                    let parts: Vec<String> = split_ws_outside_parens(v).iter().map(|s| length(s)).collect::<Result<_, _>>()?;
                    let r = match parts.as_slice() {
                        [a] => a.clone(),
                        [a, b] => format!("(top-left: {a}, top-right: {b}, bottom-right: {a}, bottom-left: {b})"),
                        [a, b, c] => format!("(top-left: {a}, top-right: {b}, bottom-right: {c}, bottom-left: {b})"),
                        [a, b, c, d] => format!("(top-left: {a}, top-right: {b}, bottom-right: {c}, bottom-left: {d})"),
                        _ => return Err(format!("border-radius: 1 bis 4 Werte, gefunden `{v}`")),
                    };
                    s.block.push(("radius".into(), r));
                }
                "padding" => padding = sides(v)?.map(Some),
                "padding-top" => padding[0] = Some(length(v)?),
                "padding-right" => padding[1] = Some(length(v)?),
                "padding-bottom" => padding[2] = Some(length(v)?),
                "padding-left" => padding[3] = Some(length(v)?),
                "margin" => {
                    // `{…}`-Ausdrücke dürfen Leerzeichen enthalten, deshalb nicht an Whitespace trennen.
                    let parts = split_ws_outside_parens(v);
                    // `auto` zentriert den Block horizontal; Typst-Ränder kennen kein `auto`.
                    if parts.iter().any(|p| p == "auto") {
                        s.center_block = true;
                        let replaced: Vec<&str> = parts.iter().map(|p| if p == "auto" { "0" } else { p.as_str() }).collect();
                        margin = sides(&replaced.join(" "))?.map(Some);
                    } else {
                        margin = sides(v)?.map(Some);
                    }
                }
                "margin-top" => margin[0] = Some(length(v)?),
                "margin-right" => margin[1] = Some(length(v)?),
                "margin-bottom" => margin[2] = Some(length(v)?),
                "margin-left" => margin[3] = Some(length(v)?),
                "width" => s.width = Some(length(v)?),
                "height" | "min-height" => s.height = Some(length(v)?),
                "display" => {
                    s.display = match v {
                        "block" => Display::Block,
                        "inline" | "inline-block" => Display::Inline,
                        "grid" => Display::Grid,
                        "flex" | "inline-flex" => Display::Flex,
                        "none" => Display::None,
                        _ => return Err(format!("display `{v}` unbekannt (erlaubt: block, inline, grid, flex, none)")),
                    }
                }
                "grid-template-columns" => s.grid_columns = Some(track_cols(v)?),
                "gap" => {
                    let parts = split_ws_outside_parens(v);
                    match parts.as_slice() {
                        [a] => {
                            s.row_gap = Some(length(a)?);
                            s.col_gap = Some(length(a)?);
                        }
                        [a, b] => {
                            s.row_gap = Some(length(a)?);
                            s.col_gap = Some(length(b)?);
                        }
                        _ => return Err(format!("gap: 1 oder 2 Werte erwartet, gefunden `{v}`")),
                    }
                }
                "row-gap" => s.row_gap = Some(length(v)?),
                "column-gap" => {
                    s.col_gap = Some(length(v)?);
                    if let Some(c) = s.columns.as_mut() {
                        c.1 = Some(length(v)?);
                    }
                }
                "justify-content" => {
                    s.justify = Some(match v {
                        "flex-start" | "start" | "left" | "normal" => "start",
                        "center" => "center",
                        "flex-end" | "end" | "right" => "end",
                        "space-between" => "between",
                        "space-around" | "space-evenly" => "around",
                        _ => return Err(format!("justify-content `{v}` unbekannt")),
                    }
                    .into())
                }
                "align-items" => {
                    s.align_items = Some(match v {
                        "flex-start" | "start" | "normal" | "stretch" => "top",
                        "center" => "horizon",
                        "flex-end" | "end" => "bottom",
                        "baseline" => "top",
                        _ => return Err(format!("align-items `{v}` unbekannt")),
                    }
                    .into())
                }
                "flex-direction" => s.flex_column = matches!(v, "column" | "column-reverse"),
                "position" => match v {
                    "absolute" => s.position.get_or_insert_with(Position::default).fixed = false,
                    "fixed" => s.position.get_or_insert_with(Position::default).fixed = true,
                    "static" | "relative" => {}
                    _ => return Err(format!("position `{v}` unbekannt (erlaubt: absolute, fixed)")),
                },
                "top" => s.position.get_or_insert_with(Position::default).top = Some(length(v)?),
                "left" => s.position.get_or_insert_with(Position::default).left = Some(length(v)?),
                "right" => s.position.get_or_insert_with(Position::default).right = Some(length(v)?),
                "bottom" => s.position.get_or_insert_with(Position::default).bottom = Some(length(v)?),
                "transform" => {
                    for tok in split_ws_outside_parens(v) {
                        if let Some(a) = tok.strip_prefix("rotate(").and_then(|a| a.strip_suffix(')')) {
                            s.wrappers.push(Wrapper::Rotate(a.trim().to_string()));
                        } else if let Some(a) = tok.strip_prefix("scale(").and_then(|a| a.strip_suffix(')')) {
                            let f: f64 = a.trim().parse().map_err(|_| "scale(zahl) erwartet".to_string())?;
                            s.wrappers.push(Wrapper::Scale(format!("{}%", (f * 100.0).round())));
                        } else if tok != "none" {
                            return Err(format!("transform `{tok}` unbekannt (erlaubt: rotate(), scale())"));
                        }
                    }
                }
                "break-before" | "page-break-before" => s.break_before = page_break(v)?,
                "break-after" | "page-break-after" => s.break_after = page_break(v)?,
                "break-inside" | "page-break-inside" => {
                    if v == "avoid" {
                        s.block.push(("breakable".into(), "false".into()));
                    }
                }
                "columns" | "column-count" => {
                    let n = v.split_whitespace().next().unwrap_or("1");
                    let n: u32 = n.parse().map_err(|_| format!("columns: Anzahl erwartet, gefunden `{v}`"))?;
                    s.columns = Some((n.to_string(), s.col_gap.clone()));
                }
                "grid-column" => s.colspan = Some(span(v)?),
                "grid-row" => s.rowspan = Some(span(v)?),
                "visibility" => {
                    if v == "hidden" {
                        s.wrappers.push(Wrapper::Hide);
                    }
                }
                "size" => {
                    let parts = split_ws_outside_parens(v);
                    let landscape = parts.iter().any(|p| p == "landscape");
                    let dims: Vec<&str> = parts.iter().map(String::as_str).filter(|p| !matches!(*p, "landscape" | "portrait")).collect();
                    match dims.as_slice() {
                        [paper] if paper.chars().next().is_some_and(|c| c.is_alphabetic()) => {
                            let lower = paper.to_lowercase();
                            if matches!(lower.as_str(), "din-lang" | "dl") {
                                s.page.push(("width".into(), "99mm".into()));
                                s.page.push(("height".into(), "210mm".into()));
                            } else {
                                s.page.push(("paper".into(), quote(&paper_name(paper)?)));
                            }
                        }
                        [w, h] => {
                            s.page.push(("width".into(), length(w)?));
                            s.page.push(("height".into(), length(h)?));
                        }
                        _ => return Err(format!("size `{v}` unbekannt (z. B. A4, A5 landscape, 210mm 297mm)")),
                    }
                    if landscape {
                        s.page.push(("flipped".into(), "true".into()));
                    }
                }
                "opacity" => return Err("opacity wird (noch) nicht unterstützt – nutze rgba()-Farben".into()),
                other => {
                    let hint = suggest(other, PROPERTIES.iter().copied()).map(|x| format!(" – meintest du `{x}`?")).unwrap_or_default();
                    return Err(format!("unbekannte CSS-Eigenschaft `{other}`{hint}"));
                }
            }
            Ok(())
        })();
        if let Err(msg) = r {
            errors.push(Diagnostic::error(msg).at(file, d.line));
        }
    }
    if padding.iter().any(Option::is_some) {
        s.block.push(("inset".into(), side_dict(&padding)));
    }
    if border.iter().any(Option::is_some) {
        if border.iter().all(|b| b == &border[0]) {
            s.block.push(("stroke".into(), border[0].clone().unwrap_or_default()));
        } else {
            s.block.push(("stroke".into(), side_dict(&border)));
        }
    }
    if margin.iter().any(Option::is_some) {
        s.margin = Some(margin.map(|m| m.unwrap_or_else(|| "0pt".into())));
    }
    if errors.is_empty() { Ok(s) } else { Err(errors) }
}

fn side_dict(sides: &[Option<String>; 4]) -> String {
    let names = ["top", "right", "bottom", "left"];
    let parts: Vec<String> = sides.iter().zip(names).filter_map(|(v, n)| v.as_ref().map(|v| format!("{n}: {v}"))).collect();
    format!("({})", parts.join(", "))
}

fn page_break(v: &str) -> Result<Option<String>, String> {
    Ok(match v {
        "page" | "always" => Some("page".into()),
        "left" => Some("even".into()),
        "right" | "recto" => Some("odd".into()),
        "auto" | "avoid" => None,
        _ => return Err(format!("break `{v}` unbekannt (erlaubt: page, left, right, auto)")),
    })
}

fn span(v: &str) -> Result<String, String> {
    v.trim()
        .strip_prefix("span")
        .and_then(|n| n.trim().parse::<u32>().ok())
        .map(|n| n.to_string())
        .ok_or_else(|| format!("`span N` erwartet, gefunden `{v}`"))
}

fn paper_name(p: &str) -> Result<String, String> {
    match p.to_lowercase().as_str() {
        // B4/B5 gibt es in Typst nur als ISO-Format (`b4` wäre nicht auflösbar).
        "b4" => Ok("iso-b4".into()),
        "b5" => Ok("iso-b5".into()),
        lower @ ("a0" | "a1" | "a2" | "a3" | "a4" | "a5" | "a6" | "a7") => Ok(lower.into()),
        // US-Formate brauchen das `us-`-Präfix; DL wird schon als eigenes Maß behandelt.
        "letter" => Ok("us-letter".into()),
        "legal" => Ok("us-legal".into()),
        _ => Err(format!("Papierformat `{p}` unbekannt (z. B. A4, A5, A3, B4, B5, letter, legal, DL)")),
    }
}

/// `@page`-Deklarationen auswerten.
pub fn compute_page(decls: &[Decl], file: &str, vars: &Vars, resolve_url: &dyn Fn(&str) -> Result<String, String>) -> Result<Styled, Vec<Diagnostic>> {
    let mut s = Styled::default();
    let mut errors = vec![];
    for d in decls {
        if d.prop.starts_with("--") {
            continue;
        }
        let resolved = match resolve_vars(&d.value, vars) {
            Ok(v) => v,
            Err(msg) => {
                errors.push(Diagnostic::error(msg).at(file, d.line));
                continue;
            }
        };
        let v = resolved.as_str();
        let resolved_decl = Decl { prop: d.prop.clone(), value: resolved.clone(), line: d.line };
        let r: Result<(), String> = (|| {
            match d.prop.as_str() {
                "size" | "opacity" => {
                    let sub = compute(std::slice::from_ref(&resolved_decl), file, vars, resolve_url).map_err(|e| e[0].message.clone())?;
                    s.page.extend(sub.page);
                }
                "margin" => s.page_margin = Some(sides(v)?),
                "margin-top" => s.page_margin.get_or_insert_with(|| ["auto".into(), "auto".into(), "auto".into(), "auto".into()])[0] = length(v)?,
                "margin-right" => s.page_margin.get_or_insert_with(|| ["auto".into(), "auto".into(), "auto".into(), "auto".into()])[1] = length(v)?,
                "margin-bottom" => s.page_margin.get_or_insert_with(|| ["auto".into(), "auto".into(), "auto".into(), "auto".into()])[2] = length(v)?,
                "margin-left" => s.page_margin.get_or_insert_with(|| ["auto".into(), "auto".into(), "auto".into(), "auto".into()])[3] = length(v)?,
                "background" | "background-color" | "background-image" => {
                    let mut rest = vec![];
                    let mut size = "cover".to_string();
                    for tok in split_ws_outside_parens(v) {
                        if let Some(u) = url(&tok) {
                            s.page_background_image = Some((resolve_url(&u)?, size.clone()));
                        } else if tok == "cover" || tok == "contain" {
                            size = tok.clone();
                            if let Some(bg) = s.page_background_image.as_mut() {
                                bg.1 = tok;
                            }
                        } else if !matches!(tok.as_str(), "center" | "no-repeat") {
                            rest.push(tok);
                        }
                    }
                    if !rest.is_empty() {
                        s.page.push(("fill".into(), color(&rest.join(" "))?));
                    }
                }
                "header" if v == "none" => s.page_hide_header = true,
                "footer" if v == "none" => s.page_hide_footer = true,
                "bleed" | "marks" => return Err(format!("`{}` (Anschnitt/Schnittmarken) kommt in einer späteren Version", d.prop)),
                other => return Err(format!("`{other}` ist in @page nicht erlaubt (erlaubt: size, margin, background, header: none, footer: none)")),
            }
            Ok(())
        })();
        if let Err(msg) = r {
            errors.push(Diagnostic::error(msg).at(file, d.line));
        }
    }
    if errors.is_empty() { Ok(s) } else { Err(errors) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn werte() {
        assert_eq!(length("12px").unwrap(), "9pt");
        assert_eq!(length("2.5cm").unwrap(), "2.5cm");
        assert_eq!(color("#fff").unwrap(), "rgb(\"#fff\")");
        assert_eq!(color("rgb(10, 20, 30)").unwrap(), "rgb(10, 20, 30)");
        assert!(color("blau").is_err());
    }

    #[test]
    fn selektoren_und_decls() {
        let rules = parse_sheet(".bescheid { text-align: center; font-size: 18pt }\n@page { size: A4 }", 1, "x").unwrap();
        assert_eq!(rules.len(), 2);
        assert_eq!(rules[0].selector, Selector::Class("bescheid".into()));
        assert_eq!(rules[0].decls.len(), 2);
        assert_eq!(rules[1].selector, Selector::Page(None));
    }

    #[test]
    fn css_variablen() {
        let mut vars = default_vars();
        vars.insert("--brand".into(), "#0f766e".into());
        assert_eq!(resolve_vars("1pt solid var(--brand)", &vars).unwrap(), "1pt solid #0f766e");
        assert_eq!(resolve_vars("var(--fehlt, var(--accent))", &vars).unwrap(), "#1d4e89");
        assert!(resolve_vars("var(--fehlt)", &vars).is_err());
        let decls = parse_decls("--local: #123456; color: var(--local); border-radius: var(--radius);", 1);
        let styled = compute(&decls, "test.prs", &vars, &|_| Ok(String::new())).unwrap();
        assert!(styled.text.iter().any(|(k, v)| k == "fill" && v == "rgb(\"#123456\")"));
    }

    #[test]
    fn dynamische_werte_und_page_first() {
        let sheet = parse_sheet(
            "@page { size: {297mm if landscape else 210mm} {210mm if landscape else 297mm}; margin: {m}; }\n@page :first { header: none; footer: none; }",
            1,
            "a4.prs",
        )
        .unwrap();
        assert_eq!(sheet.len(), 2);
        let vars = default_vars();
        let p0 = compute_page(&sheet[0].decls, "a4.prs", &vars, &|_| Ok(String::new())).unwrap();
        assert!(p0.page.iter().any(|(k, v)| k == "width" && v.contains("__pp_len_val")));
        assert!(p0.page_margin.is_some());
        let p1 = compute_page(&sheet[1].decls, "a4.prs", &vars, &|_| Ok(String::new())).unwrap();
        assert!(p1.page_hide_header && p1.page_hide_footer);

        // Zyklus-Erkennung bei CSS-Variablen
        let mut cyc = default_vars();
        cyc.insert("--a".into(), "var(--b)".into());
        cyc.insert("--b".into(), "var(--a)".into());
        assert!(resolve_vars("var(--a)", &cyc).unwrap_err().contains("Kreis"));
    }
}
