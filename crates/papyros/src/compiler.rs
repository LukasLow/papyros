//! Projekt laden: Einstieg, Layout, `use:`-Auflösung, Includes.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;

use crate::ast::{Block, Inline, Item};
use crate::css::{self, Rule};
use crate::diag::{Diagnostic, suggest};
use crate::front::{self, Front};
use crate::parse::{self, Body};
use crate::stdlib;

pub struct PrsFile {
    pub path: String,
    /// Verzeichnis mit abschließendem `/`, als absoluter Projektpfad (`/kapitel/`).
    pub dir: String,
    pub front: Front,
    pub body: Body,
    pub rules: Vec<Rule>,
}

pub struct Component {
    pub name: String,
    pub file: Rc<PrsFile>,
}

pub struct Unit {
    pub entry: Rc<PrsFile>,
    /// In Definitionsreihenfolge (Abhängigkeiten zuerst).
    pub components: Vec<Component>,
    pub includes: HashMap<String, Rc<PrsFile>>,
    /// Globale Regeln aus `.css`-Dateien (mit Datei).
    pub global_css: Vec<(Rule, String)>,
    pub fonts: Vec<String>,
    pub bibs: Vec<String>,
}

pub fn dir_of(path: &str) -> String {
    match path.rfind('/') {
        Some(i) => format!("/{}/", &path[..i]),
        None => "/".to_string(),
    }
}

/// `dir` + `rel` normalisieren → Projektpfad ohne führenden `/`.
pub fn join(dir: &str, rel: &str) -> String {
    let mut parts: Vec<&str> = if rel.starts_with('/') { vec![] } else { dir.split('/').filter(|s| !s.is_empty()).collect() };
    for seg in rel.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            s => parts.push(s),
        }
    }
    parts.join("/")
}

pub fn parse_prs(path: &str, text: &str) -> Result<PrsFile, Vec<Diagnostic>> {
    let mut errors = vec![];
    let (yaml, body_src, first_line) = match front::split(text) {
        front::Head::Present { yaml, line, body, body_line } => (Some((yaml, line)), body, body_line),
        front::Head::Absent => (None, text, 1),
        front::Head::Unclosed => return Err(vec![front::Head::unclosed_error(path)]),
    };
    let front = match yaml {
        Some((y, line)) => front::parse(y, line, path).unwrap_or_else(|mut e| {
            errors.append(&mut e);
            Front::default()
        }),
        None => Front::default(),
    };
    let body = match parse::parse_body(body_src, first_line, path) {
        Ok(b) => b,
        Err(mut e) => {
            errors.append(&mut e);
            return Err(errors);
        }
    };
    let mut rules = vec![];
    for (src, line) in &body.styles {
        match css::parse_sheet(src, *line, path) {
            Ok(mut r) => rules.append(&mut r),
            Err(mut e) => errors.append(&mut e),
        }
    }
    if !errors.is_empty() {
        return Err(errors);
    }
    Ok(PrsFile { path: path.to_string(), dir: dir_of(path), front, body, rules })
}

/// Normalisiert Bezeichner (case-insensitiv, ignoriert `-`, `_` und Leerzeichen).
pub fn norm_key(s: &str) -> String {
    s.chars().filter(|c| !matches!(c, '-' | '_' | ' ')).flat_map(char::to_lowercase).collect()
}

/// Dateiname → Komponentenname: `german-letterwindow.prs` → `GermanLetterwindow`.
pub fn component_name(path: &str) -> String {
    let stem = path.rsplit('/').next().unwrap_or(path);
    let stem = stem.strip_suffix(".prs").unwrap_or(stem);
    let mut out = String::new();
    let mut upper = true;
    for c in stem.chars() {
        if c == '-' || c == '_' || c == ' ' {
            upper = true;
        } else if upper {
            out.extend(c.to_uppercase());
            upper = false;
        } else {
            out.push(c);
        }
    }
    out
}

struct Loader<'a> {
    files: &'a BTreeMap<String, Vec<u8>>,
    errors: Vec<Diagnostic>,
    components: Vec<Component>,
    seen: HashSet<String>,
    includes: HashMap<String, Rc<PrsFile>>,
    global_css: Vec<(Rule, String)>,
    fonts: Vec<String>,
    bibs: Vec<String>,
}

impl Loader<'_> {
    fn read(&mut self, path: &str) -> Option<String> {
        if path.starts_with("std/") {
            return stdlib::get(path).map(str::to_string);
        }
        let bytes = self.files.get(path)?;
        match String::from_utf8(bytes.clone()) {
            Ok(s) => Some(s),
            Err(_) => {
                self.errors.push(Diagnostic::error("Datei ist kein gültiges UTF-8").in_file(path));
                None
            }
        }
    }

    fn load(&mut self, path: &str) -> Option<Rc<PrsFile>> {
        let text = self.read(path)?;
        match parse_prs(path, &text) {
            Ok(f) => Some(Rc::new(f)),
            Err(mut e) => {
                self.errors.append(&mut e);
                None
            }
        }
    }

    /// `use:`-Einträge einer Datei auflösen.
    fn resolve_uses(&mut self, file: &PrsFile) {
        for (raw_pattern, line) in file.front.uses.clone() {
            let pattern = raw_pattern.trim().replace('\\', "/");
            let lower = pattern.to_lowercase();
            let lower_trim = lower.strip_prefix('/').unwrap_or(&lower);
            if lower_trim.starts_with("std:") {
                self.errors.push(
                    Diagnostic::error(format!("`{raw_pattern}`: die alte `std:`-Syntax gibt es nicht mehr"))
                        .at(&file.path, line)
                        .hint("nutze normale Pfade unter `std/`, z. B. `use: std/paper/a4`, `use: std/norm/din5008-b` oder `use: std/comp/german-letterwindow`"),
                );
                continue;
            }
            if lower_trim == "std" || lower_trim.starts_with("std/") {
                match stdlib::resolve(&pattern) {
                    Ok(paths) if !paths.is_empty() => {
                        for p in paths {
                            self.add_file(p, &file.path, line);
                        }
                    }
                    Ok(_) => {
                        let all = stdlib::all_paths();
                        let hint = suggest(lower_trim.strip_suffix(".prs").unwrap_or(lower_trim), all.iter().map(String::as_str))
                            .map(|s| format!("meintest du `{s}`?"))
                            .unwrap_or_else(|| "Übersicht mit `papyros std` (std/paper/…, std/norm/…, std/comp/…)".into());
                        self.errors.push(
                            Diagnostic::error(format!("`use: {raw_pattern}` findet nichts in der Standardbibliothek"))
                                .at(&file.path, line)
                                .hint(hint),
                        );
                    }
                    Err(e) => {
                        self.errors.push(Diagnostic::error(format!("ungültiges Muster `{raw_pattern}`: {e}")).at(&file.path, line));
                    }
                }
                continue;
            }
            let full = join(&file.dir, &pattern);
            let full_lower = full.to_lowercase();
            let matches: Vec<String> = if full_lower.contains('*') || full_lower.contains('?') || full_lower.contains('[') {
                let matcher = match akku::fs::GlobMatcher::new(&full_lower) {
                    Ok(m) => m,
                    Err(e) => {
                        self.errors.push(Diagnostic::error(format!("ungültiges Muster `{raw_pattern}`: {e}")).at(&file.path, line));
                        continue;
                    }
                };
                self.files
                    .keys()
                    .filter(|k| {
                        let kl = k.to_lowercase();
                        let no_ext = kl.strip_suffix(".prs").unwrap_or(&kl);
                        matcher.is_match(&kl) || matcher.is_match(no_ext)
                    })
                    .cloned()
                    .collect()
            } else {
                let with_prs = format!("{full_lower}.prs");
                self.files
                    .keys()
                    .filter(|k| {
                        let kl = k.to_lowercase();
                        kl == full_lower || kl == with_prs
                    })
                    .cloned()
                    .collect()
            };
            if matches.is_empty() {
                let hint = suggest(&full, self.files.keys().map(String::as_str)).map(|s| format!("meintest du `{s}`?"));
                let mut d = Diagnostic::error(format!("`use: {raw_pattern}` findet keine Datei")).at(&file.path, line);
                if let Some(h) = hint {
                    d = d.hint(h);
                }
                self.errors.push(d);
            }
            for m in matches {
                self.add_file(&m, &file.path, line);
            }
        }
    }

    fn add_file(&mut self, path: &str, from: &str, line: usize) {
        if !self.seen.insert(path.to_lowercase()) {
            return;
        }
        let ext = path.rsplit('.').next().unwrap_or("").to_lowercase();
        match ext.as_str() {
            "prs" => {
                let Some(file) = self.load(path) else { return };
                let name = component_name(path);
                let key = norm_key(&name);
                if let Some(other) = self.components.iter().find(|c| norm_key(&c.name) == key) {
                    self.errors.push(
                        Diagnostic::error(format!("Komponente <{name}> gibt es doppelt: {} und {path}", other.file.path))
                            .at(from, line)
                            .hint("benenne eine der Dateien um"),
                    );
                    return;
                }
                self.resolve_uses(&file);
                // `<Include>` darf auch innerhalb einer Komponente stehen.
                self.collect_includes(&file);
                self.components.push(Component { name, file });
            }
            "css" => {
                let Some(text) = self.read(path) else { return };
                match css::parse_sheet(&text, 1, path) {
                    Ok(rules) => self.global_css.extend(rules.into_iter().map(|r| (r, path.to_string()))),
                    Err(mut e) => self.errors.append(&mut e),
                }
            }
            "ttf" | "otf" | "ttc" | "otc" => self.fonts.push(path.to_string()),
            "bib" | "yml" | "yaml" => self.bibs.push(path.to_string()),
            "json" | "png" | "jpg" | "jpeg" | "svg" | "gif" | "webp" | "pdf" => {}
            other => self.errors.push(
                Diagnostic::error(format!("`use:` kennt den Dateityp `.{other}` nicht ({path})"))
                    .at(from, line)
                    .hint("erlaubt: .prs (Komponenten), .css (Styles), .ttf/.otf (Schriften), .bib/.yml (Literatur)"),
            ),
        }
    }

    /// `<Include src="…">` in Blöcken finden und laden.
    fn collect_includes(&mut self, file: &PrsFile) {
        let mut srcs = vec![];
        walk_blocks(&file.body.blocks, &mut |item| {
            if let Item::Element(el) = item
                && norm_key(&el.name) == "include"
                && let Some(src) = el.attr_str("src")
            {
                srcs.push((src.to_string(), el.line));
            }
        });
        for (src, line) in srcs {
            let full = join(&file.dir, &src);
            let full_lower = full.to_lowercase();
            let paths = match akku::fs::GlobMatcher::new(&full_lower) {
                Ok(m) => self.files.keys().filter(|k| m.is_match(&k.to_lowercase())).cloned().collect::<Vec<_>>(),
                Err(_) => vec![full.clone()],
            };
            if paths.is_empty() {
                self.errors.push(Diagnostic::error(format!("<Include src=\"{src}\"> findet keine Datei")).at(&file.path, line));
            }
            for p in paths {
                if self.includes.contains_key(&p) || p == file.path {
                    continue;
                }
                if let Some(inc) = self.load(&p) {
                    self.resolve_uses(&inc);
                    self.includes.insert(p.clone(), inc.clone());
                    self.collect_includes(&inc);
                }
            }
        }
    }
}

pub fn walk_blocks(blocks: &[Block], f: &mut dyn FnMut(&Item)) {
    for b in blocks {
        match b {
            Block::Item(item) => walk_item(item, f),
            Block::Heading { body, .. } | Block::Paragraph { body, .. } => walk_inlines(body, f),
            Block::List { items, .. } => items.iter().for_each(|i| walk_blocks(i, f)),
            Block::Quote { body, .. } => walk_blocks(body, f),
            Block::Table { header, rows, .. } => {
                header.iter().for_each(|c| walk_inlines(c, f));
                rows.iter().flatten().for_each(|c| walk_inlines(c, f));
            }
            _ => {}
        }
    }
}

fn walk_inlines(inlines: &[Inline], f: &mut dyn FnMut(&Item)) {
    for i in inlines {
        match i {
            Inline::Item(item) => walk_item(item, f),
            Inline::Strong(b) | Inline::Emph(b) | Inline::Strike(b) | Inline::Footnote(b) => walk_inlines(b, f),
            Inline::Link { body, .. } => walk_inlines(body, f),
            _ => {}
        }
    }
}

fn walk_item(item: &Item, f: &mut dyn FnMut(&Item)) {
    f(item);
    match item {
        Item::Element(el) => walk_blocks(&el.children, f),
        Item::If { branches, otherwise, .. } => {
            branches.iter().for_each(|(_, b)| walk_blocks(b, f));
            if let Some(o) = otherwise {
                walk_blocks(o, f);
            }
        }
        Item::Each { body, .. } => walk_blocks(body, f),
        _ => {}
    }
}

pub fn load(files: &BTreeMap<String, Vec<u8>>, entry: &str) -> Result<Unit, Vec<Diagnostic>> {
    let mut l = Loader {
        files,
        errors: vec![],
        components: vec![],
        seen: HashSet::new(),
        includes: HashMap::new(),
        global_css: vec![],
        fonts: vec![],
        bibs: vec![],
    };
    if let Some(conflict) = files.keys().find(|k| k.to_lowercase().starts_with("std/")) {
        l.errors.push(
            Diagnostic::error(format!("Der Ordner `std/` ist für die eingebaute Standardbibliothek reserviert (gefunden: `{conflict}`)"))
                .hint("benenne den Ordner im Projekt um, z. B. `comp/`"),
        );
        return Err(l.errors);
    }
    l.seen.insert(entry.to_lowercase());
    let Some(entry_file) = l.load(entry) else {
        if l.errors.is_empty() {
            l.errors.push(Diagnostic::error(format!("Einstiegsdatei `{entry}` nicht gefunden")));
        }
        return Err(l.errors);
    };

    l.resolve_uses(&entry_file);
    l.collect_includes(&entry_file);

    if !l.errors.is_empty() {
        return Err(l.errors);
    }

    let components = order_components(l.components).map_err(|e| vec![e])?;
    Ok(Unit {
        entry: entry_file,
        components,
        includes: l.includes,
        global_css: l.global_css,
        fonts: l.fonts,
        bibs: l.bibs,
    })
}

/// Komponenten so sortieren, dass Abhängigkeiten zuerst definiert werden.
fn order_components(comps: Vec<Component>) -> Result<Vec<Component>, Diagnostic> {
    let names: HashSet<String> = comps.iter().map(|c| norm_key(&c.name)).collect();
    let deps: Vec<HashSet<String>> = comps
        .iter()
        .map(|c| {
            let self_key = norm_key(&c.name);
            let mut d = HashSet::new();
            walk_blocks(&c.file.body.blocks, &mut |item| {
                if let Item::Element(el) = item {
                    let k = norm_key(&el.name);
                    if names.contains(&k) && k != self_key {
                        d.insert(k);
                    }
                }
            });
            d
        })
        .collect();
    let mut done: HashSet<String> = HashSet::new();
    let mut order = vec![];
    let mut remaining: Vec<usize> = (0..comps.len()).collect();
    while !remaining.is_empty() {
        let before = remaining.len();
        remaining.retain(|&i| {
            if deps[i].iter().all(|d| done.contains(d)) {
                done.insert(norm_key(&comps[i].name));
                order.push(i);
                false
            } else {
                true
            }
        });
        if remaining.len() == before {
            let cycle: Vec<String> = remaining.iter().map(|&i| comps[i].name.clone()).collect();
            return Err(Diagnostic::error(format!("Komponenten benutzen sich gegenseitig im Kreis: {}", cycle.join(" → "))));
        }
    }
    let mut slots: Vec<Option<Component>> = comps.into_iter().map(Some).collect();
    Ok(order.into_iter().filter_map(|i| slots[i].take()).collect())
}
