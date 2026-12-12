//! Kleine Helfer, die mehrere Module brauchen (Escaping, Bezeichner, Argumente) und der Kern von `Gen`.

use super::*;

impl<'a> Gen<'a> {
    pub(super) fn mark(&mut self, file: &PrsFile, line: usize) {
        self.mark_path(&file.path, line);
    }
    /// Marke für Code, der nicht direkt aus einer `.prs`-Zeile stammt.
    pub(super) fn mark_path(&mut self, path: &str, line: usize) {
        if line > 0 {
            self.marks.push((self.out.len(), path.to_string(), line));
        }
    }
    pub(super) fn w(&mut self, s: &str) {
        self.out.push_str(s);
    }
    pub(super) fn err(&mut self, file: &PrsFile, line: usize, msg: impl Into<String>) {
        self.errors.push(Diagnostic::error(msg).at(&file.path, line));
    }
    /// Standardwert eines Props als Typst-Code – Literale werden typspezifisch
    /// übersetzt (`color = navy`, `date = 2026-01-01`, `width = 3cm`), alles andere
    /// ist ein papyros-Ausdruck.
    pub(super) fn prop_default(&mut self, file: &PrsFile, line: usize, p: &Prop) -> String {
        let Some(d) = p.default.as_deref() else { return "none".into() };
        let mut problems = vec![];
        let code = front::default_to_typst(d, &p.ty, &p.name, &mut problems);
        for msg in problems {
            self.err(file, line, msg);
        }
        code
    }
    /// Sprache einer Datei: eigenes `lang:` oder die des Dokuments.
    pub(super) fn lang_of(&self, file: &PrsFile) -> String {
        file.front.lang.clone().unwrap_or_else(|| self.unit.entry.front.lang.clone().unwrap_or_else(|| "de".into()))
    }
    pub(super) fn expr(&mut self, file: &PrsFile, line: usize, e: &str) -> String {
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
    pub(super) fn resolve_path(&mut self, file: &PrsFile, line: usize, src: &str) -> String {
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
    /// Code in einen eigenen Puffer schreiben; Marks bleiben relativ zu diesem Puffer.
    pub(super) fn capture(&mut self, f: impl FnOnce(&mut Self)) -> (String, Vec<(usize, String, usize)>) {
        let out = std::mem::take(&mut self.out);
        let marks = std::mem::take(&mut self.marks);
        f(self);
        let inner = std::mem::replace(&mut self.out, out);
        let inner_marks = std::mem::replace(&mut self.marks, marks);
        (inner, inner_marks)
    }
    /// Bereits erzeugten Code mit seinen Marks an der aktuellen Stelle einsetzen.
    pub(super) fn splice(&mut self, code: &str, marks: Vec<(usize, String, usize)>) {
        let base = self.out.len();
        self.out.push_str(code);
        for (off, file, line) in marks {
            self.marks.push((base + off, file, line));
        }
    }
    pub(super) fn file_for(&self, path: &str) -> Option<std::rc::Rc<PrsFile>> {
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
}

/// Gleiche Meldungen (Datei, Zeile, Text) nur einmal behalten.
pub(super) fn dedupe(list: &mut Vec<Diagnostic>) {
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
pub(super) fn escape(s: &str, at_start: bool) -> String {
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
pub(super) fn typst_ident_ok(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(|c| c.is_alphabetic() || c == '_')
        && chars.all(|c| c.is_alphanumeric() || c == '_')
        && !front::is_keyword(name)
}

/// Elemente mit `slot="…"` in einem Teilbaum einsammeln – sie sind keine direkten
/// Kinder des Komponentenaufrufs und damit keine benannten Slots.
pub(super) fn nested_slots(blocks: &[Block], out: &mut Vec<(usize, String, String)>) {
    let mut look = |item: &Item| {
        if let Item::Element(el) = item
            && let Some(slot) = el.attr_str("slot")
        {
            out.push((el.line, el.name.clone(), slot.to_string()));
        }
    };
    crate::compiler::walk_blocks(blocks, &mut look);
}

pub(super) fn label_ok(label: &str) -> bool {
    !label.is_empty() && label.chars().all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | ':' | '.'))
}

/// Ausrichtung, Richtung oder Basispunkt (`left`, `center`, `top`, `ttb`, …) mit
/// `std.`-Präfix: ein Prop oder Datenfeld gleichen Namens (`left`, `center`, …)
/// darf den erzeugten Wert nicht überschreiben.
pub(super) fn align_kw(a: &str) -> String {
    match a {
        "left" | "right" | "center" | "top" | "bottom" | "horizon" | "start" | "end" | "ttb" | "btt" | "ltr" | "rtl" => format!("std.{a}"),
        other => other.to_string(),
    }
}

pub(super) fn args(list: &[(String, String)]) -> String {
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

/// Code samt Marks an einen Puffer anhängen (Marks bleiben relativ zum Puffer).
pub(super) fn push_captured(buf: &mut String, marks: &mut Vec<(usize, String, usize)>, code: &str, src: &[(usize, String, usize)]) {
    let base = buf.len();
    buf.push_str(code);
    for (off, file, line) in src {
        marks.push((base + off, file.clone(), *line));
    }
}

pub(super) fn wrap_expr(w: &Wrapper, inner: &str) -> String {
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

pub(super) fn angle(a: &str) -> String {
    let a = a.trim();
    if let Some(t) = a.strip_suffix("turn").and_then(|n| n.parse::<f64>().ok()) {
        return format!("{}deg", t * 360.0);
    }
    a.to_string()
}

pub(super) fn pagebreak(kind: &str) -> String {
    match kind {
        "even" => "std.pagebreak(weak: true, to: \"even\")".into(),
        "odd" => "std.pagebreak(weak: true, to: \"odd\")".into(),
        _ => "std.pagebreak(weak: true)".into(),
    }
}

pub(super) fn pseudo_file(path: &str) -> PrsFile {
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

}
