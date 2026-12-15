//! Markdown-Teilmenge (CommonMark-nah) plus papyros-Erweiterungen:
//! Zitate `[@key]`, Querverweise `@label`, Fußnoten, Labels `{#id}`.
//!
//! Abweichungen von CommonMark (bewusst, siehe Design):
//! - Eingerückter Text wird nie zum Code-Block (nur ``` ist Code).
//! - Platzhalter für Strukturknoten (Tags, Ausdrücke) werden eingesetzt.

use std::collections::HashMap;

use crate::ast::{Align, Block, Inline, Item};
use crate::diag::Diagnostic;
use crate::parse::{BLOCK_CLOSE, BLOCK_OPEN, INLINE_CLOSE, INLINE_OPEN};

#[derive(Clone)]
struct Line {
    text: String,
    src: usize,
}

pub fn parse(
    file: &str,
    text: &str,
    line_map: &[usize],
    items: &mut Vec<Option<Item>>,
    footnotes: &mut HashMap<String, Vec<Inline>>,
    errors: &mut Vec<Diagnostic>,
) -> Vec<Block> {
    let lines: Vec<Line> = text
        .split('\n')
        .enumerate()
        .map(|(i, t)| Line {
            text: t.trim_end_matches('\r').to_string(),
            src: line_map.get(i).copied().or_else(|| line_map.last().copied()).unwrap_or(0),
        })
        .collect();
    let mut md = Md { file, items, footnotes, errors };
    md.blocks(&lines)
}

struct Md<'a> {
    file: &'a str,
    items: &'a mut Vec<Option<Item>>,
    footnotes: &'a mut HashMap<String, Vec<Inline>>,
    errors: &'a mut Vec<Diagnostic>,
}

fn indent(s: &str) -> usize {
    s.chars().take_while(|c| *c == ' ' || *c == '\t').map(|c| if c == '\t' { 4 } else { 1 }).sum()
}

fn strip_indent(s: &str, n: usize) -> String {
    let mut removed = 0;
    let mut cut = 0;
    for (i, c) in s.char_indices() {
        if removed >= n {
            break;
        }
        match c {
            ' ' => removed += 1,
            '\t' => removed += 4,
            _ => break,
        }
        cut = i + 1;
    }
    s[cut..].to_string()
}

fn block_marker(t: &str) -> Option<usize> {
    let t = t.trim();
    let inner = t.strip_prefix(BLOCK_OPEN)?.strip_suffix(BLOCK_CLOSE)?;
    inner.parse().ok()
}

fn is_rule(t: &str) -> bool {
    let t = t.trim();
    let Some(c) = t.chars().next() else { return false };
    matches!(c, '-' | '*' | '_') && t.chars().filter(|x| !x.is_whitespace()).all(|x| x == c) && t.chars().filter(|x| *x == c).count() >= 3
}

/// Listenmarker: (geordnet, Startnummer, Länge des Markers inkl. Leerzeichen)
fn list_marker(t: &str) -> Option<(bool, u32, usize)> {
    let b = t.as_bytes();
    if b.len() >= 2 && matches!(b[0], b'-' | b'*' | b'+') && b[1] == b' ' {
        return Some((false, 1, 2));
    }
    let digits = b.iter().take_while(|c| c.is_ascii_digit()).count();
    if (1..=9).contains(&digits) && b.len() > digits + 1 && matches!(b[digits], b'.' | b')') && b[digits + 1] == b' ' {
        let n = t[..digits].parse().ok()?;
        return Some((true, n, digits + 2));
    }
    None
}

fn heading(t: &str) -> Option<(u8, &str)> {
    let level = t.bytes().take_while(|&c| c == b'#').count();
    if !(1..=6).contains(&level) {
        return None;
    }
    let rest = &t[level..];
    if rest.is_empty() {
        return Some((level as u8, ""));
    }
    rest.starts_with(' ').then(|| (level as u8, rest.trim()))
}

/// `Text {#label}` → (Text, Some(label))
fn split_label(t: &str) -> (&str, Option<String>) {
    let t = t.trim_end();
    if t.ends_with('}')
        && let Some(open) = t.rfind("{#")
    {
        let label = &t[open + 2..t.len() - 1];
        if !label.is_empty() && label.chars().all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | ':' | '.')) {
            return (t[..open].trim_end(), Some(label.to_string()));
        }
    }
    (t, None)
}

/// Schließende Rauten einer Überschrift entfernen (CommonMark: nur wenn durch
/// Leerzeichen getrennt – `# C#` bleibt `C#`).
fn strip_closing_hashes(rest: &str) -> &str {
    let t = rest.trim_end();
    let without = t.trim_end_matches('#');
    if without.len() == t.len() {
        t
    } else if without.is_empty() {
        ""
    } else if without.ends_with([' ', '\t']) {
        without.trim_end()
    } else {
        t
    }
}

/// Fußnotendefinition `[^id]: …`
fn footnote_def(t: &str) -> Option<(String, &str)> {
    let rest = t.strip_prefix("[^")?;
    let close = rest.find("]:")?;
    let id = &rest[..close];
    if id.is_empty() || id.contains(['[', ']']) {
        return None;
    }
    Some((id.to_string(), rest[close + 2..].trim()))
}

fn is_table_sep(t: &str) -> bool {
    let t = t.trim();
    t.starts_with('|') && t.contains('-') && t.chars().all(|c| matches!(c, '|' | '-' | ':' | ' '))
}

fn split_row(t: &str) -> Vec<String> {
    let t = t.trim();
    let t = t.strip_prefix('|').unwrap_or(t);
    let t = t.strip_suffix('|').unwrap_or(t);
    let c: Vec<char> = t.chars().collect();
    let n = c.len();
    let mut cells = vec![];
    let mut cur = String::new();
    let mut i = 0;
    // Nur Pipes außerhalb von Code-Spans und Formeln trennen Zellen.
    while i < n {
        match c[i] {
            '\\' if c.get(i + 1) == Some(&'|') => {
                cur.push('|');
                i += 2;
            }
            '\\' if i + 1 < n => {
                cur.push('\\');
                cur.push(c[i + 1]);
                i += 2;
            }
            '`' => {
                let run = c[i..].iter().take_while(|&&x| x == '`').count();
                let end = find_run(&c, i + run, '`', run).map(|e| e + run).unwrap_or(n);
                cur.extend(&c[i..end]);
                i = end;
            }
            '$' => {
                let end = (i + 1..n).find(|&j| c[j] == '$' && c[j - 1] != '\\').map(|e| e + 1).unwrap_or(n);
                cur.extend(&c[i..end]);
                i = end;
            }
            '|' => {
                cells.push(std::mem::take(&mut cur).trim().to_string());
                i += 1;
            }
            _ => {
                cur.push(c[i]);
                i += 1;
            }
        }
    }
    cells.push(cur.trim().to_string());
    cells
}

impl Md<'_> {
    fn take_item(&mut self, idx: usize) -> Option<Item> {
        self.items.get_mut(idx).and_then(Option::take)
    }

    /// Beginnt in dieser Zeile ein neuer Block (unterbricht einen Absatz)?
    fn interrupts(&self, lines: &[Line], i: usize) -> bool {
        let t = lines[i].text.trim_start();
        block_marker(t).is_some()
            || heading(t).is_some()
            || t.starts_with("```")
            || t.starts_with("~~~")
            || t.starts_with("$$")
            || t.starts_with('>')
            || is_rule(t)
            || list_marker(t).is_some_and(|(ordered, n, _)| !ordered || n == 1)
            || footnote_def(t).is_some()
            || (t.starts_with('|') && lines.get(i + 1).is_some_and(|n| is_table_sep(&n.text)))
    }

    fn blocks(&mut self, lines: &[Line]) -> Vec<Block> {
        let mut out = vec![];
        let mut i = 0;
        while i < lines.len() {
            let raw = &lines[i].text;
            let t = raw.trim_start();
            let src = lines[i].src;
            if t.trim().is_empty() {
                i += 1;
                continue;
            }
            if let Some(idx) = block_marker(t) {
                if let Some(item) = self.take_item(idx) {
                    out.push(Block::Item(Box::new(item)));
                }
                i += 1;
                continue;
            }
            // Zaun zählt die Backticks/Tilden: ```` ```` ```` ist ein Zaun mit vier Zeichen
            // (damit lassen sich Code-Blöcke mit ``` darin schreiben).
            let fence_ch = t.chars().next().filter(|c| *c == '`' || *c == '~');
            let fence_len = t.chars().take_while(|c| Some(*c) == fence_ch).count();
            if let (Some(fc), true) = (fence_ch, fence_len >= 3) {
                let fence: String = std::iter::repeat_n(fc, fence_len).collect();
                let lang = t[fence_len..].trim();
                let base = indent(raw);
                let mut body = vec![];
                i += 1;
                while i < lines.len() && !lines[i].text.trim_start().starts_with(&fence) {
                    body.push(strip_indent(&lines[i].text, base));
                    i += 1;
                }
                i += 1;
                out.push(Block::Code {
                    lang: (!lang.is_empty()).then(|| lang.to_string()),
                    text: body.join("\n"),
                    line: src,
                });
                continue;
            }
            if let Some(rest) = t.strip_prefix("$$") {
                let mut tex = String::new();
                let after;
                if let Some(end) = rest.find("$$") {
                    tex.push_str(&rest[..end]);
                    after = rest[end + 2..].to_string();
                    i += 1;
                } else {
                    tex.push_str(rest);
                    i += 1;
                    let mut tail = String::new();
                    while i < lines.len() {
                        let l = &lines[i].text;
                        i += 1;
                        if let Some(end) = l.find("$$") {
                            tex.push('\n');
                            tex.push_str(&l[..end]);
                            tail = l[end + 2..].to_string();
                            break;
                        }
                        tex.push('\n');
                        tex.push_str(l);
                    }
                    after = tail;
                }
                let (_, label) = split_label(&format!("x {}", after.trim()));
                out.push(Block::Math { tex: tex.trim().to_string(), label, line: src });
                continue;
            }
            if let Some((level, rest)) = heading(t) {
                let rest = strip_closing_hashes(rest).trim_end();
                let (text, label) = split_label(rest);
                let body = self.inlines(text, src);
                out.push(Block::Heading { level, body, label, line: src });
                i += 1;
                continue;
            }
            if is_rule(t) {
                out.push(Block::Rule { line: src });
                i += 1;
                continue;
            }
            if t.starts_with('>') {
                let mut inner = vec![];
                while i < lines.len() {
                    let l = lines[i].text.trim_start();
                    if let Some(r) = l.strip_prefix('>') {
                        inner.push(Line { text: r.strip_prefix(' ').unwrap_or(r).to_string(), src: lines[i].src });
                    } else if !l.is_empty() && !self.interrupts(lines, i) && !inner.is_empty() {
                        inner.push(lines[i].clone());
                    } else {
                        break;
                    }
                    i += 1;
                }
                let body = self.blocks(&inner);
                out.push(Block::Quote { body, line: src });
                continue;
            }
            if let Some((ordered, start, _)) = list_marker(t) {
                let (block, next) = self.list(lines, i, ordered, start);
                out.push(block);
                i = next;
                continue;
            }
            if t.starts_with('|') && lines.get(i + 1).is_some_and(|n| is_table_sep(&n.text)) {
                let header = split_row(t);
                let aligns = split_row(&lines[i + 1].text)
                    .iter()
                    .map(|c| match (c.starts_with(':'), c.ends_with(':')) {
                        (true, true) => Align::Center,
                        (false, true) => Align::Right,
                        (true, false) => Align::Left,
                        _ => Align::None,
                    })
                    .collect();
                i += 2;
                let mut rows = vec![];
                while i < lines.len() && lines[i].text.trim_start().starts_with('|') {
                    let row_line = lines[i].src;
                    rows.push(split_row(&lines[i].text).iter().map(|c| self.inlines(c, row_line)).collect());
                    i += 1;
                }
                let header = header.iter().map(|c| self.inlines(c, src)).collect();
                out.push(Block::Table { aligns, header, rows, line: src });
                continue;
            }
            if let Some((id, first)) = footnote_def(t) {
                let mut text = first.to_string();
                i += 1;
                while i < lines.len() && indent(&lines[i].text) >= 2 && !lines[i].text.trim().is_empty() {
                    text.push('\n');
                    text.push_str(lines[i].text.trim());
                    i += 1;
                }
                let body = self.inlines(&text, src);
                self.footnotes.insert(id, body);
                continue;
            }

            // Absatz
            let mut para = vec![t.to_string()];
            i += 1;
            while i < lines.len() && !lines[i].text.trim().is_empty() && !self.interrupts(lines, i) {
                para.push(lines[i].text.trim_start().to_string());
                i += 1;
            }
            let body = self.inlines(&para.join("\n"), src);
            out.push(Block::Paragraph { body, line: src });
        }
        out
    }

    fn list(&mut self, lines: &[Line], mut i: usize, ordered: bool, start: u32) -> (Block, usize) {
        let src = lines[i].src;
        let base = indent(&lines[i].text);
        let mut items = vec![];
        while i < lines.len() {
            let raw = &lines[i].text;
            let t = raw.trim_start();
            if indent(raw) != base && !items.is_empty() {
                break;
            }
            let Some((o, _, mlen)) = list_marker(t) else { break };
            if o != ordered {
                break;
            }
            let content_indent = base + mlen;
            let mut item_lines = vec![Line { text: t[mlen..].to_string(), src: lines[i].src }];
            i += 1;
            while i < lines.len() {
                let l = &lines[i].text;
                if l.trim().is_empty() {
                    let next = lines[i + 1..].iter().find(|n| !n.text.trim().is_empty());
                    if next.is_some_and(|n| indent(&n.text) >= content_indent) {
                        item_lines.push(Line { text: String::new(), src: lines[i].src });
                        i += 1;
                        continue;
                    }
                    break;
                }
                if indent(l) >= content_indent {
                    item_lines.push(Line { text: strip_indent(l, content_indent), src: lines[i].src });
                    i += 1;
                    continue;
                }
                if indent(l) <= base && (list_marker(l.trim_start()).is_some() || self.interrupts(lines, i)) {
                    break;
                }
                if self.interrupts(lines, i) {
                    break;
                }
                // Faule Fortsetzung des Absatzes
                item_lines.push(Line { text: l.trim_start().to_string(), src: lines[i].src });
                i += 1;
            }
            items.push(self.blocks(&item_lines));
            // Leerzeilen zwischen Punkten erlauben
            let mut j = i;
            while j < lines.len() && lines[j].text.trim().is_empty() {
                j += 1;
            }
            if j < lines.len()
                && j > i
                && indent(&lines[j].text) == base
                && list_marker(lines[j].text.trim_start()).is_some_and(|(o, _, _)| o == ordered)
            {
                i = j;
            }
        }
        (Block::List { ordered, start, items, line: src }, i)
    }

    /// `{ausdruck}` in einer Markdown-URL/einem Bildpfad ist nicht auflösbar: das
    /// würde sonst als Platzhalter-Zeichen im Dokument landen – also melden.
    fn ausdruck_im_ziel(&mut self, c: &[char], line: usize, was: &str, hint: &str) {
        if !has_placeholder(c) {
            return;
        }
        self.errors.push(
            Diagnostic::error(format!("expression `{{...}}` is not supported in {was}")).at(self.file, line).hint(hint),
        );
    }

    pub fn inlines(&mut self, s: &str, line: usize) -> Vec<Inline> {
        let chars: Vec<char> = s.chars().collect();
        self.inline_range(&chars, line)
    }

    fn inline_range(&mut self, c: &[char], line: usize) -> Vec<Inline> {
        let mut out: Vec<Inline> = vec![];
        let mut buf = String::new();
        let n = c.len();
        let mut i = 0;

        macro_rules! flush {
            () => {
                if !buf.is_empty() {
                    out.push(Inline::Text(std::mem::take(&mut buf)));
                }
            };
        }

        while i < n {
            let ch = c[i];
            match ch {
                '\\' if i + 1 < n && c[i + 1] == '\n' => {
                    flush!();
                    out.push(Inline::LineBreak);
                    i += 2;
                }
                '\\' if i + 1 < n && c[i + 1].is_ascii_punctuation() => {
                    buf.push(c[i + 1]);
                    i += 2;
                }
                '\n' => {
                    let hard = buf.ends_with("  ");
                    let keep = buf.trim_end_matches(' ').len();
                    buf.truncate(keep);
                    flush!();
                    out.push(if hard { Inline::LineBreak } else { Inline::SoftBreak });
                    i += 1;
                    while i < n && c[i] == ' ' {
                        i += 1;
                    }
                }
                '`' => {
                    let run = c[i..].iter().take_while(|&&x| x == '`').count();
                    if let Some(end) = find_run(c, i + run, '`', run) {
                        flush!();
                        let code: String = c[i + run..end].iter().collect();
                        let code = code.strip_prefix(' ').and_then(|x| x.strip_suffix(' ')).map_or(code.clone(), str::to_string);
                        out.push(Inline::Code(code.replace('\n', " ")));
                        i = end + run;
                    } else {
                        buf.extend(&c[i..i + run]);
                        i += run;
                    }
                }
                '$' => {
                    // `$$…$$` mitten im Absatz ist ebenfalls eine Formel.
                    let delim = if starts_with(c, i + 1, "$") { 2 } else { 1 };
                    let close = (i + delim < n && !c[i + delim].is_whitespace())
                        .then(|| {
                            (i + delim..n)
                                .find(|&j| {
                                    c[j] == '$'
                                        && c[j - 1] != '\\'
                                        && !c[j - 1].is_whitespace()
                                        && (delim == 1 || c.get(j + 1) == Some(&'$'))
                                })
                                .map(|j| j + delim)
                        })
                        .flatten();
                    if let Some(end) = close {
                        flush!();
                        out.push(Inline::Math(c[i + delim..end - delim].iter().collect()));
                        i = end;
                    } else {
                        buf.extend(&c[i..i + delim]);
                        i += delim;
                    }
                }
                '*' | '_' => {
                    let run = c[i..].iter().take_while(|&&x| x == ch).count();
                    let prev_alnum = i > 0 && c[i - 1].is_alphanumeric();
                    let next_ok = i + run < n && !c[i + run].is_whitespace();
                    let can_open = next_ok && !(ch == '_' && prev_alnum);
                    if can_open && run >= 3
                        && let Some(end) = find_closer(c, i + 3, ch, 3)
                    {
                        flush!();
                        let inner = self.inline_range(&c[i + 3..end], line_at(c, line, i));
                        out.push(Inline::Strong(vec![Inline::Emph(inner)]));
                        i = end + 3;
                        continue;
                    }
                    if can_open && run >= 2
                        && let Some(end) = find_closer(c, i + 2, ch, 2)
                    {
                        flush!();
                        let inner = self.inline_range(&c[i + 2..end], line_at(c, line, i));
                        out.push(Inline::Strong(inner));
                        i = end + 2;
                        continue;
                    }
                    if can_open
                        && let Some(end) = find_closer(c, i + 1, ch, 1)
                    {
                        flush!();
                        let inner = self.inline_range(&c[i + 1..end], line_at(c, line, i));
                        out.push(Inline::Emph(inner));
                        i = end + 1;
                        continue;
                    }
                    buf.extend(&c[i..i + run]);
                    i += run;
                }
                '~' if starts_with(c, i, "~~") => {
                    // GFM-Durchstreichen `~~…~~`; ein einzelnes Tilde bleibt Text.
                    let close = (i + 3 < n && !c[i + 2].is_whitespace())
                        .then(|| find_closer(c, i + 3, '~', 2))
                        .flatten();
                    if let Some(end) = close {
                        flush!();
                        let inner = self.inline_range(&c[i + 2..end], line_at(c, line, i));
                        out.push(Inline::Strike(inner));
                        i = end + 2;
                    } else {
                        buf.push('~');
                        i += 1;
                    }
                }
                '!' if i + 1 < n && c[i + 1] == '[' => {
                    if let Some((alt, url, end)) = link_parts(c, i + 1) {
                        flush!();
                        let at = line_at(c, line, i);
                        let mut width = None;
                        let mut j = end;
                        if j < n && c[j] == '{'
                            && let Some(close) = (j..n).find(|&k| c[k] == '}')
                        {
                            let attr: String = c[j + 1..close].iter().collect();
                            if let Some(w) = attr.trim().strip_prefix("width=") {
                                width = Some(w.trim().to_string());
                                j = close + 1;
                            }
                        }
                        // `{ausdruck}` in Pfad/Alternativtext kann Markdown nicht auflösen.
                        let url_chars: Vec<char> = url.chars().collect();
                        self.ausdruck_im_ziel(&alt, at, "Markdown image alt text", IMG_HINT);
                        self.ausdruck_im_ziel(&url_chars, at, "Markdown image path `![...]({...})`", IMG_HINT);
                        let alt = strip_placeholders(&alt);
                        let src = strip_placeholders(&url_chars);
                        out.push(Inline::Image { src, alt, width, line: at });
                        i = j;
                    } else {
                        buf.push('!');
                        i += 1;
                    }
                }
                '^' if i + 1 < n && c[i + 1] == '[' => {
                    if let Some(close) = match_bracket(c, i + 1) {
                        flush!();
                        let inner = self.inline_range(&c[i + 2..close], line_at(c, line, i));
                        out.push(Inline::Footnote(inner));
                        i = close + 1;
                    } else {
                        buf.push('^');
                        i += 1;
                    }
                }
                '[' => {
                    let Some(close) = match_bracket(c, i) else {
                        buf.push('[');
                        i += 1;
                        continue;
                    };
                    let inner: String = c[i + 1..close].iter().collect();
                    if let Some(id) = inner.strip_prefix('^') {
                        flush!();
                        out.push(Inline::FootnoteRef { id: id.to_string(), line: line_at(c, line, i) });
                        i = close + 1;
                        continue;
                    }
                    if inner.trim_start().starts_with('@')
                        && let Some(cites) = parse_cites(&inner)
                    {
                        flush!();
                        out.push(Inline::Cite(cites));
                        i = close + 1;
                        continue;
                    }
                    if let Some((text, url, end)) = link_parts(c, i) {
                        flush!();
                        let at = line_at(c, line, i);
                        let body = self.inline_range(&text, at);
                        let url_chars: Vec<char> = url.chars().collect();
                        self.ausdruck_im_ziel(&url_chars, at, "Markdown link URL `[...]({...})`", LINK_HINT);
                        let url = strip_placeholders(&url_chars);
                        out.push(Inline::Link { url, body });
                        i = end;
                        continue;
                    }
                    buf.push('[');
                    i += 1;
                }
                '@' if (i == 0 || matches!(c[i - 1], ' ' | '\n' | '(' | '[' | '\u{a0}'))
                    && i + 1 < n
                    && c[i + 1].is_alphabetic() =>
                {
                    let mut j = i + 1;
                    while j < n && (c[j].is_alphanumeric() || matches!(c[j], '-' | '_' | ':' | '.')) {
                        j += 1;
                    }
                    while j > i + 1 && matches!(c[j - 1], '.' | ':' | '-') {
                        j -= 1;
                    }
                    flush!();
                    out.push(Inline::Ref(c[i + 1..j].iter().collect()));
                    i = j;
                }
                'h' if (i == 0 || !c[i - 1].is_alphanumeric())
                    && (starts_with(c, i, "http://") || starts_with(c, i, "https://")) =>
                {
                    let mut j = i;
                    while j < n && !c[j].is_whitespace() && !matches!(c[j], '<' | '>' | INLINE_OPEN) {
                        j += 1;
                    }
                    while j > i && matches!(c[j - 1], '.' | ',' | ';' | ':' | '!' | '?' | ')' | '"' | '\'') {
                        j -= 1;
                    }
                    flush!();
                    let url: String = c[i..j].iter().collect();
                    out.push(Inline::Link { url: url.clone(), body: vec![Inline::Text(url)] });
                    i = j;
                }
                '<' if starts_with(c, i + 1, "http") => {
                    if let Some(end) = (i..n).find(|&j| c[j] == '>') {
                        flush!();
                        let url: String = c[i + 1..end].iter().collect();
                        out.push(Inline::Link { url: url.clone(), body: vec![Inline::Text(url)] });
                        i = end + 1;
                    } else {
                        buf.push('<');
                        i += 1;
                    }
                }
                '-' if starts_with(c, i, "---") => {
                    buf.push('—');
                    i += 3;
                }
                '-' if starts_with(c, i, "--") => {
                    buf.push('–');
                    i += 2;
                }
                '&' => {
                    if let Some((decoded, next)) = decode_html_entity(c, i) {
                        buf.push(decoded);
                        i = next;
                    } else {
                        buf.push('&');
                        i += 1;
                    }
                }
                INLINE_OPEN => {
                    let end = (i..n).find(|&j| c[j] == INLINE_CLOSE).unwrap_or(n);
                    let idx: String = c[i + 1..end].iter().collect();
                    flush!();
                    if let Some(item) = idx.parse().ok().and_then(|idx: usize| self.take_item(idx)) {
                        out.push(Inline::Item(Box::new(item)));
                    }
                    i = end + 1;
                }
                _ => {
                    buf.push(ch);
                    i += 1;
                }
            }
        }
        flush!();
        out
    }
}

/// HTML-Entity ab `at` (`&lt;`, `&amp;`, `&#123;`, `&#x1F600;` …) decodieren.
/// Unbekannte Sequenzen bleiben unverändert als Rohtext stehen.
fn decode_html_entity(c: &[char], at: usize) -> Option<(char, usize)> {
    if c.get(at) != Some(&'&') {
        return None;
    }
    let max_end = (at + 34).min(c.len());
    let semi = (at + 1..max_end).find(|&j| c[j] == ';')?;
    if semi == at + 1 {
        return None;
    }
    let body: String = c[at + 1..semi].iter().collect();
    let ch = if let Some(num) = body.strip_prefix('#') {
        let code = if let Some(hex) = num.strip_prefix('x').or_else(|| num.strip_prefix('X')) {
            if hex.is_empty() || hex.len() > 6 || !hex.chars().all(|x| x.is_ascii_hexdigit()) {
                return None;
            }
            u32::from_str_radix(hex, 16).ok()?
        } else {
            if num.is_empty() || num.len() > 7 || !num.chars().all(|x| x.is_ascii_digit()) {
                return None;
            }
            num.parse::<u32>().ok()?
        };
        if code == 0 {
            return None;
        }
        char::from_u32(code)?
    } else {
        if !body.chars().all(|x| x.is_ascii_alphanumeric()) {
            return None;
        }
        match body.as_str() {
            "lt" => '<',
            "gt" => '>',
            "amp" => '&',
            "quot" => '"',
            "apos" => '\'',
            "nbsp" => '\u{00A0}',
            "ensp" => '\u{2002}',
            "emsp" => '\u{2003}',
            "thinsp" => '\u{2009}',
            "shy" => '\u{00AD}',
            "zwnj" => '\u{200C}',
            "zwj" => '\u{200D}',
            "ndash" => '–',
            "mdash" => '—',
            "hellip" => '…',
            "bull" => '•',
            "middot" => '·',
            "laquo" => '«',
            "raquo" => '»',
            "lsaquo" => '‹',
            "rsaquo" => '›',
            "ldquo" => '“',
            "rdquo" => '”',
            "bdquo" => '„',
            "lsquo" => '‘',
            "rsquo" => '’',
            "sbquo" => '‚',
            "copy" => '©',
            "reg" => '®',
            "trade" => '™',
            "sect" => '§',
            "para" => '¶',
            "deg" => '°',
            "euro" => '€',
            "pound" => '£',
            "yen" => '¥',
            "cent" => '¢',
            "times" => '×',
            "divide" => '÷',
            "plusmn" => '±',
            "minus" => '−',
            "ne" => '≠',
            "le" => '≤',
            "ge" => '≥',
            "approx" => '≈',
            "infin" => '∞',
            "permil" => '‰',
            "larr" => '←',
            "rarr" => '→',
            "uarr" => '↑',
            "darr" => '↓',
            "harr" => '↔',
            "auml" => 'ä',
            "ouml" => 'ö',
            "uuml" => 'ü',
            "Auml" => 'Ä',
            "Ouml" => 'Ö',
            "Uuml" => 'Ü',
            "szlig" => 'ß',
            _ => return None,
        }
    };
    Some((ch, semi + 1))
}

fn starts_with(c: &[char], at: usize, pat: &str) -> bool {
    for (i, p) in (at..).zip(pat.chars()) {
        if c.get(i) != Some(&p) {
            return false;
        }
    }
    true
}

/// Nächste Folge von genau `len` Zeichen `ch` (Code-Spans überspringen).
fn find_run(c: &[char], from: usize, ch: char, len: usize) -> Option<usize> {
    let mut i = from;
    while i < c.len() {
        if c[i] == ch {
            let run = c[i..].iter().take_while(|&&x| x == ch).count();
            if run == len {
                return Some(i);
            }
            i += run;
        } else {
            i += 1;
        }
    }
    None
}

/// Schließendes `*`/`**`/`_`/`__` finden.
fn find_closer(c: &[char], from: usize, ch: char, len: usize) -> Option<usize> {
    let mut i = from;
    while i < c.len() {
        match c[i] {
            '\\' => i += 2,
            '`' => {
                let run = c[i..].iter().take_while(|&&x| x == '`').count();
                i = find_run(c, i + run, '`', run).map_or(i + run, |e| e + run);
            }
            INLINE_OPEN => i = (i..c.len()).find(|&j| c[j] == INLINE_CLOSE).map_or(c.len(), |e| e + 1),
            x if x == ch => {
                let run = c[i..].iter().take_while(|&&y| y == ch).count();
                let prev_ws = i == 0 || c[i - 1].is_whitespace();
                let next_alnum = i + run < c.len() && c[i + run].is_alphanumeric();
                let ok_close = !prev_ws && !(ch == '_' && next_alnum) && i > from;
                // `***…***` schließt auf drei Zeichen: bei `len == 2` beginnt der
                // Abschluss ein Zeichen später, bei `len == 1` zwei Zeichen später.
                if ok_close && (run == len || (len < 3 && run == 3)) {
                    return Some(if run == 3 { i + 3 - len } else { i });
                }
                if len == 1 && run == 2 {
                    // `**…**` innerhalb von `*…*` überspringen
                    if let Some(e) = find_closer(c, i + 2, ch, 2) {
                        i = e + 2;
                        continue;
                    }
                }
                i += run;
            }
            _ => i += 1,
        }
    }
    None
}

fn match_bracket(c: &[char], open: usize) -> Option<usize> {
    let mut depth = 0;
    let mut i = open;
    while i < c.len() {
        match c[i] {
            '\\' => i += 1,
            '[' => depth += 1,
            ']' => {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

/// `[text](url)` ab `open` → (Text, URL, Index hinter `)`)
fn link_parts(c: &[char], open: usize) -> Option<(Vec<char>, String, usize)> {
    let close = match_bracket(c, open)?;
    if c.get(close + 1) != Some(&'(') {
        return None;
    }
    // Klammern in der URL (`https://…/a_(b)`) mitzählen, sonst endet der Link zu früh.
    let mut depth = 0i32;
    let mut end = None;
    for j in close + 2..c.len() {
        match c[j] {
            '(' => depth += 1,
            ')' => {
                if depth == 0 {
                    end = Some(j);
                    break;
                }
                depth -= 1;
            }
            _ => {}
        }
    }
    let end = end?;
    let target: String = c[close + 2..end].iter().collect();
    let url = target.split_whitespace().next().unwrap_or("").trim_matches(['<', '>']).to_string();
    Some((c[open + 1..close].to_vec(), url, end + 1))
}

/// Quellzeile eines Zeichens im Absatz: `base` plus die Zeilenumbrüche davor.
fn line_at(c: &[char], base: usize, upto: usize) -> usize {
    base + c[..upto.min(c.len())].iter().filter(|&&ch| ch == '\n').count()
}

const LINK_HINT: &str = "Markdown links do not support expressions – write `<typst>#std.link(\"...\")[...]</typst>` instead";
const IMG_HINT: &str = "use `<figure src={...}/>` (std/comp/figure) or `<typst>` instead of Markdown for dynamic images";

/// Steckt ein Platzhalter (Ausdruck/Element) im Ziel?
fn has_placeholder(c: &[char]) -> bool {
    c.iter().any(|&ch| ch == INLINE_OPEN)
}

/// Platzhalter entfernen: URLs/Alternativtexte können Ausdrücke nicht auswerten –
/// die Zeichen dürfen aber nicht als Private-Use-Zeichen im Dokument landen.
fn strip_placeholders(c: &[char]) -> String {
    let mut out = String::new();
    let mut skip = false;
    for &ch in c {
        match ch {
            INLINE_OPEN => skip = true,
            INLINE_CLOSE => skip = false,
            _ if skip => {}
            _ => out.push(ch),
        }
    }
    out
}

/// `@a, S. 12; @b` → [(a, Some("S. 12")), (b, None)]
fn parse_cites(inner: &str) -> Option<Vec<(String, Option<String>)>> {
    let mut out = vec![];
    for part in inner.split(';') {
        let part = part.trim().strip_prefix('@')?;
        let (key, supp) = match part.split_once(',') {
            Some((k, s)) => (k.trim(), Some(s.trim().to_string())),
            None => (part.trim(), None),
        };
        if key.is_empty() || !key.chars().all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | ':' | '.')) {
            return None;
        }
        out.push((key.to_string(), supp.filter(|s| !s.is_empty())));
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[test]
    fn ueberschriften_listen_tabellen_und_zitate() {
        let md = "# Titel {#kap-1}\n\nText mit **fett**, *kursiv*, `code`, [@mueller2020, S. 5] und @kap-1.\n\n- eins\n- zwei\n\n| A | B |\n|:--|--:|\n| 1 | 2 |\n";
        let map: Vec<usize> = (1..=md.lines().count() + 1).collect();
        let mut items = vec![];
        let mut footnotes = HashMap::new();
        let mut errors = vec![];
        let blocks = parse("doc.ppr", md, &map, &mut items, &mut footnotes, &mut errors);
        assert!(matches!(&blocks[0], Block::Heading { level: 1, label: Some(id), .. } if id == "kap-1"));
        assert!(matches!(&blocks[2], Block::List { ordered: false, items, .. } if items.len() == 2));
        assert!(matches!(&blocks[3], Block::Table { aligns, rows, .. } if aligns.len() == 2 && rows.len() == 1));
    }

    #[test]
    fn escaped_und_kaputte_inlines_stuerzen_nicht_ab() {
        let md = "a < b und **offen ohne ende und [kaputter link(x und [@kein-ende und ^[offene fussnote";
        let map = vec![1, 2];
        let mut items = vec![];
        let mut footnotes = HashMap::new();
        let mut errors = vec![];
        let blocks = parse("doc.ppr", md, &map, &mut items, &mut footnotes, &mut errors);
        assert_eq!(blocks.len(), 1);
    }
}
