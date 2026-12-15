//! Dateikopf (`---` YAML `---`) und Props-Schemata.

use akku::json::Value as Json;
use akku::yaml::Value as Yaml;

use crate::diag::Diagnostic;
use crate::expr::quote;
// Datum und Länge kommen aus dem zentralen Wert-Parser; `pub use` hält die alten Pfade stabil.
pub use crate::value::{is_length, parse_date};

/// Kopf einer `.ppr`-Datei.
#[derive(Debug, Default, Clone)]
pub struct Front {
    pub title: Option<String>,
    pub author: Option<String>,
    /// Kurzbeschreibung für die PDF-Metadaten (`std.document(description: …)`).
    pub description: Option<String>,
    /// Schlüsselwörter für die PDF-Metadaten (`keywords: [a, b]` oder `keywords: a, b`).
    pub keywords: Vec<String>,
    /// Erstellungsdatum für die PDF-Metadaten (`JJJJ-MM-TT`).
    pub date: Option<String>,
    pub lang: Option<String>,
    pub uses: Vec<(String, usize)>,
    pub props: Vec<Prop>,
    /// Beispiel-/Standarddaten (JSON-Datei im Projekt).
    pub data: Option<String>,
    /// Überschriften-Nummerierung, z. B. "1.1"
    pub numbering: Option<String>,
    /// Seitenzahlen-Format aus `numbering: true` (z. B. "1")
    pub page_numbering: Option<String>,
    pub citation_style: Option<String>,
    /// Dateiname für die Ausgabe (darf `{ausdruck}` enthalten bei Serien).
    pub output: Option<String>,
    /// Gewünschte PDF-Konformitätsstandards (`pdf-standard: a-2b` oder `[a-3b, ua-1]`).
    pub pdf_standards: Vec<crate::PdfStandard>,
    /// Tagged PDF explizit ein-/ausschalten (`tagged: true | false`, Standard: `true`).
    pub tagged: Option<bool>,
    /// Alle einfachen Kopf-Felder für `meta.…`.
    pub meta: Vec<(String, Json)>,
}

#[derive(Debug, Clone)]
pub struct Prop {
    pub name: String,
    pub ty: Ty,
    /// papyros-Ausdruck
    pub default: Option<String>,
    pub required: bool,
    pub line: usize,
}

#[derive(Debug, Clone)]
pub enum Ty {
    String,
    Number,
    Int,
    Bool,
    Length,
    Color,
    Date,
    Content,
    Path,
    Any,
    List(Box<Ty>),
    Object(Vec<Prop>),
}

impl Ty {
    pub fn name(&self) -> String {
        match self {
            Ty::String => "string".into(),
            Ty::Number => "number".into(),
            Ty::Int => "int".into(),
            Ty::Bool => "bool".into(),
            Ty::Length => "length".into(),
            Ty::Color => "color".into(),
            Ty::Date => "date".into(),
            Ty::Content => "content".into(),
            Ty::Path => "image".into(),
            Ty::Any => "any".into(),
            Ty::List(t) => format!("[{}]", t.name()),
            Ty::Object(_) => "object".into(),
        }
    }
}

pub const TYPE_NAMES: &[&str] =
    &["string", "text", "number", "int", "bool", "length", "color", "date", "content", "image", "path", "file", "any", "list", "object"];

/// Typst-Schlüsselwörter: als Prop- oder Datenname taugen sie nicht als `#let`-Bezeichner.
pub const KEYWORDS: &[&str] = &[
    "and", "as", "auto", "break", "continue", "context", "else", "false", "for", "if", "import", "in", "include", "let", "none",
    "not", "or", "return", "set", "show", "true", "while",
];

pub fn is_keyword(name: &str) -> bool {
    KEYWORDS.contains(&name)
}

/// Namen, die papyros im Dokument- und Komponenten-Scope selbst belegt.
pub const RESERVED_PROPS: &[&str] = &["class", "style", "slot", "slots", "__slots", "__body", "data"];

/// Prüft einen Prop-Namen. `top` = Prop einer Komponente; Objektfelder prüfen wir mit,
/// weil `-` und Schlüsselwörter auch in `{user.first-name}` bzw. `{user.for}` brechen.
pub fn prop_name_problem(name: &str, top: bool) -> Option<String> {
    if name.contains('-') {
        return Some(format!("`-` is not allowed in names – use `_`, e.g. `{}`", name.replace('-', "_")));
    }
    if !is_ident(name) {
        return Some(format!("`{name}` is not a valid identifier (letters, digits, and `_`, not starting with a digit)"));
    }
    if is_keyword(name) {
        return Some(format!("`{name}` is a Typst keyword and cannot be used as a variable name"));
    }
    if top && RESERVED_PROPS.contains(&name) {
        return Some(match name {
            "data" => "`data` is reserved – it holds all input data fields".to_string(),
            "class" | "style" | "slot" => {
                format!("`{name}` is reserved: it is an element attribute, not a prop (classes, styles, and slots are set on elements)")
            }
            other => format!("`{other}` is reserved internally by papyros (component slots and body)"),
        });
    }
    None
}

fn is_ident(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(|c| c.is_alphabetic() || c == '_') && chars.all(|c| c.is_alphanumeric() || c == '_')
}

/// Ergebnis von [`split`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Head<'a> {
    /// Kein Kopf – der ganze Text ist Inhalt ab Zeile 1.
    Absent,
    /// Kopf gefunden: YAML, erste YAML-Zeile, Inhalt, erste Inhaltszeile.
    Present { yaml: &'a str, line: usize, body: &'a str, body_line: usize },
    /// Mit `---` begonnen, aber ohne abschließende `---`-Zeile.
    Unclosed,
}

impl Head<'_> {
    /// Diagnose für einen nicht geschlossenen Kopf (beginnt in Zeile 1).
    pub fn unclosed_error(file: &str) -> Diagnostic {
        Diagnostic::error("unclosed frontmatter: missing closing `---` line")
            .at(file, 1)
            .hint("close the frontmatter block with a `---` line")
    }
}

/// Kopf vom Rest trennen.
pub fn split(text: &str) -> Head<'_> {
    let t = text.strip_prefix('\u{feff}').unwrap_or(text);
    if !(t.starts_with("---\n") || t.starts_with("---\r\n")) {
        return Head::Absent;
    }
    let after = t.find('\n').map_or(t.len(), |i| i + 1);
    let mut pos = after;
    let mut line = 2;
    while pos < t.len() {
        let end = t[pos..].find('\n').map_or(t.len(), |i| pos + i + 1);
        let l = t[pos..end].trim_end();
        if l == "---" {
            return Head::Present { yaml: &t[after..pos], line: 2, body: &t[end..], body_line: line + 1 };
        }
        pos = end;
        line += 1;
    }
    Head::Unclosed
}

fn line_of(yaml: &str, base: usize, key: &str) -> usize {
    yaml.lines()
        .position(|l| l.trim_start().starts_with(&format!("{key}:")) || l.trim_start().starts_with(&format!("- {key}:")))
        .map_or(base, |i| base + i)
}

/// Quotet unquotierte `props:`-Default-Zeilen mit `:` (z. B. `signer: string = "Im Auftrag: K. Meier"`
/// oder `sender: object = { name: "A" }`), damit YAML sie nicht als verschachteltes Mapping deutet.
/// Erhält die Zeilenzahl 1:1 für genaue Fehlermeldungen.
fn preprocess_props_yaml(yaml: &str) -> String {
    let mut out = String::with_capacity(yaml.len() + 32);
    let mut props_indent: Option<usize> = None;
    for (idx, line) in yaml.split('\n').enumerate() {
        if idx > 0 {
            out.push('\n');
        }
        let trimmed_cr = line.strip_suffix('\r').unwrap_or(line);
        let cr = if line.ends_with('\r') { "\r" } else { "" };
        let indent = trimmed_cr.bytes().take_while(|&b| b == b' ' || b == b'\t').count();
        let rest = &trimmed_cr[indent..];

        if rest.is_empty() || rest.starts_with('#') {
            out.push_str(line);
            continue;
        }
        if let Some(pi) = props_indent
            && indent <= pi
        {
            props_indent = None;
        }
        if props_indent.is_none() {
            if let Some(after) = rest.strip_prefix("props:") {
                let after_t = after.trim();
                if after_t.is_empty() || after_t.starts_with('#') {
                    props_indent = Some(indent);
                }
            }
            out.push_str(line);
            continue;
        }
        if let Some(rewritten) = quote_prop_default_line(trimmed_cr, indent) {
            out.push_str(&rewritten);
            out.push_str(cr);
        } else {
            out.push_str(line);
        }
    }
    out
}

/// Prüft eine Zeile innerhalb von `props:`: `<indent><name>: <typ> = <default mit ':'>`.
fn quote_prop_default_line(line: &str, indent: usize) -> Option<String> {
    let rest = &line[indent..];
    if rest.starts_with('-') {
        return None;
    }
    let colon = rest.find(':')?;
    let key = &rest[..colon];
    if key.is_empty() || !key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-') {
        return None;
    }
    let after_colon = &rest[colon + 1..];
    if !after_colon.starts_with([' ', '\t']) {
        return None;
    }
    let val_raw = strip_unquoted_yaml_comment(after_colon.trim());
    if val_raw.is_empty() || val_raw.starts_with(['\'', '"', '|', '>', '&', '*']) {
        return None;
    }
    let (ty_part, def_part) = split_default(val_raw);
    let def_part = def_part?;
    let ty_clean = ty_part.strip_suffix('?').unwrap_or(ty_part).trim();
    let compound = val_raw.starts_with(['[', '{']);
    if !compound && (!def_part.contains(':') || simple_ty(ty_clean).is_err()) {
        return None;
    }
    let escaped = val_raw.replace('\\', "\\\\").replace('"', "\\\"");
    Some(format!("{}{key}: \"{escaped}\"", &line[..indent]))
}

/// Entfernt einen YAML-Zeilenkommentar (` # ...`) außerhalb von Anführungszeichen.
fn strip_unquoted_yaml_comment(s: &str) -> &str {
    let bytes = s.as_bytes();
    let mut quote: Option<u8> = None;
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i];
        match quote {
            Some(q) => {
                if c == b'\\' && q == b'"' {
                    i += 2;
                    continue;
                }
                if c == q {
                    quote = None;
                }
            }
            None => match c {
                b'"' | b'\'' => quote = Some(c),
                b'#' if i == 0 || bytes[i - 1].is_ascii_whitespace() => return s[..i].trim_end(),
                _ => {}
            },
        }
        i += 1;
    }
    s.trim_end()
}

pub fn parse(yaml: &str, base: usize, file: &str) -> Result<Front, Vec<Diagnostic>> {
    let preprocessed = preprocess_props_yaml(yaml);
    let value = akku::yaml::parse(&preprocessed).map_err(|e| {
        let line = base + e.line().saturating_sub(1) as usize;
        vec![Diagnostic::error(format!("invalid frontmatter YAML: {e}")).at(file, line)]
    })?;
    let mut front = Front::default();
    let Some(map) = value.as_mapping() else {
        if value.is_null() {
            return Ok(front);
        }
        return Err(vec![Diagnostic::error("frontmatter must be a YAML mapping of `key: value` entries").at(file, base)]);
    };
    let mut errors = vec![];
    for (k, v) in map.iter() {
        let Some(key) = k.as_str() else {
            errors.push(key_error(k).at(file, line_of(yaml, base, &k.to_string())));
            continue;
        };
        let line = line_of(yaml, base, key);
        let as_string = || scalar_string(v);
        match key {
            "title" => front.title = as_string(),
            "author" => front.author = as_string(),
            "description" => front.description = as_string(),
            "keywords" => {
                front.keywords = match v {
                    Yaml::Sequence(items) => items.iter().filter_map(scalar_string).collect(),
                    // Auch als Text: `keywords: Papier, Druck, PDF`
                    _ => as_string()
                        .map(|s| s.split(',').map(str::trim).filter(|t| !t.is_empty()).map(str::to_string).collect())
                        .unwrap_or_default(),
                }
            }
            "date" => front.date = as_string(),
            "lang" => front.lang = as_string(),
            "layout" => errors.push(
                Diagnostic::error("`layout:` was removed – layouts are regular components using `<slot/>`")
                    .at(file, line)
                    .hint("import the template with `use:` (e.g. `use: std/norm/report`) and wrap your content: `<Report>...</Report>`"),
            ),
            "data" => front.data = as_string(),
            "numbering" => {
                // `numbering: true` schaltet die Nummerierung ein: Überschriften als
                // "1.1" und zusätzlich Seitenzahlen ("1") auf allen Seiten.
                front.page_numbering = match v {
                    Yaml::Bool(true) => Some("1".into()),
                    _ => None,
                };
                front.numbering = match v {
                    Yaml::Bool(true) => Some("1.1".into()),
                    Yaml::Bool(false) => None,
                    _ => as_string(),
                }
            }
            "citation-style" => front.citation_style = as_string(),
            "output" => front.output = as_string(),
            "pdf-standard" | "pdf_standard" | "pdf-standards" | "pdf_standards" => {
                let raw_list: Vec<String> = match v {
                    Yaml::Sequence(items) => items.iter().filter_map(scalar_string).collect(),
                    _ => as_string()
                        .map(|s| s.split(',').map(str::trim).filter(|t| !t.is_empty()).map(str::to_string).collect())
                        .unwrap_or_default(),
                };
                for item in raw_list {
                    match crate::PdfStandard::parse(&item) {
                        Ok(std_val) => front.pdf_standards.push(std_val),
                        Err(msg) => errors.push(
                            Diagnostic::error(format!("`{key}:` {msg}"))
                                .at(file, line)
                                .hint("examples: `a-2b`, `a-3b`, `ua-1`, or `[a-3b, ua-1]`"),
                        ),
                    }
                }
            }
            "tagged" => match v {
                Yaml::Bool(b) => front.tagged = Some(*b),
                _ => errors.push(Diagnostic::error("`tagged:` expects `true` or `false`").at(file, line)),
            },
            "use" => match v {
                Yaml::String(s) => front.uses.push((s.clone(), line)),
                Yaml::Sequence(items) => {
                    for (i, item) in items.iter().enumerate() {
                        match item.as_str() {
                            Some(s) => front.uses.push((s.to_string(), line + 1 + i)),
                            None => errors.push(Diagnostic::error("`use:` expects path or glob strings").at(file, line + 1 + i)),
                        }
                    }
                }
                _ => errors.push(Diagnostic::error("`use:` expects a path string or list of paths").at(file, line)),
            },
            "props" => match v.as_mapping() {
                Some(props) => match parse_props(props, yaml, base, file) {
                    Ok(p) => front.props = p,
                    Err(mut e) => errors.append(&mut e),
                },
                None if v.is_null() => {}
                None => errors.push(Diagnostic::error("`props:` expects `name: type` entries").at(file, line)),
            },
            _ => {}
        }
        let mut bad = vec![];
        let json = yaml_to_json_checked(v, &mut bad);
        for msg in bad {
            errors.push(Diagnostic::error(msg).at(file, line));
        }
        front.meta.push((key.to_string(), json));
    }
    if errors.is_empty() { Ok(front) } else { Err(errors) }
}

fn scalar_string(v: &Yaml) -> Option<String> {
    match v {
        Yaml::String(s) => Some(s.clone()),
        Yaml::Int(i) => Some(i.to_string()),
        Yaml::Float(f) => Some(f.to_string()),
        Yaml::Bool(b) => Some(b.to_string()),
        Yaml::Sequence(items) => Some(items.iter().filter_map(scalar_string).collect::<Vec<_>>().join(", ")),
        _ => None,
    }
}

pub fn yaml_to_json(v: &Yaml) -> Json {
    let mut bad = vec![];
    yaml_to_json_checked(v, &mut bad)
}

/// Wie [`yaml_to_json`], sammelt aber nicht-Text-Schlüssel in `bad` – die würden sonst
/// stillschweigend aus den Daten (`meta.…`) verschwinden.
fn yaml_to_json_checked(v: &Yaml, bad: &mut Vec<String>) -> Json {
    match v {
        Yaml::Null => Json::Null,
        Yaml::Bool(b) => Json::Bool(*b),
        Yaml::Int(i) => Json::from(*i),
        Yaml::Float(f) => akku::json::Number::from_f64(*f).map_or(Json::Null, Json::Number),
        Yaml::String(s) => Json::String(s.clone()),
        Yaml::Sequence(items) => Json::Array(items.iter().map(|i| yaml_to_json_checked(i, bad)).collect()),
        Yaml::Mapping(m) => {
            let mut obj = akku::json::Object::new();
            for (k, v) in m.iter() {
                match k.as_str() {
                    Some(k) => {
                        obj.insert(k.to_string(), yaml_to_json_checked(v, bad));
                    }
                    None => bad.push(key_error(k).message),
                }
            }
            Json::Object(obj)
        }
    }
}

/// Deutsche Bezeichnung eines YAML-Typs für Fehlermeldungen.
fn yaml_type(v: &Yaml) -> &'static str {
    match v {
        Yaml::Null => "null",
        Yaml::Bool(_) => "boolean",
        Yaml::Int(_) | Yaml::Float(_) => "number",
        Yaml::String(_) => "string",
        Yaml::Sequence(_) => "list",
        Yaml::Mapping(_) => "object",
    }
}

/// Schlüssel im Kopf und in `props:` müssen Text sein – `1:` oder `~:` ist sonst ein stiller Tippfehler.
fn key_error(k: &Yaml) -> Diagnostic {
    Diagnostic::error(format!("key `{k}` is not a string ({})", yaml_type(k)))
        .hint("quote non-string keys, e.g. `\"2024\": value`")
}

fn parse_props(map: &akku::yaml::Mapping, yaml: &str, base: usize, file: &str) -> Result<Vec<Prop>, Vec<Diagnostic>> {
    let mut props = vec![];
    let mut errors = vec![];
    for (k, v) in map.iter() {
        let Some(name) = k.as_str() else {
            errors.push(key_error(k).at(file, line_of(yaml, base, &k.to_string())));
            continue;
        };
        let line = line_of(yaml, base, name);
        if let Some(msg) = prop_name_problem(name, true) {
            errors.push(
                Diagnostic::error(format!("Prop `{name}`: {msg}")).at(file, line).hint(
                    "props become variables inside the component body – use letters, digits, and `_`",
                ),
            );
            continue;
        }
        match parse_ty(v) {
            Ok((ty, default, optional)) => {
                let required = default.is_none() && !optional;
                props.push(Prop { name: name.to_string(), ty, default, required, line });
            }
            Err(msg) => errors.push(Diagnostic::error(format!("Prop `{name}`: {msg}")).at(file, line).hint(format!(
                "types: {}. Example: `title: string = \"Hello\"` or `logo: bool?`",
                TYPE_NAMES.join(", ")
            ))),
        }
    }
    if errors.is_empty() { Ok(props) } else { Err(errors) }
}

/// `string = "x"` / `number?` / `"[string]?"` / `{ name: string }` / Liste → (Typ, Default, optional)
fn parse_ty(v: &Yaml) -> Result<(Ty, Option<String>, bool), String> {
    match v {
        Yaml::String(s) => {
            let (ty_s, default) = split_default(s);
            let (ty_s, optional) = match ty_s.strip_suffix('?') {
                Some(t) => (t.trim(), true),
                None => (ty_s, false),
            };
            // Zusammengesetzte Typen in Textform (`"[string]?"`, `"{ name: string }? = { … }"`):
            // YAML erlaubt nach `[…]`/`{…}` kein `?` und kein `=`, deshalb parst sie der YAML-Parser.
            let (ty, inner_default, inner_optional) = if ty_s.starts_with(['[', '{']) {
                let spec = akku::yaml::parse(ty_s).map_err(|e| format!("type `{ty_s}` is not valid YAML: {e}"))?;
                parse_ty(&spec)?
            } else {
                (simple_ty(ty_s)?, None, false)
            };
            let default = default.map(str::to_string).or(inner_default).filter(|d| !d.is_empty());
            Ok((ty, default, optional || inner_optional))
        }
        Yaml::Mapping(m) => {
            let mut fields = vec![];
            for (k, v) in m.iter() {
                let Some(name) = k.as_str() else {
                    return Err(format!("field name `{k}` is not a string ({})", yaml_type(k)));
                };
                if let Some(msg) = prop_name_problem(name, false) {
                    if name.contains('=') {
                        return Err(format!(
                            "field `{name}`: {msg} (if this is a default value containing `: `, wrap the prop definition in quotes, e.g. `'string = \"A: B\"'`)"
                        ));
                    }
                    return Err(format!("field `{name}`: {msg}"));
                }
                let (ty, default, optional) = parse_ty(v)?;
                let required = default.is_none() && !optional;
                fields.push(Prop { name: name.to_string(), ty, default, required, line: 0 });
            }
            Ok((Ty::Object(fields), None, false))
        }
        Yaml::Sequence(items) => match items.as_slice() {
            [inner] => {
                let (ty, default, optional) = parse_ty(inner)?;
                if default.is_some() {
                    return Err("specify list defaults as a string, e.g. `\"[string] = [1, 2]\"`".into());
                }
                // `[string?]` markiert die Liste als optional – einzelne `null`-Einträge sind immer erlaubt.
                Ok((Ty::List(Box::new(ty)), None, optional))
            }
            [] => Ok((Ty::List(Box::new(Ty::Any)), None, false)),
            _ => Err("list type must contain exactly one element type, e.g. `[string]`".into()),
        },
        Yaml::Null => Ok((Ty::Any, None, false)),
        _ => Err("specify type as a string, e.g. `string`".into()),
    }
}

/// Einfache Typnamen aus der Textform.
fn simple_ty(name: &str) -> Result<Ty, String> {
    Ok(match name {
        "string" | "text" => Ty::String,
        "number" | "float" => Ty::Number,
        "int" | "integer" => Ty::Int,
        "bool" | "boolean" => Ty::Bool,
        "length" => Ty::Length,
        "color" => Ty::Color,
        "date" => Ty::Date,
        "content" => Ty::Content,
        "image" | "path" | "file" => Ty::Path,
        "any" => Ty::Any,
        "list" => Ty::List(Box::new(Ty::Any)),
        "object" => Ty::Object(vec![]),
        other => {
            let hint = crate::diag::suggest(other, TYPE_NAMES.iter().copied())
                .map(|s| format!(" – did you mean `{s}`?"))
                .unwrap_or_default();
            return Err(format!("unknown type `{other}`{hint}"));
        }
    })
}

/// Typ-Text in Typ und Standardwert trennen: `"[string] = [1, 2]"` → (`[string]`, Some(`[1, 2]`)).
/// Ein `=` in `[…]`, `{…}` oder Anführungszeichen gehört zum Typ bzw. zu einem Feld-Standardwert.
fn split_default(s: &str) -> (&str, Option<&str>) {
    let b = s.as_bytes();
    let (mut depth, mut quote, mut i) = (0usize, None::<u8>, 0usize);
    while i < b.len() {
        let c = b[i];
        match quote {
            Some(_) if c == b'\\' => i += 1,
            Some(q) if c == q => quote = None,
            Some(_) => {}
            None => match c {
                b'"' | b'\'' => quote = Some(c),
                b'[' | b'{' => depth += 1,
                b']' | b'}' => depth = depth.saturating_sub(1),
                b'=' if depth == 0 => return (s[..i].trim(), Some(s[i + 1..].trim())),
                _ => {}
            },
        }
        i += 1;
    }
    (s.trim(), None)
}

// ── Daten prüfen und nach Typst übersetzen ────────────────────────

/// Farbe (CSS-Farbname, `#hex`, `rgb()`/`rgba()`/`cmyk()`) als Typst-Ausdruck mit
/// `std.`-Präfix – ein Prop namens `rgb` darf die Farbe nicht kapern.
pub fn color_to_typst(s: &str) -> Result<String, String> {
    let code = crate::css::color(s)?;
    Ok(match code.strip_prefix("rgb(") {
        Some(rest) => format!("std.rgb({rest}"),
        None => code,
    })
}

/// Anführungszeichen um einen Textwert entfernen (`"navy"` → `navy`).
fn unquote(s: &str) -> Option<&str> {
    let inner = s.strip_prefix('"').and_then(|r| r.strip_suffix('"')).or_else(|| s.strip_prefix('\'').and_then(|r| r.strip_suffix('\'')))?;
    Some(inner.trim())
}

fn ident_like(s: &str) -> bool {
    is_ident(s) && !is_keyword(s)
}

/// Literal-Standardwerte typspezifisch übersetzen – `color = navy` →
/// `std.rgb("#000080")`, `date = 2026-01-01` → `std.datetime(…)`, `width = 3cm` → `3cm`.
/// `Ok(None)` heißt: kein Literal, der Wert ist ein papyros-Ausdruck.
pub fn literal_default(d: &str, ty: &Ty) -> Result<Option<String>, String> {
    let trimmed = d.trim();
    let quoted = unquote(trimmed);
    let raw = quoted.unwrap_or(trimmed);
    match ty {
        Ty::Color => match color_to_typst(raw) {
            Ok(code) => Ok(Some(code)),
            // Ein Variablenname darf weiter als Ausdruck gelesen werden (`color = akzent`).
            Err(_) if quoted.is_none() && ident_like(raw) => Ok(None),
            Err(msg) => Err(msg),
        },
        Ty::Date => match parse_date(raw) {
            Some((y, m, day)) => Ok(Some(format!("std.datetime(year: {y}, month: {m}, day: {day})"))),
            None if quoted.is_some() => Err(format!("expected date in YYYY-MM-DD format, found {raw:?}")),
            None => Ok(None),
        },
        Ty::Length => match crate::css::length(raw) {
            Ok(code) => Ok(Some(code)),
            Err(_) if quoted.is_none() && ident_like(raw) => Ok(None),
            Err(msg) => Err(msg),
        },
        _ => Ok(None),
    }
}

/// Standardwert eines Feldes als Typst-Code: Literal (typspezifisch) oder Ausdruck.
pub fn default_to_typst(d: &str, ty: &Ty, path: &str, errors: &mut Vec<String>) -> String {
    match literal_default(d, ty) {
        Ok(Some(code)) => code,
        Ok(None) => match crate::expr::translate(d) {
            Ok(code) => code,
            Err(msg) => {
                // Inline-YAML-Objekte/-Listen als Default erlauben (`object = { name: "A" }`).
                let trimmed = d.trim();
                if matches!(ty, Ty::Object(_) | Ty::List(_) | Ty::Any)
                    && trimmed.starts_with(['{', '['])
                    && let Ok(yv) = akku::yaml::parse(trimmed)
                {
                    let jv = yaml_to_json(&yv);
                    return value_to_typst(&jv, ty, path, errors);
                }
                errors.push(format!("`{path}`: default value `{d}` is not a valid expression: {msg}"));
                "none".into()
            }
        },
        Err(msg) => {
            errors.push(format!("`{path}`: {msg}"));
            "none".into()
        }
    }
}

/// Standardwerte einer Objekt-Struktur als Typst-Dict (rekursiv) – füllt auch
/// fehlende verschachtelte Objekte mit ihren Feld-Standardwerten.
pub fn object_defaults(fields: &[Prop], path: &str, errors: &mut Vec<String>) -> String {
    let parts: Vec<String> = fields
        .iter()
        .map(|f| {
            let sub = format!("{path}.{}", f.name);
            let code = match &f.default {
                Some(d) => default_to_typst(d, &f.ty, &sub, errors),
                None => match &f.ty {
                    Ty::Object(inner) if !inner.is_empty() => object_defaults(inner, &sub, errors),
                    _ => "none".to_string(),
                },
            };
            format!("{}: {code}", quote(&f.name))
        })
        .collect();
    dict(&parts)
}

/// Standardwert eines Feldes (ohne Daten): Feld-Default, Standardwerte eines
/// verschachtelten Objekts oder `none`.
fn field_default(f: &Prop, path: &str, errors: &mut Vec<String>) -> String {
    match &f.default {
        Some(d) => default_to_typst(d, &f.ty, path, errors),
        None => match &f.ty {
            Ty::Object(inner) if !inner.is_empty() => object_defaults(inner, path, errors),
            _ => "none".to_string(),
        },
    }
}

/// JSON-Wert gegen Typ prüfen und als Typst-Literal liefern.
pub fn value_to_typst(v: &Json, ty: &Ty, path: &str, errors: &mut Vec<String>) -> String {
    match (ty, v) {
        (_, Json::Null) => "none".into(),
        (Ty::Any, _) => json_to_typst(v),
        (Ty::String | Ty::Content | Ty::Path, Json::String(s)) => quote(s),
        (Ty::String | Ty::Content, Json::Number(n)) => quote(&n.to_string()),
        (Ty::Number, Json::Number(n)) => number(n.as_f64(), n.as_i64()),
        (Ty::Int, Json::Number(n)) if n.as_i64().is_some() => n.as_i64().unwrap_or_default().to_string(),
        (Ty::Bool, Json::Bool(b)) => b.to_string(),
        (Ty::Length, Json::String(s)) => crate::css::length(s).unwrap_or_else(|msg| {
            errors.push(format!("`{path}`: {msg}"));
            "none".into()
        }),
        (Ty::Length, Json::Number(n)) => format!("{}pt", n.as_f64()),
        (Ty::Color, Json::String(s)) => color_to_typst(s).unwrap_or_else(|msg| {
            errors.push(format!("`{path}`: {msg}"));
            "none".into()
        }),
        (Ty::Date, Json::String(s)) => match parse_date(s) {
            Some((y, m, d)) => format!("std.datetime(year: {y}, month: {m}, day: {d})"),
            None => {
                errors.push(format!("`{path}`: expected date in YYYY-MM-DD format, found {s:?}"));
                "none".into()
            }
        },
        (Ty::List(inner), Json::Array(items)) => {
            let parts: Vec<String> =
                items.iter().enumerate().map(|(i, it)| value_to_typst(it, inner, &format!("{path}[{i}]"), errors)).collect();
            array(&parts)
        }
        (Ty::Object(fields), Json::Object(obj)) if !fields.is_empty() => {
            let mut parts = vec![];
            for f in fields {
                let sub = format!("{path}.{}", f.name);
                // Objekt-Schlüssel werden wie Attributnamen normalisiert (`norm_key`).
                let treffer = obj.iter().find(|(k, _)| crate::compiler::norm_key(k) == crate::compiler::norm_key(&f.name));
                match treffer.map(|(_, v)| v) {
                    // `null` erfüllt ein Pflichtfeld nicht – stilles `none` würde den Fehler verdecken.
                    Some(Json::Null) if f.required => {
                        errors.push(format!("field `{sub}` is null (expected {})", f.ty.name()));
                        parts.push(format!("{}: none", quote(&f.name)));
                    }
                    Some(val) => parts.push(format!("{}: {}", quote(&f.name), value_to_typst(val, &f.ty, &sub, errors))),
                    None if f.required => errors.push(format!("missing required field `{sub}` (expected {})", f.ty.name())),
                    // Fehlende Felder mit ihren Standardwerten füllen (verschachtelt rekursiv) –
                    // ein kaputter Standardwert darf nicht still als `none` durchgehen.
                    None => parts.push(format!("{}: {}", quote(&f.name), field_default(f, &sub, errors))),
                }
            }
            for (k, val) in obj.iter() {
                if !fields.iter().any(|f| crate::compiler::norm_key(&f.name) == crate::compiler::norm_key(k)) {
                    parts.push(format!("{}: {}", quote(k), json_to_typst(val)));
                }
            }
            dict(&parts)
        }
        (Ty::Object(_), Json::Object(_)) => json_to_typst(v),
        (ty, v) => {
            errors.push(format!("`{path}`: expected {}, found {}", ty.name(), v.type_name()));
            "none".into()
        }
    }
}

pub fn json_to_typst(v: &Json) -> String {
    match v {
        Json::Null => "none".into(),
        Json::Bool(b) => b.to_string(),
        Json::Number(n) => number(n.as_f64(), n.as_i64()),
        Json::String(s) => quote(s),
        Json::Array(items) => array(&items.iter().map(json_to_typst).collect::<Vec<_>>()),
        Json::Object(obj) => dict(&obj.iter().map(|(k, v)| format!("{}: {}", quote(k), json_to_typst(v))).collect::<Vec<_>>()),
    }
}

fn number(f: f64, i: Option<i64>) -> String {
    match i {
        Some(i) if (i as f64) == f => i.to_string(),
        _ => {
            let s = format!("{f:?}");
            if s.contains(['.', 'e', 'E']) || s.contains("inf") || s.contains("NaN") { s } else { format!("{s}.0") }
        }
    }
}

fn array(parts: &[String]) -> String {
    match parts.len() {
        0 => "()".into(),
        1 => format!("({},)", parts[0]),
        _ => format!("({})", parts.join(", ")),
    }
}

fn dict(parts: &[String]) -> String {
    if parts.is_empty() { "(:)".into() } else { format!("({})", parts.join(", ")) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_und_parse_props() {
        let src = "---\ntitle: Test\nlang: en\nuse:\n  - std/paper/a4\nprops:\n  name: string\n  count: int = 3\n  note: string?\n  items: [{ text: string, qty: number = 1 }]\n---\nHallo\n";
        let Head::Present { yaml, line, body, body_line } = split(src) else { panic!("Frontmatter erwartet") };
        assert_eq!(line, 2);
        assert_eq!(body.trim(), "Hallo");
        assert_eq!(body_line, 12);
        let f = parse(yaml, line, "doc.ppr").unwrap();
        assert_eq!(f.title.as_deref(), Some("Test"));
        assert_eq!(f.lang.as_deref(), Some("en"));
        assert_eq!(f.props.len(), 4);
        assert!(f.props[0].required);
        assert!(!f.props[1].required && f.props[1].default.as_deref() == Some("3"));
        assert!(!f.props[2].required && f.props[2].default.is_none());
    }

    #[test]
    fn layout_und_ungueltiges_yaml_geben_fehler() {
        let errs = parse("layout: std/norm/report\n", 2, "doc.ppr").unwrap_err();
        assert!(errs[0].message.contains("layout:"));
        let errs = parse("props:\n  x: unbekannter_typ\n", 2, "doc.ppr").unwrap_err();
        assert!(errs[0].message.contains("unbekannter_typ"));
        assert_eq!(parse_date("2026-12-06"), Some((2026, 12, 6)));
        assert_eq!(parse_date("kaputt"), None);
    }
}
