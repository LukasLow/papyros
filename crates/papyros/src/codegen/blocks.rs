//! Blöcke: Überschriften, Absätze, Listen, Zitate, Code, Tabellen und Regeln.

use super::*;
use super::util::label_ok;

impl<'a> Gen<'a> {
    pub(super) fn blocks(&mut self, ctx: &Ctx, blocks: &[Block]) {
        for b in blocks {
            self.block(ctx, b);
            self.w("\n\n");
        }
    }
    /// Blöcke auf Dokument-/Komponentenebene: hält den Einfügepunkt für `#set std.page(…)`
    /// hinter führenden `{@let}`-Deklarationen und vor dem ersten sichtbaren Inhalt.
    pub(super) fn blocks_scoped(&mut self, ctx: &Ctx, blocks: &[Block]) {
        for b in blocks {
            let is_let = matches!(b, Block::Item(item) if matches!(item.as_ref(), Item::Let { .. }));
            let is_page_slot = matches!(
                b,
                Block::Item(item) if matches!(
                    item.as_ref(),
                    Item::Element(el) if matches!(
                        el.name.to_ascii_lowercase().as_str(),
                        "header" | "footer" | "background" | "foreground"
                    )
                )
            );
            if !is_let && !is_page_slot {
                if let Some(scope) = self.page_scopes.last_mut() {
                    scope.saw_content = true;
                }
            }
            self.block(ctx, b);
            if !is_page_slot {
                self.w("\n\n");
            }
            if is_let {
                if let Some(scope) = self.page_scopes.last_mut() {
                    if !scope.saw_content {
                        scope.insert_at = (self.out.len(), self.marks.len());
                    }
                }
            }
        }
    }
    /// Inhalt eines Elements: inline (ein Absatz → nur Inlines) oder als Blöcke.
    pub(super) fn children(&mut self, ctx: &Ctx, children: &[Block], block: bool) {
        if !block && let [Block::Paragraph { body, .. }] = children {
            self.inlines(ctx, body, true);
            return;
        }
        for (i, b) in children.iter().enumerate() {
            if i > 0 {
                self.w("\n\n");
            }
            self.block(ctx, b);
        }
    }
    pub(super) fn block(&mut self, ctx: &Ctx, b: &Block) {
        self.block_styled(ctx, b, None)
    }
    /// Wie [`Self::block`], aber mit bereits ausgewertetem Element-Stil (Grid/Flex-Zellen
    /// haben ihn schon für `display: none`/colspan bestimmt).
    pub(super) fn block_styled(&mut self, ctx: &Ctx, b: &Block, styled: Option<&Styled>) {
        match b {
            Block::Heading { level, body, label, line } => {
                self.mark(ctx.file, *line);
                self.w(&format!("#std.heading(level: {level})["));
                self.inlines(ctx, body, true);
                self.w("]");
                if let Some(l) = label {
                    if label_ok(l) {
                        self.w(&format!(" <{l}>"));
                    } else {
                        self.err(ctx.file, *line, format!("invalid label `{l}`"));
                    }
                }
            }
            Block::Paragraph { body, line } => {
                self.mark(ctx.file, *line);
                self.inlines(ctx, body, true);
            }
            Block::List { ordered, start, items, line } => {
                self.mark(ctx.file, *line);
                if *ordered {
                    self.w(&format!("#std.enum(start: {start}, tight: true"));
                } else {
                    self.w("#std.list(tight: true");
                }
                for item in items {
                    self.w(", [");
                    self.children(ctx, item, false);
                    self.w("]");
                }
                self.w(");");
            }
            Block::Quote { body, line } => {
                self.mark(ctx.file, *line);
                self.w("#std.quote(block: true)[");
                self.children(ctx, body, true);
                self.w("];");
            }
            Block::Code { lang, text, line } => {
                self.mark(ctx.file, *line);
                let lang = lang.as_ref().map(|l| format!(", lang: {}", quote(l))).unwrap_or_default();
                self.w(&format!("#std.raw(block: true{lang}, {});", quote(text)));
            }
            Block::Math { tex, label, line } => {
                self.mark(ctx.file, *line);
                if !self.security.allow_math_code && !is_std_path(&ctx.file.path) && math_has_code(tex) {
                    self.errors.push(
                        Diagnostic::error("Typst code (`#...`) inside math blocks is disabled by security policy")
                            .at(&ctx.file.path, *line)
                            .hint("escape literal `#` as `\\#` or enable `allow_math_code`"),
                    );
                    return;
                }
                self.w(&format!("$ {tex} $"));
                if let Some(l) = label
                    && label_ok(l)
                {
                    self.w(&format!(" <{l}>"));
                }
            }
            Block::Table { aligns, header, rows, line } => {
                self.mark(ctx.file, *line);
                let cols = header.len().max(rows.iter().map(Vec::len).max().unwrap_or(0)).max(1);
                // Nur Spalten mit ausdrücklicher Angabe (`:--`, `--:`, `:-:`) bekommen eine
                // Ausrichtung. Ohne Angabe gilt CSS (`td { text-align: … }`) – ein festes
                // `left` würde die CSS-Vorgabe aushebeln.
                let al: Vec<Option<&str>> = (0..cols)
                    .map(|i| match aligns.get(i) {
                        Some(Align::Center) => Some("std.center"),
                        Some(Align::Right) => Some("std.right"),
                        Some(Align::Left) => Some("std.left"),
                        _ => None,
                    })
                    .collect();
                if self.has_table_cols {
                    self.w(&format!("#std.table(columns: if __pp_table_cols != none {{ __pp_table_cols }} else {{ {cols} }}, std.table.header(repeat: __pp_table_repeat, "));
                } else {
                    self.w(&format!("#std.table(columns: {cols}, std.table.header(repeat: __pp_table_repeat, "));
                }
                // Kopfzeile auf die Spaltenzahl auffüllen – sonst fehlt der letzten
                // Spalte die Überschrift und die Zellen verrutschen.
                for i in 0..cols {
                    if i > 0 {
                        self.w(", ");
                    }
                    self.cell_align(al[i]);
                    self.w("[#std.strong[");
                    if let Some(c) = header.get(i) {
                        self.inlines(ctx, c, true);
                    }
                    self.w("]]");
                }
                self.w(")");
                for row in rows {
                    for i in 0..cols {
                        self.w(", ");
                        self.cell_align(al[i]);
                        self.w("[");
                        if let Some(c) = row.get(i) {
                            self.inlines(ctx, c, true);
                        }
                        self.w("]");
                    }
                }
                self.w(");");
            }
            Block::Rule { line } => {
                self.mark(ctx.file, *line);
                self.w("#std.line(length: 100%);");
            }
            Block::Item(item) => self.item_styled(ctx, item, true, styled),
        }
    }
}
