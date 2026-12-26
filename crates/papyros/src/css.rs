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

/// `url(…)` in Deklarationen absolut machen (relativ zu `dir`): globale `.css`-Dateien
/// sollen Bilder relativ zu ihrer eigenen Datei finden, nicht zum Dokument.
pub fn absolutize_urls(decls: &mut [Decl], dir: &str) {
    for d in decls.iter_mut() {
        if !d.value.contains("url(") {
            continue;
        }
        let src = d.value.clone();
        let mut out = String::with_capacity(src.len());
        let mut rest = src.as_str();
        while let Some(pos) = rest.find("url(") {
            out.push_str(&rest[..pos]);
            let after = &rest[pos + 4..];
            let Some(end) = after.find(')') else {
                out.push_str(&rest[pos..]);
                rest = "";
                break;
            };
            let inner = after[..end].trim().trim_matches(['"', '\'']);
            if inner.is_empty() || inner.starts_with('/') || inner.starts_with("data:") || inner.contains("://") {
                out.push_str(&rest[pos..pos + 4 + end + 1]);
            } else {
                out.push_str(&format!("url(\"{}\")", crate::compiler::join(dir, inner)));
            }
            rest = &after[end + 1..];
        }
        out.push_str(rest);
        d.value = out;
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
            return Err("unclosed `var(` (missing `)`)".into());
        };
        let inner = after[..end].trim();
        let (name, fallback) = match inner.find(',') {
            Some(c) => (inner[..c].trim(), Some(inner[c + 1..].trim())),
            None => (inner, None),
        };
        if !name.starts_with("--") {
            return Err(format!("CSS variables must start with `--`, found `{name}`"));
        }
        let resolved = if let Some(val) = vars.get(name) {
            resolve_vars_depth(val, vars, depth + 1)?
        } else if let Some(fb) = fallback {
            resolve_vars_depth(fb, vars, depth + 1)?
        } else {
            let hint = suggest(name, vars.keys().map(String::as_str)).map(|s| format!(" – did you mean `{s}`?")).unwrap_or_default();
            return Err(format!("undefined CSS variable `{name}`{hint}"));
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
    "h1", "h2", "h3", "h4", "h5", "h6", "p", "strong", "b", "em", "i", "a", "code", "pre", "table", "thead", "tbody", "tfoot", "tr", "th", "td", "li", "ul", "ol", "blockquote",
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
                errors.push(Diagnostic::error("CSS: expected `{`").at(file, line));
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
            errors.push(Diagnostic::error("CSS: missing `}`").at(file, sel_line));
            break;
        };
        let body = &src[open + 1..close];
        let decls = parse_decls_checked(body, line, file, &mut errors);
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
    // `/*` in einer Zeichenkette ist Text, kein Kommentar. Das Ende wird erst ab
    // dem dritten Zeichen gesucht: `/*/` ist – wie in CSS – ein *offener* Kommentar.
    let mut out = String::with_capacity(src.len());
    let mut copied = 0;
    let mut quote: Option<char> = None;
    let mut iter = src.char_indices().peekable();
    while let Some((i, c)) = iter.next() {
        match c {
            '"' | '\'' if quote.is_none() => quote = Some(c),
            q if Some(q) == quote => quote = None,
            '/' if quote.is_none() && src[i..].starts_with("/*") => {
                out.push_str(&src[copied..i]);
                let end = src[i + 2..].find("*/").map_or(src.len(), |e| i + 2 + e + 2);
                out.extend(src[i..end].chars().filter(|&c| c == '\n'));
                copied = end;
                while iter.peek().is_some_and(|(j, _)| *j < end) {
                    iter.next();
                }
            }
            _ => {}
        }
    }
    out.push_str(&src[copied..]);
    out
}

pub fn parse_decls(body: &str, first_line: usize) -> Vec<Decl> {
    let mut ignored = vec![];
    parse_decls_checked(body, first_line, "", &mut ignored)
}

/// Wie [`parse_decls`], meldet aber Deklarationen, die sich nicht lesen lassen
/// (fehlendes `:` oder fehlendes `;` zwischen zwei Eigenschaften) – bisher
/// verschwanden sie still.
pub fn parse_decls_checked(body: &str, first_line: usize, file: &str, errors: &mut Vec<Diagnostic>) -> Vec<Decl> {
    let mut decls = vec![];
    let mut line = first_line;
    let mut cur = String::new();
    let mut quote_ch: Option<char> = None;
    let mut depth = 0;
    let mut start_line = line;
    let push = |cur: &mut String, start_line: usize, decls: &mut Vec<Decl>, errors: &mut Vec<Diagnostic>| {
        let text = std::mem::take(cur);
        let text = text.trim().to_string();
        if text.is_empty() {
            return;
        }
        let Some((p, v)) = text.split_once(':') else {
            errors.push(
                Diagnostic::error(format!("CSS: missing `:` in `{text}`"))
                    .at(file, start_line)
                    .hint("each declaration must have the form `property: value;`"),
            );
            return;
        };
        if let Some((first, next)) = missing_semicolon(v) {
            errors.push(
                Diagnostic::error(format!("CSS: missing `;` between `{}: {first}` and `{next}`", p.trim()))
                    .at(file, start_line)
                    .hint("separate declarations with `;` – otherwise the remainder is parsed as a single value"),
            );
        }
        let value = v.trim().trim_end_matches("!important").trim().to_string();
        decls.push(Decl { prop: p.trim().to_lowercase(), value, line: start_line });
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
                push(&mut cur, start_line, &mut decls, errors);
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
        push(&mut cur, start_line, &mut decls, errors);
    }
    decls
}

/// Sieht der Wert wie eine weitere Deklaration aus (`color: red background: blue`)?
/// Dann fehlt das `;` dazwischen. Liefert (bisheriger Wert, nächste Deklaration).
fn missing_semicolon(value: &str) -> Option<(&str, &str)> {
    let b = value.as_bytes();
    let mut depth = 0i32;
    let mut quote: Option<u8> = None;
    for i in 0..b.len() {
        let c = b[i];
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), _) => {}
            (None, b'"' | b'\'') => quote = Some(c),
            (None, b'(' | b'{') => depth += 1,
            (None, b')' | b'}') => depth -= 1,
            // `name:` mitten im Wert – nur außerhalb von Klammern (z. B. `url(http://…)`).
            (None, b':') if depth == 0 => {
                let mut j = i;
                while j > 0 && (b[j - 1].is_ascii_alphanumeric() || b[j - 1] == b'-' || b[j - 1] == b'_') {
                    j -= 1;
                }
                if j < i && j > 0 && b[j - 1].is_ascii_whitespace() {
                    return Some((value[..j].trim_end(), &value[j..]));
                }
            }
            _ => {}
        }
    }
    None
}

fn parse_selector(s: &str) -> Result<Selector, String> {
    if let Some(rest) = s.strip_prefix("@page") {
        let pseudo = rest.trim();
        return match pseudo {
            "" => Ok(Selector::Page(None)),
            ":left" | ":right" | ":first" => Ok(Selector::Page(Some(pseudo[1..].to_string()))),
            other => Err(format!("CSS: `@page {other}` is not supported (allowed: :left, :right, :first)")),
        };
    }
    // Nur `:root` sowie `tr:nth-child(even|odd)` (auch nach `.klasse`) sind erlaubt;
    // alle übrigen Pseudoklassen (wie `:hover`, `:first-child`) bleiben ein klarer Fehler.
    let norm_row_pseudo = |tok: &str| -> Option<&'static str> {
        let low = tok.to_ascii_lowercase();
        let rest = low.strip_prefix("tr:nth-child(")?.strip_suffix(')')?.trim();
        match rest {
            "even" | "2n" => Some("tr:even"),
            "odd" | "2n+1" => Some("tr:odd"),
            _ => None,
        }
    };
    if s != ":root" && s.contains(':') {
        let parts_check: Vec<&str> = s.split_whitespace().collect();
        let ok_pseudo = match parts_check.as_slice() {
            [one] => norm_row_pseudo(one).is_some(),
            [cls, el] if cls.starts_with('.') && !cls.contains(':') => norm_row_pseudo(el).is_some(),
            _ => false,
        };
        if !ok_pseudo {
            return Err(format!("CSS: pseudo-classes are not supported (`{s}`) – allowed: element, .class, .class element, body, @page, tr:nth-child(even|odd)"));
        }
    }
    let parts: Vec<&str> = s.split_whitespace().collect();
    let unsupported = || format!("CSS: selector `{s}` is not supported (allowed: element, .class, .class element, body, @page)");
    let class = |c: &str| -> Result<String, String> {
        let name = c.trim_start_matches('.');
        if name.is_empty() {
            return Err(format!("CSS: `.` without class name in `{s}`"));
        }
        if !name.chars().all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_')) {
            let hint = if name.contains('.') { " – chained classes (`.a.b`) are not supported" } else { "" };
            return Err(format!("CSS: selector `{s}` is not supported{hint} (allowed: element, .class, .class element)"));
        }
        Ok(name.to_string())
    };
    let elem = |e: &str| -> Result<String, String> {
        if let Some(pseudo) = norm_row_pseudo(e) {
            return Ok(pseudo.to_string());
        }
        let e = e.to_lowercase();
        if ELEMENTS.contains(&e.as_str()) {
            Ok(e)
        } else {
            let hint = suggest(&e, ELEMENTS.iter().copied()).map(|x| format!(" – did you mean `{x}`?")).unwrap_or_default();
            Err(format!("CSS: unknown element `{e}`{hint}"))
        }
    };
    match parts.as_slice() {
        [one] if matches!(*one, "body" | "html" | ":root" | "*") => Ok(Selector::Root),
        [one] if one.starts_with('.') => Ok(Selector::Class(class(one)?)),
        [one] => Ok(Selector::Element(elem(one)?)),
        [cls, el] if cls.starts_with('.') => Ok(Selector::ClassElement(class(cls)?, elem(el)?)),
        _ => Err(unsupported()),
    }
}

// ── Werte ─────────────────────────────────────────────────────────

/// Liefert den inneren Ausdruck von `{…}`, falls `v` ein einziger geklammerter Ausdruck ist.
pub(crate) fn dyn_expr_inner(v: &str) -> Option<&str> {
    let t = v.trim();
    if t.starts_with('{') && t.ends_with('}') && t.len() >= 2 {
        // Prüfen, ob die äußerste `{` wirklich erst am Ende schließt – Klammern in
        // Zeichenketten (`{"}" if a else "10mm"}`) zählen dabei nicht.
        let mut depth = 0i32;
        let mut quote: Option<char> = None;
        for (i, ch) in t.char_indices() {
            match ch {
                q if Some(q) == quote => quote = None,
                '"' | '\'' if quote.is_none() => quote = Some(ch),
                '{' if quote.is_none() => depth += 1,
                '}' if quote.is_none() => {
                    depth -= 1;
                    if depth == 0 && i + 1 < t.len() {
                        return None;
                    }
                }
                _ => {}
            }
        }
        return Some(t[1..t.len() - 1].trim());
    }
    None
}

fn dyn_expr(v: &str) -> Option<Result<String, String>> {
    dyn_expr_inner(v).map(crate::expr::translate)
}

/// Zahl für Typst formatieren (ohne überflüssige Nullen).
fn fmt_num(x: f64) -> String {
    let s = format!("{x:.4}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s.is_empty() || s == "-" { "0".to_string() } else { s.to_string() }
}

pub fn length(v: &str) -> Result<String, String> {
    let v = v.trim();
    if let Some(res) = dyn_expr(v) {
        return res.map(|e| format!("__pp_len_val(({e}))"));
    }
    if v == "0" {
        return Ok("0pt".into());
    }
    let (n, unit) = crate::value::parse_length(v).ok_or_else(|| format!("expected length, found `{v}`"))?;
    let fmt = fmt_num;
    Ok(match unit {
        "px" => format!("{}pt", fmt(n * 0.75)),
        "pt" | "mm" | "cm" | "in" | "em" | "fr" | "%" => format!("{}{unit}", fmt(n)),
        "rem" => format!("{}em", fmt(n)),
        "vw" | "vh" => format!("{}%", fmt(n)),
        "" if n == 0.0 => "0pt".into(),
        "" => return Err(format!("length `{v}` requires a unit (mm, cm, pt, em, %)")),
        other => return Err(format!("unknown unit `{other}` in `{v}`")),
    })
}

/// Wie [`length`], erlaubt aber `auto` – CSS kennt das nur bei Breiten, Höhen und Offsets.
pub fn length_auto(v: &str) -> Result<String, String> {
    if v.trim() == "auto" {
        return Ok("auto".into());
    }
    length(v)
}

/// Einzelner `rgb()`-Kanal: nur Zahlen (0–255) oder Prozentwerte (0–100 %).
fn color_channel(t: &str, whole: &str) -> Result<String, String> {
    let t = t.trim();
    let (num, percent) = match t.strip_suffix('%') {
        Some(n) => (n.trim(), true),
        None => (t, false),
    };
    let n: f64 = num.parse().map_err(|_| format!("invalid color `{whole}`"))?;
    let (lo, hi) = if percent { (0.0, 100.0) } else { (0.0, 255.0) };
    if !n.is_finite() || !(lo..=hi).contains(&n) {
        return Err(format!("color channel `{t}` in `{whole}` is outside 0–{hi}"));
    }
    Ok(if percent { format!("{}%", fmt_num(n)) } else { fmt_num(n) })
}

pub fn color(v: &str) -> Result<String, String> {
    let v = v.trim();
    if let Some(res) = dyn_expr(v) {
        return res.map(|e| format!("__pp_color_val(({e}))"));
    }
    if v.eq_ignore_ascii_case("transparent") || v.eq_ignore_ascii_case("none") {
        return Ok("none".into());
    }
    if let Some(hex) = v.strip_prefix('#') {
        if matches!(hex.len(), 3 | 4 | 6 | 8) && hex.chars().all(|c| c.is_ascii_hexdigit()) {
            let zero_alpha = match hex.len() {
                4 => hex.ends_with('0'),
                8 => hex.ends_with("00"),
                _ => false,
            };
            if zero_alpha {
                return Ok("none".into());
            }
            return Ok(format!("std.rgb({})", quote(v)));
        }
        return Err(format!("invalid color `{v}`"));
    }
    let lower = v.to_lowercase();
    if let Some(args) = lower.strip_prefix("rgba(").or_else(|| lower.strip_prefix("rgb(")).and_then(|a| a.strip_suffix(')')) {
        let nums: Vec<&str> = args.split([',', ' ', '/']).filter(|s| !s.is_empty()).collect();
        if nums.len() != 3 && nums.len() != 4 {
            return Err(format!("rgb()/rgba() expects 3 or 4 numbers, found `{v}`"));
        }
        let r = color_channel(nums[0], v)?;
        let g = color_channel(nums[1], v)?;
        let b = color_channel(nums[2], v)?;
        if nums.len() == 3 {
            return Ok(format!("std.rgb({r}, {g}, {b})"));
        }
        let alpha = nums[3];
        let (num, percent) = match alpha.strip_suffix('%') {
            Some(n) => (n.trim(), true),
            None => (alpha, false),
        };
        let a: f64 = num.parse().map_err(|_| format!("invalid alpha value in `{v}`"))?;
        let a = if percent { a / 100.0 } else { a };
        if !a.is_finite() || !(0.0..=1.0).contains(&a) {
            return Err(format!("opacity in `{v}` must be between 0 and 1 (or 0% and 100%)"));
        }
        let pct = (a * 100.0).round();
        if pct == 0.0 {
            return Ok("none".into());
        }
        return Ok(format!("std.rgb({r}, {g}, {b}, {}%)", fmt_num(pct)));
    }
    if let Some(args) = lower.strip_prefix("cmyk(").and_then(|a| a.strip_suffix(')')) {
        let nums: Vec<&str> = args.split([',', ' ', '/']).filter(|s| !s.is_empty()).collect();
        if nums.len() != 4 {
            return Err(format!("cmyk() expects 4 values, found `{v}`"));
        }
        let mut parts = vec![];
        for n in nums {
            let (num, percent) = match n.strip_suffix('%') {
                Some(x) => (x.trim(), true),
                None => (n, false),
            };
            let x: f64 = num.parse().map_err(|_| format!("cmyk(): expected number, found `{n}`"))?;
            let factor = if percent { x / 100.0 } else { x };
            if !factor.is_finite() || !(0.0..=1.0).contains(&factor) {
                return Err(format!("cmyk() value `{n}` must be between 0 and 1 (or 0% and 100%)"));
            }
            parts.push(format!("{}%", fmt_num(factor * 100.0)));
        }
        return Ok(format!("std.cmyk({})", parts.join(", ")));
    }
    if let Some(hex) = crate::value::named_color(&lower) {
        return Ok(format!("std.rgb({})", quote(hex)));
    }
    Err(format!("unknown color `{v}` (allowed: #hex, rgb(), rgba(), cmyk(), named colors)"))
}

/// Statische Farbe als `#rrggbb`/`#rrggbbaa` (bzw. `none`): `__pp_theme` speichert
/// Strings, aus denen `__pp_color` mit `std.rgb(…)` eine Farbe macht – Farbnamen,
/// `rgb()`/`rgba()` und `cmyk()` müssen dafür vorher zu Hex werden.
///
/// `None` = kein statischer Farbwert (`1.5mm`, `{ausdruck}` …) – der Wert bleibt,
/// wie er ist.
pub fn color_hex(v: &str) -> Option<String> {
    let v = v.trim();
    let lower = v.to_lowercase();
    if matches!(lower.as_str(), "transparent" | "none") {
        return Some("none".into());
    }
    if let Some(hex) = v.strip_prefix('#') {
        if !matches!(hex.len(), 3 | 4 | 6 | 8) || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        // Kurzform (`#rgb`, `#rgba`) auf die volle Länge bringen.
        let long: String = if hex.len() <= 4 { hex.chars().flat_map(|c| [c, c]).collect() } else { hex.to_string() };
        return Some(format!("#{}", long.to_lowercase()));
    }
    if let Some(hex) = crate::value::named_color(&lower) {
        return Some((*hex).to_string());
    }
    let (func, args) = lower.strip_suffix(')')?.split_once('(')?;
    let nums: Vec<&str> = args.split([',', ' ', '/']).filter(|s| !s.is_empty()).collect();
    let channel = |t: &str| -> Option<f64> {
        let (num, percent) = match t.trim().strip_suffix('%') {
            Some(n) => (n.trim(), true),
            None => (t.trim(), false),
        };
        let n: f64 = num.parse().ok()?;
        let (max, scale) = if percent { (100.0, 2.55) } else { (255.0, 1.0) };
        if !n.is_finite() || !(0.0..=max).contains(&n) {
            return None;
        }
        Some(n * scale)
    };
    match (func, nums.len()) {
        ("rgb" | "rgba", 3 | 4) => {
            let [r, g, b] = [channel(nums[0])?, channel(nums[1])?, channel(nums[2])?];
            let mut hex = format!("#{:02x}{:02x}{:02x}", to_byte(r), to_byte(g), to_byte(b));
            if nums.len() == 4 {
                // Deckkraft: 0–1 (bzw. 0–100 %) → ein Byte wie in `#rrggbbaa`.
                let (num, percent) = match nums[3].strip_suffix('%') {
                    Some(n) => (n.trim(), true),
                    None => (nums[3], false),
                };
                let a: f64 = num.parse().ok()?;
                let a = if percent { a / 100.0 } else { a };
                if !a.is_finite() || !(0.0..=1.0).contains(&a) {
                    return None;
                }
                hex.push_str(&format!("{:02x}", to_byte(a * 255.0)));
            }
            Some(hex)
        }
        ("cmyk", 4) => {
            let cmyk_factor = |t: &str| -> Option<f64> {
                let (num, percent) = match t.trim().strip_suffix('%') {
                    Some(n) => (n.trim(), true),
                    None => (t.trim(), false),
                };
                let n: f64 = num.parse().ok()?;
                let f = if percent { n / 100.0 } else { n };
                (f.is_finite() && (0.0..=1.0).contains(&f)).then_some(f)
            };
            let factors: Vec<f64> = nums.iter().map(|n| cmyk_factor(n)).collect::<Option<Vec<_>>>()?;
            let k = 1.0 - factors[3];
            let [r, g, b] = [0, 1, 2].map(|i| to_byte(255.0 * (1.0 - factors[i]) * k));
            Some(format!("#{r:02x}{g:02x}{b:02x}"))
        }
        _ => None,
    }
}

/// Kanalwert (0–255) als Byte.
fn to_byte(x: f64) -> u8 {
    x.round().clamp(0.0, 255.0) as u8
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
            return Err(format!("line-height `{v}` must be a finite, non-negative number"));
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
        _ => return Err(format!("expected 1 to 4 values, found `{v}`")),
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
    // `{…}`-Ausdrücke sind erst am Ende zuzuordnen: sie können Breite oder Farbe sein
    // (`border: {w} solid red` vs. `border-left: 1mm solid {farbe}`).
    let mut dyns = vec![];
    for tok in split_ws_outside_parens(v) {
        if dyn_expr(&tok).is_some() {
            dyns.push(tok);
            continue;
        }
        match tok.as_str() {
            "solid" => {}
            "dashed" => dash = Some("\"dashed\""),
            "dotted" => dash = Some("\"dotted\""),
            "none" => return Ok("none".into()),
            t if t.starts_with(|c: char| c.is_ascii_digit() || c == '.' || c == '-' || c == '+') => thickness = Some(length(t)?),
            t => paint = Some(color(t)?),
        }
    }
    for d in dyns {
        if thickness.is_none() && paint.is_some() {
            thickness = Some(length(&d)?);
        } else if paint.is_none() && thickness.is_some() {
            paint = Some(color(&d)?);
        } else {
            // Allein stehend bleibt ein Ausdruck wie bisher eine Farbe.
            paint = Some(color(&d)?);
        }
    }
    let mut parts = vec![];
    parts.push(format!("thickness: {}", thickness.unwrap_or_else(|| "1pt".into())));
    parts.push(format!("paint: {}", paint.unwrap_or_else(|| "std.black".into())));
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

fn font_family(v: &str) -> Result<String, String> {
    if let Some(res) = dyn_expr(v) {
        return res.map(|e| format!("__pp_font_val(({e}))"));
    }
    let mut fonts = vec![];
    for f in v.split(',') {
        let f = f.trim().trim_matches(['"', '\'']).trim();
        let mapped = match f.to_lowercase().as_str() {
            "serif" => "Libertinus Serif",
            "monospace" => "DejaVu Sans Mono",
            "sans-serif" | "system-ui" | "ui-sans-serif" => "Atkinson Hyperlegible",
            "cursive" | "fantasy" => {
                return Err(format!("generic font family `{f}` is not available in Typst – specify a concrete font (e.g. `Libertinus Serif`)"));
            }
            _ => f,
        };
        if !mapped.is_empty() {
            fonts.push(quote(mapped));
        }
    }
    match fonts.len() {
        0 => Err("font-family requires at least one font".into()),
        1 => Ok(fonts.remove(0)),
        _ => Ok(format!("({})", fonts.join(", "))),
    }
}

/// `rotate(…)` kennt nur Winkel – keine beliebigen Typst-Ausdrücke.
fn angle(v: &str) -> Result<String, String> {
    if let Some(res) = dyn_expr(v) {
        return res.map(|e| format!("__pp_angle_val(({e}))"));
    }
    let num_end = v.find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-' || c == '+')).unwrap_or(v.len());
    let (num, unit) = v.split_at(num_end);
    let n: f64 = num.parse().map_err(|_| format!("rotate: expected an angle, found `{v}`"))?;
    if !n.is_finite() {
        return Err(format!("rotate: angle must be a finite number, found `{v}`"));
    }
    match unit {
        "deg" | "rad" => Ok(format!("{}{unit}", fmt_num(n))),
        // Typst kennt nur `deg` und `rad` – `grad` (400er) und `turn` umrechnen.
        "grad" => Ok(format!("{}deg", fmt_num(n * 0.9))),
        "turn" => Ok(format!("{}deg", fmt_num(n * 360.0))),
        "" => Ok(format!("{}deg", fmt_num(n))),
        _ => Err(format!("rotate: expected angle with unit (deg, grad, rad, turn), found `{v}`")),
    }
}

/// Obergrenze für `repeat(N, …)`: ohne Limit würde ein einziger CSS-Wert
/// Millionen Spalten materialisieren (OOM/DoS).
const MAX_REPEAT: usize = 256;

fn track_cols(v: &str) -> Result<String, String> {
    let mut cols = vec![];
    for tok in split_ws_outside_parens(v) {
        if let Some(args) = tok.strip_prefix("repeat(").and_then(|a| a.strip_suffix(')')) {
            let (n, what) = args.split_once(',').ok_or("expected repeat(count, width)")?;
            let n: usize = n.trim().parse().map_err(|_| "repeat: expected a count".to_string())?;
            if n == 0 {
                return Err("repeat: count must be at least 1".into());
            }
            if n > MAX_REPEAT {
                return Err(format!("repeat: at most {MAX_REPEAT} repetitions allowed, found `{n}`"));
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
        0 => return Err("expected at least one column".into()),
        1 => format!("({},)", cols[0]),
        _ => format!("({})", cols.join(", ")),
    })
}

// ── Gesammelte Wirkung einer Deklarationsliste ─────────────────────

/// Die vier Seiten eines `padding`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Sides {
    pub top: Option<String>,
    pub right: Option<String>,
    pub bottom: Option<String>,
    pub left: Option<String>,
}

impl Sides {
    /// Seiten als `(oben, rechts, unten, links)`; nicht gesetzte Seiten sind `0pt`
    /// (Typst-Vorgabe für einen fehlenden `inset`-Eintrag).
    pub fn or_zero(&self) -> (String, String, String, String) {
        let zero = || "0pt".to_string();
        (
            self.top.clone().unwrap_or_else(zero),
            self.right.clone().unwrap_or_else(zero),
            self.bottom.clone().unwrap_or_else(zero),
            self.left.clone().unwrap_or_else(zero),
        )
    }
}

#[derive(Debug, Clone, Default)]
pub struct Styled {
    pub text: Vec<(String, String)>,
    pub par: Vec<(String, String)>,
    pub align: Option<String>,
    pub block: Vec<(String, String)>,
    /// `padding` strukturiert – das Codegen braucht die vier Seiten einzeln
    /// (Hintergrundbild hinter dem Innenabstand) und darf sie nicht aus dem
    /// fertigen Typst-String zurückparsen.
    pub padding: Sides,
    pub margin: Option<[String; 4]>,
    /// Welche Ränder (`top`, `right`, `bottom`, `left`) wirklich gesetzt wurden – ein
    /// fehlender Rand darf die Gegenseite nicht auf `0` ziehen.
    pub margin_set: [bool; 4],
    pub center_block: bool,
    pub right_block: bool,
    pub wrappers: Vec<Wrapper>,
    pub display: Display,
    /// `white-space: nowrap` – macht Text inline, solange `display` nicht explizit gesetzt ist.
    pub nowrap: bool,
    pub display_set: bool,
    pub grid_columns: Option<String>,
    pub grid_rows: Option<String>,
    /// Spaltenweise Ausrichtung für Tabellen (`column-align: right left right`).
    pub column_align: Option<String>,
    /// Tabellenkopf bei Seitenumbruch wiederholen (`repeat-header: true|false`).
    pub repeat_header: Option<bool>,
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
    /// `max-width`/`max-height`: Obergrenzen, die erst beim Setzen des Blocks greifen.
    pub max_width: Option<String>,
    pub max_height: Option<String>,
    /// `flex-wrap: wrap` – Zellen einer `flex`-Zeile brechen in weitere Zeilen um.
    pub flex_wrap: bool,
    /// `heading-numbering` für `body` (`none`, String oder `{expr}`).
    pub heading_numbering: Option<String>,
    /// Strukturierter Strichwert aus `border`/`border-*` für `<hr>`.
    pub line_stroke: Option<String>,
    /// `@page`-Argumente
    pub page: Vec<(String, String)>,
    pub page_margin: Option<[String; 4]>,
    pub page_background_image: Option<(String, String)>,
    pub page_clear_background_image: bool,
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
    "margin-left", "width", "height", "min-height", "max-width", "max-height", "display", "grid-template-columns", "grid-template-rows", "gap", "row-gap",
    "column-gap", "justify-content", "align-items", "flex-direction", "flex-wrap", "position", "top", "left", "right", "bottom", "transform",
    "break-before", "break-after", "overflow",
    "break-inside", "page-break-before", "page-break-after", "page-break-inside", "columns", "column-count", "grid-column", "grid-row",
    "size", "opacity", "visibility", "heading-numbering", "table-columns", "column-align", "repeat-header",
];

/// Deklarationen auswerten. `url_base` löst `url(…)` relativ zur Datei auf.
pub fn compute(decls: &[Decl], file: &str, vars: &Vars, resolve_url: &dyn Fn(&str) -> Result<String, String>) -> Result<Styled, Vec<Diagnostic>> {
    let mut s = Styled::default();
    let mut errors = vec![];
    let mut padding: [Option<String>; 4] = Default::default();
    let mut margin: [Option<String>; 4] = Default::default();
    let mut border: [Option<String>; 4] = Default::default();
    // Offsets (`top`, `left`, …) wirken nur mit `position: absolute|fixed`; die
    // Reihenfolge der Deklarationen darf dabei egal sein.
    let mut offsets: [Option<String>; 4] = Default::default();
    let mut offset_lines = [0usize; 4];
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
                "font-family" => s.text.push(("font".into(), font_family(v)?)),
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
                        _ => return Err(format!("unknown font-weight `{v}`")),
                    };
                    s.text.push(("weight".into(), w));
                }
                "font-style" => s.text.push((
                    "style".into(),
                    match v {
                        "italic" => "\"italic\"".into(),
                        "oblique" => "\"oblique\"".into(),
                        "normal" => "\"normal\"".into(),
                        _ => return Err(format!("unknown font-style `{v}`")),
                    },
                )),
                "font-variant" => match v {
                    "small-caps" => s.wrappers.push(Wrapper::SmallCaps),
                    "normal" => {}
                    _ => return Err(format!("unknown font-variant `{v}` (allowed: small-caps)")),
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
                    _ => return Err(format!("unknown text-align `{v}`")),
                },
                "text-transform" => match v {
                    "uppercase" => s.wrappers.push(Wrapper::Upper),
                    "lowercase" => s.wrappers.push(Wrapper::Lower),
                    "none" => {}
                    _ => return Err(format!("unknown text-transform `{v}` (allowed: uppercase, lowercase)")),
                },
                "text-decoration" => {
                    for t in v.split_whitespace() {
                        match t {
                            "underline" => s.wrappers.push(Wrapper::Underline),
                            "line-through" => s.wrappers.push(Wrapper::Strike),
                            "overline" => s.wrappers.push(Wrapper::Overline),
                            "none" => {}
                            _ => return Err(format!("unknown text-decoration `{t}`")),
                        }
                    }
                }
                "text-indent" => s.par.push(("first-line-indent".into(), length(v)?)),
                "hyphens" => s.text.push((
                    "hyphenate".into(),
                    match v {
                        "auto" => "true".to_string(),
                        "manual" | "none" => "false".to_string(),
                        _ => return Err(format!("unknown hyphens `{v}` (allowed: auto, manual, none)")),
                    },
                )),
                "white-space" => match v {
                    "pre-line" | "pre-wrap" | "pre" => s.pre_line = true,
                    "normal" => s.pre_line = false,
                    // `nowrap` macht Text inline – aber nur, wenn kein `display` gesetzt ist.
                    "nowrap" => s.nowrap = true,
                    _ => return Err(format!("unknown white-space `{v}`")),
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
                "background-size" => match v {
                    "cover" | "contain" => {
                        bg_size = v.to_string();
                        if let Some(bg) = s.background_image.as_mut() {
                            bg.1 = v.to_string();
                        }
                    }
                    _ => return Err(format!("unsupported background-size `{v}` (allowed: cover, contain)")),
                },
                "border" => {
                    let st = stroke(v)?;
                    s.line_stroke = Some(st.clone());
                    border = [Some(st.clone()), Some(st.clone()), Some(st.clone()), Some(st)];
                }
                "border-top" => {
                    let st = stroke(v)?;
                    s.line_stroke = Some(st.clone());
                    border[0] = Some(st);
                }
                "border-right" => {
                    let st = stroke(v)?;
                    s.line_stroke = Some(st.clone());
                    border[1] = Some(st);
                }
                "border-bottom" => {
                    let st = stroke(v)?;
                    s.line_stroke = Some(st.clone());
                    border[2] = Some(st);
                }
                "border-left" => {
                    let st = stroke(v)?;
                    s.line_stroke = Some(st.clone());
                    border[3] = Some(st);
                }
                "border-radius" => {
                    let parts: Vec<String> = split_ws_outside_parens(v).iter().map(|s| length(s)).collect::<Result<_, _>>()?;
                    let r = match parts.as_slice() {
                        [a] => a.clone(),
                        [a, b] => format!("(top-left: {a}, top-right: {b}, bottom-right: {a}, bottom-left: {b})"),
                        [a, b, c] => format!("(top-left: {a}, top-right: {b}, bottom-right: {c}, bottom-left: {b})"),
                        [a, b, c, d] => format!("(top-left: {a}, top-right: {b}, bottom-right: {c}, bottom-left: {d})"),
                        _ => return Err(format!("border-radius: expected 1 to 4 values, found `{v}`")),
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
                        let (auto_r, auto_l) = match parts.as_slice() {
                            [_] => (true, true),
                            [_, h] => (h == "auto", h == "auto"),
                            [_, h, _] => (h == "auto", h == "auto"),
                            [_, r, _, l] => (r == "auto", l == "auto"),
                            _ => (true, true),
                        };
                        if auto_l && !auto_r {
                            s.right_block = true;
                        } else {
                            s.center_block = true;
                        }
                        let replaced: Vec<&str> = parts.iter().map(|p| if p == "auto" { "0" } else { p.as_str() }).collect();
                        margin = sides(&replaced.join(" "))?.map(Some);
                    } else {
                        margin = sides(v)?.map(Some);
                    }
                }
                "margin-top" => margin[0] = Some(length(v)?),
                "margin-right" => {
                    if v == "auto" {
                        margin[1] = Some("0pt".into());
                    } else {
                        margin[1] = Some(length(v)?);
                    }
                }
                "margin-bottom" => margin[2] = Some(length(v)?),
                "margin-left" => {
                    if v == "auto" {
                        s.right_block = true;
                        margin[3] = Some("0pt".into());
                    } else {
                        margin[3] = Some(length(v)?);
                    }
                }
                "width" => s.width = Some(length_auto(v)?),
                "height" | "min-height" => s.height = Some(length_auto(v)?),
                "max-width" => s.max_width = Some(length_auto(v)?),
                "max-height" => s.max_height = Some(length_auto(v)?),
                // Typst kennt kein `overflow`: abgeschnitten wird mit `clip` am Block/Box.
                "overflow" => match v {
                    "visible" => {}
                    "hidden" => s.block.push(("clip".into(), "true".into())),
                    _ => return Err(format!("unsupported overflow `{v}` (allowed: visible, hidden)")),
                },
                "display" => {
                    s.display_set = true;
                    s.display = match v {
                        "block" => Display::Block,
                        "inline" | "inline-block" => Display::Inline,
                        "grid" => Display::Grid,
                        "flex" | "inline-flex" => Display::Flex,
                        "none" => Display::None,
                        _ => return Err(format!("unknown display `{v}` (allowed: block, inline, grid, flex, none)")),
                    }
                }
                "grid-template-columns" | "table-columns" => s.grid_columns = Some(track_cols(v)?),
                "column-align" => s.column_align = Some(column_aligns(v)?),
                "repeat-header" => match v.to_ascii_lowercase().as_str() {
                    "true" | "auto" | "yes" | "ja" => s.repeat_header = Some(true),
                    "false" | "none" | "no" | "nein" => s.repeat_header = Some(false),
                    _ => return Err(format!("unknown repeat-header `{v}` (allowed: true, false)")),
                },
                "grid-template-rows" => s.grid_rows = Some(track_cols(v)?),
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
                        _ => return Err(format!("gap: expected 1 or 2 values, found `{v}`")),
                    }
                    if let Some(c) = s.columns.as_mut() {
                        c.1 = s.col_gap.clone();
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
                        _ => return Err(format!("unknown justify-content `{v}`")),
                    }
                    .into())
                }
                "align-items" => {
                    s.align_items = Some(match v {
                        "flex-start" | "start" | "normal" | "stretch" => "top",
                        "center" => "horizon",
                        "flex-end" | "end" => "bottom",
                        "baseline" => "top",
                        _ => return Err(format!("unknown align-items `{v}`")),
                    }
                    .into())
                }
                "flex-wrap" => match v {
                    "wrap" => s.flex_wrap = true,
                    "nowrap" => s.flex_wrap = false,
                    _ => return Err(format!("unknown flex-wrap `{v}` (allowed: wrap, nowrap)")),
                },
                "flex-direction" => match v {
                    "row" => s.flex_column = false,
                    "column" => s.flex_column = true,
                    "row-reverse" | "column-reverse" => {
                        return Err(format!("unsupported flex-direction `{v}` (only row, column)"));
                    }
                    _ => return Err(format!("unknown flex-direction `{v}` (allowed: row, column)")),
                },
                "position" => match v {
                    "absolute" => s.position.get_or_insert_with(Position::default).fixed = false,
                    "fixed" => s.position.get_or_insert_with(Position::default).fixed = true,
                    "static" | "relative" => {}
                    _ => return Err(format!("unknown position `{v}` (allowed: absolute, fixed)")),
                },
                "top" => {
                    offsets[0] = Some(length_auto(v)?);
                    offset_lines[0] = d.line;
                }
                "left" => {
                    offsets[1] = Some(length_auto(v)?);
                    offset_lines[1] = d.line;
                }
                "right" => {
                    offsets[2] = Some(length_auto(v)?);
                    offset_lines[2] = d.line;
                }
                "bottom" => {
                    offsets[3] = Some(length_auto(v)?);
                    offset_lines[3] = d.line;
                }
                "transform" => {
                    for tok in split_ws_outside_parens(v) {
                        if let Some(a) = tok.strip_prefix("rotate(").and_then(|a| a.strip_suffix(')')) {
                            s.wrappers.push(Wrapper::Rotate(angle(a.trim())?));
                        } else if let Some(a) = tok.strip_prefix("scale(").and_then(|a| a.strip_suffix(')')) {
                            let a = a.trim();
                            let f: f64 = a.parse().map_err(|_| format!("expected scale(number), found `{a}`"))?;
                            if !f.is_finite() || f <= 0.0 {
                                return Err(format!("scale({a}) must be a finite positive number"));
                            }
                            s.wrappers.push(Wrapper::Scale(format!("{}%", fmt_num((f * 100.0).round()))));
                        } else if tok != "none" {
                            return Err(format!("unknown transform `{tok}` (allowed: rotate(), scale())"));
                        }
                    }
                }
                "break-before" | "page-break-before" => s.break_before = page_break(v)?,
                "break-after" | "page-break-after" => s.break_after = page_break(v)?,
                "break-inside" | "page-break-inside" => match v {
                    "avoid" | "avoid-page" => s.block.push(("breakable".into(), "false".into())),
                    "auto" => {}
                    _ => return Err(format!("unknown break-inside `{v}` (allowed: auto, avoid)")),
                },
                "columns" | "column-count" => {
                    let n = v.split_whitespace().next().unwrap_or("1");
                    let n: u32 = n.parse().map_err(|_| format!("columns: expected integer count, found `{v}`"))?;
                    if n == 0 {
                        return Err("columns: column count must be at least 1".into());
                    }
                    s.columns = Some((n.to_string(), s.col_gap.clone()));
                }
                "grid-column" => s.colspan = Some(span(v)?),
                "grid-row" => s.rowspan = Some(span(v)?),
                "visibility" => match v {
                    "hidden" => s.wrappers.push(Wrapper::Hide),
                    "visible" => {}
                    _ => return Err(format!("unknown visibility `{v}` (allowed: visible, hidden)")),
                },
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
                        _ => return Err(format!("unknown size `{v}` (e.g. A4, A5 landscape, 210mm 297mm)")),
                    }
                    if landscape {
                        s.page.push(("flipped".into(), "true".into()));
                    }
                }
                "heading-numbering" => {
                    let t = v.trim();
                    if t == "none" {
                        s.heading_numbering = Some("none".into());
                    } else if let Some(res) = dyn_expr(t) {
                        let e = res?;
                        s.heading_numbering = Some(format!(
                            "{{ let __n = ({e}); if __n == none or __n == \"\" {{ none }} else {{ std.str(__n) }} }}"
                        ));
                    } else {
                        let unq = t
                            .strip_prefix('"')
                            .and_then(|x| x.strip_suffix('"'))
                            .or_else(|| t.strip_prefix('\'').and_then(|x| x.strip_suffix('\'')))
                            .unwrap_or(t);
                        s.heading_numbering = Some(if unq.is_empty() { "none".into() } else { quote(unq) });
                    }
                }
                "opacity" => return Err("opacity is not supported yet – use rgba() colors".into()),
                other => {
                    let hint = suggest(other, PROPERTIES.iter().copied()).map(|x| format!(" – did you mean `{x}`?")).unwrap_or_default();
                    return Err(format!("unknown CSS property `{other}`{hint}"));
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
        s.padding = Sides {
            top: padding[0].clone(),
            right: padding[1].clone(),
            bottom: padding[2].clone(),
            left: padding[3].clone(),
        };
    }
    if border.iter().any(Option::is_some) {
        if border.iter().all(|b| b == &border[0]) {
            s.block.push(("stroke".into(), border[0].clone().unwrap_or_default()));
        } else {
            s.block.push(("stroke".into(), side_dict(&border)));
        }
    }
    if offsets.iter().any(Option::is_some) {
        match s.position.as_mut() {
            Some(pos) => {
                let [top, left, right, bottom] = offsets.clone();
                pos.top = top;
                pos.left = left;
                pos.right = right;
                pos.bottom = bottom;
            }
            None => {
                const NAMES: [&str; 4] = ["top", "left", "right", "bottom"];
                for (i, o) in offsets.iter().enumerate() {
                    if o.is_some() {
                        errors.push(
                            Diagnostic::error(format!("`{}` only applies with `position: absolute` or `fixed`", NAMES[i]))
                                .at(file, offset_lines[i]),
                        );
                    }
                }
            }
        }
    }
    if s.nowrap && !s.display_set {
        s.display = Display::Inline;
    }
    if margin.iter().any(Option::is_some) {
        s.margin_set = margin.each_ref().map(Option::is_some);
        s.margin = Some(margin.map(|m| m.unwrap_or_else(|| "0pt".into())));
    }
    if errors.is_empty() { Ok(s) } else { Err(errors) }
}

fn column_aligns(v: &str) -> Result<String, String> {
    let toks = split_ws_outside_parens(v);
    if toks.is_empty() {
        return Err("column-align requires at least one alignment (left, center, right, auto)".into());
    }
    let mut out = vec![];
    for t in &toks {
        let a = match t.as_str() {
            "left" => "std.left",
            "center" => "std.center",
            "right" => "std.right",
            "start" => "std.start",
            "end" => "std.end",
            "auto" => "auto",
            other => return Err(format!("unknown column-align value `{other}` (allowed: left, center, right, start, end, auto)")),
        };
        out.push(a);
    }
    if out.len() == 1 {
        Ok(format!("({},)", out[0]))
    } else {
        Ok(format!("({})", out.join(", ")))
    }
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
        _ => return Err(format!("unknown break `{v}` (allowed: page, left, right, auto)")),
    })
}

fn span(v: &str) -> Result<String, String> {
    v.trim()
        .strip_prefix("span")
        .and_then(|n| n.trim().parse::<u32>().ok())
        .map(|n| n.to_string())
        .ok_or_else(|| format!("expected `span N`, found `{v}`"))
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
        _ => Err(format!("unknown paper size `{p}` (e.g. A4, A5, A3, B4, B5, letter, legal, DL)")),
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
                // `margin: auto` bleibt Typsts Standardrand.
                "margin" if v != "auto" => s.page_margin = Some(sides(v)?),
                "margin" => {}
                "margin-top" => s.page_margin.get_or_insert_with(|| ["auto".into(), "auto".into(), "auto".into(), "auto".into()])[0] = length(v)?,
                "margin-right" => s.page_margin.get_or_insert_with(|| ["auto".into(), "auto".into(), "auto".into(), "auto".into()])[1] = length(v)?,
                "margin-bottom" => s.page_margin.get_or_insert_with(|| ["auto".into(), "auto".into(), "auto".into(), "auto".into()])[2] = length(v)?,
                "margin-left" => s.page_margin.get_or_insert_with(|| ["auto".into(), "auto".into(), "auto".into(), "auto".into()])[3] = length(v)?,
                "background-color" => {
                    s.page.push(("fill".into(), color(v)?));
                }
                "background-image" => {
                    if v.eq_ignore_ascii_case("none") {
                        s.page_background_image = None;
                        s.page_clear_background_image = true;
                    } else {
                        let mut size = "cover".to_string();
                        let mut found_url = false;
                        for tok in split_ws_outside_parens(v) {
                            if let Some(u) = url(&tok) {
                                s.page_background_image = Some((resolve_url(&u)?, size.clone()));
                                s.page_clear_background_image = false;
                                found_url = true;
                            } else if tok == "cover" || tok == "contain" {
                                size = tok.clone();
                                if let Some(bg) = s.page_background_image.as_mut() {
                                    bg.1 = tok;
                                }
                            } else if !matches!(tok.as_str(), "center" | "no-repeat") {
                                return Err(format!("invalid @page background-image `{v}` (expected `url(...)` or `none`)"));
                            }
                        }
                        if !found_url {
                            return Err(format!("invalid @page background-image `{v}` (expected `url(...)` or `none`)"));
                        }
                    }
                }
                "background" => {
                    let mut rest = vec![];
                    let mut size = "cover".to_string();
                    let mut found_url = false;
                    for tok in split_ws_outside_parens(v) {
                        if let Some(u) = url(&tok) {
                            s.page_background_image = Some((resolve_url(&u)?, size.clone()));
                            s.page_clear_background_image = false;
                            found_url = true;
                        } else if tok == "cover" || tok == "contain" {
                            size = tok.clone();
                            if let Some(bg) = s.page_background_image.as_mut() {
                                bg.1 = tok;
                            }
                        } else if !matches!(tok.as_str(), "center" | "no-repeat") {
                            rest.push(tok);
                        }
                    }
                    if !found_url {
                        // CSS-Shorthand `background: ...` ohne `url(...)` setzt ein früheres Hintergrundbild zurück.
                        s.page_background_image = None;
                        s.page_clear_background_image = true;
                    }
                    if !rest.is_empty() {
                        s.page.push(("fill".into(), color(&rest.join(" "))?));
                    }
                }
                "header" if v == "none" => s.page_hide_header = true,
                "footer" if v == "none" => s.page_hide_footer = true,
                "bleed" | "marks" => return Err(format!("`{}` (bleed/crop marks) is not supported yet", d.prop)),
                other => return Err(format!("`{other}` is not allowed in @page (allowed: size, margin, background, header: none, footer: none)")),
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
        assert_eq!(color("#fff").unwrap(), "std.rgb(\"#fff\")");
        assert_eq!(color("rgb(10, 20, 30)").unwrap(), "std.rgb(10, 20, 30)");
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
        let styled = compute(&decls, "test.ppr", &vars, &|_| Ok(String::new())).unwrap();
        assert!(styled.text.iter().any(|(k, v)| k == "fill" && v == "std.rgb(\"#123456\")"));
    }

    #[test]
    fn farben_als_hex_fuer_theme_tokens() {
        // Theme-Tokens gehen über `std.rgb(…)`, das nur Hex versteht.
        assert_eq!(color_hex("gray").as_deref(), Some("#808080"));
        assert_eq!(color_hex(" #FFF ").as_deref(), Some("#ffffff"));
        assert_eq!(color_hex("#12345678").as_deref(), Some("#12345678"));
        assert_eq!(color_hex("rgb(10, 20, 30)").as_deref(), Some("#0a141e"));
        assert_eq!(color_hex("rgba(255, 0, 0, 0.5)").as_deref(), Some("#ff000080"));
        assert_eq!(color_hex("rgb(100%, 0%, 0%)").as_deref(), Some("#ff0000"));
        assert_eq!(color_hex("cmyk(0%, 80%, 100%, 0%)").as_deref(), Some("#ff3300"));
        // Kein Farbwert: Längen und Ausdrücke bleiben unverändert.
        assert_eq!(color_hex("1.5mm"), None);
        assert_eq!(color_hex("{farbe}"), None);
    }

    #[test]
    fn dynamische_werte_und_page_first() {
        let sheet = parse_sheet(
            "@page { size: {297mm if landscape else 210mm} {210mm if landscape else 297mm}; margin: {m}; }\n@page :first { header: none; footer: none; }",
            1,
            "a4.ppr",
        )
        .unwrap();
        assert_eq!(sheet.len(), 2);
        let vars = default_vars();
        let p0 = compute_page(&sheet[0].decls, "a4.ppr", &vars, &|_| Ok(String::new())).unwrap();
        assert!(p0.page.iter().any(|(k, v)| k == "width" && v.contains("__pp_len_val")));
        assert!(p0.page_margin.is_some());
        let p1 = compute_page(&sheet[1].decls, "a4.ppr", &vars, &|_| Ok(String::new())).unwrap();
        assert!(p1.page_hide_header && p1.page_hide_footer);

        // Zyklus-Erkennung bei CSS-Variablen
        let mut cyc = default_vars();
        cyc.insert("--a".into(), "var(--b)".into());
        cyc.insert("--b".into(), "var(--a)".into());
        assert!(resolve_vars("var(--a)", &cyc).unwrap_err().contains("Kreis"));
    }
}
