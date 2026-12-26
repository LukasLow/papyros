//! Document & project analysis for the papyros Language Server:
//! live diagnostics, context-aware completions, hover cards, go-to-definition, and formatting.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

use akku::json::{Object, Value as Json};
use papyros::compiler::{self, component_name, norm_key};
use papyros::css::Selector;
use papyros::front::{self, Front, Prop, TYPE_NAMES, Ty};
use papyros::stdlib;
use papyros::{Diagnostic, Options, Project, Severity};

/// Filter definitions for completion and hover.
const FILTERS: &[(&str, &str)] = &[
    ("eur", "Format number as Euro currency (locale-aware)"),
    ("currency", "Format number with currency code, e.g. `price | currency(\"USD\")`"),
    ("num", "Format number with optional decimals, e.g. `val | num(2)`"),
    ("percent", "Format ratio as percentage, e.g. `0.19 | percent`"),
    ("date", "Format date string or datetime, e.g. `d | date(\"MMMM D, YYYY\")`"),
    ("upper", "Convert string to uppercase"),
    ("lower", "Convert string to lowercase"),
    ("round", "Round number to N decimals, e.g. `x | round(2)`"),
    ("default", "Fallback value when None or empty, e.g. `x | default(\"N/A\")`"),
    ("join", "Join list items with separator, e.g. `tags | join(\", \")`"),
    ("str", "Convert value to string"),
    ("lines", "Split multi-line text (including `\\n`) into line breaks"),
];

const BUILTIN_TAGS: &[(&str, &str)] = &[
    ("comp", "Generic styled element (block on its own line, inline in prose)"),
    ("slot", "Component slot placeholder (`<slot/>` or `<slot name=\"...\"/>`)"),
    ("Include", "Include another `.ppr` file (`<Include src=\"chapters/*.ppr\"/>`)"),
    ("Header", "Running page header (`<Header page=\"first|rest|even|odd|all\">...</Header>`)"),
    ("Footer", "Running page footer (`<Footer page=\"first|rest|even|odd|all\">...</Footer>`)"),
    ("Background", "Full-page background layer from paper edge `(0, 0)` (`<Background page=\"...\">...</Background>`)"),
    ("Foreground", "Full-page foreground layer from paper edge `(0, 0)` (`<Foreground page=\"...\">...</Foreground>`)"),
    ("table", "Native table (`<table><thead><tr><th>...</th></tr></thead><tbody>...</tbody></table>`)"),
    ("thead", "Table header section (repeated across page breaks by default; `repeat={false}` to disable)"),
    ("tbody", "Table body section (supports `{#each}` and `{#if}` rows)"),
    ("tfoot", "Table footer section (optional `repeat` attribute)"),
    ("tr", "Table row inside `<thead>`, `<tbody>`, `<tfoot>`, or `<table>`"),
    ("th", "Table header cell (bold by default; supports `colspan`, `rowspan`, `width`)"),
    ("td", "Table data cell (supports `colspan`, `rowspan`, `width`)"),
    ("style", "Scoped CSS stylesheet block"),
    ("typst", "Raw Typst escape hatch block"),
    ("svg", "Inline or external SVG vector graphic (`<svg src=\"icon.svg\"/>`)"),
    ("img", "Image element with static or dynamic `src` (`<img src={logo} width=\"20mm\" fit=\"contain\"/>`)"),
    ("attach", "Embed a PDF file attachment (PDF/A-3 associated file / ZUGFeRD)"),
];

const BUILTIN_EXPRS: &[(&str, &str)] = &[
    ("data", "Full input data dictionary"),
    ("meta", "Frontmatter metadata fields"),
    ("today", "Current local date (`datetime` or `None`)"),
    ("lang", "Active document language code (e.g. `\"en\"`, `\"de\"`)"),
    ("doc_lang", "Document-level language code (useful in components with a `lang` prop)"),
    ("page", "Formatted current page number (inside Header/Footer/layers)"),
    ("pages", "Formatted total page count (inside Header/Footer/layers)"),
    ("page_num", "Numeric current page number (int, inside Header/Footer/layers)"),
    ("page_count", "Numeric total page count (int, inside Header/Footer/layers)"),
    ("slots", "Named slots dictionary inside components"),
    ("has_slot", "Check whether default (`has_slot()`) or named (`has_slot(\"name\")`) slot has content"),
    ("#if", "Conditional block: `{#if cond}...{/if}`"),
    ("#each", "Loop block: `{#each items as item, i}...{/each}`"),
    ("@let", "Local binding: `{@let total = ...}`"),
    ("len", "Length of a list, string, or dict"),
    ("sum", "Sum of numbers in a list"),
    ("min", "Minimum value"),
    ("max", "Maximum value"),
    ("round", "Round number to optional decimal places"),
    ("range", "Integer sequence `range(stop)` or `range(start, stop, step)`"),
    ("enumerate", "Pairs of `(index, item)`"),
    ("sorted", "Return sorted copy of a list"),
];

/// Convert a `file://` URI into a local filesystem path.
pub fn uri_to_path(uri: &str) -> Option<PathBuf> {
    let rest = uri.strip_prefix("file://")?;
    // Handle `file://localhost/...`
    let rest = rest.strip_prefix("localhost").unwrap_or(rest);
    let decoded = percent_decode(rest);
    // On Windows, `file:///C:/foo` (or `file:///c%3A/foo`) has a leading `/` before the drive letter.
    let path = match decoded.as_bytes() {
        [b'/', drive, b':', ..] if drive.is_ascii_alphabetic() => &decoded[1..],
        _ => decoded.as_str(),
    };
    Some(PathBuf::from(path))
}

/// Convert a local filesystem path into a `file://` URI.
pub fn path_to_uri(path: &Path) -> String {
    let s = path.to_string_lossy().replace('\\', "/");
    let mut out = String::from("file://");
    if !s.starts_with('/') {
        out.push('/');
    }
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b'/' | b':' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3])
                && let Ok(val) = u8::from_str_radix(hex, 16)
            {
                out.push(val);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Find the papyros project root for a given `.ppr` file: nearest ancestor containing `+document.ppr`,
/// or the file's parent directory.
pub fn find_project_root(file_path: &Path) -> Option<PathBuf> {
    let mut cur = file_path.parent()?;
    for _ in 0..8 {
        if cur.join(papyros::ENTRY).is_file() {
            return Some(cur.to_path_buf());
        }
        match cur.parent() {
            Some(p) if p != cur => cur = p,
            _ => break,
        }
    }
    file_path.parent().map(Path::to_path_buf)
}

/// Collect project files from disk and overlay open in-memory editor documents.
pub fn build_project_overlay(
    uri: &str,
    open_docs: &HashMap<String, String>,
) -> (Option<PathBuf>, String, BTreeMap<String, Vec<u8>>) {
    let mut files: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    let Some(file_path) = uri_to_path(uri) else {
        let text = open_docs.get(uri).cloned().unwrap_or_default();
        files.insert(papyros::ENTRY.to_string(), text.into_bytes());
        return (None, papyros::ENTRY.to_string(), files);
    };

    let root = find_project_root(&file_path);
    let rel_current = root
        .as_ref()
        .and_then(|r| file_path.strip_prefix(r).ok())
        .map(|p| p.to_string_lossy().replace('\\', "/"))
        .unwrap_or_else(|| file_path.file_name().and_then(|n| n.to_str()).unwrap_or(papyros::ENTRY).to_string());

    if let Some(root_dir) = &root {
        let walker = akku::fs::WalkBuilder::new(root_dir)
            .max_depth(4)
            .include_hidden(false)
            .skip_errors(true);
        let mut count = 0usize;
        for entry in walker.build().flatten() {
            if !entry.is_file() || count >= 300 {
                continue;
            }
            if entry.path.components().any(|c| matches!(c.as_os_str().to_str(), Some(".out" | "target" | "node_modules"))) {
                continue;
            }
            let Ok(rel) = entry.path.strip_prefix(root_dir) else { continue };
            let rel_s = rel.to_string_lossy().replace('\\', "/");
            if let Ok(bytes) = std::fs::read(&entry.path) {
                if bytes.len() <= 20 * 1024 * 1024 {
                    files.insert(rel_s, bytes);
                    count += 1;
                }
            }
        }
    }

    // Overlay all open unsaved buffers belonging to this root.
    if let Some(root_dir) = &root {
        for (doc_uri, text) in open_docs {
            if let Some(p) = uri_to_path(doc_uri)
                && let Ok(rel) = p.strip_prefix(root_dir)
            {
                let rel_s = rel.to_string_lossy().replace('\\', "/");
                files.insert(rel_s, text.as_bytes().to_vec());
            }
        }
    }
    if let Some(text) = open_docs.get(uri) {
        files.insert(rel_current.clone(), text.as_bytes().to_vec());
    }

    (root, rel_current, files)
}

/// Run live diagnostics for an open document URI.
pub fn diagnose(uri: &str, open_docs: &HashMap<String, String>) -> Vec<Json> {
    let Some(text) = open_docs.get(uri) else {
        return vec![];
    };
    let (_root, rel_current, files) = build_project_overlay(uri, open_docs);
    let mut diags: Vec<Diagnostic> = Vec::new();

    // 1. Always run single-file parse/CSS/frontmatter validation immediately.
    if let Err(errs) = compiler::parse_ppr(&rel_current, text) {
        diags.extend(errs);
    }

    // 2. If a valid project exists (e.g. with `+document.ppr`), also run full project check
    //    for cross-file component, prop, CSS class, and expression diagnostics.
    if diags.is_empty() {
        let project = if files.contains_key(papyros::ENTRY) {
            Project::from_files(files.clone())
        } else {
            Ok(Project::from_source(text))
        };
        if let Ok(proj) = project {
            let entry_is_current = proj.entry() == rel_current || !files.contains_key(papyros::ENTRY);
            if entry_is_current || files.contains_key(papyros::ENTRY) {
                // When editing a template without `data:`, synthesize placeholder values
                // for required props so real template/CSS/component errors still surface
                // without false "missing required prop" diagnostics.
                let placeholder = match proj.default_data() {
                    Ok(None) => proj.props().ok().filter(|p| !p.is_empty()).map(|p| placeholder_object(&p)),
                    _ => None,
                };
                let opts = Options { data: placeholder.as_ref(), today: papyros::today_utc(), ..Default::default() };
                match proj.check(&opts) {
                    Ok(warnings) => diags.extend(warnings),
                    Err(errors) => diags.extend(errors),
                }
            }
        }
    }

    // Filter diagnostics relevant to the currently edited file (or file-less diagnostics for entry).
    let mut seen = HashSet::new();
    let mut lsp_diags = Vec::new();
    for d in diags {
        let matches_file = match &d.file {
            Some(f) => f == &rel_current || (f == papyros::ENTRY && !files.contains_key(papyros::ENTRY)),
            None => true,
        };
        if !matches_file {
            continue;
        }
        let line0 = d.line.unwrap_or(1).saturating_sub(1);
        let mut msg = d.message.clone();
        for h in &d.hints {
            msg.push_str("\nhint: ");
            msg.push_str(h);
        }
        let key = (line0, d.severity == Severity::Error, msg.clone());
        if !seen.insert(key) {
            continue;
        }

        let (col_start, col_end) = diagnostic_columns(text.lines().nth(line0).unwrap_or(""), &d.message);
        let mut start = Object::new();
        start.insert("line", Json::from(line0 as i64));
        start.insert("character", Json::from(col_start as i64));
        let mut end = Object::new();
        end.insert("line", Json::from(line0 as i64));
        end.insert("character", Json::from(col_end as i64));
        let mut range = Object::new();
        range.insert("start", Json::Object(start));
        range.insert("end", Json::Object(end));

        let mut item = Object::new();
        item.insert("range", Json::Object(range));
        item.insert("severity", Json::from(match d.severity {
            Severity::Error => 1i64,
            Severity::Warning => 2i64,
        }));
        item.insert("source", Json::String("papyros".into()));
        item.insert("message", Json::String(msg));
        lsp_diags.push(Json::Object(item));
    }
    lsp_diags
}

/// UTF-16 column range for a line-based diagnostic: the first `quoted` token of the message
/// that occurs in the line (e.g. an unknown prop or variable), otherwise the line without
/// its indentation.
pub(crate) fn diagnostic_columns(line: &str, message: &str) -> (usize, usize) {
    let utf16 = |s: &str| s.encode_utf16().count();
    let mut rest = message;
    while let Some(a) = rest.find('`') {
        let after = &rest[a + 1..];
        let Some(b) = after.find('`') else { break };
        let token = &after[..b];
        rest = &after[b + 1..];
        let token = token.trim_start_matches(['<', '/', '{', '#', '@', '.', ':']).trim_end_matches(['>', '}', '(', ')']);
        if token.chars().count() >= 2
            && let Some(pos) = line.find(token)
        {
            let start = utf16(&line[..pos]);
            return (start, start + utf16(token));
        }
    }
    let indent = line.len() - line.trim_start().len();
    let start = utf16(&line[..indent]);
    let end = utf16(line.trim_end()).max(start + 1);
    (start, end)
}

/// Parsed metadata collected from the current file and its imported components/styles.
struct DocContext {
    front: Front,
    front_end_line: usize,
    /// Imported components: `(display_tag, source_path, frontmatter)`.
    components: Vec<(String, String, Front)>,
    /// Available CSS classes (from local `<style>` and imported `.css` files).
    css_classes: Vec<(String, String)>,
    /// Relative paths of local files in the project (for `use:` completion).
    project_files: Vec<String>,
    root: Option<PathBuf>,
}

fn collect_context(uri: &str, open_docs: &HashMap<String, String>) -> Option<DocContext> {
    let text = open_docs.get(uri)?;
    let (root, rel_current, files) = build_project_overlay(uri, open_docs);
    let dir = compiler::dir_of(&rel_current);

    let (front, front_end_line) = match front::split(text) {
        front::Head::Present { yaml, line, body, .. } => {
            let end_line = text.len().saturating_sub(body.len());
            let fm_lines = text[..end_line].lines().count();
            let parsed = front::parse(yaml, line, &rel_current).unwrap_or_default();
            (parsed, fm_lines)
        }
        _ => (Front::default(), 0),
    };

    let mut components = Vec::new();
    let mut seen_comp = HashSet::new();
    let mut css_classes = Vec::new();
    let mut seen_css = HashSet::new();

    // Extract local `<style>` CSS classes from the current file.
    extract_style_classes(text, &rel_current, &mut css_classes, &mut seen_css);

    // Resolve `use:` entries (std/ and local files).
    for (pattern, _) in &front.uses {
        let lower = pattern.trim().replace('\\', "/").to_lowercase();
        let lower_clean = lower.strip_prefix('/').unwrap_or(&lower);
        if lower_clean.starts_with("std/") {
            if let Ok(paths) = stdlib::resolve(pattern) {
                for sp in paths {
                    if let Some(src) = stdlib::get(sp) {
                        let tag = component_name(sp);
                        if seen_comp.insert(norm_key(&tag)) {
                            let cf = parse_front_lenient(src, sp);
                            components.push((tag, sp.to_string(), cf));
                        }
                    }
                }
            }
            continue;
        }
        let full = compiler::join(&dir, pattern.trim());
        let matched = match_local_paths(&files, &full);
        for p in matched {
            if p.ends_with(".ppr") {
                if let Some(bytes) = files.get(&p)
                    && let Ok(src) = std::str::from_utf8(bytes)
                {
                    let tag = component_name(&p);
                    if seen_comp.insert(norm_key(&tag)) {
                        let cf = parse_front_lenient(src, &p);
                        components.push((tag, p.clone(), cf));
                    }
                }
            } else if p.ends_with(".css") {
                if let Some(bytes) = files.get(&p)
                    && let Ok(src) = std::str::from_utf8(bytes)
                {
                    extract_css_sheet_classes(src, &p, &mut css_classes, &mut seen_css);
                }
            }
        }
    }

    let project_files: Vec<String> = files
        .keys()
        .filter(|p| {
            *p != &rel_current
                && (p.ends_with(".ppr") || p.ends_with(".css") || p.ends_with(".ttf") || p.ends_with(".otf") || p.ends_with(".bib"))
        })
        .cloned()
        .collect();

    Some(DocContext { front, front_end_line, components, css_classes, project_files, root })
}

fn parse_front_lenient(src: &str, path: &str) -> Front {
    match front::split(src) {
        front::Head::Present { yaml, line, .. } => front::parse(yaml, line, path).unwrap_or_default(),
        _ => Front::default(),
    }
}

fn match_local_paths(files: &BTreeMap<String, Vec<u8>>, pattern: &str) -> Vec<String> {
    if pattern.contains('*') || pattern.contains('?') || pattern.contains('[') {
        let Ok(glob) = akku::fs::GlobMatcher::new(&pattern.to_lowercase()) else {
            return vec![];
        };
        files.keys().filter(|k| glob.is_match(&k.to_lowercase())).cloned().collect()
    } else if let Some(exact) = compiler::find_path(files.keys(), pattern) {
        vec![exact.to_string()]
    } else {
        vec![]
    }
}

fn extract_style_classes(src: &str, file: &str, out: &mut Vec<(String, String)>, seen: &mut HashSet<String>) {
    let lower = src.to_ascii_lowercase();
    let mut pos = 0usize;
    while let Some(open) = lower[pos..].find("<style>") {
        let start = pos + open + "<style>".len();
        let end = lower[start..].find("</style>").map_or(src.len(), |e| start + e);
        extract_css_sheet_classes(&src[start..end], file, out, seen);
        pos = (end + "</style>".len()).min(src.len());
    }
}

fn extract_css_sheet_classes(css_src: &str, file: &str, out: &mut Vec<(String, String)>, seen: &mut HashSet<String>) {
    if let Ok(rules) = papyros::css::parse_sheet(css_src, 1, file) {
        for r in rules {
            let cls = match r.selector {
                Selector::Class(c) | Selector::ClassElement(c, _) => Some(c),
                _ => None,
            };
            if let Some(c) = cls
                && seen.insert(c.clone())
            {
                out.push((c, file.to_string()));
            }
        }
    } else {
        // Fallback regex-like scan when CSS is incomplete mid-edit.
        for line in css_src.lines() {
            let t = line.trim();
            if let Some(rest) = t.strip_prefix('.') {
                let name: String = rest.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_').collect();
                if !name.is_empty() && seen.insert(name.clone()) {
                    out.push((name, file.to_string()));
                }
            }
        }
    }
}

/// Produce LSP `CompletionItem[]` at `(line, character)` (0-based).
pub fn completions(uri: &str, line: usize, character: usize, open_docs: &HashMap<String, String>) -> Vec<Json> {
    let Some(text) = open_docs.get(uri) else { return vec![] };
    let Some(ctx) = collect_context(uri, open_docs) else { return vec![] };
    let cur_line = text.lines().nth(line).unwrap_or("");
    let prefix = utf16_prefix(cur_line, character);

    // 1. Inside frontmatter (`---` ... `---`)
    if ctx.front_end_line > 0 && line < ctx.front_end_line {
        return frontmatter_completions(text, line, prefix, &ctx);
    }

    // 2. Inside `class="...` attribute -> CSS classes
    if is_inside_class_attr(prefix) {
        return ctx
            .css_classes
            .iter()
            .map(|(cls, src)| completion_item(cls, 18, Some(&format!("CSS class ({src})")), None))
            .collect();
    }

    // 3. Inside an expression `{...}`
    if let Some(expr_prefix) = open_expr_prefix(prefix) {
        return expr_completions(expr_prefix, &ctx);
    }

    // 4. Inside an opening tag `<...`
    if let Some((tag, after_tag)) = open_tag_context(prefix) {
        if let Some(attr_part) = after_tag {
            return tag_attr_completions(tag, attr_part, &ctx);
        } else {
            return tag_name_completions(&ctx);
        }
    }

    vec![]
}

fn frontmatter_completions(text: &str, line: usize, prefix: &str, ctx: &DocContext) -> Vec<Json> {
    let trimmed = prefix.trim_start();
    // Detect current YAML top-level section (`use:` or `props:`) by walking upwards.
    let section = current_yaml_section(text, line);

    if trimmed.starts_with("use:") || (section.as_deref() == Some("use") && trimmed.starts_with('-')) {
        let mut items = Vec::new();
        for sp in stdlib::all_paths() {
            let tag = component_name(&sp);
            items.push(completion_item(&sp, 9, Some(&format!("stdlib <{tag}>")), None));
        }
        for local in &ctx.project_files {
            items.push(completion_item(local, 17, Some("project file"), None));
        }
        return items;
    }

    if section.as_deref() == Some("props") && trimmed.contains(':') {
        return TYPE_NAMES
            .iter()
            .map(|ty| completion_item(ty, 25, Some("papyros prop type"), None))
            .collect();
    }

    // Top-level frontmatter keys
    if !prefix.starts_with(' ') && !prefix.contains(':') {
        return [
            ("title", "Document title (PDF metadata & meta.title)"),
            ("author", "Document author (PDF metadata & meta.author)"),
            ("description", "Document description (PDF metadata)"),
            ("keywords", "PDF keywords list"),
            ("date", "Document creation date (YYYY-MM-DD)"),
            ("lang", "Document language (`en`, `de`, ...)"),
            ("use", "Import components, stylesheets, fonts, bibliographies, or `std/` modules"),
            ("props", "Declare typed input props for this document or component"),
            ("data", "Path to default JSON sample data file"),
            ("output", "Output filename template, e.g. `\"Invoice-{number}\"`"),
            ("numbering", "Heading/page numbering (`true` or `\"1.1\"`)"),
            ("citation-style", "Citation style (`apa`, `ieee`, `iso-690`, `chicago`, or `.csl` path)"),
            ("pdf-standard", "PDF conformance standard(s), e.g. `a-2b`, `a-3b`, `ua-1`, or `[a-3b, ua-1]`"),
            ("tagged", "Enable or disable Tagged PDF accessibility tree (`true` or `false`)"),
        ]
        .iter()
        .map(|(k, doc)| completion_item(k, 14, Some(doc), Some(&format!("{k}: "))))
        .collect();
    }

    vec![]
}

fn current_yaml_section(text: &str, line: usize) -> Option<String> {
    let lines: Vec<&str> = text.lines().collect();
    for i in (0..=line.min(lines.len().saturating_sub(1))).rev() {
        let l = lines[i];
        if l.trim() == "---" {
            break;
        }
        if !l.starts_with(' ') && !l.starts_with('\t') && !l.trim().is_empty() && !l.trim_start().starts_with('#') {
            if let Some((k, _)) = l.split_once(':') {
                return Some(k.trim().to_string());
            }
        }
    }
    None
}

fn tag_name_completions(ctx: &DocContext) -> Vec<Json> {
    let mut items = Vec::new();
    let mut seen = HashSet::new();

    // 1. Imported components first (local + std/)
    for (tag, path, front) in &ctx.components {
        seen.insert(norm_key(tag));
        let detail = format!("{path} ({})", format_prop_summary(&front.props));
        items.push(completion_item(tag, 7, Some(&detail), None));
    }

    // 2. Built-in tags
    for (tag, doc) in BUILTIN_TAGS {
        if seen.insert(norm_key(tag)) {
            items.push(completion_item(tag, 14, Some(doc), None));
        }
    }

    // 3. Remaining std/ components (not yet imported) so users can discover them
    for sp in stdlib::all_paths() {
        let tag = component_name(&sp);
        if seen.insert(norm_key(&tag)) {
            items.push(completion_item(&tag, 7, Some(&format!("std: add `use: {sp}`")), None));
        }
    }

    items
}

fn tag_attr_completions(tag: &str, _attr_part: &str, ctx: &DocContext) -> Vec<Json> {
    let mut items = Vec::new();
    let key = norm_key(tag);

    if let Some((_, path, front)) = ctx.components.iter().find(|(t, _, _)| norm_key(t) == key) {
        for p in &front.props {
            let detail = format_prop_detail(p);
            let doc = format!("Prop of `<{tag}>` (from `{path}`)");
            items.push(completion_item_with_doc(&p.name, 5, Some(&detail), Some(&doc), None));
        }
    } else if let Some((sp, src)) = find_std_component_by_tag(tag) {
        let front = parse_front_lenient(src, sp);
        for p in &front.props {
            let detail = format_prop_detail(p);
            let doc = format!("Prop of `<{tag}>` (`{sp}`)");
            items.push(completion_item_with_doc(&p.name, 5, Some(&detail), Some(&doc), None));
        }
    }

    if tag.eq_ignore_ascii_case("Include") || tag.eq_ignore_ascii_case("svg") || tag.eq_ignore_ascii_case("img") || tag.eq_ignore_ascii_case("attach") {
        items.push(completion_item("src", 5, Some("path"), None));
    }
    if tag.eq_ignore_ascii_case("Header")
        || tag.eq_ignore_ascii_case("Footer")
        || tag.eq_ignore_ascii_case("Background")
        || tag.eq_ignore_ascii_case("Foreground")
    {
        items.push(completion_item("page", 5, Some("first | rest | even | odd | left | right | all"), None));
        items.push(completion_item("skip-first", 5, Some("bool"), None));
    }
    if tag.eq_ignore_ascii_case("svg") {
        items.push(completion_item("width", 5, Some("length"), None));
        items.push(completion_item("height", 5, Some("length"), None));
        items.push(completion_item("alt", 5, Some("string"), None));
    }
    if tag.eq_ignore_ascii_case("attach") {
        items.push(completion_item("name", 5, Some("filename stored in PDF"), None));
        items.push(completion_item("mime", 5, Some("MIME type (e.g. text/xml)"), None));
        items.push(completion_item("relationship", 5, Some("source | data | alternative | supplement"), None));
        items.push(completion_item("description", 5, Some("string"), None));
    }
    if tag.eq_ignore_ascii_case("img") {
        items.push(completion_item("width", 5, Some("length"), None));
        items.push(completion_item("height", 5, Some("length"), None));
        items.push(completion_item("fit", 5, Some("contain | cover | stretch"), None));
        items.push(completion_item("alt", 5, Some("string"), None));
    }
    if tag.eq_ignore_ascii_case("th") || tag.eq_ignore_ascii_case("td") {
        items.push(completion_item("colspan", 5, Some("int"), None));
        items.push(completion_item("rowspan", 5, Some("int"), None));
    }
    if tag.eq_ignore_ascii_case("thead") || tag.eq_ignore_ascii_case("tfoot") {
        items.push(completion_item("repeat", 5, Some("bool"), None));
    }
    if tag.eq_ignore_ascii_case("slot") {
        items.push(completion_item("name", 5, Some("string (named slot)"), None));
    } else {
        items.push(completion_item("class", 5, Some("CSS class names"), None));
        items.push(completion_item("style", 5, Some("inline CSS declarations"), None));
        items.push(completion_item("slot", 5, Some("target named slot"), None));
    }
    items
}

fn expr_completions(expr_prefix: &str, ctx: &DocContext) -> Vec<Json> {
    // After pipe `|` -> filters
    if let Some((_, after_pipe)) = expr_prefix.rsplit_once('|') {
        if after_pipe.trim().chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
            return FILTERS
                .iter()
                .map(|(name, doc)| completion_item_with_doc(name, 3, Some("filter"), Some(doc), None))
                .collect();
        }
    }

    // After `ident.` -> nested object fields
    let token = expr_prefix.rsplit(|c: char| !c.is_ascii_alphanumeric() && c != '_' && c != '.').next().unwrap_or("");
    if let Some((chain, _partial)) = token.rsplit_once('.') {
        let parts: Vec<&str> = chain.split('.').filter(|s| !s.is_empty()).collect();
        if let Some(fields) = resolve_prop_fields(&ctx.front.props, &parts) {
            return fields
                .iter()
                .map(|f| completion_item(&f.name, 5, Some(&format_prop_detail(f)), None))
                .collect();
        }
    }

    // General expression completions: frontmatter props + builtins
    let mut items = Vec::new();
    for p in &ctx.front.props {
        items.push(completion_item(&p.name, 6, Some(&format_prop_detail(p)), None));
    }
    for (name, doc) in BUILTIN_EXPRS {
        items.push(completion_item_with_doc(name, 14, Some("builtin"), Some(doc), None));
    }
    items
}

fn resolve_prop_fields<'a>(props: &'a [Prop], path: &[&str]) -> Option<&'a [Prop]> {
    let (first, rest) = path.split_first()?;
    let prop = props.iter().find(|p| norm_key(&p.name) == norm_key(first))?;
    let mut ty = &prop.ty;
    for seg in rest {
        match ty {
            Ty::Object(fields) => {
                let f = fields.iter().find(|p| norm_key(&p.name) == norm_key(seg))?;
                ty = &f.ty;
            }
            _ => return None,
        }
    }
    match ty {
        Ty::Object(fields) if !fields.is_empty() => Some(fields.as_slice()),
        _ => None,
    }
}

/// Produce LSP `Hover` object at `(line, character)` (0-based), if applicable.
pub fn hover(uri: &str, line: usize, character: usize, open_docs: &HashMap<String, String>) -> Option<Json> {
    let text = open_docs.get(uri)?;
    let ctx = collect_context(uri, open_docs)?;
    let cur_line = text.lines().nth(line)?;
    let byte_col = utf16_to_byte(cur_line, character);

    // 1. Hover over a `std/...` path
    let path_tok = word_at(cur_line, byte_col, |c| c.is_ascii_alphanumeric() || matches!(c, '/' | '-' | '_' | '.'));
    if path_tok.to_ascii_lowercase().starts_with("std/") {
        if let Some(src) = stdlib::get(path_tok) {
            let tag = component_name(path_tok);
            let front = parse_front_lenient(src, path_tok);
            let md = format_component_hover(&tag, path_tok, &front);
            return Some(hover_markdown(&md));
        }
    }

    // 2. Hover over a tag name `<Tag` or `</Tag`
    let ident = word_at(cur_line, byte_col, |c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    if ident.is_empty() {
        return None;
    }
    let word_start = cur_line[..byte_col]
        .rfind(|c: char| !c.is_ascii_alphanumeric() && c != '-' && c != '_')
        .map_or(0, |i| i + 1);
    let before = &cur_line[..word_start];

    if before.ends_with('<') || before.ends_with("</") {
        if let Some((tag, path, front)) = ctx.components.iter().find(|(t, _, _)| norm_key(t) == norm_key(ident)) {
            return Some(hover_markdown(&format_component_hover(tag, path, front)));
        }
        if let Some((sp, src)) = find_std_component_by_tag(ident) {
            let front = parse_front_lenient(src, sp);
            return Some(hover_markdown(&format_component_hover(&component_name(sp), sp, &front)));
        }
        if let Some((tag, doc)) = BUILTIN_TAGS.iter().find(|(t, _)| t.eq_ignore_ascii_case(ident)) {
            return Some(hover_markdown(&format!("**`<{tag}>`**\n\n{doc}")));
        }
    }

    // 3. Hover over a filter after `|`
    if before.trim_end().ends_with('|') {
        if let Some((name, doc)) = FILTERS.iter().find(|(f, _)| *f == ident) {
            return Some(hover_markdown(&format!("**Filter `|{name}`**\n\n{doc}")));
        }
    }

    // 4. Hover over a declared prop name
    if let Some(prop) = ctx.front.props.iter().find(|p| norm_key(&p.name) == norm_key(ident)) {
        return Some(hover_markdown(&format!(
            "**Prop `{}`**: `{}`",
            prop.name,
            format_prop_detail(prop)
        )));
    }

    None
}

/// Produce LSP `Location` for Go-to-Definition at `(line, character)` (0-based).
pub fn definition(uri: &str, line: usize, character: usize, open_docs: &HashMap<String, String>) -> Option<Json> {
    let text = open_docs.get(uri)?;
    let ctx = collect_context(uri, open_docs)?;
    let cur_line = text.lines().nth(line)?;
    let byte_col = utf16_to_byte(cur_line, character);

    // 1. Local file path in `use:` or `src="..."`
    let path_tok = word_at(cur_line, byte_col, |c| c.is_ascii_alphanumeric() || matches!(c, '/' | '-' | '_' | '.'));
    if let Some(root) = &ctx.root {
        let candidate = root.join(path_tok);
        if !path_tok.is_empty() && candidate.is_file() {
            return Some(location(&path_to_uri(&candidate), 0));
        }
    }

    // 2. Component tag -> local component `.ppr` file
    let ident = word_at(cur_line, byte_col, |c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    if ident.is_empty() {
        return None;
    }
    if let Some((_, path, _)) = ctx.components.iter().find(|(t, _, _)| norm_key(t) == norm_key(ident)) {
        if !path.starts_with("std/")
            && let Some(root) = &ctx.root
        {
            let target = root.join(path);
            if target.is_file() {
                return Some(location(&path_to_uri(&target), 0));
            }
        }
    }

    // 3. Prop reference -> declaration line in current file's frontmatter
    if let Some(prop) = ctx.front.props.iter().find(|p| norm_key(&p.name) == norm_key(ident))
        && prop.line > 0
    {
        return Some(location(uri, prop.line.saturating_sub(1)));
    }

    None
}

/// Produce LSP `TextEdit[]` for `textDocument/formatting`.
pub fn format_document(uri: &str, open_docs: &HashMap<String, String>) -> Vec<Json> {
    let Some(text) = open_docs.get(uri) else {
        return vec![];
    };
    let formatted = papyros::fmt::format_source(text);
    if formatted == *text {
        return vec![];
    }

    let end_line = text.lines().count();
    let mut start = Object::new();
    start.insert("line", Json::from(0i64));
    start.insert("character", Json::from(0i64));
    let mut end = Object::new();
    end.insert("line", Json::from(end_line as i64));
    end.insert("character", Json::from(0i64));
    let mut range = Object::new();
    range.insert("start", Json::Object(start));
    range.insert("end", Json::Object(end));

    let mut edit = Object::new();
    edit.insert("range", Json::Object(range));
    edit.insert("newText", Json::String(formatted));
    vec![Json::Object(edit)]
}

// ── Helpers ─────────────────────────────────────────────────────────────

fn find_std_component_by_tag(tag: &str) -> Option<(&'static str, &'static str)> {
    let key = norm_key(tag);
    stdlib::FILES.iter().find(|(p, _)| norm_key(&component_name(p)) == key).copied()
}

fn format_prop_detail(p: &Prop) -> String {
    let mut s = p.ty.name();
    if !p.required && p.default.is_none() {
        s.push('?');
    }
    if let Some(d) = &p.default {
        s.push_str(" = ");
        s.push_str(d);
    }
    s
}

fn format_prop_summary(props: &[Prop]) -> String {
    if props.is_empty() {
        return "no props".into();
    }
    props
        .iter()
        .map(|p| format!("{}{}", p.name, if p.required { "" } else { "?" }))
        .collect::<Vec<_>>()
        .join(", ")
}

fn format_component_hover(tag: &str, path: &str, front: &Front) -> String {
    let mut md = format!("**`<{tag}>`** (`{path}`)\n");
    if front.props.is_empty() {
        md.push_str("\nNo props declared.");
    } else {
        md.push_str("\n**Props:**\n");
        for p in &front.props {
            let req = if p.required { " *(required)*" } else { "" };
            md.push_str(&format!("- `{}`: `{}`{req}\n", p.name, format_prop_detail(p)));
        }
    }
    md
}

fn hover_markdown(md: &str) -> Json {
    let mut contents = Object::new();
    contents.insert("kind", Json::String("markdown".into()));
    contents.insert("value", Json::String(md.to_string()));
    let mut obj = Object::new();
    obj.insert("contents", Json::Object(contents));
    Json::Object(obj)
}

fn location(uri: &str, line0: usize) -> Json {
    let mut pos = Object::new();
    pos.insert("line", Json::from(line0 as i64));
    pos.insert("character", Json::from(0i64));
    let mut range = Object::new();
    range.insert("start", Json::Object(pos.clone()));
    range.insert("end", Json::Object(pos));
    let mut obj = Object::new();
    obj.insert("uri", Json::String(uri.to_string()));
    obj.insert("range", Json::Object(range));
    Json::Object(obj)
}

fn completion_item(label: &str, kind: i64, detail: Option<&str>, insert_text: Option<&str>) -> Json {
    completion_item_with_doc(label, kind, detail, None, insert_text)
}

fn completion_item_with_doc(
    label: &str,
    kind: i64,
    detail: Option<&str>,
    doc: Option<&str>,
    insert_text: Option<&str>,
) -> Json {
    let mut obj = Object::new();
    obj.insert("label", Json::String(label.to_string()));
    obj.insert("kind", Json::from(kind));
    if let Some(d) = detail {
        obj.insert("detail", Json::String(d.to_string()));
    }
    if let Some(doc) = doc {
        let mut markup = Object::new();
        markup.insert("kind", Json::String("markdown".into()));
        markup.insert("value", Json::String(doc.to_string()));
        obj.insert("documentation", Json::Object(markup));
    }
    if let Some(ins) = insert_text {
        obj.insert("insertText", Json::String(ins.to_string()));
    }
    Json::Object(obj)
}

fn utf16_to_byte(line: &str, utf16_col: usize) -> usize {
    let mut units = 0usize;
    for (idx, ch) in line.char_indices() {
        if units >= utf16_col {
            return idx;
        }
        units += ch.len_utf16();
    }
    line.len()
}

fn utf16_prefix(line: &str, utf16_col: usize) -> &str {
    &line[..utf16_to_byte(line, utf16_col)]
}

fn word_at(line: &str, byte_col: usize, pred: impl Fn(char) -> bool) -> &str {
    let col = byte_col.min(line.len());
    let start = line[..col]
        .char_indices()
        .rev()
        .take_while(|(_, c)| pred(*c))
        .last()
        .map_or(col, |(i, _)| i);
    let end = line[col..]
        .char_indices()
        .take_while(|(_, c)| pred(*c))
        .last()
        .map_or(col, |(i, c)| col + i + c.len_utf8());
    &line[start..end]
}

fn is_inside_class_attr(prefix: &str) -> bool {
    let Some(idx) = prefix.rfind("class=") else { return false };
    let after = &prefix[idx + "class=".len()..];
    let Some(q) = after.chars().next().filter(|&c| c == '"' || c == '\'') else { return false };
    let rest = &after[1..];
    !rest.contains(q) && !rest.contains('{')
}

fn open_expr_prefix(prefix: &str) -> Option<&str> {
    let mut last_open = None;
    let mut depth = 0usize;
    for (i, c) in prefix.char_indices() {
        match c {
            '{' => {
                if depth == 0 {
                    last_open = Some(i + 1);
                }
                depth += 1;
            }
            '}' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    last_open = None;
                }
            }
            _ => {}
        }
    }
    if depth > 0 { last_open.map(|i| &prefix[i..]) } else { None }
}

/// If the cursor is inside an unclosed `<Tag ...`, returns `(tag_name, Some(after_tag))`
/// when past whitespace, or `(partial_tag, None)` when still typing the tag name.
fn open_tag_context(prefix: &str) -> Option<(&str, Option<&str>)> {
    let open = prefix.rfind('<')?;
    let after = &prefix[open + 1..];
    if after.starts_with('/') || after.contains('>') {
        return None;
    }
    if let Some(ws) = after.find(char::is_whitespace) {
        let tag = &after[..ws];
        (!tag.is_empty()).then_some((tag, Some(&after[ws..])))
    } else {
        Some((after, None))
    }
}

fn placeholder_object(props: &[Prop]) -> Json {
    let mut obj = Object::new();
    for p in props {
        if p.required {
            obj.insert(p.name.clone(), placeholder_value(&p.ty));
        }
    }
    Json::Object(obj)
}

fn placeholder_value(ty: &Ty) -> Json {
    match ty {
        Ty::String | Ty::Content | Ty::Path => Json::String(String::new()),
        Ty::Number | Ty::Int => Json::from(0i64),
        Ty::Bool => Json::Bool(false),
        Ty::Length => Json::String("0pt".into()),
        Ty::Color => Json::String("#000000".into()),
        Ty::Date => Json::String(papyros::today_utc().map_or_else(|| "2000-01-01".into(), |(y, m, d)| format!("{y:04}-{m:02}-{d:02}"))),
        Ty::Any => Json::Null,
        Ty::List(_) => Json::Array(vec![]),
        Ty::Object(fields) => placeholder_object(fields),
    }
}
