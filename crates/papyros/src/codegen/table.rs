//! Zellen: Kinder eines Grid/Flex-Containers als Zellen-Array und die Ausrichtung von Tabellenzellen.

use super::*;
use super::util::typst_ident_ok;

impl<'a> Gen<'a> {
    /// Kinder eines Grid/Flex-Containers als Array-Elemente.
    pub(super) fn cells(&mut self, ctx: &Ctx, children: &[Block]) {
        for child in children {
            // Wie in CSS: in einer Zeile wird jedes Element eine Zelle,
            // zusammenhängender Text dazwischen eine eigene (anonyme) Zelle.
            if let Block::Paragraph { body, line } = child {
                let is_cell_item = |i: &Inline| match i {
                    Inline::Item(it) => matches!(it.as_ref(), Item::Element(_) | Item::If { .. } | Item::Each { .. } | Item::Svg { .. }),
                    _ => false,
                };
                let items = body.iter().filter(|i| is_cell_item(i)).count();
                // Auch ein einzelnes Element/`{#each}`/`{#if}` auspacken: sonst landet eine
                // einzeilige Schleife als eine einzige Zelle im Grid statt als echte Zellen.
                if items > 0 {
                    let mut blocks: Vec<Block> = vec![];
                    let mut run: Vec<Inline> = vec![];
                    let flush = |run: &mut Vec<Inline>, blocks: &mut Vec<Block>| {
                        let meaningful = run.iter().any(|i| !matches!(i, Inline::SoftBreak) && !matches!(i, Inline::Text(t) if t.trim().is_empty()));
                        if meaningful {
                            if let Some(Inline::Text(t)) = run.first_mut() {
                                *t = t.trim_start().to_string();
                            }
                            if let Some(Inline::Text(t)) = run.last_mut() {
                                *t = t.trim_end().to_string();
                            }
                            blocks.push(Block::Paragraph { body: std::mem::take(run), line: *line });
                        }
                        run.clear();
                    };
                    for i in body {
                        if is_cell_item(i) {
                            flush(&mut run, &mut blocks);
                            if let Inline::Item(it) = i {
                                blocks.push(Block::Item(it.clone()));
                            }
                        } else {
                            run.push(i.clone());
                        }
                    }
                    flush(&mut run, &mut blocks);
                    self.cells(ctx, &blocks);
                    continue;
                }
            }
            match child {
                Block::Item(item) => match item.as_ref() {
                    Item::Each { list, item: var, index, body, line } => {
                        self.mark(ctx.file, *line);
                        // Wie in `item()`: Namen müssen gültige Typst-Bezeichner sein.
                        if !typst_ident_ok(var) || index.as_ref().is_some_and(|i| !typst_ident_ok(i)) {
                            self.err(ctx.file, *line, "invalid variable name in {#each}");
                            continue;
                        }
                        let l = self.expr(ctx.file, *line, list);
                        match index {
                            Some(i) => self.w(&format!("..for ({i}, {var}) in __pp_iter({l}).enumerate() {{ ")),
                            None => self.w(&format!("..for {var} in __pp_iter({l}) {{ ")),
                        }
                        self.cell_body(ctx, body);
                        self.w(" }, ");
                    }
                    Item::If { branches, otherwise, line } => {
                        self.mark(ctx.file, *line);
                        self.w("..");
                        for (i, (cond, body)) in branches.iter().enumerate() {
                            let c = self.expr(ctx.file, *line, cond);
                            if i > 0 {
                                self.w(" else ");
                            }
                            self.w(&format!("if __pp_truthy({c}) {{ "));
                            self.cell_body(ctx, body);
                            self.w(" }");
                        }
                        self.w(" else { ");
                        match otherwise {
                            Some(o) => self.cell_body(ctx, o),
                            None => self.w("()"),
                        }
                        self.w(" }, ");
                    }
                    Item::Let { line, .. } => {
                        self.err(ctx.file, *line, "{@let} is not allowed directly inside a grid/flex container – move it before the container");
                    }
                    Item::Element(el) => {
                        // Stil genau einmal auswerten: er entscheidet über `display: none`,
                        // colspan/rowspan und wird an die Ausgabe weitergegeben.
                        let styled = if el.attr("class").is_some() || el.attr("style").is_some() {
                            match self.element_style(ctx, el) {
                                Some(s) => Some(s),
                                None => continue,
                            }
                        } else {
                            None
                        };
                        // `display: none` belegt keine Zelle (sonst entsteht eine Lücke).
                        if styled.as_ref().is_some_and(|s| s.display == Display::None) {
                            continue;
                        }
                        let span = if el.name.eq_ignore_ascii_case("comp") { styled.as_ref() } else { None };
                        let colspan = span.and_then(|s| s.colspan.clone());
                        let rowspan = span.and_then(|s| s.rowspan.clone());
                        if colspan.is_some() || rowspan.is_some() {
                            let mut a = vec![];
                            if let Some(c) = colspan {
                                a.push(format!("colspan: {c}"));
                            }
                            if let Some(r) = rowspan {
                                a.push(format!("rowspan: {r}"));
                            }
                            self.w(&format!("std.grid.cell({})[", a.join(", ")));
                        } else {
                            self.w("[");
                        }
                        self.block_styled(ctx, child, styled.as_ref());
                        self.w("], ");
                    }
                    // Ein <svg> mit `display: none` belegt ebenfalls keine Zelle.
                    Item::Svg { attrs, line, .. } => {
                        let el = Element { name: "svg".into(), attrs: attrs.clone(), children: vec![], self_closing: true, block: false, line: *line };
                        let styled = if el.attr("class").is_some() || el.attr("style").is_some() {
                            match self.element_style(ctx, &el) {
                                Some(s) => Some(s),
                                None => continue,
                            }
                        } else {
                            None
                        };
                        if styled.as_ref().is_some_and(|s| s.display == Display::None) {
                            continue;
                        }
                        self.w("[");
                        self.block_styled(ctx, child, styled.as_ref());
                        self.w("], ");
                    }
                    _ => {
                        self.w("[");
                        self.block(ctx, child);
                        self.w("], ");
                    }
                },
                _ => {
                    self.w("[");
                    self.block(ctx, child);
                    self.w("], ");
                }
            }
        }
    }
    /// Körper eines each/if in einem Container: Lets + Zellen-Array.
    pub(super) fn cell_body(&mut self, ctx: &Ctx, body: &[Block]) {
        for b in body {
            if let Block::Item(item) = b
                && let Item::Let { name, expr, line } = item.as_ref()
            {
                if !typst_ident_ok(name) {
                    self.err(ctx.file, *line, format!("invalid identifier `{name}`"));
                    continue;
                }
                let e = self.expr(ctx.file, *line, expr);
                self.w(&format!("let {name} = ({e}); "));
            }
        }
        self.w("(");
        let cells: Vec<Block> = body.iter().filter(|b| !matches!(b, Block::Item(i) if matches!(i.as_ref(), Item::Let { .. }))).cloned().collect();
        self.cells(ctx, &cells);
        self.w(")");
    }
    /// Ausrichtung einer Tabellenzelle aus der Markdown-Trennzeile. Ohne ausdrückliche
    /// Angabe bleibt die Zelle unangetastet, damit CSS (`td { text-align: … }`) greift.
    pub(super) fn cell_align(&mut self, align: Option<&str>) {
        if let Some(a) = align {
            self.w(&format!("std.table.cell(align: {a})"));
        }
    }
}
