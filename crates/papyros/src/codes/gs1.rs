//! GS1 Application Identifier (AI) parsing & validation (GS1 General Specifications §3, §7.8).
//!
//! Accepts either the human-readable form `(01)04012345678901(17)261231(10)LOT42` or the
//! raw element string `01040123456789011726123110LOT42` where variable-length fields are
//! terminated by `<GS>` (0x1D) or the escape `^1`. Produces the FNC1-separated element string
//! that GS1-128, GS1 DataMatrix and GS1 QR encode, plus the canonical HRI text.

/// Data format of one AI.
#[derive(Clone, Copy)]
struct AiSpec {
    /// AI prefix (2–4 digits).
    ai: &'static str,
    /// Number of AI digits (the prefix may be shorter for families like `310n`).
    ai_len: usize,
    /// `true` = data has exactly `max` characters.
    fixed: bool,
    max: usize,
    numeric: bool,
    /// Last digit is a GS1 Mod-10 check digit.
    check: bool,
    /// Data is a date `YYMMDD` (DD may be 00).
    date: bool,
}

const fn n(ai: &'static str, ai_len: usize, len: usize) -> AiSpec {
    AiSpec { ai, ai_len, fixed: true, max: len, numeric: true, check: false, date: false }
}
const fn nc(ai: &'static str, len: usize) -> AiSpec {
    AiSpec { ai, ai_len: ai.len(), fixed: true, max: len, numeric: true, check: true, date: false }
}
const fn date(ai: &'static str) -> AiSpec {
    AiSpec { ai, ai_len: 2, fixed: true, max: 6, numeric: true, check: false, date: true }
}
const fn nv(ai: &'static str, ai_len: usize, max: usize) -> AiSpec {
    AiSpec { ai, ai_len, fixed: false, max, numeric: true, check: false, date: false }
}
const fn xv(ai: &'static str, ai_len: usize, max: usize) -> AiSpec {
    AiSpec { ai, ai_len, fixed: false, max, numeric: false, check: false, date: false }
}

/// The commonly used AIs (logistics, retail, healthcare). Longest prefix wins.
const AIS: &[AiSpec] = &[
    nc("00", 18),
    nc("01", 14),
    nc("02", 14),
    xv("10", 2, 20),
    date("11"),
    date("12"),
    date("13"),
    date("15"),
    date("16"),
    date("17"),
    n("20", 2, 2),
    xv("21", 2, 20),
    xv("22", 2, 20),
    xv("235", 3, 28),
    xv("240", 3, 30),
    xv("241", 3, 30),
    nv("242", 3, 6),
    xv("250", 3, 30),
    xv("251", 3, 30),
    xv("253", 3, 30),
    xv("254", 3, 20),
    nv("30", 2, 8),
    // Trade & logistic measures 310n–369n: 4-digit AI + n6
    n("31", 4, 6),
    n("32", 4, 6),
    n("33", 4, 6),
    n("34", 4, 6),
    n("35", 4, 6),
    n("36", 4, 6),
    nv("37", 2, 8),
    nv("390", 4, 15),
    nv("391", 4, 18),
    nv("392", 4, 15),
    nv("393", 4, 18),
    xv("400", 3, 30),
    xv("401", 3, 30),
    nc("402", 17),
    xv("403", 3, 30),
    nc("410", 13),
    nc("411", 13),
    nc("412", 13),
    nc("413", 13),
    nc("414", 13),
    nc("415", 13),
    nc("416", 13),
    nc("417", 13),
    xv("420", 3, 20),
    xv("421", 3, 12),
    n("422", 3, 3),
    n("7003", 4, 10),
    xv("7240", 4, 20),
    xv("8004", 4, 30),
    n("8005", 4, 6),
    nc("8006", 18),
    xv("8008", 4, 12),
    xv("8020", 4, 25),
    xv("90", 2, 30),
    xv("91", 2, 90),
    xv("92", 2, 90),
    xv("93", 2, 90),
    xv("94", 2, 90),
    xv("95", 2, 90),
    xv("96", 2, 90),
    xv("97", 2, 90),
    xv("98", 2, 90),
    xv("99", 2, 90),
];

/// Two-digit prefixes with a predefined total length (GS1 GenSpecs Fig. 7.8.5-2): no FNC1
/// separator is needed after these elements.
fn predefined_length(ai: &str) -> bool {
    matches!(
        &ai[..2],
        "00" | "01" | "02" | "03" | "04" | "11" | "12" | "13" | "14" | "15" | "16" | "17" | "18" | "19" | "20" | "31"
            | "32" | "33" | "34" | "35" | "36" | "41"
    )
}

fn lookup(digits: &str) -> Option<AiSpec> {
    AIS.iter()
        .filter(|s| digits.starts_with(s.ai) && digits.len() >= s.ai_len)
        .max_by_key(|s| s.ai.len())
        .copied()
}

/// GS1 Mod-10 check digit over `digits` (weights 3,1,3,… from the right).
pub fn mod10(digits: &[u8]) -> u8 {
    let sum: u32 = digits
        .iter()
        .rev()
        .enumerate()
        .map(|(i, &d)| (d as u32) * if i % 2 == 0 { 3 } else { 1 })
        .sum();
    ((10 - sum % 10) % 10) as u8
}

/// GS1 AI encodable character set 82 (GenSpecs Fig. 7.11-1).
fn cset82(c: char) -> bool {
    c.is_ascii_alphanumeric() || "!\"%&'()*+,-./:;<=>?_".contains(c)
}

/// One parsed element string.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Element {
    pub ai: String,
    pub data: String,
}

fn validate(ai: &str, spec: &AiSpec, data: &str) -> Result<(), String> {
    if data.is_empty() {
        return Err(format!("GS1 AI ({ai}): missing data"));
    }
    if spec.fixed && data.len() != spec.max {
        return Err(format!("GS1 AI ({ai}): expected exactly {} characters, got {} (`{data}`)", spec.max, data.len()));
    }
    if data.len() > spec.max {
        return Err(format!("GS1 AI ({ai}): at most {} characters allowed, got {} (`{data}`)", spec.max, data.len()));
    }
    if spec.numeric && !data.bytes().all(|b| b.is_ascii_digit()) {
        return Err(format!("GS1 AI ({ai}): data must be numeric (`{data}`)"));
    }
    if !spec.numeric {
        if let Some(c) = data.chars().find(|&c| !cset82(c)) {
            return Err(format!("GS1 AI ({ai}): character `{c}` is not allowed (GS1 character set 82)"));
        }
    }
    if spec.check {
        let d: Vec<u8> = data.bytes().map(|b| b - b'0').collect();
        let (body, last) = d.split_at(d.len() - 1);
        let want = mod10(body);
        if last[0] != want {
            return Err(format!("GS1 AI ({ai}): check digit of `{data}` should be {want}"));
        }
    }
    if spec.date {
        let mm: u32 = data[2..4].parse().unwrap_or(0);
        let dd: u32 = data[4..6].parse().unwrap_or(99);
        if !(1..=12).contains(&mm) || dd > 31 {
            return Err(format!("GS1 AI ({ai}): `{data}` is not a valid YYMMDD date"));
        }
    }
    Ok(())
}

/// Parse a GS1 element string in HRI `(AI)data…` or raw (`<GS>`/`^1`-separated) form.
pub fn parse(input: &str) -> Result<Vec<Element>, String> {
    let s = input.trim();
    if s.is_empty() {
        return Err("GS1 data must not be empty".into());
    }
    let mut out = Vec::new();
    if s.starts_with('(') {
        let mut rest = s;
        while !rest.is_empty() {
            let Some(r) = rest.strip_prefix('(') else {
                return Err(format!("GS1: expected `(AI)` at `{rest}`"));
            };
            let close = r.find(')').ok_or_else(|| format!("GS1: missing `)` in `{s}`"))?;
            let ai = &r[..close];
            if !(2..=4).contains(&ai.len()) || !ai.bytes().all(|b| b.is_ascii_digit()) {
                return Err(format!("GS1: invalid AI `({ai})`"));
            }
            let spec = lookup(ai).filter(|sp| sp.ai_len == ai.len()).ok_or_else(|| format!("GS1: unknown AI ({ai})"))?;
            let after = &r[close + 1..];
            let end = after.find('(').unwrap_or(after.len());
            let data = &after[..end];
            validate(ai, &spec, data)?;
            out.push(Element { ai: ai.to_string(), data: data.to_string() });
            rest = &after[end..];
        }
    } else {
        let s = s.replace("^1", "\u{1d}");
        let s = s.trim_start_matches('\u{1d}');
        let mut pos = 0;
        while pos < s.len() {
            let rest = &s[pos..];
            if let Some(r) = rest.strip_prefix('\u{1d}') {
                pos += rest.len() - r.len();
                continue;
            }
            let spec = lookup(rest).ok_or_else(|| format!("GS1: unknown AI at `{rest}`"))?;
            let ai = &rest[..spec.ai_len];
            let body = &rest[spec.ai_len..];
            let len = if spec.fixed {
                spec.max.min(body.len())
            } else {
                body.find('\u{1d}').unwrap_or(body.len())
            };
            let data = &body[..len];
            validate(ai, &spec, data)?;
            out.push(Element { ai: ai.to_string(), data: data.to_string() });
            pos += spec.ai_len + len;
        }
    }
    if out.is_empty() {
        return Err("GS1 data must contain at least one AI".into());
    }
    Ok(out)
}

/// Element string as symbols: `None` = FNC1. Starts with FNC1 (GS1 mode indicator) and
/// separates variable-length elements with FNC1.
pub fn to_symbols(elements: &[Element]) -> Vec<Option<u8>> {
    let mut out = vec![None];
    for (i, e) in elements.iter().enumerate() {
        out.extend(e.ai.bytes().map(Some));
        out.extend(e.data.bytes().map(Some));
        if i + 1 < elements.len() && !predefined_length(&e.ai) {
            out.push(None);
        }
    }
    out
}

/// Canonical human-readable interpretation: `(01)04012345678901(17)261231`.
pub fn hri(elements: &[Element]) -> String {
    elements.iter().map(|e| format!("({}){}", e.ai, e.data)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_hri_and_raw_forms_identically() {
        let a = parse("(01)04012345678901(17)261231(10)ABC123(21)SER9988").unwrap();
        let b = parse("01040123456789011726123110ABC123\u{1d}21SER9988").unwrap();
        assert_eq!(a, b);
        assert_eq!(parse("01040123456789011726123110ABC123^121SER9988").unwrap(), a);
        assert_eq!(hri(&a), "(01)04012345678901(17)261231(10)ABC123(21)SER9988");
        let syms = to_symbols(&a);
        // FNC1 first, GS only after the variable-length (10)
        assert_eq!(syms.iter().filter(|s| s.is_none()).count(), 2);
    }

    #[test]
    fn rejects_bad_check_digits_dates_and_unknown_ais() {
        assert!(parse("(01)04012345678902").unwrap_err().contains("check digit"));
        assert!(parse("(00)340123450000000018").unwrap_err().contains("check digit"));
        assert!(parse("(00)340123450000000017").is_ok());
        assert!(parse("(17)261331").unwrap_err().contains("date"));
        assert!(parse("(01)123").unwrap_err().contains("exactly 14"));
        assert!(parse("(10)ÄBC").unwrap_err().contains("not allowed"));
        assert!(parse("(05)123").unwrap_err().contains("unknown AI"));
        assert!(parse("(3103)001250").is_ok());
    }
}
