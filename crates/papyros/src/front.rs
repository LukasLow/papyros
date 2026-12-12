//! Dateikopf (`---` YAML `---`) und Props-Schemata.

use akku::json::Value as Json;
use akku::yaml::Value as Yaml;

use crate::diag::Diagnostic;
use crate::expr::quote;

/// Kopf einer `.prs`-Datei.
#[derive(Debug, Default, Clone)]
pub struct Front {
    pub title: Option<String>,
    pub author: Option<String>,
    pub lang: Option<String>,
    pub uses: Vec<(String, usize)>,
    pub props: Vec<Prop>,
    /// Beispiel-/Standarddaten (JSON-Datei im Projekt).
    pub data: Option<String>,
    /// Überschriften-Nummerierung, z. B. "1.1"
    pub numbering: Option<String>,
    pub citation_style: Option<String>,
    /// Dateiname für die Ausgabe (darf `{ausdruck}` enthalten bei Serien).
    pub output: Option<String>,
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

/// Kopf vom Rest trennen. Liefert (YAML, Zeile des YAML-Starts, Body, erste Body-Zeile).
pub fn split(text: &str) -> (Option<(&str, usize)>, &str, usize) {
    let t = text.strip_prefix('\u{feff}').unwrap_or(text);
    if !(t.starts_with("---\n") || t.starts_with("---\r\n")) {
        return (None, t, 1);
    }
    let after = t.find('\n').map_or(t.len(), |i| i + 1);
    let mut pos = after;
    let mut line = 2;
    while pos < t.len() {
        let end = t[pos..].find('\n').map_or(t.len(), |i| pos + i + 1);
        let l = t[pos..end].trim_end();
        if l == "---" {
            return (Some((&t[after..pos], 2)), &t[end..], line + 1);
        }
        pos = end;
        line += 1;
    }
    (None, t, 1)
}

fn line_of(yaml: &str, base: usize, key: &str) -> usize {
    yaml.lines()
        .position(|l| l.trim_start().starts_with(&format!("{key}:")) || l.trim_start().starts_with(&format!("- {key}:")))
        .map_or(base, |i| base + i)
}

pub fn parse(yaml: &str, base: usize, file: &str) -> Result<Front, Vec<Diagnostic>> {
    let value = akku::yaml::parse(yaml).map_err(|e| {
        let line = base + e.line().saturating_sub(1) as usize;
        vec![Diagnostic::error(format!("Kopf (YAML) ungültig: {e}")).at(file, line)]
    })?;
    let mut front = Front::default();
    let Some(map) = value.as_mapping() else {
        if value.is_null() {
            return Ok(front);
        }
        return Err(vec![Diagnostic::error("Kopf muss aus `schlüssel: wert`-Zeilen bestehen").at(file, base)]);
    };
    let mut errors = vec![];
    for (k, v) in map.iter() {
        let Some(key) = k.as_str() else { continue };
        let line = line_of(yaml, base, key);
        let as_string = || scalar_string(v);
        match key {
            "title" => front.title = as_string(),
            "author" => front.author = as_string(),
            "lang" => front.lang = as_string(),
            "layout" => errors.push(
                Diagnostic::error("`layout:` gibt es nicht mehr – alles sind Komponenten mit `<slot/>`")
                    .at(file, line)
                    .hint("binde die Vorlage mit `use:` ein (z. B. `use: std/norm/report`) und umschließe den Inhalt: `<Report>…</Report>`"),
            ),
            "data" => front.data = as_string(),
            "numbering" => {
                front.numbering = match v {
                    Yaml::Bool(true) => Some("1.1".into()),
                    Yaml::Bool(false) => None,
                    _ => as_string(),
                }
            }
            "citation-style" => front.citation_style = as_string(),
            "output" => front.output = as_string(),
            "use" => match v {
                Yaml::String(s) => front.uses.push((s.clone(), line)),
                Yaml::Sequence(items) => {
                    for (i, item) in items.iter().enumerate() {
                        match item.as_str() {
                            Some(s) => front.uses.push((s.to_string(), line + 1 + i)),
                            None => errors.push(Diagnostic::error("`use:` erwartet Pfade oder Muster als Text").at(file, line + 1 + i)),
                        }
                    }
                }
                _ => errors.push(Diagnostic::error("`use:` erwartet einen Pfad oder eine Liste").at(file, line)),
            },
            "props" => match v.as_mapping() {
                Some(props) => match parse_props(props, yaml, base, file) {
                    Ok(p) => front.props = p,
                    Err(mut e) => errors.append(&mut e),
                },
                None if v.is_null() => {}
                None => errors.push(Diagnostic::error("`props:` erwartet `name: typ`-Zeilen").at(file, line)),
            },
            _ => {}
        }
        front.meta.push((key.to_string(), yaml_to_json(v)));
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
    match v {
        Yaml::Null => Json::Null,
        Yaml::Bool(b) => Json::Bool(*b),
        Yaml::Int(i) => Json::from(*i),
        Yaml::Float(f) => akku::json::Number::from_f64(*f).map_or(Json::Null, Json::Number),
        Yaml::String(s) => Json::String(s.clone()),
        Yaml::Sequence(items) => Json::Array(items.iter().map(yaml_to_json).collect()),
        Yaml::Mapping(m) => {
            let mut obj = akku::json::Object::new();
            for (k, v) in m.iter() {
                if let Some(k) = scalar_string(k) {
                    obj.insert(k, yaml_to_json(v));
                }
            }
            Json::Object(obj)
        }
    }
}

fn parse_props(map: &akku::yaml::Mapping, yaml: &str, base: usize, file: &str) -> Result<Vec<Prop>, Vec<Diagnostic>> {
    let mut props = vec![];
    let mut errors = vec![];
    for (k, v) in map.iter() {
        let Some(name) = k.as_str() else { continue };
        let line = line_of(yaml, base, name);
        match parse_ty(v) {
            Ok((ty, default, optional)) => {
                let required = default.is_none() && !optional;
                props.push(Prop { name: name.to_string(), ty, default, required, line });
            }
            Err(msg) => errors.push(Diagnostic::error(format!("Prop `{name}`: {msg}")).at(file, line).hint(format!(
                "Typen: {}. Beispiel: `titel: string = \"Hallo\"` oder `logo: bool?`",
                TYPE_NAMES.join(", ")
            ))),
        }
    }
    if errors.is_empty() { Ok(props) } else { Err(errors) }
}

/// `string = "x"` / `number?` / Mapping / Liste → (Typ, Default, optional)
fn parse_ty(v: &Yaml) -> Result<(Ty, Option<String>, bool), String> {
    match v {
        Yaml::String(s) => {
            let (ty_s, default) = match s.split_once('=') {
                Some((t, d)) => (t.trim(), Some(d.trim().to_string())),
                None => (s.trim(), None),
            };
            let (ty_s, optional) = match ty_s.strip_suffix('?') {
                Some(t) => (t.trim(), true),
                None => (ty_s, false),
            };
            let ty = match ty_s {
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
                        .map(|s| format!(" – meintest du `{s}`?"))
                        .unwrap_or_default();
                    return Err(format!("unbekannter Typ `{other}`{hint}"));
                }
            };
            Ok((ty, default.filter(|d| !d.is_empty()), optional))
        }
        Yaml::Mapping(m) => {
            let mut fields = vec![];
            for (k, v) in m.iter() {
                let Some(name) = k.as_str() else { continue };
                let (ty, default, optional) = parse_ty(v)?;
                let required = default.is_none() && !optional;
                fields.push(Prop { name: name.to_string(), ty, default, required, line: 0 });
            }
            Ok((Ty::Object(fields), None, false))
        }
        Yaml::Sequence(items) => match items.as_slice() {
            [inner] => {
                let (ty, _, _) = parse_ty(inner)?;
                Ok((Ty::List(Box::new(ty)), None, false))
            }
            [] => Ok((Ty::List(Box::new(Ty::Any)), None, false)),
            _ => Err("Listen-Typ mit genau einem Element angeben, z. B. `[string]`".into()),
        },
        Yaml::Null => Ok((Ty::Any, None, false)),
        _ => Err("Typ als Text angeben, z. B. `string`".into()),
    }
}

// ── Daten prüfen und nach Typst übersetzen ────────────────────────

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
        (Ty::Length, Json::String(s)) if is_length(s) => s.trim().to_string(),
        (Ty::Length, Json::Number(n)) => format!("{}pt", n.as_f64()),
        (Ty::Color, Json::String(s)) => format!("rgb({})", quote(s.trim())),
        (Ty::Date, Json::String(s)) => match parse_date(s) {
            Some((y, m, d)) => format!("datetime(year: {y}, month: {m}, day: {d})"),
            None => {
                errors.push(format!("`{path}`: Datum im Format JJJJ-MM-TT erwartet, gefunden {s:?}"));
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
                match obj.get(&f.name) {
                    Some(val) => parts.push(format!("{}: {}", quote(&f.name), value_to_typst(val, &f.ty, &sub, errors))),
                    None if f.required => errors.push(format!("Feld `{sub}` fehlt (erwartet {})", f.ty.name())),
                    None => {
                        let d = f.default.as_deref().map_or(Ok("none".to_string()), crate::expr::translate);
                        parts.push(format!("{}: {}", quote(&f.name), d.unwrap_or_else(|_| "none".into())));
                    }
                }
            }
            for (k, val) in obj.iter() {
                if !fields.iter().any(|f| f.name == k) {
                    parts.push(format!("{}: {}", quote(k), json_to_typst(val)));
                }
            }
            dict(&parts)
        }
        (Ty::Object(_), Json::Object(_)) => json_to_typst(v),
        (ty, v) => {
            errors.push(format!("`{path}`: erwartet {}, gefunden {}", ty.name(), v.type_name()));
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

pub fn is_length(s: &str) -> bool {
    let s = s.trim();
    let num_end = s.find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-')).unwrap_or(s.len());
    num_end > 0 && matches!(&s[num_end..], "pt" | "mm" | "cm" | "in" | "em" | "%" | "fr")
}

pub fn parse_date(s: &str) -> Option<(i32, u8, u8)> {
    let s = s.trim();
    let mut parts = s.get(..10).unwrap_or(s).split('-');
    let y = parts.next()?.parse().ok()?;
    let m = parts.next()?.parse().ok()?;
    let d = parts.next()?.parse().ok()?;
    Some((y, m, d))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_und_parse_props() {
        let src = "---\ntitle: Test\nlang: en\nuse:\n  - std/paper/a4\nprops:\n  name: string\n  count: int = 3\n  note: string?\n  items: [{ text: string, qty: number = 1 }]\n---\nHallo\n";
        let (Some((yaml, line)), body, body_line) = split(src) else { panic!("Frontmatter erwartet") };
        assert_eq!(line, 2);
        assert_eq!(body.trim(), "Hallo");
        assert_eq!(body_line, 12);
        let f = parse(yaml, line, "doc.prs").unwrap();
        assert_eq!(f.title.as_deref(), Some("Test"));
        assert_eq!(f.lang.as_deref(), Some("en"));
        assert_eq!(f.props.len(), 4);
        assert!(f.props[0].required);
        assert!(!f.props[1].required && f.props[1].default.as_deref() == Some("3"));
        assert!(!f.props[2].required && f.props[2].default.is_none());
    }

    #[test]
    fn layout_und_ungueltiges_yaml_geben_fehler() {
        let errs = parse("layout: std/norm/report\n", 2, "doc.prs").unwrap_err();
        assert!(errs[0].message.contains("layout:"));
        let errs = parse("props:\n  x: unbekannter_typ\n", 2, "doc.prs").unwrap_err();
        assert!(errs[0].message.contains("unbekannter_typ"));
        assert_eq!(parse_date("2026-12-06"), Some((2026, 12, 6)));
        assert_eq!(parse_date("kaputt"), None);
    }
}
