//! Struktur-Parser: findet Tags (`<cmp>`, `<Logo/>`), Steuerblöcke (`{#if}`),
//! Ausdrücke (`{x}`) und `<style>`. Der Text dazwischen geht an den
//! Markdown-Parser.
//!
//! Tolerant: `<` ist nur ein Tag, wenn ein bekannter Name folgt (`cmp`, `slot`,
//! `style`, `typst` …), der Name großgeschrieben ist (`<Logo/>`) oder im
//! Dokument ein passendes Gegenstück steht (`</Name>` bzw. `<Name … />`).

use std::collections::{HashMap, HashSet};

use crate::ast::{Attr, AttrValue, Block, Element, Inline, Item};
use crate::diag::Diagnostic;
use crate::markdown;

/// Ergebnis des Parsens eines Datei-Inhalts (ohne Kopf).
#[derive(Debug)]
pub struct Body {
    pub blocks: Vec<Block>,
    /// `<style>`-Inhalte mit Startzeile.
    pub styles: Vec<(String, usize)>,
    pub footnotes: HashMap<String, Vec<Inline>>,
}

pub fn parse_body(src: &str, first_line: usize, file: &str) -> Result<Body, Vec<Diagnostic>> {
    let mut p = Parser {
        s: src,
        b: src.as_bytes(),
        pos: 0,
        line: first_line,
        file,
        errors: vec![],
        styles: vec![],
        footnotes: HashMap::new(),
        closed: closed_tag_names(src),
    };
    let (segs, term) = p.seq(Stop::Eof);
    match term {
        Term::Eof => {}
        _ => p.err(p.line, "unerwartetes Ende eines Blocks"),
    }
    let blocks = p.assemble(segs, false);
    if p.errors.is_empty() {
        Ok(Body { blocks, styles: p.styles, footnotes: p.footnotes })
    } else {
        Err(p.errors)
    }
}

enum Seg {
    Text(String, usize),
    Node(Item, bool, usize),
}

#[derive(PartialEq, Eq, Clone, Copy)]
enum Stop<'n> {
    Eof,
    Close(&'n str),
    If,
    Each,
}

#[derive(Debug, PartialEq, Eq)]
enum Term {
    Eof,
    Close,
    Else(Option<String>),
    EndIf,
    EndEach,
}

struct Parser<'a> {
    s: &'a str,
    b: &'a [u8],
    pos: usize,
    line: usize,
    file: &'a str,
    errors: Vec<Diagnostic>,
    styles: Vec<(String, usize)>,
    footnotes: HashMap<String, Vec<Inline>>,
    /// Namen aller `</…>`-Tags im Quelltext (kleingeschrieben).
    closed: HashSet<String>,
}

/// Namen, die immer ein Tag sind – auch ohne Schließtag. So wird ein
/// vergessenes `</cmp>` oder `</style>` zu einer klaren Fehlermeldung.
/// Grundlage sind die eingebauten Elemente aus `codegen`, dazu die reinen
/// Parser-Tags `<style>`, `<typst>` und `<svg>`.
fn known_tag_name(name: &str) -> bool {
    const PARSER_TAGS: &[&str] = &["style", "typst", "svg"];
    PARSER_TAGS.iter().chain(crate::codegen::BUILTIN_ELEMENTS).any(|t| t.eq_ignore_ascii_case(name))
}

/// Häufige Verwechslungen aus Svelte/Handlebars: `{#else}` statt `{:else}`,
/// `{#endif}` statt `{/if}` … Liefert den passenden Hinweis.
fn block_tippfehler(kw: &str) -> Option<&'static str> {
    Some(match kw.to_ascii_lowercase().as_str() {
        "else" | "elseif" | "elsif" | "elif" => "für Verzweigungen schreibe `{:else}` bzw. `{:else if bedingung}`",
        "endif" | "fi" => "schreibe `{/if}`",
        "endfor" | "endforeach" => "schreibe `{/each}`",
        "for" | "foreach" => "schreibe `{#each liste as x}`",
        _ => return None,
    })
}

/// Alle Namen, die im Quelltext als Schließtag (`</Name>`) vorkommen.
fn closed_tag_names(src: &str) -> HashSet<String> {
    let b = src.as_bytes();
    let mut out = HashSet::new();
    let mut from = 0;
    while let Some(off) = src[from..].find("</") {
        let start = from + off + 2;
        let mut i = start;
        while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'-' || b[i] == b'_') {
            i += 1;
        }
        if i > start && b[start].is_ascii_alphabetic() {
            out.insert(src[start..i].to_ascii_lowercase());
        }
        from = i;
    }
    out
}

/// Placeholder-Zeichen für den Markdown-Parser.
pub const INLINE_OPEN: char = '\u{E000}';
pub const INLINE_CLOSE: char = '\u{E001}';
pub const BLOCK_OPEN: char = '\u{E002}';
pub const BLOCK_CLOSE: char = '\u{E003}';

impl<'a> Parser<'a> {
    fn err(&mut self, line: usize, msg: impl Into<String>) {
        self.errors.push(Diagnostic::error(msg).at(self.file, line));
    }

    fn err_hint(&mut self, line: usize, msg: impl Into<String>, hint: impl Into<String>) {
        self.errors.push(Diagnostic::error(msg).at(self.file, line).hint(hint));
    }

    /// Attribut anhängen – ein doppelter Name ist fast immer ein Tippfehler und
    /// würde sonst still den ersten Wert überschreiben.
    fn push_attr(&mut self, attrs: &mut Vec<Attr>, attr: Attr) {
        if let Some(prev) = attrs.iter().find(|a| a.name.eq_ignore_ascii_case(&attr.name)) {
            let hint = format!("das erste `{}` steht in Zeile {}", prev.name, prev.line);
            self.err_hint(attr.line, format!("Attribut `{}` ist doppelt", attr.name), hint);
        }
        attrs.push(attr);
    }

    fn starts(&self, at: usize, pat: &str) -> bool {
        self.b.get(at..at + pat.len()) == Some(pat.as_bytes())
    }

    fn at_line_start(&self, at: usize) -> bool {
        let mut i = at;
        while i > 0 {
            match self.b[i - 1] {
                b' ' | b'\t' => i -= 1,
                b'\n' => return true,
                _ => return false,
            }
        }
        true
    }

    fn rest_blank(&self, at: usize) -> bool {
        let mut i = at;
        while i < self.b.len() {
            match self.b[i] {
                b' ' | b'\t' | b'\r' => i += 1,
                b'\n' => return true,
                _ => return false,
            }
        }
        true
    }

    /// Rest der Zeile inkl. Zeilenumbruch überspringen (nur Leerraum).
    fn skip_rest_of_line(&mut self) {
        while self.pos < self.b.len() {
            match self.b[self.pos] {
                b' ' | b'\t' | b'\r' => self.pos += 1,
                b'\n' => {
                    self.pos += 1;
                    self.line += 1;
                    return;
                }
                _ => return,
            }
        }
    }

    fn advance_counting(&mut self, to: usize) -> &'a str {
        let slice = &self.s[self.pos..to];
        self.line += slice.bytes().filter(|&c| c == b'\n').count();
        self.pos = to;
        slice
    }

    fn find(&self, from: usize, pat: &str) -> Option<usize> {
        self.s[from..].find(pat).map(|i| i + from)
    }

    fn find_ci(&self, from: usize, pat: &str) -> Option<usize> {
        let pb = pat.as_bytes();
        if pb.is_empty() || from + pb.len() > self.b.len() {
            return None;
        }
        (from..=self.b.len() - pb.len()).find(|&i| self.b[i..i + pb.len()].eq_ignore_ascii_case(pb))
    }

    /// Passende `}` zu einer `{` bei `open` finden (Klammern und Strings beachten).
    fn match_brace(&self, open: usize) -> Option<usize> {
        match_brace_bytes(self.b, open)
    }

    /// Zitierten Attributwert ab `self.pos` (öffnendes `q`) lesen.
    ///
    /// Liefert (Wert, Index des schließenden `q`). Innerhalb `{…}` sind Klammern,
    /// Strings und Escapes erlaubt; `\q` steht dort wie im Literal für das Zeichen
    /// `q` selbst (`title="{\"x\"}"` → Ausdruck `"x"`).
    fn quoted_attr_value(&self, q: u8) -> Option<(String, usize)> {
        let mut out = String::new();
        let mut i = self.pos + 1;
        let mut from = i;
        let mut depth = 0usize;
        let mut in_str: Option<u8> = None;
        while i < self.b.len() {
            let c = self.b[i];
            if let Some(sq) = in_str {
                // Innerhalb eines Strings im Ausdruck bleiben Escapes dem Ausdruck überlassen.
                if c == b'\\' {
                    i = self.skip_escape(i);
                    continue;
                }
                if c == sq {
                    in_str = None;
                }
                i += 1;
                continue;
            }
            match c {
                b'"' | b'\'' if depth > 0 => {
                    in_str = Some(c);
                    i += 1;
                }
                b'{' => {
                    depth += 1;
                    i += 1;
                }
                b'(' | b'[' if depth > 0 => {
                    depth += 1;
                    i += 1;
                }
                b'}' | b')' | b']' if depth > 0 => {
                    depth -= 1;
                    i += 1;
                }
                b'\\' if self.b.get(i + 1) == Some(&q) => {
                    out.push_str(&self.s[from..i]);
                    out.push(q as char);
                    i += 2;
                    from = i;
                }
                _ if c == q => {
                    out.push_str(&self.s[from..i]);
                    return Some((out, i));
                }
                _ => i += 1,
            }
        }
        None
    }

    /// Position hinter `\\` + nächstem Zeichen (UTF-8-sicher).
    fn skip_escape(&self, i: usize) -> usize {
        let mut j = i + 1;
        if let Some(c) = self.s[j..].chars().next() {
            j += c.len_utf8();
        }
        j
    }

    fn seq(&mut self, stop: Stop) -> (Vec<Seg>, Term) {
        let mut segs: Vec<Seg> = vec![];
        let mut text = String::new();
        let mut text_line = self.line;

        // Text bis hierher als Segment abschließen.
        fn flush(segs: &mut Vec<Seg>, text: &mut String, text_line: usize, trim_indent: bool) {
            if trim_indent {
                let keep = text.trim_end_matches([' ', '\t']).len();
                text.truncate(keep);
            }
            if !text.is_empty() {
                segs.push(Seg::Text(std::mem::take(text), text_line));
            }
        }

        loop {
            if self.pos >= self.b.len() {
                flush(&mut segs, &mut text, text_line, false);
                return (segs, Term::Eof);
            }
            if text.is_empty() {
                text_line = self.line;
            }
            let c = self.b[self.pos];

            // Code-Block mit ``` – unverändert übernehmen. Die Zaunlänge zählt:
            // ein Zaun aus vier Backticks umschließt auch Code mit ``` darin.
            if (c == b'`' || c == b'~') && self.at_line_start(self.pos) {
                let run = self.b[self.pos..].iter().take_while(|&&x| x == c).count();
                if run >= 3 {
                    let fence = std::iter::repeat_n(c as char, run).collect::<String>();
                    let after_open = self.find(self.pos, "\n").map_or(self.b.len(), |i| i + 1);
                    let mut end = self.b.len();
                    let mut search = after_open;
                    while let Some(nl_rel) = self.s[search..].find(&fence) {
                        let at = search + nl_rel;
                        if self.at_line_start(at) {
                            end = self.find(at, "\n").map_or(self.b.len(), |i| i + 1);
                            break;
                        }
                        search = at + fence.len();
                    }
                    let chunk = self.advance_counting(end);
                    text.push_str(chunk);
                    continue;
                }
            }

            match c {
                b'\n' => {
                    text.push('\n');
                    self.pos += 1;
                    self.line += 1;
                }
                b'\\' => {
                    let next_len = self.s[self.pos + 1..].chars().next().map_or(0, char::len_utf8);
                    let end = self.pos + 1 + next_len;
                    let chunk = self.advance_counting(end);
                    text.push_str(chunk);
                }
                b'`' => {
                    let run = self.b[self.pos..].iter().take_while(|&&x| x == b'`').count();
                    let pat = "`".repeat(run);
                    let close = self.find(self.pos + run, &pat).filter(|&e| !self.s[self.pos..e].contains("\n\n"));
                    let end = close.map_or(self.pos + run, |e| e + run);
                    let chunk = self.advance_counting(end);
                    text.push_str(chunk);
                }
                b'$' => {
                    // Formeln unverändert übernehmen, damit `<`/`{` darin Text bleiben.
                    let end = self.math_span(self.pos).unwrap_or(self.pos + 1);
                    let chunk = self.advance_counting(end);
                    text.push_str(chunk);
                }
                b'<' if self.starts(self.pos, "<!--") => {
                    let end = self.comment_end(self.pos);
                    let chunk = self.advance_counting(end);
                    // Kommentare verschwinden spurlos – auch ihre Leerzeilen, sonst
                    // zerreißt ein mehrzeiliger Kommentar den Absatz. Danach beginnt
                    // ein neues Textsegment, damit die Zeilennummern stimmen.
                    if chunk.contains('\n') {
                        flush(&mut segs, &mut text, text_line, false);
                    }
                }
                b'<' => {
                    let Some((closing, name)) = self.tag_name(self.pos, stop) else {
                        text.push('<');
                        self.pos += 1;
                        continue;
                    };
                    let start = self.pos;
                    let line = self.line;
                    let at_start = self.at_line_start(start);
                    if closing {
                        let end = self.find(start, ">").map_or(self.b.len(), |e| e + 1);
                        self.advance_counting(end);
                        if let Stop::Close(expected) = stop {
                            if expected == name {
                                flush(&mut segs, &mut text, text_line, at_start && self.rest_blank(self.pos));
                                return (segs, Term::Close);
                            }
                            if crate::compiler::norm_key(expected) == crate::compiler::norm_key(&name) {
                                self.err_hint(
                                    line,
                                    format!("</{name}> passt nicht zu <{expected}> – Öffnen und Schließen müssen exakt gleich geschrieben sein"),
                                    format!("schreibe </{expected}>"),
                                );
                                flush(&mut segs, &mut text, text_line, at_start && self.rest_blank(self.pos));
                                return (segs, Term::Close);
                            }
                        }
                        self.err(line, format!("</{name}> ohne passendes <{name}>"));
                        continue;
                    }

                    let Some((attrs, self_closing)) = self.attrs(start + 1 + name.len()) else {
                        self.err(line, format!("<{name} …> wird nicht mit > geschlossen"));
                        self.pos = self.b.len();
                        continue;
                    };

                    let lower = name.to_ascii_lowercase();
                    match lower.as_str() {
                        "svg" => {
                            let source = if self_closing {
                                String::new()
                            } else {
                                let Some(end) = self.svg_end(self.pos) else {
                                    self.err(line, "<svg> wird nicht mit </svg> geschlossen");
                                    self.pos = self.b.len();
                                    continue;
                                };
                                self.advance_counting(end);
                                self.s[start..self.pos].to_string()
                            };
                            let block = at_start && self.rest_blank(self.pos);
                            flush(&mut segs, &mut text, text_line, block);
                            segs.push(Seg::Node(Item::Svg { source, attrs, line }, block, line));
                            if block {
                                self.skip_rest_of_line();
                            }
                        }
                        "style" | "typst" => {
                            // `<style/>` und `<typst/>` haben keinen Inhalt.
                            if self_closing {
                                let block = at_start && self.rest_blank(self.pos);
                                flush(&mut segs, &mut text, text_line, block);
                                if block {
                                    self.skip_rest_of_line();
                                }
                                continue;
                            }
                            let close = format!("</{lower}>");
                            let content_start = self.pos;
                            let content_line = self.line;
                            let Some(end) = self.find_ci(self.pos, &close) else {
                                self.err(line, format!("<{name}> wird nicht mit {close} geschlossen"));
                                self.pos = self.b.len();
                                continue;
                            };
                            let content = self.s[content_start..end].to_string();
                            self.advance_counting(end + close.len());
                            let block = at_start && self.rest_blank(self.pos);
                            if lower == "style" {
                                self.styles.push((content, content_line));
                                if block {
                                    flush(&mut segs, &mut text, text_line, true);
                                    self.skip_rest_of_line();
                                }
                            } else {
                                flush(&mut segs, &mut text, text_line, block);
                                segs.push(Seg::Node(Item::Raw { code: content, line: content_line }, block, line));
                                if block {
                                    self.skip_rest_of_line();
                                }
                            }
                        }
                        _ => {
                            let children = if self_closing {
                                vec![]
                            } else {
                                if at_start && self.rest_blank(self.pos) {
                                    self.skip_rest_of_line();
                                }
                                let (child_segs, term) = self.seq(Stop::Close(name.as_str()));
                                if term != Term::Close {
                                    self.err_hint(
                                        line,
                                        format!("<{name}> wird nicht geschlossen"),
                                        format!("füge </{name}> hinzu oder schreibe <{name} … />"),
                                    );
                                }
                                self.assemble(child_segs, true)
                            };
                            let block = at_start && self.rest_blank(self.pos);
                            flush(&mut segs, &mut text, text_line, block);
                            let el = Element { name, attrs, children, self_closing, block, line };
                            segs.push(Seg::Node(Item::Element(el), block, line));
                            if block {
                                self.skip_rest_of_line();
                            }
                        }
                    }
                }
                b'{' => {
                    let start = self.pos;
                    let line = self.line;
                    let at_start = self.at_line_start(start);
                    let Some(close) = self.match_brace(start) else {
                        self.err_hint(line, "`{` wird nicht geschlossen", "für eine geschweifte Klammer im Text schreibe \\{");
                        text.push('{');
                        self.pos += 1;
                        continue;
                    };
                    let inner = self.s[start + 1..close].trim().to_string();
                    self.advance_counting(close + 1);
                    let alone = at_start && self.rest_blank(self.pos);

                    // Bild-Attribute `![…](…){width=5cm}` bleiben Text für Markdown
                    if text.ends_with(')')
                        && let Some((k, v)) = inner.split_once('=')
                        && !v.starts_with('=')
                        && k.chars().all(|c| c.is_ascii_alphabetic() || c == '-')
                    {
                        text.push_str(&format!("{{{inner}}}"));
                        continue;
                    }

                    if let Some(rest) = inner.strip_prefix('#') {
                        let (kw, arg) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
                        let arg = arg.trim().to_string();
                        // Tippfehler wie `{#else}` oder `{#endif}` klar melden statt
                        // sie als `{#label}` durchzureichen.
                        if let Some(hint) = block_tippfehler(kw) {
                            self.err_hint(line, format!("unbekannter Block {{#{kw}}}"), hint);
                            continue;
                        }
                        // `{#label}` hinter Überschriften/Formeln bleibt Text für Markdown
                        if kw != "if"
                            && kw != "each"
                            && arg.is_empty()
                            && !kw.is_empty()
                            && kw.chars().all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | ':' | '.'))
                        {
                            text.push_str(&format!("{{#{kw}}}"));
                            continue;
                        }
                        if alone {
                            self.skip_rest_of_line();
                        }
                        match kw {
                            "if" => {
                                let mut branches = vec![];
                                let mut cond = arg;
                                let mut otherwise = None;
                                loop {
                                    let (body, term) = self.seq(Stop::If);
                                    let body = self.assemble(body, true);
                                    match term {
                                        Term::Else(Some(next)) => {
                                            branches.push((cond, body));
                                            cond = next;
                                        }
                                        Term::Else(None) => {
                                            branches.push((cond, body));
                                            let (els, term) = self.seq(Stop::If);
                                            otherwise = Some(self.assemble(els, true));
                                            if term != Term::EndIf {
                                                self.err(line, "{#if} wird nicht mit {/if} geschlossen");
                                            }
                                            break;
                                        }
                                        Term::EndIf => {
                                            branches.push((cond, body));
                                            break;
                                        }
                                        _ => {
                                            self.err(line, "{#if} wird nicht mit {/if} geschlossen");
                                            branches.push((cond, body));
                                            break;
                                        }
                                    }
                                }
                                let block = alone && self.rest_blank(self.pos);
                                flush(&mut segs, &mut text, text_line, block);
                                segs.push(Seg::Node(Item::If { branches, otherwise, line }, block, line));
                                if block {
                                    self.skip_rest_of_line();
                                }
                            }
                            "each" => {
                                let Some((list, binding)) = arg.rsplit_once(" as ") else {
                                    self.err_hint(line, "{#each} braucht „as“", "Beispiel: {#each posten as p, i}");
                                    continue;
                                };
                                let (item, index) = match binding.split_once(',') {
                                    Some((a, b)) => (a.trim().to_string(), Some(b.trim().to_string())),
                                    None => (binding.trim().to_string(), None),
                                };
                                let (body, term) = self.seq(Stop::Each);
                                if term != Term::EndEach {
                                    self.err(line, "{#each} wird nicht mit {/each} geschlossen");
                                }
                                let body = self.assemble(body, true);
                                let block = alone && self.rest_blank(self.pos);
                                flush(&mut segs, &mut text, text_line, block);
                                let node = Item::Each { list: list.trim().to_string(), item, index, body, line };
                                segs.push(Seg::Node(node, block, line));
                                if block {
                                    self.skip_rest_of_line();
                                }
                            }
                            other => self.err_hint(line, format!("unbekannter Block {{#{other}}}"), "erlaubt sind {#if …} und {#each … as …}"),
                        }
                    } else if let Some(rest) = inner.strip_prefix(':') {
                        let rest = rest.trim();
                        if stop != Stop::If {
                            self.err(line, format!("{{:{rest}}} außerhalb von {{#if}}"));
                            continue;
                        }
                        // Wortgrenze: nur `{:else}` und `{:else if bedingung}`.
                        let after = rest.strip_prefix("else").filter(|r| r.is_empty() || r.starts_with(char::is_whitespace));
                        let Some(after) = after else {
                            self.err_hint(
                                line,
                                format!("unbekannt: {{:{rest}}}"),
                                "erlaubt sind `{:else}` und `{:else if bedingung}`",
                            );
                            continue;
                        };
                        let after = after.trim_start();
                        let term = if after.is_empty() {
                            Term::Else(None)
                        } else if let Some(cond) = after.strip_prefix("if").filter(|c| c.starts_with(char::is_whitespace)) {
                            Term::Else(Some(cond.trim().to_string()))
                        } else {
                            self.err_hint(
                                line,
                                format!("unbekannt: {{:{rest}}}"),
                                "erlaubt sind `{:else}` und `{:else if bedingung}`",
                            );
                            continue;
                        };
                        flush(&mut segs, &mut text, text_line, alone);
                        if alone {
                            self.skip_rest_of_line();
                        }
                        return (segs, term);
                    } else if let Some(rest) = inner.strip_prefix('/') {
                        let term = match rest.trim() {
                            "if" if stop == Stop::If => Term::EndIf,
                            "each" if stop == Stop::Each => Term::EndEach,
                            other => {
                                self.err(line, format!("{{/{other}}} ohne passenden Anfang"));
                                continue;
                            }
                        };
                        // Rest der Zeile nicht verbrauchen: der Aufrufer prüft daran, ob der Block allein steht.
                        flush(&mut segs, &mut text, text_line, alone);
                        return (segs, term);
                    } else if let Some(rest) = inner.strip_prefix('@') {
                        // Wortgrenze: nur `{@let name = ausdruck}` ist erlaubt.
                        let after = rest
                            .strip_prefix("let")
                            .filter(|r| r.is_empty() || r.starts_with(char::is_whitespace) || r.starts_with('='));
                        let Some(rest) = after else {
                            self.err_hint(line, format!("unbekannt: {{@{rest}}}"), "erlaubt ist nur `{@let name = ausdruck}`");
                            continue;
                        };
                        let Some((name, expr)) = rest.split_once('=') else {
                            self.err_hint(line, "{@let} braucht ein =", "Beispiel: {@let summe = a + b}");
                            continue;
                        };
                        flush(&mut segs, &mut text, text_line, alone);
                        let node = Item::Let { name: name.trim().to_string(), expr: expr.trim().to_string(), line };
                        segs.push(Seg::Node(node, alone, line));
                        if alone {
                            self.skip_rest_of_line();
                        }
                    } else {
                        if inner.is_empty() {
                            self.err(line, "leerer Ausdruck {}");
                            continue;
                        }
                        flush(&mut segs, &mut text, text_line, false);
                        segs.push(Seg::Node(Item::Expr { expr: inner, line }, false, line));
                    }
                }
                _ => {
                    // Normalen Text bis zum nächsten Sonderzeichen übernehmen.
                    let end = self.b[self.pos..]
                        .iter()
                        .position(|c| matches!(c, b'\n' | b'\\' | b'`' | b'$' | b'<' | b'{' | b'~'))
                        .map_or(self.b.len(), |e| self.pos + e.max(1));
                    let chunk = self.advance_counting(end);
                    text.push_str(chunk);
                }
            }
        }
    }

    /// Prüft, ob bei `at` ein Tag beginnt. Liefert (schließend?, Name).
    ///
    /// Tolerant wie in CommonMark-Erweiterungen: `<` ist nur dann ein Tag, wenn
    /// der Name zu einem eingebauten Element gehört (`cmp`, `slot`, `style` …),
    /// großgeschrieben ist (Komponenten wie `<Logo/>`) oder im Dokument ein
    /// passendes Gegenstück steht – entweder ein Schließtag `</Name>` oder ein
    /// selbstschließendes `<Name … />`. Fließtext wie „Ersetze <name> durch …“
    /// bleibt so Text, statt als ungeschlossene Komponente zu gelten.
    fn tag_name<'s>(&self, at: usize, stop: Stop<'s>) -> Option<(bool, String)> {
        let mut i = at + 1;
        let closing = self.b.get(i) == Some(&b'/');
        if closing {
            i += 1;
        }
        let start = i;
        if !self.b.get(i)?.is_ascii_alphabetic() {
            return None;
        }
        while i < self.b.len() && (self.b[i].is_ascii_alphanumeric() || self.b[i] == b'-' || self.b[i] == b'_') {
            i += 1;
        }
        let name = &self.s[start..i];
        if !matches!(self.b.get(i), Some(b' ' | b'\t' | b'\n' | b'\r' | b'>' | b'/')) {
            return None;
        }
        let known = known_tag_name(name);
        let capitalized = name.chars().next().is_some_and(char::is_uppercase);
        let paired = if closing {
            // `</Name>` gehört nur dann zum Dokument, wenn der Aufrufer genau
            // dieses Element sucht oder der Name geläufig ist.
            matches!(stop, Stop::Close(expected) if crate::compiler::norm_key(expected) == crate::compiler::norm_key(name))
        } else {
            self.closed.contains(&name.to_ascii_lowercase()) || self.self_closes(i)
        };
        (known || capitalized || paired).then(|| (closing, name.to_string()))
    }

    /// Endet das Tag ab `from` (hinter dem Namen) auf `/>`?
    fn self_closes(&self, from: usize) -> bool {
        let mut quote: Option<u8> = None;
        let mut braces = 0usize;
        let mut i = from;
        while i < self.b.len() {
            let c = self.b[i];
            match (quote, c) {
                (Some(q), c) if c == q => quote = None,
                (Some(_), _) => {}
                (None, b'"' | b'\'') => quote = Some(c),
                (None, b'{') => braces += 1,
                (None, b'}') if braces > 0 => braces -= 1,
                (None, b'>') if braces == 0 => return i > from && self.b[i - 1] == b'/',
                (None, b'<') if braces == 0 => return false,
                _ => {}
            }
            i += 1;
        }
        false
    }

    /// Ende eines HTML-Kommentars ab `at` (hinter `-->`).
    fn comment_end(&self, at: usize) -> usize {
        // `<!-->` ist ein leerer Kommentar.
        if self.starts(at + 4, ">") {
            return at + 5;
        }
        // Erst hinter dem Öffner suchen, damit dessen Striche nicht als Ende gelten.
        self.find(at + 4, "-->").or_else(|| self.find(at, "-->")).map_or(self.b.len(), |e| e + 3)
    }

    /// Formel ab `at` überspringen und das Ende liefern – gleiche Regel wie in
    /// `markdown.rs`: nach `$` kein Leerraum, `\$` schließt nicht, `$$` auch
    /// über mehrere Zeilen.
    fn math_span(&self, at: usize) -> Option<usize> {
        if self.starts(at, "$$") && self.at_line_start(at) {
            return self.find(at + 2, "$$").map(|e| e + 2);
        }
        let delim = if self.starts(at, "$$") { 2 } else { 1 };
        if self.s.get(at + delim..)?.chars().next()?.is_whitespace() {
            return None;
        }
        // Nur innerhalb des Absatzes suchen – Leerzeilen beenden ihn (wie in markdown.rs).
        let mut range_end = self.b.len();
        let mut l = at;
        while let Some(nl) = self.find(l, "\n") {
            if self.rest_blank(nl + 1) {
                range_end = nl;
                break;
            }
            l = nl + 1;
        }
        let mut i = at + delim;
        while i < range_end {
            if self.b[i] == b'$'
                && self.b[i - 1] != b'\\'
                && !self.b[i - 1].is_ascii_whitespace()
                && (delim == 1 || self.b.get(i + 1) == Some(&b'$'))
            {
                return Some(i + delim);
            }
            i += 1;
        }
        None
    }

    /// Ende eines `<svg>`-Elements ab `from` (hinter dem passenden `</svg>`);
    /// verschachtelte `<svg>` werden mitgezählt.
    fn svg_end(&self, from: usize) -> Option<usize> {
        let mut depth = 1usize;
        let mut i = from;
        loop {
            let close = self.find_ci(i, "</svg")?;
            let mut open = self.find_ci(i, "<svg");
            while let Some(o) = open {
                if o >= close {
                    break;
                }
                // `<svg …/>` schachtelt nicht.
                if !self.self_closes(o + 4) {
                    depth += 1;
                }
                open = self.find_ci(o + 4, "<svg");
            }
            depth -= 1;
            if depth == 0 {
                return self.find(close, ">").map(|e| e + 1);
            }
            i = close + 5;
        }
    }

    /// Attribute ab `from` bis `>` oder `/>` lesen. Setzt `pos` hinter das Tag.
    fn attrs(&mut self, from: usize) -> Option<(Vec<Attr>, bool)> {
        self.advance_counting(from);
        let mut attrs = vec![];
        loop {
            while self.pos < self.b.len() && self.b[self.pos].is_ascii_whitespace() {
                if self.b[self.pos] == b'\n' {
                    self.line += 1;
                }
                self.pos += 1;
            }
            match self.b.get(self.pos)? {
                b'>' => {
                    self.pos += 1;
                    return Some((attrs, false));
                }
                b'/' if self.b.get(self.pos + 1) == Some(&b'>') => {
                    self.pos += 2;
                    return Some((attrs, true));
                }
                _ => {}
            }
            let line = self.line;
            let start = self.pos;
            while self.pos < self.b.len()
                && !self.b[self.pos].is_ascii_whitespace()
                && !matches!(self.b[self.pos], b'=' | b'>' | b'/')
            {
                self.pos += 1;
            }
            let name = self.s[start..self.pos].to_string();
            if name.is_empty() {
                self.err(line, format!("unerwartetes Zeichen im Tag: {:?}", self.b[self.pos] as char));
                self.pos += 1;
                continue;
            }
            // Leerraum um `=` erlauben (`a = "b"`, `a= "b"`, `a ="b"`).
            let mut eq = self.pos;
            while self.b.get(eq).is_some_and(u8::is_ascii_whitespace) {
                eq += 1;
            }
            if self.b.get(eq) != Some(&b'=') {
                self.push_attr(&mut attrs, Attr { name, value: AttrValue::Flag, line });
                continue;
            }
            self.advance_counting(eq + 1);
            while self.b.get(self.pos).is_some_and(u8::is_ascii_whitespace) {
                let next = self.pos + 1;
                self.advance_counting(next);
            }
            match self.b.get(self.pos)? {
                q @ (b'"' | b'\'') => {
                    let Some((raw, end)) = self.quoted_attr_value(*q) else {
                        self.err(line, format!("Attributwert von `{name}` wird nicht geschlossen (offenes `{{…}}` oder fehlendes Anführungszeichen)"));
                        return None;
                    };
                    self.advance_counting(end + 1);
                    let val = if name == "style" { AttrValue::Str(raw) } else { string_attr(&raw) };
                    self.push_attr(&mut attrs, Attr { name, value: val, line });
                }
                b'{' => {
                    let end = self.match_brace(self.pos)?;
                    let expr = self.s[self.pos + 1..end].trim().to_string();
                    self.advance_counting(end + 1);
                    self.push_attr(&mut attrs, Attr { name, value: AttrValue::Expr(expr), line });
                }
                _ => {
                    let start = self.pos;
                    while self.pos < self.b.len() && !self.b[self.pos].is_ascii_whitespace() && !matches!(self.b[self.pos], b'>' | b'/') {
                        self.pos += 1;
                    }
                    let val = AttrValue::Str(self.s[start..self.pos].to_string());
                    self.push_attr(&mut attrs, Attr { name, value: val, line });
                }
            }
        }
    }

    /// Segmente zu Blöcken zusammensetzen: Text + Platzhalter → Markdown.
    fn assemble(&mut self, segs: Vec<Seg>, dedent: bool) -> Vec<Block> {
        let mut md = String::new();
        let mut line_map: Vec<usize> = vec![];
        let mut items: Vec<Option<Item>> = vec![];

        // Invariante: map.len() == Anzahl Zeilen in md; map[i] = Quellzeile von Zeile i.
        fn push(md: &mut String, map: &mut Vec<usize>, s: &str, mut line: usize) {
            if map.is_empty() {
                map.push(line);
            } else if md.ends_with('\n') {
                *map.last_mut().expect("nicht leer") = line;
            }
            for ch in s.chars() {
                md.push(ch);
                if ch == '\n' {
                    line += 1;
                    map.push(line);
                }
            }
        }

        for seg in segs {
            match seg {
                Seg::Text(t, l) => push(&mut md, &mut line_map, &t, l),
                Seg::Node(item, block, l) => {
                    let idx = items.len();
                    items.push(Some(item));
                    if block {
                        if !md.is_empty() && !md.ends_with('\n') {
                            push(&mut md, &mut line_map, "\n", l);
                        }
                        push(&mut md, &mut line_map, &format!("{BLOCK_OPEN}{idx}{BLOCK_CLOSE}\n"), l);
                    } else {
                        push(&mut md, &mut line_map, &format!("{INLINE_OPEN}{idx}{INLINE_CLOSE}"), l);
                    }
                }
            }
        }
        if dedent {
            md = dedent_text(&md);
        }
        let mut errors = vec![];
        let blocks = markdown::parse(self.file, &md, &line_map, &mut items, &mut self.footnotes, &mut errors);
        self.errors.append(&mut errors);
        blocks
    }
}

/// Passende `}` zu einer `{` bei `open` finden (Klammern und Strings beachten).
fn match_brace_bytes(b: &[u8], open: usize) -> Option<usize> {
    let mut depth = 0i32;
    let mut i = open;
    while i < b.len() {
        match b[i] {
            b'{' | b'(' | b'[' => depth += 1,
            b'}' | b')' | b']' => {
                depth -= 1;
                if depth == 0 {
                    return (b[i] == b'}').then_some(i);
                }
            }
            q @ (b'"' | b'\'') => {
                i += 1;
                while i < b.len() && b[i] != q {
                    if b[i] == b'\\' {
                        i += 1;
                    }
                    i += 1;
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

/// `"a {x} b"` → Ausdruck `"a " + str(x) + " b"`; ohne `{` bleibt es ein String.
fn string_attr(raw: &str) -> AttrValue {
    if !raw.contains('{') {
        return AttrValue::Str(raw.to_string());
    }
    let b = raw.as_bytes();
    let mut parts = vec![];
    let mut text_from = 0;
    let mut i = 0;
    while i < b.len() {
        if b[i] != b'{' {
            i += 1;
            continue;
        }
        // Klammern und Strings im Ausdruck zählen mit (`{len({'a': 1})}`).
        let Some(close) = match_brace_bytes(b, i) else { break };
        let expr = raw[i + 1..close].trim();
        if !expr.is_empty() {
            if text_from < i {
                parts.push(crate::expr::quote(&raw[text_from..i]));
            }
            parts.push(format!("__pp_str({expr})"));
            text_from = close + 1;
        }
        i = close + 1;
    }
    if parts.is_empty() {
        // Kein Ausdruck gefunden (z. B. `{}` oder offene Klammer): bleibt Text.
        return AttrValue::Str(raw.to_string());
    }
    if text_from < raw.len() {
        parts.push(crate::expr::quote(&raw[text_from..]));
    }
    AttrValue::Expr(parts.join(" + "))
}

fn dedent_text(md: &str) -> String {
    let indent_of = |l: &str| l.chars().take_while(|c| *c == ' ' || *c == '\t').map(|c| if c == '\t' { 4 } else { 1 }).sum::<usize>();
    let min = md
        .lines()
        .filter(|l| !l.trim().is_empty() && !l.starts_with(BLOCK_OPEN))
        .map(indent_of)
        .min()
        .unwrap_or(0);
    if min == 0 {
        return md.to_string();
    }
    let mut out = String::with_capacity(md.len());
    for (i, l) in md.split('\n').enumerate() {
        if i > 0 {
            out.push('\n');
        }
        let mut removed = 0;
        let mut chars = l.char_indices();
        let mut cut = 0;
        while removed < min {
            match chars.next() {
                Some((idx, ' ')) => {
                    removed += 1;
                    cut = idx + 1;
                }
                Some((idx, '\t')) => {
                    removed += 4;
                    cut = idx + 1;
                }
                _ => break,
            }
        }
        out.push_str(&l[cut..]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toleranter_text_und_komponenten() {
        let body = parse_body("Wenn a < b gilt, dann <cmp class=\"x\">**ok**</cmp>.", 1, "test.prs").unwrap();
        assert_eq!(body.blocks.len(), 1);
    }

    #[test]
    fn verschachtelte_bloecke_und_style_template() {
        let src = "{#if a}\n{#each xs as x}\n<cmp style=\"height: {x}\">{x}</cmp>\n{/each}\n{:else}\nleer\n{/if}\n";
        let body = parse_body(src, 1, "test.prs").unwrap();
        assert_eq!(body.blocks.len(), 1);
        let Block::Item(item) = &body.blocks[0] else { panic!("If erwartet") };
        assert!(matches!(item.as_ref(), Item::If { branches, otherwise: Some(_), .. } if branches.len() == 1));
    }

    #[test]
    fn fehlerfaelle_parser() {
        // Ungleiches Öffnen/Schließen
        let e = parse_body("<a4>Hallo</A4>", 1, "t.prs").unwrap_err();
        assert!(e[0].message.contains("</A4>") && e[0].message.contains("<a4>"));
        // Nicht geschlossenes {#if}
        let e = parse_body("{#if x}\nHallo", 1, "t.prs").unwrap_err();
        assert!(e[0].message.contains("{/if}"));
        // Nicht geschlossenes <cmp>
        let e = parse_body("<cmp>Hallo", 1, "t.prs").unwrap_err();
        assert!(e[0].message.contains("<cmp>"));
        // Leerer Ausdruck
        let e = parse_body("Hallo {}", 1, "t.prs").unwrap_err();
        assert!(e[0].message.contains("leerer Ausdruck"));
    }

    /// Wert eines Attributs als lesbarer Text (`str:`/`expr:`/`flag`).
    fn dump(v: &AttrValue) -> String {
        match v {
            AttrValue::Str(s) => format!("str:{s}"),
            AttrValue::Expr(e) => format!("expr:{e}"),
            AttrValue::Flag => "flag".into(),
        }
    }

    /// Rohtwert einer `title="…"`-Attributangabe (leer bei Fehler).
    fn attr_raw(src: &str) -> String {
        let body = parse_body(src, 1, "t.prs").unwrap();
        let Block::Item(item) = &body.blocks[0] else { panic!("Element erwartet") };
        let Item::Element(el) = item.as_ref() else { panic!("Element erwartet") };
        match &el.attr("title").expect("title fehlt").value {
            AttrValue::Str(s) => s.clone(),
            AttrValue::Expr(e) => e.clone(),
            AttrValue::Flag => "<flag>".into(),
        }
    }

    #[test]
    fn string_attr_balanciert_klammern_und_strings() {
        // `}` im String beendet die Interpolation nicht
        assert_eq!(dump(&string_attr("{upper('a}b')}")), "expr:__pp_str(upper('a}b'))");
        // verschachtelte Klammern (Dict-Literal)
        assert_eq!(
            dump(&string_attr("Anzahl: {len({'a': 1, 'b': 2})}")),
            "expr:\"Anzahl: \" + __pp_str(len({'a': 1, 'b': 2}))"
        );
        // Text um die Interpolation bleibt String
        assert_eq!(dump(&string_attr("Summe: {x | eur}")), "expr:\"Summe: \" + __pp_str(x | eur)");
        // ohne Interpolation bleibt es ein String
        assert_eq!(dump(&string_attr("nur Text")), "str:nur Text");
        // offene Klammer und leere Interpolation bleiben Text statt Panik
        assert_eq!(dump(&string_attr("offen {x")), "str:offen {x");
        assert_eq!(dump(&string_attr("leer {}")), "str:leer {}");
    }

    #[test]
    fn attributwert_loest_escapes_auf() {
        // `\"` innerhalb `{…}` beendet den Attributwert nicht
        assert_eq!(attr_raw("<cmp title=\"{\\\"x\\\"}\"/>"), "__pp_str(\"x\")");
        // Escapes innerhalb eines Strings im Ausdruck bleiben dem Ausdruck überlassen
        assert_eq!(attr_raw("<cmp title=\"{'a\\\"b'}\"/>"), "__pp_str('a\\\"b')");
        // im Literal wird das escapte Anführungszeichen aufgelöst
        assert_eq!(attr_raw("<cmp title=\"sag \\\"hallo\\\"\"/>"), "sag \"hallo\"");
    }

    #[test]
    fn leerzeichen_um_gleich_im_tag() {
        assert_eq!(attr_raw("<cmp title = \"a\"/>"), "a");
        assert_eq!(attr_raw("<cmp title= \"a\"/>"), "a");
        assert_eq!(attr_raw("<cmp title =\"a\"/>"), "a");
        // Flag-Attribute bleiben Flags
        let body = parse_body("<cmp disabled title = \"a\"/>", 1, "t.prs").unwrap();
        let Block::Item(item) = &body.blocks[0] else { panic!("Element erwartet") };
        let Item::Element(el) = item.as_ref() else { panic!("Element erwartet") };
        assert_eq!(el.attr("disabled").map(|a| dump(&a.value)), Some("flag".into()));
    }
}
