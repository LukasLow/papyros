//! Eigene Komponenten: Definition, Prop-Prüfung und Aufruf.

use super::*;
use super::util::{escape, nested_slots, typst_ident_ok};

impl<'a> Gen<'a> {
    pub(super) fn component_def(&mut self, comp: &'a Component) {
        let file = &comp.file;
        self.mark(file, 1);
        let mut params = vec![];
        for p in &file.front.props {
            if !typst_ident_ok(&p.name) {
                self.err(file, p.line, format!("invalid prop name `{}` (only letters, digits, and `_` allowed)", p.name));
                continue;
            }
            let mut default = self.prop_default(file, p.line, p);
            // Standardwerte gelten relativ zur Datei der Komponente – auch in Objekten/Listen.
            if let Some(code) = resolve_paths(&p.ty, &default, &file.dir, 0) {
                default = code;
            }
            params.push(format!("{}: {default}", p.name));
        }
        params.push("__slots: (:)".into());
        params.push("__body: none".into());
        // Iterationsbudget des Aufrufers (Schleifen innerhalb der Komponente zählen mit).
        params.push("__pp_budget: __pp_budget".into());
        self.w(&format!("#let __c_{}({}) = [", comp.name, params.join(", ")));
        self.w("#let slots = __slots;");
        // Komponenten-lokales `:root` gilt auch für `__pp_var`/`__pp_color(…)` im
        // `<typst>`-Block derselben Datei – gleiche Werte wie `var(--…)` im CSS
        // (Scoping siehe docs/DESIGN.md).
        let local = self.local_theme_vars(file);
        if !local.is_empty() {
            let entries: Vec<String> =
                local.iter().map(|(k, v)| format!("{}: {}", quote(k.trim_start_matches("--")), quote(v))).collect();
            self.w(&format!("#let __pp_theme = __pp_theme + ({});", entries.join(", ")));
        }
        // Objekt-Props: fehlende optionale Felder mit Standardwerten auffüllen
        for p in &file.front.props {
            if let Some(code) = self.shape(file, &p.name, &p.ty, &p.name, p.line) {
                self.w(&format!("#let {} = {code};", p.name));
            }
        }
        // Optionen aus dem Komponenten-Kopf (z. B. numbering, lang)
        if let Some(l) = &file.front.lang {
            self.w(&format!("#set std.text(lang: {});", quote(l)));
        }
        if let Some(n) = &file.front.numbering {
            self.w(&format!("#set std.heading(numbering: {});", quote(n)));
        }
        // Scoped Styles inkl. @page (gilt genau innerhalb dieser Komponente und ihres <slot/>)
        let page_rules: Vec<(Rule, String)> = file
            .rules
            .iter()
            .filter(|r| matches!(r.selector, Selector::Page(_)))
            .map(|r| (r.clone(), file.path.clone()))
            .collect();
        let page_info = if !page_rules.is_empty() {
            self.page_rules(&page_rules)
        } else {
            PageRulesInfo { skip_first_header: false, skip_first_footer: false, bg_image: None }
        };
        let mut scoped_rules = vec![];
        for r in &file.rules {
            if !matches!(r.selector, Selector::Page(_)) {
                self.element_rule(file, r, None);
                scoped_rules.push((comp.file.clone(), r.clone()));
            }
        }
        self.emit_table_rules(&scoped_rules, None, true);
        let ctx = Ctx {
            file,
            comp: Some(comp),
            pre_line: false,
            in_flex: false,
            in_conditional: false,
        };
        // Kopf-/Fußzeilen und Seiten-Layer werden im `PageScope` zusammengeführt und
        // nach führenden `{@let}`s, aber vor dem ersten Inhalt eingesetzt.
        self.page_scope_open(page_info);
        self.blocks_scoped(&ctx, &file.body.blocks);
        self.page_scope_close();
        self.w("]\n");
    }
    /// Typst-Code, der einen Wert gemäß Schema normalisiert – verschachtelte Objekte
    /// und Objektlisten rekursiv, damit auch `user.addr.city` seine Standardwerte bekommt.
    pub(super) fn shape(&mut self, file: &PprFile, value: &str, ty: &Ty, name: &str, line: usize) -> Option<String> {
        let mut problems = vec![];
        let code = self.shape_code(&mut problems, value, ty, name, 0);
        for msg in problems {
            self.err(file, line, msg);
        }
        code
    }
    /// Wie [`Gen::shape`], meldet Feld-Standardwerte aber in `problems` (die Felder
    /// verschachtelter Objekte kennen keine eigene Zeile).
    pub(super) fn shape_code(
        &mut self,
        problems: &mut Vec<String>,
        value: &str,
        ty: &Ty,
        name: &str,
        depth: usize,
    ) -> Option<String> {
        match ty {
            Ty::List(inner) => match inner.as_ref() {
                Ty::Object(fields) if !fields.is_empty() => {
                    let item = self.shape_code(problems, &format!("__x{depth}"), inner, name, depth + 1)?;
                    Some(format!("if {value} == none {{ none }} else {{ __pp_iter({value}).map(__x{depth} => {item}) }}"))
                }
                _ => None,
            },
            Ty::Object(fields) if !fields.is_empty() => {
                let mut defaults: Vec<String> = vec![];
                let mut required: Vec<String> = vec![];
                let mut updates: Vec<String> = vec![];
                for f in fields {
                    if f.required {
                        required.push(quote(&f.name));
                    }
                    let sub = format!("{name}.{}", f.name);
                    let nested = match &f.ty {
                        Ty::Object(inner) => !inner.is_empty(),
                        Ty::List(inner) => matches!(inner.as_ref(), Ty::Object(o) if !o.is_empty()),
                        _ => false,
                    };
                    if nested {
                        // Standardwert des Feldes normalisieren, sonst die Standardwerte der
                        // verschachtelten Struktur – ein fehlendes Objekt bleibt so vollständig.
                        let fallback = match &f.default {
                            Some(d) => front::default_to_typst(d, &f.ty, &sub, problems),
                            None => match &f.ty {
                                Ty::Object(inner) => front::object_defaults(inner, &sub, problems),
                                _ => "none".to_string(),
                            },
                        };
                        defaults.push(format!("{}: {fallback}", quote(&f.name)));
                        let value = format!("__o{depth}.at({}, default: none)", quote(&f.name));
                        let code = self.shape_code(problems, &value, &f.ty, &sub, depth + 1).unwrap_or(value);
                        updates.push(format!("{}: {code}", quote(&f.name)));
                    } else if !f.required {
                        let d = match &f.default {
                            Some(d) => front::default_to_typst(d, &f.ty, &sub, problems),
                            None => "none".to_string(),
                        };
                        defaults.push(format!("{}: {d}", quote(&f.name)));
                    }
                }
                let req = if required.is_empty() { String::new() } else { format!("{},", required.join(", ")) };
                // Leere Standardwerte sind `(:)` (Dict), nicht `()` (leeres Array) –
                // `__pp_obj` muss `defaults + werte` rechnen können.
                let d = if defaults.is_empty() { "(:)".to_string() } else { format!("({})", defaults.join(", ")) };
                let obj = format!("__pp_obj({value}, {d}, ({req}), {})", quote(name));
                Some(if updates.is_empty() {
                    obj
                } else {
                    format!(
                        "{{ let __o{depth} = {obj}; if __o{depth} == none {{ none }} else {{ __o{depth} + ({}) }} }}",
                        updates.join(", ")
                    )
                })
            }
            _ => None,
        }
    }
    pub(super) fn component_call(&mut self, ctx: &Ctx, el: &Element, comp: &Component) {
        let props = &comp.file.front.props;
        let mut call_args: Vec<(String, String, String)> = vec![];
        for a in &el.attrs {
            let akey = norm_key(&a.name);
            if matches!(akey.as_str(), "class" | "style" | "slot") {
                continue;
            }
            // `first-name` und `first_name` treffen dieselbe Prop – stilles Überschreiben vermeiden.
            if let Some((_, prev, _)) = call_args.iter().find(|(k, ..)| *k == akey) {
                self.err(
                    ctx.file,
                    a.line,
                    format!("<{}> has duplicate attribute `{}` (already set as `{prev}`)", el.name, a.name),
                );
            }
            let Some(p) = props.iter().find(|p| norm_key(&p.name) == akey) else {
                let hint = suggest(&a.name, props.iter().map(|p| p.name.as_str()));
                let known = props.iter().map(|p| p.name.as_str()).collect::<Vec<_>>().join(", ");
                let mut d = Diagnostic::error(format!("<{}> has no attribute `{}`", el.name, a.name)).at(&ctx.file.path, a.line);
                d = match hint {
                    Some(h) => d.hint(format!("did you mean `{h}`?")),
                    None if known.is_empty() => d.hint(format!("<{}> does not accept any attributes", el.name)),
                    None => d.hint(format!("allowed: {known}")),
                };
                self.errors.push(d);
                continue;
            };
            let v = self.attr_value(ctx, el, a, p);
            let entry = (akey, a.name.clone(), format!("{}: {v}", p.name));
            match call_args.iter_mut().find(|(k, ..)| *k == entry.0) {
                // Späteres Attribut gewinnt (der Fehler oben sagt es bereits).
                Some(e) => *e = entry,
                None => call_args.push(entry),
            }
        }
        for p in props {
            if p.required && el.attr(&p.name).is_none() {
                self.err(
                    ctx.file,
                    el.line,
                    format!("<{}> requires attribute `{}` ({}), declared in {}", el.name, p.name, p.ty.name(), comp.file.path),
                );
            }
        }
        // Slots (Schlüssel normalisiert, damit slot="Inside-Left" und slot="inside-left" gleich sind)
        let mut named: Vec<(String, &Block)> = vec![];
        let mut rest: Vec<Block> = vec![];
        // `slot="…"`, das kein direktes Kind ist (`{#if}`, `{#each}`, Absatz, Element
        // drumherum): Es landet im `__body` und ist dort wirkungslos.
        let mut verlegt: Vec<(usize, String, String)> = vec![];
        for child in &el.children {
            if let Block::Item(item) = child
                && let Item::Element(ch) = item.as_ref()
                && let Some(slot) = ch.attr_str("slot")
            {
                let key = norm_key(slot);
                if let Some(e) = named.iter_mut().find(|(k, _)| *k == key) {
                    // Zwei Elemente mit demselben Slot: der letzte gewinnt, der Fehler bleibt sichtbar.
                    self.err(ctx.file, ch.line, format!("duplicate slot `{slot}` in <{}>", el.name));
                    e.1 = child;
                } else {
                    named.push((key, child));
                }
                // Auch innerhalb eines Slot-Inhalts darf kein weiteres `slot=` stecken.
                nested_slots(&ch.children, &mut verlegt);
                continue;
            }
            nested_slots(std::slice::from_ref(child), &mut verlegt);
            rest.push(child.clone());
        }
        for (line, name, slot) in verlegt {
            self.warnings.push(
                Diagnostic::warning(format!("`slot=\"{slot}\"` on <{name}> is not recognized as a slot of <{}>", el.name))
                    .at(&ctx.file.path, line)
                    .hint("a named slot must be a direct child of the component – not wrapped in `{#if}`, `{#each}`, or another element")
                    .hint("otherwise its content ends up in the default body (`__body`)"),
            );
        }
        if matches!(norm_key(&el.name).as_str(), "bibliography" | "literaturverzeichnis") {
            self.used_bibliography = true;
        }
        self.w(&format!("__c_{}(", comp.name));
        for (_, _, code) in &call_args {
            self.w(code);
            self.w(", ");
        }
        self.w("__pp_budget: __pp_budget, ");
        if !named.is_empty() {
            self.w("__slots: (");
            for (name, block) in named {
                self.w(&format!("{}: [", quote(&name)));
                if let Block::Item(item) = block
                    && let Item::Element(ch) = item.as_ref()
                {
                    // Slot-Element ohne das slot-Attribut ausgeben
                    let mut ch = ch.clone();
                    ch.attrs.retain(|a| norm_key(&a.name) != "slot");
                    if ch.name.eq_ignore_ascii_case("comp") && ch.attrs.is_empty() {
                        self.children(ctx, &ch.children, true);
                    } else {
                        self.element_markup(ctx, &ch);
                    }
                }
                self.w("], ");
            }
            self.w("), ");
        }
        if !rest.is_empty() {
            self.w("__body: [");
            self.children(ctx, &rest, el.block);
            self.w("]");
        }
        self.w(")");
    }
    pub(super) fn attr_value(&mut self, ctx: &Ctx, el: &Element, a: &crate::ast::Attr, p: &Prop) -> String {
        let file = ctx.file;
        match &a.value {
            AttrValue::Flag => {
                if matches!(p.ty, Ty::Bool | Ty::Any) {
                    "true".into()
                } else {
                    self.err(file, a.line, format!("`{}` requires a value ({})", a.name, p.ty.name()));
                    "none".into()
                }
            }
            AttrValue::Expr(e) => {
                let t = self.expr(file, a.line, e);
                // Dynamische Werte typspezifisch konvertieren, damit `color={hex}`,
                // `date={iso}` und `width={len}` auch mit Text-Daten funktionieren.
                match &p.ty {
                    Ty::Color => format!("__pp_color_val(({t}))"),
                    Ty::Length => format!("__pp_len_val(({t}))"),
                    Ty::Date => format!("__pp_date(({t}))"),
                    ty => match resolve_paths(ty, &format!("({t})"), &file.dir, 0) {
                        // Pfade in Objekten/Listen gelten ebenfalls relativ zur aufrufenden Datei.
                        Some(code) => code,
                        None => format!("({t})"),
                    },
                }
            }
            AttrValue::Str(s) => {
                let bad = |g: &mut Self, what: &str| {
                    g.err(file, a.line, format!("<{}>: `{}` expects {what}, found \"{s}\"", el.name, a.name));
                    "none".to_string()
                };
                match &p.ty {
                    Ty::String | Ty::Any => quote(s),
                    // Eine Liste oder ein Objekt ist als Text nicht darstellbar – als String
                    // durchgereicht würde `__pp_iter`/`__pp_obj` erst zur Laufzeit scheitern.
                    Ty::List(_) => bad(self, "a list expression, e.g. items={[\"a\", \"b\"]}"),
                    Ty::Object(_) => bad(self, "an object expression, e.g. customer={name: \"...\"}"),
                    Ty::Content => format!("[{}]", escape(s, true)),
                    Ty::Path => self.resolve_path(file, a.line, s),
                    Ty::Number => match s.trim().replace(',', ".").parse::<f64>() {
                        Ok(n) if n.is_finite() => format!("{n:?}"),
                        // `NaN`/`inf` parsen erfolgreich, sind in Typst aber kein Zahlenliteral.
                        Ok(_) => bad(self, "a finite number"),
                        Err(_) => bad(self, "a number"),
                    },
                    Ty::Int => match s.trim().parse::<i64>() {
                        Ok(n) => n.to_string(),
                        Err(_) => bad(self, "an integer"),
                    },
                    Ty::Bool => match s.trim().to_lowercase().as_str() {
                        "true" | "ja" | "wahr" => "true".into(),
                        "false" | "nein" | "falsch" => "false".into(),
                        _ => bad(self, "true or false"),
                    },
                    Ty::Length => css::length(s).unwrap_or_else(|_| bad(self, "a length such as 3cm")),
                    Ty::Color => front::color_to_typst(s).unwrap_or_else(|_| bad(self, "a color such as #e63946")),
                    Ty::Date => match crate::value::parse_date(s) {
                        Some((y, m, d)) => format!("std.datetime(year: {y}, month: {m}, day: {d})"),
                        None => bad(self, "a YYYY-MM-DD date"),
                    },
                }
            }
        }
    }

    // ── Blöcke ────────────────────────────────────────────────────
}

/// Enthält der Typ – auch verschachtelt – einen Dateipfad?
pub(super) fn hat_pfad(ty: &Ty) -> bool {
    match ty {
        Ty::Path => true,
        Ty::List(inner) => hat_pfad(inner),
        Ty::Object(fields) => fields.iter().any(|f| hat_pfad(&f.ty)),
        _ => false,
    }
}

/// Typst-Code, der alle Pfadwerte in `value` relativ zu `dir` auflöst – auch in
/// Objekten und Objektlisten. Attributwerte gelten relativ zur aufrufenden Datei,
/// Standardwerte relativ zur Datei der Komponente.
pub(super) fn resolve_paths(ty: &Ty, value: &str, dir: &str, depth: usize) -> Option<String> {
    if !hat_pfad(ty) {
        return None;
    }
    Some(match ty {
        Ty::Path => format!("__pp_resolve({}, {value})", quote(dir)),
        Ty::List(inner) => {
            let item = resolve_paths(inner, &format!("__q{depth}"), dir, depth + 1)?;
            format!("if {value} == none {{ none }} else {{ __pp_iter({value}).map(__q{depth} => {item}) }}")
        }
        Ty::Object(fields) => {
            let updates: Vec<String> = fields
                .iter()
                .filter_map(|f| {
                    let v = format!("__o{depth}.at({}, default: none)", quote(&f.name));
                    resolve_paths(&f.ty, &v, dir, depth + 1).map(|code| format!("{}: {code}", quote(&f.name)))
                })
                .collect();
            if updates.is_empty() {
                value.to_string()
            } else {
                format!(
                    "{{ let __o{depth} = {value}; if __o{depth} == none {{ none }} else {{ __o{depth} + ({}) }} }}",
                    updates.join(", ")
                )
            }
        }
        _ => value.to_string(),
    })
}
