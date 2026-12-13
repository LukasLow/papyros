//! Pure-Rust 1D barcode encoder & vector SVG renderer (0 external dependencies).
//!
//! Supported symbologies:
//! - EAN-13 (ISO/IEC 15420) — 12 digits (auto check digit) or 13 digits (validated)
//! - EAN-8  (ISO/IEC 15420) — 7 digits (auto check digit) or 8 digits (validated)
//! - ISBN   (ISBN-10 / ISBN-13 -> EAN-13 with formatted HRI)
//! - ISSN   (ISO 3297 -> 977 EAN-13 with formatted HRI)
//! - Code 128 (ISO/IEC 15417 — full ASCII 0..127 with optimal Code A/B/C switching)
//! - Code 39  (ISO/IEC 16388 — optional Mod-43 check digit)
//! - ITF / Interleaved 2 of 5 (ISO/IEC 16390 — optional Mod-10 check digit)

use std::fmt::Write;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BarcodeFormat {
    Code128,
    Ean13,
    Ean8,
    Code39,
    Itf,
    Isbn,
    Issn,
}

impl BarcodeFormat {
    pub fn parse(s: &str) -> Result<Self, String> {
        match s.trim().to_ascii_lowercase().replace(['-', '_', ' '], "").as_str() {
            "code128" | "c128" | "128" => Ok(Self::Code128),
            "ean13" | "gtin13" => Ok(Self::Ean13),
            "ean8" | "gtin8" => Ok(Self::Ean8),
            "code39" | "c39" | "39" => Ok(Self::Code39),
            "itf" | "itf14" | "i2of5" | "interleaved2of5" => Ok(Self::Itf),
            "isbn" | "isbn13" | "isbn10" => Ok(Self::Isbn),
            "issn" => Ok(Self::Issn),
            other => Err(format!(
                "unsupported barcode format `{other}` (expected code128, ean13, ean8, code39, itf, isbn, issn)"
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
}

pub fn encode(value: &str, format: BarcodeFormat, check_digit: bool) -> Result<EncodedBarcode, String> {
    match format {
        BarcodeFormat::Ean13 => encode_ean13(value),
        BarcodeFormat::Ean8 => encode_ean8(value),
        BarcodeFormat::Isbn => encode_isbn(value),
        BarcodeFormat::Issn => encode_issn(value),
        BarcodeFormat::Code128 => encode_code128(value),
        BarcodeFormat::Code39 => encode_code39(value, check_digit),
        BarcodeFormat::Itf => encode_itf(value, check_digit),
    }
}

/// Render a 1D barcode as a crisp vector SVG `<path>`.
pub fn render_svg(value: &str, opts: &BarcodeOptions) -> Result<String, String> {
    let enc = encode(value, opts.format, opts.check_digit)?;
    let qz = opts.quiet_zone.clamp(0, 40);
    let total_w = enc.modules.len() + 2 * qz;
    let bar_h = opts.bar_height.clamp(8.0, 200.0);
    let has_guards = opts.guard_drop && enc.guard_mask.iter().any(|&g| g);
    let guard_extra = if has_guards { (bar_h * 0.12).clamp(2.0, 8.0) } else { 0.0 };
    let total_h = bar_h + guard_extra;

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
    let mut i = 0;
    while i < enc.modules.len() {
        if enc.modules[i] {
            let start = i;
            let is_guard = has_guards && enc.guard_mask[i];
            while i < enc.modules.len() && enc.modules[i] && (!has_guards || enc.guard_mask[i] == is_guard) {
                i += 1;
            }
            let w = i - start;
            let h = if is_guard { total_h } else { bar_h };
            let _ = write!(path, "M{},0h{}v{h:.2}h-{}z", start + qz, w, w);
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
    Ok(EncodedBarcode { modules, guard_mask: guard, hri })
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
    Ok(EncodedBarcode { modules, guard_mask: guard, hri })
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
const C128_START_A: u8 = 103;
const C128_START_B: u8 = 104;
const C128_START_C: u8 = 105;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum C128Set {
    A,
    B,
    C,
}

fn count_digits(bytes: &[u8], pos: usize) -> usize {
    bytes[pos..].iter().take_while(|b| b.is_ascii_digit()).count()
}

fn encode_code128(value: &str) -> Result<EncodedBarcode, String> {
    if value.is_empty() {
        return Err("Code 128 requires non-empty value".into());
    }
    let bytes = value.as_bytes();
    for &b in bytes {
        if b > 127 {
            return Err(format!("Code 128 supports ASCII 0..127 only (found non-ASCII in `{value}`)"));
        }
    }

    let mut codes: Vec<u8> = Vec::with_capacity(bytes.len() + 4);
    let mut i = 0;

    // Pick optimal start code set
    let lead_digits = count_digits(bytes, 0);
    let mut set = if lead_digits >= 4 || (lead_digits == bytes.len() && lead_digits >= 2 && lead_digits % 2 == 0) {
        codes.push(C128_START_C);
        C128Set::C
    } else if bytes[0] < 32 {
        codes.push(C128_START_A);
        C128Set::A
    } else {
        codes.push(C128_START_B);
        C128Set::B
    };

    while i < bytes.len() {
        match set {
            C128Set::C => {
                let d = count_digits(bytes, i);
                if d >= 2 {
                    let pair = (bytes[i] - b'0') * 10 + (bytes[i + 1] - b'0');
                    codes.push(pair);
                    i += 2;
                } else if bytes[i] < 32 {
                    codes.push(C128_CODE_A);
                    set = C128Set::A;
                } else {
                    codes.push(C128_CODE_B);
                    set = C128Set::B;
                }
            }
            C128Set::B => {
                let d = count_digits(bytes, i);
                if d >= 6 || (d >= 4 && i + d == bytes.len()) {
                    if d % 2 == 1 {
                        // Emit one digit in B so remaining is even for C
                        codes.push(bytes[i] - 32);
                        i += 1;
                    }
                    codes.push(C128_CODE_C);
                    set = C128Set::C;
                } else if bytes[i] < 32 {
                    codes.push(C128_CODE_A);
                    set = C128Set::A;
                } else {
                    codes.push(bytes[i] - 32);
                    i += 1;
                }
            }
            C128Set::A => {
                let d = count_digits(bytes, i);
                if d >= 6 || (d >= 4 && i + d == bytes.len()) {
                    if d % 2 == 1 {
                        codes.push(bytes[i] - 32);
                        i += 1;
                    }
                    codes.push(C128_CODE_C);
                    set = C128Set::C;
                } else if bytes[i] >= 96 {
                    codes.push(C128_CODE_B);
                    set = C128Set::B;
                } else if bytes[i] < 32 {
                    codes.push(bytes[i] + 64);
                    i += 1;
                } else {
                    codes.push(bytes[i] - 32);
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

    let guard_mask = vec![false; modules.len()];
    Ok(EncodedBarcode {
        modules,
        guard_mask,
        hri: value.to_string(),
    })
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

fn encode_code39(value: &str, check_digit: bool) -> Result<EncodedBarcode, String> {
    if value.is_empty() {
        return Err("Code 39 requires non-empty value".into());
    }
    let upper = value.to_ascii_uppercase();
    let mut indices = Vec::with_capacity(upper.len() + 1);
    for ch in upper.chars() {
        let Some(idx) = CODE39_TABLE.iter().position(|&(c, _)| c == ch) else {
            return Err(format!("Code 39: unsupported character `{ch}` in `{value}`"));
        };
        indices.push(idx);
    }
    let mut hri = upper;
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

    let guard_mask = vec![false; modules.len()];
    Ok(EncodedBarcode {
        modules,
        guard_mask,
        hri: format!("*{hri}*"),
    })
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
        return Err("ITF requires at least 2 digits".into());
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
    let guard_mask = vec![false; modules.len()];
    Ok(EncodedBarcode { modules, guard_mask, hri })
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
        assert!(encode("4006381333939", BarcodeFormat::Ean13, false).is_err());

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
}
