//! Pure-Rust 2D matrix code encoders & vector SVG renderer (0 external dependencies).
//!
//! Supported symbologies:
//! - **DataMatrix ECC 200** (ISO/IEC 16022, square 10x10..144x144) + **GS1-DataMatrix** (FNC1)
//! - **Aztec Code** (ISO/IEC 24778, Compact layers 1..4 & Full layers 1..32)
//! - **PDF417** (ISO/IEC 15438, Byte compaction + GF(929) Reed-Solomon + 3-cluster patterns)

use std::fmt::Write;
use super::pdf417_table::PDF417_CLUSTERS;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MatrixFormat {
    DataMatrix,
    Gs1DataMatrix,
    Aztec,
    AztecRune,
    Pdf417,
}

impl MatrixFormat {
    pub fn parse(s: &str) -> Result<Self, String> {
        match s.trim().to_ascii_lowercase().replace(['-', '_', ' '], "").as_str() {
            "datamatrix" | "dm" | "ecc200" => Ok(Self::DataMatrix),
            "gs1datamatrix" | "gs1dm" | "gs1" => Ok(Self::Gs1DataMatrix),
            "aztec" | "azteccode" => Ok(Self::Aztec),
            "aztecrune" | "rune" => Ok(Self::AztecRune),
            "pdf417" => Ok(Self::Pdf417),
            other => Err(format!(
                "unsupported matrix code format `{other}` (expected datamatrix, gs1-datamatrix, aztec, aztec-rune, pdf417)"
            )),
        }
    }
}

#[derive(Debug, Clone)]
pub struct MatrixOptions {
    pub format: MatrixFormat,
    pub color: String,
    pub background: String,
    pub quiet_zone: usize,
    /// Aztec ECC percentage (5..90, default 23) or PDF417 ECC level (0..8, default 2).
    pub ecc: Option<usize>,
    /// PDF417 column count (1..30; `None` = auto).
    pub cols: Option<usize>,
    /// PDF417 vertical row height in modules (default 3.0).
    pub row_height: f64,
    /// Force GS1 FNC1 prefix for DataMatrix.
    pub gs1: bool,
    /// DataMatrix symbol shape (square, rectangular, DMRE or smallest).
    pub shape: DmShape,
}

impl Default for MatrixOptions {
    fn default() -> Self {
        Self {
            format: MatrixFormat::DataMatrix,
            color: "#000000".into(),
            background: "#ffffff".into(),
            quiet_zone: 2,
            ecc: None,
            cols: None,
            row_height: 3.0,
            gs1: false,
            shape: DmShape::Square,
        }
    }
}

#[derive(Debug, Clone)]
pub struct MatrixGrid {
    pub width: usize,
    pub height: usize,
    pub modules: Vec<bool>,
    /// Row height scaling factor (1.0 for square 2D codes, ~3.0 for PDF417).
    pub row_scale: f64,
}

impl MatrixGrid {
    fn new(width: usize, height: usize, row_scale: f64) -> Self {
        Self { width, height, modules: vec![false; width * height], row_scale }
    }
    fn get(&self, x: usize, y: usize) -> bool {
        self.modules[y * self.width + x]
    }
    fn set(&mut self, x: usize, y: usize, v: bool) {
        self.modules[y * self.width + x] = v;
    }
}

pub fn encode(value: &str, opts: &MatrixOptions) -> Result<MatrixGrid, String> {
    if value.is_empty() {
        return Err("matrix code requires non-empty `value`".into());
    }
    match opts.format {
        MatrixFormat::DataMatrix => encode_datamatrix(value, opts.gs1, opts.shape),
        MatrixFormat::Gs1DataMatrix => encode_datamatrix(value, true, opts.shape),
        MatrixFormat::Aztec => encode_aztec(value, opts.ecc.unwrap_or(23), false),
        MatrixFormat::AztecRune => encode_aztec(value, 0, true),
        MatrixFormat::Pdf417 => encode_pdf417(value, opts.cols, opts.ecc, opts.row_height),
    }
}

/// Render a 2D matrix code as a crisp run-length vector SVG `<path>`.
pub fn render_svg(value: &str, opts: &MatrixOptions) -> Result<String, String> {
    let grid = encode(value, opts)?;
    let qz = opts.quiet_zone.clamp(0, 16);
    let rh = grid.row_scale;
    let total_w = (grid.width + 2 * qz) as f64;
    let total_h = (grid.height as f64) * rh + (2 * qz) as f64;

    let mut svg = String::with_capacity(grid.width * grid.height * 4 + 256);
    let _ = write!(
        svg,
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {total_w} {total_h}\" shape-rendering=\"crispEdges\">"
    );

    if !opts.background.eq_ignore_ascii_case("transparent") && !opts.background.eq_ignore_ascii_case("none") {
        let _ = write!(svg, "<rect width=\"{total_w}\" height=\"{total_h}\" fill=\"{}\"/>", opts.background);
    }

    let mut path = String::with_capacity(grid.width * grid.height * 4);
    for y in 0..grid.height {
        let py = (y as f64) * rh + qz as f64;
        let mut x = 0;
        while x < grid.width {
            if grid.get(x, y) {
                let start = x;
                while x < grid.width && grid.get(x, y) {
                    x += 1;
                }
                let w = x - start;
                let _ = write!(path, "M{},{py}h{w}v{rh}h-{w}z", start + qz);
            } else {
                x += 1;
            }
        }
    }

    if !path.is_empty() {
        let _ = write!(svg, "<path fill=\"{}\" d=\"{path}\"/>", opts.color);
    }
    svg.push_str("</svg>");
    Ok(svg)
}

// ── Generic GF(2^m) Reed-Solomon (generator base alpha^1 = 2) ────

struct Gf2m {
    exp: Vec<u16>,
    log: Vec<u16>,
}

impl Gf2m {
    fn new(bits: u32, poly: u32) -> Self {
        let size = 1usize << bits;
        let mut exp = vec![0u16; size * 2];
        let mut log = vec![0u16; size];
        let mut x = 1u32;
        for i in 0..(size - 1) {
            exp[i] = x as u16;
            log[x as usize] = i as u16;
            x <<= 1;
            if x >= size as u32 {
                x ^= poly;
            }
        }
        for i in (size - 1)..(size * 2) {
            exp[i] = exp[i - (size - 1)];
        }
        Self { exp, log }
    }

    fn mul(&self, a: u16, b: u16) -> u16 {
        if a == 0 || b == 0 {
            0
        } else {
            self.exp[self.log[a as usize] as usize + self.log[b as usize] as usize]
        }
    }

    /// Reed-Solomon ECC codewords with roots `alpha^1 .. alpha^ec_count`.
    fn rs_encode(&self, data: &[u16], ec_count: usize) -> Vec<u16> {
        let mut gpoly = vec![0u16; ec_count + 1];
        gpoly[0] = 1;
        for i in 1..=ec_count {
            let root = self.exp[i];
            for j in (1..=i).rev() {
                gpoly[j] = gpoly[j - 1] ^ self.mul(gpoly[j], root);
            }
            gpoly[0] = self.mul(gpoly[0], root);
        }
        // gpoly[ec_count] is leading coeff (1), gpoly[0] is constant term
        let mut rem = vec![0u16; ec_count];
        for &d in data {
            let factor = d ^ rem[0];
            rem.rotate_left(1);
            rem[ec_count - 1] = 0;
            if factor != 0 {
                for j in 0..ec_count {
                    rem[j] ^= self.mul(gpoly[ec_count - 1 - j], factor);
                }
            }
        }
        rem
    }
}

// ── 1. DataMatrix ECC 200 (ISO/IEC 16022) + DMRE (ISO/IEC 21471) ──

#[derive(Clone, Copy)]
struct DmSize {
    rows: usize,
    cols: usize,
    /// Data region size (without finder/timing borders).
    region_h: usize,
    region_w: usize,
    data_cw: usize,
    ec_cw: usize,
    blocks: usize,
    kind: DmKind,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DmKind {
    Square,
    Rect,
    Dmre,
}

const fn dm(rows: usize, cols: usize, region_h: usize, region_w: usize, data_cw: usize, ec_cw: usize, blocks: usize, kind: DmKind) -> DmSize {
    DmSize { rows, cols, region_h, region_w, data_cw, ec_cw, blocks, kind }
}

// ISO/IEC 16022 Table 7 (24 square + 6 rectangular sizes) and ISO/IEC 21471 Table 7 (DMRE).
const DM_SIZES: &[DmSize] = &[
    dm(10, 10, 8, 8, 3, 5, 1, DmKind::Square),
    dm(12, 12, 10, 10, 5, 7, 1, DmKind::Square),
    dm(14, 14, 12, 12, 8, 10, 1, DmKind::Square),
    dm(16, 16, 14, 14, 12, 12, 1, DmKind::Square),
    dm(18, 18, 16, 16, 18, 14, 1, DmKind::Square),
    dm(20, 20, 18, 18, 22, 18, 1, DmKind::Square),
    dm(22, 22, 20, 20, 30, 20, 1, DmKind::Square),
    dm(24, 24, 22, 22, 36, 24, 1, DmKind::Square),
    dm(26, 26, 24, 24, 44, 28, 1, DmKind::Square),
    dm(32, 32, 14, 14, 62, 36, 1, DmKind::Square),
    dm(36, 36, 16, 16, 86, 42, 1, DmKind::Square),
    dm(40, 40, 18, 18, 114, 48, 1, DmKind::Square),
    dm(44, 44, 20, 20, 144, 56, 1, DmKind::Square),
    dm(48, 48, 22, 22, 174, 68, 1, DmKind::Square),
    dm(52, 52, 24, 24, 204, 84, 2, DmKind::Square),
    dm(64, 64, 14, 14, 280, 112, 2, DmKind::Square),
    dm(72, 72, 16, 16, 368, 144, 4, DmKind::Square),
    dm(80, 80, 18, 18, 456, 192, 4, DmKind::Square),
    dm(88, 88, 20, 20, 576, 224, 4, DmKind::Square),
    dm(96, 96, 22, 22, 696, 272, 4, DmKind::Square),
    dm(104, 104, 24, 24, 816, 336, 6, DmKind::Square),
    dm(120, 120, 18, 18, 1050, 408, 6, DmKind::Square),
    dm(132, 132, 20, 20, 1304, 496, 8, DmKind::Square),
    dm(144, 144, 22, 22, 1558, 620, 10, DmKind::Square),
    dm(8, 18, 6, 16, 5, 7, 1, DmKind::Rect),
    dm(8, 32, 6, 14, 10, 11, 1, DmKind::Rect),
    dm(12, 26, 10, 24, 16, 14, 1, DmKind::Rect),
    dm(12, 36, 10, 16, 22, 18, 1, DmKind::Rect),
    dm(16, 36, 14, 16, 32, 24, 1, DmKind::Rect),
    dm(16, 48, 14, 22, 49, 28, 1, DmKind::Rect),
    dm(8, 48, 6, 22, 18, 15, 1, DmKind::Dmre),
    dm(8, 64, 6, 14, 24, 18, 1, DmKind::Dmre),
    dm(8, 80, 6, 18, 32, 22, 1, DmKind::Dmre),
    dm(8, 96, 6, 22, 38, 28, 1, DmKind::Dmre),
    dm(8, 120, 6, 18, 49, 32, 1, DmKind::Dmre),
    dm(8, 144, 6, 22, 63, 36, 1, DmKind::Dmre),
    dm(12, 64, 10, 14, 43, 27, 1, DmKind::Dmre),
    dm(12, 88, 10, 20, 64, 36, 1, DmKind::Dmre),
    dm(16, 64, 14, 14, 62, 36, 1, DmKind::Dmre),
    dm(20, 36, 18, 16, 44, 28, 1, DmKind::Dmre),
    dm(20, 44, 18, 20, 56, 34, 1, DmKind::Dmre),
    dm(20, 64, 18, 14, 84, 42, 1, DmKind::Dmre),
    dm(22, 48, 20, 22, 72, 38, 1, DmKind::Dmre),
    dm(24, 48, 22, 22, 80, 41, 1, DmKind::Dmre),
    dm(24, 64, 22, 14, 108, 46, 1, DmKind::Dmre),
    dm(26, 40, 24, 18, 70, 38, 1, DmKind::Dmre),
    dm(26, 48, 24, 22, 90, 42, 1, DmKind::Dmre),
    dm(26, 64, 24, 14, 118, 50, 1, DmKind::Dmre),
];

/// Symbol shape preference for DataMatrix.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DmShape {
    Square,
    Rect,
    /// Rectangular incl. DMRE (ISO/IEC 21471) extensions.
    Dmre,
    /// Smallest symbol of any shape.
    Auto,
}

impl DmShape {
    pub fn parse(s: &str) -> Result<Self, String> {
        match s.trim().to_ascii_lowercase().as_str() {
            "" | "square" => Ok(Self::Square),
            "rect" | "rectangle" | "rectangular" => Ok(Self::Rect),
            "dmre" => Ok(Self::Dmre),
            "auto" => Ok(Self::Auto),
            other => Err(format!("unknown DataMatrix shape `{other}` (expected square, rect, dmre, auto)")),
        }
    }
}

const DM_PAD: u8 = 129;
const DM_LATCH_C40: u8 = 230;
const DM_LATCH_B256: u8 = 231;
const DM_FNC1: u8 = 232;
const DM_UPPER_SHIFT: u8 = 235;
const DM_LATCH_TEXT: u8 = 239;
const DM_ECI: u8 = 241;
const DM_UNLATCH: u8 = 254;

/// One data symbol: a byte or FNC1 (`None`).
type DmSym = Option<u8>;

fn dm_ascii(syms: &[DmSym], out: &mut Vec<u8>) {
    let mut i = 0;
    while i < syms.len() {
        match (syms[i], syms.get(i + 1).copied().flatten()) {
            (None, _) => {
                out.push(DM_FNC1);
                i += 1;
            }
            (Some(a), Some(b)) if a.is_ascii_digit() && b.is_ascii_digit() => {
                out.push((a - b'0') * 10 + (b - b'0') + 130);
                i += 2;
            }
            (Some(a), _) if a >= 128 => {
                out.push(DM_UPPER_SHIFT);
                out.push(a - 128 + 1);
                i += 1;
            }
            (Some(a), _) => {
                out.push(a + 1);
                i += 1;
            }
        }
    }
}

/// C40 (`text == false`) or Text values for one symbol.
fn dm_c40_values(s: DmSym, text: bool, out: &mut Vec<u8>) {
    let Some(b) = s else {
        out.extend_from_slice(&[1, 27]); // Shift 2, FNC1
        return;
    };
    if b >= 128 {
        out.extend_from_slice(&[1, 30]); // Shift 2, Upper Shift
        dm_c40_values(Some(b - 128), text, out);
        return;
    }
    let (basic_lo, shift3_lo) = if text { (b'a', b'A') } else { (b'A', b'a') };
    match b {
        b' ' => out.push(3),
        b'0'..=b'9' => out.push(b - b'0' + 4),
        _ if (basic_lo..basic_lo + 26).contains(&b) => out.push(b - basic_lo + 14),
        0..=31 => out.extend_from_slice(&[0, b]),
        33..=47 => out.extend_from_slice(&[1, b - 33]),
        58..=64 => out.extend_from_slice(&[1, b - 58 + 15]),
        91..=95 => out.extend_from_slice(&[1, b - 91 + 22]),
        96 => out.extend_from_slice(&[2, 0]),
        _ if (shift3_lo..shift3_lo + 26).contains(&b) => out.extend_from_slice(&[2, b - shift3_lo + 1]),
        123..=127 => out.extend_from_slice(&[2, b - 123 + 27]),
        _ => unreachable!(),
    }
}

/// Encode `syms` in C40/Text, falling back to ASCII for long digit runs and for the tail that
/// does not fill a complete C40 triplet.
fn dm_c40_segmented(syms: &[DmSym], text: bool, out: &mut Vec<u8>) {
    let mut i = 0;
    while i < syms.len() {
        let digits = syms[i..].iter().take_while(|s| matches!(s, Some(b) if b.is_ascii_digit())).count();
        if digits >= 6 || (digits >= 2 && i + digits == syms.len()) {
            dm_ascii(&syms[i..i + digits], out);
            i += digits;
            continue;
        }
        // C40 segment up to the next long digit run
        let mut end = i;
        while end < syms.len() {
            let d = syms[end..].iter().take_while(|s| matches!(s, Some(b) if b.is_ascii_digit())).count();
            if d >= 6 || (d >= 2 && end + d == syms.len()) {
                break;
            }
            end += d.max(1);
        }
        // Back off whole symbols until the value count is a multiple of 3
        let mut vals_per: Vec<Vec<u8>> = syms[i..end]
            .iter()
            .map(|&s| {
                let mut v = Vec::new();
                dm_c40_values(s, text, &mut v);
                v
            })
            .collect();
        let mut tail = Vec::new();
        while vals_per.iter().map(Vec::len).sum::<usize>() % 3 != 0 {
            vals_per.pop();
            tail.push(syms[i + vals_per.len()]);
        }
        tail.reverse();
        if !vals_per.is_empty() {
            out.push(if text { DM_LATCH_TEXT } else { DM_LATCH_C40 });
            let flat: Vec<u8> = vals_per.into_iter().flatten().collect();
            for t in flat.chunks_exact(3) {
                let v = 1600 * t[0] as u32 + 40 * t[1] as u32 + t[2] as u32 + 1;
                out.push((v / 256) as u8);
                out.push((v % 256) as u8);
            }
            out.push(DM_UNLATCH);
        }
        dm_ascii(&tail, out);
        i = end;
    }
}

/// Base256 for the whole payload (only when no FNC1 is involved). Randomisation happens later,
/// because the 255-state algorithm depends on the absolute codeword position.
fn dm_base256(bytes: &[u8], out: &mut Vec<u8>) -> Option<std::ops::Range<usize>> {
    out.push(DM_LATCH_B256);
    let start = out.len();
    let n = bytes.len();
    if n <= 249 {
        out.push(n as u8);
    } else if n <= 1555 {
        out.push((n / 250 + 249) as u8);
        out.push((n % 250) as u8);
    } else {
        return None;
    }
    out.extend_from_slice(bytes);
    Some(start..out.len())
}

fn dm_randomize_255(cw: &mut [u8], range: std::ops::Range<usize>) {
    for pos in range {
        let r = ((149 * (pos + 1)) % 255) + 1;
        cw[pos] = ((cw[pos] as usize + r) % 256) as u8;
    }
}

fn encode_datamatrix(value: &str, gs1: bool, shape: DmShape) -> Result<MatrixGrid, String> {
    // Data symbols (FNC1 = None). GS1: validated AIs in HRI `(01)…` or raw `^1`/GS form.
    let syms: Vec<DmSym> = if gs1 {
        let elems = super::gs1::parse(value)?;
        super::gs1::to_symbols(&elems)
    } else {
        value.bytes().map(Some).collect()
    };
    let mut prefix = Vec::new();
    if !value.is_ascii() {
        prefix.extend_from_slice(&[DM_ECI, 26 + 1]); // ECI 000026 = UTF-8
    }

    // Candidate encodations; keep the shortest.
    let mut best: Option<(Vec<u8>, Option<std::ops::Range<usize>>)> = None;
    let mut consider = |cw: Vec<u8>, b256: Option<std::ops::Range<usize>>| {
        if best.as_ref().is_none_or(|(b, _)| cw.len() < b.len()) {
            best = Some((cw, b256));
        }
    };
    let mut a = prefix.clone();
    dm_ascii(&syms, &mut a);
    consider(a, None);
    for text in [false, true] {
        let mut c = prefix.clone();
        dm_c40_segmented(&syms, text, &mut c);
        consider(c, None);
    }
    if !gs1 {
        let mut b = prefix.clone();
        if let Some(r) = dm_base256(value.as_bytes(), &mut b) {
            consider(b, Some(r));
        }
    }
    let (mut cw, b256) = best.expect("at least the ASCII encodation exists");

    // A trailing C40/Text unlatch may be dropped when the data fills the symbol exactly.
    let fits = |s: &DmSize, n: usize| match shape {
        DmShape::Square => s.kind == DmKind::Square && s.data_cw >= n,
        DmShape::Rect => s.kind == DmKind::Rect && s.data_cw >= n,
        DmShape::Dmre => s.kind != DmKind::Square && s.data_cw >= n,
        DmShape::Auto => s.data_cw >= n,
    };
    let exact_without_unlatch = cw.last() == Some(&DM_UNLATCH)
        && DM_SIZES.iter().filter(|s| fits(s, cw.len() - 1)).min_by_key(|s| s.rows * s.cols).is_some_and(|s| s.data_cw == cw.len() - 1);
    if exact_without_unlatch {
        cw.pop();
    }
    let spec = DM_SIZES
        .iter()
        .filter(|s| fits(s, cw.len()))
        .min_by_key(|s| (s.rows * s.cols, s.rows))
        .copied()
        .ok_or_else(|| {
            let max = DM_SIZES.iter().filter(|s| fits(s, 0)).map(|s| s.data_cw).max().unwrap_or(0);
            format!("DataMatrix payload too long ({} codewords, max {max} for this shape)", cw.len())
        })?;
    if let Some(r) = b256 {
        dm_randomize_255(&mut cw, r);
    }

    // Pad to spec.data_cw (ISO 16022 §5.2.3, 253-state randomisation)
    if cw.len() < spec.data_cw {
        cw.push(DM_PAD);
        while cw.len() < spec.data_cw {
            let pos = cw.len() + 1;
            let r = ((149 * pos) % 253) + 1;
            let v = 129 + r;
            cw.push(if v <= 254 { v as u8 } else { (v - 254) as u8 });
        }
    }

    // Interleaved GF(256) poly 0x12D Reed-Solomon error correction
    let gf = Gf2m::new(8, 0x12D);
    let ec_per_block = spec.ec_cw / spec.blocks;
    let mut all_cw = vec![0u8; spec.data_cw + spec.ec_cw];
    all_cw[..spec.data_cw].copy_from_slice(&cw);
    let special_144 = spec.rows == 144;
    for b in 0..spec.blocks {
        let block_data: Vec<u16> = cw.iter().skip(b).step_by(spec.blocks).map(|&c| c as u16).collect();
        let ec = gf.rs_encode(&block_data, ec_per_block);
        let out_b = if special_144 { (b + 2) % 10 } else { b };
        for (j, &e) in ec.iter().enumerate() {
            all_cw[spec.data_cw + j * spec.blocks + out_b] = e as u8;
        }
    }

    // Utah placement on the mapping matrix (data regions without finder borders)
    let regions_v = (spec.rows) / (spec.region_h + 2);
    let regions_h = (spec.cols) / (spec.region_w + 2);
    let nrow = spec.region_h * regions_v;
    let ncol = spec.region_w * regions_h;
    let mapping = dm_place_codewords(&all_cw, nrow, ncol);

    // Compose the symbol: L-shaped finder + clock track around every data region
    let mut grid = MatrixGrid::new(spec.cols, spec.rows, 1.0);
    let (step_y, step_x) = (spec.region_h + 2, spec.region_w + 2);
    for ry in 0..regions_v {
        for rx in 0..regions_h {
            let ox = rx * step_x;
            let oy = ry * step_y;
            for x in 0..step_x {
                grid.set(ox + x, oy, x % 2 == 0);
                grid.set(ox + x, oy + step_y - 1, true);
            }
            for y in 0..step_y {
                grid.set(ox, oy + y, true);
                grid.set(ox + step_x - 1, oy + y, y % 2 == 1);
            }
            for y in 0..spec.region_h {
                for x in 0..spec.region_w {
                    let v = mapping[(ry * spec.region_h + y) * ncol + (rx * spec.region_w + x)];
                    grid.set(ox + 1 + x, oy + 1 + y, v);
                }
            }
        }
    }
    Ok(grid)
}

fn dm_set_bit(bits: &mut [bool], assigned: &mut [bool], nrow: usize, ncol: usize, r: isize, c: isize, val: bool) {
    let nr = nrow as isize;
    let nc = ncol as isize;
    let mut rr = r;
    let mut cc = c;
    if rr < 0 {
        rr += nr;
        cc += 4 - ((nr + 4) % 8);
    }
    if cc < 0 {
        cc += nc;
        rr += 4 - ((nc + 4) % 8);
    }
    let idx = (rr as usize) * ncol + (cc as usize);
    bits[idx] = val;
    assigned[idx] = true;
}

fn dm_utah(bits: &mut [bool], assigned: &mut [bool], nrow: usize, ncol: usize, row: isize, col: isize, byte: u8) {
    let coords = [
        (row - 2, col - 2), (row - 2, col - 1),
        (row - 1, col - 2), (row - 1, col - 1), (row - 1, col),
        (row,     col - 2), (row,     col - 1), (row,     col),
    ];
    for (i, (r, c)) in coords.into_iter().enumerate() {
        dm_set_bit(bits, assigned, nrow, ncol, r, c, (byte >> (7 - i)) & 1 != 0);
    }
}

fn dm_place_codewords(cw: &[u8], nrow: usize, ncol: usize) -> Vec<bool> {
    let mut assigned = vec![false; nrow * ncol];
    let mut bits = vec![false; nrow * ncol];

    let nr = nrow as isize;
    let nc = ncol as isize;
    let mut row: isize = 4;
    let mut col: isize = 0;
    let mut pos = 0usize;

    let place_coords = |bits: &mut [bool], assigned: &mut [bool], coords: [(isize, isize); 8], byte: u8| {
        for (i, (r, c)) in coords.into_iter().enumerate() {
            dm_set_bit(bits, assigned, nrow, ncol, r, c, (byte >> (7 - i)) & 1 != 0);
        }
    };

    loop {
        if row == nr && col == 0 {
            let b = cw[pos]; pos += 1;
            place_coords(&mut bits, &mut assigned, [(nr-1,0),(nr-1,1),(nr-1,2),(0,nc-2),(0,nc-1),(1,nc-1),(2,nc-1),(3,nc-1)], b);
        } else if row == nr - 2 && col == 0 && nc % 4 != 0 {
            let b = cw[pos]; pos += 1;
            place_coords(&mut bits, &mut assigned, [(nr-3,0),(nr-2,0),(nr-1,0),(0,nc-4),(0,nc-3),(0,nc-2),(0,nc-1),(1,nc-1)], b);
        } else if row == nr - 2 && col == 0 && nc % 8 == 4 {
            let b = cw[pos]; pos += 1;
            place_coords(&mut bits, &mut assigned, [(nr-3,0),(nr-2,0),(nr-1,0),(0,nc-2),(0,nc-1),(1,nc-1),(2,nc-1),(3,nc-1)], b);
        } else if row == nr + 4 && col == 2 && nc % 8 == 0 {
            let b = cw[pos]; pos += 1;
            place_coords(&mut bits, &mut assigned, [(nr-1,0),(nr-1,nc-1),(0,nc-3),(0,nc-2),(0,nc-1),(1,nc-3),(1,nc-2),(1,nc-1)], b);
        }

        // Sweep upward-right
        loop {
            if row < nr && col >= 0 && !assigned[(row as usize) * ncol + (col as usize)] {
                dm_utah(&mut bits, &mut assigned, nrow, ncol, row, col, cw[pos]);
                pos += 1;
            }
            row -= 2;
            col += 2;
            if !(row >= 0 && col < nc) {
                break;
            }
        }
        row += 1;
        col += 3;

        // Sweep downward-left
        loop {
            if row >= 0 && col < nc && !assigned[(row as usize) * ncol + (col as usize)] {
                dm_utah(&mut bits, &mut assigned, nrow, ncol, row, col, cw[pos]);
                pos += 1;
            }
            row += 2;
            col -= 2;
            if !(row < nr && col >= 0) {
                break;
            }
        }
        row += 3;
        col += 1;

        if !(row < nr || col < nc) {
            break;
        }
    }

    // Fixed bottom-right corner pattern if untouched
    if !assigned[(nrow - 1) * ncol + (ncol - 1)] {
        bits[(nrow - 1) * ncol + (ncol - 1)] = true;
        bits[(nrow - 2) * ncol + (ncol - 2)] = true;
    }
    bits
}

// ── 2. Aztec Code (ISO/IEC 24778) ────────────────────────────────

fn aztec_word_size(layers: usize) -> usize {
    match layers {
        0..=2 => 6,
        3..=8 => 8,
        9..=22 => 10,
        _ => 12,
    }
}

fn aztec_poly(word_size: usize) -> u32 {
    match word_size {
        4 => 0x13,
        6 => 0x43,
        8 => 0x12D,
        10 => 0x409,
        12 => 0x1069,
        _ => unreachable!(),
    }
}

fn aztec_total_bits(layers: usize, compact: bool) -> usize {
    let base = if compact { 88 } else { 112 };
    (base + 16 * layers) * layers
}

fn push_u32_bits(out: &mut Vec<bool>, val: u32, count: usize) {
    for shift in (0..count).rev() {
        out.push(((val >> shift) & 1) != 0);
    }
}

/// The five Aztec text modes (ISO/IEC 24778 §7.3.1, Table 2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AzMode {
    Upper = 0,
    Lower = 1,
    Mixed = 2,
    Digit = 3,
    Punct = 4,
}

const AZ_MODES: [AzMode; 5] = [AzMode::Upper, AzMode::Lower, AzMode::Mixed, AzMode::Digit, AzMode::Punct];

fn az_mode_bits(m: AzMode) -> usize {
    if m == AzMode::Digit { 4 } else { 5 }
}

/// Code of a single byte in `mode`, if the mode can represent it.
fn az_code(mode: AzMode, b: u8) -> Option<u32> {
    let c = match mode {
        AzMode::Upper => match b {
            b' ' => 1,
            b'A'..=b'Z' => (b - b'A') as u32 + 2,
            _ => return None,
        },
        AzMode::Lower => match b {
            b' ' => 1,
            b'a'..=b'z' => (b - b'a') as u32 + 2,
            _ => return None,
        },
        AzMode::Digit => match b {
            b' ' => 1,
            b'0'..=b'9' => (b - b'0') as u32 + 2,
            b',' => 12,
            b'.' => 13,
            _ => return None,
        },
        AzMode::Mixed => match b {
            b' ' => 1,
            1..=13 => b as u32 + 1,
            27..=31 => b as u32 - 12,
            b'@' => 20,
            b'\\' => 21,
            b'^' => 22,
            b'_' => 23,
            b'`' => 24,
            b'|' => 25,
            b'~' => 26,
            127 => 27,
            _ => return None,
        },
        AzMode::Punct => {
            const PUNCT: &[u8] = b"\r\0\0\0\0!\"#$%&'()*+,-./:;<=>?[]{}";
            // index 0 = CR (code 1); indices 1..=4 are the two-byte pairs (codes 2..=5)
            match PUNCT.iter().position(|&p| p == b && p != 0) {
                Some(i) => i as u32 + 1,
                None => return None,
            }
        }
    };
    Some(c)
}

/// Two-byte Punct codes: CR LF, ". ", ", ", ": ".
fn az_punct_pair(a: u8, b: u8) -> Option<u32> {
    match (a, b) {
        (b'\r', b'\n') => Some(2),
        (b'.', b' ') => Some(3),
        (b',', b' ') => Some(4),
        (b':', b' ') => Some(5),
        _ => None,
    }
}

/// Latch sequence `from` → `to` as `(code, bits)` tokens (ISO/IEC 24778 Table 3).
fn az_latch(from: AzMode, to: AzMode) -> &'static [(u32, usize)] {
    use AzMode::*;
    match (from, to) {
        (Upper, Lower) => &[(28, 5)],
        (Upper, Mixed) => &[(29, 5)],
        (Upper, Digit) => &[(30, 5)],
        (Upper, Punct) => &[(29, 5), (30, 5)],
        (Lower, Upper) => &[(30, 5), (14, 4)],
        (Lower, Mixed) => &[(29, 5)],
        (Lower, Digit) => &[(30, 5)],
        (Lower, Punct) => &[(29, 5), (30, 5)],
        (Mixed, Upper) => &[(29, 5)],
        (Mixed, Lower) => &[(28, 5)],
        (Mixed, Digit) => &[(29, 5), (30, 5)],
        (Mixed, Punct) => &[(30, 5)],
        (Digit, Upper) => &[(14, 4)],
        (Digit, Lower) => &[(14, 4), (28, 5)],
        (Digit, Mixed) => &[(14, 4), (29, 5)],
        (Digit, Punct) => &[(14, 4), (29, 5), (30, 5)],
        (Punct, Upper) => &[(31, 5)],
        (Punct, Lower) => &[(31, 5), (28, 5)],
        (Punct, Mixed) => &[(31, 5), (29, 5)],
        (Punct, Digit) => &[(31, 5), (30, 5)],
        _ => &[],
    }
}

fn az_tokens_cost(t: &[(u32, usize)]) -> usize {
    t.iter().map(|&(_, n)| n).sum()
}

#[derive(Clone, Copy)]
enum AzStep {
    Start,
    /// Latch at the same position from another mode.
    Latch(AzMode),
    /// `len` bytes (1, or 2 for a Punct pair) in the current mode.
    Direct(usize),
    /// Punct shift for `len` bytes (1 or 2).
    PunctShift(usize),
    /// Upper shift for one byte.
    UpperShift,
    /// Binary shift of `len` bytes.
    Binary(usize),
}

/// Optimal (shortest) Aztec high-level encoding over all five text modes plus Binary Shift
/// (dynamic programming over `(position, mode)`). Non-ASCII input is announced as UTF-8 via ECI 26.
fn aztec_encode_bits(bytes: &[u8]) -> Vec<bool> {
    const INF: usize = usize::MAX / 4;
    let n = bytes.len();
    let mut cost = vec![[INF; 5]; n + 1];
    let mut back: Vec<[(usize, AzMode, AzStep); 5]> = vec![[(0, AzMode::Upper, AzStep::Start); 5]; n + 1];
    cost[0][AzMode::Upper as usize] = 0;

    for i in 0..=n {
        // Latch closure at position i (latch chains are at most two hops).
        for _ in 0..2 {
            for from in AZ_MODES {
                if cost[i][from as usize] >= INF {
                    continue;
                }
                for to in AZ_MODES {
                    if from == to {
                        continue;
                    }
                    let c = cost[i][from as usize] + az_tokens_cost(az_latch(from, to));
                    if c < cost[i][to as usize] {
                        cost[i][to as usize] = c;
                        back[i][to as usize] = (i, from, AzStep::Latch(from));
                    }
                }
            }
        }
        if i == n {
            break;
        }
        let b = bytes[i];
        for m in AZ_MODES {
            let base = cost[i][m as usize];
            if base >= INF {
                continue;
            }
            let mi = m as usize;
            let relax = |cost: &mut Vec<[usize; 5]>, back: &mut Vec<[(usize, AzMode, AzStep); 5]>, j: usize, c: usize, step: AzStep| {
                if c < cost[j][mi] {
                    cost[j][mi] = c;
                    back[j][mi] = (i, m, step);
                }
            };
            if az_code(m, b).is_some() {
                relax(&mut cost, &mut back, i + 1, base + az_mode_bits(m), AzStep::Direct(1));
            }
            let pair = (i + 1 < n).then(|| az_punct_pair(b, bytes[i + 1])).flatten();
            if m == AzMode::Punct {
                if pair.is_some() {
                    relax(&mut cost, &mut back, i + 2, base + 5, AzStep::Direct(2));
                }
            } else {
                let shift = az_mode_bits(m);
                if az_code(AzMode::Punct, b).is_some() {
                    relax(&mut cost, &mut back, i + 1, base + shift + 5, AzStep::PunctShift(1));
                }
                if pair.is_some() {
                    relax(&mut cost, &mut back, i + 2, base + shift + 5, AzStep::PunctShift(2));
                }
            }
            if matches!(m, AzMode::Lower | AzMode::Digit) && b.is_ascii_uppercase() {
                relax(&mut cost, &mut back, i + 1, base + az_mode_bits(m) + 5, AzStep::UpperShift);
            }
            if matches!(m, AzMode::Upper | AzMode::Lower | AzMode::Mixed) {
                for len in 1..=(n - i).min(2078) {
                    let header = 5 + if len <= 31 { 5 } else { 16 };
                    relax(&mut cost, &mut back, i + len, base + header + 8 * len, AzStep::Binary(len));
                }
            }
        }
    }

    // Reconstruct the cheapest path.
    let mut mode = AZ_MODES.into_iter().min_by_key(|&m| cost[n][m as usize]).unwrap_or(AzMode::Upper);
    let mut pos = n;
    let mut steps = Vec::new();
    loop {
        let (pi, pm, step) = back[pos][mode as usize];
        if matches!(step, AzStep::Start) {
            break;
        }
        steps.push((pi, pm, step, mode));
        pos = pi;
        mode = pm;
    }
    steps.reverse();

    let mut bits = Vec::with_capacity(n * 6 + 32);
    if !bytes.is_ascii() {
        // P/S FLG(2) "26" → ECI 26 (UTF-8)
        push_u32_bits(&mut bits, 0, 5);
        push_u32_bits(&mut bits, 0, 5);
        push_u32_bits(&mut bits, 2, 3);
        push_u32_bits(&mut bits, 2 + 2, 4);
        push_u32_bits(&mut bits, 6 + 2, 4);
    }
    for (i, m, step, target) in steps {
        match step {
            AzStep::Start => {}
            AzStep::Latch(from) => {
                for &(code, n) in az_latch(from, target) {
                    push_u32_bits(&mut bits, code, n);
                }
            }
            AzStep::Direct(len) => {
                let code = if len == 2 {
                    az_punct_pair(bytes[i], bytes[i + 1]).unwrap()
                } else {
                    az_code(m, bytes[i]).unwrap()
                };
                push_u32_bits(&mut bits, code, az_mode_bits(m));
            }
            AzStep::PunctShift(len) => {
                push_u32_bits(&mut bits, 0, az_mode_bits(m));
                let code = if len == 2 {
                    az_punct_pair(bytes[i], bytes[i + 1]).unwrap()
                } else {
                    az_code(AzMode::Punct, bytes[i]).unwrap()
                };
                push_u32_bits(&mut bits, code, 5);
            }
            AzStep::UpperShift => {
                push_u32_bits(&mut bits, if m == AzMode::Digit { 15 } else { 28 }, az_mode_bits(m));
                push_u32_bits(&mut bits, az_code(AzMode::Upper, bytes[i]).unwrap(), 5);
            }
            AzStep::Binary(len) => {
                push_u32_bits(&mut bits, 31, 5);
                if len <= 31 {
                    push_u32_bits(&mut bits, len as u32, 5);
                } else {
                    push_u32_bits(&mut bits, 0, 5);
                    push_u32_bits(&mut bits, (len - 31) as u32, 11);
                }
                for &b in &bytes[i..i + len] {
                    push_u32_bits(&mut bits, b as u32, 8);
                }
            }
        }
    }
    bits
}

/// Bit stuffing (ISO/IEC 24778 §7.3.1.2): a codeword must never be all-zero or all-one.
fn aztec_stuff_bits(bits: &[bool], word_size: usize) -> Vec<u16> {
    let n = bits.len();
    let mask: u16 = (1u16 << word_size) - 2;
    let mut words = Vec::with_capacity(n / word_size + 2);
    let mut i: isize = 0;
    while (i as usize) < n {
        let mut word = 0u16;
        for j in 0..word_size {
            let idx = i as usize + j;
            if idx >= n || bits[idx] {
                word |= 1 << (word_size - 1 - j);
            }
        }
        if word & mask == mask {
            words.push(word & mask);
            i -= 1;
        } else if word & mask == 0 {
            words.push(word | 1);
            i -= 1;
        } else {
            words.push(word);
        }
        i += word_size as isize;
    }
    words
}

/// Draw the 9×9 (compact) or 13×13 (full) bullseye plus the six orientation marks.
fn aztec_draw_bullseye(grid: &mut MatrixGrid, center: usize, size: usize) {
    for r in (0..size).step_by(2) {
        for a in (center - r)..=(center + r) {
            grid.set(a, center - r, true);
            grid.set(a, center + r, true);
            grid.set(center - r, a, true);
            grid.set(center + r, a, true);
        }
    }
    grid.set(center - size, center - size, true);
    grid.set(center - size + 1, center - size, true);
    grid.set(center - size, center - size + 1, true);
    grid.set(center + size, center - size, true);
    grid.set(center + size, center - size + 1, true);
    grid.set(center + size, center + size - 1, true);
}

fn aztec_draw_mode_message(grid: &mut MatrixGrid, compact: bool, center: usize, mode_bits: &[bool]) {
    if compact {
        for i in 0..7 {
            let offset = center - 3 + i;
            grid.set(offset, center - 5, mode_bits[i]);
            grid.set(center + 5, offset, mode_bits[i + 7]);
            grid.set(offset, center + 5, mode_bits[20 - i]);
            grid.set(center - 5, offset, mode_bits[27 - i]);
        }
    } else {
        for i in 0..10 {
            let offset = center - 5 + i + i / 5;
            grid.set(offset, center - 7, mode_bits[i]);
            grid.set(center + 7, offset, mode_bits[i + 10]);
            grid.set(offset, center + 7, mode_bits[29 - i]);
            grid.set(center - 7, offset, mode_bits[39 - i]);
        }
    }
}

fn aztec_mode_message(compact: bool, layers: usize, message_words: usize) -> Vec<bool> {
    let gf16 = Gf2m::new(4, 0x13);
    let mut head = Vec::new();
    let ec = if compact {
        push_u32_bits(&mut head, (layers - 1) as u32, 2);
        push_u32_bits(&mut head, (message_words - 1) as u32, 6);
        5
    } else {
        push_u32_bits(&mut head, (layers - 1) as u32, 5);
        push_u32_bits(&mut head, (message_words - 1) as u32, 11);
        6
    };
    let syms = bits_to_nibbles(&head);
    let ecw = gf16.rs_encode(&syms, ec);
    let mut out = Vec::with_capacity(40);
    for &s in syms.iter().chain(ecw.iter()) {
        push_u32_bits(&mut out, s as u32, 4);
    }
    out
}

/// Aztec Rune (ISO/IEC 24778 §8): an 11×11 symbol carrying a single value 0..=255.
fn encode_aztec_rune(value: u8) -> MatrixGrid {
    let gf16 = Gf2m::new(4, 0x13);
    let syms = [(value >> 4) as u16, (value & 0xf) as u16];
    let ecw = gf16.rs_encode(&syms, 5);
    let mut bits = Vec::with_capacity(28);
    for &s in syms.iter().chain(ecw.iter()) {
        push_u32_bits(&mut bits, s as u32, 4);
    }
    for (i, b) in bits.iter_mut().enumerate() {
        // XOR with 1010… so that a rune can never be mistaken for a compact symbol
        *b ^= i % 2 == 0;
    }
    let mut grid = MatrixGrid::new(11, 11, 1.0);
    aztec_draw_bullseye(&mut grid, 5, 5);
    aztec_draw_mode_message(&mut grid, true, 5, &bits);
    grid
}

fn encode_aztec(value: &str, ecc_percent: usize, rune: bool) -> Result<MatrixGrid, String> {
    if rune {
        let v: u8 = value
            .trim()
            .parse()
            .map_err(|_| format!("Aztec rune `value` must be a number 0..=255, got `{value}`"))?;
        return Ok(encode_aztec_rune(v));
    }
    let ecc_pct = ecc_percent.clamp(5, 90);
    let bits = aztec_encode_bits(value.as_bytes());
    let ecc_bits = bits.len() * ecc_pct / 100 + 11;
    let total_size_bits = bits.len() + ecc_bits;

    // Smallest symbol: compact 1..=4 layers, then full 4..=32 layers (same order as ISO Annex / zxing).
    let mut chosen: Option<(bool, usize, usize, Vec<u16>)> = None;
    for i in 0..=32usize {
        let compact = i <= 3;
        let layers = if compact { i + 1 } else { i };
        if !compact && layers < 4 {
            continue;
        }
        let total_bits = aztec_total_bits(layers, compact);
        if total_size_bits > total_bits {
            continue;
        }
        let ws = aztec_word_size(layers);
        let usable = total_bits - total_bits % ws;
        let stuffed = aztec_stuff_bits(&bits, ws);
        if stuffed.len() * ws + ecc_bits > usable {
            continue;
        }
        if compact && stuffed.len() > 64 {
            continue;
        }
        if stuffed.len() > 2048 {
            continue;
        }
        chosen = Some((compact, layers, ws, stuffed));
        break;
    }
    let (compact, layers, ws, data_cw) =
        chosen.ok_or_else(|| format!("Aztec payload too large ({} bytes)", value.len()))?;

    let total_bits = aztec_total_bits(layers, compact);
    let total_cw = total_bits / ws;
    let gf = Gf2m::new(ws as u32, aztec_poly(ws));
    let ec_cw = gf.rs_encode(&data_cw, total_cw - data_cw.len());

    let mut msg_bits = Vec::with_capacity(total_bits);
    msg_bits.resize(total_bits % ws, false);
    for &w in data_cw.iter().chain(ec_cw.iter()) {
        push_u32_bits(&mut msg_bits, w as u32, ws);
    }

    let mode_bits = aztec_mode_message(compact, layers, data_cw.len());

    // Matrix size & alignment map (full symbols skip the reference grid lines).
    let base_size = if compact { 11 + 4 * layers } else { 14 + 4 * layers };
    let mut align_map = vec![0usize; base_size];
    let matrix_size;
    if compact {
        matrix_size = base_size;
        for (i, a) in align_map.iter_mut().enumerate() {
            *a = i;
        }
    } else {
        matrix_size = base_size + 1 + 2 * ((base_size / 2 - 1) / 15);
        let orig_center = base_size / 2;
        let center = matrix_size / 2;
        for i in 0..orig_center {
            let new_offset = i + i / 15;
            align_map[orig_center - i - 1] = center - new_offset - 1;
            align_map[orig_center + i] = center + new_offset + 1;
        }
    }

    let mut grid = MatrixGrid::new(matrix_size, matrix_size, 1.0);
    let center = matrix_size / 2;

    // Data layers, spiralling outward-in: each layer is written as four 2-module-wide bands.
    let mut row_off = 0usize;
    for i in 0..layers {
        let row_size = (layers - i) * 4 + if compact { 9 } else { 12 };
        let low = i * 2;
        let high = base_size - 1 - low;
        for j in 0..row_size {
            let col_off = j * 2;
            for k in 0..2 {
                grid.set(align_map[low + k], align_map[low + j], msg_bits[row_off + col_off + k]);
                grid.set(align_map[low + j], align_map[high - k], msg_bits[row_off + row_size * 2 + col_off + k]);
                grid.set(align_map[high - k], align_map[high - j], msg_bits[row_off + row_size * 4 + col_off + k]);
                grid.set(align_map[high - j], align_map[low + k], msg_bits[row_off + row_size * 6 + col_off + k]);
            }
        }
        row_off += row_size * 8;
    }

    aztec_draw_mode_message(&mut grid, compact, center, &mode_bits);
    aztec_draw_bullseye(&mut grid, center, if compact { 5 } else { 7 });

    // Reference grid (full symbols only): every 16 modules from the center, alternating modules
    // starting with the center's parity so that it passes through the dark bullseye rings.
    if !compact {
        let mut i = 0usize;
        let mut j = 0usize;
        while i < base_size / 2 - 1 {
            let mut k = center & 1;
            while k < matrix_size {
                grid.set(center - j, k, true);
                grid.set(center + j, k, true);
                grid.set(k, center - j, true);
                grid.set(k, center + j, true);
                k += 2;
            }
            i += 15;
            j += 16;
        }
    }

    Ok(grid)
}

fn bits_to_nibbles(bits: &[bool]) -> Vec<u16> {
    bits.chunks_exact(4)
        .map(|c| ((c[0] as u16) << 3) | ((c[1] as u16) << 2) | ((c[2] as u16) << 1) | (c[3] as u16))
        .collect()
}

// ── 3. PDF417 (ISO/IEC 15438) ────────────────────────────────────

const PDF417_START: u32 = 0x1fea8; // 17 bits: 8,1,1,1,1,1,1,3
const PDF417_STOP: u32 = 0x3fa29;  // 18 bits: 7,1,1,3,1,1,1,2,1

const PDF417_TEXT: u16 = 900;
const PDF417_BYTE: u16 = 901;
const PDF417_NUMERIC: u16 = 902;
const PDF417_SHIFT_BYTE: u16 = 913;
const PDF417_BYTE6: u16 = 924;
const PDF417_ECI: u16 = 927;

const PDF417_MIXED: &[u8] = b"0123456789&\r\t,:#-.$/+%*=^";
const PDF417_PUNCT: &[u8] = b";<>@[\\]_`~!\r\t,:\n-.$/\"|*()?{}'";

fn pdf417_is_text(b: u8) -> bool {
    b == b'\t' || b == b'\n' || b == b'\r' || (32..=126).contains(&b)
}
fn pdf417_upper(b: u8) -> bool {
    b == b' ' || b.is_ascii_uppercase()
}
fn pdf417_lower(b: u8) -> bool {
    b == b' ' || b.is_ascii_lowercase()
}
fn pdf417_mixed(b: u8) -> Option<u16> {
    if b == b' ' {
        return Some(26);
    }
    PDF417_MIXED.iter().position(|&c| c == b).map(|i| i as u16)
}
fn pdf417_punct(b: u8) -> Option<u16> {
    PDF417_PUNCT.iter().position(|&c| c == b).map(|i| i as u16)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PdfSub {
    Alpha,
    Lower,
    Mixed,
    Punct,
}

/// Text compaction (ISO/IEC 15438 §5.4.1): sub-modes Alpha/Lower/Mixed/Punctuation, two values
/// of 0..29 per codeword. Returns the sub-mode in effect at the end.
fn pdf417_text(bytes: &[u8], mut sub: PdfSub, out: &mut Vec<u16>) -> PdfSub {
    let mut v: Vec<u16> = Vec::with_capacity(bytes.len() * 2);
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        match sub {
            PdfSub::Alpha => {
                if pdf417_upper(b) {
                    v.push(if b == b' ' { 26 } else { (b - b'A') as u16 });
                } else if pdf417_lower(b) {
                    sub = PdfSub::Lower;
                    v.push(27);
                    continue;
                } else if pdf417_mixed(b).is_some() {
                    sub = PdfSub::Mixed;
                    v.push(28);
                    continue;
                } else {
                    v.push(29);
                    v.push(pdf417_punct(b).unwrap());
                }
            }
            PdfSub::Lower => {
                if pdf417_lower(b) {
                    v.push(if b == b' ' { 26 } else { (b - b'a') as u16 });
                } else if pdf417_upper(b) {
                    v.push(27);
                    v.push((b - b'A') as u16);
                } else if pdf417_mixed(b).is_some() {
                    sub = PdfSub::Mixed;
                    v.push(28);
                    continue;
                } else {
                    v.push(29);
                    v.push(pdf417_punct(b).unwrap());
                }
            }
            PdfSub::Mixed => {
                if let Some(c) = pdf417_mixed(b) {
                    v.push(c);
                } else if pdf417_upper(b) {
                    sub = PdfSub::Alpha;
                    v.push(28);
                    continue;
                } else if pdf417_lower(b) {
                    sub = PdfSub::Lower;
                    v.push(27);
                    continue;
                } else if i + 1 < bytes.len() && pdf417_punct(bytes[i + 1]).is_some() {
                    sub = PdfSub::Punct;
                    v.push(25);
                    continue;
                } else {
                    v.push(29);
                    v.push(pdf417_punct(b).unwrap());
                }
            }
            PdfSub::Punct => {
                if let Some(c) = pdf417_punct(b) {
                    v.push(c);
                } else {
                    sub = PdfSub::Alpha;
                    v.push(29);
                    continue;
                }
            }
        }
        i += 1;
    }
    if v.len() % 2 == 1 {
        v.push(29);
    }
    for p in v.chunks_exact(2) {
        out.push(p[0] * 30 + p[1]);
    }
    sub
}

/// Numeric compaction (§5.4.4): groups of up to 44 digits, "1" prefix, base 900.
fn pdf417_numeric(digits: &[u8], out: &mut Vec<u16>) {
    for chunk in digits.chunks(44) {
        let mut num: Vec<u8> = std::iter::once(1u8).chain(chunk.iter().map(|d| d - b'0')).collect();
        let mut group = Vec::new();
        while !(num.len() == 1 && num[0] == 0) && !num.is_empty() {
            let mut rem = 0u32;
            let mut q = Vec::with_capacity(num.len());
            for &d in &num {
                let cur = rem * 10 + d as u32;
                let qd = cur / 900;
                rem = cur % 900;
                if !(q.is_empty() && qd == 0) {
                    q.push(qd as u8);
                }
            }
            group.push(rem as u16);
            num = q;
        }
        group.reverse();
        out.extend(group);
    }
}

/// Byte compaction (§5.4.3) incl. the 924 variant for multiples of six bytes.
fn pdf417_byte_compact(bytes: &[u8], out: &mut Vec<u16>) {
    out.push(if bytes.len() % 6 == 0 { PDF417_BYTE6 } else { PDF417_BYTE });
    let chunks = bytes.chunks_exact(6);
    let rem = chunks.remainder();
    for ch in chunks {
        let mut val = 0u64;
        for &b in ch {
            val = (val << 8) | (b as u64);
        }
        let mut five = [0u16; 5];
        for slot in five.iter_mut().rev() {
            *slot = (val % 900) as u16;
            val /= 900;
        }
        out.extend_from_slice(&five);
    }
    out.extend(rem.iter().map(|&b| b as u16));
}

/// High-level encoding (Annex P style): numeric runs ≥ 13 digits, text runs ≥ 5 characters,
/// everything else in byte compaction. Non-ASCII input is announced as UTF-8 via ECI 26.
fn pdf417_high_level(bytes: &[u8]) -> Vec<u16> {
    let mut out = Vec::with_capacity(bytes.len());
    if !bytes.is_ascii() {
        out.extend_from_slice(&[PDF417_ECI, 26]);
    }
    #[derive(PartialEq)]
    enum M {
        Text,
        Byte,
        Num,
    }
    let mut mode = M::Text; // symbol starts in text compaction
    let mut sub = PdfSub::Alpha;
    let digits_at = |p: usize| bytes[p..].iter().take_while(|b| b.is_ascii_digit()).count();
    let text_at = |p: usize| {
        let mut n = 0;
        let mut q = p;
        while q < bytes.len() && pdf417_is_text(bytes[q]) {
            let d = digits_at(q);
            if d >= 13 {
                break;
            }
            let step = d.max(1);
            n += step;
            q += step;
        }
        n
    };
    let mut p = 0;
    while p < bytes.len() {
        let d = digits_at(p);
        if d >= 13 {
            out.push(PDF417_NUMERIC);
            mode = M::Num;
            pdf417_numeric(&bytes[p..p + d], &mut out);
            p += d;
            continue;
        }
        let t = text_at(p);
        if t >= 5 || (t > 0 && p + t == bytes.len() && mode == M::Text) {
            if mode != M::Text {
                out.push(PDF417_TEXT);
                mode = M::Text;
                sub = PdfSub::Alpha;
            }
            sub = pdf417_text(&bytes[p..p + t], sub, &mut out);
            p += t;
            continue;
        }
        // Binary run until a worthwhile numeric/text run starts
        let mut q = p;
        while q < bytes.len() {
            if digits_at(q) >= 13 || text_at(q) >= 5 {
                break;
            }
            q += 1;
        }
        let q = q.max(p + 1);
        if q - p == 1 && mode == M::Text {
            out.push(PDF417_SHIFT_BYTE);
            out.push(bytes[p] as u16);
        } else {
            pdf417_byte_compact(&bytes[p..q], &mut out);
            mode = M::Byte;
        }
        p = q;
    }
    out
}

fn pdf417_rs_encode(data: &[u16], ecc_level: usize) -> Vec<u16> {
    let k = 1usize << (ecc_level + 1);
    // Build generator polynomial prod_{i=1..=k} (x - 3^i) mod 929
    let mut g = vec![0u32; k + 1];
    g[0] = 1;
    let mut a = 3u32;
    for i in 1..=k {
        for j in (1..=i).rev() {
            g[j] = (g[j - 1] + 929 - (g[j] * a) % 929) % 929;
        }
        g[0] = (929 - (g[0] * a) % 929) % 929;
        a = (a * 3) % 929;
    }
    // g[k] == 1 (leading coeff); g[0] == constant term
    let mut rem = vec![0u32; k];
    for &d in data {
        let t = (d as u32 + rem[k - 1]) % 929;
        for j in (1..k).rev() {
            rem[j] = (rem[j - 1] + 929 - (t * g[j]) % 929) % 929;
        }
        rem[0] = (929 - (t * g[0]) % 929) % 929;
    }
    // Output negated remainders in descending degree order (ISO 15438 §5.7.2)
    rem.into_iter().rev().map(|r| ((929 - r) % 929) as u16).collect()
}

fn encode_pdf417(
    value: &str,
    cols_opt: Option<usize>,
    ecc_opt: Option<usize>,
    row_height: f64,
) -> Result<MatrixGrid, String> {
    let compacted = pdf417_high_level(value.as_bytes());
    let ecc_level = ecc_opt.unwrap_or_else(|| {
        if compacted.len() <= 40 {
            2
        } else if compacted.len() <= 160 {
            3
        } else if compacted.len() <= 320 {
            4
        } else {
            5
        }
    });
    if ecc_level > 8 {
        return Err(format!("PDF417 `ecc` level must be 0..=8, got {ecc_level}"));
    }
    let ecc_count = 1usize << (ecc_level + 1);
    let min_total = 1 + compacted.len() + ecc_count;
    if min_total > 928 {
        return Err(format!("PDF417 payload too large ({min_total} codewords, max 928)"));
    }

    // Choose columns & rows (ISO 15438: cols 1..=30, rows 3..=90, cols*rows <= 928)
    let (cols, rows) = if let Some(c) = cols_opt {
        if !(1..=30).contains(&c) {
            return Err(format!("PDF417 `cols` must be 1..=30, got {c}"));
        }
        let r = min_total.div_ceil(c).max(3);
        if r > 90 || r * c > 928 {
            return Err(format!("PDF417 payload does not fit in {c} columns (needs {r} rows)"));
        }
        (c, r)
    } else {
        // Pick columns targeting clean ~3:1 physical aspect ratio
        let mut best = None;
        for c in 2..=30 {
            let r = min_total.div_ceil(c).max(3);
            if r <= 90 && r * c <= 928 {
                let width_mod = ((c + 4) * 17 + 1) as f64;
                let height_mod = (r as f64) * row_height.clamp(2.0, 6.0);
                let ratio = width_mod / height_mod;
                let score = (ratio - 3.0).abs();
                if best.is_none_or(|(_, _, bs)| score < bs) {
                    best = Some((c, r, score));
                }
            }
        }
        let (c, r, _) = best.ok_or_else(|| "PDF417 payload too large".to_string())?;
        (c, r)
    };

    let data_cap = rows * cols - ecc_count;
    let mut data_cw = Vec::with_capacity(data_cap);
    data_cw.push(data_cap as u16); // Symbol length descriptor
    data_cw.extend_from_slice(&compacted);
    while data_cw.len() < data_cap {
        data_cw.push(900); // Pad codeword
    }
    let ecc_cw = pdf417_rs_encode(&data_cw, ecc_level);
    let mut all_cw = data_cw;
    all_cw.extend_from_slice(&ecc_cw);

    // Each row: Start (17) + Left (17) + cols*17 + Right (17) + Stop (18)
    let width = 17 + 17 + cols * 17 + 17 + 18;
    let mut grid = MatrixGrid::new(width, rows, row_height.clamp(2.0, 6.0));

    let write_bits = |grid: &mut MatrixGrid, row: usize, x0: usize, bits: u32, count: usize| {
        for i in 0..count {
            let dark = ((bits >> (count - 1 - i)) & 1) != 0;
            grid.set(x0 + i, row, dark);
        }
    };

    for r in 0..rows {
        let cluster = r % 3;
        let row_group = (r / 3) as u16;
        let rows_div = ((rows - 1) / 3) as u16;
        let rows_mod = ((rows - 1) % 3) as u16;
        let cols_m1 = (cols - 1) as u16;
        let ec_term = (ecc_level * 3) as u16;

        let (left_ind, right_ind) = match cluster {
            0 => (30 * row_group + rows_div, 30 * row_group + cols_m1),
            1 => (30 * row_group + ec_term + rows_mod, 30 * row_group + rows_div),
            _ => (30 * row_group + cols_m1, 30 * row_group + ec_term + rows_mod),
        };

        let mut x = 0;
        write_bits(&mut grid, r, x, PDF417_START, 17);
        x += 17;
        write_bits(&mut grid, r, x, PDF417_CLUSTERS[cluster][left_ind as usize], 17);
        x += 17;
        for c in 0..cols {
            let cw = all_cw[r * cols + c] as usize;
            write_bits(&mut grid, r, x, PDF417_CLUSTERS[cluster][cw], 17);
            x += 17;
        }
        write_bits(&mut grid, r, x, PDF417_CLUSTERS[cluster][right_ind as usize], 17);
        x += 17;
        write_bits(&mut grid, r, x, PDF417_STOP, 18);
    }

    Ok(grid)
}

// ── Roundtrip Scan & Verification Tests ──────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    /// Parse a rendered matrix SVG back into a `MatrixGrid` (removing quiet zones).
    fn scan_svg_matrix(svg: &str, qz: usize, row_scale: f64) -> MatrixGrid {
        let vb_s = svg.find("viewBox=\"0 0 ").unwrap() + "viewBox=\"0 0 ".len();
        let vb_e = svg[vb_s..].find('"').unwrap() + vb_s;
        let mut parts = svg[vb_s..vb_e].split_whitespace();
        let total_w: f64 = parts.next().unwrap().parse().unwrap();
        let total_h: f64 = parts.next().unwrap().parse().unwrap();
        let width = (total_w.round() as usize) - 2 * qz;
        let height = ((total_h - (2 * qz) as f64) / row_scale).round() as usize;
        let mut grid = MatrixGrid::new(width, height, row_scale);

        let d_s = svg.find("d=\"").unwrap() + 3;
        let d_e = svg[d_s..].find('"').unwrap() + d_s;
        let d = &svg[d_s..d_e];
        for seg in d.split('M').skip(1) {
            let (xy, tail) = seg.split_once('h').unwrap();
            let (xs, ys) = xy.split_once(',').unwrap();
            let w_str = tail.split('v').next().unwrap();
            let x0: usize = xs.parse().unwrap();
            let y0: f64 = ys.parse().unwrap();
            let w: usize = w_str.parse().unwrap();
            let gy = ((y0 - qz as f64) / row_scale).round() as usize;
            for dx in 0..w {
                grid.set(x0 - qz + dx, gy, true);
            }
        }
        grid
    }

    fn verify_gf2m_syndromes(gf: &Gf2m, codewords: &[u16], ec_count: usize) {
        for i in 1..=ec_count {
            let root = gf.exp[i];
            let mut val = 0u16;
            for &c in codewords {
                val = gf.mul(val, root) ^ c;
            }
            assert_eq!(val, 0, "RS syndrome s_{i} must be 0");
        }
    }

    fn decode_datamatrix_grid(grid: &MatrixGrid) -> (String, bool) {
        let spec = *DM_SIZES.iter().find(|s| s.cols == grid.width && s.rows == grid.height).expect("valid DM size");
        let (step_y, step_x) = (spec.region_h + 2, spec.region_w + 2);
        let regions_v = spec.rows / step_y;
        let regions_h = spec.cols / step_x;
        let nrow = spec.region_h * regions_v;
        let ncol = spec.region_w * regions_h;

        // Verify L-shaped finder borders on every region and strip them
        let mut mapping = vec![false; nrow * ncol];
        for ry in 0..regions_v {
            for rx in 0..regions_h {
                let ox = rx * step_x;
                let oy = ry * step_y;
                for x in 0..step_x {
                    assert_eq!(grid.get(ox + x, oy), x % 2 == 0, "top timing border");
                    assert!(grid.get(ox + x, oy + step_y - 1), "bottom solid border");
                }
                for y in 0..step_y {
                    assert!(grid.get(ox, oy + y), "left solid border");
                    assert_eq!(grid.get(ox + step_x - 1, oy + y), y % 2 == 1, "right timing border");
                }
                for y in 0..spec.region_h {
                    for x in 0..spec.region_w {
                        mapping[(ry * spec.region_h + y) * ncol + (rx * spec.region_w + x)] = grid.get(ox + 1 + x, oy + 1 + y);
                    }
                }
            }
        }

        // Reverse Utah placement to read back codewords
        let mut visited = vec![false; nrow * ncol];
        let mut cw = Vec::with_capacity(spec.data_cw + spec.ec_cw);
        let read_bit = |r: isize, c: isize, visited: &mut [bool]| -> u8 {
            let nr = nrow as isize;
            let nc = ncol as isize;
            let mut rr = r;
            let mut cc = c;
            if rr < 0 { rr += nr; cc += 4 - ((nr + 4) % 8); }
            if cc < 0 { cc += nc; rr += 4 - ((nc + 4) % 8); }
            let idx = (rr as usize) * ncol + (cc as usize);
            visited[idx] = true;
            u8::from(mapping[idx])
        };
        let nr = nrow as isize;
        let nc = ncol as isize;
        let mut row: isize = 4;
        let mut col: isize = 0;
        loop {
            if row == nr && col == 0 {
                let coords = [(nr-1,0),(nr-1,1),(nr-1,2),(0,nc-2),(0,nc-1),(1,nc-1),(2,nc-1),(3,nc-1)];
                let mut b = 0u8;
                for (r, c) in coords { b = (b << 1) | read_bit(r, c, &mut visited); }
                cw.push(b);
            } else if row == nr - 2 && col == 0 && nc % 4 != 0 {
                let coords = [(nr-3,0),(nr-2,0),(nr-1,0),(0,nc-4),(0,nc-3),(0,nc-2),(0,nc-1),(1,nc-1)];
                let mut b = 0u8;
                for (r, c) in coords { b = (b << 1) | read_bit(r, c, &mut visited); }
                cw.push(b);
            } else if row == nr - 2 && col == 0 && nc % 8 == 4 {
                let coords = [(nr-3,0),(nr-2,0),(nr-1,0),(0,nc-2),(0,nc-1),(1,nc-1),(2,nc-1),(3,nc-1)];
                let mut b = 0u8;
                for (r, c) in coords { b = (b << 1) | read_bit(r, c, &mut visited); }
                cw.push(b);
            } else if row == nr + 4 && col == 2 && nc % 8 == 0 {
                let coords = [(nr-1,0),(nr-1,nc-1),(0,nc-3),(0,nc-2),(0,nc-1),(1,nc-3),(1,nc-2),(1,nc-1)];
                let mut b = 0u8;
                for (r, c) in coords { b = (b << 1) | read_bit(r, c, &mut visited); }
                cw.push(b);
            }
            loop {
                if row < nr && col >= 0 && !visited[(row as usize) * ncol + (col as usize)] {
                    let coords = [(row-2,col-2),(row-2,col-1),(row-1,col-2),(row-1,col-1),(row-1,col),(row,col-2),(row,col-1),(row,col)];
                    let mut b = 0u8;
                    for (r, c) in coords { b = (b << 1) | read_bit(r, c, &mut visited); }
                    cw.push(b);
                }
                row -= 2; col += 2;
                if !(row >= 0 && col < nc) { break; }
            }
            row += 1; col += 3;
            loop {
                if row >= 0 && col < nc && !visited[(row as usize) * ncol + (col as usize)] {
                    let coords = [(row-2,col-2),(row-2,col-1),(row-1,col-2),(row-1,col-1),(row-1,col),(row,col-2),(row,col-1),(row,col)];
                    let mut b = 0u8;
                    for (r, c) in coords { b = (b << 1) | read_bit(r, c, &mut visited); }
                    cw.push(b);
                }
                row += 2; col -= 2;
                if !(row < nr && col >= 0) { break; }
            }
            row += 3; col += 1;
            if !(row < nr || col < nc) { break; }
        }

        // Verify Reed-Solomon syndromes on every interleaved block
        let gf = Gf2m::new(8, 0x12D);
        let ec_per_block = spec.ec_cw / spec.blocks;
        for b in 0..spec.blocks {
            let mut blk: Vec<u16> = cw[..spec.data_cw].iter().skip(b).step_by(spec.blocks).map(|&c| c as u16).collect();
            let out_b = if spec.rows == 144 { (b + 2) % 10 } else { b };
            for j in 0..ec_per_block {
                blk.push(cw[spec.data_cw + j * spec.blocks + out_b] as u16);
            }
            verify_gf2m_syndromes(&gf, &blk, ec_per_block);
        }

        // Decode ASCII / C40 / Text / Base256 / ECI codewords (ISO/IEC 16022 §5.2)
        let data = &cw[..spec.data_cw];
        let mut out = Vec::new();
        let mut is_gs1 = false;
        let mut upper = false;
        let mut i = 0;
        let push = |out: &mut Vec<u8>, upper: &mut bool, b: u8| {
            out.push(if *upper { b + 128 } else { b });
            *upper = false;
        };
        while i < data.len() {
            let c = data[i];
            i += 1;
            match c {
                DM_PAD => break,
                DM_FNC1 => {
                    if out.is_empty() && !is_gs1 { is_gs1 = true } else { out.push(0x1d) }
                }
                DM_UPPER_SHIFT => upper = true,
                DM_ECI => i += 1,
                DM_LATCH_C40 | DM_LATCH_TEXT => {
                    let text = c == DM_LATCH_TEXT;
                    let mut shift = 0u8;
                    while i + 1 < data.len() && data[i] != DM_UNLATCH {
                        let v = (data[i] as u32) * 256 + data[i + 1] as u32 - 1;
                        i += 2;
                        for val in [(v / 1600) as u8, ((v / 40) % 40) as u8, (v % 40) as u8] {
                            match (shift, val) {
                                (0, 0..=2) => shift = val + 1,
                                (0, 3) => push(&mut out, &mut upper, b' '),
                                (0, 4..=13) => push(&mut out, &mut upper, b'0' + val - 4),
                                (0, _) => push(&mut out, &mut upper, if text { b'a' } else { b'A' } + val - 14),
                                (1, _) => { push(&mut out, &mut upper, val); shift = 0 }
                                (2, 27) => { out.push(0x1d); shift = 0 }
                                (2, 30) => { upper = true; shift = 0 }
                                (2, 0..=14) => { push(&mut out, &mut upper, b'!' + val); shift = 0 }
                                (2, 15..=21) => { push(&mut out, &mut upper, b':' + val - 15); shift = 0 }
                                (2, _) => { push(&mut out, &mut upper, b'[' + val - 22); shift = 0 }
                                (_, 0) => { push(&mut out, &mut upper, b'`'); shift = 0 }
                                (_, 1..=26) => { push(&mut out, &mut upper, if text { b'A' } else { b'a' } + val - 1); shift = 0 }
                                (_, _) => { push(&mut out, &mut upper, b'{' + val - 27); shift = 0 }
                            }
                        }
                    }
                    i += 1; // unlatch (or end of symbol)
                }
                DM_LATCH_B256 => {
                    let unr = |pos: usize, v: u8| -> u8 { ((v as i32 - (((149 * (pos + 1)) % 255) + 1) as i32).rem_euclid(256)) as u8 };
                    let l1 = unr(i, data[i]) as usize;
                    i += 1;
                    let len = if l1 <= 249 { l1 } else { let l2 = unr(i, data[i]) as usize; i += 1; (l1 - 249) * 250 + l2 };
                    for _ in 0..len {
                        out.push(unr(i, data[i]));
                        i += 1;
                    }
                }
                130..=229 => {
                    let v = c - 130;
                    out.push(b'0' + (v / 10));
                    out.push(b'0' + (v % 10));
                }
                1..=128 => push(&mut out, &mut upper, c - 1),
                other => panic!("unexpected DM codeword {other}"),
            }
        }
        (String::from_utf8(out).unwrap(), is_gs1)
    }

    fn decode_aztec_grid(grid: &MatrixGrid) -> String {
        let ms = grid.width;
        let center = ms / 2;
        // Compact symbols have the 3-module orientation mark at radius 5, full symbols a light ring.
        let compact = grid.get(center - 5, center - 5);
        let gf16 = Gf2m::new(4, 0x13);
        // Mode message read in the reader's order (ISO/IEC 24778 §7.2, clockwise from top-left)
        let (layers, data_cw_len) = if compact {
            let mut mb = vec![false; 28];
            for i in 0..7 {
                let off = center - 3 + i;
                mb[i] = grid.get(off, center - 5);
                mb[i + 7] = grid.get(center + 5, off);
                mb[20 - i] = grid.get(off, center + 5);
                mb[27 - i] = grid.get(center - 5, off);
            }
            let nibs = bits_to_nibbles(&mb);
            verify_gf2m_syndromes(&gf16, &nibs, 5);
            (((nibs[0] >> 2) & 0x3) as usize + 1, (((nibs[0] & 0x3) << 4) | nibs[1]) as usize + 1)
        } else {
            let mut mb = vec![false; 40];
            for i in 0..10 {
                let off = center - 5 + i + i / 5;
                mb[i] = grid.get(off, center - 7);
                mb[i + 10] = grid.get(center + 7, off);
                mb[29 - i] = grid.get(off, center + 7);
                mb[39 - i] = grid.get(center - 7, off);
            }
            let nibs = bits_to_nibbles(&mb);
            verify_gf2m_syndromes(&gf16, &nibs, 6);
            let head = ((nibs[0] as u32) << 12) | ((nibs[1] as u32) << 8) | ((nibs[2] as u32) << 4) | (nibs[3] as u32);
            (((head >> 11) & 0x1f) as usize + 1, (head & 0x7ff) as usize + 1)
        };

        let base_size = if compact { 11 + 4 * layers } else { 14 + 4 * layers };
        let align_map = if compact {
            (0..base_size).collect::<Vec<_>>()
        } else {
            let orig_center = base_size / 2;
            let mut map = vec![0usize; base_size];
            for i in 0..orig_center {
                let new_off = i + i / 15;
                map[orig_center - i - 1] = center - new_off - 1;
                map[orig_center + i] = center + new_off + 1;
            }
            map
        };

        // Read the layers (zxing Decoder::extractBits order)
        let total_bits = aztec_total_bits(layers, compact);
        let mut msg_bits = vec![false; total_bits];
        let mut row_off = 0usize;
        for i in 0..layers {
            let row_size = (layers - i) * 4 + if compact { 9 } else { 12 };
            let low = i * 2;
            let high = base_size - 1 - low;
            for j in 0..row_size {
                let col_off = j * 2;
                for k in 0..2 {
                    msg_bits[row_off + col_off + k] = grid.get(align_map[low + k], align_map[low + j]);
                    msg_bits[row_off + row_size * 2 + col_off + k] = grid.get(align_map[low + j], align_map[high - k]);
                    msg_bits[row_off + row_size * 4 + col_off + k] = grid.get(align_map[high - k], align_map[high - j]);
                    msg_bits[row_off + row_size * 6 + col_off + k] = grid.get(align_map[high - j], align_map[low + k]);
                }
            }
            row_off += row_size * 8;
        }

        let ws = aztec_word_size(layers);
        let total_cw = total_bits / ws;
        let pad_bits = total_bits % ws;
        let cw: Vec<u16> = (0..total_cw)
            .map(|c| (0..ws).fold(0u16, |v, b| (v << 1) | u16::from(msg_bits[pad_bits + c * ws + b])))
            .collect();
        let gf = Gf2m::new(ws as u32, aztec_poly(ws));
        verify_gf2m_syndromes(&gf, &cw, total_cw - data_cw_len);

        // Unstuff
        let mask = (1u16 << ws) - 1;
        let mut bits = Vec::new();
        for &w in &cw[..data_cw_len] {
            let keep = if w == 1 || w == mask - 1 { ws - 1 } else { ws };
            for s in ((ws - keep)..ws).rev() {
                bits.push(((w >> s) & 1) != 0);
            }
        }

        // Text decoding over all five modes + binary shift + FLG(n)
        const UPPER: &[u8] = b"\0 ABCDEFGHIJKLMNOPQRSTUVWXYZ";
        const LOWER: &[u8] = b"\0 abcdefghijklmnopqrstuvwxyz";
        const MIXED: &[u8] = b"\0 \x01\x02\x03\x04\x05\x06\x07\x08\x09\x0a\x0b\x0c\x0d\x1b\x1c\x1d\x1e\x1f@\\^_`|~\x7f";
        const PUNCT: [&[u8]; 31] = [
            b"", b"\r", b"\r\n", b". ", b", ", b": ", b"!", b"\"", b"#", b"$", b"%", b"&", b"'", b"(", b")", b"*",
            b"+", b",", b"-", b".", b"/", b":", b";", b"<", b"=", b">", b"?", b"[", b"]", b"{", b"}",
        ];
        let mut pos = 0usize;
        let read = |pos: &mut usize, n: usize| -> Option<u32> {
            if *pos + n > bits.len() { return None; }
            let v = (0..n).fold(0u32, |v, k| (v << 1) | u32::from(bits[*pos + k]));
            *pos += n;
            Some(v)
        };
        let mut out = Vec::new();
        let mut mode = AzMode::Upper;
        let mut shift: Option<AzMode> = None;
        'outer: loop {
            let cur = shift.unwrap_or(mode);
            let Some(code) = read(&mut pos, az_mode_bits(cur)) else { break };
            shift = None;
            match (cur, code) {
                (AzMode::Punct, 0) => {
                    // FLG(n): n = 0 → FNC1, 1..6 → ECI digits
                    let Some(n) = read(&mut pos, 3) else { break };
                    for _ in 0..n { read(&mut pos, 4); }
                }
                (AzMode::Punct, 31) => mode = AzMode::Upper,
                (AzMode::Punct, c) => out.extend_from_slice(PUNCT[c as usize]),
                (AzMode::Digit, 0) => shift = Some(AzMode::Punct),
                (AzMode::Digit, 14) => mode = AzMode::Upper,
                (AzMode::Digit, 15) => shift = Some(AzMode::Upper),
                (AzMode::Digit, 1) => out.push(b' '),
                (AzMode::Digit, 12) => out.push(b','),
                (AzMode::Digit, 13) => out.push(b'.'),
                (AzMode::Digit, c) => out.push(b'0' + c as u8 - 2),
                (_, 0) => shift = Some(AzMode::Punct),
                (_, 31) => {
                    // Trailing 1-padding can look like a Binary Shift: stop when bits run out
                    let Some(mut len) = read(&mut pos, 5).map(|v| v as usize) else { break };
                    if len == 0 {
                        let Some(e) = read(&mut pos, 11) else { break };
                        len = e as usize + 31;
                    }
                    let mut bytes = Vec::with_capacity(len);
                    for _ in 0..len {
                        let Some(b) = read(&mut pos, 8) else { break 'outer };
                        bytes.push(b as u8);
                    }
                    out.extend(bytes);
                }
                (AzMode::Upper, 28) | (AzMode::Mixed, 28) => mode = AzMode::Lower,
                (AzMode::Upper, 29) | (AzMode::Lower, 29) => mode = AzMode::Mixed,
                (AzMode::Upper, 30) | (AzMode::Lower, 30) => mode = AzMode::Digit,
                (AzMode::Lower, 28) => shift = Some(AzMode::Upper),
                (AzMode::Mixed, 29) => mode = AzMode::Upper,
                (AzMode::Mixed, 30) => mode = AzMode::Punct,
                (AzMode::Upper, c) => out.push(UPPER[c as usize]),
                (AzMode::Lower, c) => out.push(LOWER[c as usize]),
                (AzMode::Mixed, c) => out.push(MIXED[c as usize]),
            }
        }
        String::from_utf8(out).unwrap()
    }

    fn decode_pdf417_grid(grid: &MatrixGrid) -> String {
        let rows = grid.height;
        let cols = (grid.width - 17 - 17 - 17 - 18) / 17;
        let read_bits = |row: usize, x0: usize, count: usize| -> u32 {
            let mut v = 0u32;
            for i in 0..count {
                v = (v << 1) | u32::from(grid.get(x0 + i, row));
            }
            v
        };

        let mut all_cw = Vec::with_capacity(rows * cols);
        let mut ecc_level = 0usize;
        for r in 0..rows {
            let cluster = r % 3;
            assert_eq!(read_bits(r, 0, 17), PDF417_START);
            assert_eq!(read_bits(r, grid.width - 18, 18), PDF417_STOP);
            let left_pat = read_bits(r, 17, 17);
            let left_cw = PDF417_CLUSTERS[cluster].iter().position(|&p| p == left_pat).unwrap();
            if cluster == 1 {
                ecc_level = (left_cw % 30) / 3;
            }
            for c in 0..cols {
                let pat = read_bits(r, 34 + c * 17, 17);
                let cw = PDF417_CLUSTERS[cluster].iter().position(|&p| p == pat).expect("valid PDF417 pattern") as u16;
                all_cw.push(cw);
            }
        }

        // Verify GF(929) Reed-Solomon syndromes for all roots 3^1..3^k
        let k = 1usize << (ecc_level + 1);
        let mut a = 3u32;
        for i in 1..=k {
            let mut eval = 0u32;
            for &c in &all_cw {
                eval = (eval * a + c as u32) % 929;
            }
            assert_eq!(eval, 0, "PDF417 GF(929) syndrome s_{i} must be 0");
            a = (a * 3) % 929;
        }

        // Decode text / byte / numeric compaction (ISO/IEC 15438 §5.4)
        let len = all_cw[0] as usize;
        let cws = &all_cw[1..len];
        let mut out: Vec<u8> = Vec::new();
        let mut i = 0;
        let mut mode = PDF417_TEXT;
        let mut sub = PdfSub::Alpha;
        while i < cws.len() {
            let c = cws[i];
            match c {
                PDF417_TEXT => { mode = PDF417_TEXT; sub = PdfSub::Alpha; i += 1; continue; }
                PDF417_BYTE | PDF417_BYTE6 | PDF417_NUMERIC => { mode = c; i += 1; continue; }
                PDF417_ECI => { i += 2; continue; }
                PDF417_SHIFT_BYTE => { out.push(cws[i + 1] as u8); i += 2; continue; }
                900.. => { i += 1; continue; } // pad (900 never reaches here) / unknown
                _ => {}
            }
            match mode {
                PDF417_TEXT => {
                    let mut shift: Option<PdfSub> = None;
                    // collect values until next mode codeword
                    let mut vals = Vec::new();
                    while i < cws.len() && cws[i] < 900 {
                        vals.push(cws[i] / 30);
                        vals.push(cws[i] % 30);
                        i += 1;
                    }
                    for v in vals {
                        let cur = shift.take().unwrap_or(sub);
                        match (cur, v) {
                            (PdfSub::Alpha, 0..=25) => out.push(b'A' + v as u8),
                            (PdfSub::Lower, 0..=25) => out.push(b'a' + v as u8),
                            (PdfSub::Alpha | PdfSub::Lower | PdfSub::Mixed, 26) => out.push(b' '),
                            (PdfSub::Alpha, 27) => sub = PdfSub::Lower,
                            (PdfSub::Lower, 27) => shift = Some(PdfSub::Alpha),
                            (PdfSub::Alpha | PdfSub::Lower, 28) => sub = PdfSub::Mixed,
                            (PdfSub::Mixed, 27) => sub = PdfSub::Lower,
                            (PdfSub::Mixed, 28) => sub = PdfSub::Alpha,
                            (PdfSub::Mixed, 25) => sub = PdfSub::Punct,
                            (PdfSub::Alpha | PdfSub::Lower | PdfSub::Mixed, 29) => shift = Some(PdfSub::Punct),
                            (PdfSub::Mixed, _) => out.push(PDF417_MIXED[v as usize]),
                            (PdfSub::Punct, 29) => { if cur == sub { sub = PdfSub::Alpha } }
                            (PdfSub::Punct, _) => out.push(PDF417_PUNCT[v as usize]),
                            _ => unreachable!(),
                        }
                    }
                }
                PDF417_NUMERIC => {
                    // base 900 → decimal (little-endian digit vector)
                    let mut dec: Vec<u32> = vec![0];
                    let mut n = 0;
                    while i < cws.len() && cws[i] < 900 && n < 15 {
                        let mut carry = cws[i] as u32;
                        for d in dec.iter_mut() {
                            let v = *d * 900 + carry;
                            *d = v % 10;
                            carry = v / 10;
                        }
                        while carry > 0 { dec.push(carry % 10); carry /= 10; }
                        i += 1;
                        n += 1;
                    }
                    let digits: Vec<u8> = dec.iter().rev().map(|&d| b'0' + d as u8).collect();
                    out.extend_from_slice(&digits[1..]);
                }
                _ => {
                    let mut run = Vec::new();
                    while i < cws.len() && cws[i] < 900 {
                        run.push(cws[i]);
                        i += 1;
                    }
                    let full = if mode == PDF417_BYTE6 { run.len() / 5 } else if run.len() > 5 { (run.len() - 1) / 5 } else { 0 };
                    let mut k = 0;
                    for _ in 0..full {
                        let mut val = 0u64;
                        for j in 0..5 { val = val * 900 + run[k + j] as u64; }
                        for shift in (0..6).rev() { out.push(((val >> (shift * 8)) & 0xff) as u8); }
                        k += 5;
                    }
                    out.extend(run[k..].iter().map(|&b| b as u8));
                }
            }
        }
        String::from_utf8(out).unwrap()
    }

    #[test]
    fn matrix_svg_scan_roundtrip_datamatrix_gs1_aztec_pdf417() {
        // 1. DataMatrix ECC 200 (short, UTF-8, multi-region 32x32+)
        for sample in [
            "Papyros-2026",
            "DE-10115-München-€",
            &"POST-SENDUNG-0123456789-".repeat(6),
            "POST SENDUNG ABCDEFGHIJKLMNOPQRSTUVWXYZ 0123456789",
            "lower case text only here",
            "\u{1}\u{2}binary\u{ff}",
        ] {
            for shape in [DmShape::Square, DmShape::Rect, DmShape::Dmre, DmShape::Auto] {
                let opts = MatrixOptions { format: MatrixFormat::DataMatrix, shape, ..Default::default() };
                let Ok(svg) = render_svg(sample, &opts) else {
                    assert_ne!(shape, DmShape::Square, "square must always fit");
                    continue;
                };
                let scanned = scan_svg_matrix(&svg, opts.quiet_zone, 1.0);
                let (decoded, is_gs1) = decode_datamatrix_grid(&scanned);
                assert!(!is_gs1);
                assert_eq!(decoded, sample, "shape {shape:?}");
            }
        }
        // C40 must be chosen for upper-case text, Text for lower case, Base256 for binary
        let enc_len = |v: &str| encode(v, &MatrixOptions::default()).unwrap().width;
        // 24 letters: ASCII would need 24 codewords (22×22), C40/Text 2 per 3 letters (18×18)
        assert_eq!(enc_len("ABCDEFGHIJKLMNOPQRSTUVWX"), 18);
        assert_eq!(enc_len("abcdefghijklmnopqrstuvwx"), 18);

        // 2. GS1-DataMatrix (with FNC1 + GS separator)
        let gs1_in = "01040123456789011726123110ABC123\x1d21SER9988";
        let gs1_opts = MatrixOptions { format: MatrixFormat::Gs1DataMatrix, ..Default::default() };
        for input in [gs1_in, "(01)04012345678901(17)261231(10)ABC123(21)SER9988"] {
            let gs1_svg = render_svg(input, &gs1_opts).unwrap();
            let (gs1_dec, is_gs1) = decode_datamatrix_grid(&scan_svg_matrix(&gs1_svg, gs1_opts.quiet_zone, 1.0));
            assert!(is_gs1);
            assert_eq!(gs1_dec, gs1_in);
        }
        assert!(render_svg("(01)04012345678902", &gs1_opts).unwrap_err().contains("check digit"));

        // 3. Aztec Code (Compact & Full with UTF-8 + long ticket payload)
        for sample in [
            "DB TICKET 2026 BERLIN MUENCHEN",
            "ÖBB Railjet — Sitzplatz 42A (Grüße!)",
            &"AZTEC-FULL-TICKET-DATA-2026-".repeat(12),
            "Ticket 12345, Wagen 7: Platz 42a (2. Klasse)!\r\nmixed@case_~|",
            &"abcdefghijklmnopqrstuvwxyz0123456789".repeat(30),
        ] {
            let opts = MatrixOptions { format: MatrixFormat::Aztec, ..Default::default() };
            let svg = render_svg(sample, &opts).unwrap();
            let decoded = decode_aztec_grid(&scan_svg_matrix(&svg, opts.quiet_zone, 1.0));
            assert_eq!(decoded, sample);
        }

        // 4. PDF417 (exact multiple of 6 bytes & non-multiple & UTF-8)
        for sample in [
            "123456",
            "DHL-VERSAND-2026-99887766",
            "Empfänger: Müller GmbH, Hauptstraße 12, 10115 Berlin",
            "Order 00123456789012345678901234567890123456789012345678901 end; {x}|~",
            "abcde\u{1}f",
        ] {
            let opts = MatrixOptions { format: MatrixFormat::Pdf417, ..Default::default() };
            let svg = render_svg(sample, &opts).unwrap();
            let decoded = decode_pdf417_grid(&scan_svg_matrix(&svg, opts.quiet_zone, opts.row_height));
            assert_eq!(decoded, sample);
        }
    }
}
