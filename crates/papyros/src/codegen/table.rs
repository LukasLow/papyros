//! Zellen: Kinder eines Grid/Flex-Containers als Zellen-Array und die Ausrichtung von Tabellenzellen.

use super::*;
use super::styling::merge_table_styled;
use super::util::{align_kw, args, pagebreak, pseudo_file, typst_ident_ok, wrap_expr};

impl<'a> Gen<'a> {
    /// Kinder eines Grid/Flex-Containers als Array-Elemente.
    pub(super) fn cells(&mut self, ctx: &Ctx, children: &[Block]) {
        self.cells_inner(ctx, children, None, &mut 0);
    }

    /// Wie [`Self::cells`], markiert aber Kinder in `auto`-Spalten eines Grids mit
    /// `in_flex = true`, damit synthetisches `width: 100%` keine `fr`-Nachbarspalte verdrängt.
    pub(super) fn cells_with_tracks(&mut self, ctx: &Ctx, children: &[Block], auto_tracks: &[bool]) {
        self.cells_inner(ctx, children, Some(auto_tracks), &mut 0);
    }

    fn cells_inner<'b>(&mut self, ctx: &Ctx<'b>, children: &[Block], auto_tracks: Option<&[bool]>, col_idx: &mut usize) {
        let is_auto = |col: usize| -> bool {
            auto_tracks.is_some_and(|tracks| !tracks.is_empty() && tracks[col % tracks.len()])
        };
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
                    self.cells_inner(ctx, &blocks, auto_tracks, col_idx);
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
                            Some(i) => self.w(&format!("..{{ let __pp_s = __pp_iter({l}, budget: __pp_budget); let __pp_budget = __pp_split(__pp_budget, __pp_s.len()); for ({i}, {var}) in __pp_s.enumerate() {{ ")),
                            None => self.w(&format!("..{{ let __pp_s = __pp_iter({l}, budget: __pp_budget); let __pp_budget = __pp_split(__pp_budget, __pp_s.len()); for {var} in __pp_s {{ ")),
                        }
                        self.cell_body(ctx, body);
                        self.w(" } }, ");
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
                            if let Some(ref c) = colspan {
                                a.push(format!("colspan: {c}"));
                            }
                            if let Some(ref r) = rowspan {
                                a.push(format!("rowspan: {r}"));
                            }
                            self.w(&format!("std.grid.cell({})[", a.join(", ")));
                        } else {
                            self.w("[");
                        }
                        let cctx = if is_auto(*col_idx) { Ctx { in_flex: true, ..*ctx } } else { *ctx };
                        *col_idx += colspan.as_deref().and_then(|c| c.parse::<usize>().ok()).unwrap_or(1);
                        self.block_styled(&cctx, child, styled.as_ref());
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
                        let cctx = if is_auto(*col_idx) { Ctx { in_flex: true, ..*ctx } } else { *ctx };
                        *col_idx += 1;
                        self.w("[");
                        self.block_styled(&cctx, child, styled.as_ref());
                        self.w("], ");
                    }
                    _ => {
                        let cctx = if is_auto(*col_idx) { Ctx { in_flex: true, ..*ctx } } else { *ctx };
                        *col_idx += 1;
                        self.w("[");
                        self.block(&cctx, child);
                        self.w("], ");
                    }
                },
                _ => {
                    let cctx = if is_auto(*col_idx) { Ctx { in_flex: true, ..*ctx } } else { *ctx };
                    *col_idx += 1;
                    self.w("[");
                    self.block(&cctx, child);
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

    /// Natives `<table>`-Element mit `<thead>`, `<tbody>`, `<tfoot>`, `<tr>`, `<th>`, `<td>`,
    /// `{#each}`/`{#if}`/`{@let}`, `colspan`/`rowspan`, wiederholten Köpfen und Scoped-CSS.
    pub(super) fn html_table(&mut self, ctx: &Ctx, el: &Element, pre: Option<&Styled>) {
        let Some(mut tbl_s) = self.style_of(ctx, el, pre) else { return };
        if tbl_s.display == Display::None {
            return;
        }

        // Scoped Klassen-Nachfahren-Regeln für diese `<table>` (`.cls th`, `.cls td`, `.cls tr:even`, …)
        let classes: Vec<String> = el.attr_str("class").map(|c| c.split_whitespace().map(str::to_string).collect()).unwrap_or_default();
        let mut cls_th = Styled::default();
        let mut cls_td = Styled::default();
        let mut cls_even = Styled::default();
        let mut cls_odd = Styled::default();
        let mut has_cls_th = false;
        let mut has_cls_td = false;
        let mut has_cls_even = false;
        let mut has_cls_odd = false;

        if !classes.is_empty() {
            let fremde = self.scoped_class_elements(ctx);
            let mut tbl_extra = Styled::default();
            let mut has_tbl_extra = false;
            let mut apply = |g: &mut Gen, file: &PprFile, elem: &str, decls: &[css::Decl]| {
                if let Some(st) = g.compute(file, decls) {
                    match elem {
                        "table" => {
                            merge_table_styled(&mut tbl_extra, &st);
                            has_tbl_extra = true;
                        }
                        "th" | "thead" => {
                            merge_table_styled(&mut cls_th, &st);
                            has_cls_th = true;
                        }
                        "td" | "tbody" | "tr" | "tfoot" => {
                            merge_table_styled(&mut cls_td, &st);
                            has_cls_td = true;
                        }
                        "tr:even" => {
                            merge_table_styled(&mut cls_even, &st);
                            has_cls_even = true;
                        }
                        "tr:odd" => {
                            merge_table_styled(&mut cls_odd, &st);
                            has_cls_odd = true;
                        }
                        _ => {}
                    }
                }
            };
            for cls in &classes {
                for (c, e, decls, path) in &fremde {
                    if c == cls {
                        let file = self.file_for(path).unwrap_or_else(|| std::rc::Rc::new(pseudo_file(path)));
                        apply(self, &file, e, decls);
                    }
                }
                for r in &ctx.file.rules {
                    if let Selector::ClassElement(c, e) = &r.selector
                        && c == cls
                    {
                        apply(self, ctx.file, e, &r.decls);
                    }
                }
            }
            if has_tbl_extra {
                // Direkte Regeln auf `<table>` (`class`/`style`) schlagen `.cls table`.
                let direct = tbl_s;
                tbl_s = tbl_extra;
                merge_table_styled(&mut tbl_s, &direct);
            }
        }

        // Kopfzeilen-Anzahl für `(x, y) => ...`-Regeln bestimmen
        let header_rows = count_thead_rows(&el.children);

        // Spaltenbreiten ermitteln: 1. `table-columns`/`grid-template-columns`, 2. Zell-`width` der ersten Zeile, 3. Spaltenzahl (statisch oder dynamisch bei `{#each}`/`{#if}` in `<tr>`)
        let cols_expr = if let Some(c) = &tbl_s.grid_columns {
            c.clone()
        } else {
            let inferred = self.infer_table_columns(ctx, &el.children);
            inferred.unwrap_or_else(|| {
                let count = self.first_row_cols_expr(ctx, &el.children);
                format!("if __pp_table_cols != none {{ __pp_table_cols }} else {{ {count} }}")
            })
        };

        let block_val = |s: &Styled, key: &str| -> Option<String> {
            s.block.iter().rev().find(|(k, _)| k == key).map(|(_, v)| v.clone())
        };

        let mut tbl_args: Vec<(String, String)> = vec![("columns".into(), cols_expr)];

        // stroke
        let tbl_st = block_val(&tbl_s, "stroke");
        let th_st = if has_cls_th { block_val(&cls_th, "stroke") } else { None };
        let td_st = if has_cls_td { block_val(&cls_td, "stroke") } else { None };
        if (th_st.is_some() && header_rows > 0) || td_st.is_some() {
            if header_rows == 0 {
                if let Some(yn) = td_st.or(tbl_st) {
                    tbl_args.push(("stroke".into(), yn));
                }
            } else {
                let y0 = th_st.or_else(|| tbl_st.clone()).unwrap_or_else(|| "none".into());
                let yn = td_st.or(tbl_st).unwrap_or_else(|| "none".into());
                tbl_args.push(("stroke".into(), format!("(x, y) => if y < {header_rows} {{ {y0} }} else {{ {yn} }}")));
            }
        } else if let Some(st) = tbl_st {
            tbl_args.push(("stroke".into(), st));
        }

        // inset
        let tbl_in = block_val(&tbl_s, "inset");
        let th_in = if has_cls_th { block_val(&cls_th, "inset") } else { None };
        let td_in = if has_cls_td { block_val(&cls_td, "inset") } else { None };
        if (th_in.is_some() && header_rows > 0) || td_in.is_some() {
            let fallback = tbl_in.unwrap_or_else(|| "5pt".into());
            if header_rows == 0 {
                tbl_args.push(("inset".into(), td_in.unwrap_or(fallback)));
            } else {
                let y0 = th_in.unwrap_or_else(|| fallback.clone());
                let yn = td_in.unwrap_or(fallback);
                tbl_args.push(("inset".into(), format!("(x, y) => if y < {header_rows} {{ {y0} }} else {{ {yn} }}")));
            }
        } else if let Some(ins) = tbl_in {
            tbl_args.push(("inset".into(), ins));
        }

        // fill (inkl. Zebra-Streifen)
        let tbl_fl = block_val(&tbl_s, "fill");
        let th_fl = if has_cls_th { block_val(&cls_th, "fill") } else { None };
        let td_fl = if has_cls_td { block_val(&cls_td, "fill") } else { None };
        let even_fl = if has_cls_even { block_val(&cls_even, "fill") } else { None };
        let odd_fl = if has_cls_odd { block_val(&cls_odd, "fill") } else { None };
        if even_fl.is_some() || odd_fl.is_some() {
            let y0 = th_fl.or_else(|| tbl_fl.clone()).unwrap_or_else(|| "none".into());
            let body_def = td_fl.or(tbl_fl).unwrap_or_else(|| "none".into());
            let ev = even_fl.unwrap_or_else(|| body_def.clone());
            let od = odd_fl.unwrap_or(body_def);
            if header_rows == 0 {
                tbl_args.push((
                    "fill".into(),
                    format!("(x, y) => if std.calc.rem(y, 2) == 1 {{ {ev} }} else {{ {od} }}"),
                ));
            } else {
                tbl_args.push((
                    "fill".into(),
                    format!("(x, y) => if y < {header_rows} {{ {y0} }} else if std.calc.rem(y - {header_rows}, 2) == 1 {{ {ev} }} else {{ {od} }}"),
                ));
            }
        } else if (th_fl.is_some() && header_rows > 0) || td_fl.is_some() {
            if header_rows == 0 {
                if let Some(yn) = td_fl.or(tbl_fl) {
                    tbl_args.push(("fill".into(), yn));
                }
            } else {
                let y0 = th_fl.or_else(|| tbl_fl.clone()).unwrap_or_else(|| "none".into());
                let yn = td_fl.or(tbl_fl).unwrap_or_else(|| "none".into());
                tbl_args.push(("fill".into(), format!("(x, y) => if y < {header_rows} {{ {y0} }} else {{ {yn} }}")));
            }
        } else if let Some(fl) = tbl_fl {
            tbl_args.push(("fill".into(), fl));
        }

        // align
        let th_al = if has_cls_th { cls_th.align.as_deref().map(align_kw) } else { None };
        let td_al = if has_cls_td { cls_td.align.as_deref().map(align_kw) } else { None };
        let tbl_al = tbl_s.align.as_deref().map(align_kw);
        if let Some(col_al) = &tbl_s.column_align {
            if let (Some(y0), true) = (th_al, header_rows > 0) {
                tbl_args.push(("align".into(), format!("(x, y) => if y < {header_rows} {{ {y0} }} else {{ {col_al}.at(x, default: auto) }}")));
            } else {
                tbl_args.push(("align".into(), col_al.clone()));
            }
        } else if (th_al.is_some() && header_rows > 0) || td_al.is_some() {
            if header_rows == 0 {
                if let Some(yn) = td_al.or(tbl_al) {
                    tbl_args.push(("align".into(), yn));
                }
            } else {
                let y0 = th_al.or_else(|| tbl_al.clone()).unwrap_or_else(|| "auto".into());
                let yn = td_al.or(tbl_al).unwrap_or_else(|| "auto".into());
                tbl_args.push(("align".into(), format!("(x, y) => if y < {header_rows} {{ {y0} }} else {{ {yn} }}")));
            }
        } else if let Some(al) = tbl_al {
            tbl_args.push(("align".into(), al));
        }

        // gutter (optional via column-gap / row-gap)
        if let Some(cg) = &tbl_s.col_gap {
            tbl_args.push(("column-gutter".into(), cg.clone()));
        }
        if let Some(rg) = &tbl_s.row_gap {
            tbl_args.push(("row-gutter".into(), rg.clone()));
        }

        let default_repeat = match tbl_s.repeat_header {
            Some(true) => "true".to_string(),
            Some(false) => "false".to_string(),
            None => "__pp_table_repeat".to_string(),
        };

        let cls_th_opt = has_cls_th.then_some(&cls_th);
        let cls_td_opt = has_cls_td.then_some(&cls_td);

        self.w("#{\n");
        // Führende `{@let}`-Deklarationen vor `std.table(...)` ziehen.
        let mut body_children = vec![];
        for child in &el.children {
            if let Block::Item(item) = child
                && let Item::Let { name, expr, line } = item.as_ref()
            {
                if !typst_ident_ok(name) {
                    self.err(ctx.file, *line, format!("invalid identifier `{name}`"));
                } else {
                    let e = self.expr(ctx.file, *line, expr);
                    self.w(&format!("let {name} = ({e});\n"));
                }
            } else {
                body_children.push(child.clone());
            }
        }

        self.w(&format!("let __items = ("));
        self.table_sections(ctx, &body_children, &default_repeat, cls_th_opt, cls_td_opt);
        self.w(")\n");
        self.w(&format!("let c = std.table({}, ..__items)\n", args(&tbl_args)));

        if !tbl_s.text.is_empty() {
            self.w(&format!("c = [#set std.text({}); #c]\n", args(&tbl_s.text)));
        }

        // Äußerer Block für width, height, max-width, margin, break-inside: avoid
        let mut wrap = vec![];
        if let Some(w) = &tbl_s.width {
            wrap.push(("width".into(), w.clone()));
        }
        if let Some(h) = &tbl_s.height {
            wrap.push(("height".into(), h.clone()));
        }
        if let Some([t, _, b, _]) = &tbl_s.margin {
            if tbl_s.margin_set[0] {
                wrap.push(("above".into(), t.clone()));
            }
            if tbl_s.margin_set[2] {
                wrap.push(("below".into(), b.clone()));
            }
        }
        if tbl_s.block.iter().any(|(k, v)| k == "breakable" && v == "false") {
            wrap.push(("breakable".into(), "false".into()));
        }
        if !wrap.is_empty() {
            self.w(&format!("c = std.block({}, c)\n", args(&wrap)));
        }
        if tbl_s.right_block {
            self.w("c = std.align(std.right, c)\n");
        } else if tbl_s.center_block {
            self.w("c = std.align(std.center, c)\n");
        }
        if let Some(pos) = &tbl_s.position {
            self.place(ctx, el, pos);
        }
        if let Some(b) = &tbl_s.break_before {
            self.w(&format!("c = {{ {}; c }}\n", pagebreak(b)));
        }
        if let Some(b) = &tbl_s.break_after {
            self.w(&format!("c = {{ c; {} }}\n", pagebreak(b)));
        }
        self.w("c\n};");
    }

    /// Spaltenbreiten aus `width` der `<th>`/`<td>`-Zellen der ersten Zeile ableiten (falls mindestens eine gesetzt ist).
    fn infer_table_columns(&mut self, ctx: &Ctx, children: &[Block]) -> Option<String> {
        let first_tr = find_first_tr(children)?;
        if row_has_dynamic_cells(&first_tr.children) {
            return None;
        }
        let cells = collect_direct_cells(&first_tr.children);
        if cells.is_empty() {
            return None;
        }
        let mut any_width = false;
        let mut tracks = vec![];
        for cell in cells {
            let span = static_span(cell, "colspan").unwrap_or(1);
            let w = self.style_of(ctx, cell, None).and_then(|s| s.width);
            if w.is_some() {
                any_width = true;
            }
            let track = w.unwrap_or_else(|| "auto".into());
            tracks.push(track);
            for _ in 1..span {
                tracks.push("auto".into());
            }
        }
        if !any_width {
            return None;
        }
        if tracks.len() == 1 {
            Some(format!("({},)", tracks[0]))
        } else {
            Some(format!("({})", tracks.join(", ")))
        }
    }

    /// Kinder von `<table>` (`<thead>`, `<tbody>`, `<tfoot>`, `<tr>`, `{#each}`, `{#if}`) ausgeben.
    fn table_sections(
        &mut self,
        ctx: &Ctx,
        blocks: &[Block],
        default_repeat: &str,
        cls_th: Option<&Styled>,
        cls_td: Option<&Styled>,
    ) {
        for b in unwrap_inline_table_blocks(blocks) {
            match b {
                Block::Item(item) => match item.as_ref() {
                    Item::Element(el) => match el.name.to_ascii_lowercase().as_str() {
                        "thead" => {
                            let rep = self.table_repeat_attr(ctx, el, default_repeat);
                            self.w(&format!("std.table.header(repeat: {rep}, "));
                            self.table_rows(ctx, &el.children, cls_th, cls_td, true);
                            self.w("), ");
                        }
                        "tfoot" => {
                            let rep = self.table_repeat_attr(ctx, el, "false");
                            self.w(&format!("std.table.footer(repeat: {rep}, "));
                            self.table_rows(ctx, &el.children, cls_th, cls_td, false);
                            self.w("), ");
                        }
                        "tbody" => {
                            self.table_rows(ctx, &el.children, cls_th, cls_td, false);
                        }
                        "tr" => {
                            self.table_row(ctx, el, cls_th, cls_td, false);
                        }
                        other => {
                            self.err(ctx.file, el.line, format!("<{other}> is not allowed directly inside <table> (expected <thead>, <tbody>, <tfoot>, or <tr>)"));
                        }
                    },
                    Item::Each { list, item: var, index, body, line } => {
                        self.mark(ctx.file, *line);
                        if !typst_ident_ok(var) || index.as_ref().is_some_and(|i| !typst_ident_ok(i)) {
                            self.err(ctx.file, *line, "invalid variable name in {#each}");
                            continue;
                        }
                        let l = self.expr(ctx.file, *line, list);
                        let inner_ctx = ctx.conditional();
                        match index {
                            Some(i) => self.w(&format!("..{{ let __pp_s = __pp_iter({l}, budget: __pp_budget); let __pp_budget = __pp_split(__pp_budget, __pp_s.len()); for ({i}, {var}) in __pp_s.enumerate() {{ ")),
                            None => self.w(&format!("..{{ let __pp_s = __pp_iter({l}, budget: __pp_budget); let __pp_budget = __pp_split(__pp_budget, __pp_s.len()); for {var} in __pp_s {{ ")),
                        }
                        self.table_branch_body(&inner_ctx, body, default_repeat, cls_th, cls_td, false, true);
                        self.w(" } }, ");
                    }
                    Item::If { branches, otherwise, line } => {
                        self.mark(ctx.file, *line);
                        let inner_ctx = ctx.conditional();
                        self.w("..");
                        for (i, (cond, body)) in branches.iter().enumerate() {
                            let c = self.expr(ctx.file, *line, cond);
                            if i > 0 {
                                self.w(" else ");
                            }
                            self.w(&format!("if __pp_truthy({c}) {{ "));
                            self.table_branch_body(&inner_ctx, body, default_repeat, cls_th, cls_td, false, true);
                            self.w(" }");
                        }
                        self.w(" else { ");
                        match otherwise {
                            Some(o) => self.table_branch_body(&inner_ctx, o, default_repeat, cls_th, cls_td, false, true),
                            None => self.w("()"),
                        }
                        self.w(" }, ");
                    }
                    Item::Let { line, .. } => {
                        self.err(ctx.file, *line, "{@let} inside <table> must come before rows or inside {#each}/{#if}");
                    }
                    _ => {}
                },
                _ => {}
            }
        }
    }

    /// Zeilen (`<tr>`, `{#each}`, `{#if}`) innerhalb von `<thead>`/`<tbody>`/`<tfoot>` ausgeben.
    fn table_rows(
        &mut self,
        ctx: &Ctx,
        blocks: &[Block],
        cls_th: Option<&Styled>,
        cls_td: Option<&Styled>,
        in_thead: bool,
    ) {
        for b in unwrap_inline_table_blocks(blocks) {
            if let Block::Item(item) = b {
                match item.as_ref() {
                    Item::Element(el) => match el.name.to_ascii_lowercase().as_str() {
                        "tr" => self.table_row(ctx, el, cls_th, cls_td, in_thead),
                        "th" | "td" => self.table_cell(ctx, el, None, cls_th, cls_td, in_thead),
                        other => self.err(ctx.file, el.line, format!("<{other}> is not allowed here (expected <tr>)")),
                    },
                    Item::Each { list, item: var, index, body, line } => {
                        self.mark(ctx.file, *line);
                        if !typst_ident_ok(var) || index.as_ref().is_some_and(|i| !typst_ident_ok(i)) {
                            self.err(ctx.file, *line, "invalid variable name in {#each}");
                            continue;
                        }
                        let l = self.expr(ctx.file, *line, list);
                        let inner_ctx = ctx.conditional();
                        match index {
                            Some(i) => self.w(&format!("..{{ let __pp_s = __pp_iter({l}, budget: __pp_budget); let __pp_budget = __pp_split(__pp_budget, __pp_s.len()); for ({i}, {var}) in __pp_s.enumerate() {{ ")),
                            None => self.w(&format!("..{{ let __pp_s = __pp_iter({l}, budget: __pp_budget); let __pp_budget = __pp_split(__pp_budget, __pp_s.len()); for {var} in __pp_s {{ ")),
                        }
                        self.table_branch_body(&inner_ctx, body, "true", cls_th, cls_td, in_thead, false);
                        self.w(" } }, ");
                    }
                    Item::If { branches, otherwise, line } => {
                        self.mark(ctx.file, *line);
                        let inner_ctx = ctx.conditional();
                        self.w("..");
                        for (i, (cond, body)) in branches.iter().enumerate() {
                            let c = self.expr(ctx.file, *line, cond);
                            if i > 0 {
                                self.w(" else ");
                            }
                            self.w(&format!("if __pp_truthy({c}) {{ "));
                            self.table_branch_body(&inner_ctx, body, "true", cls_th, cls_td, in_thead, false);
                            self.w(" }");
                        }
                        self.w(" else { ");
                        match otherwise {
                            Some(o) => self.table_branch_body(&inner_ctx, o, "true", cls_th, cls_td, in_thead, false),
                            None => self.w("()"),
                        }
                        self.w(" }, ");
                    }
                    Item::Let { line, .. } => {
                        self.err(ctx.file, *line, "{@let} must be placed inside {#each}/{#if} or at the top of <table>");
                    }
                    _ => {}
                }
            }
        }
    }

    fn table_branch_body(
        &mut self,
        ctx: &Ctx,
        body: &[Block],
        default_repeat: &str,
        cls_th: Option<&Styled>,
        cls_td: Option<&Styled>,
        in_thead: bool,
        allow_sections: bool,
    ) {
        let mut rest = vec![];
        for b in body {
            if let Block::Item(item) = b
                && let Item::Let { name, expr, line } = item.as_ref()
            {
                if !typst_ident_ok(name) {
                    self.err(ctx.file, *line, format!("invalid identifier `{name}`"));
                } else {
                    let e = self.expr(ctx.file, *line, expr);
                    self.w(&format!("let {name} = ({e}); "));
                }
            } else {
                rest.push(b.clone());
            }
        }
        self.w("(");
        if allow_sections {
            self.table_sections(ctx, &rest, default_repeat, cls_th, cls_td);
        } else {
            self.table_rows(ctx, &rest, cls_th, cls_td, in_thead);
        }
        self.w(")");
    }

    /// Eine `<tr>`-Zeile: wertet optionales Zeilen-Styling aus und gibt alle `<th>`/`<td>`-Zellen aus.
    fn table_row(
        &mut self,
        ctx: &Ctx,
        tr: &Element,
        cls_th: Option<&Styled>,
        cls_td: Option<&Styled>,
        in_thead: bool,
    ) {
        let tr_styled = if tr.attr("class").is_some() || tr.attr("style").is_some() {
            let Some(st) = self.element_style(ctx, tr) else { return };
            if st.display == Display::None {
                return;
            }
            Some(st)
        } else {
            None
        };
        self.table_row_cells(ctx, &tr.children, tr_styled.as_ref(), cls_th, cls_td, in_thead);
    }

    fn table_row_cells(
        &mut self,
        ctx: &Ctx,
        blocks: &[Block],
        tr_styled: Option<&Styled>,
        cls_th: Option<&Styled>,
        cls_td: Option<&Styled>,
        in_thead: bool,
    ) {
        for b in unwrap_inline_table_blocks(blocks) {
            if let Block::Item(item) = b {
                match item.as_ref() {
                    Item::Element(el) => match el.name.to_ascii_lowercase().as_str() {
                        "th" | "td" => self.table_cell(ctx, el, tr_styled, cls_th, cls_td, in_thead),
                        other => self.err(ctx.file, el.line, format!("<{other}> is not allowed directly inside <tr> (expected <th> or <td>)")),
                    },
                    Item::Each { list, item: var, index, body, line } => {
                        self.mark(ctx.file, *line);
                        if !typst_ident_ok(var) || index.as_ref().is_some_and(|i| !typst_ident_ok(i)) {
                            self.err(ctx.file, *line, "invalid variable name in {#each}");
                            continue;
                        }
                        let l = self.expr(ctx.file, *line, list);
                        let inner_ctx = ctx.conditional();
                        match index {
                            Some(i) => self.w(&format!("..{{ let __pp_s = __pp_iter({l}, budget: __pp_budget); let __pp_budget = __pp_split(__pp_budget, __pp_s.len()); for ({i}, {var}) in __pp_s.enumerate() {{ (")),
                            None => self.w(&format!("..{{ let __pp_s = __pp_iter({l}, budget: __pp_budget); let __pp_budget = __pp_split(__pp_budget, __pp_s.len()); for {var} in __pp_s {{ (")),
                        }
                        self.table_row_cells(&inner_ctx, body, tr_styled, cls_th, cls_td, in_thead);
                        self.w(") } }, ");
                    }
                    Item::If { branches, otherwise, line } => {
                        self.mark(ctx.file, *line);
                        let inner_ctx = ctx.conditional();
                        self.w("..");
                        for (i, (cond, body)) in branches.iter().enumerate() {
                            let c = self.expr(ctx.file, *line, cond);
                            if i > 0 {
                                self.w(" else ");
                            }
                            self.w(&format!("if __pp_truthy({c}) {{ ("));
                            self.table_row_cells(&inner_ctx, body, tr_styled, cls_th, cls_td, in_thead);
                            self.w(") }");
                        }
                        self.w(" else { (");
                        if let Some(o) = otherwise {
                            self.table_row_cells(&inner_ctx, o, tr_styled, cls_th, cls_td, in_thead);
                        }
                        self.w(") }, ");
                    }
                    _ => {}
                }
            }
        }
    }

    /// Eine `<th>`- oder `<td>`-Zelle als `std.table.cell(...)[...]` (oder `[...]`) ausgeben.
    fn table_cell(
        &mut self,
        ctx: &Ctx,
        el: &Element,
        tr_styled: Option<&Styled>,
        cls_th: Option<&Styled>,
        cls_td: Option<&Styled>,
        in_thead: bool,
    ) {
        let is_th = el.name.eq_ignore_ascii_case("th");
        let cell_own = if el.attr("class").is_some() || el.attr("style").is_some() {
            let Some(st) = self.element_style(ctx, el) else { return };
            if st.display == Display::None {
                return;
            }
            Some(st)
        } else {
            None
        };

        // Kaskade für Zell-Textstile: `.cls th/td` → `<tr>` → `<th>`/`<td>`
        let mut eff = Styled::default();
        let scoped_cell = if is_th { cls_th } else { cls_td };
        if let Some(sc) = scoped_cell {
            eff.text.extend(sc.text.iter().cloned());
            eff.wrappers.extend(sc.wrappers.iter().cloned());
            // Bei `<th>` außerhalb von `<thead>` (z. B. Zeilenkopf) auch `stroke`/`inset`/`fill`/`align` aus `.cls th`
            if is_th && !in_thead {
                eff.block.extend(sc.block.iter().cloned());
                if sc.align.is_some() {
                    eff.align = sc.align.clone();
                }
            }
        }
        if let Some(tr) = tr_styled {
            merge_table_styled(&mut eff, tr);
        }
        if let Some(own) = &cell_own {
            merge_table_styled(&mut eff, own);
        }

        let mut cargs: Vec<(String, String)> = vec![];
        if let Some(cs) = self.table_span_attr(ctx, el, "colspan") {
            cargs.push(("colspan".into(), cs));
        }
        if let Some(rs) = self.table_span_attr(ctx, el, "rowspan") {
            cargs.push(("rowspan".into(), rs));
        }
        if let Some(a) = &eff.align {
            cargs.push(("align".into(), align_kw(a)));
        }
        let block_val = |key: &str| eff.block.iter().rev().find(|(k, _)| k == key).map(|(_, v)| v.clone());
        if let Some(fl) = block_val("fill") {
            cargs.push(("fill".into(), fl));
        }
        if let Some(st) = block_val("stroke") {
            cargs.push(("stroke".into(), st));
        }
        if let Some(ins) = block_val("inset") {
            cargs.push(("inset".into(), ins));
        }
        if eff.block.iter().any(|(k, v)| k == "breakable" && v == "false") {
            cargs.push(("breakable".into(), "false".into()));
        }

        if !cargs.is_empty() {
            self.w(&format!("std.table.cell({})", args(&cargs)));
        }

        let has_explicit_weight = eff.text.iter().any(|(k, _)| k == "weight");
        let bold_th = is_th && !has_explicit_weight;

        self.w("[");
        if !eff.text.is_empty() {
            self.w(&format!("#set std.text({});", args(&eff.text)));
        }
        if bold_th {
            self.w("#std.strong[");
        }
        let inner_ctx = Ctx { pre_line: eff.pre_line || ctx.pre_line, ..*ctx };
        if eff.wrappers.is_empty() {
            self.children(&inner_ctx, &el.children, el.block);
        } else {
            let (inner_code, inner_marks) = self.capture(|g| {
                g.children(&inner_ctx, &el.children, el.block);
            });
            let mut wrapped = format!("[{inner_code}]");
            for wr in &eff.wrappers {
                wrapped = wrap_expr(wr, &wrapped);
            }
            let base = self.out.len() + 1;
            self.w("#");
            self.w(&wrapped);
            self.w(";");
            for (off, f, l) in inner_marks {
                self.marks.push((base + off, f, l));
            }
        }
        if bold_th {
            self.w("]");
        }
        self.w("], ");
    }

    fn table_span_attr(&mut self, ctx: &Ctx, el: &Element, name: &str) -> Option<String> {
        let a = el.attr(name)?;
        match &a.value {
            AttrValue::Str(s) => match s.trim().parse::<usize>() {
                Ok(n) if n >= 1 => Some(n.to_string()),
                _ => {
                    self.err(ctx.file, a.line, format!("`{name}` expects a positive integer, found \"{s}\""));
                    None
                }
            },
            AttrValue::Expr(e) => {
                let code = self.expr(ctx.file, a.line, e);
                Some(format!("std.int(({code}))"))
            }
            AttrValue::Flag => {
                self.err(ctx.file, a.line, format!("`{name}` requires an integer value"));
                None
            }
        }
    }

    fn table_repeat_attr(&mut self, ctx: &Ctx, el: &Element, default: &str) -> String {
        let Some(a) = el.attr("repeat") else {
            return default.to_string();
        };
        match &a.value {
            AttrValue::Flag => "true".into(),
            AttrValue::Str(s) => match s.trim().to_ascii_lowercase().as_str() {
                "true" | "ja" | "yes" | "1" => "true".into(),
                "false" | "nein" | "no" | "0" => "false".into(),
                _ => {
                    self.err(ctx.file, a.line, format!("`repeat` expects true or false, found \"{s}\""));
                    default.to_string()
                }
            },
            AttrValue::Expr(e) => match e.trim() {
                "true" | "True" | "1" => "true".into(),
                "false" | "False" | "0" => "false".into(),
                _ => {
                    let code = self.expr(ctx.file, a.line, e);
                    format!("__pp_truthy(({code}))")
                }
            },
        }
    }
}

/// Inline-gewrappte Tabellen-Elemente (`<tr><th>A</th><th>B</th></tr>` in einer Zeile)
/// aus `Block::Paragraph` auspacken.
fn unwrap_inline_table_blocks(blocks: &[Block]) -> Vec<Block> {
    let mut out = vec![];
    for b in blocks {
        if let Block::Paragraph { body, .. } = b {
            let has_item = body.iter().any(|i| matches!(i, Inline::Item(_)));
            if has_item {
                for i in body {
                    if let Inline::Item(it) = i {
                        out.push(Block::Item(it.clone()));
                    }
                }
                continue;
            }
        }
        out.push(b.clone());
    }
    out
}

fn count_thead_rows(children: &[Block]) -> usize {
    for b in unwrap_inline_table_blocks(children) {
        if let Block::Item(item) = b
            && let Item::Element(el) = item.as_ref()
            && el.name.eq_ignore_ascii_case("thead")
        {
            return count_trs(&el.children).max(1);
        }
    }
    0
}

fn count_trs(children: &[Block]) -> usize {
    let mut n = 0;
    for b in unwrap_inline_table_blocks(children) {
        if let Block::Item(item) = b
            && let Item::Element(el) = item.as_ref()
            && el.name.eq_ignore_ascii_case("tr")
        {
            n += 1;
        }
    }
    n
}

fn find_first_tr<'a>(children: &'a [Block]) -> Option<&'a Element> {
    for b in children {
        match b {
            Block::Paragraph { body, .. } => {
                for i in body {
                    if let Inline::Item(item) = i
                        && let Some(tr) = find_first_tr_in_item(item)
                    {
                        return Some(tr);
                    }
                }
            }
            Block::Item(item) => {
                if let Some(tr) = find_first_tr_in_item(item) {
                    return Some(tr);
                }
            }
            _ => {}
        }
    }
    None
}

fn find_first_tr_in_item(item: &Item) -> Option<&Element> {
    match item {
        Item::Element(el) => match el.name.to_ascii_lowercase().as_str() {
            "tr" => Some(el),
            "thead" | "tbody" | "tfoot" => find_first_tr(&el.children),
            _ => None,
        },
        Item::Each { body, .. } => find_first_tr(body),
        Item::If { branches, otherwise, .. } => {
            for (_, body) in branches {
                if let Some(tr) = find_first_tr(body) {
                    return Some(tr);
                }
            }
            otherwise.as_deref().and_then(find_first_tr)
        }
        _ => None,
    }
}

fn collect_direct_cells<'a>(children: &'a [Block]) -> Vec<&'a Element> {
    let mut out = vec![];
    for b in children {
        match b {
            Block::Paragraph { body, .. } => {
                for i in body {
                    if let Inline::Item(item) = i
                        && let Item::Element(el) = item.as_ref()
                        && (el.name.eq_ignore_ascii_case("th") || el.name.eq_ignore_ascii_case("td"))
                    {
                        out.push(el);
                    }
                }
            }
            Block::Item(item) => {
                if let Item::Element(el) = item.as_ref()
                    && (el.name.eq_ignore_ascii_case("th") || el.name.eq_ignore_ascii_case("td"))
                {
                    out.push(el);
                }
            }
            _ => {}
        }
    }
    out
}

fn static_span(el: &Element, name: &str) -> Option<usize> {
    el.attr_str(name)?.trim().parse::<usize>().ok().filter(|&n| n >= 1)
}

fn row_has_dynamic_cells(children: &[Block]) -> bool {
    unwrap_inline_table_blocks(children).iter().any(|b| {
        matches!(b, Block::Item(it) if matches!(it.as_ref(), Item::Each { .. } | Item::If { .. }))
    })
}

enum RowCols {
    Static(usize),
    Dynamic(String),
}

struct EnclosingLoop<'a> {
    list: &'a str,
    item: &'a str,
    index: Option<&'a str>,
    line: usize,
}

fn find_first_tr_with_loops<'a>(children: &'a [Block], loops: &mut Vec<EnclosingLoop<'a>>) -> Option<&'a Element> {
    for b in children {
        match b {
            Block::Paragraph { body, .. } => {
                for i in body {
                    if let Inline::Item(item) = i
                        && let Some(tr) = find_first_tr_in_item_with_loops(item, loops)
                    {
                        return Some(tr);
                    }
                }
            }
            Block::Item(item) => {
                if let Some(tr) = find_first_tr_in_item_with_loops(item, loops) {
                    return Some(tr);
                }
            }
            _ => {}
        }
    }
    None
}

fn find_first_tr_in_item_with_loops<'a>(item: &'a Item, loops: &mut Vec<EnclosingLoop<'a>>) -> Option<&'a Element> {
    match item {
        Item::Element(el) => match el.name.to_ascii_lowercase().as_str() {
            "tr" => Some(el),
            "thead" | "tbody" | "tfoot" => find_first_tr_with_loops(&el.children, loops),
            _ => None,
        },
        Item::Each { list, item: var, index, body, line } => {
            loops.push(EnclosingLoop { list, item: var, index: index.as_deref(), line: *line });
            if let Some(tr) = find_first_tr_with_loops(body, loops) {
                return Some(tr);
            }
            loops.pop();
            None
        }
        Item::If { branches, otherwise, .. } => {
            for (_, body) in branches {
                if let Some(tr) = find_first_tr_with_loops(body, loops) {
                    return Some(tr);
                }
            }
            otherwise.as_deref().and_then(|o| find_first_tr_with_loops(o, loops))
        }
        _ => None,
    }
}

impl<'a> Gen<'a> {
    /// Spaltenzahl der ersten `<tr>`-Zeile als Typst-Ausdruck: bei rein statischen Zellen
    /// eine Ganzzahl (`3`), bei `{#each}`/`{#if}` in `<tr>` ein Laufzeitausdruck (mind. 1).
    fn first_row_cols_expr(&mut self, ctx: &Ctx, children: &[Block]) -> String {
        let mut loops = vec![];
        let Some(tr) = find_first_tr_with_loops(children, &mut loops) else {
            return "1".into();
        };
        match self.row_cols_expr(ctx, &tr.children) {
            RowCols::Static(n) => n.max(1).to_string(),
            RowCols::Dynamic(mut expr) => {
                for lp in loops.iter().rev() {
                    if !typst_ident_ok(lp.item) || lp.index.is_some_and(|i| !typst_ident_ok(i)) {
                        return "1".into();
                    }
                    let l = self.expr(ctx.file, lp.line, lp.list);
                    let idx_bind = lp.index.map(|i| format!("let {i} = 0; ")).unwrap_or_default();
                    expr = format!(
                        "{{ let __pp_r = __pp_iter({l}, budget: __pp_budget); if __pp_r.len() == 0 {{ 1 }} else {{ let {} = __pp_r.at(0); {idx_bind}({expr}) }} }}",
                        lp.item
                    );
                }
                format!("std.calc.max(1, {expr})")
            }
        }
    }

    fn row_cols_expr(&mut self, ctx: &Ctx, blocks: &[Block]) -> RowCols {
        let mut stat = 0usize;
        let mut dyns: Vec<String> = vec![];
        for b in unwrap_inline_table_blocks(blocks) {
            let Block::Item(item) = b else { continue };
            match item.as_ref() {
                Item::Element(el) if el.name.eq_ignore_ascii_case("th") || el.name.eq_ignore_ascii_case("td") => {
                    if let Some(AttrValue::Expr(e)) = el.attr("colspan").map(|a| &a.value) {
                        let ce = self.expr(ctx.file, el.line, e);
                        dyns.push(format!("std.calc.max(1, std.int(({ce})))"));
                    } else {
                        stat += static_span(el, "colspan").unwrap_or(1);
                    }
                }
                Item::Each { list, item: var, index, body, line } => {
                    if !typst_ident_ok(var) || index.as_ref().is_some_and(|i| !typst_ident_ok(i)) {
                        continue;
                    }
                    let l = self.expr(ctx.file, *line, list);
                    match self.row_cols_expr(&ctx.conditional(), body) {
                        RowCols::Static(0) => {}
                        RowCols::Static(1) => dyns.push(format!("__pp_iter({l}, budget: __pp_budget).len()")),
                        RowCols::Static(k) => dyns.push(format!("(__pp_iter({l}, budget: __pp_budget).len() * {k})")),
                        RowCols::Dynamic(d) => {
                            let loop_head = match index {
                                Some(i) => format!("for ({i}, {var}) in __pp_s.enumerate()"),
                                None => format!("for {var} in __pp_s"),
                            };
                            dyns.push(format!(
                                "{{ let __pp_s = __pp_iter({l}, budget: __pp_budget); let __pp_n = 0; {loop_head} {{ __pp_n += ({d}) }}; __pp_n }}"
                            ));
                        }
                    }
                }
                Item::If { branches, otherwise, line } => {
                    let mut code = String::new();
                    for (i, (cond, body)) in branches.iter().enumerate() {
                        let c = self.expr(ctx.file, *line, cond);
                        let part = match self.row_cols_expr(&ctx.conditional(), body) {
                            RowCols::Static(n) => n.to_string(),
                            RowCols::Dynamic(d) => d,
                        };
                        if i > 0 {
                            code.push_str(" else ");
                        }
                        code.push_str(&format!("if __pp_truthy({c}) {{ {part} }}"));
                    }
                    let els = match otherwise {
                        Some(o) => match self.row_cols_expr(&ctx.conditional(), o) {
                            RowCols::Static(n) => n.to_string(),
                            RowCols::Dynamic(d) => d,
                        },
                        None => "0".into(),
                    };
                    code.push_str(&format!(" else {{ {els} }}"));
                    dyns.push(format!("({code})"));
                }
                _ => {}
            }
        }
        if dyns.is_empty() {
            RowCols::Static(stat)
        } else {
            if stat > 0 {
                dyns.insert(0, stat.to_string());
            }
            RowCols::Dynamic(dyns.join(" + "))
        }
    }
}
