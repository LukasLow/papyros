// ── papyros Prelude ──────────────────────────────────────────────
// Standardschrift: Atkinson Hyperlegible (eingebaut), Formeln in New Computer Modern Math
#set std.text(font: ("Atkinson Hyperlegible", "Libertinus Serif"))
#show std.math.equation: set std.text(font: ("New Computer Modern Math",))
// `budget` ist das lexikalisch weitergereichte Gesamtbudget (`__pp_budget`): verschachtelte
// Schleifen/Comprehensions teilen es durch die Länge der äußeren Sequenz, sodass das Produkt
// aller Schleifenlängen `max_total_iterations` nicht überschreiten kann.
#let __pp_iter(x, budget: auto) = {
  let seq = if x == none { () } else if std.type(x) == std.dictionary { x.pairs() } else if std.type(x) == std.str { x.clusters() } else { x }
  if std.type(seq) == std.array {
    if __pp_max_iter != none and seq.len() > __pp_max_iter {
      std.panic("loop iteration limit exceeded (" + std.str(seq.len()) + " items, max " + std.str(__pp_max_iter) + ")")
    }
    if budget != auto and budget != none and seq.len() > budget {
      std.panic("total loop iteration budget exceeded: nested loops would run more than " + std.str(__pp_max_total) + " iterations")
    }
  }
  seq
}
#let __pp_split(budget, n) = if budget == none { none } else { std.calc.quo(budget, std.calc.max(n, 1)) }
// Wiederholung (`"ab" * n`, `[x] * n`) mit Größenlimit im Sandbox-Modus.
#let __pp_mul(a, b) = {
  if __pp_max_total != none {
    let (seq, n) = if std.type(b) == std.int and std.type(a) in (std.str, std.array, std.content) { (a, b) } else if std.type(a) == std.int and std.type(b) in (std.str, std.array, std.content) { (b, a) } else { (none, 0) }
    if seq != none {
      let size = if std.type(seq) == std.content { n } else { seq.len() * n }
      if size > __pp_max_total {
        std.panic("repetition too large (" + std.str(size) + " elements, max " + std.str(__pp_max_total) + ")")
      }
    }
  }
  a * b
}
#let __pp_range(..a) = {
  let p = a.pos()
  let step = a.named().at("step", default: 1)
  if __pp_max_iter != none and step != 0 {
    let start = if p.len() >= 2 { p.at(0) } else { 0 }
    let stop = if p.len() >= 2 { p.at(1) } else if p.len() == 1 { p.at(0) } else { 0 }
    let span = stop - start
    let est = if (span > 0 and step > 0) or (span < 0 and step < 0) {
      std.calc.ceil(std.calc.abs(span) / std.calc.abs(step))
    } else { 0 }
    if est > __pp_max_iter {
      std.panic("range iteration limit exceeded (" + std.str(est) + " items, max " + std.str(__pp_max_iter) + ")")
    }
  }
  std.range(..a)
}
#let __pp_len(x) = if x == none { 0 } else if std.type(x) == std.str { x.clusters().len() } else { x.len() }
#let __pp_sum(x, start: none) = {
  let xs = __pp_iter(x)
  if xs.len() == 0 { if start == none { 0 } else { start } }
  else if start == none { xs.sum() }
  else { start + xs.sum() }
}
#let __pp_min(..a) = {
  let p = a.pos()
  let xs = if p.len() == 1 and std.type(p.at(0)) == std.array { p.at(0) } else { p }
  if xs.len() == 0 { a.named().at("default", default: none) } else { std.calc.min(..xs) }
}
#let __pp_max(..a) = {
  let p = a.pos()
  let xs = if p.len() == 1 and std.type(p.at(0)) == std.array { p.at(0) } else { p }
  if xs.len() == 0 { a.named().at("default", default: none) } else { std.calc.max(..xs) }
}
#let __pp_mod(a, b) = {
  let r = std.calc.rem(a, b)
  if r != 0 and ((r < 0) != (b < 0)) { r + b } else { r }
}
#let __pp_at(x, i) = if std.type(x) == std.dictionary { x.at(std.str(i), default: none) } else if std.type(x) == std.str { x.clusters().at(i) } else { x.at(i) }
#let __pp_slice(x, a, b) = {
  let is_str = std.type(x) == std.str
  let seq = if is_str { x.clusters() } else { x }
  let n = seq.len()
  let s = if a == none { 0 } else if a < 0 { std.calc.max(0, n + a) } else { std.calc.min(n, a) }
  let e = if b == none { n } else if b < 0 { std.calc.max(0, n + b) } else { std.calc.min(n, b) }
  if e <= s { if is_str { "" } else { () } } else if is_str { seq.slice(s, e).join() } else { seq.slice(s, e) }
}
#let __pp_str(x) = if x == none { "" } else if std.type(x) == std.str or std.type(x) == std.content { x } else { std.str(x) }
#let __pp_concat(..parts) = {
  let ps = parts.pos().map(__pp_str)
  if ps.len() == 0 { "" }
  else if ps.any(p => std.type(p) == std.content) {
    ps.map(p => if std.type(p) == std.content { p } else { [#p] }).join()
  } else {
    ps.join()
  }
}
#let __pp_join(xs, sep) = {
  let ps = __pp_iter(xs).map(__pp_str)
  if ps.len() == 0 { "" }
  else if ps.any(p => std.type(p) == std.content) or std.type(sep) == std.content {
    let s = if std.type(sep) == std.content { sep } else { [#sep] }
    ps.map(p => if std.type(p) == std.content { p } else { [#p] }).join(s)
  } else {
    ps.join(sep)
  }
}
#let __pp_resolve(dir, p) = if p == none or p == "" { none } else if p.starts-with("/") { p } else { dir + p }
#let __pp_num(x) = if std.type(x) == std.str { std.float(x.replace(",", ".")) } else { std.float(x) }
#let __pp_len_val(x) = if std.type(x) == std.int or std.type(x) == std.float {
  x * 1pt
} else if std.type(x) == std.str {
  let s = x.trim()
  if s.ends-with("rem") { std.float(s.slice(0, -3)) * 1em }
  else if s.ends-with("mm") { std.float(s.slice(0, -2)) * 1mm }
  else if s.ends-with("cm") { std.float(s.slice(0, -2)) * 1cm }
  else if s.ends-with("pt") { std.float(s.slice(0, -2)) * 1pt }
  else if s.ends-with("in") { std.float(s.slice(0, -2)) * 1in }
  else if s.ends-with("em") { std.float(s.slice(0, -2)) * 1em }
  else if s.ends-with("px") { std.float(s.slice(0, -2)) * 0.75pt }
  else if s.ends-with("vw") { std.float(s.slice(0, -2)) * 1% }
  else if s.ends-with("vh") { std.float(s.slice(0, -2)) * 1% }
  else if s.ends-with("%") { std.float(s.slice(0, -1)) * 1% }
  else if s.ends-with("fr") { std.float(s.slice(0, -2)) * 1fr }
  else { std.float(s) * 1pt }
} else { x }
// `__pp_named_colors` wird aus `value.rs` erzeugt (vor diesem Prelude) – eine Farbtabelle für Rust und Typst.
#let __pp_color_val(x) = if x == none { none } else if std.type(x) == std.str {
  let s = x.trim()
  let lo = std.lower(s)
  if lo == "transparent" or lo == "none" { none }
  else if lo in __pp_named_colors { std.rgb(__pp_named_colors.at(lo)) }
  else { std.rgb(s) }
} else { x }
#let __pp_font_val(x) = if std.type(x) == std.str or std.type(x) == std.array { x } else { std.str(x) }
#let __pp_angle_val(x) = if std.type(x) == std.str {
  let s = x.trim()
  if s.ends-with("deg") { std.float(s.slice(0, -3)) * 1deg }
  else if s.ends-with("grad") { std.float(s.slice(0, -4)) * 0.9deg }
  else if s.ends-with("rad") { std.float(s.slice(0, -3)) * 1rad }
  else if s.ends-with("turn") { std.float(s.slice(0, -4)) * 360deg }
  else { std.float(s) * 1deg }
} else { x }
// Sprachabhängige Filter bekommen die Sprache der Datei als Argument
// (`lang:` aus `expr.rs`) – eine Komponente mit eigenem `lang:` wirkt so auch
// auf `eur`, `num`, `percent` und `date`, ohne die Dokumentsprache zu ändern.
#let __pp_is_en(lang: __pp_lang) = std.lower(lang).starts-with("en")
#let __pp_lang_von(a) = a.named().at("lang", default: __pp_lang)
#let __pp_fmt(x, digits, lang: __pp_lang) = {
  let d = std.calc.max(0, std.int(std.calc.round(digits)))
  let neg = x < 0
  let p = std.calc.pow(10, d)
  let scaled = std.int(std.calc.round(std.calc.abs(x) * p))
  let ip = std.calc.quo(scaled, p)
  let fp = std.calc.rem(scaled, p)
  let thousands = if __pp_is_en(lang: lang) { "," } else { "." }
  let decimal = if __pp_is_en(lang: lang) { "." } else { "," }
  let groups = std.str(ip).clusters().rev().chunks(3).map(c => c.rev().join()).rev().join(thousands)
  let f = std.str(fp)
  while f.len() < d { f = "0" + f }
  (if neg and scaled != 0 { "−" } else { "" }) + groups + (if d > 0 { decimal + f } else { "" })
}
#let __pp_f_num(x, ..a) = if x == none { "" } else {
  let n = __pp_num(x)
  let d = a.pos().at(0, default: if std.calc.round(n) == n { 0 } else { 2 })
  __pp_fmt(n, d, lang: __pp_lang_von(a))
}
#let __pp_f_currency(x, ..a) = if x == none { "" } else {
  let code = std.upper(std.str(a.pos().at(0, default: "EUR")))
  let n = __pp_num(x)
  let neg = n < 0 and std.int(std.calc.round(std.calc.abs(n) * 100)) != 0
  let lang = __pp_lang_von(a)
  let val = __pp_fmt(std.calc.abs(n), 2, lang: lang)
  let sign = if neg { "−" } else { "" }
  if __pp_is_en(lang: lang) {
    if code == "USD" { sign + "$" + val }
    else if code == "EUR" { sign + "€" + val }
    else if code == "GBP" { sign + "£" + val }
    else { sign + code + "\u{a0}" + val }
  } else {
    if code == "EUR" { sign + val + "\u{a0}€" }
    else if code == "USD" { sign + val + "\u{a0}$" }
    else if code == "GBP" { sign + val + "\u{a0}£" }
    else { sign + val + "\u{a0}" + code }
  }
}
#let __pp_f_eur(x, ..a) = __pp_f_currency(x, "EUR", lang: __pp_lang_von(a))
#let __pp_f_percent(x, ..a) = if x == none { "" } else {
  let lang = __pp_lang_von(a)
  let val = __pp_fmt(__pp_num(x) * 100, a.pos().at(0, default: 0), lang: lang)
  if __pp_is_en(lang: lang) { val + "%" } else { val + "\u{a0}%" }
}
#let __pp_f_upper(x, ..a) = if x == none { "" } else { std.upper(__pp_str(x)) }
#let __pp_f_lower(x, ..a) = if x == none { "" } else { std.lower(__pp_str(x)) }
#let __pp_f_str(x, ..a) = __pp_str(x)
#let __pp_f_round(x, ..a) = if x == none { none } else { std.calc.round(__pp_num(x), digits: std.int(a.pos().at(0, default: 0))) }
#let __pp_f_default(x, ..a) = if x == none or x == "" or x == () { a.pos().at(0, default: "") } else { x }
#let __pp_f_join(x, ..a) = __pp_join(x, a.pos().at(0, default: ", "))
#let __pp_months_de = ("Januar", "Februar", "März", "April", "Mai", "Juni", "Juli", "August", "September", "Oktober", "November", "Dezember")
#let __pp_months_en = ("January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December")
#let __pp_months_short_de = ("Jan", "Feb", "Mär", "Apr", "Mai", "Jun", "Jul", "Aug", "Sep", "Okt", "Nov", "Dez")
#let __pp_months_short_en = ("Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec")
// Datumsregeln wie in `value.rs` (Rust): einstellige Tage/Monate sind erlaubt,
// unmögliche Monate/Tage (`2026-13-99`, `2026-02-30`) nicht.
#let __pp_is_digits(s) = s.len() > 0 and s.clusters().all(c => c >= "0" and c <= "9")
#let __pp_is_leap_year(y) = std.calc.rem(y, 4) == 0 and (std.calc.rem(y, 100) != 0 or std.calc.rem(y, 400) == 0)
#let __pp_days_in_month(y, m) = {
  if m == 2 { if __pp_is_leap_year(y) { 29 } else { 28 } }
  else if m == 4 or m == 6 or m == 9 or m == 11 { 30 }
  else { 31 }
}
#let __pp_date(x) = if x == none { none } else if std.type(x) == std.datetime { x } else {
  let s = std.str(x).trim()
  let bad() = std.panic("invalid date `" + s + "` (expected YYYY-MM-DD)")
  // Uhrzeit-Suffix abschneiden: `2026-12-06T10:11:12.000Z`
  let date_part = s.split("T").at(0).split("t").at(0).split(" ").at(0)
  let p = date_part.split("-")
  if p.len() != 3 or not __pp_is_digits(p.at(0)) or not __pp_is_digits(p.at(1)) or not __pp_is_digits(p.at(2)) { bad() }
  let y = std.int(p.at(0))
  let m = std.int(p.at(1))
  let d = std.int(p.at(2))
  if m < 1 or m > 12 or d < 1 or d > __pp_days_in_month(y, m) { bad() }
  std.datetime(year: y, month: m, day: d)
}
// Wortzeichen für die Platzhalter-Ersetzung: Buchstaben und Ziffern gehören zu Wörtern,
// damit `STAMMDATEN` oder `PROGRAMM` unangetastet bleiben.
#let __pp_is_word(ch) = (ch >= "a" and ch <= "z") or (ch >= "A" and ch <= "Z") or (ch >= "0" and ch <= "9")
#let __pp_f_date(x, ..a) = {
  let d = __pp_date(x)
  if d == none { return "" }
  let pad(n) = if n < 10 { "0" + std.str(n) } else { std.str(n) }
  let lang = __pp_lang_von(a)
  let default_fmt = if __pp_is_en(lang: lang) { "MMMM D, YYYY" } else { "DD.MM.YYYY" }
  let fmt = a.pos().at(0, default: default_fmt)
  let months = if __pp_is_en(lang: lang) { __pp_months_en } else { __pp_months_de }
  let months_short = if __pp_is_en(lang: lang) { __pp_months_short_en } else { __pp_months_short_de }
  let cs = fmt.clusters()
  let n = cs.len()
  let out = ""
  let i = 0
  while i < n {
    // Platzhalter greifen nur als eigenes Wort – `STAMMDATEN` und `PROGRAMM` bleiben Text.
    let prev_word = i > 0 and __pp_is_word(cs.at(i - 1))
    let rem = cs.slice(i).join()
    // Steht nach dem Platzhalter der Länge `k` ein Wortzeichen?
    let ends_word(k) = i + k < n and __pp_is_word(cs.at(i + k))
    if not prev_word and rem.starts-with("YYYY") and not ends_word(4) {
      out += std.str(d.year()); i += 4
    } else if not prev_word and rem.starts-with("MMMM") and not ends_word(4) {
      out += months.at(d.month() - 1); i += 4
    } else if not prev_word and rem.starts-with("MMM") and not ends_word(3) {
      out += months_short.at(d.month() - 1); i += 3
    } else if not prev_word and rem.starts-with("MM") and not ends_word(2) {
      out += pad(d.month()); i += 2
    } else if not prev_word and rem.starts-with("DD") and not ends_word(2) {
      out += pad(d.day()); i += 2
    } else if not prev_word and cs.at(i) == "M" and not ends_word(1) {
      out += std.str(d.month()); i += 1
    } else if not prev_word and cs.at(i) == "D" and not ends_word(1) {
      out += std.str(d.day()); i += 1
    } else {
      out += cs.at(i); i += 1
    }
  }
  out
}
// Objekt-Schlüssel wie Attributnamen behandeln (`norm_key` in Rust): `first_name`,
// `first-name` und `firstName` treffen dasselbe deklarierte Feld.
#let __pp_norm_key(s) = std.lower(std.str(s)).replace("-", "").replace("_", "").replace(" ", "")
#let __pp_obj(x, defaults, required, name) = {
  if x == none { return none }
  if std.type(x) != std.dictionary { std.panic("`" + name + "` must be an object") }
  let std_werte = if std.type(defaults) == std.dictionary { defaults } else { (:) }
  let felder = (:)
  for (k, _) in std_werte.pairs() { felder.insert(__pp_norm_key(k), k) }
  let werte = (:)
  for (k, v) in x.pairs() { werte.insert(felder.at(__pp_norm_key(k), default: k), v) }
  let o = std_werte + werte
  for k in required { if k not in o or o.at(k) == none { std.panic("missing field `" + name + "." + k + "`") } }
  o
}
#let __pp_fill() = if std.type(std.text.fill) == std.color { std.text.fill.to-hex() } else { "#000000" }
#let __pp_truthy(x) = not (x == none or x == false or x == "" or x == 0 or x == () or x == (:) or x == [])
#let __pp_sorted(x, key: none, reverse: false) = {
  let xs = __pp_iter(x)
  let out = if key != none { xs.sorted(key: key) } else { xs.sorted() }
  if __pp_truthy(reverse) { out.rev() } else { out }
}
#let __pp_slot(slots, name) = {
  let k = std.lower(name).replace("-", "").replace("_", "").replace(" ", "")
  if k in slots { slots.at(k) } else { none }
}
// Enthält ein Slot-/Body-Inhalt etwas Sichtbares? (leere Blöcke zählen nicht)
#let __pp_has(c) = if c == none { false } else if std.type(c) == std.content { c.fields().len() > 0 } else { true }
// Mehrzeilige Texte aus Props: ein echtes oder geschriebenes "\n" wird zum Zeilenumbruch.
#let __pp_lines(s) = std.str(s).replace("\\n", "\n").split("\n").map(l => l.trim()).filter(l => l != "").join(std.linebreak())
#let __pp_f_lines(s, ..a) = __pp_lines(s)
// Spaltentext normalisieren (String, Zeilen-Array oder `{title?, lines}`-Objekt) für `std/comp/letter-footer`.
#let __pp_col_text(c) = if c == none { "" } else if std.type(c) == std.array {
  let lines = c.filter(x => x != none).map(__pp_str).map(l => l.trim()).filter(l => l != "")
  if lines.len() == 0 { "" } else { lines.join("\n") }
} else if std.type(c) == std.dictionary {
  let parts = ()
  if "title" in c and c.at("title") != none and __pp_str(c.at("title")).trim() != "" {
    parts.push(__pp_str(c.at("title")).trim())
  }
  if "lines" in c and std.type(c.at("lines")) == std.array {
    for l in c.at("lines") {
      if l != none and __pp_str(l).trim() != "" { parts.push(__pp_str(l).trim()) }
    }
  }
  if parts.len() == 0 { "" } else { parts.join("\n") }
} else { __pp_str(c) }
// Wert sicher in Inline-SVG einsetzen (Farben als Hex, XML-Sonderzeichen escapen).
#let __pp_svg_val(x) = {
  let s = if x == none { "" } else if std.type(x) == std.color { x.to-hex() } else { __pp_str(x) }
  s.replace("&", "&amp;").replace("<", "&lt;").replace(">", "&gt;").replace("\"", "&quot;").replace("'", "&apos;")
}
// Seitenzahlen: `#set page(numbering: …)` in einer Komponente erreicht keine Seite,
// weil der Komponenten-Block leer ist. `<page-number>` merkt sich das Format deshalb
// in einem State, den die Fußzeile hier liest.
#let __pp_page_fmt = std.state("__pp_page_fmt", none)
// Muster mit Gesamtzahl ("1 / 1", "1 von 3") brauchen beide Zählerstände.
#let __pp_page_both(f) = f.contains("/") or f.contains(" von ") or f.contains(" of ")
#let __pp_page_number() = context {
  let f = __pp_page_fmt.get()
  if f == none or f == "" { none } else {
    std.align(std.center, std.counter(std.page).display(f, both: __pp_page_both(f)))
  }
}
#set std.page(footer: __pp_page_number())
// Verweise auf Überschriften ohne Nummer zeigen den Titel als Link
#show std.ref: it => {
  let el = it.element
  if el != none and el.func() == std.heading and el.numbering == none {
    std.link(el.location(), el.body)
  } else { it }
}
#let lang = __pp_lang
#let doc_lang = __pp_lang
#let __pp_table_cols = none
#let __pp_table_repeat = true
// Laufzeit-Seitenränder für `position: fixed`: liest `std.page.margin` im `context`
// und löst `auto`, relative Längen sowie `inside`/`outside` (gespiegelte Ränder) auf.
#let __pp_resolve_len(v, basis) = {
  if std.type(v) == std.relative {
    v.length + (if std.type(basis) == std.length { v.ratio * basis } else { 0pt })
  } else if std.type(v) == std.ratio {
    if std.type(basis) == std.length { v * basis } else { 0pt }
  } else {
    v
  }
}
#let __pp_page_margin(side) = {
  let m = std.page.margin
  let auto_m = if std.type(std.page.width) == std.length and std.type(std.page.height) == std.length {
    std.calc.min(std.page.width, std.page.height) * 2.5 / 21
  } else { 2.5cm }
  let basis = if side == "left" or side == "right" { std.page.width } else { std.page.height }
  let raw = if m == auto {
    auto
  } else if std.type(m) != std.dictionary {
    m
  } else if side in m {
    m.at(side)
  } else if (side == "left" or side == "right") and ("inside" in m or "outside" in m) {
    let odd = std.calc.rem(std.counter(std.page).get().first(), 2) == 1
    let left_bind = std.page.binding == std.left
    let is_inside = (side == "left" and odd == left_bind) or (side == "right" and odd != left_bind)
    let key = if is_inside { "inside" } else { "outside" }
    m.at(key, default: m.at("x", default: m.at("rest", default: auto)))
  } else if (side == "left" or side == "right") and "x" in m {
    m.at("x")
  } else if (side == "top" or side == "bottom") and "y" in m {
    m.at("y")
  } else {
    m.at("rest", default: auto)
  }
  if raw == auto { auto_m } else { __pp_resolve_len(raw, basis) }
}
// `page` und `pages` formatieren gleich: Muster aus `@page`/`#set page(numbering: …)`
// oder aus `<page-number format="…"/>` (Zustand `__pp_page_fmt`). Muster mit Gesamtzahl
// ("1 / 1", "1 von 3") werden geteilt – `page` nimmt den ersten, `pages` den letzten Teil.
#let __pp_page_parts(f) = {
  if f == none or std.type(f) != std.str { return ("", "") }
  let s = std.str(f).trim()
  if s == "" { ("", "") }
  else if s.contains(" von ") { (s.split(" von ").at(0), s.split(" von ").at(-1)) }
  else if s.contains(" of ") { (s.split(" of ").at(0), s.split(" of ").at(-1)) }
  else if s.contains("/") { (s.split("/").at(0), s.split("/").at(-1)) }
  else { (s, s) }
}
#let __pp_page_fmt_now() = {
  let f = __pp_page_fmt.get()
  if f != none and f != "" { f } else { std.page.numbering }
}
#let page = context {
  let fmt = __pp_page_fmt_now()
  let teil = __pp_page_parts(fmt).at(0).trim()
  if teil == "" { std.counter(std.page).display() } else { std.counter(std.page).display(teil) }
}
#let pages = context {
  let n = std.counter(std.page).final().first()
  let teil = __pp_page_parts(__pp_page_fmt_now()).at(1).trim()
  if teil == "" { std.str(n) } else { std.numbering(teil, n) }
}
// ── QR-/Code-Generierung über virtuellen Asset-Pfad `/__pp_code/<kind>/<hex>.svg` ──
#let __pp_resolve_color_str(c, theme) = {
  if c == none { return none }
  let s = std.str(c).trim()
  if s == "" { return none }
  if s.starts-with("var(--") and s.ends-with(")") {
    let inner = s.slice(6, -1)
    let comma = inner.position(",")
    let tok = if comma != none { inner.slice(0, comma).trim() } else { inner.trim() }
    let fallback = if comma != none { inner.slice(comma + 1).trim() } else { s }
    theme.at(tok, default: fallback)
  } else {
    s
  }
}
#let __pp_hex_digits = ("0", "1", "2", "3", "4", "5", "6", "7", "8", "9", "a", "b", "c", "d", "e", "f")
#let __pp_hex_encode(s) = {
  let bs = std.array(std.bytes(s))
  bs.map(b => __pp_hex_digits.at(std.calc.quo(b, 16)) + __pp_hex_digits.at(std.calc.rem(b, 16))).join()
}
#let __pp_json_ready(v) = {
  let t = std.type(v)
  if t == std.datetime {
    v.display("[year]-[month]-[day]")
  } else if t == std.dictionary {
    let out = (:)
    for (k, val) in v.pairs() {
      if val != none { out.insert(k, __pp_json_ready(val)) }
    }
    out
  } else if t == std.array {
    v.map(x => __pp_json_ready(x))
  } else {
    v
  }
}
#let __pp_code_src(kind, params, theme, ext: ".svg") = {
  let clean = (:)
  for (k, v) in params.pairs() {
    if v == none { continue }
    if k in ("color", "background", "eye_color", "eye_dot_color", "logo_bg") {
      let c = __pp_resolve_color_str(v, theme)
      if c != none { clean.insert(k, c) }
    } else if k == "gradient" {
      let gs = __pp_iter(v).map(c => __pp_resolve_color_str(c, theme)).filter(c => c != none)
      if gs.len() > 0 { clean.insert(k, gs) }
    } else {
      clean.insert(k, __pp_json_ready(v))
    }
  }
  "/__pp_code/" + kind + "/" + __pp_hex_encode(std.json.encode(clean)) + ext
}
#let __pp_qr_src(params, theme) = __pp_code_src("qr", params, theme)
// ── Ende Prelude ─────────────────────────────────────────────────
