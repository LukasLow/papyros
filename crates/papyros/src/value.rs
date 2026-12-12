//! Zentrale Wert-Parser für Datum, Länge und Farbnamen.
//!
//! Eine Implementierung für alle Stellen: Props/Frontmatter (`front.rs`), CSS (`css.rs`),
//! Komponenten-Attribute (`codegen.rs`) und die WASM-Schnittstelle (`parse_today`).
//! Die Typst-Prelude (`prelude.typ`) kann Rust-Code nicht aufrufen – sie bekommt
//! deshalb wenigstens die Farbtabelle von hier erzeugt ([`typst_named_colors`]) und
//! spiegelt die Datumsprüfung mit denselben Regeln.

/// Ist `JJJJ` ein Schaltjahr (gregorianisch)?
pub fn is_leap_year(year: i32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

/// Tage im Monat `month` (0 bei unbekanntem Monat).
pub fn days_in_month(year: i32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap_year(year) => 29,
        2 => 28,
        _ => 0,
    }
}

/// Zahl aus 1 bis `max` Ziffern – kein Vorzeichen, keine Leerzeichen, kein `+`.
fn digits(s: &str, max: usize) -> Option<u32> {
    if s.is_empty() || s.len() > max || !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    s.parse().ok()
}

/// Datum `JJJJ-M-T` (auch `JJJJ-MM-TT`, optional mit Uhrzeit dahinter) → (Jahr, Monat, Tag).
///
/// Einstellige Tage und Monate sind erlaubt (`2026-5-7`), unmögliche Werte nicht:
/// `2026-13-99`, `2026-02-30` und `2025-02-29` gibt es nicht.
pub fn parse_date(s: &str) -> Option<(i32, u8, u8)> {
    // Uhrzeit-Suffix abschneiden: `2026-12-06T10:11:12.000Z` → `2026-12-06`.
    let date = s.trim().split(['T', 't', ' ']).next().unwrap_or_default();
    let mut parts = date.split('-');
    let (year, month, day) = (parts.next()?, parts.next()?, parts.next()?);
    if parts.next().is_some() || year.len() != 4 {
        return None;
    }
    let year = digits(year, 4)? as i32;
    let month = digits(month, 2)?;
    let day = digits(day, 2)?;
    if day == 0 || day > days_in_month(year, month) {
        return None;
    }
    Some((year, month as u8, day as u8))
}

/// Einheiten, die Papyros unverändert in Typst-Quelltext schreiben darf.
///
/// `px`, `rem`, `vw` und `vh` fehlen bewusst: die rechnet [`crate::css::length`] vorher um.
pub const LENGTH_UNITS: &[&str] = &["pt", "mm", "cm", "in", "em", "%", "fr"];

/// Länge in Zahl und Einheit zerlegen: `12.5px` → `(12.5, "px")`, `0` → `(0.0, "")`.
///
/// `None` heißt „das ist keine Zahl mit Einheit“ – `"-pt"`, `"1-2cm"` und `"1.2.3cm"`
/// sind damit abgelehnt, statt halb als Länge durchzugehen.
pub fn parse_length(s: &str) -> Option<(f64, &str)> {
    let s = s.trim();
    let num_end = s.find(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | '+' | '-'))).unwrap_or(s.len());
    let (num, unit) = s.split_at(num_end);
    let n: f64 = num.parse().ok()?;
    n.is_finite().then_some((n, unit))
}

/// Ist `s` eine Länge, die ohne Umrechnung in Typst-Quelltext darf (Props, Daten)?
pub fn is_length(s: &str) -> bool {
    parse_length(s).is_some_and(|(_, unit)| LENGTH_UNITS.contains(&unit))
}

/// CSS-Farbnamen → Hex. Auch die Typst-Prelude nutzt diese Tabelle (siehe [`typst_named_colors`]).
pub static NAMED_COLORS: &[(&str, &str)] = &[
    ("black", "#000000"),
    ("white", "#ffffff"),
    ("red", "#ff0000"),
    ("green", "#008000"),
    ("blue", "#0000ff"),
    ("gray", "#808080"),
    ("grey", "#808080"),
    ("silver", "#c0c0c0"),
    ("navy", "#000080"),
    ("teal", "#008080"),
    ("orange", "#ffa500"),
    ("yellow", "#ffff00"),
    ("purple", "#800080"),
    ("maroon", "#800000"),
    ("olive", "#808000"),
    ("lime", "#00ff00"),
    ("aqua", "#00ffff"),
    ("fuchsia", "#ff00ff"),
    ("pink", "#ffc0cb"),
    ("brown", "#a52a2a"),
    ("gold", "#ffd700"),
    ("darkgreen", "#006400"),
    ("darkblue", "#00008b"),
    ("darkred", "#8b0000"),
    ("darkgray", "#a9a9a9"),
    ("lightgray", "#d3d3d3"),
    ("whitesmoke", "#f5f5f5"),
    ("beige", "#f5f5dc"),
    ("ivory", "#fffff0"),
    ("tomato", "#ff6347"),
    ("crimson", "#dc143c"),
    ("forestgreen", "#228b22"),
    ("sienna", "#a0522d"),
    ("chocolate", "#d2691e"),
];

/// Hex-Wert zu einem CSS-Farbnamen (Groß-/Kleinschreibung egal).
pub fn named_color(name: &str) -> Option<&'static str> {
    let lower = name.trim().to_lowercase();
    NAMED_COLORS.iter().find(|(n, _)| *n == lower).map(|(_, hex)| *hex)
}

/// `__pp_named_colors` für die Typst-Prelude – eine Farbtabelle für Rust und Typst.
pub fn typst_named_colors() -> String {
    let entries: Vec<String> = NAMED_COLORS.iter().map(|(name, hex)| format!("{}: {}", crate::expr::quote(name), crate::expr::quote(hex))).collect();
    format!("#let __pp_named_colors = ({})\n", entries.join(", "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn datums_einstellig_und_mit_uhrzeit() {
        assert_eq!(parse_date("2026-12-06"), Some((2026, 12, 6)));
        assert_eq!(parse_date("2026-5-7"), Some((2026, 5, 7)));
        assert_eq!(parse_date(" 2026-5-7 "), Some((2026, 5, 7)));
        assert_eq!(parse_date("2026-12-06T10:11:12.000Z"), Some((2026, 12, 6)));
        assert_eq!(parse_date("2026-5-7 10:11"), Some((2026, 5, 7)));
        assert_eq!(parse_date("2026-12-06-07"), None);
        assert_eq!(parse_date("26-5-7"), None);
        assert_eq!(parse_date("2026-12"), None);
        assert_eq!(parse_date(""), None);
        assert_eq!(parse_date("06.12.2026"), None);
        assert_eq!(parse_date("2026-12-06kaputt"), None);
    }

    #[test]
    fn monat_und_tag_werden_geprueft() {
        for kaputt in ["2026-13-01", "2026-00-10", "2026-12-00", "2026-12-32", "2026-02-30", "2026-04-31", "2025-02-29"] {
            assert_eq!(parse_date(kaputt), None, "{kaputt}");
        }
        assert_eq!(parse_date("2026-02-28"), Some((2026, 2, 28)));
        assert_eq!(parse_date("2024-02-29"), Some((2024, 2, 29)));
        assert_eq!(parse_date("2026-01-31"), Some((2026, 1, 31)));
        assert_eq!(parse_date("2000-02-29"), Some((2000, 2, 29)));
        assert_eq!(parse_date("1900-02-29"), None);
    }

    #[test]
    fn laengen_werden_streng_geprueft() {
        for kaputt in ["-pt", "1-2cm", "pt", "1.2.3cm", "12px", "auto", "", "5"] {
            assert!(!is_length(kaputt), "{kaputt}");
        }
        for ok in ["12pt", "2.5cm", "-3mm", "1.5em", "100%", "1fr", "0.75in"] {
            assert!(is_length(ok), "{ok}");
        }
        assert_eq!(parse_length("12px"), Some((12.0, "px")));
        assert_eq!(parse_length(" 1.5rem"), Some((1.5, "rem")));
        assert_eq!(parse_length("0"), Some((0.0, "")));
        assert_eq!(parse_length("auto"), None);
        assert_eq!(parse_length("--1cm"), None);
    }

    #[test]
    fn farbnamen_sind_case_insensitiv() {
        assert_eq!(named_color("tomato"), Some("#ff6347"));
        assert_eq!(named_color("TOMATO"), Some("#ff6347"));
        assert_eq!(named_color("  Grey "), Some("#808080"));
        assert_eq!(named_color("blau"), None);
    }
}
