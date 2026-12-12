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

/// Projektdatei zu einem Projektpfad: exakt, sonst ohne Rücksicht auf Groß-/Kleinschreibung.
///
/// Eine Regel für **alle** Dateipfade: Attribute (`src="…"`), CSS-`url(…)`, `<Include>`,
/// `data:` und die Typst-Welt finden `Bilder/Logo.PNG` wie `bilder/logo.png`. Liefert
/// den tatsächlichen Pfad aus dem Projekt (für die Typst-Welt), nie nur eine Fundstelle.
pub fn find_path<'a>(paths: impl Iterator<Item = &'a String>, path: &str) -> Option<&'a String> {
    // Der exakte Treffer wird zuerst geprüft (Normalfall, ohne Umwandlung).
    let mut lower: Option<String> = None;
    let mut fallback: Option<&'a String> = None;
    for p in paths {
        if p == path {
            return Some(p);
        }
        if fallback.is_none() {
            let l = lower.get_or_insert_with(|| path.to_lowercase());
            if p.to_lowercase() == *l {
                fallback = Some(p);
            }
        }
    }
    fallback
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

/// Erlaubte `use:`-Dateitypen (für Fehlermeldungen).
const USE_TYPES_HINT: &str = "erlaubt: .prs (Komponenten), .css (Styles), .ttf/.otf (Schriften), .bib/.yml (Literatur)";

/// Taugt ein Komponentenname als Typst-Bezeichner (`__c_<Name>`)?
fn name_ok(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(char::is_alphabetic) && chars.all(char::is_alphanumeric)
}

/// Welche Projektdateien ein `use:`-Muster trifft (relativ zu `dir`).
///
/// Globs werden wie in `<Include>` gematcht (ohne `.prs`). Ohne Platzhalter
/// zählt zusätzlich der Ordnername: `use: comp` ≡ `use: comp/*` – analog zu
/// `use: std/comp`.
fn use_matches(pattern: &str, dir: &str, files: &BTreeMap<String, Vec<u8>>) -> Result<Vec<String>, String> {
    let full = join(dir, pattern);
    let full_lower = full.to_lowercase();
    if full_lower.contains('*') || full_lower.contains('?') || full_lower.contains('[') {
        let matcher = akku::fs::GlobMatcher::new(&full_lower).map_err(|e| e.to_string())?;
        return Ok(files
            .keys()
            .filter(|k| {
                let kl = k.to_lowercase();
                let no_ext = kl.strip_suffix(".prs").unwrap_or(&kl);
                matcher.is_match(&kl) || matcher.is_match(no_ext)
            })
            .cloned()
            .collect());
    }
    let with_prs = format!("{full_lower}.prs");
    let mut hits: Vec<String> = files
        .keys()
        .filter(|k| {
            let kl = k.to_lowercase();
            kl == full_lower || kl == with_prs
        })
        .cloned()
        .collect();
    if hits.is_empty() {
        let prefix = format!("{}/", full_lower.trim_end_matches('/'));
        hits = files.keys().filter(|k| k.to_lowercase().starts_with(&prefix)).cloned().collect();
    }
    Ok(hits)
}

struct Loader<'a> {
    files: &'a BTreeMap<String, Vec<u8>>,
    errors: Vec<Diagnostic>,
    components: Vec<Component>,
    /// Komponentenname (normalisiert) → Datei; fängt auch transitive Duplikate.
    names: HashMap<String, String>,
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
        // Eine Regel für alle Dateipfade: Groß-/Kleinschreibung ist egal.
        let bytes = find_path(self.files.keys(), path).and_then(|p| self.files.get(p))?;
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
            let matches = match use_matches(&pattern, &file.dir, self.files) {
                Ok(m) => m,
                Err(e) => {
                    self.errors.push(Diagnostic::error(format!("ungültiges Muster `{raw_pattern}`: {e}")).at(&file.path, line));
                    continue;
                }
            };
            if matches.is_empty() {
                let full = join(&file.dir, &pattern);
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
        // Endung der Datei, nicht des ganzen Pfads (sonst landet der Ordner in der Meldung).
        let file_name = path.rsplit('/').next().unwrap_or(path);
        let ext = file_name.rsplit_once('.').map(|(_, e)| e.to_lowercase()).unwrap_or_default();
        match ext.as_str() {
            "prs" => {
                let Some(file) = self.load(path) else { return };
                let name = component_name(path);
                if !name_ok(&name) {
                    self.errors.push(
                        Diagnostic::error(format!("Komponenten-Datei `{path}` ergibt keinen gültigen Namen <{name}>"))
                            .at(from, line)
                            .hint(format!("erlaubt sind Buchstaben und Ziffern; benenne die Datei um ({path})")),
                    );
                    return;
                }
                let key = norm_key(&name);
                if let Some(other) = self.names.get(&key) {
                    self.errors.push(
                        Diagnostic::error(format!("Komponente <{name}> gibt es doppelt: {other} und {path}"))
                            .at(from, line)
                            .hint("benenne eine der Dateien um"),
                    );
                    return;
                }
                // Namen vor `resolve_uses` merken, damit auch Duplikate durch die
                // `use:`-Kette auffallen (nicht nur solche im selben Kopf).
                self.names.insert(key, path.to_string());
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
            "" => self.errors.push(
                Diagnostic::error(format!("`use:` braucht eine Dateiendung ({path})")).at(from, line).hint(USE_TYPES_HINT),
            ),
            other => self.errors.push(
                Diagnostic::error(format!("`use:` kennt den Dateityp `.{other}` nicht ({path})")).at(from, line).hint(USE_TYPES_HINT),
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
                Err(e) => {
                    // `kap[1.prs` darf nicht stillschweigend nichts einbinden.
                    self.errors.push(
                        Diagnostic::error(format!("<Include src=\"{src}\">: ungültiges Muster: {e}")).at(&file.path, line),
                    );
                    continue;
                }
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
        names: HashMap::new(),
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

    let components = order_components(l.components, files, &l.includes).map_err(|e| vec![e])?;
    Ok(Unit {
        entry: entry_file,
        components,
        includes: l.includes,
        global_css: l.global_css,
        fonts: l.fonts,
        bibs: l.bibs,
    })
}

/// `__c_<Name>(…)`-Aufrufe in freiem Typst-Code (`<typst>`) finden.
fn raw_calls(code: &str, names: &HashSet<String>, out: &mut HashSet<String>) {
    let mut rest = code;
    while let Some(at) = rest.find("__c_") {
        rest = &rest[at + 4..];
        let end = rest.find(|c: char| !(c.is_alphanumeric() || c == '_' || c == '-')).unwrap_or(rest.len());
        let key = norm_key(&rest[..end]);
        if names.contains(&key) {
            out.insert(key);
        }
        rest = &rest[end..];
    }
}

/// Komponenten sammeln, die eine Datei benutzt: Elemente in Blöcken und
/// Fußnoten, `__c_*` in `<typst>`-Code sowie alles über `<Include>`-Dateien.
fn collect_used(
    file: &PrsFile,
    names: &HashSet<String>,
    includes: &HashMap<String, Rc<PrsFile>>,
    visited: &mut HashSet<String>,
    out: &mut HashSet<String>,
) {
    let mut srcs: Vec<String> = vec![];
    {
        let mut look = |item: &Item| match item {
            Item::Element(el) => {
                let key = norm_key(&el.name);
                if names.contains(&key) {
                    out.insert(key.clone());
                }
                if key == "include" && let Some(src) = el.attr_str("src") {
                    srcs.push(src.to_string());
                }
            }
            Item::Raw { code, .. } => raw_calls(code, names, out),
            _ => {}
        };
        walk_blocks(&file.body.blocks, &mut look);
        // Fußnoten hängen nicht an den Blöcken, werden aber im Komponenten-Rumpf erzeugt.
        for body in file.body.footnotes.values() {
            walk_inlines(body, &mut look);
        }
    }
    for src in srcs {
        let full_lower = join(&file.dir, &src).to_lowercase();
        let Ok(matcher) = akku::fs::GlobMatcher::new(&full_lower) else { continue };
        for (path, inc) in includes {
            if matcher.is_match(&path.to_lowercase()) && visited.insert(path.clone()) {
                collect_used(inc, names, includes, visited, out);
            }
        }
    }
}

fn ready(i: usize, deps: &[HashSet<String>], done: &HashSet<String>) -> bool {
    deps[i].iter().all(|d| done.contains(d))
}

/// Komponenten so sortieren, dass Abhängigkeiten zuerst definiert werden.
///
/// Harte Abhängigkeiten (benutzte Komponenten) bestimmen die Reihenfolge und
/// melden Kreise; `use:`-Kanten sind nur ein Wunsch, damit gegenseitige
/// `use:`-Listen keinen falschen Kreis ergeben.
fn order_components(
    comps: Vec<Component>,
    files: &BTreeMap<String, Vec<u8>>,
    includes: &HashMap<String, Rc<PrsFile>>,
) -> Result<Vec<Component>, Diagnostic> {
    let names: HashSet<String> = comps.iter().map(|c| norm_key(&c.name)).collect();
    let paths: HashSet<String> = comps.iter().map(|c| c.file.path.clone()).collect();
    let mut hard: Vec<HashSet<String>> = Vec::with_capacity(comps.len());
    let mut soft: Vec<HashSet<String>> = Vec::with_capacity(comps.len());
    for comp in &comps {
        let self_key = norm_key(&comp.name);
        let mut deps = HashSet::new();
        collect_used(&comp.file, &names, includes, &mut HashSet::new(), &mut deps);
        deps.remove(&self_key);
        let mut wish = HashSet::new();
        for (raw, _) in &comp.file.front.uses {
            let pattern = raw.trim().replace('\\', "/");
            let lower = pattern.to_lowercase();
            let lower = lower.strip_prefix('/').unwrap_or(&lower);
            if lower == "std" || lower.starts_with("std/") || lower.starts_with("std:") {
                continue;
            }
            let Ok(hits) = use_matches(&pattern, &comp.file.dir, files) else { continue };
            for hit in hits {
                if !paths.contains(&hit) {
                    continue;
                }
                if let Some(other) = comps.iter().find(|o| o.file.path == hit) {
                    let key = norm_key(&other.name);
                    if key != self_key && !deps.contains(&key) {
                        wish.insert(key);
                    }
                }
            }
        }
        hard.push(deps);
        soft.push(wish);
    }
    let mut done: HashSet<String> = HashSet::new();
    let mut order = vec![];
    let mut remaining: Vec<usize> = (0..comps.len()).collect();
    while !remaining.is_empty() {
        let pick = remaining
            .iter()
            .copied()
            .find(|&i| ready(i, &hard, &done) && soft[i].iter().all(|d| done.contains(d)))
            .or_else(|| remaining.iter().copied().find(|&i| ready(i, &hard, &done)));
        match pick {
            Some(i) => {
                remaining.retain(|&j| j != i);
                done.insert(norm_key(&comps[i].name));
                order.push(i);
            }
            None => {
                let cycle: Vec<String> = remaining.iter().map(|&i| comps[i].name.clone()).collect();
                return Err(Diagnostic::error(format!(
                    "Komponenten benutzen sich gegenseitig im Kreis: {}",
                    cycle.join(" → ")
                )));
            }
        }
    }
    let mut slots: Vec<Option<Component>> = comps.into_iter().map(Some).collect();
    Ok(order.into_iter().filter_map(|i| slots[i].take()).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project(list: &[(&str, &str)]) -> (Vec<Component>, BTreeMap<String, Vec<u8>>) {
        let files: BTreeMap<String, Vec<u8>> = list.iter().map(|(p, t)| (p.to_string(), t.as_bytes().to_vec())).collect();
        let comps = list
            .iter()
            .map(|(p, t)| Component { name: component_name(p), file: Rc::new(parse_prs(p, t).expect("Datei")) })
            .collect();
        (comps, files)
    }

    fn order(list: &[(&str, &str)]) -> Vec<String> {
        let (comps, files) = project(list);
        order_components(comps, &files, &HashMap::new()).expect("Reihenfolge").into_iter().map(|c| c.name).collect()
    }

    #[test]
    fn dateipfade_ignorieren_gross_klein() {
        let files: BTreeMap<String, Vec<u8>> =
            [("bilder/logo.png".to_string(), vec![]), ("Bilder/Logo.PNG".to_string(), vec![])].into_iter().collect();
        // Ein exakter Treffer gewinnt gegen eine anders geschriebene Datei.
        assert_eq!(find_path(files.keys(), "bilder/logo.png").map(String::as_str), Some("bilder/logo.png"));
        assert_eq!(find_path(files.keys(), "Bilder/Logo.PNG").map(String::as_str), Some("Bilder/Logo.PNG"));

        let files: BTreeMap<String, Vec<u8>> = [("kapitel/eins.prs".to_string(), vec![])].into_iter().collect();
        assert_eq!(find_path(files.keys(), "Kapitel/Eins.PRS").map(String::as_str), Some("kapitel/eins.prs"));
        assert_eq!(find_path(files.keys(), "kapitel/zwei.prs"), None);
    }

    #[test]
    fn komponentennamen_werden_geprueft() {
        assert!(name_ok(&component_name("cmp/card-v2.prs")));
        assert!(name_ok(&component_name("cmp/card_v2.prs")));
        assert!(name_ok(&component_name("cmp/größe.prs")));
        assert!(!name_ok(&component_name("cmp/card.v2.prs")));
        assert!(!name_ok(&component_name("2karten.prs")));
    }

    #[test]
    fn use_kante_kommt_zuerst() {
        // `a` benutzt `b` nur im Kopf – trotzdem muss `b` zuerst da stehen.
        assert_eq!(order(&[("a.prs", "---\nuse: b.prs\n---\nA\n"), ("b.prs", "B\n")]), ["B", "A"]);
    }

    #[test]
    fn gegenseitige_use_koepfe_sind_kein_kreis() {
        let both = [("a.prs", "---\nuse: b.prs\n---\nA\n"), ("b.prs", "---\nuse: a.prs\n---\nB\n")];
        assert_eq!(order(&both), ["A", "B"]);
    }

    #[test]
    fn echter_kreis_ist_ein_fehler() {
        let (comps, files) = project(&[("a.prs", "<B/>\n"), ("b.prs", "<A/>\n")]);
        let e = match order_components(comps, &files, &HashMap::new()) {
            Ok(_) => panic!("Kreis erwartet"),
            Err(e) => e,
        };
        assert!(e.message.contains("Kreis"), "Meldung unerwartet: {e}");
    }
}
