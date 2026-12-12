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
            "cmp" => {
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
            "hr" => self.w("#std.line(length: 100%);"),
            "include" => self.include(ctx, el),
            "header" | "footer" => {
                let key = if lower == "header" { "header" } else { "footer" };
                let Some(styled) = self.style_of(ctx, el, pre) else { return };
                let skip_first = self.skip_first(ctx, el, &lower);
                // Inhalt in einen eigenen Puffer: er landet ggf. auf Dokumentebene.
                let (content, marks) = self.capture(|g| {
                    g.boxed(ctx, el, &styled, None, &|g: &mut Gen, ctx: &Ctx, inner_block: bool| {
                        g.children(ctx, &el.children, inner_block)
                    });
                });
                let value = match skip_first {
                    SkipFirst::Nein => content,
                    SkipFirst::Ja => format!("context if std.counter(std.page).get().first() > 1 {content}"),
                    // Ausdruck: entscheidet erst zur Laufzeit, ob die erste Seite ausbleibt.
                    SkipFirst::Dynamisch(e) => {
                        format!("context if not __pp_truthy({e}) or std.counter(std.page).get().first() > 1 {content}")
                    }
                };
                // `;`/Zeilenumbruch: ohne Abschluss meldet Typst „expected semicolon or line break“.
                let line = format!("#set std.page({key}: {value});\n");
                if ctx.in_container && !self.hoists.is_empty() {
                    // In einem Container/einer Bedingung würde `#set std.page(…)` die Seite
                    // nie erreichen – deshalb nach oben hoisten.
                    if ctx.in_conditional {
                        self.warnings.push(
                            Diagnostic::warning(
                                "Kopf-/Fußzeile aus `{#if}`/`{#each}` gilt für das ganze Dokument – Bedingung und Schleifenvariablen werden nicht ausgewertet",
                            )
                            .at(&ctx.file.path, el.line),
                        );
                    }
                    if let Some(buf) = self.hoists.last_mut() {
                        buf.push(Hoisted { code: line, marks });
                    }
                    return;
                }
                let base = self.out.len();
                self.out.push_str(&line);
                for (off, file, l) in marks {
                    self.marks.push((base + off, file, l));
                }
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
                    // `display: none` gilt genauso für eigene Komponenten wie für <cmp>.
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
        let mut d = Diagnostic::error(format!("unbekannte Komponente <{}>", el.name)).at(&ctx.file.path, el.line);
        if let Some(s) = suggest(&el.name, names.iter().copied()) {
            d = d.hint(format!("meintest du <{s}>?"));
        }
        let wanted = norm_key(&el.name);
        let file_match = self.files.keys().find(|k| {
            k.to_lowercase().ends_with(".prs") && norm_key(&crate::compiler::component_name(k)) == wanted
        });
        if let Some(f) = file_match {
            d = d.hint(format!("die Datei `{f}` gibt es – füge sie im Kopf hinzu: `use: {f}`"));
        } else if let Some((std_path, _)) = crate::stdlib::FILES
            .iter()
            .find(|(p, _)| norm_key(&crate::compiler::component_name(p)) == wanted)
        {
            let short = std_path.strip_suffix(".prs").unwrap_or(std_path);
            d = d.hint(format!("<{}> gibt es in der Standardbibliothek – füge im Kopf hinzu: `use: {short}`", el.name));
        }
        self.errors.push(d);
    }
    pub(super) fn slot(&mut self, ctx: &Ctx, el: &Element) {
        if ctx.comp.is_none() {
            self.err(ctx.file, el.line, "<slot/> ist nur in Komponenten erlaubt");
            return;
        }
        let inner = ctx.contained();
        match el.attr_str("name") {
            Some(name) => {
                self.w(&format!("#if {q} in __slots {{ __slots.at({q}) }} else [", q = quote(&norm_key(name))));
                self.children(&inner, &el.children, el.block);
                self.w("];");
            }
            None => {
                self.w("#if __body != none { __body } else [");
                self.children(&inner, &el.children, el.block);
                self.w("];");
            }
        }
    }
    pub(super) fn include(&mut self, ctx: &Ctx, el: &Element) {
        let Some(src) = el.attr_str("src") else {
            self.err(ctx.file, el.line, "<Include> braucht src=\"…\"");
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
            // Zyklusschutz: a.prs → b.prs → a.prs würde sonst endlos einbinden.
            if let Some(start) = self.inc_stack.iter().position(|s| *s == p) {
                let mut kette: Vec<&str> = self.inc_stack[start..].iter().map(String::as_str).collect();
                kette.push(&p);
                self.errors.push(
                    Diagnostic::error(format!("`<Include>` läuft im Kreis: {}", kette.join(" → ")))
                        .at(&ctx.file.path, el.line)
                        .hint("eine der eingebundenen Dateien darf die andere nicht wieder einbinden"),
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
            for r in &file.rules {
                if !matches!(r.selector, Selector::Page(_)) {
                    self.element_rule(&file, r, None);
                }
            }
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
                let (code, marks) = self.capture(|g| {
                    g.page_rules(&page_rules);
                });
                if !code.is_empty() {
                    match self.hoists.last_mut() {
                        Some(buf) => buf.push(Hoisted { code, marks }),
                        None => {
                            let base = self.out.len();
                            self.out.push_str(&code);
                            for (off, pfad, line) in marks {
                                self.marks.push((base + off, pfad, line));
                            }
                        }
                    }
                }
            }
            // `#[…]` kapselt Seiten-Einstellungen: Kopf-/Fußzeilen darin werden gehoistet.
            let ictx = Ctx { file: &file, comp: None, pre_line: false, in_flex: false, in_container: true, ..*ctx };
            self.inc_stack.push(p.clone());
            self.blocks(&ictx, &file.body.blocks);
            self.inc_stack.pop();
            self.w("]\n\n");
        }
    }
    /// Fußnotentext zu `[^id]`: erst in der aktuellen Datei, dann in der
    /// Einstiegsdatei, den Includes und Komponenten – Fußnoten gelten projektweit,
    /// damit eine Fußnote auch über eine `<Include>`-Grenze hinweg funktioniert.
    pub(super) fn footnote_body(&self, ctx: &Ctx, id: &str) -> Option<(std::rc::Rc<PrsFile>, Vec<Inline>)> {
        let mut kandidaten: Vec<std::rc::Rc<PrsFile>> = vec![];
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
    /// `skip-first` auswerten: das Attribut schlägt `@page :first { header: none }`.
    pub(super) fn skip_first(&mut self, ctx: &Ctx, el: &Element, kind: &str) -> SkipFirst {
        let erbe = if kind == "header" { ctx.skip_first_header } else { ctx.skip_first_footer };
        let Some(a) = el.attr("skip-first") else {
            return if erbe { SkipFirst::Ja } else { SkipFirst::Nein };
        };
        match &a.value {
            AttrValue::Flag => SkipFirst::Ja,
            AttrValue::Str(s) => match s.trim().to_lowercase().as_str() {
                "true" | "ja" | "1" => SkipFirst::Ja,
                "false" | "nein" | "0" => SkipFirst::Nein,
                _ => {
                    self.err(ctx.file, a.line, format!("`skip-first` erwartet true oder false, gefunden \"{s}\""));
                    SkipFirst::Nein
                }
            },
            AttrValue::Expr(e) => match e.trim() {
                "true" | "True" | "1" => SkipFirst::Ja,
                "false" | "False" | "0" | "none" | "None" => SkipFirst::Nein,
                _ => {
                    let code = self.expr(ctx.file, a.line, e);
                    SkipFirst::Dynamisch(code)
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
                    let mut d = Diagnostic::error(format!("Klasse `.{cls}` ist nicht definiert")).at(&ctx.file.path, el.line);
                    if let Some(s) = suggest(cls, known) {
                        d = d.hint(format!("meintest du `.{s}`?"));
                    } else {
                        d = d.hint(format!("lege sie in <style> an: .{cls} {{ … }}"));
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
                _ => self.err(ctx.file, a.line, "style=\"…\" erwartet CSS als Text"),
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
