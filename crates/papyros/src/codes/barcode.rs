//! Pure-Rust 1D barcode encoder & vector SVG renderer (0 external dependencies).
//!
//! Supported symbologies:
//! - EAN-13 (ISO/IEC 15420) — 12 digits (auto check digit) or 13 digits (validated), optional EAN-2/EAN-5 add-on
//! - EAN-8  (ISO/IEC 15420) — 7 digits (auto check digit) or 8 digits (validated)
//! - ISBN   (ISBN-10 / ISBN-13 -> EAN-13 with formatted HRI, optional EAN-5 price add-on)
//! - ISSN   (ISO 3297 -> 977 EAN-13 with formatted HRI, optional EAN-2 issue add-on)
//! - Code 128 (ISO/IEC 15417 — full ASCII 0..127 with Code A/B/C switching)
//! - GS1-128 (Code 128 with FNC1, validated GS1 Application Identifiers)
//! - Code 39  (ISO/IEC 16388 — optional Mod-43 check digit, optional Full ASCII)
//! - ITF / Interleaved 2 of 5 (ISO/IEC 16390 — optional Mod-10 check digit)
//! - ITF-14 (GS1 shipping container code with bearer bars)

use std::fmt::Write;

use super::gs1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BarcodeFormat {
    Code128,
    Gs1_128,
    Ean13,
    Ean8,
    Code39,
    Itf,
    Itf14,
    Isbn,
    Issn,
}

impl BarcodeFormat {
    pub fn parse(s: &str) -> Result<Self, String> {
        match s.trim().to_ascii_lowercase().replace(['-', '_', ' '], "").as_str() {
            "code128" | "c128" | "128" => Ok(Self::Code128),
            "gs1128" | "ean128" | "ucc128" | "sscc" => Ok(Self::Gs1_128),
            "ean13" | "gtin13" => Ok(Self::Ean13),
            "ean8" | "gtin8" => Ok(Self::Ean8),
            "code39" | "c39" | "39" => Ok(Self::Code39),
            "itf" | "i2of5" | "interleaved2of5" => Ok(Self::Itf),
            "itf14" | "gtin14" => Ok(Self::Itf14),
            "isbn" | "isbn13" | "isbn10" => Ok(Self::Isbn),
            "issn" => Ok(Self::Issn),
            other => Err(format!(
                "unsupported barcode format `{other}` (expected code128, gs1-128, ean13, ean8, code39, itf, itf14, isbn, issn)"
            )),
        }
    }
}

#[derive(Debug, Clone)]
pub struct BarcodeOptions {
    pub format: BarcodeFormat,
    pub color: String,
    pub background: String,
    pub quiet_zone: usize,
    pub bar_height: f64,
    pub check_digit: bool,
    pub guard_drop: bool,
    /// Code 39 Full ASCII (lower case & punctuation via `$`, `%`, `/`, `+` pairs).
    pub full_ascii: bool,
    /// EAN-2 / EAN-5 add-on digits for EAN-13, ISBN and ISSN.
    pub addon: Option<String>,
}

impl Default for BarcodeOptions {
    fn default() -> Self {
        Self {
            format: BarcodeFormat::Code128,
            color: "#000000".into(),
            background: "#ffffff".into(),
            quiet_zone: 10,
            bar_height: 40.0,
            check_digit: false,
            guard_drop: true,
            full_ascii: false,
            addon: None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct EncodedBarcode {
    /// Module-level bar pattern (`true` = dark bar, `false` = light space).
    pub modules: Vec<bool>,
    /// Indices of guard modules (drawn slightly taller for EAN/ISBN/ISSN when `guard_drop` is true).
    pub guard_mask: Vec<bool>,
    /// Canonical human-readable interpretation (HRI) text including computed check digit.
    pub hri: String,
    /// Minimum quiet zone (left, right) in modules required by the symbology specification.
    pub min_quiet: (usize, usize),
    /// First module of an EAN-2/EAN-5 add-on (drawn shorter, below the add-on HRI area).
    pub addon_start: Option<usize>,
    /// Draw ITF-14 bearer bars (frame) around the symbol.
    pub bearer: bool,
}

impl EncodedBarcode {
    fn plain(modules: Vec<bool>, hri: String, min_quiet: usize) -> Self {
        let guard_mask = vec![false; modules.len()];
        Self { modules, guard_mask, hri, min_quiet: (min_quiet, min_quiet), addon_start: None, bearer: false }
    }
}

pub fn encode(value: &str, opts: &BarcodeOptions) -> Result<EncodedBarcode, String> {
    let ean_like = matches!(opts.format, BarcodeFormat::Ean13 | BarcodeFormat::Isbn | BarcodeFormat::Issn);
    let (main, addon) = match (&opts.addon, ean_like) {
        (Some(a), true) if !a.trim().is_empty() => (value.to_string(), Some(a.trim().to_string())),
        (_, true) => split_addon(value, opts.format),
        _ => (value.to_string(), None),
    };
    let mut enc = match opts.format {
        BarcodeFormat::Ean13 => encode_ean13(&main)?,
        BarcodeFormat::Ean8 => encode_ean8(&main)?,
        BarcodeFormat::Isbn => encode_isbn(&main)?,
        BarcodeFormat::Issn => encode_issn(&main)?,
        BarcodeFormat::Code128 => encode_code128_symbols(&ascii_symbols(value, "Code 128")?, value.to_string())?,
        BarcodeFormat::Gs1_128 => {
            let elems = gs1::parse(value)?;
            encode_code128_symbols(&gs1::to_symbols(&elems), gs1::hri(&elems))?
        }
        BarcodeFormat::Code39 => encode_code39(value, opts.check_digit, opts.full_ascii)?,
        BarcodeFormat::Itf => encode_itf(value, opts.check_digit)?,
        BarcodeFormat::Itf14 => encode_itf14(value)?,
    };
    if let Some(a) = addon {
        append_addon(&mut enc, &a)?;
    }
    Ok(enc)
}

/// Split a trailing EAN-2/EAN-5 add-on (`… 12`, `…+51999`) off the value when the main part
/// alone is a complete EAN-13 / ISBN / ISSN.
fn split_addon(value: &str, format: BarcodeFormat) -> (String, Option<String>) {
    let digits = |s: &str| s.chars().filter(|c| c.is_ascii_alphanumeric()).count();
    let valid_main = |n: usize| match format {
        BarcodeFormat::Ean13 => n == 12 || n == 13,
        BarcodeFormat::Isbn => n == 10 || n == 12 || n == 13,
        _ => n == 8 || n == 12 || n == 13,
    };
    let t = value.trim();
    if valid_main(digits(t)) {
        return (t.to_string(), None);
    }
    if let Some(i) = t.rfind(['+', ' ']) {
        let (main, add) = (t[..i].trim(), t[i + 1..].trim());
        if matches!(add.len(), 2 | 5) && add.bytes().all(|b| b.is_ascii_digit()) && valid_main(digits(main)) {
            return (main.to_string(), Some(add.to_string()));
        }
    }
    (t.to_string(), None)
}

/// Render a 1D barcode as a crisp vector SVG `<path>`.
pub fn render_svg(value: &str, opts: &BarcodeOptions) -> Result<String, String> {
    let enc = encode(value, opts)?;
    let qz = opts.quiet_zone.clamp(0, 40);
    let (ql, qr) = (qz.max(enc.min_quiet.0), qz.max(enc.min_quiet.1));
    let bearer = if enc.bearer { 4usize } else { 0 };
    let total_w = enc.modules.len() + ql + qr + 2 * bearer;
    let bar_h = opts.bar_height.clamp(8.0, 200.0);
    let has_guards = opts.guard_drop && enc.guard_mask.iter().any(|&g| g);
    let guard_extra = if has_guards || enc.addon_start.is_some() { (bar_h * 0.12).clamp(2.0, 8.0) } else { 0.0 };
    let total_h = bar_h + guard_extra + 2.0 * bearer as f64;
    let top = bearer as f64;
    let addon_top = top + bar_h * 0.18;

    let mut svg = String::with_capacity(enc.modules.len() * 8 + 256);
    let _ = write!(
        svg,
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {total_w} {total_h:.2}\" preserveAspectRatio=\"none\" shape-rendering=\"crispEdges\">"
    );

    if !opts.background.eq_ignore_ascii_case("transparent") && !opts.background.eq_ignore_ascii_case("none") {
        let _ = write!(
            svg,
            "<rect width=\"{total_w}\" height=\"{total_h:.2}\" fill=\"{}\"/>",
            opts.background
        );
    }

    let mut path = String::with_capacity(enc.modules.len() * 6);
    if bearer > 0 {
        // ITF-14 bearer bars: a closed frame (GS1 General Specifications §5.3.2.3)
        let b = bearer;
        let _ = write!(path, "M0,0h{total_w}v{b}h-{total_w}z");
        let _ = write!(path, "M0,{:.2}h{total_w}v{b}h-{total_w}z", total_h - b as f64);
        let _ = write!(path, "M0,0h{b}v{total_h:.2}h-{b}z");
        let _ = write!(path, "M{},0h{b}v{total_h:.2}h-{b}z", total_w - b);
    }
    let x0 = ql + bearer;
    let mut i = 0;
    while i < enc.modules.len() {
        if enc.modules[i] {
            let start = i;
            let is_guard = has_guards && enc.guard_mask[i];
            let is_addon = enc.addon_start.is_some_and(|a| i >= a);
            while i < enc.modules.len()
                && enc.modules[i]
                && (!has_guards || enc.guard_mask[i] == is_guard)
                && enc.addon_start.is_some_and(|a| i >= a) == is_addon
            {
                i += 1;
            }
            let w = i - start;
            let (y, h) = if is_addon {
                (addon_top, top + bar_h + guard_extra - addon_top)
            } else if is_guard {
                (top, bar_h + guard_extra)
            } else {
                (top, bar_h)
            };
            let _ = write!(path, "M{},{y:.2}h{}v{h:.2}h-{}z", start + x0, w, w);
        } else {
            i += 1;
        }
    }

    if !path.is_empty() {
        let _ = write!(svg, "<path fill=\"{}\" d=\"{path}\"/>", opts.color);
    }
    svg.push_str("</svg>");
    Ok(svg)
}

// ── EAN-13 / EAN-8 / ISBN / ISSN ─────────────────────────────────

// 7-bit patterns for L, G, R encodings (MSB first)
const EAN_L: [u8; 10] = [
    0b0001101, 0b0011001, 0b0010011, 0b0111101, 0b0100011,
    0b0110001, 0b0101111, 0b0111011, 0b0110111, 0b0001011,
];
const EAN_G: [u8; 10] = [
    0b0100111, 0b0110011, 0b0011011, 0b0100001, 0b0011101,
    0b0111001, 0b0000101, 0b0010001, 0b0001001, 0b0010111,
];
const EAN_R: [u8; 10] = [
    0b1110010, 0b1100110, 0b1101100, 0b1000010, 0b1011100,
    0b1001110, 0b1010000, 0b1000100, 0b1001000, 0b1110100,
];
// Parity pattern for the 6 left-hand digits of EAN-13 (0 = L, 1 = G)
const EAN13_PARITY: [u8; 10] = [
    0b000000, // 0: LLLLLL
    0b001011, // 1: LLGLGG
    0b001101, // 2: LLGGLG
    0b001110, // 3: LLGGGL
    0b010011, // 4: LGLLGG
    0b011001, // 5: LGGLLG
    0b011100, // 6: LGGGLL
    0b010101, // 7: LGLGLG
    0b010110, // 8: LGLGGL
    0b011010, // 9: LGGLGL
];

fn ean_check_digit(digits: &[u8]) -> u8 {
    // Standard GS1 Mod-10: from right to left, weights alternate 3, 1, 3, 1...
    let mut sum = 0u32;
    for (idx, &d) in digits.iter().rev().enumerate() {
        let weight = if idx % 2 == 0 { 3 } else { 1 };
        sum += d as u32 * weight;
    }
    ((10 - (sum % 10)) % 10) as u8
}

fn push_bits(out: &mut Vec<bool>, guard: &mut Vec<bool>, bits: u8, width: usize, is_guard: bool) {
    for shift in (0..width).rev() {
        out.push(((bits >> shift) & 1) != 0);
        guard.push(is_guard);
    }
}

fn clean_digits(raw: &str, label: &str) -> Result<Vec<u8>, String> {
    let mut digits = Vec::new();
    for ch in raw.chars() {
        if ch.is_ascii_digit() {
            digits.push(ch as u8 - b'0');
        } else if ch == '-' || ch == ' ' {
            continue;
        } else {
            return Err(format!("{label}: invalid character `{ch}` (expected digits)"));
        }
    }
    Ok(digits)
}

fn encode_ean13(value: &str) -> Result<EncodedBarcode, String> {
    let mut digits = clean_digits(value, "EAN-13")?;
    if digits.len() == 12 {
        digits.push(ean_check_digit(&digits));
    } else if digits.len() == 13 {
        let expected = ean_check_digit(&digits[..12]);
        if digits[12] != expected {
            return Err(format!(
                "EAN-13 check digit mismatch for `{value}` (expected `{expected}`, got `{}`)",
                digits[12]
            ));
        }
    } else {
        return Err(format!(
            "EAN-13 requires 12 or 13 digits, got {} in `{value}`",
            digits.len()
        ));
    }

    let mut modules = Vec::with_capacity(95);
    let mut guard = Vec::with_capacity(95);
    push_bits(&mut modules, &mut guard, 0b101, 3, true);

    let parity = EAN13_PARITY[digits[0] as usize];
    for i in 0..6 {
        let d = digits[i + 1] as usize;
        let use_g = ((parity >> (5 - i)) & 1) != 0;
        let pat = if use_g { EAN_G[d] } else { EAN_L[d] };
        push_bits(&mut modules, &mut guard, pat, 7, false);
    }

    push_bits(&mut modules, &mut guard, 0b01010, 5, true);

    for &d in &digits[7..13] {
        push_bits(&mut modules, &mut guard, EAN_R[d as usize], 7, false);
    }

    push_bits(&mut modules, &mut guard, 0b101, 3, true);

    let s: String = digits.iter().map(|d| (b'0' + d) as char).collect();
    let hri = format!("{} {} {}", &s[0..1], &s[1..7], &s[7..13]);
    // ISO/IEC 15420: 11 modules light margin left, 7 right
    Ok(EncodedBarcode { modules, guard_mask: guard, hri, min_quiet: (11, 7), addon_start: None, bearer: false })
}

fn encode_ean8(value: &str) -> Result<EncodedBarcode, String> {
    let mut digits = clean_digits(value, "EAN-8")?;
    if digits.len() == 7 {
        digits.push(ean_check_digit(&digits));
    } else if digits.len() == 8 {
        let expected = ean_check_digit(&digits[..7]);
        if digits[7] != expected {
            return Err(format!(
                "EAN-8 check digit mismatch for `{value}` (expected `{expected}`, got `{}`)",
                digits[7]
            ));
        }
    } else {
        return Err(format!(
            "EAN-8 requires 7 or 8 digits, got {} in `{value}`",
            digits.len()
        ));
    }

    let mut modules = Vec::with_capacity(67);
    let mut guard = Vec::with_capacity(67);
    push_bits(&mut modules, &mut guard, 0b101, 3, true);
    for &d in &digits[0..4] {
        push_bits(&mut modules, &mut guard, EAN_L[d as usize], 7, false);
    }
    push_bits(&mut modules, &mut guard, 0b01010, 5, true);
    for &d in &digits[4..8] {
        push_bits(&mut modules, &mut guard, EAN_R[d as usize], 7, false);
    }
    push_bits(&mut modules, &mut guard, 0b101, 3, true);

    let s: String = digits.iter().map(|d| (b'0' + d) as char).collect();
    let hri = format!("{} {}", &s[0..4], &s[4..8]);
    Ok(EncodedBarcode { modules, guard_mask: guard, hri, min_quiet: (7, 7), addon_start: None, bearer: false })
}

// EAN-2 / EAN-5 add-on symbols (ISO/IEC 15420 Annex, GS1 GenSpecs §5.2.3.4)
const EAN5_PARITY: [u8; 10] = [
    0b11000, 0b10100, 0b10010, 0b10001, 0b01100, 0b00110, 0b00011, 0b01010, 0b01001, 0b00101,
];

fn append_addon(enc: &mut EncodedBarcode, addon: &str) -> Result<(), String> {
    let digits = clean_digits(addon, "EAN add-on")?;
    let parity: Vec<bool> = match digits.len() {
        2 => {
            let v = (digits[0] * 10 + digits[1]) % 4;
            vec![v & 2 != 0, v & 1 != 0]
        }
        5 => {
            let sum = 3 * (digits[0] as u32 + digits[2] as u32 + digits[4] as u32) + 9 * (digits[1] as u32 + digits[3] as u32);
            let p = EAN5_PARITY[(sum % 10) as usize];
            (0..5).map(|i| (p >> (4 - i)) & 1 != 0).collect()
        }
        n => return Err(format!("EAN add-on must have 2 or 5 digits, got {n} (`{addon}`)")),
    };
    // 7–12 modules gap between main symbol and add-on; we use 9
    for _ in 0..9 {
        enc.modules.push(false);
        enc.guard_mask.push(false);
    }
    let start = enc.modules.len();
    push_bits(&mut enc.modules, &mut enc.guard_mask, 0b1011, 4, false);
    for (i, &d) in digits.iter().enumerate() {
        if i > 0 {
            push_bits(&mut enc.modules, &mut enc.guard_mask, 0b01, 2, false);
        }
        let pat = if parity[i] { EAN_G[d as usize] } else { EAN_L[d as usize] };
        push_bits(&mut enc.modules, &mut enc.guard_mask, pat, 7, false);
    }
    enc.addon_start = Some(start);
    enc.min_quiet.1 = 5;
    let add: String = digits.iter().map(|d| (b'0' + d) as char).collect();
    enc.hri = format!("{}  {add}", enc.hri);
    Ok(())
}

fn encode_isbn(value: &str) -> Result<EncodedBarcode, String> {
    let stripped: String = value
        .trim()
        .strip_prefix("ISBN")
        .or_else(|| value.trim().strip_prefix("isbn"))
        .unwrap_or(value)
        .chars()
        .filter(|&c| c != '-' && c != ' ')
        .collect();

    let ean13_str = if stripped.len() == 10 {
        // Validate ISBN-10 Mod-11 check digit
        let bytes = stripped.as_bytes();
        let mut sum = 0u32;
        for (i, &b) in bytes.iter().enumerate() {
            let val = if i == 9 && (b == b'X' || b == b'x') {
                10
            } else if b.is_ascii_digit() {
                (b - b'0') as u32
            } else {
                return Err(format!("ISBN-10: invalid character in `{value}`"));
            };
            sum += val * (10 - i as u32);
        }
        if sum % 11 != 0 {
            return Err(format!("ISBN-10 check digit invalid for `{value}`"));
        }
        format!("978{}", &stripped[..9])
    } else if stripped.len() == 12 || stripped.len() == 13 {
        if !stripped.starts_with("978") && !stripped.starts_with("979") {
            return Err(format!("ISBN-13 must start with 978 or 979, got `{value}`"));
        }
        stripped
    } else {
        return Err(format!("ISBN requires 10, 12, or 13 characters, got `{value}`"));
    };

    let mut enc = encode_ean13(&ean13_str)?;
    let compact: String = enc.hri.chars().filter(|c| c.is_ascii_digit()).collect();
    enc.hri = format!("ISBN {}", &compact);
    Ok(enc)
}

fn encode_issn(value: &str) -> Result<EncodedBarcode, String> {
    let stripped: String = value
        .trim()
        .strip_prefix("ISSN")
        .or_else(|| value.trim().strip_prefix("issn"))
        .unwrap_or(value)
        .chars()
        .filter(|&c| c != '-' && c != ' ')
        .collect();

    let (ean13_str, formatted_issn) = if stripped.len() == 8 {
        let bytes = stripped.as_bytes();
        let mut sum = 0u32;
        for (i, &b) in bytes.iter().enumerate() {
            let val = if i == 7 && (b == b'X' || b == b'x') {
                10
            } else if b.is_ascii_digit() {
                (b - b'0') as u32
            } else {
                return Err(format!("ISSN: invalid character in `{value}`"));
            };
            sum += val * (8 - i as u32);
        }
        if sum % 11 != 0 {
            return Err(format!("ISSN check digit invalid for `{value}`"));
        }
        let body = &stripped[..7];
        let check = bytes[7].to_ascii_uppercase() as char;
        (format!("977{body}00"), format!("ISSN {}-{}", &stripped[..4], format!("{}{}", &stripped[4..7], check)))
    } else if (stripped.len() == 12 || stripped.len() == 13) && stripped.starts_with("977") {
        let body = &stripped[3..10];
        // Compute Mod-11 ISSN check digit for display
        let mut sum = 0u32;
        for (i, b) in body.bytes().enumerate() {
            if !b.is_ascii_digit() {
                return Err(format!("ISSN EAN-13 contains non-digit in `{value}`"));
            }
            sum += (b - b'0') as u32 * (8 - i as u32);
        }
        let rem = (11 - (sum % 11)) % 11;
        let chk = if rem == 10 { 'X' } else { (b'0' + rem as u8) as char };
        (stripped.clone(), format!("ISSN {}-{}{}", &body[..4], &body[4..7], chk))
    } else {
        return Err(format!("ISSN requires 8 chars (e.g. 0378-5955) or 977-prefixed EAN-13, got `{value}`"));
    };

    let mut enc = encode_ean13(&ean13_str)?;
    enc.hri = formatted_issn;
    Ok(enc)
}

// ── Code 128 (ISO/IEC 15417) ─────────────────────────────────────

// Widths (bar, space, bar, space, bar, space) summing to 11 modules for codes 0..=105.
// Code 106 (Stop) has 7 elements summing to 13 modules: [2, 3, 3, 1, 1, 1, 2].
const CODE128_PATTERNS: [[u8; 6]; 106] = [
    [2,1,2,2,2,2], [2,2,2,1,2,2], [2,2,2,2,2,1], [1,2,1,2,2,3], [1,2,1,3,2,2],
    [1,3,1,2,2,2], [1,2,2,2,1,3], [1,2,2,3,1,2], [1,3,2,2,1,2], [2,2,1,2,1,3],
    [2,2,1,3,1,2], [2,3,1,2,1,2], [1,1,2,2,3,2], [1,2,2,1,3,2], [1,2,2,2,3,1],
    [1,1,3,2,2,2], [1,2,3,1,2,2], [1,2,3,2,2,1], [2,2,3,2,1,1], [2,2,1,1,3,2],
    [2,2,1,2,3,1], [2,1,3,2,1,2], [2,2,3,1,1,2], [3,1,2,1,3,1], [3,1,1,2,2,2],
    [3,2,1,1,2,2], [3,2,1,2,2,1], [3,1,2,2,1,2], [3,2,2,1,1,2], [3,2,2,2,1,1],
    [2,1,2,1,2,3], [2,1,2,3,2,1], [2,3,2,1,2,1], [1,1,1,3,2,3], [1,3,1,1,2,3],
    [1,3,1,3,2,1], [1,1,2,3,1,3], [1,3,2,1,1,3], [1,3,2,3,1,1], [2,1,1,3,1,3],
    [2,3,1,1,1,3], [2,3,1,3,1,1], [1,1,2,1,3,3], [1,1,2,3,3,1], [1,3,2,1,3,1],
    [1,1,3,1,2,3], [1,1,3,3,2,1], [1,3,3,1,2,1], [3,1,3,1,2,1], [2,1,1,3,3,1],
    [2,3,1,1,3,1], [2,1,3,1,1,3], [2,1,3,3,1,1], [2,1,3,1,3,1], [3,1,1,1,2,3],
    [3,1,1,3,2,1], [3,3,1,1,2,1], [3,1,2,1,1,3], [3,1,2,3,1,1], [3,3,2,1,1,1],
    [3,1,4,1,1,1], [2,2,1,4,1,1], [4,3,1,1,1,1], [1,1,1,2,2,4], [1,1,1,4,2,2],
    [1,2,1,1,2,4], [1,2,1,4,2,1], [1,4,1,1,2,2], [1,4,1,2,2,1], [1,1,2,2,1,4],
    [1,1,2,4,1,2], [1,2,2,1,1,4], [1,2,2,4,1,1], [1,4,2,1,1,2], [1,4,2,2,1,1],
    [2,4,1,2,1,1], [2,2,1,1,1,4], [4,1,3,1,1,1], [2,4,1,1,1,2], [1,3,4,1,1,1],
    [1,1,1,2,4,2], [1,2,1,1,4,2], [1,2,1,2,4,1], [1,1,4,2,1,2], [1,2,4,1,1,2],
    [1,2,4,2,1,1], [4,1,1,2,1,2], [4,2,1,1,1,2], [4,2,1,2,1,1], [2,1,2,1,4,1],
    [2,1,4,1,2,1], [4,1,2,1,2,1], [1,1,1,1,4,3], [1,1,1,3,4,1], [1,3,1,1,4,1],
    [1,1,4,1,1,3], [1,1,4,3,1,1], [4,1,1,1,1,3], [4,1,1,3,1,1], [1,1,3,1,4,1],
    [1,1,4,1,3,1], [3,1,1,1,4,1], [4,1,1,1,3,1], [2,1,1,4,1,2], [2,1,1,2,1,4],
    [2,1,1,2,3,2],
];
const CODE128_STOP: [u8; 7] = [2, 3, 3, 1, 1, 1, 2];

const C128_CODE_C: u8 = 99;
const C128_CODE_B: u8 = 100;
const C128_CODE_A: u8 = 101;
const C128_FNC1: u8 = 102;
const C128_START_A: u8 = 103;
const C128_START_B: u8 = 104;
const C128_START_C: u8 = 105;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum C128Set {
    A,
    B,
    C,
}

fn ascii_symbols(value: &str, label: &str) -> Result<Vec<Option<u8>>, String> {
    if value.is_empty() {
        return Err(format!("{label} requires non-empty value"));
    }
    if !value.is_ascii() {
        return Err(format!("{label} supports ASCII 0..127 only (found non-ASCII in `{value}`)"));
    }
    Ok(value.bytes().map(Some).collect())
}

/// Number of consecutive digits at `pos` and whether the run ends at the end of data or at FNC1
/// (both of which Code Set C can continue through).
fn digit_run(syms: &[Option<u8>], pos: usize) -> (usize, bool) {
    let d = syms[pos..].iter().take_while(|s| matches!(s, Some(b) if b.is_ascii_digit())).count();
    (d, pos + d == syms.len() || syms[pos + d].is_none())
}

/// Code 128 encoder over data symbols (`None` = FNC1).
fn encode_code128_symbols(syms: &[Option<u8>], hri: String) -> Result<EncodedBarcode, String> {
    if syms.iter().all(|s| s.is_none()) {
        return Err("Code 128 requires non-empty value".into());
    }
    let mut codes: Vec<u8> = Vec::with_capacity(syms.len() + 4);
    let first = syms.iter().position(|s| s.is_some()).unwrap_or(0);
    let (lead, lead_end) = digit_run(syms, first);
    let mut set = if lead >= 4 || (lead_end && lead >= 2 && lead % 2 == 0) {
        codes.push(C128_START_C);
        C128Set::C
    } else if matches!(syms[first], Some(b) if b < 32) {
        codes.push(C128_START_A);
        C128Set::A
    } else {
        codes.push(C128_START_B);
        C128Set::B
    };

    let mut i = 0;
    while i < syms.len() {
        let Some(b) = syms[i] else {
            codes.push(C128_FNC1);
            i += 1;
            continue;
        };
        let (d, run_end) = digit_run(syms, i);
        match set {
            C128Set::C => {
                if d >= 2 {
                    codes.push((b - b'0') * 10 + (syms[i + 1].unwrap_or(b'0') - b'0'));
                    i += 2;
                } else if b < 32 {
                    codes.push(C128_CODE_A);
                    set = C128Set::A;
                } else {
                    codes.push(C128_CODE_B);
                    set = C128Set::B;
                }
            }
            C128Set::A | C128Set::B => {
                if d >= 6 || (d >= 4 && run_end) {
                    if d % 2 == 1 {
                        codes.push(b - 32);
                        i += 1;
                    }
                    codes.push(C128_CODE_C);
                    set = C128Set::C;
                } else if set == C128Set::B && b < 32 {
                    codes.push(C128_CODE_A);
                    set = C128Set::A;
                } else if set == C128Set::A && b >= 96 {
                    codes.push(C128_CODE_B);
                    set = C128Set::B;
                } else if b < 32 {
                    codes.push(b + 64);
                    i += 1;
                } else {
                    codes.push(b - 32);
                    i += 1;
                }
            }
        }
    }

    // Weighted Mod-103 checksum
    let mut sum = codes[0] as u32;
    for (idx, &c) in codes.iter().enumerate().skip(1) {
        sum += (idx as u32) * (c as u32);
    }
    codes.push((sum % 103) as u8);

    let mut modules = Vec::with_capacity(codes.len() * 11 + 13);
    for c in codes {
        let pat = CODE128_PATTERNS[c as usize];
        let mut dark = true;
        for w in pat {
            for _ in 0..w {
                modules.push(dark);
            }
            dark = !dark;
        }
    }
    let mut dark = true;
    for w in CODE128_STOP {
        for _ in 0..w {
            modules.push(dark);
        }
        dark = !dark;
    }
    Ok(EncodedBarcode::plain(modules, hri, 10))
}

// ── Code 39 (ISO/IEC 16388) ──────────────────────────────────────

// 9 elements per character (bar, space, bar, space, bar, space, bar, space, bar);
// '1' = wide (3 modules), '0' = narrow (1 module).
const CODE39_TABLE: &[(char, u16)] = &[
    ('0', 0b000110100), ('1', 0b100100001), ('2', 0b001100001), ('3', 0b101100000),
    ('4', 0b000110001), ('5', 0b100110000), ('6', 0b001110000), ('7', 0b000100101),
    ('8', 0b100100100), ('9', 0b001100100), ('A', 0b100001001), ('B', 0b001001001),
    ('C', 0b101001000), ('D', 0b000011001), ('E', 0b100011000), ('F', 0b001011000),
    ('G', 0b000001101), ('H', 0b100001100), ('I', 0b001001100), ('J', 0b000011100),
    ('K', 0b100000011), ('L', 0b001000011), ('M', 0b101000010), ('N', 0b000010011),
    ('O', 0b100010010), ('P', 0b001010010), ('Q', 0b000000111), ('R', 0b100000110),
    ('S', 0b001000110), ('T', 0b000010110), ('U', 0b110000001), ('V', 0b011000001),
    ('W', 0b111000000), ('X', 0b010010001), ('Y', 0b110010000), ('Z', 0b011010000),
    ('-', 0b010000101), ('.', 0b110000100), (' ', 0b011000100), ('$', 0b010101000),
    ('/', 0b010100010), ('+', 0b010001010), ('%', 0b000101010),
];
const CODE39_STAR: u16 = 0b010010100;

/// Code 39 Full ASCII mapping (ISO/IEC 16388 Annex F): every ASCII byte as one or two characters.
fn code39_full_ascii(b: u8) -> Option<String> {
    let s = match b {
        0 => "%U".to_string(),
        1..=26 => format!("${}", (b'A' + b - 1) as char),
        27..=31 => format!("%{}", (b'A' + b - 27) as char),
        b' ' | b'-' | b'.' | b'0'..=b'9' | b'A'..=b'Z' => (b as char).to_string(),
        b'!'..=b',' | b'/' => format!("/{}", (b'A' + b - b'!') as char),
        b':' => "/Z".into(),
        b';'..=b'?' => format!("%{}", (b'F' + b - b';') as char),
        b'@' => "%V".into(),
        b'['..=b'_' => format!("%{}", (b'K' + b - b'[') as char),
        b'`' => "%W".into(),
        b'a'..=b'z' => format!("+{}", (b - 32) as char),
        b'{'..=127 => format!("%{}", (b'P' + b - b'{') as char),
        _ => return None,
    };
    Some(s)
}

fn encode_code39(value: &str, check_digit: bool, full_ascii: bool) -> Result<EncodedBarcode, String> {
    if value.is_empty() {
        return Err("Code 39 requires non-empty value".into());
    }
    let symbols = if full_ascii {
        let mut s = String::with_capacity(value.len() * 2);
        for b in value.bytes() {
            s.push_str(&code39_full_ascii(b).ok_or_else(|| format!("Code 39 Full ASCII: unsupported character in `{value}`"))?);
        }
        s
    } else {
        value.to_ascii_uppercase()
    };
    let mut indices = Vec::with_capacity(symbols.len() + 1);
    for ch in symbols.chars() {
        let Some(idx) = CODE39_TABLE.iter().position(|&(c, _)| c == ch) else {
            return Err(format!(
                "Code 39: unsupported character `{ch}` in `{value}` (use `full_ascii` for lower case and punctuation)"
            ));
        };
        indices.push(idx);
    }
    let mut hri = if full_ascii { value.to_string() } else { symbols };
    if check_digit {
        let sum: usize = indices.iter().sum();
        let chk = sum % 43;
        indices.push(chk);
        hri.push(CODE39_TABLE[chk].0);
    }

    let push_c39 = |out: &mut Vec<bool>, bits: u16| {
        let mut dark = true;
        for shift in (0..9).rev() {
            let w = if ((bits >> shift) & 1) != 0 { 3 } else { 1 };
            for _ in 0..w {
                out.push(dark);
            }
            dark = !dark;
        }
    };

    let mut modules = Vec::with_capacity((indices.len() + 2) * 16);
    push_c39(&mut modules, CODE39_STAR);
    modules.push(false);
    for idx in indices {
        push_c39(&mut modules, CODE39_TABLE[idx].1);
        modules.push(false);
    }
    push_c39(&mut modules, CODE39_STAR);

    Ok(EncodedBarcode::plain(modules, format!("*{hri}*"), 10))
}

// ── Interleaved 2 of 5 (ISO/IEC 16390) ───────────────────────────

// 5-element patterns per digit (1 = wide = 3 modules, 0 = narrow = 1 module)
const ITF_DIGITS: [u8; 10] = [
    0b00110, // 0
    0b10001, // 1
    0b01001, // 2
    0b11000, // 3
    0b00101, // 4
    0b10100, // 5
    0b01100, // 6
    0b00011, // 7
    0b10010, // 8
    0b01010, // 9
];

fn encode_itf(value: &str, check_digit: bool) -> Result<EncodedBarcode, String> {
    let mut digits = clean_digits(value, "ITF")?;
    if digits.is_empty() {
        return Err("ITF requires at least one digit (odd counts get a leading zero)".into());
    }
    if check_digit {
        digits.push(ean_check_digit(&digits));
    }
    if digits.len() % 2 == 1 {
        digits.insert(0, 0);
    }

    let mut modules = Vec::with_capacity(digits.len() * 9 + 10);
    // Start: narrow bar, narrow space, narrow bar, narrow space
    modules.extend_from_slice(&[true, false, true, false]);

    for pair in digits.chunks_exact(2) {
        let p_bar = ITF_DIGITS[pair[0] as usize];
        let p_spc = ITF_DIGITS[pair[1] as usize];
        for shift in (0..5).rev() {
            let bw = if ((p_bar >> shift) & 1) != 0 { 3 } else { 1 };
            let sw = if ((p_spc >> shift) & 1) != 0 { 3 } else { 1 };
            for _ in 0..bw {
                modules.push(true);
            }
            for _ in 0..sw {
                modules.push(false);
            }
        }
    }

    // Stop: wide bar (3), narrow space (1), narrow bar (1)
    modules.extend_from_slice(&[true, true, true, false, true]);

    let hri: String = digits.iter().map(|d| (b'0' + d) as char).collect();
    Ok(EncodedBarcode::plain(modules, hri, 10))
}

/// ITF-14 (GS1 GTIN-14 on shipping containers): 13 digits + Mod-10 check digit (or 14 validated),
/// quiet zones of at least 10 modules and bearer bars.
fn encode_itf14(value: &str) -> Result<EncodedBarcode, String> {
    let digits = clean_digits(value, "ITF-14")?;
    let body = match digits.len() {
        13 => digits.clone(),
        14 => {
            let want = ean_check_digit(&digits[..13]);
            if digits[13] != want {
                return Err(format!("ITF-14 check digit mismatch for `{value}` (expected `{want}`, got `{}`)", digits[13]));
            }
            digits[..13].to_vec()
        }
        n => return Err(format!("ITF-14 requires 13 or 14 digits, got {n} in `{value}`")),
    };
    let s: String = body.iter().map(|d| (b'0' + d) as char).collect();
    let mut enc = encode_itf(&s, true)?;
    let h = &enc.hri;
    enc.hri = format!("{} {} {} {} {}", &h[0..1], &h[1..3], &h[3..8], &h[8..13], &h[13..14]);
    enc.bearer = true;
    Ok(enc)
}

// ── Roundtrip Barcode Scanner & Verification Tests ───────────────

#[cfg(test)]
mod tests {
    use super::*;

    /// Parse our emitted SVG `<path fill="..." d="M<x>,0h<w>v<h>h-<w>z..."/>` back into a
    /// boolean module vector (removing quiet zones on both ends) to verify the actual SVG!
    fn scan_svg_modules(svg: &str) -> Vec<bool> {
        let vb_s = svg.find("viewBox=\"0 0 ").unwrap() + "viewBox=\"0 0 ".len();
        let vb_e = svg[vb_s..].find('"').unwrap() + vb_s;
        let total_w: usize = svg[vb_s..vb_e].split_whitespace().next().unwrap().parse().unwrap();
        let mut grid = vec![false; total_w];

        let d_s = svg.find("d=\"").unwrap() + 3;
        let d_e = svg[d_s..].find('"').unwrap() + d_s;
        let d = &svg[d_s..d_e];
        for seg in d.split('M').skip(1) {
            let (xy, tail) = seg.split_once('h').unwrap();
            let (xs, _) = xy.split_once(',').unwrap();
            let w_str = tail.split('v').next().unwrap();
            let x0: usize = xs.parse().unwrap();
            let w: usize = w_str.parse().unwrap();
            for dx in 0..w {
                grid[x0 + dx] = true;
            }
        }
        let first = grid.iter().position(|&b| b).expect("no dark bar");
        let last = grid.iter().rposition(|&b| b).expect("no dark bar");
        grid[first..=last].to_vec()
    }

    fn decode_ean13(mods: &[bool]) -> String {
        assert_eq!(mods.len(), 95);
        assert_eq!(&mods[0..3], &[true, false, true]);
        assert_eq!(&mods[45..50], &[false, true, false, true, false]);
        assert_eq!(&mods[92..95], &[true, false, true]);

        let read7 = |start: usize| -> u8 {
            let mut v = 0u8;
            for i in 0..7 {
                v = (v << 1) | (mods[start + i] as u8);
            }
            v
        };

        let mut parity = 0u8;
        let mut left = Vec::with_capacity(6);
        for i in 0..6 {
            let pat = read7(3 + i * 7);
            if let Some(d) = EAN_L.iter().position(|&p| p == pat) {
                parity <<= 1;
                left.push(d as u8);
            } else if let Some(d) = EAN_G.iter().position(|&p| p == pat) {
                parity = (parity << 1) | 1;
                left.push(d as u8);
            } else {
                panic!("invalid EAN-13 left pattern {pat:07b}");
            }
        }
        let first = EAN13_PARITY.iter().position(|&p| p == parity).expect("invalid parity") as u8;
        let mut right = Vec::with_capacity(6);
        for i in 0..6 {
            let pat = read7(50 + i * 7);
            let d = EAN_R.iter().position(|&p| p == pat).expect("invalid right pattern") as u8;
            right.push(d);
        }
        let mut all = vec![first];
        all.extend(left);
        all.extend(right);
        assert_eq!(ean_check_digit(&all[..12]), all[12]);
        all.into_iter().map(|d| (b'0' + d) as char).collect()
    }

    fn decode_ean8(mods: &[bool]) -> String {
        assert_eq!(mods.len(), 67);
        assert_eq!(&mods[0..3], &[true, false, true]);
        assert_eq!(&mods[31..36], &[false, true, false, true, false]);
        assert_eq!(&mods[64..67], &[true, false, true]);
        let read7 = |start: usize| -> u8 {
            let mut v = 0u8;
            for i in 0..7 {
                v = (v << 1) | (mods[start + i] as u8);
            }
            v
        };
        let mut all = Vec::with_capacity(8);
        for i in 0..4 {
            let d = EAN_L.iter().position(|&p| p == read7(3 + i * 7)).unwrap() as u8;
            all.push(d);
        }
        for i in 0..4 {
            let d = EAN_R.iter().position(|&p| p == read7(36 + i * 7)).unwrap() as u8;
            all.push(d);
        }
        assert_eq!(ean_check_digit(&all[..7]), all[7]);
        all.into_iter().map(|d| (b'0' + d) as char).collect()
    }

    fn run_lengths(mods: &[bool]) -> Vec<u8> {
        let mut runs = Vec::new();
        let mut i = 0;
        while i < mods.len() {
            let cur = mods[i];
            let mut len = 0u8;
            while i < mods.len() && mods[i] == cur {
                len += 1;
                i += 1;
            }
            runs.push(len);
        }
        runs
    }

    fn decode_code128(mods: &[bool]) -> String {
        let runs = run_lengths(mods);
        assert!(runs.len() >= 19 && (runs.len() - 7) % 6 == 0);
        assert_eq!(&runs[runs.len() - 7..], &CODE128_STOP);
        let sym_count = (runs.len() - 7) / 6;
        let mut codes = Vec::with_capacity(sym_count);
        for s in 0..sym_count {
            let slice: [u8; 6] = runs[s * 6..s * 6 + 6].try_into().unwrap();
            let c = CODE128_PATTERNS.iter().position(|&p| p == slice).expect("unknown C128 pattern") as u8;
            codes.push(c);
        }
        let check = *codes.last().unwrap();
        let data_codes = &codes[..codes.len() - 1];
        let mut sum = data_codes[0] as u32;
        for (i, &c) in data_codes.iter().enumerate().skip(1) {
            sum += (i as u32) * (c as u32);
        }
        assert_eq!((sum % 103) as u8, check, "Code 128 checksum mismatch");

        let mut set = match data_codes[0] {
            C128_START_A => C128Set::A,
            C128_START_B => C128Set::B,
            C128_START_C => C128Set::C,
            other => panic!("unexpected start code {other}"),
        };
        let mut out = String::new();
        for &c in &data_codes[1..] {
            match (set, c) {
                (_, C128_CODE_A) if set != C128Set::A => set = C128Set::A,
                (_, C128_CODE_B) if set != C128Set::B => set = C128Set::B,
                (_, C128_CODE_C) if set != C128Set::C => set = C128Set::C,
                (C128Set::C, 0..=99) => {
                    let _ = write!(out, "{c:02}");
                }
                (C128Set::B, 0..=95) => out.push((c + 32) as char),
                (C128Set::A, 0..=63) => out.push((c + 32) as char),
                (C128Set::A, 64..=95) => out.push((c - 64) as char),
                other => panic!("unexpected symbol {other:?}"),
            }
        }
        out
    }

    fn decode_code39(mods: &[bool]) -> String {
        let runs = run_lengths(mods);
        // Each char is 9 runs separated by 1 narrow space -> stride 10
        assert!((runs.len() + 1) % 10 == 0);
        let n = (runs.len() + 1) / 10;
        let mut chars = Vec::with_capacity(n);
        for i in 0..n {
            let mut bits = 0u16;
            for j in 0..9 {
                bits = (bits << 1) | u16::from(runs[i * 10 + j] >= 2);
            }
            if bits == CODE39_STAR {
                chars.push('*');
            } else {
                let &(ch, _) = CODE39_TABLE.iter().find(|&&(_, p)| p == bits).expect("unknown Code39 char");
                chars.push(ch);
            }
        }
        assert_eq!(chars.first(), Some(&'*'));
        assert_eq!(chars.last(), Some(&'*'));
        chars[1..chars.len() - 1].iter().collect()
    }

    fn decode_itf(mods: &[bool]) -> String {
        let runs = run_lengths(mods);
        assert_eq!(&runs[0..4], &[1, 1, 1, 1]);
        assert_eq!(&runs[runs.len() - 3..], &[3, 1, 1]);
        let body = &runs[4..runs.len() - 3];
        assert!(body.len() % 10 == 0);
        let mut out = String::new();
        for chunk in body.chunks_exact(10) {
            let mut bp = 0u8;
            let mut sp = 0u8;
            for i in 0..5 {
                bp = (bp << 1) | u8::from(chunk[i * 2] >= 2);
                sp = (sp << 1) | u8::from(chunk[i * 2 + 1] >= 2);
            }
            let d1 = ITF_DIGITS.iter().position(|&p| p == bp).unwrap();
            let d2 = ITF_DIGITS.iter().position(|&p| p == sp).unwrap();
            out.push((b'0' + d1 as u8) as char);
            out.push((b'0' + d2 as u8) as char);
        }
        out
    }

    #[test]
    fn barcode_svg_scan_roundtrip_all_symbologies() {
        // EAN-13 (auto check digit + explicit check digit)
        let svg13 = render_svg("400638133393", &BarcodeOptions { format: BarcodeFormat::Ean13, ..Default::default() }).unwrap();
        assert_eq!(decode_ean13(&scan_svg_modules(&svg13)), "4006381333931");
        assert!(encode("4006381333939", &BarcodeOptions { format: BarcodeFormat::Ean13, ..Default::default() }).is_err());

        // EAN-8
        let svg8 = render_svg("9638507", &BarcodeOptions { format: BarcodeFormat::Ean8, ..Default::default() }).unwrap();
        assert_eq!(decode_ean8(&scan_svg_modules(&svg8)), "96385074");

        // ISBN-10 & ISBN-13
        let svg_isbn10 = render_svg("3-16-148410-X", &BarcodeOptions { format: BarcodeFormat::Isbn, ..Default::default() }).unwrap();
        assert_eq!(decode_ean13(&scan_svg_modules(&svg_isbn10)), "9783161484100");
        let svg_isbn13 = render_svg("978-3-16-148410-0", &BarcodeOptions { format: BarcodeFormat::Isbn, ..Default::default() }).unwrap();
        assert_eq!(decode_ean13(&scan_svg_modules(&svg_isbn13)), "9783161484100");

        // ISSN
        let svg_issn = render_svg("0378-5955", &BarcodeOptions { format: BarcodeFormat::Issn, ..Default::default() }).unwrap();
        assert_eq!(decode_ean13(&scan_svg_modules(&svg_issn)), "9770378595002");

        // Code 128 (numeric, alphanumeric, mixed A/B/C)
        for sample in ["RE-2026-0042", "123456789012", "ABC-987654-xyz", "Papyros 1.0\tTAB"] {
            let svg = render_svg(sample, &BarcodeOptions { format: BarcodeFormat::Code128, ..Default::default() }).unwrap();
            assert_eq!(decode_code128(&scan_svg_modules(&svg)), sample);
        }

        // Code 39 (plain & with Mod-43 check digit)
        let svg39 = render_svg("INV-2026", &BarcodeOptions { format: BarcodeFormat::Code39, ..Default::default() }).unwrap();
        assert_eq!(decode_code39(&scan_svg_modules(&svg39)), "INV-2026");
        let svg39c = render_svg("CODE39", &BarcodeOptions { format: BarcodeFormat::Code39, check_digit: true, ..Default::default() }).unwrap();
        assert_eq!(decode_code39(&scan_svg_modules(&svg39c)), "CODE39W");

        // ITF (Interleaved 2 of 5)
        let svg_itf = render_svg("001234567890", &BarcodeOptions { format: BarcodeFormat::Itf, ..Default::default() }).unwrap();
        assert_eq!(decode_itf(&scan_svg_modules(&svg_itf)), "001234567890");
        let svg_itf14 = render_svg("1001234567890", &BarcodeOptions { format: BarcodeFormat::Itf, check_digit: true, ..Default::default() }).unwrap();
        assert_eq!(decode_itf(&scan_svg_modules(&svg_itf14)), "10012345678902");
    }

    #[test]
    fn gs1_128_full_ascii_itf14_and_addons() {
        let o = |format| BarcodeOptions { format, ..Default::default() };
        // GS1-128: FNC1 right after the start code, HRI with parentheses
        let e = encode("(00)340123450000000017", &o(BarcodeFormat::Gs1_128)).unwrap();
        assert_eq!(e.hri, "(00)340123450000000017");
        let svg = render_svg("(01)04012345678901(10)LOT42(17)261231", &o(BarcodeFormat::Gs1_128)).unwrap();
        let runs = run_lengths(&scan_svg_modules(&svg));
        assert_eq!(&runs[6..12], &CODE128_PATTERNS[C128_FNC1 as usize]);
        assert!(encode("(01)04012345678902", &o(BarcodeFormat::Gs1_128)).unwrap_err().contains("check digit"));

        // Code 39 Full ASCII
        assert!(encode("lower!", &o(BarcodeFormat::Code39)).is_err());
        let fa = BarcodeOptions { full_ascii: true, ..o(BarcodeFormat::Code39) };
        let svg39 = render_svg("Ab!", &fa).unwrap();
        assert_eq!(decode_code39(&scan_svg_modules(&svg39)), "A+B/A");

        // ITF-14: check digit, bearer bars, GS1 grouping
        let e = encode("1540014128876", &o(BarcodeFormat::Itf14)).unwrap();
        assert!(e.bearer);
        assert_eq!(e.hri, "1 54 00141 28876 3");
        assert!(encode("15400141288760", &o(BarcodeFormat::Itf14)).is_err());

        // EAN add-ons via value suffix or option; EAN-13 light margins 11/7
        let e = encode("4006381333931 12", &o(BarcodeFormat::Ean13)).unwrap();
        assert_eq!(e.addon_start, Some(95 + 9));
        assert_eq!(e.modules.len(), 95 + 9 + 4 + 7 + 2 + 7);
        let e5 = encode("978-3-16-148410-0", &BarcodeOptions { addon: Some("51999".into()), ..o(BarcodeFormat::Isbn) }).unwrap();
        assert_eq!(e5.modules.len(), 95 + 9 + 4 + 5 * 7 + 4 * 2);
        assert_eq!(encode("400638133393", &o(BarcodeFormat::Ean13)).unwrap().min_quiet, (11, 7));
        assert!(encode("4006381333931 123", &o(BarcodeFormat::Ean13)).is_err());
    }
}
