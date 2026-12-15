//! SVG-Elemente und das Aufräumen des Wurzel-Tags.

use super::*;

impl<'a> Gen<'a> {
    /// `<svg>` inline oder aus Datei; `currentColor` folgt der Textfarbe.
    pub(super) fn svg_styled(&mut self, ctx: &Ctx, source: &str, attrs: &[crate::ast::Attr], line: usize, block: bool, pre: Option<&Styled>) {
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
                self.err(ctx.file, line, "<svg/> requires content or src=\"file.svg\"");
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
                svg = strip_root_attrs(&svg, &["width", "height", "class", "style", "src", "alt"]);
                if !svg.contains("xmlns=") {
                    svg.insert_str(4, " xmlns=\"http://www.w3.org/2000/svg\"");
                }
            }
            if !source.is_empty() {
                self.interpolate_inline_svg(ctx, &svg, line)
            } else {
                quote(&svg)
            }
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
        if let Some(a) = el.attr("alt") {
            let alt_expr = match &a.value {
                AttrValue::Expr(e) => format!("__pp_str(({}))", self.expr(ctx.file, line, e)),
                AttrValue::Str(s) => quote(s),
                AttrValue::Flag => quote(""),
            };
            img_args.push(format!("alt: {alt_expr}"));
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
        // Klassen/Style wie bei <comp> (Farbe, Abstände, Position …); Größe steuern width/height
        let mut styled_el = el.clone();
        styled_el.attrs.retain(|a| !matches!(a.name.as_str(), "width" | "height" | "src" | "alt" | "viewBox" | "xmlns" | "fill" | "stroke"));
        let has_style = styled_el.attr("class").is_some() || styled_el.attr("style").is_some();
        if !has_style {
            self.w(&format!("#{img};"));
            return;
        }
        // `class={ausdruck}`: Klassen wie bei <comp> zur Laufzeit mischen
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

    /// Wertet `{ausdruck}`-Platzhalter in Inline-`<svg>`-Inhalten aus (`__pp_svg_val` konvertiert
    /// Farben zu Hex und escaped XML-Sonderzeichen). `<style>…</style>`, Kommentare und CDATA
    /// bleiben unverändert; `\{` erzeugt eine literale `{`.
    fn interpolate_inline_svg(&mut self, ctx: &Ctx, svg: &str, line: usize) -> String {
        let bytes = svg.as_bytes();
        let mut parts: Vec<String> = vec![];
        let mut lit = String::new();
        let mut has_dynamic = false;
        let mut i = 0usize;
        while i < bytes.len() {
            // XML-Kommentar unverändert übernehmen
            if svg[i..].starts_with("<!--") {
                let end = svg[i + 4..].find("-->").map_or(bytes.len(), |e| i + 4 + e + 3);
                lit.push_str(&svg[i..end]);
                i = end;
                continue;
            }
            // CDATA unverändert übernehmen
            if svg[i..].starts_with("<![CDATA[") {
                let end = svg[i + 9..].find("]]>").map_or(bytes.len(), |e| i + 9 + e + 3);
                lit.push_str(&svg[i..end]);
                i = end;
                continue;
            }
            // `<style>…</style>` im SVG enthält CSS-Klammern und wird nicht interpoliert
            if bytes[i] == b'<'
                && bytes.len() >= i + 6
                && bytes[i..i + 6].eq_ignore_ascii_case(b"<style")
                && matches!(bytes.get(i + 6), Some(b' ' | b'\t' | b'\n' | b'\r' | b'>'))
            {
                let end = find_ci(&svg[i + 6..], "</style>")
                    .map_or(bytes.len(), |e| i + 6 + e + 8);
                lit.push_str(&svg[i..end]);
                i = end;
                continue;
            }
            // Escape `\{` → literale `{`
            if bytes[i] == b'\\' && bytes.get(i + 1) == Some(&b'{') {
                lit.push('{');
                has_dynamic = true;
                i += 2;
                continue;
            }
            if bytes[i] == b'{'
                && let Some(close) = match_svg_brace(svg, i)
            {
                    let inner = svg[i + 1..close].trim();
                    if !inner.is_empty() {
                        if !lit.is_empty() {
                            parts.push(quote(&std::mem::take(&mut lit)));
                        }
                        let expr_line = line + svg[..i].bytes().filter(|&b| b == b'\n').count();
                        let e = self.expr(ctx.file, expr_line, inner);
                        parts.push(format!("__pp_svg_val(({e}))"));
                        has_dynamic = true;
                        i = close + 1;
                        continue;
                    }
            }
            let ch = svg[i..].chars().next().unwrap();
            lit.push(ch);
            i += ch.len_utf8();
        }
        if !has_dynamic {
            return quote(svg);
        }
        if !lit.is_empty() {
            parts.push(quote(&lit));
        }
        if parts.len() == 1 {
            parts.remove(0)
        } else {
            format!("__pp_concat({})", parts.join(", "))
        }
    }
}

/// Findet die schließende `}` zu `open` (ignoriert Strings und verschachtelte `{…}`).
fn match_svg_brace(s: &str, open: usize) -> Option<usize> {
    let b = s.as_bytes();
    let mut depth = 0usize;
    let mut in_str: Option<u8> = None;
    let mut i = open;
    while i < b.len() {
        let c = b[i];
        if let Some(q) = in_str {
            if c == b'\\' {
                i += 2;
                continue;
            }
            if c == q {
                in_str = None;
            }
        } else {
            match c {
                b'"' | b'\'' => in_str = Some(c),
                b'{' => depth += 1,
                b'}' => {
                    depth -= 1;
                    if depth == 0 {
                        return Some(i);
                    }
                }
                _ => {}
            }
        }
        i += 1;
    }
    None
}

/// Position von `pat` (ASCII) in `s` – Groß-/Kleinschreibung egal.
pub(super) fn find_ci(s: &str, pat: &str) -> Option<usize> {
    let b = s.as_bytes();
    let p = pat.as_bytes();
    if p.is_empty() || b.len() < p.len() {
        return None;
    }
    (0..=b.len() - p.len()).find(|&i| b[i..i + p.len()].eq_ignore_ascii_case(p))
}

/// Attribute aus dem `<svg …>`-Wurzeltag entfernen (Größe steuert papyros).
pub(super) fn strip_root_attrs(svg: &str, remove: &[&str]) -> String {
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
            } else if bytes.get(i) == Some(&b'{') {
                i = match_svg_brace(svg, i).map_or(bytes.len(), |c| c + 1);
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

#[cfg(test)]
mod tests {
    use super::*;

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
