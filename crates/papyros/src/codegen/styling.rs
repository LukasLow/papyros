//! Element- und Klassenregeln: `element_rule`, dynamische Klassen, Layout-Varianten und das Rechnen mit `Styled`-Werten.

use super::*;
use super::program::theme_value;
use super::util::{align_kw, args, pagebreak, pseudo_file, wrap_expr};

impl<'a> Gen<'a> {
    /// Element-/Root-Regel als show/set ausgeben. `class_scope`: nur Regeln für diese Klasse.
    pub(super) fn element_rule(&mut self, file: &PprFile, rule: &Rule, class_scope: Option<&str>) {
        let elem = match (&rule.selector, class_scope) {
            (Selector::Root, None) => None,
            (Selector::Element(e), None) => Some(e.clone()),
            (Selector::ClassElement(c, e), Some(scope)) if c == scope => Some(e.clone()),
            _ => return,
        };
        let styled = match self.compute(file, &rule.decls) {
            Some(s) => s,
            None => return,
        };
        self.mark(file, rule.line);
        let Some(elem) = elem else {
            // body / :root
            if !styled.text.is_empty() {
                self.w(&format!("#set std.text({})\n", args(&styled.text)));
            }
            if !styled.par.is_empty() {
                self.w(&format!("#set std.par({})\n", args(&styled.par)));
            }
            if let Some(a) = &styled.align {
                self.w(&format!("#set std.align({})\n", align_kw(a)));
            }
            if let Some(n) = &styled.heading_numbering {
                self.w(&format!("#set std.heading(numbering: {n})\n"));
            }
            for wr in &styled.wrappers {
                self.w(&format!("#show: it => {}\n", wrap_expr(wr, "it")));
            }
            if styled.pre_line {
                self.err(file, rule.line, "white-space is not supported on body – apply it to <comp>");
            }
            return;
        };
        let selectors: Vec<String> = match elem.as_str() {
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => vec![format!("std.heading.where(level: {})", &elem[1..])],
            "p" => vec!["std.par".into()],
            "strong" | "b" => vec!["std.strong".into()],
            "em" | "i" => vec!["std.emph".into()],
            "a" => vec!["std.link".into()],
            "code" => vec!["std.raw.where(block: false)".into()],
            "pre" => vec!["std.raw.where(block: true)".into()],
            "table" | "thead" | "tbody" | "tfoot" | "tr" | "th" | "td" | "tr:even" | "tr:odd" => return,
            // `li` stylt die Einträge, nicht die ganze Liste (sonst wirkt `padding` auf
            // jeden Punkt doppelt bzw. auf den Listen-Block statt auf die Zeile).
            "li" => vec!["std.list.item".into(), "std.enum.item".into()],
            "ul" => vec!["std.list".into()],
            "ol" => vec!["std.enum".into()],
            "blockquote" => vec!["std.quote".into()],
            "img" => vec!["std.image".into()],
            "figure" => vec!["std.figure".into()],
            "figcaption" => vec!["std.figure.caption".into()],
            "sup" => vec!["std.super".into()],
            "sub" => vec!["std.sub".into()],
            "hr" => vec!["std.line".into()],
            _ => vec![],
        };
        let is_heading = elem.starts_with('h') && elem.len() == 2 && elem != "hr";
        // Inline-Elemente (`code`, `strong`, `a`, …) stecken mitten im Absatz: in
        // `std.block` gewickelt würden sie den Satz umbrechen – `std.box` bleibt inline.
        let is_inline = matches!(elem.as_str(), "code" | "strong" | "b" | "em" | "i" | "a" | "sup" | "sub" | "img");
        self.warn_element_unsupported(file, &styled, rule.line, &elem);
        for sel in selectors {
            if styled.display == Display::None {
                self.w(&format!("#show {sel}: none\n"));
                continue;
            }
            if !styled.text.is_empty() {
                self.w(&format!("#show {sel}: set std.text({})\n", args(&styled.text)));
            }

            if elem == "p" {
                let mut par = styled.par.clone();
                let mut p_block: Vec<(String, String)> = styled.block.clone();
                if let Some([t, _, b, _]) = &styled.margin {
                    // Beide Seiten gesetzt → Typsts `spacing`; nur eine Seite → `above`/`below`,
                    // damit die Gegenseite ihren Standard behält.
                    if styled.margin_set[0] && styled.margin_set[2] {
                        par.push(("spacing".into(), format!("std.calc.max({t}, {b})")));
                    } else {
                        if styled.margin_set[0] {
                            p_block.push(("above".into(), t.clone()));
                        }
                        if styled.margin_set[2] {
                            p_block.push(("below".into(), b.clone()));
                        }
                    }
                }
                if let Some(w) = &styled.width {
                    p_block.push(("width".into(), w.clone()));
                }
                if let Some(h) = &styled.height {
                    p_block.push(("height".into(), h.clone()));
                }
                if !par.is_empty() {
                    self.w(&format!("#set std.par({})\n", args(&par)));
                }
                if let Some(a) = &styled.align {
                    self.w(&format!("#show std.par: set std.align({})\n", align_kw(a)));
                }
                // Werfer (`text-transform`, `text-decoration`, …) galten bei `p` bisher nicht.
                let mut p_body = "it".to_string();
                for wr in &styled.wrappers {
                    p_body = wrap_expr(wr, &p_body);
                }
                if styled.center_block {
                    // Ohne feste Breite gibt es nichts zu zentrieren – volle Breite.
                    if styled.width.is_none() {
                        p_block.push(("width".into(), "100%".into()));
                    }
                    if !p_block.is_empty() {
                        p_body = format!("std.block({}, {p_body})", args(&p_block));
                    }
                    p_body = format!("std.align(std.center, {p_body})");
                } else if !p_block.is_empty() {
                    p_body = format!("std.block({}, {p_body})", args(&p_block));
                }
                if p_body != "it" || styled.break_before.is_some() || styled.break_after.is_some() {
                    let mut stmts = vec![];
                    if let Some(b) = &styled.break_before {
                        stmts.push(pagebreak(b));
                    }
                    stmts.push(p_body);
                    if let Some(b) = &styled.break_after {
                        stmts.push(pagebreak(b));
                    }
                    self.w(&format!("#show std.par: it => {{ {} }}\n", stmts.join("; ")));
                }
                continue;
            }
            if !styled.par.is_empty() {
                self.w(&format!("#show {sel}: set std.par({})\n", args(&styled.par)));
            }
            if let Some(a) = &styled.align {
                self.w(&format!("#show {sel}: set std.align({})\n", align_kw(a)));
            }
            let mut block_args = styled.block.clone();
            if is_inline {
                // `std.box` kennt kein `breakable`; vertikale Ränder wirken in CSS bei
                // Inline-Elementen ebenfalls nicht.
                block_args.retain(|(k, _)| k != "breakable");
            }
            if let Some(w) = &styled.width {
                block_args.push(("width".into(), w.clone()));
            }
            if let Some(h) = &styled.height {
                block_args.push(("height".into(), h.clone()));
            }
            if let Some([t, _, b, _]) = &styled.margin {
                // Nur gesetzte Seiten wirken – die Gegenseite behält ihren Standard.
                let (above, below) = (styled.margin_set[0], styled.margin_set[2]);
                if is_heading {
                    let mut sides = vec![];
                    if above {
                        sides.push(format!("above: {t}"));
                    }
                    if below {
                        sides.push(format!("below: {b}"));
                    }
                    if !sides.is_empty() {
                        self.w(&format!("#show {sel}: set std.block({})\n", sides.join(", ")));
                    }
                } else if !is_inline {
                    if above {
                        block_args.push(("above".into(), t.clone()));
                    }
                    if below {
                        block_args.push(("below".into(), b.clone()));
                    }
                }
            }
            let mut body = "it".to_string();
            for wr in &styled.wrappers {
                body = wrap_expr(wr, &body);
            }
            if !block_args.is_empty() {
                let f = if is_inline { "std.box" } else { "std.block" };
                body = format!("{f}({}, {body})", args(&block_args));
            }
            if styled.center_block {
                // `margin: 0 auto` gibt es in Typst nicht – der Block wird zentriert.
                body = format!("std.align(std.center, {body})");
            }
            let mut stmts = vec![];
            if let Some(b) = &styled.break_before {
                stmts.push(pagebreak(b));
            }
            stmts.push(body.clone());
            if let Some(b) = &styled.break_after {
                stmts.push(pagebreak(b));
            }
            if body != "it" || stmts.len() > 1 {
                self.w(&format!("#show {sel}: it => {{ {} }}\n", stmts.join("; ")));
            }
        }
    }
    /// Eigenschaften, die ein Element-Selektor (`p`, `h1`, `.klasse p`) nicht abbilden
    /// kann, melden statt sie still zu schlucken.
    pub(super) fn warn_element_unsupported(&mut self, file: &PprFile, styled: &Styled, line: usize, elem: &str) {
        if let Some([_, r, _, l]) = &styled.margin {
            // Seitenränder von 0 (z. B. `margin: 7mm 0 3mm 0`) ändern nichts – keine Warnung.
            let null = |v: &str| matches!(v.trim(), "0" | "0pt" | "(0pt)" | "0mm" | "0cm" | "0em" | "0in");
            let mut parts = vec![];
            if styled.margin_set[1] && !null(r) {
                parts.push(format!("margin-right: {r}"));
            }
            if styled.margin_set[3] && !null(l) {
                parts.push(format!("margin-left: {l}"));
            }
            if !parts.is_empty() {
                self.warnings.push(
                    Diagnostic::warning(format!(
                        "{} is not supported on `{elem}` – use a class (`<comp class=\"...\">`) or `padding`",
                        parts.join(", ")
                    ))
                    .at(&file.path, line),
                );
            }
        }
        for (what, gesetzt) in [
            ("position", styled.position.is_some()),
            ("background-image", styled.background_image.is_some()),
            ("max-width/max-height", styled.max_width.is_some() || styled.max_height.is_some()),
            ("flex-wrap", styled.flex_wrap),
        ] {
            if gesetzt {
                self.warnings.push(
                    Diagnostic::warning(format!(
                        "{what} is not supported on `{elem}` – use a class (`<comp class=\"...\">`)"
                    ))
                    .at(&file.path, line),
                );
            }
        }
    }
    /// Klassen aus anderen Dateien, die im aktuellen Kontext gelten: `.css`-Dateien
    /// überall, `<style>`-Klassen des Dokuments nur im Dokument und in `<Include>`
    /// (also außerhalb von Komponenten). Die Klassen der eigenen Datei kommen aus
    /// `ctx.file.rules` und sind hier bewusst nicht enthalten – sonst wirken sie doppelt.
    pub(super) fn scoped_classes(&self, ctx: &Ctx) -> Vec<(String, Vec<css::Decl>, String)> {
        let mut out = self.global_classes.clone();
        if self.doc_class_scope(ctx) {
            out.extend(self.doc_classes.iter().cloned());
        }
        out
    }
    /// Wie `scoped_classes`, für Nachfahren-Regeln (`.klasse element`).
    pub(super) fn scoped_class_elements(&self, ctx: &Ctx) -> Vec<(String, String, Vec<css::Decl>, String)> {
        let mut out = self.global_class_elements.clone();
        if self.doc_class_scope(ctx) {
            out.extend(self.doc_class_elements.iter().cloned());
        }
        out
    }
    /// Gelten die Dokument-Klassen (`+document.ppr`) im aktuellen Kontext?
    pub(super) fn doc_class_scope(&self, ctx: &Ctx) -> bool {
        ctx.comp.is_none() && ctx.file.path != self.unit.entry.path
    }
    pub(super) fn vars_for(&self, file: &PprFile) -> css::Vars {
        let has_local = file.rules.iter().any(|r| r.selector == Selector::Root && r.decls.iter().any(|d| d.prop.starts_with("--")));
        if !has_local {
            return self.theme_vars.clone();
        }
        let mut vars = self.theme_vars.clone();
        for r in &file.rules {
            if r.selector == Selector::Root {
                css::collect_vars(&r.decls, &mut vars);
            }
        }
        vars
    }
    /// Nur die `:root`-Tokens dieser Datei – aufgelöst mit allen geltenden
    /// Variablen, damit `var(--…)` in einem lokalen Token auf globale zeigen darf.
    pub(super) fn local_theme_vars(&self, file: &PprFile) -> css::Vars {
        let mut own = css::Vars::new();
        for r in &file.rules {
            if r.selector == Selector::Root {
                css::collect_vars(&r.decls, &mut own);
            }
        }
        if own.is_empty() {
            return own;
        }
        let all = self.vars_for(file);
        own.into_iter().map(|(k, v)| (k, theme_value(&css::resolve_vars(&v, &all).unwrap_or(v)))).collect()
    }
    pub(super) fn compute(&mut self, file: &PprFile, decls: &[css::Decl]) -> Option<Styled> {
        let files = self.files;
        let dir = file.dir.clone();
        let vars = self.vars_for(file);
        let resolve = |u: &str| -> Result<String, String> {
            let p = join(&dir, u);
            match crate::compiler::find_path(files.keys(), &p) {
                Some(real) => Ok(quote(&format!("/{real}"))),
                None => Err(format!("file `{p}` not found")),
            }
        };
        match css::compute(decls, &file.path, &vars, &resolve) {
            Ok(s) => Some(s),
            Err(mut e) => {
                self.errors.append(&mut e);
                None
            }
        }
    }

    // ── Komponenten ───────────────────────────────────────────────
    /// `class={ausdruck}`: Klassen und Ausdruck, sonst `None`.
    pub(super) fn dyn_class_attr(&mut self, ctx: &Ctx, el: &Element) -> Option<DynClass> {
        let Some(AttrValue::Expr(class_expr)) = el.attr("class").map(|a| &a.value) else {
            return None;
        };
        let class_expr = class_expr.clone();
        Some(self.dyn_class(ctx, el, &class_expr))
    }
    /// Alle im Scope gültigen Klassen samt Ausdruck, der die Klassen zur Laufzeit liefert.
    pub(super) fn dyn_class(&mut self, ctx: &Ctx, el: &Element, class_expr: &str) -> DynClass {
        let expr = self.expr(ctx.file, el.line, class_expr);
        // Kaskaden-Reihenfolge: global (`.css`) → Dokument → Datei.
        let mut rules: Vec<(String, Styled)> = vec![];
        for (name, decls, path) in self.scoped_classes(ctx) {
            let file = self.file_for(&path).unwrap_or_else(|| std::rc::Rc::new(pseudo_file(&path)));
            if let Some(st) = self.compute(&file, &decls) {
                rules.push((name, st));
            }
        }
        for r in &ctx.file.rules {
            if let Selector::Class(name) = &r.selector
                && let Some(st) = self.compute(ctx.file, &r.decls)
            {
                rules.push((name.clone(), st));
            }
        }
        let mut elements = self.scoped_class_elements(ctx);
        for r in &ctx.file.rules {
            if let Selector::ClassElement(c, e) = &r.selector {
                elements.push((c.clone(), e.clone(), r.decls.clone(), ctx.file.path.clone()));
            }
        }
        DynClass { expr, rules, elements }
    }

    /// Alle Tabellenregeln (`table`, `thead`/`th`, `tbody`/`tr`/`td`, `tr:even`, `tr:odd`)
    /// eines Scopes gesammelt auswerten und in EINEM kombinierten `#set std.table(...)`
    /// ausgeben, damit sich `th` und `td` in Typst nicht gegenseitig überschreiben.
    /// Gibt zusätzlich `(__pp_table_cols, __pp_table_repeat)` zurück, falls gesetzt.
    pub(super) fn emit_table_rules(
        &mut self,
        rules: &[(std::rc::Rc<PprFile>, Rule)],
        class_scope: Option<&str>,
        emit_let_vars: bool,
    ) -> (Option<String>, Option<bool>) {
        let mut tbl_decls: Vec<(std::rc::Rc<PprFile>, Vec<css::Decl>, usize)> = vec![];
        let mut th_decls: Vec<(std::rc::Rc<PprFile>, Vec<css::Decl>, usize)> = vec![];
        let mut td_decls: Vec<(std::rc::Rc<PprFile>, Vec<css::Decl>, usize)> = vec![];
        let mut even_decls: Vec<(std::rc::Rc<PprFile>, Vec<css::Decl>, usize)> = vec![];
        let mut odd_decls: Vec<(std::rc::Rc<PprFile>, Vec<css::Decl>, usize)> = vec![];

        for (file, r) in rules {
            let elem = match (&r.selector, class_scope) {
                (Selector::Element(e), None) => e.as_str(),
                (Selector::ClassElement(c, e), Some(scope)) if c == scope => e.as_str(),
                _ => continue,
            };
            match elem {
                "table" => tbl_decls.push((file.clone(), r.decls.clone(), r.line)),
                "th" | "thead" => th_decls.push((file.clone(), r.decls.clone(), r.line)),
                "td" | "tbody" | "tr" | "tfoot" => td_decls.push((file.clone(), r.decls.clone(), r.line)),
                "tr:even" => even_decls.push((file.clone(), r.decls.clone(), r.line)),
                "tr:odd" => odd_decls.push((file.clone(), r.decls.clone(), r.line)),
                _ => {}
            }
        }
        if tbl_decls.is_empty() && th_decls.is_empty() && td_decls.is_empty() && even_decls.is_empty() && odd_decls.is_empty() {
            return (None, None);
        }

        let mut merge_group = |items: &[(std::rc::Rc<PprFile>, Vec<css::Decl>, usize)]| -> Option<Styled> {
            if items.is_empty() {
                return None;
            }
            let mut merged = Styled::default();
            for (file, decls, line) in items {
                self.mark(file, *line);
                if let Some(st) = self.compute(file, decls) {
                    merge_table_styled(&mut merged, &st);
                }
            }
            Some(merged)
        };

        let tbl_s = merge_group(&tbl_decls);
        let th_s = merge_group(&th_decls);
        let td_s = merge_group(&td_decls);
        let even_s = merge_group(&even_decls);
        let odd_s = merge_group(&odd_decls);

        let block_val = |s: Option<&Styled>, key: &str| -> Option<String> {
            s.and_then(|st| st.block.iter().rev().find(|(k, _)| k == key).map(|(_, v)| v.clone()))
        };

        let mut set_args: Vec<(String, String)> = vec![];

        // 1. stroke (Rahmen)
        let tbl_st = block_val(tbl_s.as_ref(), "stroke");
        let th_st = block_val(th_s.as_ref(), "stroke");
        let td_st = block_val(td_s.as_ref(), "stroke");
        if th_st.is_some() || td_st.is_some() {
            if th_st.is_none() && tbl_st.is_none() {
                let yn = td_st.unwrap();
                set_args.push(("stroke".into(), format!("(x, y) => if y > 0 {{ {yn} }} else {{ none }}")));
            } else {
                let y0 = th_st.or_else(|| tbl_st.clone()).unwrap_or_else(|| "none".into());
                let yn = td_st.or(tbl_st).unwrap_or_else(|| "none".into());
                set_args.push(("stroke".into(), format!("(x, y) => if y == 0 {{ {y0} }} else {{ {yn} }}")));
            }
        } else if let Some(st) = tbl_st {
            set_args.push(("stroke".into(), st));
        }

        // 2. inset (Innenabstand)
        let tbl_in = block_val(tbl_s.as_ref(), "inset");
        let th_in = block_val(th_s.as_ref(), "inset");
        let td_in = block_val(td_s.as_ref(), "inset");
        if th_in.is_some() || td_in.is_some() {
            let fallback = tbl_in.unwrap_or_else(|| "5pt".into());
            if th_in.is_none() {
                let yn = td_in.unwrap();
                set_args.push(("inset".into(), format!("(x, y) => if y > 0 {{ {yn} }} else {{ {fallback} }}")));
            } else {
                let y0 = th_in.unwrap();
                let yn = td_in.unwrap_or(fallback);
                set_args.push(("inset".into(), format!("(x, y) => if y == 0 {{ {y0} }} else {{ {yn} }}")));
            }
        } else if let Some(ins) = tbl_in {
            set_args.push(("inset".into(), ins));
        }

        // 3. fill (Hintergrund inkl. Zebra-Streifen)
        let tbl_fl = block_val(tbl_s.as_ref(), "fill");
        let th_fl = block_val(th_s.as_ref(), "fill");
        let td_fl = block_val(td_s.as_ref(), "fill");
        let even_fl = block_val(even_s.as_ref(), "fill");
        let odd_fl = block_val(odd_s.as_ref(), "fill");
        if even_fl.is_some() || odd_fl.is_some() {
            let y0 = th_fl.or_else(|| tbl_fl.clone()).unwrap_or_else(|| "none".into());
            let body_default = td_fl.or(tbl_fl).unwrap_or_else(|| "none".into());
            let ev = even_fl.unwrap_or_else(|| body_default.clone());
            let od = odd_fl.unwrap_or(body_default);
            set_args.push((
                "fill".into(),
                format!("(x, y) => if y == 0 {{ {y0} }} else if std.calc.rem(y, 2) == 0 {{ {ev} }} else {{ {od} }}"),
            ));
        } else if th_fl.is_some() || td_fl.is_some() {
            if th_fl.is_none() && tbl_fl.is_none() {
                let yn = td_fl.unwrap();
                set_args.push(("fill".into(), format!("(x, y) => if y > 0 {{ {yn} }} else {{ none }}")));
            } else {
                let y0 = th_fl.or_else(|| tbl_fl.clone()).unwrap_or_else(|| "none".into());
                let yn = td_fl.or(tbl_fl).unwrap_or_else(|| "none".into());
                set_args.push(("fill".into(), format!("(x, y) => if y == 0 {{ {y0} }} else {{ {yn} }}")));
            }
        } else if let Some(fl) = tbl_fl {
            set_args.push(("fill".into(), fl));
        }

        // 4. align (Spalten-Ausrichtung oder th/td/table text-align)
        let col_al = tbl_s.as_ref().and_then(|s| s.column_align.clone());
        let tbl_al = tbl_s.as_ref().and_then(|s| s.align.as_deref()).map(align_kw);
        let th_al = th_s.as_ref().and_then(|s| s.align.as_deref()).map(align_kw);
        let td_al = td_s.as_ref().and_then(|s| s.align.as_deref()).map(align_kw);
        if let Some(cols_al) = col_al {
            if let Some(y0) = th_al {
                set_args.push(("align".into(), format!("(x, y) => if y == 0 {{ {y0} }} else {{ {cols_al}.at(x, default: auto) }}")));
            } else {
                set_args.push(("align".into(), cols_al));
            }
        } else if th_al.is_some() || td_al.is_some() {
            if th_al.is_none() && tbl_al.is_none() {
                let yn = td_al.unwrap();
                set_args.push(("align".into(), format!("(x, y) => if y > 0 {{ {yn} }} else {{ auto }}")));
            } else {
                let y0 = th_al.or_else(|| tbl_al.clone()).unwrap_or_else(|| "auto".into());
                let yn = td_al.or(tbl_al).unwrap_or_else(|| "auto".into());
                set_args.push(("align".into(), format!("(x, y) => if y == 0 {{ {y0} }} else {{ {yn} }}")));
            }
        } else if let Some(al) = tbl_al {
            set_args.push(("align".into(), al));
        }

        if !set_args.is_empty() {
            self.w(&format!("#set std.table({})\n", args(&set_args)));
        }

        // 5. Text-Stile zielgenau für table, th (y == 0) und td (y > 0)
        if let Some(st) = &tbl_s {
            if !st.text.is_empty() {
                self.w(&format!("#show std.table: set std.text({})\n", args(&st.text)));
            }
        }
        if let Some(st) = &th_s {
            if !st.text.is_empty() {
                self.w(&format!("#show std.table.cell.where(y: 0): set std.text({})\n", args(&st.text)));
            }
        }
        if let Some(st) = &td_s {
            if !st.text.is_empty() {
                self.w(&format!(
                    "#show std.table.cell: it => if it.y > 0 {{ set std.text({}); it }} else {{ it }}\n",
                    args(&st.text)
                ));
            }
        }

        // 6. Spaltenbreiten & Header-Wiederholung für Markdown-Tabellen
        let cols_var = tbl_s.as_ref().and_then(|s| s.grid_columns.clone());
        let repeat_var = tbl_s.as_ref().and_then(|s| s.repeat_header);
        if cols_var.is_some() {
            self.has_table_cols = true;
        }
        if emit_let_vars {
            if let Some(cols) = &cols_var {
                self.w(&format!("#let __pp_table_cols = {cols}\n"));
            }
            if let Some(rep) = repeat_var {
                self.w(&format!("#let __pp_table_repeat = {rep}\n"));
            }
        }

        // 7. Tabellen-Wrapper (width, height, margin, break-inside: avoid)
        if let Some(st) = &tbl_s {
            let mut tbl = vec![];
            if let Some(w) = &st.width {
                tbl.push(("width".to_string(), w.clone()));
            }
            if let Some(h) = &st.height {
                tbl.push(("height".to_string(), h.clone()));
            }
            if let Some([top, _, bottom, _]) = &st.margin {
                if st.margin_set[0] {
                    tbl.push(("above".into(), top.clone()));
                }
                if st.margin_set[2] {
                    tbl.push(("below".into(), bottom.clone()));
                }
            }
            if st.block.iter().any(|(k, v)| k == "breakable" && v == "false") {
                tbl.push(("breakable".into(), "false".into()));
            }
            if !tbl.is_empty() {
                self.w(&format!("#show std.table: it => std.block({}, it)\n", args(&tbl)));
            }
        }

        (cols_var, repeat_var)
    }

    /// Spaltenbreiten & `repeat-header` aus `.klasse table`-Regeln eines Elements ermitteln
    /// (für lexikalisches `#let __pp_table_cols` VOR dem Element-Körper).
    pub(super) fn class_table_vars(&mut self, ctx: &Ctx, classes: &[String]) -> (Option<String>, Option<bool>) {
        if classes.is_empty() {
            return (None, None);
        }
        let fremde = self.scoped_class_elements(ctx);
        let mut cols = None;
        let mut repeat = None;
        for cls in classes {
            for (c, e, decls, path) in &fremde {
                if c == cls && e == "table" {
                    let file = self.file_for(path).unwrap_or_else(|| std::rc::Rc::new(pseudo_file(path)));
                    if let Some(st) = self.compute(&file, decls) {
                        if st.grid_columns.is_some() {
                            cols = st.grid_columns;
                        }
                        if st.repeat_header.is_some() {
                            repeat = st.repeat_header;
                        }
                    }
                }
            }
            for r in &ctx.file.rules {
                if let Selector::ClassElement(c, e) = &r.selector
                    && c == cls
                    && e == "table"
                    && let Some(st) = self.compute(ctx.file, &r.decls)
                {
                    if st.grid_columns.is_some() {
                        cols = st.grid_columns;
                    }
                    if st.repeat_header.is_some() {
                        repeat = st.repeat_header;
                    }
                }
            }
        }
        (cols, repeat)
    }
}

/// Führt zwei `Styled`-Werte eines Tabellen-Selektors in Kaskaden-Reihenfolge zusammen.
pub(super) fn merge_table_styled(dst: &mut Styled, src: &Styled) {
    dst.text.extend(src.text.iter().cloned());
    dst.par.extend(src.par.iter().cloned());
    dst.block.extend(src.block.iter().cloned());
    if src.align.is_some() {
        dst.align = src.align.clone();
    }
    if src.width.is_some() {
        dst.width = src.width.clone();
    }
    if src.height.is_some() {
        dst.height = src.height.clone();
    }
    if src.grid_columns.is_some() {
        dst.grid_columns = src.grid_columns.clone();
    }
    if src.column_align.is_some() {
        dst.column_align = src.column_align.clone();
    }
    if src.repeat_header.is_some() {
        dst.repeat_header = src.repeat_header;
    }
    if let Some(m) = &src.margin {
        let dm = dst.margin.get_or_insert_with(|| ["0pt".into(), "0pt".into(), "0pt".into(), "0pt".into()]);
        for i in 0..4 {
            if src.margin_set[i] {
                dm[i] = m[i].clone();
                dst.margin_set[i] = true;
            }
        }
    }
    if src.center_block {
        dst.center_block = true;
    }
    if src.right_block {
        dst.right_block = true;
    }
    dst.wrappers.extend(src.wrappers.iter().cloned());
}

/// Box-Argumente eines Styles: `above`/`below` gelten nur für Blöcke, `clip` auch für
/// ein Hintergrundbild (sonst ragt es über den Rahmen).
pub(super) fn box_dict(st: &Styled, is_block: bool) -> Vec<(String, String)> {
    let mut b = st.block.clone();
    if let Some(w) = &st.width {
        b.push(("width".into(), w.clone()));
    }
    if let Some(h) = &st.height {
        b.push(("height".into(), h.clone()));
    }
    if st.background_image.is_some() && !b.iter().any(|(k, _)| k == "clip") {
        b.push(("clip".into(), "true".into()));
    }
    if is_block {
        // Nur gesetzte Ränder wirken – ein fehlendes `margin-bottom` darf die Gegenseite
        // nicht auf `0` ziehen.
        if let Some([t, _, bot, _]) = &st.margin {
            if st.margin_set[0] {
                b.push(("above".into(), t.clone()));
            }
            if st.margin_set[2] {
                b.push(("below".into(), bot.clone()));
            }
        }
    } else {
        b.retain(|(k, _)| k != "breakable");
    }
    b
}

/// Seitenränder eines Styles: `(oben, rechts, unten, links)`; nicht gesetzte Seiten sind `0pt`.
pub(super) fn margin_sides(st: &Styled) -> (Option<String>, String, Option<String>, String) {
    match &st.margin {
        Some([t, r, b, l]) => (
            st.margin_set[0].then(|| t.clone()),
            if st.margin_set[1] { r.clone() } else { "0pt".into() },
            st.margin_set[2].then(|| b.clone()),
            if st.margin_set[3] { l.clone() } else { "0pt".into() },
        ),
        None => (None, "0pt".into(), None, "0pt".into()),
    }
}

/// Layout-Wirkung einer Klasse über die Basis legen. Das `style`-Attribut (Basis) hat
/// Vorrang wie in der Kaskade – gesetzte Basiswerte bleiben also stehen.
pub(super) fn merge_layout(base: &Styled, cls: &Styled) -> Styled {
    let mut s = base.clone();
    if cls.display_set && !base.display_set {
        s.display = cls.display.clone();
        s.display_set = true;
    }
    if base.grid_columns.is_none() && cls.grid_columns.is_some() {
        s.grid_columns = cls.grid_columns.clone();
    }
    if base.grid_rows.is_none() && cls.grid_rows.is_some() {
        s.grid_rows = cls.grid_rows.clone();
    }
    if base.row_gap.is_none() && cls.row_gap.is_some() {
        s.row_gap = cls.row_gap.clone();
    }
    if base.col_gap.is_none() && cls.col_gap.is_some() {
        s.col_gap = cls.col_gap.clone();
    }
    if base.justify.is_none() && cls.justify.is_some() {
        s.justify = cls.justify.clone();
    }
    if base.align_items.is_none() && cls.align_items.is_some() {
        s.align_items = cls.align_items.clone();
    }
    s.flex_column |= cls.flex_column;
    s.flex_wrap |= cls.flex_wrap;
    s.pre_line |= cls.pre_line;
    if base.columns.is_none() && cls.columns.is_some() {
        s.columns = cls.columns.clone();
    }
    if base.break_before.is_none() && cls.break_before.is_some() {
        s.break_before = cls.break_before.clone();
    }
    if base.break_after.is_none() && cls.break_after.is_some() {
        s.break_after = cls.break_after.clone();
    }
    if base.max_width.is_none() && cls.max_width.is_some() {
        s.max_width = cls.max_width.clone();
    }
    if base.max_height.is_none() && cls.max_height.is_some() {
        s.max_height = cls.max_height.clone();
    }
    s
}

/// Wirken zwei Styles gleich aufs Layout? Dann genügt eine Variante im erzeugten Code.
pub(super) fn same_layout(a: &Styled, b: &Styled) -> bool {
    a.display == b.display
        && a.grid_columns == b.grid_columns
        && a.grid_rows == b.grid_rows
        && a.row_gap == b.row_gap
        && a.col_gap == b.col_gap
        && a.justify == b.justify
        && a.align_items == b.align_items
        && a.flex_column == b.flex_column
        && a.flex_wrap == b.flex_wrap
        && a.pre_line == b.pre_line
        && a.columns == b.columns
        && a.break_before == b.break_before
        && a.break_after == b.break_after
        && a.max_width == b.max_width
        && a.max_height == b.max_height
}

/// Layout-Varianten eines Elements: je dynamischer Klasse mit eigener Layout-Wirkung eine,
/// in umgekehrter Kaskaden-Reihenfolge (die zuletzt passende Klasse gewinnt), die Basis zuletzt.
/// Aufeinanderfolgende Klassen mit identischem Layout werden zu einer `or`-Bedingung zusammengefasst,
/// ohne die Kaskadenreihenfolge gegenüber dazwischenliegenden Layouts zu verändern.
pub(super) fn layout_variants(s: &Styled, dyn_class: Option<&DynClass>) -> Vec<(Vec<String>, Styled)> {
    let mut out: Vec<(Vec<String>, Styled)> = vec![];
    if let Some(dy) = dyn_class {
        for (name, st) in dy.rules.iter().rev() {
            let st = merge_layout(s, st);
            if let Some((names, prev)) = out.last_mut()
                && same_layout(prev, &st)
            {
                names.push(name.clone());
                continue;
            }
            out.push((vec![name.clone()], st));
        }
        // Nachgestellte Varianten mit Basis-Layout fallen ohnehin ins abschließende `else`.
        while out.last().is_some_and(|(_, st)| same_layout(st, s)) {
            out.pop();
        }
    }
    out.push((vec![], s.clone()));
    out
}
