//! Ausdrücke `{…}`: konsequent Python-artige Syntax → Typst-Ausdruck.
//!
//! - Logik & Vergleiche: `and`, `or`, `not`, `in`, `not in`, `==`, `!=`, `<`, `<=`, `>`, `>=`
//! - Bedingung: `a if bedingung else b`
//! - Arithmetik: `+`, `-`, `*`, `/`, `//`, `%`, `**`
//! - Datenstrukturen: Listen `[1, 2]`, Comprehensions `[x * 2 for x in xs if x > 0]`,
//!   Dicts `{"a": 1, "b": 2}`, Index & Slices `xs[-1]`, `xs[1:3]`
//! - Strings & f-Strings: `"hallo"`, `f"Summe: {x | eur}"`
//! - Builtins: `len`, `sum`, `min`, `max`, `abs`, `round`, `int`, `float`, `str`, `bool`,
//!   `sorted`, `reversed`, `range`, `enumerate`, `any`, `all`, `sqrt`, `sin`, `cos`, `tan`,
//!   `asin`, `acos`, `atan`, `floor`, `ceil`, `log`, `ln`, `exp`, `pow`, `pi`
//! - Filter: `x | eur`, `x | currency("USD")`, `x | num(2)`, `x | date("DD.MM.YYYY")`
//! - Konstanten: `True`/`true`, `False`/`false`, `None`/`none`, `#e63946`, Längen (`2.5cm`, `50%`)

/// Rust-String → Typst-String-Literal.
pub fn quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => out.push_str(&format!("\\u{{{:x}}}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

pub const FILTERS: &[&str] =
    &["eur", "currency", "num", "percent", "date", "upper", "lower", "round", "default", "join", "str", "lines"];

const VALID_EXPR_UNITS: &[&str] = &["pt", "mm", "cm", "in", "em", "fr", "%", "deg", "rad"];

pub fn translate(src: &str) -> Result<String, String> {
    translate_lang(src, "")
}

/// Wie [`translate`], gibt aber die Sprache der Datei an die sprachabhängigen Filter
/// weiter (`eur`, `currency`, `num`, `percent`, `date`) – eine Komponente mit eigenem
/// `lang:` formatiert so unabhängig von der Dokumentsprache. Leer = Dokumentsprache.
pub fn translate_lang(src: &str, lang: &str) -> Result<String, String> {
    let src = src.trim();
    if src.is_empty() {
        return Err("empty expression".into());
    }
    let toks = tokenize(src)?;
    let mut p = Parser { toks, pos: 0, lang: lang.to_string() };
    let out = p.parse_expr()?;
    if !p.at_eof() {
        let tok = p.peek_text();
        return Err(unexpected_hint(tok));
    }
    Ok(out)
}

fn unexpected_hint(tok: &str) -> String {
    match tok {
        "&&" => "`&&` is not supported – use `and`".into(),
        "||" => "`||` is not supported – use `or`".into(),
        "!" => "`!` is not supported – use `not`".into(),
        "===" => "`===` is not supported – use `==`".into(),
        "!==" => "`!==` is not supported – use `!=`".into(),
        "?" => "`a ? b : c` is not supported – use Python syntax `b if a else c`".into(),
        other => format!("unexpected token `{other}` in expression"),
    }
}

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Ident(String),
    Number(String), // Zahl oder Länge (42, 3.14, 2.5cm, 50%)
    Str(String),    // roher Inhalt (unquoted)
    FStr(String),   // roher Inhalt eines f"..."-Strings (un-unescaped, damit {…} nicht doppelt unescaped wird)
    Color(String),  // #e63946
    Op(String),     // ==, !=, <=, >=, **, //, =>, +, -, *, /, %, <, >, |, =, etc.
    LParen,
    RParen,
    LBracket,
    RBracket,
    LBrace,
    RBrace,
    Comma,
    Colon,
    Dot,
}

impl Tok {
    fn display(&self) -> &str {
        match self {
            Tok::Ident(s) | Tok::Number(s) | Tok::Str(s) | Tok::FStr(s) | Tok::Color(s) | Tok::Op(s) => s,
            Tok::LParen => "(",
            Tok::RParen => ")",
            Tok::LBracket => "[",
            Tok::RBracket => "]",
            Tok::LBrace => "{",
            Tok::RBrace => "}",
            Tok::Comma => ",",
            Tok::Colon => ":",
            Tok::Dot => ".",
        }
    }
}

fn tokenize(src: &str) -> Result<Vec<Tok>, String> {
    let c: Vec<char> = src.chars().collect();
    let mut out = vec![];
    let mut i = 0;
    while i < c.len() {
        let ch = c[i];
        if ch.is_whitespace() {
            i += 1;
            continue;
        }
        // f-String: f"..." oder f'...'
        if (ch == 'f' || ch == 'F') && i + 1 < c.len() && (c[i + 1] == '"' || c[i + 1] == '\'') {
            let q = c[i + 1];
            i += 2;
            let s = read_fstring_raw(&c, &mut i, q)?;
            out.push(Tok::FStr(s));
            continue;
        }
        if ch == '"' || ch == '\'' {
            i += 1;
            let s = read_string(&c, &mut i, ch)?;
            out.push(Tok::Str(s));
            continue;
        }
        if ch == '#' {
            let start = i;
            i += 1;
            while i < c.len() && c[i].is_ascii_hexdigit() {
                i += 1;
            }
            let hex: String = c[start..i].iter().collect();
            if matches!(hex.len(), 4 | 5 | 7 | 9) {
                out.push(Tok::Color(hex));
                continue;
            }
            return Err(format!("invalid color `{hex}` (expected e.g. #e63946)"));
        }
        if ch.is_ascii_digit() {
            let start = i;
            while i < c.len() && c[i].is_ascii_digit() {
                i += 1;
            }
            if i < c.len() && c[i] == '.' && i + 1 < c.len() && c[i + 1].is_ascii_digit() {
                i += 1;
                while i < c.len() && c[i].is_ascii_digit() {
                    i += 1;
                }
            }
            // Wissenschaftliche Notation: 1e-3, 1.5e6
            if i < c.len() && (c[i] == 'e' || c[i] == 'E') {
                let save = i;
                i += 1;
                if i < c.len() && (c[i] == '+' || c[i] == '-') {
                    i += 1;
                }
                if i < c.len() && c[i].is_ascii_digit() {
                    while i < c.len() && c[i].is_ascii_digit() {
                        i += 1;
                    }
                } else {
                    i = save;
                }
            }
            // Optionale Einheit (cm, mm, pt, in, em, fr, deg, rad, %)
            if i < c.len() && (c[i].is_ascii_alphabetic() || c[i] == '%') {
                let u_start = i;
                if c[i] == '%' {
                    i += 1;
                } else {
                    while i < c.len() && c[i].is_ascii_alphabetic() {
                        i += 1;
                    }
                }
                let unit: String = c[u_start..i].iter().collect();
                if !VALID_EXPR_UNITS.contains(&unit.as_str()) {
                    return Err(format!(
                        "unbekannte Einheit `{unit}` an Zahl `{}` (erlaubt: {})",
                        c[start..i].iter().collect::<String>(),
                        VALID_EXPR_UNITS.join(", ")
                    ));
                }
            }
            out.push(Tok::Number(c[start..i].iter().collect()));
            continue;
        }
        if ch.is_alphabetic() || ch == '_' {
            let start = i;
            while i < c.len() && (c[i].is_alphanumeric() || c[i] == '_') {
                i += 1;
            }
            out.push(Tok::Ident(c[start..i].iter().collect()));
            continue;
        }
        let multi = ["===", "!==", "&&", "||", "==", "!=", "<=", ">=", "**", "//", "=>"]
            .into_iter()
            .find(|op| {
                let oc: Vec<char> = op.chars().collect();
                c[i..].starts_with(&oc)
            });
        if let Some(op) = multi {
            out.push(Tok::Op(op.to_string()));
            i += op.len();
            continue;
        }
        let tok = match ch {
            '(' => Tok::LParen,
            ')' => Tok::RParen,
            '[' => Tok::LBracket,
            ']' => Tok::RBracket,
            '{' => Tok::LBrace,
            '}' => Tok::RBrace,
            ',' => Tok::Comma,
            ':' => Tok::Colon,
            '.' => Tok::Dot,
            other => Tok::Op(other.to_string()),
        };
        out.push(tok);
        i += 1;
    }
    Ok(out)
}

/// Liest den rohen Inhalt eines f-Strings bis zum schließenden Quote `q` (auf Klammertiefe 0).
/// Escapes in Literal-Teilen werden erst in `translate_fstring` aufgelöst, damit Ausdrücke in `{…}`
/// nicht doppelt unescaped werden.
fn read_fstring_raw(c: &[char], i: &mut usize, q: char) -> Result<String, String> {
    let mut s = String::new();
    let mut brace_depth = 0i32;
    while *i < c.len() {
        let ch = c[*i];
        if brace_depth == 0 {
            if ch == q {
                *i += 1;
                return Ok(s);
            }
            if ch == '\\' && *i + 1 < c.len() {
                s.push(ch);
                s.push(c[*i + 1]);
                *i += 2;
                continue;
            }
            if ch == '{' {
                if *i + 1 < c.len() && c[*i + 1] == '{' {
                    s.push('{');
                    s.push('{');
                    *i += 2;
                    continue;
                }
                brace_depth = 1;
                s.push(ch);
                *i += 1;
                continue;
            }
            if ch == '}' && *i + 1 < c.len() && c[*i + 1] == '}' {
                s.push('}');
                s.push('}');
                *i += 2;
                continue;
            }
            s.push(ch);
            *i += 1;
        } else {
            // Innerhalb `{…}`: verschachtelte Strings und Klammern respektieren
            if ch == '"' || ch == '\'' {
                let inner_q = ch;
                s.push(ch);
                *i += 1;
                while *i < c.len() && c[*i] != inner_q {
                    if c[*i] == '\\' && *i + 1 < c.len() {
                        s.push(c[*i]);
                        s.push(c[*i + 1]);
                        *i += 2;
                    } else {
                        s.push(c[*i]);
                        *i += 1;
                    }
                }
                if *i < c.len() {
                    s.push(c[*i]);
                    *i += 1;
                }
                continue;
            }
            if ch == '{' {
                brace_depth += 1;
            } else if ch == '}' {
                brace_depth -= 1;
            }
            s.push(ch);
            *i += 1;
        }
    }
    Err("unterminated f-string".into())
}

fn read_string(c: &[char], i: &mut usize, q: char) -> Result<String, String> {
    let mut s = String::new();
    while *i < c.len() && c[*i] != q {
        if c[*i] == '\\' && *i + 1 < c.len() {
            *i += 1;
            match c[*i] {
                'n' => s.push('\n'),
                'r' => s.push('\r'),
                't' => s.push('\t'),
                '\\' => s.push('\\'),
                '"' => s.push('"'),
                '\'' => s.push('\''),
                other => {
                    s.push('\\');
                    s.push(other);
                }
            }
            *i += 1;
            continue;
        }
        s.push(c[*i]);
        *i += 1;
    }
    if *i >= c.len() {
        return Err("unterminated string".into());
    }
    *i += 1;
    Ok(s)
}

fn unescape_literal(s: &str) -> String {
    let c: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < c.len() {
        if c[i] == '\\' && i + 1 < c.len() {
            i += 1;
            match c[i] {
                'n' => out.push('\n'),
                'r' => out.push('\r'),
                't' => out.push('\t'),
                '\\' => out.push('\\'),
                '"' => out.push('"'),
                '\'' => out.push('\''),
                other => {
                    out.push('\\');
                    out.push(other);
                }
            }
            i += 1;
        } else {
            out.push(c[i]);
            i += 1;
        }
    }
    out
}

struct Parser {
    toks: Vec<Tok>,
    pos: usize,
    /// Sprache der Datei für sprachabhängige Filter (`lang:` aus dem Kopf).
    lang: String,
}

impl Parser {
    fn at_eof(&self) -> bool {
        self.pos >= self.toks.len()
    }

    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.pos)
    }

    fn peek_n(&self, n: usize) -> Option<&Tok> {
        self.toks.get(self.pos + n)
    }

    fn peek_text(&self) -> &str {
        self.peek().map_or("<Ende>", Tok::display)
    }

    fn next(&mut self) -> Option<Tok> {
        let t = self.toks.get(self.pos).cloned();
        if t.is_some() {
            self.pos += 1;
        }
        t
    }

    fn is_ident(&self, kw: &str) -> bool {
        matches!(self.peek(), Some(Tok::Ident(s)) if s == kw)
    }

    fn eat_ident(&mut self, kw: &str) -> bool {
        if self.is_ident(kw) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    fn is_op(&self, op: &str) -> bool {
        matches!(self.peek(), Some(Tok::Op(s)) if s == op)
    }

    fn eat_op(&mut self, op: &str) -> bool {
        if self.is_op(op) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    fn expect(&mut self, expected: &Tok) -> Result<(), String> {
        if self.peek() == Some(expected) {
            self.pos += 1;
            Ok(())
        } else {
            Err(format!("expected `{}`, found `{}`", expected.display(), self.peek_text()))
        }
    }

    /// Filter-Kette `x | num(2) | upper` über einem `or`-Ausdruck.
    fn parse_pipe(&mut self) -> Result<String, String> {
        let mut value = self.parse_or()?;
        while self.eat_op("|") {
            let name = match self.next() {
                Some(Tok::Ident(n)) => n,
                other => return Err(format!("expected filter name after `|`, found `{}`", other.as_ref().map_or("<end>", Tok::display))),
            };
            if !FILTERS.contains(&name.as_str()) {
                let hint = crate::diag::suggest(&name, FILTERS.iter().copied())
                    .map(|s| format!(" – did you mean `{s}`?"))
                    .unwrap_or_default();
                return Err(format!("unknown filter `{name}`{hint} (available: {})", FILTERS.join(", ")));
            }
            let args = if self.peek() == Some(&Tok::LParen) {
                self.pos += 1;
                let a = self.parse_call_args()?;
                self.expect(&Tok::RParen)?;
                a
            } else {
                vec![]
            };
            // Sprachabhängige Filter bekommen `lang:` mit; die übrigen ignorieren den
            // benannten Rest (`..a`) einfach.
            let has_explicit_lang = args.iter().any(|a| a.starts_with("lang:"));
            let lang = if self.lang.is_empty() || has_explicit_lang { String::new() } else { format!(", lang: {}", quote(&self.lang)) };
            value = if args.is_empty() {
                format!("__pp_f_{name}({value}{lang})")
            } else {
                format!("__pp_f_{name}({value}, {}{lang})", args.join(", "))
            };
        }
        Ok(value)
    }

    fn parse_expr(&mut self) -> Result<String, String> {
        // Python-Lambda: `lambda x: x * x` oder `lambda x, y: x + y`
        if self.eat_ident("lambda") {
            let mut params = vec![];
            if self.peek() != Some(&Tok::Colon) {
                loop {
                    match self.next() {
                        Some(Tok::Ident(p)) => params.push(p),
                        other => return Err(format!("expected parameter name in `lambda`, found `{}`", other.as_ref().map_or("<end>", Tok::display))),
                    }
                    if self.peek() == Some(&Tok::Comma) {
                        self.pos += 1;
                    } else {
                        break;
                    }
                }
            }
            self.expect(&Tok::Colon)?;
            let body = self.parse_expr()?;
            return Ok(format!("(({}) => {body})", params.join(", ")));
        }
        // Arrow-Lambda als Komfort-Fallback: `x => expr`
        if matches!(self.peek(), Some(Tok::Ident(_))) && matches!(self.peek_n(1), Some(Tok::Op(s)) if s == "=>") {
            let Some(Tok::Ident(p)) = self.next() else { unreachable!() };
            self.pos += 1; // =>
            let body = self.parse_expr()?;
            return Ok(format!("({p} => {body})"));
        }

        let left = self.parse_pipe()?;
        // Python-Bedingungsausdruck: `a if bedingung else b`
        if self.eat_ident("if") {
            let cond = self.parse_or()?;
            if !self.eat_ident("else") {
                return Err("`if` expression requires `else` (example: `\"yes\" if ok else \"no\"`)".into());
            }
            let els = self.parse_expr()?;
            return Ok(format!("(if __pp_truthy({cond}) {{ {left} }} else {{ {els} }})"));
        }
        Ok(left)
    }

    fn parse_or(&mut self) -> Result<String, String> {
        let mut left = self.parse_and()?;
        while self.eat_ident("or") {
            let right = self.parse_and()?;
            left = format!("({{ let __l = ({left}); if __pp_truthy(__l) {{ __l }} else {{ ({right}) }} }})");
        }
        Ok(left)
    }

    fn parse_and(&mut self) -> Result<String, String> {
        let mut left = self.parse_not()?;
        while self.eat_ident("and") {
            let right = self.parse_not()?;
            left = format!("({{ let __l = ({left}); if __pp_truthy(__l) {{ ({right}) }} else {{ __l }} }})");
        }
        Ok(left)
    }

    fn parse_not(&mut self) -> Result<String, String> {
        if self.eat_ident("not") {
            let inner = self.parse_not()?;
            return Ok(format!("(not __pp_truthy({inner}))"));
        }
        if self.is_op("!") {
            return Err("`!` is not supported – use `not`".into());
        }
        self.parse_comparison()
    }

    fn parse_comparison(&mut self) -> Result<String, String> {
        let first = self.parse_add()?;
        let mut ops: Vec<(&'static str, String)> = vec![];
        loop {
            let op = match self.peek() {
                Some(Tok::Op(s)) if s == "==" => {
                    self.pos += 1;
                    "=="
                }
                Some(Tok::Op(s)) if s == "!=" => {
                    self.pos += 1;
                    "!="
                }
                Some(Tok::Op(s)) if s == "<" => {
                    self.pos += 1;
                    "<"
                }
                Some(Tok::Op(s)) if s == "<=" => {
                    self.pos += 1;
                    "<="
                }
                Some(Tok::Op(s)) if s == ">" => {
                    self.pos += 1;
                    ">"
                }
                Some(Tok::Op(s)) if s == ">=" => {
                    self.pos += 1;
                    ">="
                }
                Some(Tok::Ident(s)) if s == "in" => {
                    self.pos += 1;
                    "in"
                }
                Some(Tok::Ident(s)) if s == "not" && matches!(self.peek_n(1), Some(Tok::Ident(s2)) if s2 == "in") => {
                    self.pos += 2;
                    "not in"
                }
                Some(Tok::Op(s)) if s == "===" => return Err("`===` is not supported – use `==`".into()),
                Some(Tok::Op(s)) if s == "!==" => return Err("`!==` is not supported – use `!=`".into()),
                _ => break,
            };
            let rhs = self.parse_add()?;
            ops.push((op, rhs));
        }
        if ops.is_empty() {
            return Ok(first);
        }
        if ops.len() == 1 {
            let (op, rhs) = &ops[0];
            return Ok(format!("({first} {op} {rhs})"));
        }
        // Verkettete Vergleiche: `0 < x <= 10` → `((0 < x) and (x <= 10))`
        let mut parts = vec![];
        let mut prev = first;
        for (op, rhs) in ops {
            parts.push(format!("({prev} {op} {rhs})"));
            prev = rhs;
        }
        Ok(format!("({})", parts.join(" and ")))
    }

    fn parse_add(&mut self) -> Result<String, String> {
        let mut left = self.parse_mul()?;
        loop {
            if self.eat_op("+") {
                let right = self.parse_mul()?;
                left = format!("({left} + {right})");
            } else if self.eat_op("-") {
                let right = self.parse_mul()?;
                left = format!("({left} - {right})");
            } else {
                break;
            }
        }
        Ok(left)
    }

    fn parse_mul(&mut self) -> Result<String, String> {
        let mut left = self.parse_unary()?;
        loop {
            if self.eat_op("*") {
                let right = self.parse_unary()?;
                // `__pp_mul` begrenzt String-/Listen-Wiederholung (`"x" * 10**9`).
                left = format!("__pp_mul({left}, {right})");
            } else if self.eat_op("/") {
                let right = self.parse_unary()?;
                left = format!("({left} / {right})");
            } else if self.eat_op("//") {
                let right = self.parse_unary()?;
                left = format!("std.calc.floor({left} / {right})");
            } else if self.eat_op("%") {
                let right = self.parse_unary()?;
                left = format!("__pp_mod({left}, {right})");
            } else {
                break;
            }
        }
        Ok(left)
    }

    fn parse_unary(&mut self) -> Result<String, String> {
        if self.eat_op("-") {
            let inner = self.parse_unary()?;
            return Ok(format!("(-{inner})"));
        }
        if self.eat_op("+") {
            return self.parse_unary();
        }
        self.parse_power()
    }

    fn parse_power(&mut self) -> Result<String, String> {
        let base = self.parse_postfix()?;
        if self.eat_op("**") {
            let exp = self.parse_unary()?;
            return Ok(format!("std.calc.pow({base}, {exp})"));
        }
        Ok(base)
    }

    fn parse_postfix(&mut self) -> Result<String, String> {
        let mut expr = self.parse_primary()?;
        loop {
            match self.peek() {
                Some(Tok::Dot) => {
                    self.pos += 1;
                    let field = match self.next() {
                        Some(Tok::Ident(f)) => f,
                        other => return Err(format!("expected field name after `.`, found `{}`", other.as_ref().map_or("<end>", Tok::display))),
                    };
                    // Methodenaufruf vs. Feldzugriff
                    if self.peek() == Some(&Tok::LParen) {
                        self.pos += 1;
                        let args = self.parse_call_args()?;
                        self.expect(&Tok::RParen)?;
                        expr = translate_method(&expr, &field, &args);
                    } else {
                        expr = format!("{expr}.{field}");
                    }
                }
                Some(Tok::LParen) => {
                    self.pos += 1;
                    let args = self.parse_call_args()?;
                    self.expect(&Tok::RParen)?;
                    expr = format!("{expr}({})", args.join(", "));
                }
                Some(Tok::LBracket) => {
                    self.pos += 1;
                    expr = self.parse_index_or_slice(expr)?;
                    self.expect(&Tok::RBracket)?;
                }
                _ => break,
            }
        }
        Ok(expr)
    }

    fn parse_index_or_slice(&mut self, target: String) -> Result<String, String> {
        // `x[:b]`
        if self.peek() == Some(&Tok::Colon) {
            self.pos += 1;
            let end = if self.peek() == Some(&Tok::RBracket) {
                "none".to_string()
            } else {
                self.parse_expr()?
            };
            return Ok(format!("__pp_slice({target}, none, {end})"));
        }
        let first = self.parse_expr()?;
        if self.peek() == Some(&Tok::Colon) {
            self.pos += 1;
            let end = if self.peek() == Some(&Tok::RBracket) {
                "none".to_string()
            } else {
                self.parse_expr()?
            };
            return Ok(format!("__pp_slice({target}, {first}, {end})"));
        }
        Ok(format!("__pp_at({target}, {first})"))
    }

    fn parse_call_args(&mut self) -> Result<Vec<String>, String> {
        let mut args = vec![];
        if self.peek() == Some(&Tok::RParen) {
            return Ok(args);
        }
        loop {
            if self.peek() == Some(&Tok::RParen) {
                break;
            }
            // Keyword-Argument: `digits=2` → `digits: 2`
            if matches!(self.peek(), Some(Tok::Ident(_))) && matches!(self.peek_n(1), Some(Tok::Op(s)) if s == "=") {
                let Some(Tok::Ident(k)) = self.next() else { unreachable!() };
                self.pos += 1; // =
                let v = self.parse_expr()?;
                args.push(format!("{k}: {v}"));
            } else {
                args.push(self.parse_expr()?);
            }
            if self.peek() == Some(&Tok::Comma) {
                self.pos += 1;
            } else {
                break;
            }
        }
        Ok(args)
    }

    fn parse_primary(&mut self) -> Result<String, String> {
        let Some(tok) = self.next() else {
            return Err("unexpected end of expression".into());
        };
        match tok {
            Tok::Number(n) => Ok(n),
            Tok::Color(hex) => Ok(format!("std.rgb(\"{hex}\")")),
            Tok::Str(s) => Ok(quote(&s)),
            Tok::FStr(s) => translate_fstring(&s),
            Tok::Ident(name) => {
                // Builtin-Funktionsaufruf (nur wenn direkt `(` folgt)
                if self.peek() == Some(&Tok::LParen)
                    && let Some(call) = self.try_builtin_call(&name)?
                {
                    return Ok(call);
                }
                Ok(match name.as_str() {
                    "True" | "true" => "true".into(),
                    "False" | "false" => "false".into(),
                    "None" | "none" | "null" => "none".into(),
                    "pi" => "std.calc.pi".into(),
                    _ => name,
                })
            }
            Tok::LParen => {
                if self.peek() == Some(&Tok::RParen) {
                    self.pos += 1;
                    return Ok("()".into());
                }
                let first = self.parse_expr()?;
                if self.peek() == Some(&Tok::Comma) {
                    let mut items = vec![first];
                    while self.peek() == Some(&Tok::Comma) {
                        self.pos += 1;
                        if self.peek() == Some(&Tok::RParen) {
                            break;
                        }
                        items.push(self.parse_expr()?);
                    }
                    self.expect(&Tok::RParen)?;
                    if items.len() == 1 {
                        return Ok(format!("({},)", items[0]));
                    }
                    return Ok(format!("({})", items.join(", ")));
                }
                self.expect(&Tok::RParen)?;
                Ok(format!("({first})"))
            }
            Tok::LBracket => self.parse_list(),
            Tok::LBrace => self.parse_dict(),
            other => Err(unexpected_hint(other.display())),
        }
    }

    /// Python-Liste `[a, b]` oder List Comprehension `[expr for x in xs (if cond)]`.
    fn parse_list(&mut self) -> Result<String, String> {
        if self.peek() == Some(&Tok::RBracket) {
            self.pos += 1;
            return Ok("()".into());
        }
        let first = self.parse_expr()?;
        // List Comprehension: `[expr for x in iter]` / `[expr for i, x in iter if cond]`
        if self.eat_ident("for") {
            let mut vars = vec![];
            loop {
                match self.next() {
                    Some(Tok::Ident(v)) => vars.push(v),
                    other => return Err(format!("expected variable name after `for`, found `{}`", other.as_ref().map_or("<end>", Tok::display))),
                }
                if self.peek() == Some(&Tok::Comma) {
                    self.pos += 1;
                } else {
                    break;
                }
            }
            if !self.eat_ident("in") {
                return Err("expected `in` in list comprehension (example: `[x * 2 for x in items]`)".into());
            }
            let iter = self.parse_or()?;
            let cond = if self.eat_ident("if") { Some(self.parse_or()?) } else { None };
            self.expect(&Tok::RBracket)?;
            let param = if vars.len() == 1 {
                vars[0].clone()
            } else {
                // Doppelte Klammern für Typst-Tupel-Destructuring: ((i, x)) => ...
                format!("(({}))", vars.join(", "))
            };
            // Das Iterationsbudget wird lexikalisch an verschachtelte Comprehensions/Schleifen
            // weitergegeben (Produkt der Längen ≤ `max_total_iterations`).
            let base = format!(
                "{{ let __pp_s = __pp_iter({iter}, budget: __pp_budget); let __pp_budget = __pp_split(__pp_budget, __pp_s.len()); __pp_s"
            );
            return Ok(match cond {
                Some(c) => format!("{base}.filter({param} => __pp_truthy({c})).map({param} => {first}) }}"),
                None => format!("{base}.map({param} => {first}) }}"),
            });
        }
        let mut items = vec![first];
        while self.peek() == Some(&Tok::Comma) {
            self.pos += 1;
            if self.peek() == Some(&Tok::RBracket) {
                break;
            }
            items.push(self.parse_expr()?);
        }
        self.expect(&Tok::RBracket)?;
        if items.len() == 1 {
            Ok(format!("({},)", items[0]))
        } else {
            Ok(format!("({})", items.join(", ")))
        }
    }

    /// Python-Dict `{"a": 1, "b": 2}` oder `{a: 1, b: 2}`.
    fn parse_dict(&mut self) -> Result<String, String> {
        if self.peek() == Some(&Tok::RBrace) {
            self.pos += 1;
            return Ok("(:)".into());
        }
        let mut pairs = vec![];
        loop {
            if self.peek() == Some(&Tok::RBrace) {
                break;
            }
            let key = match self.next() {
                Some(Tok::Str(s)) => quote(&s),
                Some(Tok::Ident(id)) => quote(&id),
                other => return Err(format!("expected dict key, found `{}`", other.as_ref().map_or("<end>", Tok::display))),
            };
            self.expect(&Tok::Colon)?;
            let val = self.parse_expr()?;
            pairs.push(format!("{key}: {val}"));
            if self.peek() == Some(&Tok::Comma) {
                self.pos += 1;
            } else {
                break;
            }
        }
        self.expect(&Tok::RBrace)?;
        Ok(format!("({})", pairs.join(", ")))
    }

    fn try_builtin_call(&mut self, name: &str) -> Result<Option<String>, String> {
        let is_builtin = matches!(
            name,
            "len"
                | "sum"
                | "min"
                | "max"
                | "abs"
                | "round"
                | "int"
                | "float"
                | "str"
                | "bool"
                | "sorted"
                | "reversed"
                | "range"
                | "enumerate"
                | "any"
                | "all"
                | "has_slot"
                | "qr_url"
                | "barcode_url"
                | "barcode_hri"
                | "matrix_url"
                | "zugferd_url"
                | "invoice_totals"
                | "sqrt"
                | "sin"
                | "cos"
                | "tan"
                | "asin"
                | "acos"
                | "atan"
                | "floor"
                | "ceil"
                | "log"
                | "ln"
                | "exp"
                | "pow"
        );
        if !is_builtin {
            return Ok(None);
        }
        self.expect(&Tok::LParen)?;
        let args = self.parse_call_args()?;
        self.expect(&Tok::RParen)?;
        let exactly_one = |fn_name: &str| -> Result<&str, String> {
            match args.as_slice() {
                [a] => Ok(a.as_str()),
                [] => Err(format!("`{fn_name}()` requires one argument")),
                _ => Err(format!("`{fn_name}()` expects exactly one argument")),
            }
        };
        let out = match name {
            "len" => format!("__pp_len({})", exactly_one("len")?),
            "sum" => match args.as_slice() {
                [xs] => format!("__pp_sum({xs})"),
                [xs, start] => {
                    let s = start.strip_prefix("start:").map(str::trim).unwrap_or(start);
                    format!("__pp_sum({xs}, start: {s})")
                }
                _ => return Err("expected `sum(xs)` or `sum(xs, start)`".into()),
            },
            "min" => {
                if args.is_empty() {
                    return Err("`min()` requires at least one argument".into());
                }
                format!("__pp_min({})", args.join(", "))
            }
            "max" => {
                if args.is_empty() {
                    return Err("`max()` requires at least one argument".into());
                }
                format!("__pp_max({})", args.join(", "))
            }
            "abs" => format!("std.calc.abs({})", exactly_one("abs")?),
            "round" => match args.as_slice() {
                [x] => format!("std.calc.round({x})"),
                [x, d] => {
                    if let Some(rest) = d.strip_prefix("digits:") {
                        format!("std.calc.round({x}, digits: {})", rest.trim())
                    } else {
                        format!("std.calc.round({x}, digits: {d})")
                    }
                }
                _ => return Err("expected `round(x)` or `round(x, digits)`".into()),
            },
            "int" => format!("std.int({})", exactly_one("int")?),
            "float" => format!("__pp_num({})", exactly_one("float")?),
            "str" => format!("__pp_str({})", exactly_one("str")?),
            "bool" => format!("__pp_truthy({})", exactly_one("bool")?),
            "sorted" => match args.as_slice() {
                [xs] => format!("__pp_iter({xs}).sorted()"),
                [xs, rest @ ..] => {
                    for arg in rest {
                        if !(arg.starts_with("key:") || arg.starts_with("reverse:")) {
                            return Err(format!(
                                "`sorted()` only accepts the named arguments `key=` and `reverse=`, found `{arg}`"
                            ));
                        }
                    }
                    format!("__pp_sorted({xs}, {})", rest.join(", "))
                }
                [] => return Err("`sorted()` requires an argument".into()),
            },
            "reversed" => format!("__pp_iter({}).rev()", exactly_one("reversed")?),
            "range" => match args.as_slice() {
                [end] => format!("__pp_range({end})"),
                [start, end] => format!("__pp_range({start}, {end})"),
                [start, end, step] => {
                    if let Some(rest) = step.strip_prefix("step:") {
                        format!("__pp_range({start}, {end}, step: {})", rest.trim())
                    } else {
                        format!("__pp_range({start}, {end}, step: {step})")
                    }
                }
                _ => return Err("expected `range(stop)`, `range(start, stop)`, or `range(start, stop, step)`".into()),
            },
            "enumerate" => match args.as_slice() {
                [xs] => format!("__pp_iter({xs}).enumerate()"),
                [xs, start] => {
                    let s = start.strip_prefix("start:").map(str::trim).unwrap_or(start);
                    format!("__pp_iter({xs}).enumerate(start: {s})")
                }
                _ => return Err("expected `enumerate(xs)` or `enumerate(xs, start)`".into()),
            },
            "any" => format!("__pp_iter({}).any(__pp_truthy)", exactly_one("any")?),
            "all" => format!("__pp_iter({}).all(__pp_truthy)", exactly_one("all")?),
            "has_slot" => match args.as_slice() {
                [] => "__pp_has(__body)".into(),
                [slot_name] => format!("__pp_has(__pp_slot(__slots, ({slot_name})))"),
                _ => return Err("has_slot() takes 0 or 1 argument".into()),
            },
            "qr_url" => format!("__pp_qr_src({}, __pp_theme)", exactly_one("qr_url")?),
            "barcode_url" => format!("__pp_code_src(\"barcode\", {}, __pp_theme)", exactly_one("barcode_url")?),
            "barcode_hri" => format!("std.read(__pp_code_src(\"barcode-hri\", {}, __pp_theme, ext: \".txt\"))", exactly_one("barcode_hri")?),
            "matrix_url" => format!("__pp_code_src(\"matrix\", {}, __pp_theme)", exactly_one("matrix_url")?),
            "zugferd_url" => format!("__pp_code_src(\"zugferd\", {}, __pp_theme, ext: \".xml\")", exactly_one("zugferd_url")?),
            "invoice_totals" => format!(
                "std.json(__pp_code_src(\"invoice-totals\", {}, __pp_theme, ext: \".json\"))",
                exactly_one("invoice_totals")?
            ),
            "asin" | "acos" | "atan" => format!("std.calc.{name}({}).rad()", exactly_one(name)?),
            "log" => match args.as_slice() {
                [x] => format!("std.calc.log({x})"),
                [x, base] => {
                    if let Some(rest) = base.strip_prefix("base:") {
                        format!("std.calc.log({x}, base: {})", rest.trim())
                    } else {
                        format!("std.calc.log({x}, base: {base})")
                    }
                }
                _ => return Err("expected `log(x)` or `log(x, base)`".into()),
            },
            "sqrt" | "sin" | "cos" | "tan" | "floor" | "ceil" | "ln" | "exp" | "pow" => {
                format!("std.calc.{name}({})", args.join(", "))
            }
            _ => unreachable!(),
        };
        Ok(Some(out))
    }
}

fn translate_method(target: &str, method: &str, args: &[String]) -> String {
    match method {
        "upper" if args.is_empty() => format!("std.upper({target})"),
        "lower" if args.is_empty() => format!("std.lower({target})"),
        "strip" if args.is_empty() => format!("{target}.trim()"),
        "strip" if args.len() == 1 => format!("{target}.trim({})", args[0]),
        "startswith" if args.len() == 1 => format!("{target}.starts-with({})", args[0]),
        "endswith" if args.len() == 1 => format!("{target}.ends-with({})", args[0]),
        "join" if args.len() == 1 => format!("__pp_join({}, {target})", args[0]),
        "get" if args.len() == 1 => format!("{target}.at(std.str({}), default: none)", args[0]),
        "get" if args.len() == 2 => format!("{target}.at(std.str({}), default: {})", args[0], args[1]),
        "keys" if args.is_empty() => format!("{target}.keys()"),
        "values" if args.is_empty() => format!("{target}.values()"),
        "items" if args.is_empty() => format!("{target}.pairs()"),
        _ => format!("{target}.{method}({})", args.join(", ")),
    }
}

/// Python f-String: `f"Hallo {name}, {betrag | eur}!"` → `__pp_concat("Hallo ", name, ", ", __pp_f_eur(betrag), "!")`
fn translate_fstring(src: &str) -> Result<String, String> {
    let c: Vec<char> = src.chars().collect();
    let mut parts: Vec<String> = vec![];
    let mut lit = String::new();
    let mut i = 0;
    while i < c.len() {
        if c[i] == '\\' && i + 1 < c.len() {
            lit.push(c[i]);
            lit.push(c[i + 1]);
            i += 2;
        } else if c[i] == '{' {
            if i + 1 < c.len() && c[i + 1] == '{' {
                lit.push('{');
                i += 2;
                continue;
            }
            if !lit.is_empty() {
                parts.push(quote(&unescape_literal(&lit)));
                lit.clear();
            }
            i += 1;
            let start = i;
            let mut depth = 1i32;
            while i < c.len() && depth > 0 {
                match c[i] {
                    '{' => depth += 1,
                    '}' => depth -= 1,
                    q @ ('"' | '\'') => {
                        i += 1;
                        while i < c.len() && c[i] != q {
                            if c[i] == '\\' {
                                i += 1;
                            }
                            i += 1;
                        }
                    }
                    _ => {}
                }
                if depth > 0 {
                    i += 1;
                }
            }
            if depth != 0 {
                return Err("unclosed `{` in f-string (missing `}`)".into());
            }
            let inner: String = c[start..i].iter().collect();
            i += 1; // }
            let translated = translate(&inner)?;
            parts.push(translated);
        } else if c[i] == '}' {
            if i + 1 < c.len() && c[i + 1] == '}' {
                lit.push('}');
                i += 2;
            } else {
                return Err("single `}` in f-string (use `}}` for a literal `}`)".into());
            }
        } else {
            lit.push(c[i]);
            i += 1;
        }
    }
    if !lit.is_empty() {
        parts.push(quote(&unescape_literal(&lit)));
    }
    if parts.is_empty() {
        Ok("\"\"".into())
    } else if parts.len() == 1 {
        let p = parts.remove(0);
        if p.starts_with('"') {
            Ok(p)
        } else {
            Ok(format!("__pp_str({p})"))
        }
    } else {
        Ok(format!("__pp_concat({})", parts.join(", ")))
    }
}

#[cfg(test)]
mod tests {
    use super::translate;

    fn t(src: &str) -> String {
        translate(src).unwrap()
    }

    #[test]
    fn python_grundlagen() {
        assert_eq!(t("kunde.name"), "kunde.name");
        assert_eq!(
            t("a and not b"),
            "({ let __l = (a); if __pp_truthy(__l) { ((not __pp_truthy(b))) } else { __l } })"
        );
        assert_eq!(t("a != b"), "(a != b)");
        assert_eq!(t("p.menge * p.preis | eur"), "__pp_f_eur(__pp_mul(p.menge, p.preis))");
        assert_eq!(t("d | date('DD.MM.YYYY')"), "__pp_f_date(d, \"DD.MM.YYYY\")");
        assert_eq!(t("'ja' if x else 'nein'"), "(if __pp_truthy(x) { \"ja\" } else { \"nein\" })");
        assert_eq!(t("len(liste)"), "__pp_len(liste)");
        assert_eq!(t("sum([p.menge * p.preis for p in posten])"), "__pp_sum({ let __pp_s = __pp_iter(posten, budget: __pp_budget); let __pp_budget = __pp_split(__pp_budget, __pp_s.len()); __pp_s.map(p => __pp_mul(p.menge, p.preis)) })");
        assert_eq!(t("[x * 2 for x in xs if x > 0]"), "{ let __pp_s = __pp_iter(xs, budget: __pp_budget); let __pp_budget = __pp_split(__pp_budget, __pp_s.len()); __pp_s.filter(x => __pp_truthy((x > 0))).map(x => __pp_mul(x, 2)) }");
        assert_eq!(t("{\"a\": 1, \"b\": x}"), "(\"a\": 1, \"b\": x)");
        assert_eq!(t("{a: 1, b: 2}"), "(\"a\": 1, \"b\": 2)");
        assert_eq!(t("xs[-1]"), "__pp_at(xs, (-1))");
        assert_eq!(t("xs[1:3]"), "__pp_slice(xs, 1, 3)");
        assert_eq!(t("x ** 2"), "std.calc.pow(x, 2)");
        assert_eq!(t("sqrt(pi)"), "std.calc.sqrt(std.calc.pi)");
        assert_eq!(t("f'Hallo {name}!'"), "__pp_concat(\"Hallo \", name, \"!\")");
        assert_eq!(t("farbe == #e63946"), "(farbe == std.rgb(\"#e63946\"))");
        assert_eq!(t("room.length"), "room.length");
        assert!(translate("x | euro").unwrap_err().contains("eur"));
        assert!(translate("a && b").unwrap_err().contains("and"));
        assert!(translate("x ? 1 : 2").unwrap_err().contains("if"));
    }

    #[test]
    fn python_edgecases() {
        // Verkettete Vergleiche, Slicing, Comprehensions mit Tuple-Unpacking, f-Strings mit {{ }}
        assert_eq!(t("0 < x <= 10"), "((0 < x) and (x <= 10))");
        assert_eq!(t("xs[:2]"), "__pp_slice(xs, none, 2)");
        assert_eq!(t("xs[1:]"), "__pp_slice(xs, 1, none)");
        assert_eq!(t("x not in liste"), "(x not in liste)");
        assert_eq!(t("a // b"), "std.calc.floor(a / b)");
        assert_eq!(t("a % b"), "__pp_mod(a, b)");
        assert_eq!(t("f'{{literal}} {x | num(1)}'"), "__pp_concat(\"{literal} \", __pp_f_num(x, 1))");
        assert_eq!(t("[i + x for i, x in enumerate(xs)]"), "{ let __pp_s = __pp_iter(__pp_iter(xs).enumerate(), budget: __pp_budget); let __pp_budget = __pp_split(__pp_budget, __pp_s.len()); __pp_s.map(((i, x)) => (i + x)) }");
        assert_eq!(t("lambda a, b: a + b"), "((a, b) => (a + b))");
        assert_eq!(t("price | currency('USD')"), "__pp_f_currency(price, \"USD\")");
        assert_eq!(t("round(x, digits=2)"), "std.calc.round(x, digits: 2)");
        assert_eq!(t("range(0, 10, 2)"), "__pp_range(0, 10, step: 2)");
        assert_eq!(t("log(8, 2)"), "std.calc.log(8, base: 2)");
        assert_eq!(t("asin(x)"), "std.calc.asin(x).rad()");
        assert_eq!(t("s.strip('x')"), "s.trim(\"x\")");
        assert!(translate("").is_err());
        assert!(translate("\"unterminated").is_err());
        assert!(translate("12px").is_err());
        assert!(translate("5foo").is_err());
        assert!(translate("a if b").unwrap_err().contains("else"));
        assert!(translate("a || b").unwrap_err().contains("or"));
        assert!(translate("!a").unwrap_err().contains("not"));
    }
}
