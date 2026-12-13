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
    Pdf417,
}

impl MatrixFormat {
    pub fn parse(s: &str) -> Result<Self, String> {
        match s.trim().to_ascii_lowercase().replace(['-', '_', ' '], "").as_str() {
            "datamatrix" | "dm" | "ecc200" => Ok(Self::DataMatrix),
            "gs1datamatrix" | "gs1dm" | "gs1" => Ok(Self::Gs1DataMatrix),
            "aztec" | "azteccode" => Ok(Self::Aztec),
            "pdf417" => Ok(Self::Pdf417),
            other => Err(format!(
                "unsupported matrix code format `{other}` (expected datamatrix, gs1-datamatrix, aztec, pdf417)"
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
        MatrixFormat::DataMatrix => encode_datamatrix(value, opts.gs1),
        MatrixFormat::Gs1DataMatrix => encode_datamatrix(value, true),
        MatrixFormat::Aztec => encode_aztec(value, opts.ecc.unwrap_or(23)),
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

// ── 1. DataMatrix ECC 200 (ISO/IEC 16022) ────────────────────────

#[derive(Clone, Copy)]
struct DmSize {
    symbol: usize,
    regions: usize, // regions per side (1, 2, 4, 6)
    data_cw: usize,
    ec_cw: usize,
    blocks: usize,
}

// All 24 square ISO/IEC 16022 ECC 200 symbol sizes (Table 7)
const DM_SIZES: &[DmSize] = &[
    DmSize { symbol: 10,  regions: 1, data_cw: 3,    ec_cw: 5,   blocks: 1  },
    DmSize { symbol: 12,  regions: 1, data_cw: 5,    ec_cw: 7,   blocks: 1  },
    DmSize { symbol: 14,  regions: 1, data_cw: 8,    ec_cw: 10,  blocks: 1  },
    DmSize { symbol: 16,  regions: 1, data_cw: 12,   ec_cw: 12,  blocks: 1  },
    DmSize { symbol: 18,  regions: 1, data_cw: 18,   ec_cw: 14,  blocks: 1  },
    DmSize { symbol: 20,  regions: 1, data_cw: 22,   ec_cw: 18,  blocks: 1  },
    DmSize { symbol: 22,  regions: 1, data_cw: 30,   ec_cw: 20,  blocks: 1  },
    DmSize { symbol: 24,  regions: 1, data_cw: 36,   ec_cw: 24,  blocks: 1  },
    DmSize { symbol: 26,  regions: 1, data_cw: 44,   ec_cw: 28,  blocks: 1  },
    DmSize { symbol: 32,  regions: 2, data_cw: 62,   ec_cw: 36,  blocks: 1  },
    DmSize { symbol: 36,  regions: 2, data_cw: 86,   ec_cw: 42,  blocks: 1  },
    DmSize { symbol: 40,  regions: 2, data_cw: 114,  ec_cw: 48,  blocks: 1  },
    DmSize { symbol: 44,  regions: 2, data_cw: 144,  ec_cw: 56,  blocks: 1  },
    DmSize { symbol: 48,  regions: 2, data_cw: 174,  ec_cw: 68,  blocks: 1  },
    DmSize { symbol: 52,  regions: 2, data_cw: 204,  ec_cw: 84,  blocks: 2  },
    DmSize { symbol: 64,  regions: 4, data_cw: 280,  ec_cw: 112, blocks: 2  },
    DmSize { symbol: 72,  regions: 4, data_cw: 368,  ec_cw: 144, blocks: 4  },
    DmSize { symbol: 80,  regions: 4, data_cw: 456,  ec_cw: 192, blocks: 4  },
    DmSize { symbol: 88,  regions: 4, data_cw: 576,  ec_cw: 224, blocks: 4  },
    DmSize { symbol: 96,  regions: 4, data_cw: 696,  ec_cw: 272, blocks: 4  },
    DmSize { symbol: 104, regions: 4, data_cw: 816,  ec_cw: 336, blocks: 6  },
    DmSize { symbol: 120, regions: 6, data_cw: 1050, ec_cw: 408, blocks: 6  },
    DmSize { symbol: 132, regions: 6, data_cw: 1304, ec_cw: 496, blocks: 8  },
    DmSize { symbol: 144, regions: 6, data_cw: 1558, ec_cw: 620, blocks: 10 },
];

fn encode_datamatrix(value: &str, gs1: bool) -> Result<MatrixGrid, String> {
    // 1. ASCII encodation (with FNC1 = 232 for GS1, double-digit packing, Upper Shift 235 for >= 128)
    let bytes = value.as_bytes();
    let mut cw: Vec<u8> = Vec::with_capacity(bytes.len() + 2);
    if gs1 {
        cw.push(232); // FNC1
    }
    let mut i = 0;
    while i < bytes.len() {
        if gs1 && bytes[i] == 0x1d {
            cw.push(232);
            i += 1;
        } else if gs1 && i + 1 < bytes.len() && bytes[i] == b'^' && bytes[i + 1] == b'1' {
            cw.push(232);
            i += 2;
        } else if i + 1 < bytes.len() && bytes[i].is_ascii_digit() && bytes[i + 1].is_ascii_digit() {
            let v = (bytes[i] - b'0') * 10 + (bytes[i + 1] - b'0');
            cw.push(v + 130);
            i += 2;
        } else if bytes[i] >= 128 {
            cw.push(235); // Upper Shift
            cw.push((bytes[i] - 128) + 1);
            i += 1;
        } else {
            cw.push(bytes[i] + 1);
            i += 1;
        }
    }

    // 2. Select smallest square ECC 200 symbol size
    let spec = DM_SIZES
        .iter()
        .copied()
        .find(|s| s.data_cw >= cw.len())
        .ok_or_else(|| format!("DataMatrix payload too long ({} codewords, max 1558)", cw.len()))?;

    // 3. Pad to spec.data_cw (ISO 16022 §5.2.3)
    if cw.len() < spec.data_cw {
        cw.push(129);
        while cw.len() < spec.data_cw {
            let pos = cw.len() + 1; // 1-based codeword index
            let r = ((149 * pos) % 253) + 1;
            let v = 129 + r;
            cw.push(if v <= 254 { v as u8 } else { (v - 254) as u8 });
        }
    }

    // 4. Interleaved GF(256) poly 0x12D Reed-Solomon error correction
    let gf = Gf2m::new(8, 0x12D);
    let ec_per_block = spec.ec_cw / spec.blocks;
    let mut all_cw = vec![0u8; spec.data_cw + spec.ec_cw];
    all_cw[..spec.data_cw].copy_from_slice(&cw);

    let special_144 = spec.symbol == 144;
    for b in 0..spec.blocks {
        let mut block_data: Vec<u16> = Vec::new();
        let mut idx = b;
        while idx < spec.data_cw {
            block_data.push(cw[idx] as u16);
            idx += spec.blocks;
        }
        let ec = gf.rs_encode(&block_data, ec_per_block);
        let out_b = if special_144 { (b + 2) % 10 } else { b };
        for (j, &e) in ec.iter().enumerate() {
            let pos = spec.data_cw + j * spec.blocks + out_b;
            all_cw[pos] = e as u8;
        }
    }

    // 5. Utah placement on mapping matrix (data regions without finder borders)
    let region_data = (spec.symbol / spec.regions) - 2;
    let nrow = region_data * spec.regions;
    let ncol = nrow;
    let mapping = dm_place_codewords(&all_cw, nrow, ncol);

    // 6. Compose final symbol with L-shaped finder borders around each data region
    let mut grid = MatrixGrid::new(spec.symbol, spec.symbol, 1.0);
    let reg_step = region_data + 2;
    for ry in 0..spec.regions {
        for rx in 0..spec.regions {
            let ox = rx * reg_step;
            let oy = ry * reg_step;
            // Top alternating border (start dark on even x)
            for x in 0..reg_step {
                grid.set(ox + x, oy, x % 2 == 0);
            }
            // Bottom solid dark border
            for x in 0..reg_step {
                grid.set(ox + x, oy + reg_step - 1, true);
            }
            // Left solid dark border
            for y in 0..reg_step {
                grid.set(ox, oy + y, true);
            }
            // Right alternating border (bottom-right corner is dark, so alternating upward)
            for y in 0..reg_step {
                grid.set(ox + reg_step - 1, oy + y, y % 2 == 1);
            }
            // Copy interior data modules
            for y in 0..region_data {
                for x in 0..region_data {
                    let v = mapping[(ry * region_data + y) * ncol + (rx * region_data + x)];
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
        1..=2 => 6,
        3..=8 => 8,
        9..=22 => 10,
        _ => 12,
    }
}

fn aztec_poly(word_size: usize) -> u32 {
    match word_size {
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

/// Encode bytes into an Aztec bitstream (ISO/IEC 24778 §7.3.1: Upper + Byte-Shift for arbitrary UTF-8).
fn aztec_encode_bits(bytes: &[u8]) -> Vec<bool> {
    let mut bits = Vec::with_capacity(bytes.len() * 8 + 32);
    let mut i = 0;
    while i < bytes.len() {
        // Use Upper mode (5 bits) for runs of uppercase ASCII + space
        let upper_run = bytes[i..]
            .iter()
            .take_while(|&&b| b == b' ' || b.is_ascii_uppercase())
            .count();
        if upper_run >= 4 || (upper_run > 0 && i + upper_run == bytes.len()) {
            for &b in &bytes[i..i + upper_run] {
                let code = if b == b' ' { 1 } else { (b - b'A' + 2) as u32 };
                push_u32_bits(&mut bits, code, 5);
            }
            i += upper_run;
            continue;
        }

        // Otherwise emit Byte Shift (BS = 31 in Upper mode) for up to 2078 bytes
        let mut end = i;
        while end < bytes.len() && (end - i) < 2078 {
            let rem_upper = bytes[end..]
                .iter()
                .take_while(|&&b| b == b' ' || b.is_ascii_uppercase())
                .count();
            if rem_upper >= 6 && end > i {
                break;
            }
            end += 1;
        }
        let chunk = &bytes[i..end];
        push_u32_bits(&mut bits, 31, 5); // B/S
        if chunk.len() <= 31 {
            push_u32_bits(&mut bits, chunk.len() as u32, 5);
        } else {
            push_u32_bits(&mut bits, 0, 5);
            push_u32_bits(&mut bits, (chunk.len() - 31) as u32, 11);
        }
        for &b in chunk {
            push_u32_bits(&mut bits, b as u32, 8);
        }
        i = end;
    }
    bits
}

fn aztec_stuff_bits(bits: &[bool], word_size: usize) -> Vec<u16> {
    let mask = (1u16 << word_size) - 1;
    let mut words = Vec::new();
    let mut acc = 0u16;
    let mut count = 0usize;

    let push_bit = |b: bool, words: &mut Vec<u16>, acc: &mut u16, count: &mut usize| {
        *acc = (*acc << 1) | u16::from(b);
        *count += 1;
        if *count == word_size - 1 {
            if *acc == 0 {
                // Next bit must be stuffed as 1
                words.push(1);
                *acc = 0;
                *count = 0;
                return;
            } else if *acc == (mask >> 1) {
                // Next bit must be stuffed as 0
                words.push(mask - 1);
                *acc = 0;
                *count = 0;
                return;
            }
        }
        if *count == word_size {
            words.push(*acc);
            *acc = 0;
            *count = 0;
        }
    };

    for &b in bits {
        push_bit(b, &mut words, &mut acc, &mut count);
    }
    if count > 0 {
        let rem = word_size - count;
        let mut final_w = (acc << rem) | ((1u16 << rem) - 1);
        if final_w == mask {
            final_w -= 1;
        }
        words.push(final_w);
    }
    words
}

fn encode_aztec(value: &str, ecc_percent: usize) -> Result<MatrixGrid, String> {
    let ecc_pct = ecc_percent.clamp(5, 90);
    let raw_bits = aztec_encode_bits(value.as_bytes());
    let min_ecc_bits = (raw_bits.len() * ecc_pct) / 100 + 11;
    let needed_bits = raw_bits.len() + min_ecc_bits;

    // Try Compact (layers 1..=4) first, then Full (layers 1..=32)
    let mut chosen: Option<(bool, usize, usize, Vec<u16>)> = None;
    for compact in [true, false] {
        let max_layers = if compact { 4 } else { 32 };
        for layers in 1..=max_layers {
            let total_bits = aztec_total_bits(layers, compact);
            if total_bits < needed_bits {
                continue;
            }
            let ws = aztec_word_size(layers);
            let total_cw = total_bits / ws;
            let data_cw = aztec_stuff_bits(&raw_bits, ws);
            let max_data_cw = if compact { 64 } else { 2048 };
            let min_ec_cw = ((data_cw.len() * ecc_pct) / 100 + 3).max(3);
            if data_cw.len() <= max_data_cw && data_cw.len() + min_ec_cw <= total_cw {
                chosen = Some((compact, layers, ws, data_cw));
                break;
            }
        }
        if chosen.is_some() {
            break;
        }
    }

    let (compact, layers, ws, data_cw) = chosen.ok_or_else(|| {
        format!("Aztec payload too large ({} bytes)", value.len())
    })?;

    let total_bits = aztec_total_bits(layers, compact);
    let total_cw = total_bits / ws;
    let ec_cw_len = total_cw - data_cw.len();
    let gf = Gf2m::new(ws as u32, aztec_poly(ws));
    let ec_cw = gf.rs_encode(&data_cw, ec_cw_len);

    // Build message bit vector: leading unused pad bits + data_cw + ec_cw
    let pad_bits = total_bits % ws;
    let mut msg_bits = Vec::with_capacity(total_bits);
    for _ in 0..pad_bits {
        msg_bits.push(false);
    }
    for &w in data_cw.iter().chain(ec_cw.iter()) {
        push_u32_bits(&mut msg_bits, w as u32, ws);
    }

    // Build mode message (GF(16), poly 0x13)
    let gf16 = Gf2m::new(4, 0x13);
    let mut mode_bits = Vec::with_capacity(if compact { 28 } else { 40 });
    if compact {
        let mut head = Vec::new();
        push_u32_bits(&mut head, (layers - 1) as u32, 2);
        push_u32_bits(&mut head, (data_cw.len() - 1) as u32, 6);
        let syms = bits_to_nibbles(&head);
        let ec = gf16.rs_encode(&syms, 5);
        for &n in syms.iter().chain(ec.iter()) {
            push_u32_bits(&mut mode_bits, n as u32, 4);
        }
    } else {
        let mut head = Vec::new();
        push_u32_bits(&mut head, (layers - 1) as u32, 5);
        push_u32_bits(&mut head, (data_cw.len() - 1) as u32, 11);
        let syms = bits_to_nibbles(&head);
        let ec = gf16.rs_encode(&syms, 6);
        for &n in syms.iter().chain(ec.iter()) {
            push_u32_bits(&mut mode_bits, n as u32, 4);
        }
    }

    // Compute matrix dimensions & alignment map (skipping reference grid lines for Full Aztec)
    let base_size = if compact { 11 + 4 * layers } else { 14 + 4 * layers };
    let (matrix_size, align_map) = if compact {
        (base_size, (0..base_size).collect::<Vec<_>>())
    } else {
        let orig_center = base_size / 2;
        let ms = base_size + 1 + 2 * ((orig_center - 1) / 15);
        let new_center = ms / 2;
        let mut map = vec![0usize; base_size];
        for i in 0..orig_center {
            let new_off = i + i / 15;
            map[orig_center - i - 1] = new_center - new_off - 1;
            map[orig_center + i] = new_center + new_off + 1;
        }
        (ms, map)
    };

    let mut grid = MatrixGrid::new(matrix_size, matrix_size, 1.0);
    let center = matrix_size / 2;

    // Reference grid for Full Aztec
    if !compact {
        for i in (0..matrix_size).step_by(2) {
            let mut off = 0usize;
            while off <= center {
                if center + off < matrix_size {
                    grid.set(i, center + off, true);
                    grid.set(center + off, i, true);
                }
                if off > 0 && center >= off {
                    grid.set(i, center - off, true);
                    grid.set(center - off, i, true);
                }
                off += 16;
            }
        }
    }

    // Bullseye finder rings (r = 0, 2, 4 for Compact; 0, 2, 4, 6? No: Compact r=0,2,4 -> 9x9; Full r=0,2,4,6 -> 13x13? Wait: ISO 24778!)
    // Exact ISO 24778: Compact bullseye is 9x9 (r = 0, 2, 4 dark; r = 1, 3 light). Full bullseye is 11x11 (r = 0, 2, 4 dark; r = 1, 3, 5 light; wait: Full is 13x13 = r 0,2,4,6 dark!).
    // Verify: Compact size = 11 + 4*L: 9x9 bullseye + 1-module mode ring on each side = 11x11!
    // Full base_size = 14 + 4*L -> with center ref line = 15 + 4*L: 13x13 bullseye (r=0,2,4,6 dark, r=1,3,5 light) + 1-module mode ring on each side = 15x15!
    let bullseye_r: usize = if compact { 4 } else { 6 };
    for r in (0..=bullseye_r).step_by(2) {
        for d in 0..=(2 * r) {
            let a = center - r + d;
            grid.set(a, center - r, true);
            grid.set(a, center + r, true);
            grid.set(center - r, a, true);
            grid.set(center + r, a, true);
        }
    }
    // Clear light rings inside bullseye (in case reference grid touched them)
    for r in (1..bullseye_r).step_by(2) {
        for d in 0..=(2 * r) {
            let a = center - r + d;
            grid.set(a, center - r, false);
            grid.set(a, center + r, false);
            grid.set(center - r, a, false);
            grid.set(center + r, a, false);
        }
    }

    // Orientation marks on the mode ring (bullseye_r + 1)
    let mr = bullseye_r + 1;
    // Top-left: 3 dark modules
    grid.set(center - mr, center - mr, true);
    grid.set(center - mr + 1, center - mr, true);
    grid.set(center - mr, center - mr + 1, true);
    // Top-right: 2 dark modules
    grid.set(center + mr, center - mr, true);
    grid.set(center + mr, center - mr + 1, true);
    // Bottom-right: 1 dark module
    grid.set(center + mr, center + mr - 1, true);

    // Draw mode message around the mode ring
    if compact {
        // 28 bits: 7 per side
        for i in 0..7 {
            let off = center - 3 + i;
            grid.set(off, center - 5, mode_bits[i]);
            grid.set(center + 5, off, mode_bits[i + 7]);
            grid.set(center + 3 - i, center + 5, mode_bits[i + 14]);
            grid.set(center - 5, center + 3 - i, mode_bits[i + 21]);
        }
    } else {
        // 40 bits: 10 per side (skipping center reference line!)
        for i in 0..10 {
            let off = center - 5 + i + (i / 5);
            grid.set(off, center - 7, mode_bits[i]);
            grid.set(center + 7, off, mode_bits[i + 10]);
            grid.set(center + 5 - i - (i / 5), center + 7, mode_bits[i + 20]);
            grid.set(center - 7, center + 5 - i - (i / 5), mode_bits[i + 30]);
        }
    }

    // Draw data & ECC layers spirally clockwise (Top -> Right -> Bottom -> Left)
    let mut row_off = 0usize;
    for i in 0..layers {
        let row_size = (layers - i) * 4 + if compact { 9 } else { 12 };
        let low = i * 2;
        let high = base_size - 1 - low;
        for j in 0..row_size {
            let col_off = j * 2;
            for k in 0..2 {
                // Top edge: left to right (x = low + j, y = low + k)
                grid.set(align_map[low + j], align_map[low + k], msg_bits[row_off + col_off + k]);
                // Right edge: top to bottom (x = high - k, y = low + j)
                grid.set(align_map[high - k], align_map[low + j], msg_bits[row_off + row_size * 2 + col_off + k]);
                // Bottom edge: right to left (x = high - j, y = high - k)
                grid.set(align_map[high - j], align_map[high - k], msg_bits[row_off + row_size * 4 + col_off + k]);
                // Left edge: bottom to top (x = low + k, y = high - j)
                grid.set(align_map[low + k], align_map[high - j], msg_bits[row_off + row_size * 6 + col_off + k]);
            }
        }
        row_off += row_size * 8;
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

fn pdf417_byte_compact(bytes: &[u8]) -> Vec<u16> {
    let mut cw = Vec::with_capacity(bytes.len() + 2);
    // 924 if exact multiple of 6 bytes, else 901 (ISO 15438 §5.4.2.4)
    cw.push(if bytes.len() % 6 == 0 { 924 } else { 901 });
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
        cw.extend_from_slice(&five);
    }
    for &b in rem {
        cw.push(b as u16);
    }
    cw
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
    let compacted = pdf417_byte_compact(value.as_bytes());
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
        let spec = DM_SIZES.iter().find(|s| s.symbol == grid.width && s.symbol == grid.height).expect("valid DM size");
        let region_data = (spec.symbol / spec.regions) - 2;
        let reg_step = region_data + 2;
        let nrow = region_data * spec.regions;
        let ncol = nrow;

        // Verify L-shaped finder borders on every region and strip them
        let mut mapping = vec![false; nrow * ncol];
        for ry in 0..spec.regions {
            for rx in 0..spec.regions {
                let ox = rx * reg_step;
                let oy = ry * reg_step;
                for x in 0..reg_step {
                    assert_eq!(grid.get(ox + x, oy), x % 2 == 0, "top timing border");
                    assert!(grid.get(ox + x, oy + reg_step - 1), "bottom solid border");
                }
                for y in 0..reg_step {
                    assert!(grid.get(ox, oy + y), "left solid border");
                    assert_eq!(grid.get(ox + reg_step - 1, oy + y), y % 2 == 1, "right timing border");
                }
                for y in 0..region_data {
                    for x in 0..region_data {
                        mapping[(ry * region_data + y) * ncol + (rx * region_data + x)] = grid.get(ox + 1 + x, oy + 1 + y);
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
            let mut blk = Vec::new();
            let mut idx = b;
            while idx < spec.data_cw {
                blk.push(cw[idx] as u16);
                idx += spec.blocks;
            }
            let out_b = if spec.symbol == 144 { (b + 2) % 10 } else { b };
            for j in 0..ec_per_block {
                blk.push(cw[spec.data_cw + j * spec.blocks + out_b] as u16);
            }
            verify_gf2m_syndromes(&gf, &blk, ec_per_block);
        }

        // Decode ASCII codewords
        let mut out = Vec::new();
        let mut is_gs1 = false;
        let mut i = 0;
        while i < spec.data_cw {
            let c = cw[i];
            i += 1;
            match c {
                129 => break, // Pad
                232 => {
                    if out.is_empty() && !is_gs1 {
                        is_gs1 = true;
                    } else {
                        out.push(0x1d);
                    }
                }
                235 => {
                    let next = cw[i];
                    i += 1;
                    out.push((next - 1) + 128);
                }
                130..=229 => {
                    let v = c - 130;
                    out.push(b'0' + (v / 10));
                    out.push(b'0' + (v % 10));
                }
                1..=128 => out.push(c - 1),
                other => panic!("unexpected DM codeword {other}"),
            }
        }
        (String::from_utf8(out).unwrap(), is_gs1)
    }

    fn decode_aztec_grid(grid: &MatrixGrid) -> String {
        let ms = grid.width;
        let center = ms / 2;
        // Detect compact vs full by checking bullseye radius 5 (light for full, mode ring for compact)
        // Compact has orientation mark at (center-5, center-5) == true and (center+5, center-5) == true
        // whereas Full has light ring r=5 at (center-5, center-5) == false!
        let compact = grid.get(center - 5, center - 5);
        let gf16 = Gf2m::new(4, 0x13);

        let (layers, data_cw_len) = if compact {
            let mut mb = Vec::with_capacity(28);
            for i in 0..7 { mb.push(grid.get(center - 3 + i, center - 5)); }
            for i in 0..7 { mb.push(grid.get(center + 5, center - 3 + i)); }
            for i in 0..7 { mb.push(grid.get(center + 3 - i, center + 5)); }
            for i in 0..7 { mb.push(grid.get(center - 5, center + 3 - i)); }
            let nibs = bits_to_nibbles(&mb);
            verify_gf2m_syndromes(&gf16, &nibs, 5);
            let layers = ((nibs[0] >> 2) & 0x3) as usize + 1;
            let dcw = (((nibs[0] & 0x3) << 4) | nibs[1]) as usize + 1;
            (layers, dcw)
        } else {
            let mut mb = Vec::with_capacity(40);
            for i in 0..10 { mb.push(grid.get(center - 5 + i + (i / 5), center - 7)); }
            for i in 0..10 { mb.push(grid.get(center + 7, center - 5 + i + (i / 5))); }
            for i in 0..10 { mb.push(grid.get(center + 5 - i - (i / 5), center + 7)); }
            for i in 0..10 { mb.push(grid.get(center - 7, center + 5 - i - (i / 5))); }
            let nibs = bits_to_nibbles(&mb);
            verify_gf2m_syndromes(&gf16, &nibs, 6);
            let head = ((nibs[0] as u32) << 12) | ((nibs[1] as u32) << 8) | ((nibs[2] as u32) << 4) | (nibs[3] as u32);
            let layers = ((head >> 11) & 0x1f) as usize + 1;
            let dcw = (head & 0x7ff) as usize + 1;
            (layers, dcw)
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

        // Read spiral bits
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
                    msg_bits[row_off + col_off + k] = grid.get(align_map[low + j], align_map[low + k]);
                    msg_bits[row_off + row_size * 2 + col_off + k] = grid.get(align_map[high - k], align_map[low + j]);
                    msg_bits[row_off + row_size * 4 + col_off + k] = grid.get(align_map[high - j], align_map[high - k]);
                    msg_bits[row_off + row_size * 6 + col_off + k] = grid.get(align_map[low + k], align_map[high - j]);
                }
            }
            row_off += row_size * 8;
        }

        // Verify GF(2^ws) Reed-Solomon syndromes
        let ws = aztec_word_size(layers);
        let total_cw = total_bits / ws;
        let pad_bits = total_bits % ws;
        let mut cw = Vec::with_capacity(total_cw);
        for c in 0..total_cw {
            let mut v = 0u16;
            for b in 0..ws {
                v = (v << 1) | u16::from(msg_bits[pad_bits + c * ws + b]);
            }
            cw.push(v);
        }
        let gf = Gf2m::new(ws as u32, aztec_poly(ws));
        verify_gf2m_syndromes(&gf, &cw, total_cw - data_cw_len);

        // Unstuff data codewords
        let mask = (1u16 << ws) - 1;
        let mut unstuffed = Vec::new();
        for &w in &cw[..data_cw_len] {
            if w == 1 || w == mask - 1 {
                for s in (1..ws).rev() {
                    unstuffed.push(((w >> s) & 1) != 0);
                }
            } else {
                for s in (0..ws).rev() {
                    unstuffed.push(((w >> s) & 1) != 0);
                }
            }
        }

        // Decode Upper + Byte-Shift bitstream
        let mut pos = 0usize;
        let read = |pos: &mut usize, n: usize| -> Option<u32> {
            if *pos + n > unstuffed.len() { return None; }
            let mut v = 0u32;
            for _ in 0..n {
                v = (v << 1) | u32::from(unstuffed[*pos]);
                *pos += 1;
            }
            Some(v)
        };
        let mut out = Vec::new();
        while let Some(code) = read(&mut pos, 5) {
            match code {
                1 => out.push(b' '),
                2..=27 => out.push(b'A' + (code - 2) as u8),
                31 => {
                    let Some(mut len) = read(&mut pos, 5) else { break };
                    if len == 0 {
                        let Some(ext) = read(&mut pos, 11) else { break };
                        len = ext + 31;
                    }
                    for _ in 0..len {
                        out.push(read(&mut pos, 8).expect("byte in BS") as u8);
                    }
                }
                _ => break, // trailing pad bits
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

        // Decode byte compaction
        let len = all_cw[0] as usize;
        let mode = all_cw[1];
        assert!(mode == 901 || mode == 924);
        let mut body = &all_cw[2..len];
        while body.last() == Some(&900) {
            body = &body[..body.len() - 1];
        }
        let mut out = Vec::new();
        let mut i = 0;
        let full_groups = if mode == 924 { body.len() / 5 } else { body.len() / 5 };
        // For mode 901, trailing <6 bytes are single codewords (< 256)
        let mut g = 0;
        while i + 5 <= body.len() && (mode == 924 || (g < full_groups && (body.len() - i) >= 5)) {
            let mut val = 0u64;
            for j in 0..5 {
                val = val * 900 + body[i + j] as u64;
            }
            for shift in (0..6).rev() {
                out.push(((val >> (shift * 8)) & 0xff) as u8);
            }
            i += 5;
            g += 1;
        }
        while i < body.len() {
            out.push(body[i] as u8);
            i += 1;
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
        ] {
            let opts = MatrixOptions { format: MatrixFormat::DataMatrix, ..Default::default() };
            let svg = render_svg(sample, &opts).unwrap();
            let scanned = scan_svg_matrix(&svg, opts.quiet_zone, 1.0);
            let (decoded, is_gs1) = decode_datamatrix_grid(&scanned);
            assert!(!is_gs1);
            assert_eq!(decoded, sample);
        }

        // 2. GS1-DataMatrix (with FNC1 + GS separator)
        let gs1_in = "01040123456789011726123110ABC123\x1d21SER9988";
        let gs1_opts = MatrixOptions { format: MatrixFormat::Gs1DataMatrix, ..Default::default() };
        let gs1_svg = render_svg(gs1_in, &gs1_opts).unwrap();
        let (gs1_dec, is_gs1) = decode_datamatrix_grid(&scan_svg_matrix(&gs1_svg, gs1_opts.quiet_zone, 1.0));
        assert!(is_gs1);
        assert_eq!(gs1_dec, gs1_in);

        // 3. Aztec Code (Compact & Full with UTF-8 + long ticket payload)
        for sample in [
            "DB TICKET 2026 BERLIN MUENCHEN",
            "ÖBB Railjet — Sitzplatz 42A (Grüße!)",
            &"AZTEC-FULL-TICKET-DATA-2026-".repeat(12),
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
        ] {
            let opts = MatrixOptions { format: MatrixFormat::Pdf417, ..Default::default() };
            let svg = render_svg(sample, &opts).unwrap();
            let decoded = decode_pdf417_grid(&scan_svg_matrix(&svg, opts.quiet_zone, opts.row_height));
            assert_eq!(decoded, sample);
        }
    }
}
