//! QR Code (ISO/IEC 18004): versions 1 to 40 with error correction L, M, Q or H. The text goes
//! in numeric, alphanumeric or byte (UTF-8) segments, mixed only when that makes the code
//! smaller, and of the eight masks the one with the lowest penalty is kept.

use super::Symbol;

/// How much of the code may be damaged and still read: about 7 % (L), 15 % (M), 25 % (Q) or
/// 30 % (H) of its codewords.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum QrEcc {
    L,
    #[default]
    M,
    Q,
    H,
}

impl QrEcc {
    /// Row in the block tables.
    fn row(self) -> usize {
        match self {
            QrEcc::L => 0,
            QrEcc::M => 1,
            QrEcc::Q => 2,
            QrEcc::H => 3,
        }
    }

    /// The level's two bits in the format information (they don't follow L, M, Q, H order).
    fn format_bits(self) -> u32 {
        match self {
            QrEcc::L => 0b01,
            QrEcc::M => 0b00,
            QrEcc::Q => 0b11,
            QrEcc::H => 0b10,
        }
    }
}

/// Error correction codewords in each block, by level (L, M, Q, H) and version 1 to 40.
#[rustfmt::skip]
const EC_PER_BLOCK: [[u8; 40]; 4] = [
    [7, 10, 15, 20, 26, 18, 20, 24, 30, 18, 20, 24, 26, 30, 22, 24, 28, 30, 28, 28,
     28, 28, 30, 30, 26, 28, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30],
    [10, 16, 26, 18, 24, 16, 18, 22, 22, 26, 30, 22, 22, 24, 24, 28, 28, 26, 26, 26,
     26, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28],
    [13, 22, 18, 26, 18, 24, 18, 22, 20, 24, 28, 26, 24, 20, 30, 24, 28, 28, 26, 30,
     28, 30, 30, 30, 30, 28, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30],
    [17, 28, 22, 16, 22, 28, 26, 26, 24, 28, 24, 28, 22, 24, 24, 30, 28, 28, 26, 28,
     30, 24, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30],
];

/// Error correction blocks, by level and version. When the data codewords don't divide
/// evenly, the last blocks take one more.
#[rustfmt::skip]
const BLOCKS: [[u8; 40]; 4] = [
    [1, 1, 1, 1, 1, 2, 2, 2, 2, 4, 4, 4, 4, 4, 6, 6, 6, 6, 7, 8,
     8, 9, 9, 10, 12, 12, 12, 13, 14, 15, 16, 17, 18, 19, 19, 20, 21, 22, 24, 25],
    [1, 1, 1, 2, 2, 4, 4, 4, 5, 5, 5, 8, 9, 9, 10, 10, 11, 13, 14, 16,
     17, 17, 18, 20, 21, 23, 25, 26, 28, 29, 31, 33, 35, 37, 38, 40, 43, 45, 47, 49],
    [1, 1, 2, 2, 4, 4, 6, 6, 8, 8, 8, 10, 12, 16, 12, 17, 16, 18, 21, 20,
     23, 23, 25, 27, 29, 34, 34, 35, 38, 40, 43, 45, 48, 51, 53, 56, 59, 62, 65, 68],
    [1, 1, 2, 4, 4, 4, 5, 6, 8, 8, 11, 11, 16, 16, 18, 16, 19, 21, 25, 25,
     25, 34, 30, 32, 35, 37, 40, 42, 45, 48, 51, 54, 57, 60, 63, 66, 70, 74, 77, 81],
];

/// Rows (and columns) of the alignment pattern centres, by version.
#[rustfmt::skip]
const ALIGNMENT: [&[u8]; 40] = [
    &[], &[6, 18], &[6, 22], &[6, 26], &[6, 30], &[6, 34],
    &[6, 22, 38], &[6, 24, 42], &[6, 26, 46], &[6, 28, 50], &[6, 30, 54], &[6, 32, 58],
    &[6, 34, 62], &[6, 26, 46, 66], &[6, 26, 48, 70], &[6, 26, 50, 74], &[6, 30, 54, 78],
    &[6, 30, 56, 82], &[6, 30, 58, 86], &[6, 34, 62, 90], &[6, 28, 50, 72, 94],
    &[6, 26, 50, 74, 98], &[6, 30, 54, 78, 102], &[6, 28, 54, 80, 106], &[6, 32, 58, 84, 110],
    &[6, 30, 58, 86, 114], &[6, 34, 62, 90, 118], &[6, 26, 50, 74, 98, 122],
    &[6, 30, 54, 78, 102, 126], &[6, 26, 52, 78, 104, 130], &[6, 30, 56, 82, 108, 134],
    &[6, 34, 60, 86, 112, 138], &[6, 30, 58, 86, 114, 142], &[6, 34, 62, 90, 118, 146],
    &[6, 30, 54, 78, 102, 126, 150], &[6, 24, 50, 76, 102, 128, 154],
    &[6, 28, 54, 80, 106, 132, 158], &[6, 32, 58, 84, 110, 136, 162],
    &[6, 26, 54, 82, 110, 138, 166], &[6, 30, 58, 86, 114, 142, 170],
];

/// Makes a QR Code of `data` with error correction `ecc`, in the smallest version from
/// `min_version` (0 or 1: no minimum) to 40 that holds it.
pub fn qr(data: &str, ecc: QrEcc, min_version: u8) -> Result<Symbol, String> {
    if data.is_empty() {
        return Err("Escribe los datos del código QR.".to_string());
    }
    // One segment in the most compact mode that takes every character; where that doesn't fit
    // a version, the cheapest mixed split (the count fields differ in versions 1-9, 10-26 and
    // 27-40, so each band has its own).
    let whole = [Segment::whole(data)];
    let splits = [split(data, 0), split(data, 1), split(data, 2)];
    let (version, segments) = (usize::from(min_version.clamp(1, 40))..=40)
        .find_map(|version| {
            let room = 8 * data_capacity(version, ecc);
            let band = band(version);
            [&whole[..], &splits[band][..]]
                .into_iter()
                .find(|segments| fits(segments, band, room))
                .map(|segments| (version, segments))
        })
        .ok_or_else(|| too_long(ecc))?;

    let (blocks, ec_len) = block_layout(version, ecc);
    let data = data_codewords(segments, band(version), data_capacity(version, ecc));
    let mut grid = Grid::new(version);
    grid.place(&interleave(&data, blocks, ec_len));
    let best = (0..8).map(|mask| grid.masked(mask, ecc)).min_by_key(Grid::penalty).expect("eight masks");
    Ok(Symbol::Matrix { w: best.size, h: best.size, dark: best.dark, row_h: 1.0 })
}

/// The message when not even version 40 holds the data; the byte counts are version 40's
/// data codewords less a byte segment's 20 header bits.
fn too_long(ecc: QrEcc) -> String {
    let (level, most) = match ecc {
        QrEcc::L => ("L", "2.953"),
        QrEcc::M => ("M", "2.331"),
        QrEcc::Q => ("Q", "1.663"),
        QrEcc::H => ("H", "1.273"),
    };
    let with_l = if ecc == QrEcc::L { "" } else { "; con L, 2.953" };
    format!("Los datos no caben en un código QR (máximo {most} bytes con corrección {level}{with_l}).")
}

/// Versions 1-9, 10-26 and 27-40 (bands 0, 1, 2) have different character count lengths.
fn band(version: usize) -> usize {
    match version {
        1..=9 => 0,
        10..=26 => 1,
        _ => 2,
    }
}

/// Error correction blocks and codewords per block.
fn block_layout(version: usize, ecc: QrEcc) -> (usize, usize) {
    let (row, col) = (ecc.row(), version - 1);
    (usize::from(BLOCKS[row][col]), usize::from(EC_PER_BLOCK[row][col]))
}

/// Data codewords a version holds at a level: every codeword the free modules take, less
/// the error correction.
fn data_capacity(version: usize, ecc: QrEcc) -> usize {
    let (blocks, ec_len) = block_layout(version, ecc);
    Grid::new(version).free_modules() / 8 - blocks * ec_len
}

/// How a run of characters is written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    /// Digits, three to 10 bits.
    Numeric,
    /// The 45 characters of `ALPHANUMERIC`, two to 11 bits.
    Alphanumeric,
    /// Anything, as its UTF-8 bytes.
    Byte,
}

/// Alphanumeric mode's characters, in value order.
const ALPHANUMERIC: &str = "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ $%*+-./:";

const MODES: [Mode; 3] = [Mode::Numeric, Mode::Alphanumeric, Mode::Byte];

impl Mode {
    fn holds(self, c: char) -> bool {
        match self {
            Mode::Numeric => c.is_ascii_digit(),
            Mode::Alphanumeric => ALPHANUMERIC.contains(c),
            Mode::Byte => true,
        }
    }

    /// Characters written together (digits in threes, alphanumerics in pairs).
    fn group(self) -> usize {
        match self {
            Mode::Numeric => 3,
            Mode::Alphanumeric => 2,
            Mode::Byte => 1,
        }
    }

    /// Bits `c` adds when `done` characters of its group are already written: a group of
    /// one, two or three digits takes 4, 7 or 10 bits, one or two alphanumerics 6 or 11.
    fn char_bits(self, done: usize, c: char) -> usize {
        match self {
            Mode::Numeric => [4, 3, 3][done],
            Mode::Alphanumeric => [6, 5][done],
            Mode::Byte => 8 * c.len_utf8(),
        }
    }

    fn indicator(self) -> u32 {
        match self {
            Mode::Numeric => 0b0001,
            Mode::Alphanumeric => 0b0010,
            Mode::Byte => 0b0100,
        }
    }

    /// Length of the character count field in a band of versions.
    fn count_bits(self, band: usize) -> usize {
        match self {
            Mode::Numeric => [10, 12, 14][band],
            Mode::Alphanumeric => [9, 11, 13][band],
            Mode::Byte => [8, 16, 16][band],
        }
    }
}

/// Part of the text in one mode. Numeric and alphanumeric characters are ASCII, so the
/// character count is always the text's length in bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Segment<'a> {
    mode: Mode,
    text: &'a str,
}

impl<'a> Segment<'a> {
    /// All of `text` in the most compact mode that takes every character.
    fn whole(text: &'a str) -> Segment<'a> {
        let mode = MODES.into_iter().find(|m| text.chars().all(|c| m.holds(c))).unwrap_or(Mode::Byte);
        Segment { mode, text }
    }

    /// Bits in the code: mode indicator, character count and data.
    fn bits(&self, band: usize) -> usize {
        let n = self.text.len();
        let data = match self.mode {
            Mode::Numeric => n / 3 * 10 + [0, 4, 7][n % 3],
            Mode::Alphanumeric => n / 2 * 11 + n % 2 * 6,
            Mode::Byte => n * 8,
        };
        4 + self.mode.count_bits(band) + data
    }

    fn write(&self, bits: &mut Vec<bool>, band: usize) {
        push_bits(bits, self.mode.indicator(), 4);
        push_bits(bits, self.text.len() as u32, self.mode.count_bits(band));
        let bytes = self.text.as_bytes();
        match self.mode {
            Mode::Numeric => {
                for group in bytes.chunks(3) {
                    let value = group.iter().fold(0, |v, &d| v * 10 + u32::from(d - b'0'));
                    push_bits(bits, value, [0, 4, 7, 10][group.len()]);
                }
            }
            Mode::Alphanumeric => {
                for pair in bytes.chunks(2) {
                    let value = pair
                        .iter()
                        .fold(0, |v, &c| v * 45 + ALPHANUMERIC.find(char::from(c)).unwrap_or(0) as u32);
                    push_bits(bits, value, if pair.len() == 2 { 11 } else { 6 });
                }
            }
            Mode::Byte => bytes.iter().for_each(|&b| push_bits(bits, u32::from(b), 8)),
        }
    }
}

/// Whether the segments fit in `room` bits with every count within its field.
fn fits(segments: &[Segment], band: usize, room: usize) -> bool {
    segments.iter().all(|s| s.text.len() < 1 << s.mode.count_bits(band))
        && segments.iter().map(|s| s.bits(band)).sum::<usize>() <= room
}

/// The split of `data` into segments with the fewest bits for a band of versions: a shortest
/// path over the characters whose states are a mode and how many characters of its current
/// group are written, so the cost of every group is exact.
fn split(data: &str, band: usize) -> Vec<Segment<'_>> {
    // State = mode index * 3 + characters into the group (0 for byte mode).
    const STATES: usize = 9;
    let chars: Vec<(usize, char)> = data.char_indices().collect();
    let mut cost = vec![[usize::MAX; STATES]; chars.len()];
    let mut from = vec![[0; STATES]; chars.len()];
    for (i, &(_, c)) in chars.iter().enumerate() {
        // The states the previous character can be in (none before the first one).
        let previous: Vec<(Option<usize>, usize)> = match i {
            0 => vec![(None, 0)],
            _ => (0..STATES)
                .filter(|&s| cost[i - 1][s] != usize::MAX)
                .map(|s| (Some(s), cost[i - 1][s]))
                .collect(),
        };
        for (prev, before) in previous {
            for (m, mode) in MODES.into_iter().enumerate() {
                if !mode.holds(c) {
                    continue;
                }
                // Carry on in the same mode, or start a segment with its header.
                let (state, added) = match prev {
                    Some(p) if p / 3 == m => {
                        let done = p % 3;
                        (m * 3 + (done + 1) % mode.group(), mode.char_bits(done, c))
                    }
                    _ => (m * 3 + 1 % mode.group(), 4 + mode.count_bits(band) + mode.char_bits(0, c)),
                };
                if before + added < cost[i][state] {
                    cost[i][state] = before + added;
                    from[i][state] = prev.unwrap_or(0);
                }
            }
        }
    }
    // Walk back from the cheapest end, then join each run of one mode into a segment.
    let last = chars.len() - 1;
    let mut state = (0..STATES).min_by_key(|&s| cost[last][s]).unwrap_or(0);
    let mut modes = vec![Mode::Byte; chars.len()];
    for (mode, back) in modes.iter_mut().zip(&from).rev() {
        *mode = MODES[state / 3];
        state = back[state];
    }
    let mut segments: Vec<Segment> = Vec::new();
    let mut start = 0;
    for i in 1..=chars.len() {
        if i == chars.len() || modes[i] != modes[start] {
            let end = chars.get(i).map_or(data.len(), |&(at, _)| at);
            segments.push(Segment { mode: modes[start], text: &data[chars[start].0..end] });
            start = i;
        }
    }
    segments
}

/// Appends the `len` low bits of `value`, most significant first.
fn push_bits(bits: &mut Vec<bool>, value: u32, len: usize) {
    bits.extend((0..len).rev().map(|i| (value >> i) & 1 == 1));
}

/// The data codewords: the segments, a terminator of up to four zeros, zeros to the byte
/// boundary, then the pad bytes 0xEC and 0x11 by turns up to `capacity`.
fn data_codewords(segments: &[Segment], band: usize, capacity: usize) -> Vec<u8> {
    let mut bits = Vec::with_capacity(capacity * 8);
    for segment in segments {
        segment.write(&mut bits, band);
    }
    let terminator = (capacity * 8 - bits.len()).min(4);
    bits.resize(bits.len() + terminator, false);
    bits.resize(bits.len().div_ceil(8) * 8, false);
    let mut bytes: Vec<u8> =
        bits.chunks(8).map(|byte| byte.iter().fold(0, |b, &bit| b << 1 | u8::from(bit))).collect();
    let missing = capacity - bytes.len();
    bytes.extend([0xEC, 0x11].into_iter().cycle().take(missing));
    bytes
}

/// Splits the data into its blocks (the later ones one codeword longer when they don't divide
/// evenly), adds each block's Reed-Solomon codewords and interleaves them: the first codeword
/// of every block, then the second..., then the error correction the same way.
fn interleave(data: &[u8], blocks: usize, ec_len: usize) -> Vec<u8> {
    let gf = Gf::new();
    let generator = gf.generator(ec_len);
    let short = data.len() / blocks;
    let longer_from = blocks - data.len() % blocks;
    let mut rest = data;
    let parts: Vec<&[u8]> = (0..blocks)
        .map(|b| {
            let (part, tail) = rest.split_at(short + usize::from(b >= longer_from));
            rest = tail;
            part
        })
        .collect();
    let ecs: Vec<Vec<u8>> = parts.iter().map(|part| gf.remainder(part, &generator)).collect();
    let mut out = Vec::with_capacity(data.len() + blocks * ec_len);
    for i in 0..=short {
        out.extend(parts.iter().filter_map(|part| part.get(i)));
    }
    for i in 0..ec_len {
        out.extend(ecs.iter().map(|ec| ec[i]));
    }
    out
}

/// Arithmetic in GF(256) modulo x⁸ + x⁴ + x³ + x² + 1 (0x11D), the field of QR's
/// Reed-Solomon codes.
struct Gf {
    exp: [u8; 255],
    log: [u8; 256],
}

impl Gf {
    fn new() -> Gf {
        let mut gf = Gf { exp: [0; 255], log: [0; 256] };
        let mut x = 1u16;
        for (i, exp) in gf.exp.iter_mut().enumerate() {
            *exp = x as u8;
            gf.log[usize::from(x)] = i as u8;
            x <<= 1;
            if x & 0x100 != 0 {
                x ^= 0x11D;
            }
        }
        gf
    }

    fn mul(&self, a: u8, b: u8) -> u8 {
        if a == 0 || b == 0 {
            return 0;
        }
        let log = |x: u8| usize::from(self.log[usize::from(x)]);
        self.exp[(log(a) + log(b)) % 255]
    }

    /// The generator polynomial (x − α⁰)(x − α¹)…(x − αⁿ⁻¹), highest power first, without its
    /// leading 1.
    fn generator(&self, n: usize) -> Vec<u8> {
        let mut poly = vec![1u8];
        for &root in &self.exp[..n] {
            let mut next = vec![0u8; poly.len() + 1];
            for (j, &c) in poly.iter().enumerate() {
                next[j] ^= c;
                next[j + 1] ^= self.mul(c, root);
            }
            poly = next;
        }
        poly.remove(0);
        poly
    }

    /// The error correction codewords: the remainder of data · xⁿ divided by the generator.
    fn remainder(&self, data: &[u8], generator: &[u8]) -> Vec<u8> {
        let mut rem = vec![0u8; generator.len()];
        for &d in data {
            let factor = d ^ rem[0];
            rem.rotate_left(1);
            rem[generator.len() - 1] = 0;
            for (r, &g) in rem.iter_mut().zip(generator) {
                *r ^= self.mul(g, factor);
            }
        }
        rem
    }
}

/// The 15 format bits: level and mask, a BCH(15,5) code over them (generator 0x537), and the
/// fixed mask 0x5412 so they're never all light.
fn format_bits(ecc: QrEcc, mask: usize) -> u32 {
    let data = (ecc.format_bits() << 3) | mask as u32;
    let mut rem = data << 10;
    for bit in (10..15).rev() {
        if rem & (1 << bit) != 0 {
            rem ^= 0x537 << (bit - 10);
        }
    }
    ((data << 10) | rem) ^ 0x5412
}

/// The 18 version bits of versions 7 and up: the version and a BCH(18,6) code over it
/// (generator 0x1F25).
fn version_bits(version: usize) -> u32 {
    let data = version as u32;
    let mut rem = data << 12;
    for bit in (12..18).rev() {
        if rem & (1 << bit) != 0 {
            rem ^= 0x1F25 << (bit - 12);
        }
    }
    (data << 12) | rem
}

/// Whether mask `mask` flips the module in column `x`, row `y`.
fn flips(mask: usize, x: usize, y: usize) -> bool {
    match mask {
        0 => (x + y) % 2 == 0,
        1 => y % 2 == 0,
        2 => x % 3 == 0,
        3 => (x + y) % 3 == 0,
        4 => (y / 2 + x / 3) % 2 == 0,
        5 => (x * y) % 2 + (x * y) % 3 == 0,
        6 => ((x * y) % 2 + (x * y) % 3) % 2 == 0,
        _ => ((x + y) % 2 + (x * y) % 3) % 2 == 0,
    }
}

/// A symbol being built, row by row.
#[derive(Clone)]
struct Grid {
    size: usize,
    dark: Vec<bool>,
    /// Finder, separator, timing, alignment, format and version modules: data and masks leave
    /// them alone.
    fixed: Vec<bool>,
}

impl Grid {
    /// A symbol of `version` with its function patterns drawn and the format area reserved.
    fn new(version: usize) -> Grid {
        let size = 17 + 4 * version;
        let mut grid = Grid { size, dark: vec![false; size * size], fixed: vec![false; size * size] };
        // Finder patterns (rings of 7, 5 and 3 modules) with a light separator, in three corners.
        for (cx, cy) in [(3, 3), (size - 4, 3), (3, size - 4)] {
            for y in cy.saturating_sub(4)..(cy + 5).min(size) {
                for x in cx.saturating_sub(4)..(cx + 5).min(size) {
                    let ring = x.abs_diff(cx).max(y.abs_diff(cy));
                    grid.set(x, y, ring != 2 && ring != 4);
                }
            }
        }
        // Alignment patterns (rings of 5, 3 and 1) on the grid of centres, except where they
        // would cover a finder.
        let centres = ALIGNMENT[version - 1];
        for &cy in centres {
            for &cx in centres {
                let (cx, cy) = (usize::from(cx), usize::from(cy));
                let area = |y: usize| (y * size + cx - 2)..=(y * size + cx + 2);
                if (cy - 2..=cy + 2).any(|y| grid.fixed[area(y)].contains(&true)) {
                    continue;
                }
                for y in cy - 2..=cy + 2 {
                    for x in cx - 2..=cx + 2 {
                        grid.set(x, y, x.abs_diff(cx).max(y.abs_diff(cy)) != 1);
                    }
                }
            }
        }
        // Timing patterns between the finders, along row 6 and column 6.
        for i in 8..size - 8 {
            grid.set(i, 6, i % 2 == 0);
            grid.set(6, i, i % 2 == 0);
        }
        // Room for the format information, and the module beside it that is always dark.
        grid.draw_format(0);
        grid.set(8, size - 8, true);
        // Version information in two 6×3 blocks, by the top-right and bottom-left finders.
        if version >= 7 {
            let bits = version_bits(version);
            for i in 0..18 {
                let (a, b) = (size - 11 + i % 3, i / 3);
                grid.set(a, b, (bits >> i) & 1 == 1);
                grid.set(b, a, (bits >> i) & 1 == 1);
            }
        }
        grid
    }

    fn set(&mut self, x: usize, y: usize, dark: bool) {
        let i = y * self.size + x;
        self.dark[i] = dark;
        self.fixed[i] = true;
    }

    fn free_modules(&self) -> usize {
        self.fixed.iter().filter(|&&f| !f).count()
    }

    /// Both copies of the format bits: by the top-left finder (bits 0-7 up column 8, 8-14
    /// along row 8), and split under the top-right finder (0-7) and beside the bottom-left
    /// one (8-14).
    fn draw_format(&mut self, bits: u32) {
        let size = self.size;
        let bit = |i: usize| (bits >> i) & 1 == 1;
        for i in 0..6 {
            self.set(8, i, bit(i));
        }
        self.set(8, 7, bit(6));
        self.set(8, 8, bit(7));
        self.set(7, 8, bit(8));
        for i in 9..15 {
            self.set(14 - i, 8, bit(i));
        }
        for i in 0..8 {
            self.set(size - 1 - i, 8, bit(i));
        }
        for i in 8..15 {
            self.set(8, size - 15 + i, bit(i));
        }
    }

    /// Lays the codewords' bits (most significant first) in two-module columns, zigzagging up
    /// and down from the bottom-right corner around the fixed modules. The modules left over
    /// (the remainder bits) stay light.
    fn place(&mut self, codewords: &[u8]) {
        let size = self.size;
        let mut bits = codewords.iter().flat_map(|&c| (0..8).rev().map(move |i| (c >> i) & 1 == 1));
        // Right-hand columns of the pairs; the vertical timing pattern (column 6) is skipped.
        let rights = (8..size).rev().step_by(2).chain([5, 3, 1]);
        for (n, right) in rights.enumerate() {
            for k in 0..size {
                let y = if n % 2 == 0 { size - 1 - k } else { k };
                for x in [right, right - 1] {
                    let i = y * size + x;
                    if !self.fixed[i] {
                        self.dark[i] = bits.next().unwrap_or(false);
                    }
                }
            }
        }
    }

    /// A copy with `mask` applied to the data and the matching format bits drawn.
    fn masked(&self, mask: usize, ecc: QrEcc) -> Grid {
        let mut grid = self.clone();
        for y in 0..grid.size {
            for x in 0..grid.size {
                let i = y * grid.size + x;
                if !grid.fixed[i] && flips(mask, x, y) {
                    grid.dark[i] = !grid.dark[i];
                }
            }
        }
        grid.draw_format(format_bits(ecc, mask));
        grid
    }

    /// How hard the symbol is to read (lower is better): long runs, 2×2 blocks of one colour,
    /// finder-like patterns, and a dark share far from half.
    fn penalty(&self) -> usize {
        let size = self.size;
        let at = |x: usize, y: usize| self.dark[y * size + x];
        let mut score = 0;
        for line in 0..size {
            let row: Vec<bool> = (0..size).map(|x| at(x, line)).collect();
            let column: Vec<bool> = (0..size).map(|y| at(line, y)).collect();
            score += line_penalty(&row) + line_penalty(&column);
        }
        for y in 0..size - 1 {
            for x in 0..size - 1 {
                let c = at(x, y);
                if at(x + 1, y) == c && at(x, y + 1) == c && at(x + 1, y + 1) == c {
                    score += 3;
                }
            }
        }
        // 10 points for every full 5 % the dark share is away from 50 %.
        let dark = self.dark.iter().filter(|&&d| d).count();
        let total = size * size;
        score + 10 * ((20 * dark).abs_diff(10 * total) / total)
    }
}

/// Penalties along one row or column: 3 for a run of five modules of one colour plus 1 for
/// each module more, and 40 for each 1:1:3:1:1 finder look-alike with four light modules on
/// either side (outside the symbol counts as light: it's the quiet zone).
fn line_penalty(line: &[bool]) -> usize {
    let mut score = 0;
    let mut run = 0;
    for (i, &m) in line.iter().enumerate() {
        run = if i > 0 && line[i - 1] == m { run + 1 } else { 1 };
        let run_ends = line.get(i + 1) != Some(&m);
        if run_ends && run >= 5 {
            score += run - 2;
        }
    }
    const FINDER_THEN_LIGHT: [bool; 11] =
        [true, false, true, true, true, false, true, false, false, false, false];
    const LIGHT_THEN_FINDER: [bool; 11] =
        [false, false, false, false, true, false, true, true, true, false, true];
    let padded: Vec<bool> = [false; 4].iter().chain(line).chain(&[false; 4]).copied().collect();
    let looks = padded.windows(11).filter(|w| *w == FINDER_THEN_LIGHT || *w == LIGHT_THEN_FINDER);
    score + 40 * looks.count()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_and_version_bits() {
        // Level M with mask 0 is the bare XOR mask; version 7 is the standard's example.
        assert_eq!(format_bits(QrEcc::M, 0), 0x5412);
        assert_eq!(format_bits(QrEcc::L, 4), 0b110011000101111);
        assert_eq!(version_bits(7), 0x07C94);
        assert_eq!(version_bits(40), 0x28C69);
    }

    #[test]
    fn reed_solomon_matches_the_standard_example() {
        // "01234567" as 1-M: the data and error correction codewords of ISO/IEC 18004 annex I.
        let data = [16, 32, 12, 86, 97, 128, 236, 17, 236, 17, 236, 17, 236, 17, 236, 17];
        let gf = Gf::new();
        let ec = gf.remainder(&data, &gf.generator(10));
        assert_eq!(ec, [165, 36, 212, 193, 237, 54, 199, 135, 44, 85]);
        let segments = [Segment::whole("01234567")];
        assert_eq!(data_codewords(&segments, 0, 16), data);
    }

    #[test]
    fn capacities() {
        let total = |v| Grid::new(v).free_modules() / 8;
        assert_eq!([total(1), total(2), total(7), total(14), total(40)], [26, 44, 196, 581, 3706]);
        // What isn't a whole codeword is 0, 3, 4 or 7 remainder bits.
        assert!((1..=40).all(|v| [0, 3, 4, 7].contains(&(Grid::new(v).free_modules() % 8))));
        let data = |v, ecc| data_capacity(v, ecc);
        assert_eq!([data(1, QrEcc::L), data(1, QrEcc::H), data(5, QrEcc::Q)], [19, 9, 62]);
        assert_eq!([data(21, QrEcc::M), data(40, QrEcc::Q), data(40, QrEcc::H)], [714, 1666, 1276]);
        // The byte counts in the "too long" messages.
        let bytes = |ecc| (data_capacity(40, ecc) * 8 - 20) / 8;
        assert_eq!([QrEcc::L, QrEcc::M, QrEcc::Q, QrEcc::H].map(bytes), [2953, 2331, 1663, 1273]);
    }

    #[test]
    fn modes_and_versions() {
        let version = |s: &Symbol| match s {
            Symbol::Matrix { w, .. } => (w - 17) / 4,
            _ => 0,
        };
        // 1-H holds 17 digits, 10 alphanumerics or 7 bytes.
        assert_eq!(version(&qr(&"7".repeat(17), QrEcc::H, 0).unwrap()), 1);
        assert_eq!(version(&qr(&"7".repeat(18), QrEcc::H, 0).unwrap()), 2);
        assert_eq!(version(&qr("HELLO WORL", QrEcc::H, 0).unwrap()), 1);
        assert_eq!(version(&qr("hello w", QrEcc::H, 0).unwrap()), 1);
        assert_eq!(version(&qr("hello wo", QrEcc::H, 0).unwrap()), 2);
        assert_eq!(version(&qr("a", QrEcc::M, 12).unwrap()), 12);
        assert_eq!(version(&qr(&"a".repeat(2953), QrEcc::L, 0).unwrap()), 40);
        assert!(qr(&"a".repeat(2954), QrEcc::L, 0).is_err());
        assert!(qr("", QrEcc::M, 0).is_err());
    }

    #[test]
    fn mixed_segments_only_when_smaller() {
        // Lower case text then a long number: one byte segment needs version 3-M, the split
        // fits version 2.
        let text = "pedido 123456789012345678901234567890";
        let split = split(text, 0);
        assert_eq!(split.iter().map(|s| s.mode).collect::<Vec<_>>(), [Mode::Byte, Mode::Numeric]);
        assert_eq!(split[1].text, "123456789012345678901234567890");
        assert!(!fits(&[Segment::whole(text)], 0, 8 * data_capacity(2, QrEcc::M)));
        assert!(fits(&split, 0, 8 * data_capacity(2, QrEcc::M)));
    }
}
