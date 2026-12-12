//! Prüft die VS-Code-Grammatik (`editors/vscode/syntaxes/papyros.tmLanguage.json`).
//!
//! Die Grammatik muss die tatsächlich unterstützte Ausdruckssyntax aus `src/expr.rs`
//! kennen (Python-artig) und darf keine JS-Tokens mehr anbieten (`===`, `&&`, `||`,
//! `undefined`, `nil`). Die Datei muss außerdem gültiges JSON bleiben.

use std::path::Path;

fn grammatik() -> String {
    let pfad = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../editors/vscode/syntaxes/papyros.tmLanguage.json");
    std::fs::read_to_string(&pfad).unwrap_or_else(|e| panic!("{}: {e}", pfad.display()))
}

fn muss_enthalten(text: &str, muster: &str) {
    assert!(text.contains(muster), "Grammatik enthält `{muster}` nicht");
}

fn darf_nicht_enthalten(text: &str, muster: &str) {
    assert!(
        !text.contains(muster),
        "Grammatik enthält noch das verbotene Token `{muster}`"
    );
}

#[test]
fn grammatik_ist_gueltiges_json() {
    let text = grammatik();
    if let Err(e) = json_pruefen(&text) {
        panic!("papyros.tmLanguage.json ist kein gültiges JSON: {e}");
    }
}

#[test]
fn python_syntax_ist_enthalten() {
    let text = grammatik();
    // Konstanten (Python-Schreibweise, die auch `true`/`false`/`none` akzeptiert)
    muss_enthalten(&text, "constant.language.papyros");
    muss_enthalten(&text, "True|False|None");
    // Schlüsselwörter: Bedingung, Comprehension, Lambda
    muss_enthalten(&text, "keyword.control.flow.papyros");
    muss_enthalten(&text, "if|else|for|lambda");
    muss_enthalten(&text, "and|or|not|in");
    // Vordefinierte Variablen
    muss_enthalten(&text, "pi|slots");
    // Operatoren `**`, `//`, `%` (im JSON doppelt escaped)
    muss_enthalten(&text, r"\\*\\*");
    muss_enthalten(&text, "//");
    muss_enthalten(&text, "%");
    // f-String mit Interpolation `{…}`
    muss_enthalten(&text, "storage.type.string.papyros");
    muss_enthalten(&text, "meta.interpolation.papyros");
}

#[test]
fn keine_js_tokens() {
    let text = grammatik();
    for token in ["===", "!==", "&&", "||", "undefined", "nil"] {
        darf_nicht_enthalten(&text, token);
    }
    // `? :` als Ternär-Operator ist ebenfalls nicht Teil der Sprache
    assert!(
        !text.contains(r"[\\-+*/<>=!?:]"),
        "Grammatik kennt noch den JS-Ternär-Operator `?`"
    );
}

// ---------------------------------------------------------------------------
// Minimaler JSON-Prüfer: serde_json ist in diesem Crate keine Dependency, und für
// einen einzelnen Test soll keine neue hinzukommen.
// ---------------------------------------------------------------------------

fn json_pruefen(text: &str) -> Result<(), String> {
    let c: Vec<char> = text.chars().collect();
    let mut i = 0;
    json_wert(&c, &mut i)?;
    json_leerraum(&c, &mut i);
    if i != c.len() {
        return Err(format!("überzähliger Text ab Zeichen {i}"));
    }
    Ok(())
}

fn json_leerraum(c: &[char], i: &mut usize) {
    while *i < c.len() && matches!(c[*i], ' ' | '\t' | '\n' | '\r') {
        *i += 1;
    }
}

fn json_wert(c: &[char], i: &mut usize) -> Result<(), String> {
    json_leerraum(c, i);
    match c.get(*i) {
        Some('{') => {
            *i += 1;
            json_leerraum(c, i);
            if c.get(*i) == Some(&'}') {
                *i += 1;
                return Ok(());
            }
            loop {
                json_string(c, i)?;
                json_leerraum(c, i);
                if c.get(*i) != Some(&':') {
                    return Err(format!("`:` erwartet an Zeichen {}", *i));
                }
                *i += 1;
                json_wert(c, i)?;
                json_leerraum(c, i);
                match c.get(*i) {
                    Some(',') => {
                        *i += 1;
                        json_leerraum(c, i);
                    }
                    Some('}') => {
                        *i += 1;
                        return Ok(());
                    }
                    _ => return Err(format!("`,` oder `}}` erwartet an Zeichen {}", *i)),
                }
            }
        }
        Some('[') => {
            *i += 1;
            json_leerraum(c, i);
            if c.get(*i) == Some(&']') {
                *i += 1;
                return Ok(());
            }
            loop {
                json_wert(c, i)?;
                json_leerraum(c, i);
                match c.get(*i) {
                    Some(',') => {
                        *i += 1;
                        json_leerraum(c, i);
                    }
                    Some(']') => {
                        *i += 1;
                        return Ok(());
                    }
                    _ => return Err(format!("`,` oder `]` erwartet an Zeichen {}", *i)),
                }
            }
        }
        Some('"') => json_string(c, i),
        Some('t') => json_literal(c, i, "true"),
        Some('f') => json_literal(c, i, "false"),
        Some('n') => json_literal(c, i, "null"),
        Some(ch) if *ch == '-' || ch.is_ascii_digit() => json_zahl(c, i),
        _ => Err(format!("Wert erwartet an Zeichen {}", *i)),
    }
}

fn json_string(c: &[char], i: &mut usize) -> Result<(), String> {
    if c.get(*i) != Some(&'"') {
        return Err(format!("String erwartet an Zeichen {}", *i));
    }
    *i += 1;
    while let Some(&ch) = c.get(*i) {
        match ch {
            '"' => {
                *i += 1;
                return Ok(());
            }
            '\\' => {
                *i += 1;
                match c.get(*i) {
                    Some('"') | Some('\\') | Some('/') | Some('b') | Some('f') | Some('n')
                    | Some('r') | Some('t') => *i += 1,
                    Some('u') => {
                        *i += 1;
                        for _ in 0..4 {
                            if !c.get(*i).is_some_and(|h| h.is_ascii_hexdigit()) {
                                return Err(format!(
                                    "`\\u` braucht vier Hexziffern (Zeichen {})",
                                    *i
                                ));
                            }
                            *i += 1;
                        }
                    }
                    _ => return Err(format!("ungültige Escape-Sequenz an Zeichen {}", *i)),
                }
            }
            ch if (ch as u32) < 0x20 => {
                return Err(format!("unmaskiertes Steuerzeichen an Zeichen {}", *i));
            }
            _ => *i += 1,
        }
    }
    Err("String wird nicht geschlossen".into())
}

fn json_literal(c: &[char], i: &mut usize, lit: &str) -> Result<(), String> {
    if c[*i..].starts_with(&lit.chars().collect::<Vec<char>>()[..]) {
        *i += lit.len();
        Ok(())
    } else {
        Err(format!("`{lit}` erwartet an Zeichen {}", *i))
    }
}

fn json_zahl(c: &[char], i: &mut usize) -> Result<(), String> {
    let start = *i;
    if c.get(*i) == Some(&'-') {
        *i += 1;
    }
    while c.get(*i).is_some_and(|d| d.is_ascii_digit()) {
        *i += 1;
    }
    if *i == start || c.get(*i - 1) == Some(&'-') {
        return Err(format!("Ziffer erwartet an Zeichen {start}"));
    }
    if c.get(*i) == Some(&'.') {
        *i += 1;
        if !c.get(*i).is_some_and(|d| d.is_ascii_digit()) {
            return Err(format!("Ziffer nach `.` erwartet an Zeichen {}", *i));
        }
        while c.get(*i).is_some_and(|d| d.is_ascii_digit()) {
            *i += 1;
        }
    }
    if matches!(c.get(*i), Some('e') | Some('E')) {
        *i += 1;
        if matches!(c.get(*i), Some('+') | Some('-')) {
            *i += 1;
        }
        if !c.get(*i).is_some_and(|d| d.is_ascii_digit()) {
            return Err(format!("Exponent erwartet an Zeichen {}", *i));
        }
        while c.get(*i).is_some_and(|d| d.is_ascii_digit()) {
            *i += 1;
        }
    }
    Ok(())
}
