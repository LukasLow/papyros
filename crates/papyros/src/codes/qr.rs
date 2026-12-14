//! Pure-Rust ISO/IEC 18004 QR-Code encoder (Versions 1–40, ECC L/M/Q/H, Numeric/Alphanumeric/Byte)
//! and stylized vector SVG renderer (shapes, finder eyes, gradients, logo cutout).
//! Zero external crate dependencies.

use std::fmt::Write as _;

/// Error correction level (ISO/IEC 18004).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ecc {
    Low = 0,
    Medium = 1,
    Quartile = 2,
    High = 3,
}

impl Ecc {
    pub fn parse(s: &str) -> Result<Self, String> {
        match s.trim().to_ascii_uppercase().as_str() {
            "L" | "LOW" => Ok(Self::Low),
            "M" | "MEDIUM" => Ok(Self::Medium),
            "Q" | "QUARTILE" => Ok(Self::Quartile),
            "H" | "HIGH" => Ok(Self::High),
            other => Err(format!("unknown QR error correction level `{other}` (allowed: L, M, Q, H)")),
        }
    }

    /// 2-bit format indicator per ISO/IEC 18004 Table 12.
    const fn format_bits(self) -> u32 {
        match self {
            Self::Low => 1,
            Self::Medium => 0,
            Self::Quartile => 3,
            Self::High => 2,
        }
    }
}

/// Encoded QR-Code matrix (`size x size`, `true` = dark module).
#[derive(Debug, Clone)]
pub struct QrMatrix {
    pub version: u8,
    pub size: usize,
    pub ecc: Ecc,
    pub mask: u8,
    modules: Vec<bool>,
    is_function: Vec<bool>,
}

impl QrMatrix {
    pub fn get(&self, x: usize, y: usize) -> bool {
        self.modules[y * self.size + x]
    }

    pub fn is_finder(&self, x: usize, y: usize) -> bool {
        let s = self.size;
        (x < 7 && y < 7) || (x >= s - 7 && y < 7) || (x < 7 && y >= s - 7)
    }

    /// Encode UTF-8 text into the smallest fitting QR version (`min_version..=40`) at the given
    /// ECC level; `eci_utf8` announces the bytes as UTF-8 via ECI 26.
    pub fn encode_with(text: &str, ecc: Ecc, min_version: u8, eci_utf8: bool) -> Result<Self, String> {
        if text.is_empty() {
            return Err("QR code `value` must not be empty".into());
        }
        let bytes = text.as_bytes();
        let eci_bits = if eci_utf8 { 12 } else { 0 };

        // Smallest version whose optimal mixed-mode segmentation fits.
        let mut chosen = None;
        for ver in min_version.clamp(1, 40)..=40 {
            let cap_bits = num_data_codewords(ver, ecc) * 8;
            let segs = optimal_segments(bytes, ver);
            if let Some(used) = segments_bit_len(&segs, ver)
                && used + eci_bits <= cap_bits
            {
                chosen = Some((ver, segs));
                break;
            }
        }
        let (version, segs) =
            chosen.ok_or_else(|| format!("QR code data too long ({} bytes) for ECC {:?}", bytes.len(), ecc))?;

        let mut bits = BitBuf::new();
        if eci_utf8 {
            bits.push_bits(0b0111, 4);
            bits.push_bits(26, 8);
        }
        for (mode, range) in &segs {
            encode_segment(&mut bits, *mode, &bytes[range.clone()], version);
        }

        let data_codewords = num_data_codewords(version, ecc);

        // Terminator (up to 4 zero bits) + zero-pad to byte boundary
        let cap_bits = data_codewords * 8;
        let term = (cap_bits - bits.len()).min(4);
        bits.push_bits(0, term);
        let rem = (8 - (bits.len() % 8)) % 8;
        bits.push_bits(0, rem);
        // Alternating pad codewords 0xEC, 0x11
        let mut pad_byte = 0xECu8;
        while bits.len() < cap_bits {
            bits.push_bits(pad_byte as u32, 8);
            pad_byte ^= 0xEC ^ 0x11;
        }
        let data = bits.into_bytes();
        let all_codewords = add_ecc_and_interleave(&data, version, ecc);

        let size = (version as usize) * 4 + 17;
        let mut qr = QrMatrix {
            version,
            size,
            ecc,
            mask: 0,
            modules: vec![false; size * size],
            is_function: vec![false; size * size],
        };
        qr.draw_function_patterns();
        qr.draw_codewords(&all_codewords);

        // Evaluate all 8 masks and pick the lowest penalty score.
        let mut best_mask = 0u8;
        let mut best_penalty = i64::MAX;
        for mask in 0u8..8 {
            qr.apply_mask(mask);
            qr.draw_format_bits(mask);
            let penalty = qr.penalty_score();
            if penalty < best_penalty {
                best_penalty = penalty;
                best_mask = mask;
            }
            qr.apply_mask(mask); // XOR reverses mask
        }
        qr.apply_mask(best_mask);
        qr.draw_format_bits(best_mask);
        qr.mask = best_mask;
        Ok(qr)
    }

    fn set_func(&mut self, x: usize, y: usize, dark: bool) {
        let idx = y * self.size + x;
        self.modules[idx] = dark;
        self.is_function[idx] = true;
    }

    fn draw_function_patterns(&mut self) {
        let s = self.size;
        // Timing patterns (row 6 and col 6)
        for i in 0..s {
            self.set_func(6, i, i % 2 == 0);
            self.set_func(i, 6, i % 2 == 0);
        }
        // 3 Finder patterns + 1-module light separators
        self.draw_finder(3, 3);
        self.draw_finder(s - 4, 3);
        self.draw_finder(3, s - 4);

        // Alignment patterns (version >= 2)
        let align = alignment_pattern_positions(self.version);
        let n = align.len();
        for (i, &ay) in align.iter().enumerate() {
            for (j, &ax) in align.iter().enumerate() {
                if (i == 0 && j == 0) || (i == 0 && j == n - 1) || (i == n - 1 && j == 0) {
                    continue;
                }
                self.draw_alignment(ax, ay);
            }
        }

        // Reserve format info bits (will be filled per mask) + fixed dark module
        self.draw_format_bits(0);
        // Version info (version >= 7)
        self.draw_version_bits();
    }

    fn draw_finder(&mut self, cx: usize, cy: usize) {
        let s = self.size as isize;
        for dy in -4isize..=4 {
            for dx in -4isize..=4 {
                let x = cx as isize + dx;
                let y = cy as isize + dy;
                if x >= 0 && x < s && y >= 0 && y < s {
                    let dist = dx.abs().max(dy.abs());
                    let dark = dist != 2 && dist != 4;
                    self.set_func(x as usize, y as usize, dark);
                }
            }
        }
    }

    fn draw_alignment(&mut self, cx: usize, cy: usize) {
        for dy in -2isize..=2 {
            for dx in -2isize..=2 {
                let dist = dx.abs().max(dy.abs());
                self.set_func((cx as isize + dx) as usize, (cy as isize + dy) as usize, dist != 1);
            }
        }
    }

    fn draw_format_bits(&mut self, mask: u8) {
        let data = (self.ecc.format_bits() << 3) | (mask as u32);
        let mut rem = data;
        for _ in 0..10 {
            rem = (rem << 1) ^ ((rem >> 9) * 0x537);
        }
        let bits = ((data << 10) | rem) ^ 0x5412;

        let s = self.size;
        // First copy (around top-left finder)
        for i in 0..=5 {
            self.set_func(8, i, ((bits >> i) & 1) != 0);
        }
        self.set_func(8, 7, ((bits >> 6) & 1) != 0);
        self.set_func(8, 8, ((bits >> 7) & 1) != 0);
        self.set_func(7, 8, ((bits >> 8) & 1) != 0);
        for i in 9..15 {
            self.set_func(14 - i, 8, ((bits >> i) & 1) != 0);
        }

        // Second copy (top-right and bottom-left)
        for i in 0..8 {
            self.set_func(s - 1 - i, 8, ((bits >> i) & 1) != 0);
        }
        for i in 8..15 {
            self.set_func(8, s - 15 + i, ((bits >> i) & 1) != 0);
        }
        // Always-dark module
        self.set_func(8, s - 8, true);
    }

    fn draw_version_bits(&mut self) {
        if self.version < 7 {
            return;
        }
        let mut rem = self.version as u32;
        for _ in 0..12 {
            rem = (rem << 1) ^ ((rem >> 11) * 0x1F25);
        }
        let bits = ((self.version as u32) << 12) | rem;
        let s = self.size;
        for i in 0..18 {
            let dark = ((bits >> i) & 1) != 0;
            let a = s - 11 + (i % 3);
            let b = i / 3;
            self.set_func(a, b, dark);
            self.set_func(b, a, dark);
        }
    }

    fn draw_codewords(&mut self, data: &[u8]) {
        let s = self.size;
        let mut bit_idx = 0usize;
        let total_bits = data.len() * 8;
        let mut right = (s as isize) - 1;
        while right >= 1 {
            if right == 6 {
                right = 5;
            }
            for vert in 0..s {
                let upward = ((right + 1) & 2) == 0;
                let y = if upward { s - 1 - vert } else { vert };
                for j in 0..2 {
                    let x = (right - j) as usize;
                    let idx = y * s + x;
                    if !self.is_function[idx] {
                        let dark = if bit_idx < total_bits {
                            ((data[bit_idx >> 3] >> (7 - (bit_idx & 7))) & 1) != 0
                        } else {
                            false
                        };
                        self.modules[idx] = dark;
                        bit_idx += 1;
                    }
                }
            }
            right -= 2;
        }
    }

    /// Module coordinates of every data bit in placement order (ISO/IEC 18004 §7.7.3).
    fn data_module_order(&self) -> Vec<(usize, usize)> {
        let s = self.size;
        let mut out = Vec::with_capacity(s * s);
        let mut right = (s as isize) - 1;
        while right >= 1 {
            if right == 6 {
                right = 5;
            }
            for vert in 0..s {
                let upward = ((right + 1) & 2) == 0;
                let y = if upward { s - 1 - vert } else { vert };
                for j in 0..2 {
                    let x = (right - j) as usize;
                    if !self.is_function[y * s + x] {
                        out.push((x, y));
                    }
                }
            }
            right -= 2;
        }
        out
    }

    /// Block index of every interleaved codeword plus the ECC codewords per block.
    fn codeword_blocks(&self) -> (Vec<usize>, usize) {
        let (ver, ecc) = (self.version, self.ecc);
        let num_blocks = NUM_ERROR_CORRECTION_BLOCKS[ecc as usize][ver as usize] as usize;
        let ec_len = ECC_CODEWORDS_PER_BLOCK[ecc as usize][ver as usize] as usize;
        let raw = num_raw_data_modules(ver) / 8;
        let num_short = num_blocks - (raw % num_blocks);
        let short_len = raw / num_blocks;
        let mut out = Vec::with_capacity(raw);
        for i in 0..=short_len {
            for j in 0..num_blocks {
                if i != short_len - ec_len || j >= num_short {
                    out.push(j);
                }
            }
        }
        (out, ec_len)
    }

    fn apply_mask(&mut self, mask: u8) {
        let s = self.size;
        for y in 0..s {
            for x in 0..s {
                let idx = y * s + x;
                if self.is_function[idx] {
                    continue;
                }
                let invert = mask_bit(mask, x, y);
                if invert {
                    self.modules[idx] = !self.modules[idx];
                }
            }
        }
    }

    /// ISO/IEC 18004 Section 7.8.3.1 penalty score (Rules N1..N4).
    fn penalty_score(&self) -> i64 {
        let s = self.size;
        let mut score = 0i64;

        // N1 + N3: adjacent same-colored modules & finder-like patterns in rows and columns
        for y in 0..s {
            score += line_penalty((0..s).map(|x| self.get(x, y)), s);
        }
        for x in 0..s {
            score += line_penalty((0..s).map(|y| self.get(x, y)), s);
        }

        // N2: 2x2 blocks of same color
        for y in 0..s - 1 {
            for x in 0..s - 1 {
                let c = self.get(x, y);
                if c == self.get(x + 1, y) && c == self.get(x, y + 1) && c == self.get(x + 1, y + 1) {
                    score += 3;
                }
            }
        }

        // N4: balance of dark vs light modules
        let dark = self.modules.iter().filter(|&&b| b).count() as i64;
        let total = (s * s) as i64;
        let k = ((dark * 20 - total * 10).abs() + total - 1) / total - 1;
        score += k.max(0) * 10;
        score
    }
}

fn mask_bit(mask: u8, x: usize, y: usize) -> bool {
    match mask {
        0 => (x + y) % 2 == 0,
        1 => y % 2 == 0,
        2 => x % 3 == 0,
        3 => (x + y) % 3 == 0,
        4 => (x / 3 + y / 2) % 2 == 0,
        5 => (x * y) % 2 + (x * y) % 3 == 0,
        6 => ((x * y) % 2 + (x * y) % 3) % 2 == 0,
        7 => ((x + y) % 2 + (x * y) % 3) % 2 == 0,
        _ => false,
    }
}

/// N1 (runs ≥ 5) and N3 (1:1:3:1:1 finder-like patterns with ≥ 4 light modules on one side)
/// for one row or column. The light border outside the symbol counts as `size` light modules on
/// both ends (ISO/IEC 18004 §7.8.3.1, as in the reference implementations).
fn line_penalty(iter: impl Iterator<Item = bool>, size: usize) -> i64 {
    let size = size as i64;
    let mut score = 0i64;
    let mut hist = [0i64; 7];
    let add = |hist: &mut [i64; 7], mut len: i64| {
        if hist[0] == 0 {
            len += size; // light border before the first run
        }
        hist.copy_within(0..6, 1);
        hist[0] = len;
    };
    let count = |h: &[i64; 7]| -> i64 {
        let n = h[1];
        let core = n > 0 && h[2] == n && h[3] == n * 3 && h[4] == n && h[5] == n;
        i64::from(core && h[0] >= n * 4 && h[6] >= n) + i64::from(core && h[6] >= n * 4 && h[0] >= n)
    };
    let mut run_color = false;
    let mut run_len = 0i64;
    for c in iter {
        if c == run_color {
            run_len += 1;
            if run_len == 5 {
                score += 3;
            } else if run_len > 5 {
                score += 1;
            }
        } else {
            add(&mut hist, run_len);
            if !run_color {
                score += count(&hist) * 40;
            }
            run_color = c;
            run_len = 1;
        }
    }
    if run_color {
        add(&mut hist, run_len);
        run_len = 0;
    }
    run_len += size; // light border after the last run
    add(&mut hist, run_len);
    score + count(&hist) * 40
}

#[derive(Clone, Copy)]
enum Mode {
    Numeric,
    Alphanumeric,
    Byte,
}

const ALPHANUM: &[u8] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ $%*+-./:";

fn alphanum_val(b: u8) -> Option<u32> {
    ALPHANUM.iter().position(|&c| c == b).map(|p| p as u32)
}

/// Optimal mixed-mode segmentation (Numeric / Alphanumeric / Byte) for a given version
/// (dynamic programming over costs in 1/6 bit, as in ISO/IEC 18004 Annex J).
fn optimal_segments(bytes: &[u8], ver: u8) -> Vec<(Mode, std::ops::Range<usize>)> {
    const MODES: [Mode; 3] = [Mode::Byte, Mode::Alphanumeric, Mode::Numeric];
    let head: [usize; 3] = MODES.map(|m| (4 + count_bits(m, ver)) * 6);
    let mut prev = head;
    // char_modes[i][j]: mode of byte i when the state after byte i is "in mode j"
    let mut char_modes: Vec<[Option<usize>; 3]> = Vec::with_capacity(bytes.len());
    for &b in bytes {
        let mut cur = [usize::MAX; 3];
        let mut cm = [None; 3];
        cur[0] = prev[0] + 8 * 6;
        cm[0] = Some(0);
        if alphanum_val(b).is_some() {
            cur[1] = prev[1] + 33;
            cm[1] = Some(1);
        }
        if b.is_ascii_digit() {
            cur[2] = prev[2] + 20;
            cm[2] = Some(2);
        }
        let snapshot = cur;
        let snap_cm = cm;
        for j in 0..3 {
            for k in 0..3 {
                if snap_cm[k].is_none() {
                    continue;
                }
                let new_cost = snapshot[k].div_ceil(6) * 6 + head[j];
                if cm[j].is_none() || new_cost < cur[j] {
                    cur[j] = new_cost;
                    cm[j] = Some(k);
                }
            }
        }
        char_modes.push(cm);
        prev = cur;
    }
    let mut mode = (0..3).min_by_key(|&j| prev[j]).unwrap_or(0);
    let mut per_byte = vec![0usize; bytes.len()];
    for i in (0..bytes.len()).rev() {
        mode = char_modes[i][mode].unwrap_or(0);
        per_byte[i] = mode;
    }
    let mut segs: Vec<(Mode, std::ops::Range<usize>)> = Vec::new();
    for (i, &m) in per_byte.iter().enumerate() {
        match segs.last_mut() {
            Some((lm, r)) if std::mem::discriminant(lm) == std::mem::discriminant(&MODES[m]) => r.end = i + 1,
            _ => segs.push((MODES[m], i..i + 1)),
        }
    }
    segs
}

fn segments_bit_len(segs: &[(Mode, std::ops::Range<usize>)], ver: u8) -> Option<usize> {
    let mut total = 0;
    for (mode, r) in segs {
        total += encoded_bit_len(*mode, r.len(), ver)?;
    }
    Some(total)
}

fn count_bits(mode: Mode, ver: u8) -> usize {
    let tier = if ver <= 9 { 0 } else if ver <= 26 { 1 } else { 2 };
    match mode {
        Mode::Numeric => [10, 12, 14][tier],
        Mode::Alphanumeric => [9, 11, 13][tier],
        Mode::Byte => [8, 16, 16][tier],
    }
}

fn encoded_bit_len(mode: Mode, len: usize, ver: u8) -> Option<usize> {
    let cc = count_bits(mode, ver);
    if len >= (1usize << cc) {
        return None;
    }
    let payload_bits = match mode {
        Mode::Numeric => (len / 3) * 10 + match len % 3 { 0 => 0, 1 => 4, _ => 7 },
        Mode::Alphanumeric => (len / 2) * 11 + (len % 2) * 6,
        Mode::Byte => len * 8,
    };
    Some(4 + cc + payload_bits)
}

fn encode_segment(bits: &mut BitBuf, mode: Mode, bytes: &[u8], ver: u8) {
    let cc = count_bits(mode, ver);
    match mode {
        Mode::Numeric => {
            bits.push_bits(0b0001, 4);
            bits.push_bits(bytes.len() as u32, cc);
            let mut i = 0;
            while i < bytes.len() {
                let take = (bytes.len() - i).min(3);
                let mut val = 0u32;
                for &b in &bytes[i..i + take] {
                    val = val * 10 + (b - b'0') as u32;
                }
                bits.push_bits(val, match take { 3 => 10, 2 => 7, _ => 4 });
                i += take;
            }
        }
        Mode::Alphanumeric => {
            bits.push_bits(0b0010, 4);
            bits.push_bits(bytes.len() as u32, cc);
            let mut i = 0;
            while i + 1 < bytes.len() {
                let v = alphanum_val(bytes[i]).unwrap() * 45 + alphanum_val(bytes[i + 1]).unwrap();
                bits.push_bits(v, 11);
                i += 2;
            }
            if i < bytes.len() {
                bits.push_bits(alphanum_val(bytes[i]).unwrap(), 6);
            }
        }
        Mode::Byte => {
            bits.push_bits(0b0100, 4);
            bits.push_bits(bytes.len() as u32, cc);
            for &b in bytes {
                bits.push_bits(b as u32, 8);
            }
        }
    }
}

struct BitBuf {
    bytes: Vec<u8>,
    bit_len: usize,
}

impl BitBuf {
    fn new() -> Self {
        Self { bytes: vec![], bit_len: 0 }
    }
    fn len(&self) -> usize {
        self.bit_len
    }
    fn push_bits(&mut self, val: u32, n: usize) {
        for i in (0..n).rev() {
            if self.bit_len % 8 == 0 {
                self.bytes.push(0);
            }
            if ((val >> i) & 1) != 0 {
                let last = self.bytes.last_mut().unwrap();
                *last |= 1 << (7 - (self.bit_len % 8));
            }
            self.bit_len += 1;
        }
    }
    fn into_bytes(self) -> Vec<u8> {
        self.bytes
    }
}

// ── Reed-Solomon over GF(256), poly 0x11D ────────────────────────

fn gf_mul(mut a: u8, mut b: u8) -> u8 {
    let mut res = 0u8;
    for _ in 0..8 {
        if (b & 1) != 0 {
            res ^= a;
        }
        let hi = (a & 0x80) != 0;
        a <<= 1;
        if hi {
            a ^= 0x1D;
        }
        b >>= 1;
    }
    res
}

fn rs_divisor(degree: usize) -> Vec<u8> {
    let mut res = vec![0u8; degree];
    res[degree - 1] = 1;
    let mut root = 1u8;
    for _ in 0..degree {
        for j in 0..degree {
            res[j] = gf_mul(res[j], root);
            if j + 1 < degree {
                res[j] ^= res[j + 1];
            }
        }
        root = gf_mul(root, 0x02);
    }
    res
}

fn rs_remainder(data: &[u8], divisor: &[u8]) -> Vec<u8> {
    let mut rem = vec![0u8; divisor.len()];
    for &b in data {
        let factor = b ^ rem[0];
        rem.rotate_left(1);
        *rem.last_mut().unwrap() = 0;
        for (r, &d) in rem.iter_mut().zip(divisor) {
            *r ^= gf_mul(d, factor);
        }
    }
    rem
}

fn add_ecc_and_interleave(data: &[u8], ver: u8, ecc: Ecc) -> Vec<u8> {
    let num_blocks = NUM_ERROR_CORRECTION_BLOCKS[ecc as usize][ver as usize] as usize;
    let block_ecc_len = ECC_CODEWORDS_PER_BLOCK[ecc as usize][ver as usize] as usize;
    let raw_codewords = num_raw_data_modules(ver) / 8;
    let num_short = num_blocks - (raw_codewords % num_blocks);
    let short_len = raw_codewords / num_blocks;

    let divisor = rs_divisor(block_ecc_len);
    let mut blocks: Vec<Vec<u8>> = Vec::with_capacity(num_blocks);
    let mut k = 0usize;
    for i in 0..num_blocks {
        let dat_len = short_len - block_ecc_len + usize::from(i >= num_short);
        let dat = &data[k..k + dat_len];
        k += dat_len;
        let ec = rs_remainder(dat, &divisor);
        let mut blk = Vec::with_capacity(short_len + 1);
        blk.extend_from_slice(dat);
        if i < num_short {
            blk.push(0); // placeholder for interleaving alignment
        }
        blk.extend_from_slice(&ec);
        blocks.push(blk);
    }

    let mut out = Vec::with_capacity(raw_codewords);
    for i in 0..blocks[0].len() {
        for (j, blk) in blocks.iter().enumerate() {
            if i != short_len - block_ecc_len || j >= num_short {
                out.push(blk[i]);
            }
        }
    }
    out
}

// ── ISO/IEC 18004 Capacity & Alignment Tables (Versions 1..=40) ──

fn num_raw_data_modules(ver: u8) -> usize {
    let v = ver as usize;
    let mut res = (16 * v + 128) * v + 64;
    if ver >= 2 {
        let num_align = v / 7 + 2;
        res -= (25 * num_align - 10) * num_align - 55;
        if ver >= 7 {
            res -= 36;
        }
    }
    res
}

fn num_data_codewords(ver: u8, ecc: Ecc) -> usize {
    num_raw_data_modules(ver) / 8
        - (ECC_CODEWORDS_PER_BLOCK[ecc as usize][ver as usize] as usize)
            * (NUM_ERROR_CORRECTION_BLOCKS[ecc as usize][ver as usize] as usize)
}

fn alignment_pattern_positions(ver: u8) -> Vec<usize> {
    if ver == 1 {
        return vec![];
    }
    let num_align = (ver as usize) / 7 + 2;
    let step = if ver == 32 {
        26
    } else {
        (((ver as usize) * 4 + num_align * 2 + 1) / (num_align * 2 - 2)) * 2
    };
    let mut res = vec![6];
    let mut pos = (ver as usize) * 4 + 10;
    for _ in 1..num_align {
        res.push(pos);
        pos -= step;
    }
    res[1..].reverse();
    res
}

// Indexed by [ecc][version] (index 0 unused). Per ISO/IEC 18004 Table 9.
const ECC_CODEWORDS_PER_BLOCK: [[u8; 41]; 4] = [
    // Low
    [0, 7, 10, 15, 20, 26, 18, 20, 24, 30, 18, 20, 24, 26, 30, 22, 24, 28, 30, 28, 28, 28, 28, 30, 30, 26, 28, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30],
    // Medium
    [0, 10, 16, 26, 18, 24, 16, 18, 22, 22, 26, 30, 22, 22, 24, 24, 28, 28, 26, 26, 26, 26, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28],
    // Quartile
    [0, 13, 22, 18, 26, 18, 24, 18, 22, 20, 24, 28, 26, 24, 20, 30, 24, 28, 28, 26, 30, 28, 30, 30, 30, 30, 28, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30],
    // High
    [0, 17, 28, 22, 16, 22, 28, 26, 26, 24, 28, 24, 28, 22, 24, 24, 30, 28, 28, 26, 28, 30, 24, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30],
];

const NUM_ERROR_CORRECTION_BLOCKS: [[u8; 41]; 4] = [
    // Low
    [0, 1, 1, 1, 1, 1, 2, 2, 2, 2, 4, 4, 4, 4, 4, 6, 6, 6, 6, 7, 8, 8, 9, 9, 10, 12, 12, 12, 13, 14, 15, 16, 17, 18, 19, 19, 20, 21, 22, 24, 25],
    // Medium
    [0, 1, 1, 1, 2, 2, 4, 4, 4, 5, 5, 5, 8, 9, 9, 10, 10, 11, 13, 14, 16, 17, 17, 18, 20, 21, 23, 25, 26, 28, 29, 31, 33, 35, 37, 38, 40, 43, 45, 47, 49],
    // Quartile
    [0, 1, 1, 2, 2, 4, 4, 6, 6, 8, 8, 8, 10, 12, 16, 12, 17, 16, 18, 21, 20, 23, 23, 25, 27, 29, 34, 34, 35, 38, 40, 43, 45, 48, 51, 53, 56, 59, 62, 65, 68],
    // High
    [0, 1, 1, 2, 4, 4, 4, 5, 6, 8, 8, 11, 11, 16, 16, 18, 16, 19, 21, 25, 25, 25, 34, 30, 32, 35, 37, 40, 42, 45, 48, 51, 54, 57, 60, 63, 66, 70, 74, 77, 81],
];

// ── Stylized Vector SVG Renderer ─────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModuleShape {
    Square,
    Rounded,
    Dots,
    Classy,
}

impl ModuleShape {
    pub fn parse(s: &str) -> Result<Self, String> {
        match s.trim().to_ascii_lowercase().as_str() {
            "square" => Ok(Self::Square),
            "rounded" => Ok(Self::Rounded),
            "dots" | "dot" | "circle" => Ok(Self::Dots),
            "classy" => Ok(Self::Classy),
            other => Err(format!("unknown QR module `shape` `{other}` (allowed: square, rounded, dots, classy)")),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EyeStyle {
    Square,
    Rounded,
    Circle,
}

impl EyeStyle {
    pub fn parse(s: &str) -> Result<Self, String> {
        match s.trim().to_ascii_lowercase().as_str() {
            "square" => Ok(Self::Square),
            "rounded" => Ok(Self::Rounded),
            "circle" | "dots" => Ok(Self::Circle),
            other => Err(format!("unknown QR `eye_style` `{other}` (allowed: square, rounded, circle)")),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogoShape {
    Square,
    Rounded,
    Circle,
}

impl LogoShape {
    pub fn parse(s: &str) -> Result<Self, String> {
        match s.trim().to_ascii_lowercase().as_str() {
            "square" => Ok(Self::Square),
            "rounded" => Ok(Self::Rounded),
            "circle" => Ok(Self::Circle),
            other => Err(format!("unknown QR `logo_shape` `{other}` (allowed: square, rounded, circle)")),
        }
    }
}

#[derive(Debug, Clone)]
pub struct QrRenderOptions {
    pub ecc: Ecc,
    pub quiet_zone: usize,
    pub color: String,
    pub background: String,
    pub gradient: Vec<String>,
    pub gradient_angle: f64,
    pub eye_color: Option<String>,
    pub eye_dot_color: Option<String>,
    pub shape: ModuleShape,
    pub eye_style: EyeStyle,
    pub has_logo: bool,
    pub logo_size: f64,
    pub logo_padding: f64,
    pub logo_bg: Option<String>,
    pub logo_shape: LogoShape,
    /// Announce non-ASCII content as UTF-8 via ECI 26 (disable for EPC/GiroCode payloads).
    pub eci: bool,
}

impl Default for QrRenderOptions {
    fn default() -> Self {
        Self {
            ecc: Ecc::Medium,
            quiet_zone: 4,
            color: "#000000".into(),
            background: "#ffffff".into(),
            gradient: vec![],
            gradient_angle: 45.0,
            eye_color: None,
            eye_dot_color: None,
            shape: ModuleShape::Square,
            eye_style: EyeStyle::Square,
            has_logo: false,
            logo_size: 0.22,
            logo_padding: 1.0,
            logo_bg: None,
            logo_shape: LogoShape::Rounded,
            eci: true,
        }
    }
}

/// Render a QR code directly to a crisp vector SVG string.
pub fn render_svg(value: &str, opts: &QrRenderOptions) -> Result<String, String> {
    let eci = opts.eci && !value.is_ascii();
    if !opts.has_logo {
        let qr = QrMatrix::encode_with(value, opts.ecc, 1, eci)?;
        return Ok(matrix_to_svg(&qr, opts));
    }
    // A logo always uses ECC H, and the version grows until the modules hidden under the logo
    // stay well within the Reed-Solomon capacity of every block.
    let mut min_ver = 1u8;
    loop {
        let qr = QrMatrix::encode_with(value, Ecc::High, min_ver, eci)?;
        if logo_damage_ok(&qr, opts) {
            return Ok(matrix_to_svg(&qr, opts));
        }
        if qr.version >= 40 {
            return Err("QR logo hides too much of the code: reduce `logo_size` or `logo_padding`".into());
        }
        min_ver = qr.version + 1;
    }
}

/// `true` when the logo cutout damages at most 40 % of the ECC codewords of every block
/// (i.e. 80 % of the correction capacity, leaving headroom for print and scan noise).
fn logo_damage_ok(qr: &QrMatrix, opts: &QrRenderOptions) -> bool {
    let order = qr.data_module_order();
    let (blocks, ec_len) = qr.codeword_blocks();
    let mut damaged = vec![false; blocks.len()];
    for (bit, &(x, y)) in order.iter().enumerate() {
        let cw = bit / 8;
        if cw < damaged.len() && in_logo_cutout(qr.size, opts, x, y) {
            damaged[cw] = true;
        }
    }
    let nb = blocks.iter().copied().max().unwrap_or(0) + 1;
    let mut per_block = vec![0usize; nb];
    for (cw, &d) in damaged.iter().enumerate() {
        if d {
            per_block[blocks[cw]] += 1;
        }
    }
    per_block.iter().all(|&n| n * 10 <= ec_len * 4)
}

/// Logo cutout geometry in module units: (min, max, center, half-size).
fn logo_cutout(size: usize, opts: &QrRenderOptions) -> Option<(f64, f64, f64, f64)> {
    if !opts.has_logo {
        return None;
    }
    let frac = opts.logo_size.clamp(0.08, 0.32);
    let half = (size as f64 * frac) / 2.0 + opts.logo_padding.clamp(0.0, 3.0);
    let center = (size as f64) / 2.0;
    Some((center - half, center + half, center, half))
}

fn in_logo_cutout(size: usize, opts: &QrRenderOptions, x: usize, y: usize) -> bool {
    let Some((min_c, max_c, center, half)) = logo_cutout(size, opts) else { return false };
    let mx = x as f64 + 0.5;
    let my = y as f64 + 0.5;
    match opts.logo_shape {
        LogoShape::Circle => {
            let dx = mx - center;
            let dy = my - center;
            dx * dx + dy * dy <= half * half
        }
        LogoShape::Square | LogoShape::Rounded => mx >= min_c && mx <= max_c && my >= min_c && my <= max_c,
    }
}

pub fn matrix_to_svg(qr: &QrMatrix, opts: &QrRenderOptions) -> String {
    let qz = opts.quiet_zone;
    let total = qr.size + 2 * qz;
    let mut svg = String::with_capacity(4096);
    let _ = write!(
        svg,
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {total} {total}\" shape-rendering=\"geometricPrecision\">"
    );

    // Optional linear gradient definition
    let use_grad = opts.gradient.len() >= 2;
    if use_grad {
        let rad = opts.gradient_angle.to_radians();
        let (dx, dy) = (rad.cos(), rad.sin());
        let x1 = 50.0 - dx * 50.0;
        let y1 = 50.0 - dy * 50.0;
        let x2 = 50.0 + dx * 50.0;
        let y2 = 50.0 + dy * 50.0;
        let _ = write!(
            svg,
            "<defs><linearGradient id=\"g\" x1=\"{x1:.2}%\" y1=\"{y1:.2}%\" x2=\"{x2:.2}%\" y2=\"{y2:.2}%\">"
        );
        let n = (opts.gradient.len() - 1) as f64;
        for (i, c) in opts.gradient.iter().enumerate() {
            let off = (i as f64 / n) * 100.0;
            let _ = write!(svg, "<stop offset=\"{off:.2}%\" stop-color=\"{c}\"/>");
        }
        svg.push_str("</linearGradient></defs>");
    }

    // Background rect (omit if transparent)
    if !opts.background.eq_ignore_ascii_case("transparent") && !opts.background.eq_ignore_ascii_case("none") {
        let _ = write!(svg, "<rect width=\"{total}\" height=\"{total}\" fill=\"{}\"/>", opts.background);
    }

    let cutout = logo_cutout(qr.size, opts);
    let in_cutout = |x: usize, y: usize| in_logo_cutout(qr.size, opts, x, y);

    let data_fill = if use_grad { "url(#g)" } else { opts.color.as_str() };
    let eye_outer_fill = opts.eye_color.as_deref().unwrap_or(data_fill);
    let eye_inner_fill = opts.eye_dot_color.as_deref().or(opts.eye_color.as_deref()).unwrap_or(data_fill);

    // 1. Data modules (excluding 3 finder eyes and logo cutout)
    match opts.shape {
        ModuleShape::Square => {
            let mut path = String::with_capacity(qr.size * qr.size * 6);
            for y in 0..qr.size {
                let mut x = 0;
                while x < qr.size {
                    if !qr.is_finder(x, y) && !in_cutout(x, y) && qr.get(x, y) {
                        let start = x;
                        while x < qr.size && !qr.is_finder(x, y) && !in_cutout(x, y) && qr.get(x, y) {
                            x += 1;
                        }
                        let w = x - start;
                        let _ = write!(path, "M{},{}h{}v1h-{}z", start + qz, y + qz, w, w);
                    } else {
                        x += 1;
                    }
                }
            }
            if !path.is_empty() {
                let _ = write!(svg, "<path fill=\"{data_fill}\" d=\"{path}\"/>");
            }
        }
        ModuleShape::Rounded => {
            let _ = write!(svg, "<g fill=\"{data_fill}\">");
            for y in 0..qr.size {
                for x in 0..qr.size {
                    if !qr.is_finder(x, y) && !in_cutout(x, y) && qr.get(x, y) {
                        let _ = write!(
                            svg,
                            "<rect x=\"{:.2}\" y=\"{:.2}\" width=\"0.92\" height=\"0.92\" rx=\"0.30\"/>",
                            (x + qz) as f64 + 0.04,
                            (y + qz) as f64 + 0.04
                        );
                    }
                }
            }
            svg.push_str("</g>");
        }
        ModuleShape::Dots => {
            let _ = write!(svg, "<g fill=\"{data_fill}\">");
            for y in 0..qr.size {
                for x in 0..qr.size {
                    if !qr.is_finder(x, y) && !in_cutout(x, y) && qr.get(x, y) {
                        let _ = write!(
                            svg,
                            "<circle cx=\"{:.1}\" cy=\"{:.1}\" r=\"0.44\"/>",
                            (x + qz) as f64 + 0.5,
                            (y + qz) as f64 + 0.5
                        );
                    }
                }
            }
            svg.push_str("</g>");
        }
        ModuleShape::Classy => {
            let is_data_dark = |xi: isize, yi: isize| -> bool {
                if xi < 0 || yi < 0 || xi >= qr.size as isize || yi >= qr.size as isize {
                    return false;
                }
                let (ux, uy) = (xi as usize, yi as usize);
                !qr.is_finder(ux, uy) && !in_cutout(ux, uy) && qr.get(ux, uy)
            };
            let mut path = String::with_capacity(qr.size * qr.size * 12);
            for y in 0..qr.size {
                for x in 0..qr.size {
                    if !is_data_dark(x as isize, y as isize) {
                        continue;
                    }
                    let (xi, yi) = (x as isize, y as isize);
                    let up = is_data_dark(xi, yi - 1);
                    let dn = is_data_dark(xi, yi + 1);
                    let lf = is_data_dark(xi - 1, yi);
                    let rt = is_data_dark(xi + 1, yi);
                    let r_tl = if !up && !lf { 0.42 } else { 0.0 };
                    let r_tr = if !up && !rt { 0.42 } else { 0.0 };
                    let r_br = if !dn && !rt { 0.42 } else { 0.0 };
                    let r_bl = if !dn && !lf { 0.42 } else { 0.0 };
                    write_rounded_cell(&mut path, (x + qz) as f64, (y + qz) as f64, r_tl, r_tr, r_br, r_bl);
                }
            }
            if !path.is_empty() {
                let _ = write!(svg, "<path fill=\"{data_fill}\" d=\"{path}\"/>");
            }
        }
    }

    // 2. Three 7x7 finder eyes (top-left, top-right, bottom-left)
    let eye_origins = [(0, 0), (qr.size - 7, 0), (0, qr.size - 7)];
    for (ex, ey) in eye_origins {
        let ox = (ex + qz) as f64;
        let oy = (ey + qz) as f64;
        match opts.eye_style {
            EyeStyle::Square => {
                // Outer 7x7 ring (1-module thick via evenodd path)
                let _ = write!(
                    svg,
                    "<path fill=\"{eye_outer_fill}\" fill-rule=\"evenodd\" d=\"M{ox},{oy}h7v7h-7zM{},{}h5v5h-5z\"/>",
                    ox + 1.0,
                    oy + 1.0
                );
                let _ = write!(
                    svg,
                    "<rect x=\"{}\" y=\"{}\" width=\"3\" height=\"3\" fill=\"{eye_inner_fill}\"/>",
                    ox + 2.0,
                    oy + 2.0
                );
            }
            EyeStyle::Rounded => {
                let _ = write!(
                    svg,
                    "<rect x=\"{:.2}\" y=\"{:.2}\" width=\"6\" height=\"6\" rx=\"1.5\" fill=\"none\" stroke=\"{eye_outer_fill}\" stroke-width=\"1\"/>",
                    ox + 0.5,
                    oy + 0.5
                );
                let _ = write!(
                    svg,
                    "<rect x=\"{}\" y=\"{}\" width=\"3\" height=\"3\" rx=\"0.85\" fill=\"{eye_inner_fill}\"/>",
                    ox + 2.0,
                    oy + 2.0
                );
            }
            EyeStyle::Circle => {
                let _ = write!(
                    svg,
                    "<circle cx=\"{:.1}\" cy=\"{:.1}\" r=\"3\" fill=\"none\" stroke=\"{eye_outer_fill}\" stroke-width=\"1\"/>",
                    ox + 3.5,
                    oy + 3.5
                );
                let _ = write!(
                    svg,
                    "<circle cx=\"{:.1}\" cy=\"{:.1}\" r=\"1.5\" fill=\"{eye_inner_fill}\"/>",
                    ox + 3.5,
                    oy + 3.5
                );
            }
        }
    }

    // 3. Optional cutout backdrop behind centered logo
    if let Some((min_c, max_c, center, half)) = cutout {
        let bg = opts.logo_bg.as_deref().unwrap_or(if opts.background.eq_ignore_ascii_case("transparent") { "#ffffff" } else { opts.background.as_str() });
        if !bg.eq_ignore_ascii_case("transparent") && !bg.eq_ignore_ascii_case("none") {
            let x = min_c + qz as f64;
            let w = max_c - min_c;
            let cx = center + qz as f64;
            match opts.logo_shape {
                LogoShape::Square => {
                    let _ = write!(svg, "<rect x=\"{x:.2}\" y=\"{x:.2}\" width=\"{w:.2}\" height=\"{w:.2}\" fill=\"{bg}\"/>");
                }
                LogoShape::Rounded => {
                    let rx = (w * 0.18).min(1.5);
                    let _ = write!(svg, "<rect x=\"{x:.2}\" y=\"{x:.2}\" width=\"{w:.2}\" height=\"{w:.2}\" rx=\"{rx:.2}\" fill=\"{bg}\"/>");
                }
                LogoShape::Circle => {
                    let _ = write!(svg, "<circle cx=\"{cx:.2}\" cy=\"{cx:.2}\" r=\"{half:.2}\" fill=\"{bg}\"/>");
                }
            }
        }
    }

    svg.push_str("</svg>");
    svg
}

fn write_rounded_cell(out: &mut String, x: f64, y: f64, tl: f64, tr: f64, br: f64, bl: f64) {
    let x1 = x + 1.0;
    let y1 = y + 1.0;
    let _ = write!(out, "M{:.2},{:.2}", x + tl, y);
    let _ = write!(out, "L{:.2},{:.2}", x1 - tr, y);
    if tr > 0.0 {
        let _ = write!(out, "Q{:.2},{:.2} {:.2},{:.2}", x1, y, x1, y + tr);
    }
    let _ = write!(out, "L{:.2},{:.2}", x1, y1 - br);
    if br > 0.0 {
        let _ = write!(out, "Q{:.2},{:.2} {:.2},{:.2}", x1, y1, x1 - br, y1);
    }
    let _ = write!(out, "L{:.2},{:.2}", x + bl, y1);
    if bl > 0.0 {
        let _ = write!(out, "Q{:.2},{:.2} {:.2},{:.2}", x, y1, x, y1 - bl);
    }
    let _ = write!(out, "L{:.2},{:.2}", x, y + tl);
    if tl > 0.0 {
        let _ = write!(out, "Q{:.2},{:.2} {:.2},{:.2}", x, y, x + tl, y);
    }
    out.push('Z');
}

// ── Roundtrip QR Decoder & Verification Tests ────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    // Full ISO/IEC 18004 QR decoder (format BCH + unmask + deinterleave + Reed-Solomon error correction
    // via Berlekamp-Massey / Chien / Forney + bitstream decode) so tests verify `data in == data out`,
    // including recovery when center modules are erased by a logo cutout!

    fn gf_inv(a: u8) -> u8 {
        assert_ne!(a, 0);
        // a^254 in GF(256)
        let mut r = 1u8;
        let mut base = a;
        let mut exp = 254u8;
        while exp > 0 {
            if (exp & 1) != 0 {
                r = gf_mul(r, base);
            }
            base = gf_mul(base, base);
            exp >>= 1;
        }
        r
    }

    fn gf_pow(mut base: u8, mut exp: usize) -> u8 {
        let mut r = 1u8;
        while exp > 0 {
            if (exp & 1) != 0 {
                r = gf_mul(r, base);
            }
            base = gf_mul(base, base);
            exp >>= 1;
        }
        r
    }

    /// Correct up to `ec_len / 2` byte errors in `block` (data + ecc) using Berlekamp-Massey + Chien + Forney.
    fn rs_correct(block: &mut [u8], ec_len: usize) -> Result<(), String> {
        let n = block.len();
        // Syndromes S_i = eval(block, alpha^i) for i = 0..ec_len
        let mut syn = vec![0u8; ec_len];
        let mut has_err = false;
        for (i, s) in syn.iter_mut().enumerate() {
            let alpha_i = gf_pow(2, i);
            let mut v = 0u8;
            for &b in block.iter() {
                v = gf_mul(v, alpha_i) ^ b;
            }
            *s = v;
            if v != 0 {
                has_err = true;
            }
        }
        if !has_err {
            return Ok(());
        }

        // Berlekamp-Massey for error locator polynomial Lambda(x)
        let mut c = vec![1u8];
        let mut b_poly = vec![1u8];
        let mut l = 0usize;
        let mut m = 1usize;
        let mut b_val = 1u8;
        for step in 0..ec_len {
            let mut d = syn[step];
            for i in 1..=l {
                if i < c.len() {
                    d ^= gf_mul(c[i], syn[step - i]);
                }
            }
            if d == 0 {
                m += 1;
            } else {
                let t = c.clone();
                let coef = gf_mul(d, gf_inv(b_val));
                if c.len() < b_poly.len() + m {
                    c.resize(b_poly.len() + m, 0);
                }
                for (i, &bv) in b_poly.iter().enumerate() {
                    c[i + m] ^= gf_mul(coef, bv);
                }
                if 2 * l <= step {
                    l = step + 1 - l;
                    b_poly = t;
                    b_val = d;
                    m = 1;
                } else {
                    m += 1;
                }
            }
        }
        if l > ec_len / 2 {
            return Err(format!("uncorrectable RS errors (l={l}, max={})", ec_len / 2));
        }

        // Chien search for error positions
        let mut err_pos = vec![];
        for i in 0..n {
            let x_inv = gf_pow(2, (255 - i) % 255); // alpha^-i
            let mut eval = 0u8;
            let mut xp = 1u8;
            for &ci in &c {
                eval ^= gf_mul(ci, xp);
                xp = gf_mul(xp, x_inv);
            }
            if eval == 0 {
                err_pos.push(i); // power index from end (block[n - 1 - i])
            }
        }
        if err_pos.len() != l {
            return Err(format!("RS Chien root mismatch ({} != {l})", err_pos.len()));
        }

        // Error evaluator Omega(x) = (S(x) * Lambda(x)) mod x^ec_len
        let mut omega = vec![0u8; ec_len];
        for i in 0..ec_len {
            for j in 0..c.len() {
                if i + j < ec_len {
                    omega[i + j] ^= gf_mul(syn[i], c[j]);
                }
            }
        }

        // Forney algorithm for error magnitudes
        for &pos in &err_pos {
            let x_inv = gf_pow(2, (255 - pos) % 255);
            let x_val = gf_pow(2, pos);
            let mut om = 0u8;
            let mut xp = 1u8;
            for &ov in &omega {
                om ^= gf_mul(ov, xp);
                xp = gf_mul(xp, x_inv);
            }
            // Formal derivative Lambda'(x_inv) (only odd indices in GF(2^m))
            let mut deriv = 0u8;
            let mut xp = 1u8;
            let x_inv2 = gf_mul(x_inv, x_inv);
            let mut j = 1;
            while j < c.len() {
                deriv ^= gf_mul(c[j], xp);
                xp = gf_mul(xp, x_inv2);
                j += 2;
            }
            let mag = gf_mul(x_val, gf_mul(om, gf_inv(deriv)));
            block[n - 1 - pos] ^= mag;
        }
        Ok(())
    }

    fn decode_matrix(grid: &[bool], size: usize) -> Result<String, String> {
        let ver = ((size - 17) / 4) as u8;
        let get = |x: usize, y: usize| grid[y * size + x];

        // 1. Read format info (top-left) and find nearest valid 15-bit codeword
        let mut raw_fmt = 0u32;
        for i in 0..=5 {
            if get(8, i) { raw_fmt |= 1 << i; }
        }
        if get(8, 7) { raw_fmt |= 1 << 6; }
        if get(8, 8) { raw_fmt |= 1 << 7; }
        if get(7, 8) { raw_fmt |= 1 << 8; }
        for i in 9..15 {
            if get(14 - i, 8) { raw_fmt |= 1 << i; }
        }
        let mut best_fmt = 0u32;
        let mut best_dist = 16u32;
        for cand in 0u32..32 {
            let mut rem = cand;
            for _ in 0..10 {
                rem = (rem << 1) ^ ((rem >> 9) * 0x537);
            }
            let code = ((cand << 10) | rem) ^ 0x5412;
            let dist = (code ^ raw_fmt).count_ones();
            if dist < best_dist {
                best_dist = dist;
                best_fmt = cand;
            }
        }
        if best_dist > 3 {
            return Err("invalid format bits".into());
        }
        let ecc = match best_fmt >> 3 {
            1 => Ecc::Low,
            0 => Ecc::Medium,
            3 => Ecc::Quartile,
            2 => Ecc::High,
            _ => unreachable!(),
        };
        let mask = (best_fmt & 7) as u8;

        // 2. Build function-pattern map for this version
        let mut dummy = QrMatrix {
            version: ver,
            size,
            ecc,
            mask,
            modules: vec![false; size * size],
            is_function: vec![false; size * size],
        };
        dummy.draw_function_patterns();

        // 3. Unmask & read codewords in zigzag order
        let raw_codewords = num_raw_data_modules(ver) / 8;
        let mut cw = vec![0u8; raw_codewords];
        let mut bit_idx = 0usize;
        let mut right = (size as isize) - 1;
        while right >= 1 {
            if right == 6 {
                right = 5;
            }
            for vert in 0..size {
                let upward = ((right + 1) & 2) == 0;
                let y = if upward { size - 1 - vert } else { vert };
                for j in 0..2 {
                    let x = (right - j) as usize;
                    if !dummy.is_function[y * size + x] {
                        if bit_idx < raw_codewords * 8 {
                            let bit = get(x, y) ^ mask_bit(mask, x, y);
                            if bit {
                                cw[bit_idx >> 3] |= 1 << (7 - (bit_idx & 7));
                            }
                            bit_idx += 1;
                        }
                    }
                }
            }
            right -= 2;
        }

        // 4. De-interleave & Reed-Solomon error-correct every block
        let num_blocks = NUM_ERROR_CORRECTION_BLOCKS[ecc as usize][ver as usize] as usize;
        let ec_len = ECC_CODEWORDS_PER_BLOCK[ecc as usize][ver as usize] as usize;
        let num_short = num_blocks - (raw_codewords % num_blocks);
        let short_len = raw_codewords / num_blocks;
        let short_data = short_len - ec_len;

        let mut blocks: Vec<Vec<u8>> = (0..num_blocks)
            .map(|i| vec![0u8; short_len + usize::from(i >= num_short)])
            .collect();
        let mut k = 0usize;
        for i in 0..short_data {
            for b in &mut blocks {
                b[i] = cw[k];
                k += 1;
            }
        }
        for b in &mut blocks[num_short..] {
            b[short_data] = cw[k];
            k += 1;
        }
        for i in 0..ec_len {
            for (j, b) in blocks.iter_mut().enumerate() {
                let off = short_data + usize::from(j >= num_short) + i;
                b[off] = cw[k];
                k += 1;
            }
        }
        let mut data = vec![];
        for (j, b) in blocks.iter_mut().enumerate() {
            rs_correct(b, ec_len)?;
            let dlen = short_data + usize::from(j >= num_short);
            data.extend_from_slice(&b[..dlen]);
        }

        // 5. Decode bitstream segments
        let mut pos = 0usize;
        let read_bits = |pos: &mut usize, n: usize| -> u32 {
            let mut v = 0u32;
            for _ in 0..n {
                v <<= 1;
                if *pos < data.len() * 8 && ((data[*pos >> 3] >> (7 - (*pos & 7))) & 1) != 0 {
                    v |= 1;
                }
                *pos += 1;
            }
            v
        };
        let mut out_bytes = vec![];
        loop {
            if pos + 4 > data.len() * 8 {
                break;
            }
            let mode = read_bits(&mut pos, 4);
            match mode {
                0b0000 => break, // Terminator
                0b0111 => {
                    let _eci = read_bits(&mut pos, 8);
                }
                0b0001 => {
                    let count = read_bits(&mut pos, count_bits(Mode::Numeric, ver)) as usize;
                    let mut rem = count;
                    while rem >= 3 {
                        let v = read_bits(&mut pos, 10);
                        out_bytes.extend_from_slice(format!("{v:03}").as_bytes());
                        rem -= 3;
                    }
                    if rem == 2 {
                        let v = read_bits(&mut pos, 7);
                        out_bytes.extend_from_slice(format!("{v:02}").as_bytes());
                    } else if rem == 1 {
                        let v = read_bits(&mut pos, 4);
                        out_bytes.extend_from_slice(format!("{v:01}").as_bytes());
                    }
                }
                0b0010 => {
                    let count = read_bits(&mut pos, count_bits(Mode::Alphanumeric, ver)) as usize;
                    let mut rem = count;
                    while rem >= 2 {
                        let v = read_bits(&mut pos, 11) as usize;
                        out_bytes.push(ALPHANUM[v / 45]);
                        out_bytes.push(ALPHANUM[v % 45]);
                        rem -= 2;
                    }
                    if rem == 1 {
                        let v = read_bits(&mut pos, 6) as usize;
                        out_bytes.push(ALPHANUM[v]);
                    }
                }
                0b0100 => {
                    let count = read_bits(&mut pos, count_bits(Mode::Byte, ver)) as usize;
                    for _ in 0..count {
                        out_bytes.push(read_bits(&mut pos, 8) as u8);
                    }
                }
                other => return Err(format!("unsupported mode {other:#06b}")),
            }
        }
        String::from_utf8(out_bytes).map_err(|e| e.to_string())
    }

    #[test]
    fn qr_roundtrip_all_modes_ecc_and_versions() {
        let samples = [
            "1234567890",                                         // Numeric
            "HELLO WORLD 2026",                                   // Alphanumeric
            "https://papyros.dev/docs?a=1&b=2",                   // Byte URL
            "Grüße aus München — 123,45 € 🧾",                     // UTF-8 Umlauts + Emoji
            "BCD\n002\n1\nSCT\nCOBADEFFXXX\nMuster GmbH\nDE89370400440532013000\nEUR123.45\n\n\nRechnung 2026-001", // GiroCode
            &"A".repeat(250),                                     // Larger version (V7+ with version bits!)
            &"papyros-test-data-".repeat(40),                     // Multi-block RS interleaving (V15+)
        ];
        for sample in samples {
            for ecc in [Ecc::Low, Ecc::Medium, Ecc::Quartile, Ecc::High] {
                let qr = QrMatrix::encode_with(sample, ecc, 1, !sample.is_ascii()).unwrap();
                let decoded = decode_matrix(&qr.modules, qr.size)
                    .unwrap_or_else(|e| panic!("decode failed for len={}, ecc={ecc:?}, ver={}: {e}", sample.len(), qr.version));
                assert_eq!(decoded, sample, "roundtrip mismatch for ecc={ecc:?}, ver={}", qr.version);
            }
        }
    }

    #[test]
    fn qr_roundtrip_survives_center_logo_cutout_under_ecc_high() {
        let payload = "https://papyros.dev/rechnungen/2026-0042";
        let qr = QrMatrix::encode_with(payload, Ecc::High, 1, false).unwrap();
        // Simulate erasing the center 22% logo cutout (+ 1 module padding) to white!
        let mut damaged = qr.modules.clone();
        let half = (qr.size as f64 * 0.22) / 2.0 + 1.0;
        let center = (qr.size as f64) / 2.0;
        let mut erased = 0usize;
        for y in 0..qr.size {
            for x in 0..qr.size {
                let mx = x as f64 + 0.5;
                let my = y as f64 + 0.5;
                if (mx - center).abs() <= half && (my - center).abs() <= half {
                    if damaged[y * qr.size + x] {
                        erased += 1;
                    }
                    damaged[y * qr.size + x] = false;
                }
            }
        }
        assert!(erased > 0, "cutout should actually erase dark modules");
        let decoded = decode_matrix(&damaged, qr.size).expect("ECC H must recover center logo cutout");
        assert_eq!(decoded, payload);
    }

    #[test]
    fn qr_svg_styles_gradients_eyes_and_logo_cutout() {
        let opts = QrRenderOptions {
            ecc: Ecc::High,
            gradient: vec!["#f59e0b".into(), "#1d4e89".into()],
            gradient_angle: 45.0,
            eye_color: Some("#1d4e89".into()),
            eye_dot_color: Some("#f59e0b".into()),
            shape: ModuleShape::Dots,
            eye_style: EyeStyle::Rounded,
            has_logo: true,
            logo_shape: LogoShape::Circle,
            ..Default::default()
        };
        let svg = render_svg("https://papyros.dev", &opts).unwrap();
        assert!(svg.contains("<linearGradient id=\"g\""), "{svg}");
        assert!(svg.contains("#f59e0b") && svg.contains("#1d4e89"), "{svg}");
        assert!(svg.contains("<circle "), "{svg}");
        assert!(svg.contains("fill=\"url(#g)\""), "{svg}");
    }

    /// Parse a rendered QR SVG back into a `size x size` dark-module matrix so the
    /// Reed-Solomon decoder verifies the actual emitted SVG geometry (`data in == data out`).
    fn scan_svg_to_matrix(svg: &str, qz: usize) -> (Vec<bool>, usize) {
        let vb_start = svg.find("viewBox=\"0 0 ").expect("viewBox") + "viewBox=\"0 0 ".len();
        let vb_end = svg[vb_start..].find('"').unwrap() + vb_start;
        let total: usize = svg[vb_start..vb_end].split_whitespace().next().unwrap().parse().unwrap();
        let size = total - 2 * qz;
        let mut grid = vec![false; size * size];
        let mut set_cell = |x: usize, y: usize| {
            if x < size && y < size {
                grid[y * size + x] = true;
            }
        };

        // 1. Parse run-length Square data path: `M<x>,<y>h<w>v1h-<w>z`
        let mut rest = svg;
        while let Some(p) = rest.find("d=\"") {
            let d_start = p + 3;
            let d_end = rest[d_start..].find('"').unwrap() + d_start;
            let d = &rest[d_start..d_end];
            if d.contains("v1h-") {
                for seg in d.split('M').skip(1) {
                    let (xy, tail) = seg.split_once('h').unwrap();
                    let (xs, ys) = xy.split_once(',').unwrap();
                    let w_str = tail.split('v').next().unwrap();
                    let x0: usize = xs.parse().unwrap();
                    let y0: usize = ys.parse().unwrap();
                    let w: usize = w_str.parse().unwrap();
                    if x0 >= qz && y0 >= qz {
                        for dx in 0..w {
                            set_cell(x0 - qz + dx, y0 - qz);
                        }
                    }
                }
            } else if d.contains("h7v7h-7z") {
                // Square finder outer ring
                let seg = d.split('M').nth(1).unwrap();
                let (xy, _) = seg.split_once('h').unwrap();
                let (xs, ys) = xy.split_once(',').unwrap();
                let ox: usize = xs.parse::<f64>().unwrap().round() as usize;
                let oy: usize = ys.parse::<f64>().unwrap().round() as usize;
                for dy in 0..7 {
                    for dx in 0..7 {
                        if dy == 0 || dy == 6 || dx == 0 || dx == 6 {
                            set_cell(ox - qz + dx, oy - qz + dy);
                        }
                    }
                }
            }
            rest = &rest[d_end + 1..];
        }

        // Helper to extract an attribute value inside a single tag slice
        let attr_f64 = |tag: &str, name: &str| -> Option<f64> {
            let pat = format!("{name}=\"");
            let s = tag.find(&pat)? + pat.len();
            let e = tag[s..].find('"')? + s;
            tag[s..e].parse().ok()
        };

        // 2. Parse <rect .../> (Rounded data cells, Square/Rounded finder eyes)
        let mut r = svg;
        while let Some(pos) = r.find("<rect ") {
            let end = r[pos..].find("/>").unwrap() + pos;
            let tag = &r[pos..end];
            if let (Some(x), Some(y), Some(w)) = (attr_f64(tag, "x"), attr_f64(tag, "y"), attr_f64(tag, "width")) {
                if (w - 0.92).abs() < 0.01 {
                    let gx = (x - qz as f64).floor() as usize;
                    let gy = (y - qz as f64).floor() as usize;
                    set_cell(gx, gy);
                } else if (w - 3.0).abs() < 0.01 {
                    let ox = (x - qz as f64).round() as usize;
                    let oy = (y - qz as f64).round() as usize;
                    for dy in 0..3 {
                        for dx in 0..3 {
                            set_cell(ox + dx, oy + dy);
                        }
                    }
                } else if (w - 6.0).abs() < 0.01 && tag.contains("fill=\"none\"") {
                    let ox = (x - 0.5 - qz as f64).round() as usize;
                    let oy = (y - 0.5 - qz as f64).round() as usize;
                    for dy in 0..7 {
                        for dx in 0..7 {
                            if dy == 0 || dy == 6 || dx == 0 || dx == 6 {
                                set_cell(ox + dx, oy + dy);
                            }
                        }
                    }
                }
            }
            r = &r[end + 2..];
        }

        // 3. Parse <circle .../> (Dots data cells & Circle finder eyes)
        let mut c = svg;
        while let Some(pos) = c.find("<circle ") {
            let end = c[pos..].find("/>").unwrap() + pos;
            let tag = &c[pos..end];
            if let (Some(cx), Some(cy), Some(rad)) = (attr_f64(tag, "cx"), attr_f64(tag, "cy"), attr_f64(tag, "r")) {
                if (rad - 0.44).abs() < 0.01 {
                    let gx = (cx - 0.5 - qz as f64).round() as usize;
                    let gy = (cy - 0.5 - qz as f64).round() as usize;
                    set_cell(gx, gy);
                } else if (rad - 3.0).abs() < 0.01 && tag.contains("fill=\"none\"") {
                    let ox = (cx - 3.5 - qz as f64).round() as usize;
                    let oy = (cy - 3.5 - qz as f64).round() as usize;
                    for dy in 0..7 {
                        for dx in 0..7 {
                            if dy == 0 || dy == 6 || dx == 0 || dx == 6 {
                                set_cell(ox + dx, oy + dy);
                            }
                        }
                    }
                } else if (rad - 1.5).abs() < 0.01 {
                    let ox = (cx - 1.5 - qz as f64).round() as usize;
                    let oy = (cy - 1.5 - qz as f64).round() as usize;
                    for dy in 0..3 {
                        for dx in 0..3 {
                            set_cell(ox + dx, oy + dy);
                        }
                    }
                }
            }
            c = &c[end + 2..];
        }

        (grid, size)
    }

    #[test]
    fn qr_svg_scan_roundtrip_styles_gradient_and_logo_cutout() {
        let cases = [
            (
                "https://papyros.dev/docs/qr",
                QrRenderOptions::default(),
            ),
            (
                "BCD\n002\n1\nSCT\nCOBADEFFXXX\nMuster GmbH\nDE89370400440532013000\nEUR49.90\n\n\nRG-2026-007",
                QrRenderOptions {
                    ecc: Ecc::Medium,
                    gradient: vec!["#f59e0b".into(), "#1d4e89".into()],
                    gradient_angle: 45.0,
                    shape: ModuleShape::Rounded,
                    eye_style: EyeStyle::Rounded,
                    ..Default::default()
                },
            ),
            (
                "WIFI:T:WPA;S:PapyrosOffice;P:s3cr3t!;;",
                QrRenderOptions {
                    ecc: Ecc::High,
                    gradient: vec!["#eab308".into(), "#2563eb".into()],
                    eye_color: Some("#1e3a8a".into()),
                    eye_dot_color: Some("#f59e0b".into()),
                    shape: ModuleShape::Dots,
                    eye_style: EyeStyle::Circle,
                    has_logo: true,
                    logo_size: 0.22,
                    logo_padding: 1.0,
                    logo_shape: LogoShape::Circle,
                    ..Default::default()
                },
            ),
        ];

        for (payload, opts) in cases {
            let svg = render_svg(payload, &opts).expect("render_svg");
            let (scanned, size) = scan_svg_to_matrix(&svg, opts.quiet_zone);
            let decoded = decode_matrix(&scanned, size)
                .unwrap_or_else(|e| panic!("SVG scan decode failed for shape={:?}, logo={}: {e}", opts.shape, opts.has_logo));
            assert_eq!(decoded, payload, "SVG scan roundtrip mismatch for shape={:?}", opts.shape);
        }
    }
}
