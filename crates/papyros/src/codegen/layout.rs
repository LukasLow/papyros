//! Layout: Box, Grid, Flex, Hintergrundbilder und `position`.

use super::*;
use super::styling::{box_dict, layout_variants, margin_sides};
use super::util::{align_kw, args, pagebreak, pseudo_file, push_captured, typst_ident_ok, wrap_expr};

impl<'a> Gen<'a> {
    /// Gestylten Container als Typst-Code-Block `{ … }` ausgeben.
    ///
    /// Ein Pfad für `class="…"` und `class={ausdruck}`: bei dynamischen Klassen werden
    /// die Klassen erst zur Laufzeit ausgewertet. Das Layout (`display`, Raster, `columns`,
    /// `max-width`, Umbruch) wählt die zuletzt passende Klasse, alle übrigen Werte werden
    /// zur Laufzeit gemischt – das `style`-Attribut gewinnt dabei wie in der Kaskade.
    pub(super) fn boxed(
        &mut self,
        ctx: &Ctx,
        el: &Element,
        s: &Styled,
        dyn_class: Option<&DynClass>,
        content: &dyn Fn(&mut Gen, &Ctx, bool),
    ) {
        let variants = layout_variants(s, dyn_class);
        if variants.len() == 1 && variants[0].1.display == Display::None {
            // `display: none` – das Element verschwindet ganz (auch bei dynamischer Klasse,
            // dann entscheidet die Bedingung im erzeugten Code).
            self.w("{}");
            return;
        }
        self.w("{\n");
        if let Some(dy) = dyn_class {
            self.w(&format!("let __cls = __pp_str(({})).split(\" \").filter(x => x != \"\")\n", dy.expr));
        }
        if variants.len() == 1 {
            self.boxed_body(ctx, el, s, dyn_class, &variants[0].1, content);
        } else {
            let mut parts = vec![];
            for (cls, layout) in &variants {
                let (code, marks) = self.capture(|g| g.boxed_body(ctx, el, s, dyn_class, layout, content));
                parts.push((cls.clone(), code, marks));
            }
            // Zur Laufzeit gewinnt die zuletzt passende Klasse; die Basis ist das `else`.
            let mut chain = String::new();
            let mut marks = vec![];
            for (i, (classes, code, mk)) in parts.iter().enumerate() {
                let head = if classes.is_empty() {
                    " else {".to_string()
                } else {
                    let cond = classes.iter().map(|c| format!("{} in __cls", quote(c))).collect::<Vec<_>>().join(" or ");
                    if i == 0 { format!("if {cond} {{") } else { format!(" else if {cond} {{") }
                };
                push_captured(&mut chain, &mut marks, &head, &[]);
                push_captured(&mut chain, &mut marks, code, mk);
                chain.push('}');
            }
            self.splice(&format!("{chain}\n"), marks);
        }
        self.w("}");
    }
    /// Körper einer Layout-Variante.
    ///
    /// `s` ist das statisch bekannte Styling, `l` die Layout-Variante aus Basis und
    /// dynamischer Klasse (bei statischen Klassen sind beide gleich).
    pub(super) fn boxed_body(
        &mut self,
        ctx: &Ctx,
        el: &Element,
        s: &Styled,
        dyn_class: Option<&DynClass>,
        l: &Styled,
        content: &dyn Fn(&mut Gen, &Ctx, bool),
    ) {
        let is_block = match l.display {
            Display::Inline => false,
            Display::Block | Display::Grid | Display::Flex => true,
            _ => el.block
                || el.name.eq_ignore_ascii_case("header")
                || el.name.eq_ignore_ascii_case("footer")
                || el.name.eq_ignore_ascii_case("background")
                || el.name.eq_ignore_ascii_case("foreground"),
        };
        let in_flex = ctx.in_flex || (l.display == Display::Flex && !l.flex_column);
        let inner_ctx = Ctx { pre_line: l.pre_line || ctx.pre_line, in_flex, ..*ctx };
        if l.display == Display::None {
            // Dynamische Klasse mit `display: none`: dieser Zweig gibt nichts aus
            // (statisch erkennt `element_markup` das schon vorher).
            return;
        }
        self.warn_flex_wrap(ctx, el, l);
        if let Some(dy) = dyn_class {
            self.dyn_values(s, dy, is_block);
        } else if let Some(cls_str) = el.attr_str("class") {
            let cls_list: Vec<String> = cls_str.split_whitespace().map(str::to_string).collect();
            let (t_cols, t_rep) = self.class_table_vars(ctx, &cls_list);
            if let Some(c) = t_cols {
                self.has_table_cols = true;
                self.w(&format!("let __pp_table_cols = {c}\n"));
            }
            if let Some(r) = t_rep {
                self.w(&format!("let __pp_table_repeat = {r}\n"));
            }
        }
        match l.display {
            // `flex-wrap: wrap`: die Zellen fließen als Boxen und brechen am Zeilenende um
            // (wie inline-Blöcke) – ein Raster mit einer Zeile kann das nicht.
            Display::Flex if l.flex_wrap && !l.flex_column => {
                self.w("let cells = (");
                if self.comps.contains_key(&norm_key(&el.name)) {
                    self.w("[");
                    content(self, &inner_ctx, true);
                    self.w("],");
                } else {
                    self.cells(&inner_ctx, &el.children);
                }
                self.w(")\n");
                let gap = l.col_gap.clone().or_else(|| l.row_gap.clone()).unwrap_or_else(|| "0pt".into());
                self.w("let c = std.block(width: 100%, {\n");
                match l.justify.as_deref() {
                    Some("center") => self.w("set std.align(std.center)\n"),
                    Some("end") => self.w("set std.align(std.right)\n"),
                    _ => {}
                }
                self.w(&format!(
                    "for (__i, __zelle) in cells.enumerate() {{\n  if __i > 0 {{ std.box(width: {gap}) }}\n  std.box(__zelle)\n}}\n"
                ));
                self.w("})\n");
            }
            Display::Grid | Display::Flex => {
                // `{@let}` direkt im Container gilt für alle Zellen und kann im
                // Zellen-Array nicht stehen – deshalb davor hoisten.
                let mut children: Vec<Block> = Vec::with_capacity(el.children.len());
                for child in &el.children {
                    let hoisted = match child {
                        Block::Item(item) => match item.as_ref() {
                            Item::Let { name, expr, line } => {
                                self.mark(ctx.file, *line);
                                if !typst_ident_ok(name) {
                                    self.err(ctx.file, *line, format!("invalid identifier `{name}`"));
                                } else {
                                    let e = self.expr(ctx.file, *line, expr);
                                    self.w(&format!("let {name} = ({e});\n"));
                                }
                                true
                            }
                            _ => false,
                        },
                        _ => false,
                    };
                    if !hoisted {
                        children.push(child.clone());
                    }
                }
                let auto_tracks = if l.display == Display::Grid {
                    let cols = l.grid_columns.as_deref().unwrap_or("(1fr,)");
                    parse_auto_tracks(cols)
                } else {
                    vec![]
                };
                self.w("let cells = (");
                // Eigene Komponenten sind eine Zelle: ihre Kinder sind Slots/Props, keine
                // Grid-Kinder – sonst verschluckt das Raster den Komponentenaufruf ganz.
                if self.comps.contains_key(&norm_key(&el.name)) {
                    self.w("[");
                    content(self, &inner_ctx, true);
                    self.w("],");
                } else if auto_tracks.iter().any(|&a| a) {
                    self.cells_with_tracks(&inner_ctx, &children, &auto_tracks);
                } else {
                    self.cells(&inner_ctx, &children);
                }
                self.w(")\n");
                let gap_c = l.col_gap.clone().unwrap_or_else(|| "0pt".into());
                let gap_r = l.row_gap.clone().unwrap_or_else(|| "0pt".into());
                let align = align_kw(&l.align_items.clone().unwrap_or_else(|| "top".into()));
                if l.display == Display::Grid {
                    let cols = l.grid_columns.clone().unwrap_or_else(|| "(1fr,)".into());
                    let rows = l.grid_rows.as_ref().map(|r| format!("rows: {r}, ")).unwrap_or_default();
                    self.w(&format!(
                        "let c = std.grid(columns: {cols}, {rows}column-gutter: {gap_c}, row-gutter: {gap_r}, align: {align}, ..cells)\n"
                    ));
                } else if l.flex_column {
                    let map = match l.align_items.as_deref() {
                        Some("horizon") => ".map(x => std.align(std.center, x))",
                        Some("bottom") => ".map(x => std.align(std.right, x))",
                        _ => "",
                    };
                    self.w(&format!("let c = std.stack(dir: std.ttb, spacing: {gap_r}, ..cells{map})\n"));
                } else {
                    // `justify-content`: der Freiraum steckt in dehnbaren Spalten, die leere
                    // Zellen belegen. Die Lücken (`gap`) dürfen deshalb nur zwischen zwei
                    // echten Zellen stehen: ein pauschales `column-gutter` erzeugt sonst
                    // doppelte Abstände und am Rand einen sichtbaren Gutter. Die Gutter
                    // bekommen dafür einen Wert je Spalte (0pt an den dehnbaren Spalten).
                    let n = "cells.len()";
                    let (cols, cells, gutters) = match l.justify.as_deref() {
                        // rechtsbündig: dehnbare Spalte links
                        Some("end") => (
                            format!("(1fr,) + (auto,) * {n}"),
                            "([], ..cells)".to_string(),
                            format!("(0pt,) + ({gap_c},) * ({n} - 1)"),
                        ),
                        // mittig: je eine dehnbare Spalte außen
                        Some("center") => (
                            format!("(1fr,) + (auto,) * {n} + (1fr,)"),
                            "([], ..cells, [])".to_string(),
                            format!("(0pt,) + ({gap_c},) * ({n} - 1) + (0pt,)"),
                        ),
                        // space-between: dehnbare Spalte zwischen den Zellen
                        Some("between") => (
                            format!("((auto,) * {n}).intersperse(1fr)"),
                            "cells.intersperse([])".to_string(),
                            format!("({gap_c}, 0pt) * ({n} - 1) + (0pt,)"),
                        ),
                        // space-around/space-evenly: halbe Luft außen (0.5fr), volle dazwischen
                        Some("around") => (
                            format!("(0.5fr,) + ((auto,) * {n}).intersperse(1fr) + (0.5fr,)"),
                            "([], ..cells.intersperse([]), [])".to_string(),
                            format!("(0pt,) + ({gap_c}, 0pt) * ({n} - 1) + (0pt,)"),
                        ),
                        _ => (format!("(auto,) * {n}"), "cells".to_string(), gap_c.clone()),
                    };
                    self.w(&format!(
                        "let c = if cells.len() == 0 {{ [] }} else {{ std.grid(columns: {cols}, column-gutter: {gutters}, align: {align}, ..{cells}) }}\n"
                    ));
                }
            }
            _ => {
                self.w("let c = [");
                content(self, &inner_ctx, is_block);
                self.w("]\n");
            }
        }

        // Textstile und Klassen-Nachfahren-Regeln
        let mut sets = String::new();
        let mut classes: Vec<String> = vec![];
        if dyn_class.is_some() {
            // Text-/Absatzwerte stehen bei dynamischen Klassen in `__t`/`__p`.
            sets.push_str("#set std.text(..__t);#set std.par(..__p);");
        } else {
            if !s.text.is_empty() {
                sets.push_str(&format!("#set std.text({});", args(&s.text)));
            }
            if !s.par.is_empty() {
                sets.push_str(&format!("#set std.par({});", args(&s.par)));
            }
            if let Some(a) = &s.align {
                sets.push_str(&format!("#set std.align({});", align_kw(a)));
            } else if s.center_block || s.right_block {
                sets.push_str("#set std.align(std.start);");
            }
            classes = el.attr_str("class").map(|c| c.split_whitespace().map(str::to_string).collect()).unwrap_or_default();
        }
        let fremde_elemente = if classes.is_empty() { vec![] } else { self.scoped_class_elements(ctx) };
        let has_desc = classes.iter().any(|c| {
            fremde_elemente.iter().any(|(gc, ..)| gc == c)
                || ctx.file.rules.iter().any(|r| matches!(&r.selector, Selector::ClassElement(rc, _) if rc == c))
        });
        if !sets.is_empty() || has_desc {
            self.w("c = [");
            self.w(&sets);
            for cls in &classes {
                let mut scoped = vec![];
                let global: Vec<(String, String, Vec<css::Decl>, String)> =
                    fremde_elemente.iter().filter(|(c, ..)| c == cls).cloned().collect();
                for (c, e, decls, path) in global {
                    let rule = Rule { selector: Selector::ClassElement(c, e), decls, line: 0 };
                    let file = self.file_for(&path).unwrap_or_else(|| std::rc::Rc::new(pseudo_file(&path)));
                    self.w("\n");
                    self.element_rule(&file, &rule, Some(cls));
                    scoped.push((file, rule));
                }
                let local: Vec<Rule> =
                    ctx.file.rules.iter().filter(|r| matches!(&r.selector, Selector::ClassElement(c, _) if c == cls)).cloned().collect();
                let local_file = self.file_for(&ctx.file.path).unwrap_or_else(|| std::rc::Rc::new(pseudo_file(&ctx.file.path)));
                for rule in local {
                    self.w("\n");
                    self.element_rule(ctx.file, &rule, Some(cls));
                    scoped.push((local_file.clone(), rule));
                }
                self.w("\n");
                self.emit_table_rules(&scoped, Some(cls), false);
            }
            self.w("#c]\n");
        }
        if let Some(dy) = dyn_class {
            // `text-align` wirkt nur als `align` um den Inhalt: ein `#set` in einem `if`
            // erreicht den Inhalt nicht.
            self.w("if __a != none { c = std.align(__a, c) }\n");
            if s.center_block {
                self.w("if __a == none { c = std.align(std.center, c) }\n");
            }
            // Klassen-Element-Regeln (`.karte h2`) gelten nur, wenn die Klasse gesetzt ist.
            let mut gesehen: Vec<&str> = vec![];
            for (cls, _, _, _) in &dy.elements {
                if gesehen.contains(&cls.as_str()) {
                    continue;
                }
                gesehen.push(cls);
                self.w(&format!("if {} in __cls {{ c = [", quote(cls)));
                let mut scoped = vec![];
                for (c, e, decls, path) in dy.elements.iter().filter(|(c, ..)| c == cls) {
                    let rule = Rule { selector: Selector::ClassElement(c.clone(), e.clone()), decls: decls.clone(), line: 0 };
                    let file = self.file_for(path).unwrap_or_else(|| std::rc::Rc::new(pseudo_file(path)));
                    self.w("\n");
                    self.element_rule(&file, &rule, Some(cls));
                    scoped.push((file, rule));
                }
                self.w("\n");
                self.emit_table_rules(&scoped, Some(cls), false);
                self.w("#c] }\n");
            }
        }
        let is_transform = |w: &Wrapper| matches!(w, Wrapper::Rotate(_) | Wrapper::Scale(_));
        if let Some(dy) = dyn_class {
            for (name, st) in &dy.rules {
                for wr in st.wrappers.iter().filter(|w| !is_transform(w)) {
                    self.w(&format!("if {} in __cls {{ c = {} }}\n", quote(name), wrap_expr(wr, "c")));
                }
            }
        }
        for wr in s.wrappers.iter().filter(|w| !is_transform(w)) {
            self.w(&format!("c = {}\n", wrap_expr(wr, "c")));
        }
        if let Some((n, gap)) = &l.columns {
            let gap = gap.as_ref().map(|g| format!(", gutter: {g}")).unwrap_or_default();
            self.w(&format!("c = std.columns({n}{gap}, c)\n"));
        }

        // Box
        if let Some(dy) = dyn_class {
            // Typst nimmt die Box-Werte als Dict: Klassen zuerst, `style` zuletzt.
            if is_block {
                // Wie in CSS füllen gestylte Blöcke die Breite (außer frei platziert,
                // zentriert, in einer flex-Zeile oder in einer `auto`-Grid-Spalte).
                // Reine Abstands-/Umbruch-Eigenschaften (`above`/`below`/`breakable`) brauchen kein `width: 100%`.
                if !ctx.in_flex && s.position.is_none() && !s.center_block && !s.right_block {
                    self.w("if (\"fill\" in __b or \"stroke\" in __b or \"inset\" in __b or \"radius\" in __b or \"clip\" in __b) and \"width\" not in __b { __b = __b + (width: 100%) }\n");
                }
                self.w("if __b.len() > 0 { c = std.block(..__b, c) }");
                if !el.children.is_empty() {
                    // Leere Elemente nicht in einen Block packen: hinter `pagebreak(weak: true)`
                    // entstünde daraus eine leere Folgeseite.
                    self.w(" else { c = std.block(c) }");
                }
                self.w("\n");
            } else {
                self.w("if __b.len() > 0 { c = std.box(..__b, c) }\n");
            }
            for (name, st) in &dy.rules {
                if st.background_image.is_some() {
                    self.w(&format!("if {} in __cls {{\n", quote(name)));
                    self.background(st);
                    self.w("}\n");
                }
            }
            for (name, st) in &dy.rules {
                let (_, mr, _, ml) = margin_sides(st);
                if is_block && (mr != "0pt" || ml != "0pt") {
                    self.w(&format!("if {} in __cls {{ c = std.pad(left: {ml}, right: {mr}, c) }}\n", quote(name)));
                }
            }
            for (name, st) in &dy.rules {
                if let Some(pos) = &st.position {
                    self.w(&format!("if {} in __cls {{\n", quote(name)));
                    self.place(ctx, el, pos);
                    self.w("}\n");
                }
            }
        } else {
            let mut box_args = box_dict(s, is_block);
            if s.background_image.is_some() {
                self.background(s);
            }
            // Wie in CSS: visuell gestylte Blöcke (Hintergrund, Rahmen, Padding, Ausrichtung) füllen
            // die Breite (außer frei platziert, zentriert, in flex-Zeilen oder `auto`-Grid-Spalten);
            // reine `margin`/`break-inside`-Wrapper bleiben auto, damit `auto`-Spalten im Grid `fr`-Spalten nicht verdrängen.
            let has_box_visual = box_args.iter().any(|(k, _)| matches!(k.as_str(), "fill" | "stroke" | "inset" | "radius" | "clip"));
            let fill_width = has_box_visual || s.background_image.is_some() || s.align.is_some();
            if is_block && fill_width && s.width.is_none() && s.position.is_none() && !s.center_block && !s.right_block && !ctx.in_flex {
                box_args.push(("width".into(), "100%".into()));
            }
            if !box_args.is_empty() {
                let f = if is_block { "std.block" } else { "std.box" };
                self.w(&format!("c = {f}({}, c)\n", args(&box_args)));
            } else if is_block && !el.children.is_empty() {
                self.w("c = std.block(c)\n");
            }
            let (_, mr, _, ml) = margin_sides(s);
            if is_block && (mr != "0pt" || ml != "0pt") {
                self.w(&format!("c = std.pad(left: {ml}, right: {mr}, c)\n"));
            }
        }
        // `max-width`/`max-height` gibt es in Typst nicht: die Obergrenze wird gegen den
        // verfügbaren Platz gemessen und erst dann als Breite/Höhe gesetzt.
        if l.max_width.is_some() || l.max_height.is_some() {
            if !is_block {
                self.warnings.push(
                    Diagnostic::warning("`max-width`/`max-height` is not supported on inline elements – use a block element")
                        .at(&ctx.file.path, el.line),
                );
            } else {
                let mut a = vec![];
                if let Some(w) = &l.max_width {
                    if let Some(b) = &l.width {
                        self.warnings.push(
                            Diagnostic::warning(format!("`width: {b}` is capped by `max-width: {w}` – the smaller value wins"))
                                .at(&ctx.file.path, el.line),
                        );
                    }
                    a.push(format!("width: std.calc.min(size.width, {w})"));
                }
                if let Some(h) = &l.max_height {
                    a.push(format!("height: std.calc.min(size.height, {h})"));
                }
                if l.block.iter().any(|(k, v)| k == "clip" && v == "true") {
                    // `overflow: hidden` schneidet auch das ab, was über `max-height` hinausgeht.
                    a.push("clip: true".into());
                }
                self.w(&format!("c = std.layout(size => std.block({}, c))\n", a.join(", ")));
            }
        }
        for wr in s.wrappers.iter().filter(|w| is_transform(w)) {
            self.w(&format!("c = {}\n", wrap_expr(wr, "c")));
        }
        if let Some(dy) = dyn_class {
            for (name, st) in &dy.rules {
                for wr in st.wrappers.iter().filter(|w| is_transform(w)) {
                    self.w(&format!("if {} in __cls {{ c = {} }}\n", quote(name), wrap_expr(wr, "c")));
                }
            }
        }
        if s.right_block {
            self.w("c = std.align(std.right, c)\n");
        } else if s.center_block {
            self.w("c = std.align(std.center, c)\n");
        }
        if let Some(pos) = &s.position {
            self.place(ctx, el, pos);
        }
        if let Some(b) = &l.break_before {
            self.w(&format!("{}\n", pagebreak(b)));
        }
        self.w("c\n");
        if let Some(b) = &l.break_after {
            self.w(&format!("{}\n", pagebreak(b)));
        }
    }
    /// `flex-wrap: wrap` kann `justify-content` nicht verteilen – warnen statt schlucken.
    pub(super) fn warn_flex_wrap(&mut self, ctx: &Ctx, el: &Element, l: &Styled) {
        if !l.flex_wrap || l.display != Display::Flex {
            return;
        }
        if l.flex_column {
            self.warnings.push(
                Diagnostic::warning("`flex-wrap: wrap` only applies to `flex-direction: row` – items already stack in `column`")
                    .at(&ctx.file.path, el.line),
            );
        } else if matches!(l.justify.as_deref(), Some("between") | Some("around")) {
            self.warnings.push(
                Diagnostic::warning(format!(
                    "`justify-content: {}` cannot distribute wrapped items with `flex-wrap: wrap` – items wrap to the left",
                    l.justify.clone().unwrap_or_default()
                ))
                .at(&ctx.file.path, el.line),
            );
        }
    }
    /// Laufzeitwerte der dynamischen Klassen sammeln: Text (`__t`), Absatz (`__p`),
    /// Ausrichtung (`__a`) und Box-Argumente (`__b`). Reihenfolge = Kaskade, `style` zuletzt.
    pub(super) fn dyn_values(&mut self, s: &Styled, dy: &DynClass, is_block: bool) {
        self.w("let __t = (:)\nlet __p = (:)\nlet __a = none\nlet __b = (:)\n");
        for (name, st) in &dy.rules {
            let b = box_dict(st, is_block);
            if st.text.is_empty() && st.par.is_empty() && st.align.is_none() && b.is_empty() {
                continue;
            }
            self.w(&format!("if {} in __cls {{\n", quote(name)));
            if !st.text.is_empty() {
                self.w(&format!("  __t += ({})\n", args(&st.text)));
            }
            if !st.par.is_empty() {
                self.w(&format!("  __p += ({})\n", args(&st.par)));
            }
            if let Some(a) = &st.align {
                self.w(&format!("  __a = {}\n", align_kw(a)));
            }
            if !b.is_empty() {
                self.w(&format!("  __b += ({})\n", args(&b)));
            }
            self.w("}\n");
        }
        // Das `style`-Attribut überschreibt Klassen.
        if !s.text.is_empty() {
            self.w(&format!("__t += ({})\n", args(&s.text)));
        }
        if !s.par.is_empty() {
            self.w(&format!("__p += ({})\n", args(&s.par)));
        }
        if let Some(a) = &s.align {
            self.w(&format!("__a = {}\n", align_kw(a)));
        }
        let b = box_dict(s, is_block);
        if !b.is_empty() {
            self.w(&format!("__b += ({})\n", args(&b)));
        }
    }
    /// `background: url(…)` hinter den Inhalt legen (`background-size: cover|contain`).
    pub(super) fn background(&mut self, st: &Styled) {
        let Some((src, fit)) = &st.background_image else { return };
        let (it, ir, ib, il) = st.padding.or_zero();
        let height = if st.height.is_some() { format!("100% + {it} + {ib}") } else { "auto".into() };
        let fit = if fit == "contain" { "contain" } else { "cover" };
        self.w(&format!(
            "c = {{ std.place(std.top + std.left, dx: -({il}), dy: -({it}), std.image({src}, width: 100% + {il} + {ir}, height: {height}, fit: {})); c }}\n",
            quote(fit)
        ));
    }
    /// `position: absolute|fixed` in `std.place` übersetzen.
    /// Bei `position: fixed` werden die aktuellen Seitenränder erst zur Typst-Laufzeit
    /// über `__pp_page_margin(...)` im `context` aufgelöst – funktioniert auch bei
    /// dynamischen, partiellen, gespiegelten und komponenten-lokalen `@page`-Rändern.
    pub(super) fn place(&mut self, _ctx: &Ctx, _el: &Element, pos: &Position) {
        let v = if pos.bottom.is_some() && pos.top.is_none() { "bottom" } else { "top" };
        let h = if pos.right.is_some() && pos.left.is_none() { "right" } else { "left" };
        let is_zero = |s: &str| matches!(s.trim(), "0pt" | "0mm" | "0cm" | "0in" | "0em" | "0%" | "0");
        let (dx, dy) = if pos.fixed {
            let dx = match (&pos.left, &pos.right) {
                (Some(l), _) if is_zero(l) => Some("-__pp_page_margin(\"left\")".into()),
                (Some(l), _) => Some(format!("({l}) - __pp_page_margin(\"left\")")),
                (None, Some(r)) if is_zero(r) => Some("__pp_page_margin(\"right\")".into()),
                (None, Some(r)) => Some(format!("-({r}) + __pp_page_margin(\"right\")")),
                _ => None,
            };
            let dy = match (&pos.top, &pos.bottom) {
                (Some(t), _) if is_zero(t) => Some("-__pp_page_margin(\"top\")".into()),
                (Some(t), _) => Some(format!("({t}) - __pp_page_margin(\"top\")")),
                (None, Some(b)) if is_zero(b) => Some("__pp_page_margin(\"bottom\")".into()),
                (None, Some(b)) => Some(format!("-({b}) + __pp_page_margin(\"bottom\")")),
                _ => None,
            };
            (dx, dy)
        } else {
            let dx = match (&pos.left, &pos.right) {
                (Some(l), _) if !is_zero(l) => Some(l.clone()),
                (None, Some(r)) if !is_zero(r) => Some(format!("-({r})")),
                _ => None,
            };
            let dy = match (&pos.top, &pos.bottom) {
                (Some(t), _) if !is_zero(t) => Some(t.clone()),
                (None, Some(b)) if !is_zero(b) => Some(format!("-({b})")),
                _ => None,
            };
            (dx, dy)
        };
        let mut a = vec![format!("{} + {}", align_kw(v), align_kw(h))];
        if let Some(dx) = dx {
            a.push(format!("dx: {dx}"));
        }
        if let Some(dy) = dy {
            a.push(format!("dy: {dy}"));
        }
        a.push("c".into());
        let prefix = if pos.fixed { "context " } else { "" };
        self.w(&format!("c = {prefix}std.place({})\n", a.join(", ")));
    }
}

/// Zerlegt eine Typst-Spaltenliste wie `"(1fr, auto)"` in Flags je Spalte (`true` = `auto`).
fn parse_auto_tracks(cols: &str) -> Vec<bool> {
    let t = cols.trim();
    let Some(inner) = t.strip_prefix('(').and_then(|s| s.strip_suffix(')')) else {
        return vec![];
    };
    let mut parts = vec![];
    let mut depth = 0i32;
    let mut start = 0usize;
    for (i, ch) in inner.char_indices() {
        match ch {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            ',' if depth == 0 => {
                let s = inner[start..i].trim();
                if !s.is_empty() {
                    parts.push(s == "auto");
                }
                start = i + 1;
            }
            _ => {}
        }
    }
    let tail = inner[start..].trim();
    if !tail.is_empty() {
        parts.push(tail == "auto");
    }
    parts
}
