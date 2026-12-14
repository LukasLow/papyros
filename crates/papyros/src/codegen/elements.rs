//! Elemente: Ausgabe als Typst-Markup, unbekannte Elemente, Slots, Includes, Fußnoten und Kopf-/Fußzeilen.

use super::*;

impl<'a> Gen<'a> {
    /// Element als Markup (`#…;`) ausgeben.
    pub(super) fn element_markup(&mut self, ctx: &Ctx, el: &Element) {
        self.element_markup_styled(ctx, el, None)
    }
    /// Stil eines Elements: schon ausgewertet (aus einer Grid/Flex-Zelle) oder jetzt.
    pub(super) fn style_of(&mut self, ctx: &Ctx, el: &Element, pre: Option<&Styled>) -> Option<Styled> {
        match pre {
            Some(s) => Some(s.clone()),
            None => self.element_style(ctx, el),
        }
    }
    pub(super) fn element_markup_styled(&mut self, ctx: &Ctx, el: &Element, pre: Option<&Styled>) {
        let lower = el.name.to_ascii_lowercase();
        match lower.as_str() {
            "comp" => {
                // `class={ausdruck}`: die Klassen stehen erst zur Laufzeit fest.
                let dyn_class = self.dyn_class_attr(ctx, el);
                let styled = match &dyn_class {
                    // Bei dynamischen Klassen ist nur das `style`-Attribut statisch bekannt.
                    Some(_) => match self.inline_style(ctx, el) {
                        Some(s) => s,
                        None => return,
                    },
                    None => match self.style_of(ctx, el, pre) {
                        Some(s) => s,
                        None => return,
                    },
                };
                if dyn_class.is_none() && styled.display == Display::None {
                    return;
                }
                self.w("#");
                self.boxed(ctx, el, &styled, dyn_class.as_ref(), &|g: &mut Gen, ctx: &Ctx, inner_block: bool| {
                    g.children(ctx, &el.children, inner_block)
                });
                self.w(";");
            }
            "slot" => self.slot(ctx, el),
            "br" => self.w("#std.linebreak();"),
            "hr" => self.hr(ctx, el, pre),
            "img" => self.img_element(ctx, el, pre),
            "attach" => self.attach_element(ctx, el),
            "include" => self.include(ctx, el),
            "header" | "footer" | "background" | "foreground" => self.page_slot(ctx, el, pre, &lower),
            "table" => self.html_table(ctx, el, pre),
            "thead" | "tbody" | "tfoot" | "tr" | "th" | "td" => {
                self.err(ctx.file, el.line, format!("<{}> is only allowed inside <table>", el.name));
            }
            _ => {
                let key = norm_key(&el.name);
                let Some(comp) = self.comps.get(&key).copied() else {
                    self.unknown_element(ctx, el);
                    return;
                };
                // `class={ausdruck}` gilt auch für eigene Komponenten (Klassen zur Laufzeit).
                let dyn_class = self.dyn_class_attr(ctx, el);
                let styled = if dyn_class.is_some() {
                    // Bei dynamischen Klassen ist nur das `style`-Attribut statisch bekannt.
                    match self.inline_style(ctx, el) {
                        Some(s) => Some(s),
                        None => return,
                    }
                } else if pre.is_some() {
                    pre.map(|s| s.clone())
                } else if el.attr("class").is_some() || el.attr("style").is_some() {
                    match self.element_style(ctx, el) {
                        Some(s) => Some(s),
                        None => return,
                    }
                } else {
                    None
                };
                match styled {
                    // `display: none` gilt genauso für eigene Komponenten wie für <comp>.
                    Some(s) if s.display == Display::None && dyn_class.is_none() => {}
                    Some(styled) => {
                        self.w("#");
                        self.boxed(ctx, el, &styled, dyn_class.as_ref(), &|g: &mut Gen, ctx: &Ctx, _| {
                            g.w("#");
                            g.component_call(ctx, el, comp);
                            g.w(";");
                        });
                        self.w(";");
                    }
                    None => {
                        self.w("#");
                        self.component_call(ctx, el, comp);
                        self.w(";");
                    }
                }
            }
        }
    }
    pub(super) fn unknown_element(&mut self, ctx: &Ctx, el: &Element) {
        let mut names: Vec<&str> = self.comps.values().map(|c| c.name.as_str()).collect();
        names.extend(BUILTIN_ELEMENTS);
        let mut d = Diagnostic::error(format!("unknown component <{}>", el.name)).at(&ctx.file.path, el.line);
        if let Some(s) = suggest(&el.name, names.iter().copied()) {
            d = d.hint(format!("did you mean <{s}>?"));
        }
        let wanted = norm_key(&el.name);
        let file_match = self.files.keys().find(|k| {
            k.to_lowercase().ends_with(".ppr") && norm_key(&crate::compiler::component_name(k)) == wanted
        });
        if let Some(f) = file_match {
            d = d.hint(format!("file `{f}` exists – import it in frontmatter: `use: {f}`"));
        } else if let Some((std_path, _)) = crate::stdlib::FILES
            .iter()
            .find(|(p, _)| norm_key(&crate::compiler::component_name(p)) == wanted)
        {
            let short = std_path.strip_suffix(".ppr").unwrap_or(std_path);
            d = d.hint(format!("<{}> is in the standard library – import it in frontmatter: `use: {short}`", el.name));
        }
        self.errors.push(d);
    }
    pub(super) fn slot(&mut self, ctx: &Ctx, el: &Element) {
        if ctx.comp.is_none() {
            self.err(ctx.file, el.line, "<slot/> is only allowed inside components");
            return;
        }
        let inner = *ctx;
        match el.attr("name") {
            Some(a) => match &a.value {
                AttrValue::Str(name) => {
                    self.w(&format!("#if {q} in __slots {{ __slots.at({q}) }} else [", q = quote(&norm_key(name))));
                    self.children(&inner, &el.children, el.block);
                    self.w("];");
                }
                AttrValue::Expr(e) => {
                    let code = self.expr(ctx.file, a.line, e);
                    self.w(&format!("#{{ let __s = __pp_slot(__slots, ({code})); if __s != none {{ __s }} else ["));
                    self.children(&inner, &el.children, el.block);
                    self.w("] };");
                }
                AttrValue::Flag => self.err(ctx.file, a.line, "<slot name=...> requires a slot name"),
            },
            None => {
                self.w("#if __body != none { __body } else [");
                self.children(&inner, &el.children, el.block);
                self.w("];");
            }
        }
    }
    pub(super) fn include(&mut self, ctx: &Ctx, el: &Element) {
        let Some(src) = el.attr_str("src") else {
            self.err(ctx.file, el.line, "<Include> requires src=\"...\"");
            return;
        };
        let full = join(&ctx.file.dir, src);
        let full_lower = full.to_lowercase();
        let mut paths: Vec<String> = match akku::fs::GlobMatcher::new(&full_lower) {
            Ok(m) => self.unit.includes.keys().filter(|k| m.is_match(&k.to_lowercase())).cloned().collect(),
            Err(_) => vec![full],
        };
        paths.sort();
        for p in paths {
            let Some(file) = self.unit.includes.get(&p).cloned() else { continue };
            // Zyklusschutz: a.ppr → b.ppr → a.ppr würde sonst endlos einbinden.
            if let Some(start) = self.inc_stack.iter().position(|s| *s == p) {
                let mut kette: Vec<&str> = self.inc_stack[start..].iter().map(String::as_str).collect();
                kette.push(&p);
                self.errors.push(
                    Diagnostic::error(format!("circular `<Include>`: {}", kette.join(" -> ")))
                        .at(&ctx.file.path, el.line)
                        .hint("included files must not include each other recursively"),
                );
                continue;
            }
            self.w("#[\n");
            // Kopf der Include-Datei gilt für den eingebundenen Abschnitt: `lang:` für
            // Silbentrennung und Filter, `numbering:` für die Überschriften darin.
            if let Some(l) = &file.front.lang {
                self.w(&format!("#set std.text(lang: {});\n", quote(l)));
            }
            if let Some(n) = &file.front.numbering {
                self.w(&format!("#set std.heading(numbering: {});\n", quote(n)));
            }
            let mut scoped_rules = vec![];
            for r in &file.rules {
                if !matches!(r.selector, Selector::Page(_)) {
                    self.element_rule(&file, r, None);
                    scoped_rules.push((file.clone(), r.clone()));
                }
            }
            self.emit_table_rules(&scoped_rules, None, true);
            // `@page` aus einer Include-Datei: Set-Regeln erreichen von einem `#[…]`-
            // Block aus keine Seite – deshalb auf die umgebende Ebene heben (wie
            // Kopf-/Fußzeilen). Sie gelten dann für das ganze Dokument.
            let page_rules: Vec<(Rule, String)> = file
                .rules
                .iter()
                .filter(|r| matches!(r.selector, Selector::Page(_)))
                .map(|r| (r.clone(), file.path.clone()))
                .collect();
            if !page_rules.is_empty() {
                let mut info = PageRulesInfo { skip_first_header: false, skip_first_footer: false, bg_image: None };
                let (code, marks) = self.capture(|g| {
                    info = g.page_rules(&page_rules);
                });
                if let Some(scope) = self.page_scopes.last_mut() {
                    if info.skip_first_header {
                        scope.skip_first_header = true;
                    }
                    if info.skip_first_footer {
                        scope.skip_first_footer = true;
                    }
                    if info.bg_image.is_some() {
                        scope.page_bg_image = info.bg_image;
                    }
                    if !code.is_empty() {
                        scope.raw_hoists.push(Hoisted { code, marks });
                    }
                } else if !code.is_empty() {
                    let base = self.out.len();
                    self.out.push_str(&code);
                    for (off, pfad, line) in marks {
                        self.marks.push((base + off, pfad, line));
                    }
                }
            }
            // `#[…]` kapselt Seiten-Einstellungen: Kopf-/Fußzeilen darin werden gehoistet.
            let ictx = Ctx { file: &file, comp: None, pre_line: false, in_flex: false, ..*ctx };
            self.inc_stack.push(p.clone());
            self.blocks(&ictx, &file.body.blocks);
            self.inc_stack.pop();
            self.w("]\n\n");
        }
    }
    /// Fußnotentext zu `[^id]`: erst in der aktuellen Datei, dann in der
    /// Einstiegsdatei, den Includes und Komponenten – Fußnoten gelten projektweit,
    /// damit eine Fußnote auch über eine `<Include>`-Grenze hinweg funktioniert.
    pub(super) fn footnote_body(&self, ctx: &Ctx, id: &str) -> Option<(std::rc::Rc<PprFile>, Vec<Inline>)> {
        let mut kandidaten: Vec<std::rc::Rc<PprFile>> = vec![];
        if let Some(f) = self.file_for(&ctx.file.path) {
            kandidaten.push(f);
        }
        kandidaten.push(self.unit.entry.clone());
        let mut include_pfade: Vec<String> = self.unit.includes.keys().cloned().collect();
        include_pfade.sort();
        for p in include_pfade {
            if let Some(f) = self.unit.includes.get(&p) {
                kandidaten.push(f.clone());
            }
        }
        for c in &self.unit.components {
            kandidaten.push(c.file.clone());
        }
        kandidaten.iter().find_map(|f| f.body.footnotes.get(id).map(|body| (f.clone(), body.clone())))
    }
    /// `<hr>`: ungestylt als `std.line(length: 100%)`, mit `class`/`style` als
    /// horizontale oder vertikale Linie inkl. optionaler `position: absolute|fixed`.
    fn hr(&mut self, ctx: &Ctx, el: &Element, pre: Option<&Styled>) {
        if pre.is_none() && el.attr("class").is_none() && el.attr("style").is_none() {
            self.w("#std.line(length: 100%);");
            return;
        }
        let Some(styled) = self.style_of(ctx, el, pre) else { return };
        if styled.display == Display::None {
            return;
        }
        let is_zero = |s: &str| matches!(s.trim(), "0pt" | "0mm" | "0cm" | "0in" | "0em" | "0%" | "0");
        let vertical = styled.height.is_some() && styled.width.as_deref().map_or(true, is_zero);
        let len = if vertical {
            styled.height.clone().unwrap_or_else(|| "100%".into())
        } else {
            styled.width.clone().unwrap_or_else(|| "100%".into())
        };
        let stroke = styled.line_stroke.clone().or_else(|| {
            styled.text.iter().rev().find(|(k, _)| k == "fill").map(|(_, c)| format!("0.5pt + {c}"))
        });
        let mut line_args = vec![format!("length: {len}")];
        if vertical {
            line_args.push("angle: 90deg".into());
        }
        if let Some(st) = stroke {
            line_args.push(format!("stroke: {st}"));
        }
        self.w("#{
");
        self.w(&format!("let c = std.line({})
", line_args.join(", ")));
        if let Some(pos) = &styled.position {
            self.place(ctx, el, pos);
        } else if let Some([t, _, b, _]) = &styled.margin {
            let mut m = vec![];
            if styled.margin_set[0] {
                m.push(format!("above: {t}"));
            }
            if styled.margin_set[2] {
                m.push(format!("below: {b}"));
            }
            if !m.is_empty() {
                self.w(&format!("c = std.block({}, c)
", m.join(", ")));
            }
        }
        self.w("c
};");
    }

    /// Natives `<attach src="..." | src={expr} name="..." mime="..." relationship="source|data|alternative|supplement" description="..."/>`.
    /// Senkt auf Typsts `std.pdf.attach(...)` ab (PDF/A-3-Dateianhänge, ZUGFeRD/Factur-X, Beilagen).
    fn attach_element(&mut self, ctx: &Ctx, el: &Element) {
        let Some(src_attr) = el.attr("src") else {
            self.err(ctx.file, el.line, "<attach/> requires src=\"...\" or src={expr}");
            return;
        };
        let (src_code, is_dyn_src, static_src) = match &src_attr.value {
            AttrValue::Str(s) => {
                if !s.starts_with("/__pp_code/") {
                    self.resolve_path(ctx.file, src_attr.line, s);
                }
                (format!("__pp_resolve({}, {})", quote(&ctx.file.dir), quote(s)), false, Some(s.as_str()))
            }
            AttrValue::Expr(e) => {
                let code = self.expr(ctx.file, src_attr.line, e);
                (format!("__pp_resolve({}, ({code}))", quote(&ctx.file.dir)), true, None)
            }
            AttrValue::Flag => {
                self.err(ctx.file, src_attr.line, "<attach/> requires a `src` path");
                return;
            }
        };

        // Typst resolves the attachment path relative to the generated main file
        // (`/.papyros/main.typ`); a root-absolute path keeps the embedded file name
        // exactly as written (`factur-x.xml`, not `.papyros/factur-x.xml`).
        let name_code = match el.attr("name").map(|a| &a.value) {
            Some(AttrValue::Str(s)) => Some(quote(&format!("/{}", s.trim_start_matches('/')))),
            Some(AttrValue::Expr(e)) => {
                Some(format!("(\"/\" + __pp_str(({})).trim(\"/\", at: start))", self.expr(ctx.file, el.line, e)))
            }
            _ => None,
        };
        let desc_default = match el.attr("name").map(|a| &a.value) {
            Some(AttrValue::Str(s)) => Some(quote(s)),
            Some(AttrValue::Expr(e)) => Some(format!("__pp_str(({}))", self.expr(ctx.file, el.line, e))),
            _ => None,
        };

        let mut named_args = vec![];
        if let Some(a) = el.attr("mime").or_else(|| el.attr("mime-type")).or_else(|| el.attr("mime_type")) {
            let v = match &a.value {
                AttrValue::Str(s) => quote(s),
                AttrValue::Expr(e) => format!("__pp_str(({}))", self.expr(ctx.file, a.line, e)),
                AttrValue::Flag => quote(""),
            };
            named_args.push(format!("mime-type: {v}"));
        }
        if let Some(a) = el.attr("relationship") {
            match &a.value {
                AttrValue::Str(s) => {
                    let norm = s.trim().to_ascii_lowercase();
                    if matches!(norm.as_str(), "source" | "data" | "alternative" | "supplement") {
                        named_args.push(format!("relationship: {}", quote(&norm)));
                    } else if !norm.is_empty() && norm != "unspecified" {
                        self.err(
                            ctx.file,
                            a.line,
                            format!("<attach relationship>: unknown value `{s}` (allowed: source, data, alternative, supplement)"),
                        );
                    }
                }
                AttrValue::Expr(e) => {
                    named_args.push(format!("relationship: __pp_str(({}))", self.expr(ctx.file, a.line, e)));
                }
                AttrValue::Flag => {}
            }
        }
        if let Some(a) = el.attr("description") {
            let v = match &a.value {
                AttrValue::Str(s) => quote(s),
                AttrValue::Expr(e) => format!("__pp_str(({}))", self.expr(ctx.file, a.line, e)),
                AttrValue::Flag => quote(""),
            };
            named_args.push(format!("description: {v}"));
        } else if let Some(ref nc) = desc_default {
            named_args.push(format!("description: {nc}"));
        } else if let Some(s) = static_src {
            named_args.push(format!("description: {}", quote(s)));
        }

        let extra = if named_args.is_empty() { String::new() } else { format!(", {}", named_args.join(", ")) };
        let call = match (name_code, is_dyn_src) {
            (Some(nc), true) => format!(
                "{{ let __pp_att_src = {src_code}; if __pp_att_src != none {{ std.pdf.attach({nc}, std.read(__pp_att_src, encoding: none){extra}) }} }}"
            ),
            (Some(nc), false) => format!("std.pdf.attach({nc}, std.read({src_code}, encoding: none){extra})"),
            (None, true) => format!(
                "{{ let __pp_att_src = {src_code}; if __pp_att_src != none {{ std.pdf.attach(__pp_att_src{extra}) }} }}"
            ),
            (None, false) => format!("std.pdf.attach({src_code}{extra})"),
        };
        self.w(&format!("#{call};"));
    }

    /// Natives `<img src="..." | src={expr} width=... height=... fit="contain|cover|stretch"/>`.
    fn img_element(&mut self, ctx: &Ctx, el: &Element, pre: Option<&Styled>) {
        let Some(src_attr) = el.attr("src") else {
            self.err(ctx.file, el.line, "<img/> requires src=\"...\" or src={expr}");
            return;
        };
        let (src_code, is_dyn) = match &src_attr.value {
            AttrValue::Str(s) => (self.resolve_path(ctx.file, src_attr.line, s), false),
            AttrValue::Expr(e) => {
                let code = self.expr(ctx.file, src_attr.line, e);
                (format!("__pp_resolve({}, ({code}))", quote(&ctx.file.dir)), true)
            }
            AttrValue::Flag => {
                self.err(ctx.file, src_attr.line, "<img/> requires a `src` path");
                return;
            }
        };
        let mut img_args = vec![];
        for dim in ["width", "height"] {
            if let Some(a) = el.attr(dim) {
                match &a.value {
                    AttrValue::Str(s) => match css::length(s) {
                        Ok(l) => img_args.push(format!("{dim}: {l}")),
                        Err(e) => self.err(ctx.file, a.line, format!("<img {dim}>: {e}")),
                    },
                    AttrValue::Expr(e) => {
                        let code = self.expr(ctx.file, a.line, e);
                        img_args.push(format!("{dim}: __pp_len_val(({code}))"));
                    }
                    AttrValue::Flag => {}
                }
            }
        }
        if let Some(fit) = el.attr_str("fit") {
            let f = fit.trim();
            if matches!(f, "contain" | "cover" | "stretch") {
                img_args.push(format!("fit: {}", quote(f)));
            } else {
                self.err(ctx.file, el.line, format!("<img fit>: unknown fit `{f}` (allowed: contain, cover, stretch)"));
            }
        }
        if let Some(alt) = el.attr_str("alt") {
            img_args.push(format!("alt: {}", quote(alt)));
        }
        let extra = if img_args.is_empty() { String::new() } else { format!(", {}", img_args.join(", ")) };
        let raw_img = if is_dyn {
            format!("{{ let __pp_img = {src_code}; if __pp_img == none {{ none }} else {{ std.image(__pp_img{extra}) }} }}")
        } else {
            format!("std.image({src_code}{extra})")
        };
        let has_style = pre.is_some() || el.attr("class").is_some() || el.attr("style").is_some();
        if !has_style {
            if el.block {
                self.w(&format!("#{raw_img};"));
            } else {
                self.w(&format!("#std.box({raw_img});"));
            }
            return;
        }
        let Some(styled) = self.style_of(ctx, el, pre) else { return };
        if styled.display == Display::None {
            return;
        }
        self.w("#");
        self.boxed(ctx, el, &styled, None, &|g: &mut Gen, _ctx: &Ctx, _| {
            g.w(&format!("#{raw_img};"));
        });
        self.w(";");
    }

    /// `<Header>`, `<Footer>`, `<Background>`, `<Foreground>` im aktuellen `PageScope` sammeln.
    fn page_slot(&mut self, ctx: &Ctx, el: &Element, pre: Option<&Styled>, kind: &str) {
        let Some(styled) = self.style_of(ctx, el, pre) else { return };
        if styled.display == Display::None {
            return;
        }
        let target = self.page_target(ctx, el);
        if ctx.in_conditional {
            self.warnings.push(
                Diagnostic::warning(
                    "header/footer inside `{#if}`/`{#each}` applies to the whole document – conditions and loop variables are not evaluated",
                )
                .at(&ctx.file.path, el.line),
            );
        }
        let (code, marks) = self.capture(|g| {
            g.boxed(ctx, el, &styled, None, &|g: &mut Gen, ctx: &Ctx, inner_block: bool| {
                g.children(ctx, &el.children, inner_block)
            });
        });
        let entry = PageSlotEntry { target, code, marks };
        if let Some(scope) = self.page_scopes.last_mut() {
            match kind {
                "header" => scope.headers.push(entry),
                "footer" => scope.footers.push(entry),
                "background" => scope.backgrounds.push(entry),
                "foreground" => scope.foregrounds.push(entry),
                _ => {}
            }
        }
    }

    /// `page="first|rest|even|odd|left|right|all"` bzw. `skip-first` auswerten.
    fn page_target(&mut self, ctx: &Ctx, el: &Element) -> PageTarget {
        let page_attr = el.attr("page");
        let skip_attr = el.attr("skip-first");
        if let (Some(p), Some(_)) = (page_attr, skip_attr) {
            self.err(ctx.file, p.line, "`page` and `skip-first` cannot be combined – use `page=\"rest\"` instead");
            return PageTarget::All { explicit: false };
        }
        if let Some(a) = page_attr {
            return match &a.value {
                AttrValue::Str(s) => match s.trim().to_ascii_lowercase().as_str() {
                    "all" => PageTarget::All { explicit: true },
                    "first" => PageTarget::First,
                    "rest" => PageTarget::Rest,
                    "even" | "left" => PageTarget::Even,
                    "odd" | "right" => PageTarget::Odd,
                    other => {
                        self.err(
                            ctx.file,
                            a.line,
                            format!("unknown `page` target `{other}` (allowed: first, rest, even, odd, left, right, all)"),
                        );
                        PageTarget::All { explicit: false }
                    }
                },
                _ => {
                    self.err(ctx.file, a.line, "`page` expects a string (first, rest, even, odd, left, right, all)");
                    PageTarget::All { explicit: false }
                }
            };
        }
        let Some(a) = skip_attr else {
            return PageTarget::All { explicit: false };
        };
        match &a.value {
            AttrValue::Flag => PageTarget::Rest,
            AttrValue::Str(s) => match s.trim().to_lowercase().as_str() {
                "true" | "ja" | "1" => PageTarget::Rest,
                "false" | "nein" | "0" => PageTarget::All { explicit: true },
                _ => {
                    self.err(ctx.file, a.line, format!("`skip-first` expects true or false, found \"{s}\""));
                    PageTarget::All { explicit: false }
                }
            },
            AttrValue::Expr(e) => match e.trim() {
                "true" | "True" | "1" => PageTarget::Rest,
                "false" | "False" | "0" | "none" | "None" => PageTarget::All { explicit: true },
                _ => {
                    let code = self.expr(ctx.file, a.line, e);
                    PageTarget::SkipFirstDyn(code)
                }
            },
        }
    }
    /// Stil eines Elements aus Klassen + style-Attribut.
    pub(super) fn element_style(&mut self, ctx: &Ctx, el: &Element) -> Option<Styled> {
        let mut decls = vec![];
        if let Some(classes) = el.attr_str("class") {
            let fremde = self.scoped_classes(ctx);
            let fremde_elemente = self.scoped_class_elements(ctx);
            for cls in classes.split_whitespace() {
                let mut found = false;
                for (c, d, _) in &fremde {
                    if c == cls {
                        decls.extend(d.iter().cloned());
                        found = true;
                    }
                }
                for r in &ctx.file.rules {
                    if r.selector == Selector::Class(cls.to_string()) {
                        decls.extend(r.decls.iter().cloned());
                        found = true;
                    }
                    if matches!(&r.selector, Selector::ClassElement(c, _) if c == cls) {
                        found = true;
                    }
                }
                if fremde_elemente.iter().any(|(c, ..)| c == cls) {
                    found = true;
                }
                if !found {
                    let mut known: Vec<&str> = fremde.iter().map(|(c, ..)| c.as_str()).collect();
                    known.extend(ctx.file.rules.iter().filter_map(|r| match &r.selector {
                        Selector::Class(c) => Some(c.as_str()),
                        _ => None,
                    }));
                    let mut d = Diagnostic::error(format!("undefined CSS class `.{cls}`")).at(&ctx.file.path, el.line);
                    if let Some(s) = suggest(cls, known) {
                        d = d.hint(format!("did you mean `.{s}`?"));
                    } else {
                        d = d.hint(format!("define it in <style>: .{cls} {{ ... }}"));
                    }
                    self.errors.push(d);
                }
            }
        }
        self.style_decls(ctx, el, &mut decls);
        self.compute(ctx.file, &decls)
    }
    /// `style="…"` eines Elements als CSS-Deklarationen.
    pub(super) fn style_decls(&mut self, ctx: &Ctx, el: &Element, decls: &mut Vec<css::Decl>) {
        if let Some(a) = el.attr("style") {
            match &a.value {
                AttrValue::Str(s) => {
                    let mut errs = vec![];
                    decls.extend(css::parse_decls_checked(s, a.line, &ctx.file.path, &mut errs));
                    self.errors.append(&mut errs);
                }
                _ => self.err(ctx.file, a.line, "style=\"...\" expects CSS text"),
            }
        }
    }
    /// Nur das `style`-Attribut auswerten – bei `class={ausdruck}` ist es die einzige
    /// statisch bekannte Stilquelle.
    pub(super) fn inline_style(&mut self, ctx: &Ctx, el: &Element) -> Option<Styled> {
        let mut decls = vec![];
        self.style_decls(ctx, el, &mut decls);
        self.compute(ctx.file, &decls)
    }
}
