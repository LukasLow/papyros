//! Inlines und Items: Text, Betonung, Links, Bilder, Zitate, Fußnoten, `{#if}`/`{#each}`.

use super::*;
use super::util::{escape, typst_ident_ok};

impl<'a> Gen<'a> {
    pub(super) fn inlines(&mut self, ctx: &Ctx, inlines: &[Inline], at_start: bool) {
        let mut start = at_start;
        for i in inlines {
            self.inline(ctx, i, start);
            start = matches!(i, Inline::LineBreak) || (matches!(i, Inline::SoftBreak) && ctx.pre_line);
        }
    }
    pub(super) fn inline(&mut self, ctx: &Ctx, i: &Inline, at_start: bool) {
        match i {
            Inline::Text(t) => {
                let e = escape(t, at_start);
                self.w(&e);
            }
            Inline::Strong(b) => {
                self.w("#std.strong[");
                self.inlines(ctx, b, true);
                self.w("];");
            }
            Inline::Emph(b) => {
                self.w("#std.emph[");
                self.inlines(ctx, b, true);
                self.w("];");
            }
            Inline::Strike(b) => {
                self.w("#std.strike[");
                self.inlines(ctx, b, true);
                self.w("];");
            }
            Inline::Code(c) => self.w(&format!("#std.raw({});", quote(c))),
            Inline::Math(m) => {
                if !self.security.allow_math_code && !is_std_path(&ctx.file.path) && math_has_code(m) {
                    let line = self.marks.last().map_or(0, |(_, _, l)| *l);
                    self.errors.push(
                        Diagnostic::error("Typst code (`#...`) inside math blocks is disabled by security policy")
                            .at(&ctx.file.path, line)
                            .hint("escape literal `#` as `\\#` or enable `allow_math_code`"),
                    );
                    return;
                }
                self.w(&format!("${m}$"));
            }
            Inline::Link { url, body } => {
                self.w(&format!("#std.link({})[", quote(url)));
                self.inlines(ctx, body, true);
                self.w("];");
            }
            Inline::Image { src, alt, width, line } => {
                let path = self.resolve_path(ctx.file, *line, src);
                let mut a = format!("{path}, alt: {}", quote(alt));
                if let Some(w) = width {
                    match css::length(w) {
                        Ok(l) => a.push_str(&format!(", width: {l}")),
                        Err(e) => self.err(ctx.file, *line, e),
                    }
                }
                self.w(&format!("#std.box(std.image({a}));"));
            }
            Inline::Cite(cites) => {
                self.used_cite = true;
                for (key, supp) in cites {
                    match supp {
                        Some(s) => self.w(&format!("#std.cite(std.label({}), supplement: [{}]);", quote(key), escape(s, true))),
                        None => self.w(&format!("#std.cite(std.label({}));", quote(key))),
                    }
                }
            }
            Inline::Ref(label) => self.w(&format!("#std.ref(std.label({}));", quote(label))),
            Inline::Footnote(body) => {
                self.w("#std.footnote[");
                self.inlines(ctx, body, true);
                self.w("];");
            }
            Inline::FootnoteRef { id, line } => {
                let Some((file, body)) = self.footnote_body(ctx, id) else {
                    self.err(ctx.file, *line, format!("footnote [^{id}] has no definition `[^{id}]: ...`"));
                    return;
                };
                // Zyklusschutz: `[^1]: siehe [^1]` würde sonst endlos expandieren.
                let key = (file.path.clone(), id.clone());
                if let Some(start) = self.fn_stack.iter().position(|k| *k == key) {
                    let mut kette: Vec<String> = self.fn_stack[start..].iter().map(|(_, i)| format!("[^{i}]")).collect();
                    kette.push(format!("[^{id}]"));
                    self.err(ctx.file, *line, format!("circular footnote reference: {}", kette.join(" -> ")));
                    return;
                }
                let fctx = Ctx {
                    file: &file,
                    comp: ctx.comp,
                    pre_line: false,
                    in_flex: ctx.in_flex,

                    in_conditional: ctx.in_conditional,
                };
                self.fn_stack.push(key);
                self.w("#std.footnote[");
                self.inlines(&fctx, &body, true);
                self.w("];");
                self.fn_stack.pop();
            }
            Inline::LineBreak => self.w("#std.linebreak();"),
            Inline::SoftBreak => {
                if ctx.pre_line {
                    self.w("#std.linebreak();");
                } else {
                    self.w(" ");
                }
            }
            Inline::Item(item) => self.item(ctx, item, false),
        }
    }
    pub(super) fn item(&mut self, ctx: &Ctx, item: &Item, block: bool) {
        self.item_styled(ctx, item, block, None)
    }
    pub(super) fn item_styled(&mut self, ctx: &Ctx, item: &Item, block: bool, styled: Option<&Styled>) {
        match item {
            Item::Element(el) => {
                self.mark(ctx.file, el.line);
                self.element_markup_styled(ctx, el, styled);
            }
            Item::Expr { expr, line } => {
                self.mark(ctx.file, *line);
                let e = self.expr(ctx.file, *line, expr);
                self.w(&format!("#({e});"));
            }
            Item::Let { name, expr, line } => {
                self.mark(ctx.file, *line);
                if !typst_ident_ok(name) {
                    self.err(ctx.file, *line, format!("invalid identifier `{name}`"));
                    return;
                }
                let e = self.expr(ctx.file, *line, expr);
                self.w(&format!("#let {name} = ({e});"));
            }
            Item::Svg { source, attrs, line } => {
                self.mark(ctx.file, *line);
                self.svg_styled(ctx, source, attrs, *line, block, styled);
            }
            Item::BibPlatzhalter => {
                // Marke statt Text: die Stelle wandert mit dem Puffer mit (Captures,
                // Hoisting) und wird erst am Ende durch den Aufruf ersetzt.
                self.marks.push((self.out.len(), BIB_MARKE.to_string(), 1));
                if block {
                    self.w("\n");
                }
            }
            Item::Raw { code, line } => {
                self.mark(ctx.file, *line);
                if !self.security.allows_typst_in(&ctx.file.path) {
                    self.errors.push(
                        Diagnostic::error("`<typst>` blocks are disabled by security policy")
                            .at(&ctx.file.path, *line)
                            .hint("remove `<typst>` or run with a permissive security policy"),
                    );
                    return;
                }
                self.w(code);
                if block {
                    self.w("\n");
                }
            }
            Item::If { branches, otherwise, line } => {
                self.mark(ctx.file, *line);
                // Im Block greifen Seiten-Einstellungen nicht (Kopf-/Fußzeilen werden gehoistet).
                let inner = ctx.conditional();
                for (i, (cond, body)) in branches.iter().enumerate() {
                    let c = self.expr(ctx.file, *line, cond);
                    if i == 0 {
                        self.w(&format!("#if __pp_truthy({c}) ["));
                    } else {
                        self.w(&format!(" else if __pp_truthy({c}) ["));
                    }
                    self.children(&inner, body, block);
                    self.w("]");
                }
                if let Some(o) = otherwise {
                    self.w(" else [");
                    self.children(&inner, o, block);
                    self.w("]");
                }
                self.w(";");
            }
            Item::Each { list, item: var, index, body, line } => {
                self.mark(ctx.file, *line);
                let l = self.expr(ctx.file, *line, list);
                if !typst_ident_ok(var) || index.as_ref().is_some_and(|i| !typst_ident_ok(i)) {
                    self.err(ctx.file, *line, "invalid variable name in {#each}");
                    return;
                }
                match index {
                    // Lexikalisches Iterationsbudget: verschachtelte Schleifen teilen sich
                    // `__pp_budget` (Produkt der Längen), siehe `SecurityPolicy::max_total_iterations`.
                    Some(i) => self.w(&format!("#{{ let __pp_s = __pp_iter({l}, budget: __pp_budget); let __pp_budget = __pp_split(__pp_budget, __pp_s.len()); for ({i}, {var}) in __pp_s.enumerate() [")),
                    None => self.w(&format!("#{{ let __pp_s = __pp_iter({l}, budget: __pp_budget); let __pp_budget = __pp_split(__pp_budget, __pp_s.len()); for {var} in __pp_s [")),
                }
                self.children(&ctx.conditional(), body, block);
                if block && !body.is_empty() {
                    self.w("\n\n");
                }
                self.w("]};");
            }
        }
    }
}
