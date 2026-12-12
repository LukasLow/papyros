// ── papyros Prelude ──────────────────────────────────────────────
// Standardschrift: Atkinson Hyperlegible (eingebaut), Formeln in New Computer Modern Math
#set std.text(font: ("Atkinson Hyperlegible", "Libertinus Serif"))
#show std.math.equation: set std.text(font: ("New Computer Modern Math",))
#let __pp_iter(x) = if x == none { () } else if std.type(x) == std.dictionary { x.pairs() } else { x }
#let __pp_len(x) = if x == none { 0 } else { x.len() }
#let __pp_sum(x) = { let xs = __pp_iter(x); if xs.len() == 0 { 0 } else { xs.sum() } }
#let __pp_min(..a) = { let p = a.pos(); if p.len() == 1 and std.type(p.at(0)) == std.array { std.calc.min(..p.at(0)) } else { std.calc.min(..p) } }
#let __pp_max(..a) = { let p = a.pos(); if p.len() == 1 and std.type(p.at(0)) == std.array { std.calc.max(..p.at(0)) } else { std.calc.max(..p) } }
#let __pp_at(x, i) = if std.type(x) == std.dictionary { x.at(std.str(i), default: none) } else { x.at(i) }
#let __pp_slice(x, a, b) = {
  let n = x.len()
  let s = if a == none { 0 } else if a < 0 { std.calc.max(0, n + a) } else { std.calc.min(n, a) }
  let e = if b == none { n } else if b < 0 { std.calc.max(0, n + b) } else { std.calc.min(n, b) }
  if e <= s { if std.type(x) == std.str { "" } else { () } } else { x.slice(s, e) }
}
#let __pp_str(x) = if x == none { "" } else if std.type(x) == std.str or std.type(x) == std.content { x } else { std.str(x) }
#let __pp_resolve(dir, p) = if p == none or p == "" { none } else if p.starts-with("/") { p } else { dir + p }
#let __pp_num(x) = if std.type(x) == std.str { std.float(x.replace(",", ".")) } else { std.float(x) }
#let __pp_len_val(x) = if std.type(x) == std.str {
  let s = x.trim()
  if s.ends-with("mm") { std.float(s.slice(0, -2)) * 1mm }
  else if s.ends-with("cm") { std.float(s.slice(0, -2)) * 1cm }
  else if s.ends-with("pt") { std.float(s.slice(0, -2)) * 1pt }
  else if s.ends-with("in") { std.float(s.slice(0, -2)) * 1in }
  else if s.ends-with("em") { std.float(s.slice(0, -2)) * 1em }
  else if s.ends-with("px") { std.float(s.slice(0, -2)) * 0.75pt }
  else if s.ends-with("%") { std.float(s.slice(0, -1)) * 1% }
  else if s.ends-with("fr") { std.float(s.slice(0, -2)) * 1fr }
  else { std.float(s) * 1pt }
} else { x }
#let __pp_color_val(x) = if std.type(x) == std.str { std.rgb(x.trim()) } else { x }
#let __pp_is_en() = std.lower(__pp_lang).starts-with("en")
#let __pp_fmt(x, digits) = {
  let neg = x < 0
  let p = std.calc.pow(10, digits)
  let scaled = std.int(std.calc.round(std.calc.abs(x) * p))
  let ip = std.calc.quo(scaled, p)
  let fp = std.calc.rem(scaled, p)
  let thousands = if __pp_is_en() { "," } else { "." }
  let decimal = if __pp_is_en() { "." } else { "," }
  let groups = std.str(ip).clusters().rev().chunks(3).map(c => c.rev().join()).rev().join(thousands)
  let f = std.str(fp)
  while f.len() < digits { f = "0" + f }
  (if neg and scaled != 0 { "−" } else { "" }) + groups + (if digits > 0 { decimal + f } else { "" })
}
#let __pp_f_num(x, ..a) = if x == none { "" } else {
  let n = __pp_num(x)
  let d = a.pos().at(0, default: if std.calc.round(n) == n { 0 } else { 2 })
  __pp_fmt(n, d)
}
#let __pp_f_currency(x, ..a) = if x == none { "" } else {
  let code = std.upper(std.str(a.pos().at(0, default: "EUR")))
  let val = __pp_fmt(__pp_num(x), 2)
  if __pp_is_en() {
    if code == "USD" { "$" + val }
    else if code == "EUR" { "€" + val }
    else if code == "GBP" { "£" + val }
    else { code + "\u{a0}" + val }
  } else {
    if code == "EUR" { val + "\u{a0}€" }
    else if code == "USD" { val + "\u{a0}$" }
    else if code == "GBP" { val + "\u{a0}£" }
    else { val + "\u{a0}" + code }
  }
}
#let __pp_f_eur(x, ..a) = __pp_f_currency(x, "EUR")
#let __pp_f_percent(x, ..a) = if x == none { "" } else {
  let val = __pp_fmt(__pp_num(x) * 100, a.pos().at(0, default: 0))
  if __pp_is_en() { val + "%" } else { val + "\u{a0}%" }
}
#let __pp_f_upper(x, ..a) = std.upper(x)
#let __pp_f_lower(x, ..a) = std.lower(x)
#let __pp_f_str(x, ..a) = __pp_str(x)
#let __pp_f_round(x, ..a) = std.calc.round(x, digits: a.pos().at(0, default: 0))
#let __pp_f_default(x, ..a) = if x == none or x == "" or x == () { a.pos().at(0, default: "") } else { x }
#let __pp_f_join(x, ..a) = __pp_iter(x).map(__pp_str).join(a.pos().at(0, default: ", "))
#let __pp_months_de = ("Januar", "Februar", "März", "April", "Mai", "Juni", "Juli", "August", "September", "Oktober", "November", "Dezember")
#let __pp_months_en = ("January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December")
#let __pp_months_short_de = ("Jan", "Feb", "Mär", "Apr", "Mai", "Jun", "Jul", "Aug", "Sep", "Okt", "Nov", "Dez")
#let __pp_months_short_en = ("Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec")
#let __pp_date(x) = if x == none { none } else if std.type(x) == std.datetime { x } else {
  let p = std.str(x).split("-")
  std.datetime(year: std.int(p.at(0)), month: std.int(p.at(1)), day: std.int(p.at(2).slice(0, 2)))
}
#let __pp_f_date(x, ..a) = {
  let d = __pp_date(x)
  if d == none { return "" }
  let pad(n) = if n < 10 { "0" + std.str(n) } else { std.str(n) }
  let default_fmt = if __pp_is_en() { "MMMM D, YYYY" } else { "DD.MM.YYYY" }
  let fmt = a.pos().at(0, default: default_fmt)
  let months = if __pp_is_en() { __pp_months_en } else { __pp_months_de }
  let months_short = if __pp_is_en() { __pp_months_short_en } else { __pp_months_short_de }
  // Erst numerische Platzhalter (inkl. D), danach Monatsnamen (damit "D" in "December" nicht ersetzt wird)
  fmt
    .replace("YYYY", std.str(d.year()))
    .replace("MMMM", "\u{1}")
    .replace("MMM", "\u{2}")
    .replace("MM", pad(d.month()))
    .replace("DD", pad(d.day()))
    .replace("D.", std.str(d.day()) + ".")
    .replace("D", std.str(d.day()))
    .replace("\u{1}", months.at(d.month() - 1))
    .replace("\u{2}", months_short.at(d.month() - 1))
}
#let __pp_obj(x, defaults, required, name) = {
  if x == none { return none }
  if std.type(x) != std.dictionary { std.panic("`" + name + "` muss ein Objekt sein") }
  for k in required { if k not in x { std.panic("Feld `" + name + "." + k + "` fehlt") } }
  defaults + x
}
#let __pp_fill() = if std.type(std.text.fill) == std.color { std.text.fill.to-hex() } else { "#000000" }
#let __pp_truthy(x) = not (x == none or x == false or x == "" or x == 0 or x == () or x == (:))
#let __pp_slot(slots, name) = {
  let k = std.lower(name).replace("-", "").replace("_", "").replace(" ", "")
  if k in slots { slots.at(k) } else { none }
}
// Enthält ein Slot-/Body-Inhalt etwas Sichtbares? (leere Blöcke zählen nicht)
#let __pp_has(c) = if c == none { false } else if std.type(c) == std.content { c.fields().len() > 0 } else { true }
// Mehrzeilige Texte aus Props: ein echtes oder geschriebenes "\n" wird zum Zeilenumbruch.
#let __pp_lines(s) = std.str(s).replace("\\n", "\n").split("\n").map(l => l.trim()).filter(l => l != "").join(std.linebreak())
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
#let page = context std.counter(std.page).display()
#let pages = context std.counter(std.page).final().first()
// ── Ende Prelude ─────────────────────────────────────────────────
