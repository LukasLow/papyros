//! Deterministic, idempotent code formatter for `.ppr` files.
//!
//! Formats frontmatter, `<style>` CSS blocks, and Markdown/component/control-flow
//! markup while preserving `<typst>`, `<svg>`, display math (`$$`), and fenced
//! code blocks verbatim.

use crate::front;

const INDENT: &str = "  ";
const CSS_SINGLE_LINE_MAX: usize = 90;

/// Format a `.ppr` document canonically.
///
/// The formatter is idempotent (`format_source(&format_source(x)) == format_source(x)`)
/// and never alters semantics of valid `.ppr` files.
pub fn format_source(src: &str) -> String {
    let normalized = src.replace("\r\n", "\n").replace('\r', "\n");
    let mut out = String::with_capacity(normalized.len() + 16);

    let body = match front::split(&normalized) {
        front::Head::Present { yaml, body, .. } => {
            out.push_str("---\n");
            let formatted_yaml = format_frontmatter(yaml);
            if !formatted_yaml.is_empty() {
                out.push_str(&formatted_yaml);
                if !formatted_yaml.ends_with('\n') {
                    out.push('\n');
                }
            }
            out.push_str("---\n");
            body
        }
        front::Head::Absent | front::Head::Unclosed => normalized.as_str(),
    };

    let formatted_body = format_body(body);
    if !formatted_body.is_empty() {
        out.push_str(&formatted_body);
    }

    // Ensure single trailing newline for non-empty documents.
    while out.ends_with("\n\n") {
        out.pop();
    }
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
    out
}

/// Format YAML frontmatter lines while preserving comments, structure, and values.
fn format_frontmatter(yaml: &str) -> String {
    let mut out = Vec::new();
    let mut prev_blank = true;

    for raw in yaml.lines() {
        let trimmed_end = raw.trim_end_matches([' ', '\t']);
        if trimmed_end.trim().is_empty() {
            if !prev_blank {
                out.push(String::new());
                prev_blank = true;
            }
            continue;
        }
        prev_blank = false;

        // Normalize leading tabs to 2 spaces while keeping YAML indentation levels intact.
        let lead_ws: String = trimmed_end
            .chars()
            .take_while(|c| *c == ' ' || *c == '\t')
            .map(|c| if c == '\t' { "  " } else { " " })
            .collect();
        let rest = trimmed_end.trim_start_matches([' ', '\t']);
        out.push(format!("{lead_ws}{rest}"));
    }

    while out.last().is_some_and(|l| l.is_empty()) {
        out.pop();
    }
    out.join("\n")
}

/// Format body content (Markdown, `<style>`, `<typst>`, `<svg>`, components, Svelte blocks).
fn format_body(body: &str) -> String {
    let lines: Vec<&str> = body.lines().collect();
    let mut out: Vec<String> = Vec::new();
    let mut i = 0usize;
    let mut indent: usize = 0;
    let mut list_base_indent: Option<usize> = None;
    let mut in_fence: Option<(char, usize)> = None;
    let mut in_math_block = false;
    let mut in_multiline_tag = false;
    let mut multiline_tag_opens_block = false;
    let mut prev_blank = true; // Trim leading blank lines at start of body.

    while i < lines.len() {
        let raw = lines[i].trim_end_matches([' ', '\t']);
        let trimmed = raw.trim();

        // 1. Inside fenced code block: preserve verbatim.
        if let Some((ch, len)) = in_fence {
            out.push(raw.to_string());
            if is_closing_fence(trimmed, ch, len) {
                in_fence = None;
            }
            prev_blank = false;
            i += 1;
            continue;
        }

        // 2. Inside display math `$$ ... $$`: preserve verbatim.
        if in_math_block {
            out.push(raw.to_string());
            if trimmed == "$$" || trimmed.ends_with("$$") {
                in_math_block = false;
            }
            prev_blank = false;
            i += 1;
            continue;
        }

        // 3. Inside a multi-line opening tag (`<din5008-b\n  sender=...\n>`):
        if in_multiline_tag {
            if trimmed.is_empty() {
                i += 1;
                continue;
            }
            if trimmed == ">" || trimmed == "/>" {
                let pad = INDENT.repeat(indent);
                out.push(format!("{pad}{trimmed}"));
                in_multiline_tag = false;
                if trimmed == ">" && multiline_tag_opens_block {
                    indent += 1;
                }
                multiline_tag_opens_block = false;
            } else {
                let pad = INDENT.repeat(indent + 1);
                out.push(format!("{pad}{trimmed}"));
                if tag_line_closes_open_tag(trimmed) {
                    let self_close = trimmed.ends_with("/>");
                    in_multiline_tag = false;
                    if !self_close && multiline_tag_opens_block {
                        indent += 1;
                    }
                    multiline_tag_opens_block = false;
                }
            }
            prev_blank = false;
            i += 1;
            continue;
        }

        // 4. Blank lines: collapse multiple blank lines into one.
        if trimmed.is_empty() {
            list_base_indent = None;
            if !prev_blank {
                out.push(String::new());
                prev_blank = true;
            }
            i += 1;
            continue;
        }

        // 5. Fenced code block start (` ``` ` or `~~~`).
        if let Some(fence) = opening_fence(trimmed) {
            in_fence = Some(fence);
            out.push(raw.to_string());
            prev_blank = false;
            i += 1;
            continue;
        }

        // 6. Display math block start (`$$` on its own line).
        if trimmed == "$$" {
            in_math_block = true;
            out.push(raw.to_string());
            prev_blank = false;
            i += 1;
            continue;
        }

        // 7. `<style>...</style>` block -> format CSS inside.
        if trimmed.eq_ignore_ascii_case("<style>") {
            let mut css_lines = Vec::new();
            i += 1;
            let mut closed = false;
            while i < lines.len() {
                let l = lines[i].trim_end_matches([' ', '\t']);
                if l.trim().eq_ignore_ascii_case("</style>") {
                    closed = true;
                    i += 1;
                    break;
                }
                css_lines.push(l);
                i += 1;
            }
            let pad = INDENT.repeat(indent);
            out.push(format!("{pad}<style>"));
            let formatted_css = format_css(&css_lines.join("\n"));
            if !formatted_css.is_empty() {
                for cl in formatted_css.lines() {
                    if cl.is_empty() {
                        out.push(String::new());
                    } else {
                        out.push(format!("{pad}{cl}"));
                    }
                }
            }
            if closed {
                out.push(format!("{pad}</style>"));
            }
            prev_blank = false;
            continue;
        }

        // 8. Verbatim `<typst>...</typst>` or `<svg...>...</svg>` blocks: preserve inner lines verbatim.
        if let Some(close_tag) = raw_block_open(trimmed) {
            // Single-line raw block like `<svg ...>...</svg>` or `<typst>...</typst>`.
            if trimmed.to_ascii_lowercase().contains(close_tag) {
                let pad = INDENT.repeat(indent);
                out.push(format!("{pad}{trimmed}"));
                prev_blank = false;
                i += 1;
                continue;
            }
            out.push(raw.to_string());
            i += 1;
            while i < lines.len() {
                let l = lines[i].trim_end_matches([' ', '\t']);
                out.push(l.to_string());
                i += 1;
                if l.trim().to_ascii_lowercase().contains(close_tag) {
                    break;
                }
            }
            prev_blank = false;
            continue;
        }

        // 9. Control flow closing / middle lines (`{/if}`, `{/each}`, `{:else...}`).
        if trimmed.starts_with("{/") {
            list_base_indent = None;
            indent = indent.saturating_sub(1);
            let pad = INDENT.repeat(indent);
            out.push(format!("{pad}{trimmed}"));
            prev_blank = false;
            i += 1;
            continue;
        }
        if trimmed.starts_with("{:") {
            list_base_indent = None;
            let clause_indent = indent.saturating_sub(1);
            let pad = INDENT.repeat(clause_indent);
            out.push(format!("{pad}{trimmed}"));
            prev_blank = false;
            i += 1;
            continue;
        }

        // 10. Closing tag on its own line (`</Tag>`).
        if is_standalone_close_tag(trimmed) {
            list_base_indent = None;
            indent = indent.saturating_sub(1);
            let pad = INDENT.repeat(indent);
            out.push(format!("{pad}{trimmed}"));
            prev_blank = false;
            i += 1;
            continue;
        }

        // 11. Control flow opening (`{#if ...}`, `{#each ...}`) without closing on same line.
        if (trimmed.starts_with("{#if ") || trimmed.starts_with("{#each "))
            && !trimmed.contains("{/if}")
            && !trimmed.contains("{/each}")
        {
            let pad = INDENT.repeat(indent);
            out.push(format!("{pad}{trimmed}"));
            indent += 1;
            prev_blank = false;
            i += 1;
            continue;
        }

        // 12. Multi-line opening tag (`<Tag` with attributes on following lines, not closed with `>` yet).
        if let Some(tag_name) = opens_multiline_tag(trimmed) {
            let pad = INDENT.repeat(indent);
            out.push(format!("{pad}{trimmed}"));
            in_multiline_tag = true;
            multiline_tag_opens_block = !is_raw_tag_name(tag_name);
            prev_blank = false;
            i += 1;
            continue;
        }

        // 13. Standalone opening block tag (`<Tag ...>` without `/>` and without matching `</Tag>` on same line).
        if is_standalone_open_block_tag(trimmed) {
            list_base_indent = None;
            let pad = INDENT.repeat(indent);
            out.push(format!("{pad}{trimmed}"));
            indent += 1;
            prev_blank = false;
            i += 1;
            continue;
        }

        // 14. Regular content / Markdown / inline tags.
        // Preserve relative Markdown list sub-indentation if inside a list; otherwise indent to current block depth.
        let pad = INDENT.repeat(indent);
        if indent == 0 {
            list_base_indent = None;
            out.push(raw.to_string());
        } else {
            let leading = leading_spaces(raw);
            if is_markdown_list_item(trimmed) {
                match list_base_indent {
                    Some(base) if leading > base => {
                        let extra = " ".repeat(leading - base);
                        out.push(format!("{pad}{extra}{trimmed}"));
                    }
                    _ => {
                        list_base_indent = Some(leading);
                        out.push(format!("{pad}{trimmed}"));
                    }
                }
            } else if let Some(base) = list_base_indent
                && leading > base
            {
                let extra = " ".repeat(leading - base);
                out.push(format!("{pad}{extra}{trimmed}"));
            } else {
                list_base_indent = None;
                out.push(format!("{pad}{trimmed}"));
            }
        }
        prev_blank = false;
        i += 1;
    }

    while out.last().is_some_and(|l| l.is_empty()) {
        out.pop();
    }
    out.join("\n")
}

fn leading_spaces(raw: &str) -> usize {
    raw.chars().take_while(|&c| c == ' ' || c == '\t').map(|c| if c == '\t' { 2 } else { 1 }).sum()
}

fn is_markdown_list_item(trimmed: &str) -> bool {
    if trimmed.starts_with("- ") || trimmed.starts_with("* ") || trimmed.starts_with("+ ") {
        return true;
    }
    let digits = trimmed.bytes().take_while(u8::is_ascii_digit).count();
    digits > 0 && (trimmed[digits..].starts_with(". ") || trimmed[digits..].starts_with(") "))
}

fn opening_fence(trimmed: &str) -> Option<(char, usize)> {
    let first = trimmed.chars().next()?;
    if first != '`' && first != '~' {
        return None;
    }
    let count = trimmed.chars().take_while(|&c| c == first).count();
    (count >= 3).then_some((first, count))
}

fn is_closing_fence(trimmed: &str, ch: char, min_len: usize) -> bool {
    let count = trimmed.chars().take_while(|&c| c == ch).count();
    count >= min_len && trimmed[count..].trim().is_empty()
}

fn raw_block_open(trimmed: &str) -> Option<&'static str> {
    let lower = trimmed.to_ascii_lowercase();
    if lower == "<typst>" || lower.starts_with("<typst ") {
        return Some("</typst>");
    }
    if (lower == "<svg>" || lower.starts_with("<svg ")) && !trimmed.ends_with("/>") {
        return Some("</svg>");
    }
    None
}

fn is_raw_tag_name(name: &str) -> bool {
    name.eq_ignore_ascii_case("style") || name.eq_ignore_ascii_case("typst") || name.eq_ignore_ascii_case("svg")
}

fn is_valid_tag_ident(s: &str) -> bool {
    let mut chars = s.chars();
    let Some(first) = chars.next() else { return false };
    first.is_ascii_alphabetic() && chars.all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

fn is_standalone_close_tag(trimmed: &str) -> bool {
    let Some(inner) = trimmed.strip_prefix("</").and_then(|s| s.strip_suffix('>')) else {
        return false;
    };
    is_valid_tag_ident(inner)
}

fn extract_tag_name(trimmed: &str) -> Option<&str> {
    let rest = trimmed.strip_prefix('<')?;
    if rest.starts_with('/') || rest.starts_with('!') {
        return None;
    }
    let end = rest.find(|c: char| c.is_whitespace() || c == '>' || c == '/').unwrap_or(rest.len());
    let name = &rest[..end];
    is_valid_tag_ident(name).then_some(name)
}

/// True if the line starts an opening tag `<Tag ...` whose closing `>` is on a later line.
fn opens_multiline_tag(trimmed: &str) -> Option<&str> {
    let name = extract_tag_name(trimmed)?;
    if tag_line_closes_open_tag(trimmed) {
        return None;
    }
    Some(name)
}

/// True if scanning quotes & braces reaches a top-level `>` on this line.
fn tag_line_closes_open_tag(s: &str) -> bool {
    let bytes = s.as_bytes();
    let mut i = 0usize;
    let mut quote: Option<u8> = None;
    let mut braces: usize = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if let Some(q) = quote {
            if b == b'\\' && i + 1 < bytes.len() {
                i += 2;
                continue;
            }
            if b == q {
                quote = None;
            }
        } else {
            match b {
                b'"' | b'\'' => quote = Some(b),
                b'{' => braces += 1,
                b'}' => braces = braces.saturating_sub(1),
                b'>' if braces == 0 => return true,
                _ => {}
            }
        }
        i += 1;
    }
    false
}

/// True if the line is solely `<Tag ...>` (no trailing content, not self-closing `/>`, no `</Tag>`).
fn is_standalone_open_block_tag(trimmed: &str) -> bool {
    let Some(name) = extract_tag_name(trimmed) else { return false };
    if is_raw_tag_name(name) || !trimmed.ends_with('>') || trimmed.ends_with("/>") {
        return false;
    }
    // Check that the first top-level `>` is the very last character of the line.
    let bytes = trimmed.as_bytes();
    let mut i = 1usize;
    let mut quote: Option<u8> = None;
    let mut braces: usize = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if let Some(q) = quote {
            if b == b'\\' && i + 1 < bytes.len() {
                i += 2;
                continue;
            }
            if b == q {
                quote = None;
            }
        } else {
            match b {
                b'"' | b'\'' => quote = Some(b),
                b'{' => braces += 1,
                b'}' => braces = braces.saturating_sub(1),
                b'>' if braces == 0 => return i == bytes.len() - 1,
                _ => {}
            }
        }
        i += 1;
    }
    false
}

/// Format CSS inside `<style>...</style>` cleanly and idempotently.
///
/// Preserves CSS comments, `@page` rules, `:root` variables, and `{expr}` values.
/// Falls back to normalized lines if the CSS has unbalanced braces (syntax error).
pub fn format_css(css: &str) -> String {
    let trimmed_all = css.trim();
    if trimmed_all.is_empty() {
        return String::new();
    }

    let Some(items) = parse_css_items(trimmed_all) else {
        // Unbalanced or broken CSS: preserve content safely without corrupting it.
        return trimmed_all.lines().map(|l| l.trim_end_matches([' ', '\t'])).collect::<Vec<_>>().join("\n");
    };

    let mut out = Vec::new();
    for item in items {
        match item {
            CssItem::Comment(c) => out.push(c),
            CssItem::Rule { selector, body } => {
                let sel = collapse_spaces(&selector);
                let decls = split_css_decls(&body);
                if decls.is_empty() {
                    out.push(format!("{sel} {{}}"));
                    continue;
                }
                let formatted_decls: Vec<String> = decls
                    .into_iter()
                    .map(|d| match d {
                        CssDecl::Comment(c) => c,
                        CssDecl::Prop(k, v) => format!("{k}: {v};"),
                    })
                    .collect();
                let has_comment = formatted_decls.iter().any(|d| d.starts_with("/*"));
                let single_line = format!("{sel} {{ {} }}", formatted_decls.join(" "));
                if !has_comment && formatted_decls.len() <= 3 && single_line.len() <= CSS_SINGLE_LINE_MAX {
                    out.push(single_line);
                } else {
                    out.push(format!("{sel} {{"));
                    for d in formatted_decls {
                        out.push(format!("{INDENT}{d}"));
                    }
                    out.push("}".to_string());
                }
            }
        }
    }
    out.join("\n")
}

enum CssItem {
    Comment(String),
    Rule { selector: String, body: String },
}

enum CssDecl {
    Comment(String),
    Prop(String, String),
}

fn parse_css_items(src: &str) -> Option<Vec<CssItem>> {
    let b = src.as_bytes();
    let mut i = 0usize;
    let mut items = Vec::new();

    while i < b.len() {
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= b.len() {
            break;
        }
        // Top-level comment
        if b[i..].starts_with(b"/*") {
            let start = i;
            i += 2;
            while i + 1 < b.len() && !(b[i] == b'*' && b[i + 1] == b'/') {
                i += 1;
            }
            if i + 1 >= b.len() {
                return None;
            }
            i += 2;
            items.push(CssItem::Comment(src[start..i].trim().to_string()));
            continue;
        }
        // Selector up to `{`
        let sel_start = i;
        while i < b.len() && b[i] != b'{' {
            if b[i] == b'}' {
                return None;
            }
            i += 1;
        }
        if i >= b.len() {
            return None;
        }
        let selector = src[sel_start..i].trim().to_string();
        i += 1; // skip '{'

        // Rule body up to matching `}` (respecting quotes, comments, and `{expr}` braces).
        let body_start = i;
        let mut depth = 1usize;
        let mut quote: Option<u8> = None;
        while i < b.len() && depth > 0 {
            if let Some(q) = quote {
                if b[i] == b'\\' && i + 1 < b.len() {
                    i += 2;
                    continue;
                }
                if b[i] == q {
                    quote = None;
                }
                i += 1;
            } else if b[i..].starts_with(b"/*") {
                i += 2;
                while i + 1 < b.len() && !(b[i] == b'*' && b[i + 1] == b'/') {
                    i += 1;
                }
                if i + 1 >= b.len() {
                    return None;
                }
                i += 2;
            } else {
                match b[i] {
                    b'"' | b'\'' => quote = Some(b[i]),
                    b'{' => depth += 1,
                    b'}' => depth -= 1,
                    _ => {}
                }
                i += 1;
            }
        }
        if depth != 0 {
            return None;
        }
        let body = src[body_start..i - 1].to_string();
        items.push(CssItem::Rule { selector, body });
    }
    Some(items)
}

fn split_css_decls(body: &str) -> Vec<CssDecl> {
    let b = body.as_bytes();
    let mut i = 0usize;
    let mut out = Vec::new();

    while i < b.len() {
        while i < b.len() && (b[i].is_ascii_whitespace() || b[i] == b';') {
            i += 1;
        }
        if i >= b.len() {
            break;
        }
        if b[i..].starts_with(b"/*") {
            let start = i;
            i += 2;
            while i + 1 < b.len() && !(b[i] == b'*' && b[i + 1] == b'/') {
                i += 1;
            }
            if i + 1 < b.len() {
                i += 2;
            }
            out.push(CssDecl::Comment(body[start..i].trim().to_string()));
            continue;
        }
        let start = i;
        let mut quote: Option<u8> = None;
        let mut parens = 0usize;
        let mut braces = 0usize;
        while i < b.len() {
            if let Some(q) = quote {
                if b[i] == b'\\' && i + 1 < b.len() {
                    i += 2;
                    continue;
                }
                if b[i] == q {
                    quote = None;
                }
                i += 1;
            } else {
                match b[i] {
                    b'"' | b'\'' => {
                        quote = Some(b[i]);
                        i += 1;
                    }
                    b'(' => {
                        parens += 1;
                        i += 1;
                    }
                    b')' => {
                        parens = parens.saturating_sub(1);
                        i += 1;
                    }
                    b'{' => {
                        braces += 1;
                        i += 1;
                    }
                    b'}' => {
                        braces = braces.saturating_sub(1);
                        i += 1;
                    }
                    b';' if parens == 0 && braces == 0 => break,
                    _ => i += 1,
                }
            }
        }
        let chunk = body[start..i].trim();
        if let Some((k, v)) = chunk.split_once(':') {
            out.push(CssDecl::Prop(k.trim().to_string(), collapse_spaces_preserving_quotes(v.trim())));
        } else if !chunk.is_empty() {
            out.push(CssDecl::Comment(chunk.to_string()));
        }
        if i < b.len() && b[i] == b';' {
            i += 1;
        }
    }
    out
}

fn collapse_spaces(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn collapse_spaces_preserving_quotes(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut quote: Option<char> = None;
    let mut prev_ws = false;
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if let Some(q) = quote {
            out.push(c);
            if c == '\\' {
                if let Some(next) = chars.next() {
                    out.push(next);
                }
            } else if c == q {
                quote = None;
            }
            prev_ws = false;
        } else if c == '"' || c == '\'' {
            quote = Some(c);
            out.push(c);
            prev_ws = false;
        } else if c.is_whitespace() {
            if !prev_ws {
                out.push(' ');
                prev_ws = true;
            }
        } else {
            out.push(c);
            prev_ws = false;
        }
    }
    out.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_frontmatter_css_and_blocks_idempotently() {
        let messy = "---\r\ntitle:  Demo  \r\n\r\n\r\nprops:\r\n  name: string = \"World\"\r\n---\r\n\r\n\r\n<style>\r\n.box{color:red;background:#eef4ff;padding:4mm;margin:2mm}\r\n.short {  font-weight:bold }\r\n</style>\r\n\r\n<A4>\r\n{#if name}\r\n# Hello {name}\r\n{:else}\r\n# Anonymous\r\n{/if}\r\n</A4>\r\n\r\n\r\n";
        let once = format_source(messy);
        let twice = format_source(&once);
        assert_eq!(once, twice, "formatter must be idempotent");
        assert!(once.contains(".box {\n  color: red;\n  background: #eef4ff;\n  padding: 4mm;\n  margin: 2mm;\n}"));
        assert!(once.contains(".short { font-weight: bold; }"));
        assert!(once.contains("<A4>\n  {#if name}\n    # Hello {name}\n  {:else}\n    # Anonymous\n  {/if}\n</A4>\n"));
    }

    #[test]
    fn preserves_typst_svg_and_code_blocks_verbatim() {
        let src = "---\n---\n<typst>\n#let x =   1\n  #box[  keep  spaces ]\n</typst>\n\n```rust\nfn main() {\n    println!(\"hi\");\n}\n```\n";
        let formatted = format_source(src);
        assert_eq!(formatted, src);
    }

    #[test]
    fn all_stdlib_files_format_idempotently_and_parse_cleanly() {
        for (path, src) in crate::stdlib::FILES {
            let once = format_source(src);
            let twice = format_source(&once);
            assert_eq!(once, twice, "stdlib `{path}` is not idempotent");
            let parsed = crate::compiler::parse_ppr(path, &once);
            assert!(parsed.is_ok(), "formatted stdlib `{path}` failed to parse: {:?}", parsed.err());
        }
    }
}
