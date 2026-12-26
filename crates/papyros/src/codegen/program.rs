//! Kopf des Programms: Prelude, Theme, Datenbindungen, Seitenregeln und die automatische Bibliografie.

use super::*;
use super::util::{align_kw, args, pseudo_file, push_captured, typst_ident_ok};

impl<'a> Gen<'a> {
    pub(super) fn program(&mut self, data: Option<&Json>, today: Option<(i32, u8, u8)>) {
        let unit = self.unit;
        let entry = unit.entry.clone();

        let lang = entry.front.lang.clone().unwrap_or_else(|| "en".into());
        self.w(&format!("#let __pp_lang = {}\n", quote(&lang)));
        match self.security.max_loop_iterations {
            Some(limit) => self.w(&format!("#let __pp_max_iter = {limit}\n")),
            None => self.w("#let __pp_max_iter = none\n"),
        }
        match self.security.max_total_iterations {
            Some(limit) => self.w(&format!("#let __pp_max_total = {limit}\n")),
            None => self.w("#let __pp_max_total = none\n"),
        }
        self.w("#let __pp_budget = __pp_max_total\n");
        // Farbtabelle aus `value.rs` – eine Quelle für Rust und Typst.
        self.w(&crate::value::typst_named_colors());
        self.w(PRELUDE);
        self.w("\n");

        // meta aus dem Dokument-Kopf
        let mut meta: Vec<(String, Json)> = vec![];
        for (k, v) in &entry.front.meta {
            if matches!(k.as_str(), "props" | "use") {
                continue;
            }
            meta.retain(|(mk, _)| mk != k);
            meta.push((k.clone(), v.clone()));
        }
        let meta_parts: Vec<String> = meta.iter().map(|(k, v)| format!("{}: {}", quote(k), front::json_to_typst(v))).collect();
        self.w(&format!("#let meta = ({})\n", if meta_parts.is_empty() { ":".to_string() } else { meta_parts.join(", ") }));
        // `today` ist immer definiert, damit `{#if today}` auch ohne Datumsangabe funktioniert.
        match today {
            Some((y, m, d)) => self.w(&format!("#let today = std.datetime(year: {y}, month: {m}, day: {d})\n")),
            None => self.w("#let today = none\n"),
        }
        let bibs: Vec<String> = unit.bibs.iter().map(|b| quote(&format!("/{b}"))).collect();
        self.w(&format!("#let __pp_bib = ({})\n", if bibs.is_empty() { String::new() } else { format!("{},", bibs.join(", ")) }));
        // Zitierstil: Groß-/Kleinschreibung ist egal, eigene `.csl`-Dateien werden
        // vorab geprüft (sonst scheitert erst Typst mit einer kryptischen Meldung).
        let style = match entry.front.citation_style.as_deref() {
            Some(s) if s.to_lowercase().ends_with(".csl") => self.resolve_path(&entry, 0, s),
            Some(s) => quote(&cite_style(s)),
            None => quote("apa"),
        };
        self.w(&format!("#let __pp_cite_style = {style}\n"));

        // Globale Klassen und Theme-Variablen sammeln (CSS-Dateien, Dokument)
        let mut global_rules: Vec<(Rule, String)> = unit.global_css.clone();
        global_rules.extend(entry.rules.iter().cloned().map(|r| (r, entry.path.clone())));
        // `url(…)` in globalen `.css`-Dateien relativ zur `.css`-Datei auflösen – bisher
        // wurde es relativ zum Dokument gesucht.
        for (r, f) in &mut global_rules {
            if f.ends_with(".css") {
                css::absolutize_urls(&mut r.decls, &crate::compiler::dir_of(f));
            }
        }
        for (r, f) in &global_rules {
            // Nur `.css`-Dateien sind global; `<style>`-Klassen (auch im Dokument) sind
            // datei-lokal und dürfen gleichnamige Klassen in Komponenten nicht überschreiben.
            let global = f.ends_with(".css");
            match &r.selector {
                Selector::Root => css::collect_vars(&r.decls, &mut self.theme_vars),
                Selector::Class(c) if global => self.global_classes.push((c.clone(), r.decls.clone(), f.clone())),
                Selector::Class(c) => self.doc_classes.push((c.clone(), r.decls.clone(), f.clone())),
                Selector::ClassElement(c, e) if global => {
                    self.global_class_elements.push((c.clone(), e.clone(), r.decls.clone(), f.clone()));
                }
                Selector::ClassElement(c, e) => self.doc_class_elements.push((c.clone(), e.clone(), r.decls.clone(), f.clone())),
                _ => {}
            }
        }
        let mut theme_entries = vec![];
        let mut dyn_theme_vars: Vec<(String, String, String)> = vec![];
        for (k, v) in &self.theme_vars {
            let resolved = css::resolve_vars(v, &self.theme_vars).unwrap_or_else(|_| v.clone());
            let name = k.trim_start_matches("--");
            if let Some(inner) = css::dyn_expr_inner(&resolved) {
                dyn_theme_vars.push((k.clone(), name.to_string(), inner.to_string()));
            } else {
                theme_entries.push(format!("{}: {}", quote(name), quote(&theme_value(&resolved))));
            }
        }
        self.w(&format!(
            "#let __pp_theme = ({})\n#let __pp_var(name, default) = __pp_theme.at(name, default: default)\n#let __pp_color(name, default) = __pp_color_val(__pp_theme.at(name, default: default))\n",
            if theme_entries.is_empty() { ":".to_string() } else { theme_entries.join(", ") }
        ));

        // Daten vor Komponenten binden, damit dynamische `:root`-Tokens (`--accent: {accent_color}`)
        // in Komponenten verfügbar sind und nicht an unbekannten Variablen scheitern.
        self.mark(&entry, 1);
        self.data_bindings(&entry, data);

        // Dynamische `:root`-Tokens nach den Datenbindungen in `__pp_theme` auswerten und
        // für Komponenten/CSS über `__pp_var(…)` auflösen (vermeidet Namenskollisionen mit
        // gleichnamigen Komponenten-Props).
        if !dyn_theme_vars.is_empty() {
            let mut dyn_entries = vec![];
            for (k, name, inner) in dyn_theme_vars {
                let expr = self.expr(&entry, 1, &inner);
                dyn_entries.push(format!(
                    "{}: {{ let __v = ({expr}); if std.type(__v) == std.color {{ __v.to-hex() }} else {{ __v }} }}",
                    quote(&name)
                ));
                // Kein `var(` im Funktionsnamen – `css::resolve_vars` sucht nach `var(`.
                self.theme_vars.insert(k, format!("{{__pp_tok({})}}", quote(&name)));
            }
            self.w(&format!(
                "#let __pp_theme = __pp_theme + ({})\n#let __pp_tok(name) = __pp_theme.at(name, default: none)\n",
                dyn_entries.join(", ")
            ));
        }

        // Komponenten
        for comp in &unit.components {
            self.component_def(comp);
        }

        // Globale Einstellungen
        self.mark(&entry, 1);
        let lang = entry.front.lang.clone().unwrap_or_else(|| "en".into());
        self.w(&format!("#set std.text(lang: {})\n", quote(&lang)));
        let mut doc_args = vec![];
        if let Some(t) = &entry.front.title {
            doc_args.push(format!("title: {}", quote(t)));
        }
        if let Some(a) = &entry.front.author {
            doc_args.push(format!("author: {}", quote(a)));
        }
        // Beschreibung, Schlüsselwörter und Datum landen als PDF-Metadaten im Dokument.
        if let Some(d) = &entry.front.description {
            doc_args.push(format!("description: {}", quote(d)));
        }
        if !entry.front.keywords.is_empty() {
            let list: Vec<String> = entry.front.keywords.iter().map(|k| quote(k)).collect();
            doc_args.push(format!("keywords: ({},)", list.join(", ")));
        }
        if let Some(d) = &entry.front.date {
            match crate::value::parse_date(d) {
                Some((y, m, day)) => doc_args.push(format!("date: std.datetime(year: {y}, month: {m}, day: {day})")),
                None => self.errors.push(
                    Diagnostic::error(format!("`date: {d}` is not a valid date (expected YYYY-MM-DD)"))
                        .in_file(&entry.path)
                        .hint("Beispiel: `date: 2026-01-02`"),
                ),
            }
        }
        if !doc_args.is_empty() {
            self.w(&format!("#set std.document({})\n", doc_args.join(", ")));
        }
        if let Some(n) = &entry.front.numbering {
            self.w(&format!("#set std.heading(numbering: {})\n", quote(n)));
        }
        if let Some(f) = &entry.front.page_numbering {
            // Seitenzahlen laufen über den Prelude-State: `#set std.page(numbering: …)`
            // hier im Dokument erreicht nicht zuverlässig jede Seite.
            self.w(&format!("#__pp_page_fmt.update({})\n", quote(f)));
        }

        // Globale Styles
        let page_info = self.page_rules(&global_rules);
        let mut scoped_rules = vec![];
        for (r, path) in &global_rules {
            let file = self.file_for(path).unwrap_or_else(|| std::rc::Rc::new(pseudo_file(path)));
            self.element_rule(&file, r, None);
            scoped_rules.push((file, r.clone()));
        }
        self.emit_table_rules(&scoped_rules, None, true);

        // Inhalt; der Platzhalter für die automatische Bibliografie steht schon
        // an der richtigen Stelle im Baum (siehe `bib_platzhalter`).
        let mut blocks = entry.body.blocks.clone();
        self.bib_platzhalter(&mut blocks);
        let ctx = Ctx {
            file: &entry,
            comp: None,
            pre_line: false,
            in_flex: false,
            in_conditional: false,
        };
        self.page_scope_open(page_info);
        self.blocks_scoped(&ctx, &blocks);

        if self.used_bibliography && unit.bibs.is_empty() {
            self.errors.push(
                Diagnostic::error("<Bibliography/> used without a bibliography file")
                    .in_file(&entry.path)
                    .hint("add `use: references.bib` to frontmatter (BibTeX or Hayagriva YAML)"),
            );
        }
        let mut bib = String::new();
        if self.used_cite && !self.used_bibliography {
            if unit.bibs.is_empty() {
                self.errors.push(
                    Diagnostic::error("citations used without a bibliography file")
                        .in_file(&entry.path)
                        .hint("add `use: references.bib` to frontmatter (BibTeX or Hayagriva YAML)"),
                );
            } else {
                bib = "\n#std.bibliography(__pp_bib, style: __pp_cite_style)\n".to_string();
            }
        }
        self.page_scope_close();
        self.bib_einsetzen(bib);
    }

    /// Bibliografie an den gemerkten Stellen einsetzen: die erste bekommt den
    /// Aufruf, weitere (mehrere Layout-Varianten) bleiben leer. Wurde der Platzhalter
    /// nie gerendert (`display: none`, toter Zweig), hängt der Aufruf am Ende.
    fn bib_einsetzen(&mut self, bib: String) {
        let mut stellen: Vec<usize> = self.marks.iter().filter(|m| m.1 == BIB_MARKE).map(|m| m.0).collect();
        self.marks.retain(|m| m.1 != BIB_MARKE);
        stellen.sort_unstable();
        let erste = stellen.first().copied();
        let mut ersatz = bib;
        for pos in stellen.into_iter().rev() {
            let text = if Some(pos) == erste { std::mem::take(&mut ersatz) } else { String::new() };
            self.out.insert_str(pos, &text);
            // Marks hinter der Einfügestelle verschieben sich mit.
            let delta = text.len() as isize;
            for m in self.marks.iter_mut().filter(|m| m.0 >= pos) {
                m.0 = (m.0 as isize + delta) as usize;
            }
        }
        if !ersatz.is_empty() {
            self.w(&ersatz);
        }
    }
    /// Platzhalter für die automatische Bibliografie ans Ende des Dokumentinhalts
    /// hängen – und zwar innerhalb der letzten umschließenden Komponente
    /// (`<A4>`, `<Report>`, `<Thesis>` …). Sonst gilt deren `@page` (Format,
    /// Kopf-/Fußzeile) für die Bibliografie nicht mehr und sie landet auf einer
    /// US-Letter-Seite ohne Kopf und Fuß.
    pub(super) fn bib_platzhalter(&self, blocks: &mut Vec<Block>) {
        if let Some(Block::Item(item)) = blocks.last_mut()
            && let Item::Element(el) = item.as_mut()
            && self.umschliessende_komponente(el)
        {
            self.bib_platzhalter(&mut el.children);
            return;
        }
        blocks.push(Block::Item(Box::new(Item::BibPlatzhalter)));
    }
    /// Rendert die Komponente ihren Inhalt an genau dieser Stelle (`<slot/>` oder
    /// `#__body` auf oberster Ebene)? Nur dann darf die Bibliografie hinein.
    pub(super) fn umschliessende_komponente(&self, el: &Element) -> bool {
        let key = norm_key(&el.name);
        if BUILTIN_ELEMENTS.iter().any(|b| norm_key(b) == key) {
            return false;
        }
        let Some(comp) = self.comps.get(&key) else { return false };
        comp.file.body.blocks.iter().any(|b| match b {
            Block::Item(item) => match item.as_ref() {
                Item::Element(e) => norm_key(&e.name) == "slot",
                Item::Raw { code, .. } => code.contains("__body"),
                _ => false,
            },
            _ => false,
        })
    }
    // ── Seiten-Scopes (Header, Footer, Background, Foreground, @page-Hoists) ──
    /// Neuen `PageScope` für ein Dokument oder eine Komponente öffnen.
    pub(super) fn page_scope_open(&mut self, info: PageRulesInfo) {
        self.page_scopes.push(PageScope {
            insert_at: (self.out.len(), self.marks.len()),
            saw_content: false,
            skip_first_header: info.skip_first_header,
            skip_first_footer: info.skip_first_footer,
            page_bg_image: info.bg_image,
            raw_hoists: vec![],
            headers: vec![],
            footers: vec![],
            backgrounds: vec![],
            foregrounds: vec![],
        });
    }
    /// `PageScope` schließen, alle Kanäle (`header`, `footer`, `background`, `foreground`)
    /// pro Seitentyp zusammenführen und am gemerkten Einfügepunkt einsetzen.
    pub(super) fn page_scope_close(&mut self) {
        let Some(scope) = self.page_scopes.pop() else { return };
        let mut code = String::new();
        let mut marks = vec![];
        for h in scope.raw_hoists {
            push_captured(&mut code, &mut marks, &h.code, &h.marks);
        }
        emit_page_slot_channel(&mut code, &mut marks, "header", &scope.headers, scope.skip_first_header);
        emit_page_slot_channel(&mut code, &mut marks, "footer", &scope.footers, scope.skip_first_footer);
        emit_page_layer_channel(&mut code, &mut marks, "background", &scope.backgrounds, scope.page_bg_image.as_deref());
        emit_page_layer_channel(&mut code, &mut marks, "foreground", &scope.foregrounds, None);
        if code.is_empty() {
            return;
        }
        let (at, marks_ab) = scope.insert_at;
        let tail = self.out.split_off(at);
        let mut tail_marks = self.marks.split_off(marks_ab);
        for m in &mut tail_marks {
            m.0 -= at;
        }
        self.out.push_str(&code);
        for (off, file, line) in marks {
            self.marks.push((at + off, file, line));
        }
        let base = self.out.len();
        for (off, file, line) in tail_marks {
            self.marks.push((base + off, file, line));
        }
        self.out.push_str(&tail);
    }
    pub(super) fn data_bindings(&mut self, entry: &PprFile, data: Option<&Json>) {
        let mut problems = vec![];
        let obj = match data {
            Some(Json::Object(o)) => Some(o),
            Some(Json::Null) | None => None,
            Some(other) => {
                self.errors.push(Diagnostic::error(format!("data must be a JSON object, found {}", other.type_name())));
                return;
            }
        };
        let props = &entry.front.props;
        if props.is_empty() {
            if let Some(o) = obj {
                for (k, v) in o.iter() {
                    if typst_ident_ok(k) {
                        self.mark(entry, 1);
                        self.w(&format!("#let {k} = {}\n", front::json_to_typst(v)));
                    } else {
                        // Kein gültiger Bezeichner (`in`, `first-name`, …): stilles Weglassen
                        // sähe wie ein Tippfehler im Code aus – die Daten bleiben über `data` erreichbar.
                        self.warnings.push(
                            Diagnostic::warning(format!("data field `{k}` is not a valid Typst identifier and will not be bound as a variable"))
                                .in_file(&entry.path)
                                .hint(format!("use `data.at({})` or rename the field (letters, digits, and `_` only)", quote(k))),
                        );
                    }
                }
            }
        } else {
            for p in props {
                self.mark(entry, p.line);
                // Schlüssel wie Attributnamen vergleichen: `first_name`, `first-name` und
                // `firstName` treffen dieselbe Prop (`norm_key`).
                let value = obj.and_then(|o| o.iter().find(|(k, _)| norm_key(k) == norm_key(&p.name)).map(|(_, v)| v));
                let code = match value {
                    // `null` erfüllt ein Pflichtfeld nicht – stilles `none` würde den Fehler verdecken.
                    Some(Json::Null) if p.required => {
                        problems.push(format!("`{}`: null is not valid (expected {})", p.name, p.ty.name()));
                        "none".into()
                    }
                    Some(v) => front::value_to_typst(v, &p.ty, &p.name, &mut problems),
                    None => match &p.default {
                        Some(_) => self.prop_default(entry, p.line, p),
                        None if p.required => {
                            let msg = if data.is_none() {
                                format!("missing required prop `{}` – no data provided", p.name)
                            } else {
                                format!("missing required prop `{}` in data (expected {})", p.name, p.ty.name())
                            };
                            self.errors.push(
                                Diagnostic::error(msg)
                                    .at(&entry.path, p.line)
                                    .hint("pass data via `--data data.json`, set `data: sample.json` in frontmatter, or provide a default: `name: type = value`"),
                            );
                            "none".into()
                        }
                        None => "none".into(),
                    },
                };
                self.w(&format!("#let {} = {code}\n", p.name));
            }
            if let Some(o) = obj {
                for (k, _) in o.iter() {
                    if !props.iter().any(|p| norm_key(&p.name) == norm_key(k)) {
                        let hint = suggest(k, props.iter().map(|p| p.name.as_str()));
                        let mut d = Diagnostic::warning(format!("data field `{k}` is not declared in props and will be ignored")).in_file(&entry.path);
                        if let Some(h) = hint {
                            d = d.hint(format!("did you mean `{h}`?"));
                        }
                        self.warnings.push(d);
                    }
                }
            }
        }
        for p in problems {
            self.errors.push(Diagnostic::error(format!("Daten: {p}")).in_file(&entry.path));
        }
        let all = obj.map_or("(:)".to_string(), |o| front::json_to_typst(&Json::Object(o.clone())));
        self.w(&format!("#let data = {all}\n"));
    }
    pub(super) fn page_rules(&mut self, rules: &[(Rule, String)]) -> PageRulesInfo {
        let mut page_args: Vec<(String, String)> = vec![];
        let mut margin: Option<[String; 4]> = None;
        let mut left: Option<[String; 4]> = None;
        let mut right: Option<[String; 4]> = None;
        let mut bg: Option<(String, String)> = None;
        let mut skip_first_header = false;
        let mut skip_first_footer = false;
        for (r, path) in rules {
            let Selector::Page(pseudo) = &r.selector else { continue };
            let file = self.file_for(path).unwrap_or_else(|| std::rc::Rc::new(pseudo_file(path)));
            // `#set std.page` wird erst nach der Schleife geschrieben: die Marke
            // zeigt deshalb auf die zuletzt ausgewertete Regel.
            self.mark(&file, r.line);
            let files = self.files;
            let dir = file.dir.clone();
            let resolve = |u: &str| -> Result<String, String> {
                let p = join(&dir, u);
                match crate::compiler::find_path(files.keys(), &p) {
                    Some(real) => Ok(quote(&format!("/{real}"))),
                    None => Err(format!("file `{p}` not found")),
                }
            };
            let vars = self.vars_for(&file);
            match css::compute_page(&r.decls, path, &vars, &resolve) {
                Ok(s) => match pseudo.as_deref() {
                    None => {
                        page_args.extend(s.page);
                        if s.page_margin.is_some() {
                            margin = s.page_margin;
                        }
                        if s.page_clear_background_image {
                            bg = None;
                        }
                        if s.page_background_image.is_some() {
                            bg = s.page_background_image;
                        }
                        if s.page_hide_header {
                            page_args.push(("header".into(), "none".into()));
                        }
                        if s.page_hide_footer {
                            page_args.push(("footer".into(), "none".into()));
                        }
                    }
                    Some("left") => left = s.page_margin,
                    Some("right") => right = s.page_margin,
                    Some("first") => {
                        if s.page_hide_header {
                            skip_first_header = true;
                        }
                        if s.page_hide_footer {
                            skip_first_footer = true;
                        }
                        // Ränder und Hintergrund nur für die erste Seite kennt Typst
                        // nicht – das darf nicht still verschwinden.
                        if s.page_margin.is_some() {
                            self.warnings.push(
                                Diagnostic::warning("`@page :first { margin: ... }` is not supported – Typst does not support per-page margins for the first page")
                                    .at(&file.path, r.line),
                            );
                        }
                        if !s.page.is_empty() || s.page_background_image.is_some() || s.page_clear_background_image {
                            self.warnings.push(
                                Diagnostic::warning("`@page :first { background: ... }`/`size` is not supported – Typst uses one page background and size for all pages")
                                    .at(&file.path, r.line),
                            );
                        }
                    }
                    Some(other) => self.err(&file, r.line, format!("`@page :{other}` is not supported yet")),
                },
                Err(mut e) => self.errors.append(&mut e),
            }
        }
        // Partielle `@page :left`/`:right`-Ränder erben die Seiten der Basis-`@page`-Regel
        // (CSS-Kaskade): `@page :left { margin-left: 30mm }` behält die übrigen Ränder.
        let inherit = |side: Option<[String; 4]>| -> Option<[String; 4]> {
            side.map(|s| std::array::from_fn(|i| if s[i] == "auto" { margin.as_ref().map_or("auto".into(), |m| m[i].clone()) } else { s[i].clone() }))
        };
        let left = inherit(left);
        let right = inherit(right);

        if let Some(m) = &margin {
            let dict = page_margin_dict(m, ["top", "right", "bottom", "left"]);
            if dict != "()" {
                page_args.push(("margin".into(), dict));
            }
        }
        if let Some([t, r, b, l]) = right.or(left.clone().map(|[t, r, b, l]| [t, l, b, r])) {
            // `inside` ist der Bundrand: bei `binding: left` liegt der linke Rand einer
            // linken Seite außen (CSS: `@page :left { margin-left }`).
            let dict = page_margin_dict(&[t, b, l, r], ["top", "bottom", "inside", "outside"]);
            page_args.push(("binding".into(), align_kw("left")));
            if dict != "()" {
                page_args.push(("margin".into(), dict));
            }
        }
        let mut bg_image = None;
        if let Some((src, fit)) = bg {
            let fit = if fit == "contain" { "contain" } else { "cover" };
            let img = format!("std.image({src}, width: 100%, height: 100%, fit: {})", quote(fit));
            page_args.push(("background".into(), img.clone()));
            bg_image = Some(img);
        }
        if !page_args.is_empty() {
            self.w(&format!("#set std.page({})\n", args(&page_args)));
        }
        PageRulesInfo { skip_first_header, skip_first_footer, bg_image }
    }
}

/// Führt alle `<Header>`- oder `<Footer>`-Einträge eines Scopes zu einem einzigen
/// `#set std.page(<key>: context { ... });` mit `page_num` & `page_count` zusammen.
/// Spezifität (CSS-Kaskade): `first` > `even`/`odd` > `rest`/`skip-first={expr}` > `all`.
fn emit_page_slot_channel(
    buf: &mut String,
    marks: &mut Vec<(usize, String, usize)>,
    key: &str,
    entries: &[PageSlotEntry],
    skip_first_css: bool,
) {
    if entries.is_empty() {
        return;
    }
    let mut first: Option<&PageSlotEntry> = None;
    let mut even: Option<&PageSlotEntry> = None;
    let mut odd: Option<&PageSlotEntry> = None;
    let mut rest: Option<&PageSlotEntry> = None;
    let mut dyn_skip: Option<(&str, &PageSlotEntry)> = None;
    let mut all: Option<(bool, &PageSlotEntry)> = None;
    for e in entries {
        match &e.target {
            PageTarget::First => first = Some(e),
            PageTarget::Even => even = Some(e),
            PageTarget::Odd => odd = Some(e),
            PageTarget::Rest => rest = Some(e),
            PageTarget::SkipFirstDyn(expr) => dyn_skip = Some((expr.as_str(), e)),
            PageTarget::All { explicit } => all = Some((*explicit, e)),
        }
    }
    let suppress_first = first.is_none()
        && skip_first_css
        && !matches!(all, Some((true, _)))
        && (all.is_some() || odd.is_some());

    push_captured(
        buf,
        marks,
        &format!(
            "#set std.page({key}: context {{\n  let page_num = std.counter(std.page).get().first()\n  let page_count = std.counter(std.page).final().first()\n  "
        ),
        &[],
    );

    let mut started = false;
    let mut open_branch = |buf: &mut String, marks: &mut Vec<(usize, String, usize)>, cond: &str| {
        let head = if started { format!(" else if {cond} ") } else { format!("if {cond} ") };
        started = true;
        push_captured(buf, marks, &head, &[]);
    };

    if let Some(f) = first {
        open_branch(buf, marks, "page_num == 1");
        push_captured(buf, marks, &f.code, &f.marks);
    } else if suppress_first {
        open_branch(buf, marks, "page_num == 1");
        push_captured(buf, marks, "{ none }", &[]);
    }

    if let Some(e) = even {
        open_branch(buf, marks, "std.calc.rem(page_num, 2) == 0");
        push_captured(buf, marks, &e.code, &e.marks);
    }
    if let Some(o) = odd {
        open_branch(buf, marks, "std.calc.rem(page_num, 2) == 1");
        push_captured(buf, marks, &o.code, &o.marks);
    }
    if let Some((expr, d)) = dyn_skip {
        open_branch(buf, marks, &format!("not __pp_truthy({expr}) or page_num > 1"));
        push_captured(buf, marks, &d.code, &d.marks);
    }
    if let Some(r) = rest {
        open_branch(buf, marks, "page_num > 1");
        push_captured(buf, marks, &r.code, &r.marks);
    }
    if let Some((_, a)) = all {
        if started {
            push_captured(buf, marks, " else ", &[]);
        }
        push_captured(buf, marks, &a.code, &a.marks);
    }
    push_captured(buf, marks, "\n});\n", &[]);
}

/// Führt alle `<Background>`- oder `<Foreground>`-Layer eines Scopes stapelnd zusammen.
/// Jeder Layer sitzt in einer 100%-×-100%-Seitenbox ab oberer linker Papierkante `(0, 0)`.
fn emit_page_layer_channel(
    buf: &mut String,
    marks: &mut Vec<(usize, String, usize)>,
    key: &str,
    entries: &[PageSlotEntry],
    page_bg_image: Option<&str>,
) {
    if entries.is_empty() {
        return;
    }
    push_captured(
        buf,
        marks,
        &format!(
            "#set std.page({key}: context {{\n  let page_num = std.counter(std.page).get().first()\n  let page_count = std.counter(std.page).final().first()\n"
        ),
        &[],
    );
    if let Some(img) = page_bg_image {
        push_captured(buf, marks, &format!("  std.place(std.top + std.left, {img})\n"), &[]);
    }
    for e in entries {
        let cond = match &e.target {
            PageTarget::All { .. } => None,
            PageTarget::First => Some("page_num == 1".to_string()),
            PageTarget::Rest => Some("page_num > 1".to_string()),
            PageTarget::Even => Some("std.calc.rem(page_num, 2) == 0".to_string()),
            PageTarget::Odd => Some("std.calc.rem(page_num, 2) == 1".to_string()),
            PageTarget::SkipFirstDyn(expr) => Some(format!("not __pp_truthy({expr}) or page_num > 1")),
        };
        if let Some(c) = &cond {
            push_captured(buf, marks, &format!("  if {c} {{\n"), &[]);
        }
        push_captured(
            buf,
            marks,
            "  std.place(std.top + std.left, std.block(width: 100%, height: 100%, spacing: 0pt, [#set std.align(std.top + std.left); #",
            &[],
        );
        push_captured(buf, marks, &e.code, &e.marks);
        push_captured(buf, marks, "]))\n", &[]);
        if cond.is_some() {
            push_captured(buf, marks, "  }\n", &[]);
        }
    }
    push_captured(buf, marks, "});\n", &[]);
}

/// Seitenrand-Dict für Typst; ungesetzte Seiten (`auto`) fallen weg, damit
/// `@page { margin-top: 10mm }` keine `auto`-Werte nach Typst schickt.
pub(super) fn page_margin_dict(sides: &[String; 4], names: [&str; 4]) -> String {
    let parts: Vec<String> = sides
        .iter()
        .zip(names)
        .filter(|(v, _)| v.as_str() != "auto")
        .map(|(v, n)| format!("{n}: {v}"))
        .collect();
    format!("({})", parts.join(", "))
}

/// Theme-Wert für `__pp_theme`: Farben werden zu Hex (`std.rgb(…)` in
/// `__pp_color` versteht nur Hex), alles andere bleibt unverändert.
pub(super) fn theme_value(v: &str) -> String {
    css::color_hex(v).unwrap_or_else(|| v.to_string())
}

/// Typst-Name für einen Zitierstil. Groß-/Kleinschreibung ist egal (`APA` = `apa`),
/// unbekannte Namen reicht Typst selbst durch und prüft sie dort.
pub(super) fn cite_style(name: &str) -> String {
    let key = name.trim().to_lowercase();
    match key.as_str() {
        "apa" => "apa",
        "ieee" => "ieee",
        "iso-690" | "iso690" | "din-1505" | "din" => "iso-690-author-date",
        "iso-690-numeric" => "iso-690-numeric",
        "harvard" => "harvard-cite-them-right",
        "chicago" => "chicago-author-date",
        "chicago-notes" => "chicago-notes",
        "mla" => "mla",
        other => other,
    }
    .to_string()
}
