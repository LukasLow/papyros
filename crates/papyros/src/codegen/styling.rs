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
            "table" | "th" | "td" => vec!["std.table".into()],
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
            if elem == "table" || elem == "th" || elem == "td" {
                // `th` stylt nur die Kopfzeile, `td` nur den Rumpf. Sonst überschreiben sich
                // die `#set`-Regeln (`td` killt das `fill` von `th`) und `th`-`padding`/`border`
                // träfe alle Zellen. Typst nimmt bei `inset` nur Längen/Dicts (kein `none`),
                // bei `stroke`/`fill` dagegen `none`, bei `align` `auto`.
                let zeilen = |v: &str, leer: &str| match elem.as_str() {
                    "th" => format!("(x, y) => if y == 0 {{ {v} }} else {{ {leer} }}"),
                    "td" => format!("(x, y) => if y > 0 {{ {v} }} else {{ {leer} }}"),
                    _ => v.to_string(),
                };
                let mut t = vec![];
                for (k, v) in &styled.block {
                    match k.as_str() {
                        "stroke" => t.push(("stroke".to_string(), zeilen(v, "none"))),
                        "inset" => t.push(("inset".to_string(), zeilen(v, "(top: 0pt, right: 0pt, bottom: 0pt, left: 0pt)"))),
                        "fill" => t.push(("fill".to_string(), zeilen(v, "none"))),
                        _ => {}
                    }
                }
                if let Some(a) = &styled.align {
                    t.push(("align".into(), zeilen(&align_kw(a), "auto")));
                }
                if !t.is_empty() {
                    self.w(&format!("#set std.table({})\n", args(&t)));
                }
                // `width`, `height` und `margin` brauchen einen Block um die Tabelle –
                // Typsts `table` kennt sie nicht (und `margin` fiel bisher weg).
                let mut tbl = vec![];
                if let Some(w) = &styled.width {
                    tbl.push(("width".to_string(), w.clone()));
                }
                if let Some(h) = &styled.height {
                    tbl.push(("height".to_string(), h.clone()));
                }
                if let Some([top, _, bottom, _]) = &styled.margin {
                    if styled.margin_set[0] {
                        tbl.push(("above".into(), top.clone()));
                    }
                    if styled.margin_set[2] {
                        tbl.push(("below".into(), bottom.clone()));
                    }
                }
                if !tbl.is_empty() {
                    self.w(&format!("#show std.table: it => std.block({}, it)\n", args(&tbl)));
                }
                continue;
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
pub(super) fn layout_variants(s: &Styled, dyn_class: Option<&DynClass>) -> Vec<(Option<String>, Styled)> {
    let mut out: Vec<(Option<String>, Styled)> = vec![];
    if let Some(dy) = dyn_class {
        for (name, st) in dy.rules.iter().rev() {
            let st = merge_layout(s, st);
            if same_layout(&st, s) || out.iter().any(|(_, v)| same_layout(v, &st)) {
                continue;
            }
            out.push((Some(name.clone()), st));
        }
    }
    out.push((None, s.clone()));
    out
}
