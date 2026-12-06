//! Data Matrix ECC 200 (ISO/IEC 16022): square symbols from 10×10 to 144×144 and the six
//! rectangular ones. ASCII encodation (two digits per codeword, an Upper Shift before bytes
//! above 127; text in ISO 8859-1 when it can be, else UTF-8 marked with ECI 26), GS1 element
//! strings with FNC1, interleaved Reed-Solomon blocks and the standard module placement.

use super::Symbol;

/// One symbol size (ISO/IEC 16022 table 7).
struct Size {
    rows: usize,
    cols: usize,
    /// Each data region, without its finder and clock track.
    region_rows: usize,
    region_cols: usize,
    /// Data and error correction codewords of the whole symbol.
    data: usize,
    ec: usize,
    /// Reed-Solomon blocks the codewords are interleaved over.
    blocks: usize,
}

const fn size(
    rows: usize,
    cols: usize,
    region_rows: usize,
    region_cols: usize,
    data: usize,
    ec: usize,
    blocks: usize,
) -> Size {
    Size { rows, cols, region_rows, region_cols, data, ec, blocks }
}

#[rustfmt::skip]
const SQUARE: [Size; 24] = [
    size(10, 10, 8, 8, 3, 5, 1),
    size(12, 12, 10, 10, 5, 7, 1),
    size(14, 14, 12, 12, 8, 10, 1),
    size(16, 16, 14, 14, 12, 12, 1),
    size(18, 18, 16, 16, 18, 14, 1),
    size(20, 20, 18, 18, 22, 18, 1),
    size(22, 22, 20, 20, 30, 20, 1),
    size(24, 24, 22, 22, 36, 24, 1),
    size(26, 26, 24, 24, 44, 28, 1),
    size(32, 32, 14, 14, 62, 36, 1),
    size(36, 36, 16, 16, 86, 42, 1),
    size(40, 40, 18, 18, 114, 48, 1),
    size(44, 44, 20, 20, 144, 56, 1),
    size(48, 48, 22, 22, 174, 68, 1),
    size(52, 52, 24, 24, 204, 84, 2),
    size(64, 64, 14, 14, 280, 112, 2),
    size(72, 72, 16, 16, 368, 144, 4),
    size(80, 80, 18, 18, 456, 192, 4),
    size(88, 88, 20, 20, 576, 224, 4),
    size(96, 96, 22, 22, 696, 272, 4),
    size(104, 104, 24, 24, 816, 336, 6),
    size(120, 120, 18, 18, 1050, 408, 6),
    size(132, 132, 20, 20, 1304, 496, 8),
    size(144, 144, 22, 22, 1558, 620, 10),
];

#[rustfmt::skip]
const RECTANGULAR: [Size; 6] = [
    size(8, 18, 6, 16, 5, 7, 1),
    size(8, 32, 6, 14, 10, 11, 1),
    size(12, 26, 10, 24, 16, 14, 1),
    size(12, 36, 10, 16, 22, 18, 1),
    size(16, 36, 14, 16, 32, 24, 1),
    size(16, 48, 14, 22, 49, 28, 1),
];

impl Size {
    /// The mapping matrix (rows, columns): every data region side by side, without borders.
    fn mapping(&self) -> (usize, usize) {
        let down = self.rows / (self.region_rows + 2);
        let across = self.cols / (self.region_cols + 2);
        (down * self.region_rows, across * self.region_cols)
    }
}

/// Makes a Data Matrix of `data` in the smallest size that holds it: a rectangular one when
/// `rectangular` and the data fits one, else square. With `gs1` the data is a GS1 element
/// string, written like `(01)09501101530003(17)250101(10)AB12` or with GS (0x1D) after each
/// field of variable length.
pub fn datamatrix(data: &str, rectangular: bool, gs1: bool) -> Result<Symbol, String> {
    if data.is_empty() {
        return Err("Escribe los datos del código Data Matrix.".to_string());
    }
    let tokens = if gs1 { gs1_tokens(data)? } else { text_tokens(data) };
    let mut codewords = ascii(&tokens);
    let rectangles: &[Size] = if rectangular { &RECTANGULAR } else { &[] };
    let size = rectangles.iter().chain(&SQUARE).find(|s| s.data >= codewords.len()).ok_or_else(|| {
        "Los datos no caben en un código Data Matrix (máximo 3.116 cifras o 1.558 caracteres).".to_string()
    })?;
    pad(&mut codewords, size.data);
    let (rows, cols) = size.mapping();
    let mapping = place(&with_error_correction(&codewords, size), rows, cols);
    Ok(Symbol::Matrix { w: size.cols, h: size.rows, dark: draw(size, &mapping), row_h: 1.0 })
}

/// What goes in the symbol: a byte of data, FNC1 (GS1's start mark and field separator), or
/// the ECI mark that says the bytes after it are UTF-8.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Token {
    Byte(u8),
    Fnc1,
    Utf8,
}

/// The text's bytes. Readers take Data Matrix bytes as ISO 8859-1 unless told otherwise, so
/// text with only those characters goes as such (every accent of Spanish, one byte each), and
/// anything else as UTF-8 after the ECI 26 mark.
fn text_tokens(data: &str) -> Vec<Token> {
    let latin1: Option<Vec<u8>> = data.chars().map(|c| u8::try_from(u32::from(c)).ok()).collect();
    match latin1 {
        Some(bytes) => bytes.into_iter().map(Token::Byte).collect(),
        None => [Token::Utf8].into_iter().chain(data.bytes().map(Token::Byte)).collect(),
    }
}

/// ASCII encodation: two digits in one codeword (130 + their value), other ASCII as its code
/// plus 1, a byte above 127 as Upper Shift (235) then the byte − 127, FNC1 as 232, and ECI 26
/// as 241 then 26 + 1.
fn ascii(tokens: &[Token]) -> Vec<u8> {
    let mut out = Vec::with_capacity(tokens.len());
    let mut i = 0;
    while i < tokens.len() {
        match (tokens[i], tokens.get(i + 1)) {
            (Token::Byte(a), Some(&Token::Byte(b))) if a.is_ascii_digit() && b.is_ascii_digit() => {
                out.push(130 + (a - b'0') * 10 + (b - b'0'));
                i += 1;
            }
            (Token::Byte(b), _) if b < 128 => out.push(b + 1),
            (Token::Byte(b), _) => out.extend([235, b - 127]),
            (Token::Fnc1, _) => out.push(232),
            (Token::Utf8, _) => out.extend([241, 27]),
        }
        i += 1;
    }
    out
}

/// Fills the data up to `capacity`: 129 first, then 129 plus a pseudo-random amount from each
/// codeword's position (the 253-state randomizer), so the padding never looks like a pattern.
fn pad(codewords: &mut Vec<u8>, capacity: usize) {
    if codewords.len() < capacity {
        codewords.push(129);
    }
    while codewords.len() < capacity {
        let position = codewords.len() + 1;
        let value = 129 + (149 * position) % 253 + 1;
        codewords.push(if value <= 254 { value } else { value - 254 } as u8);
    }
}

/// Appends the Reed-Solomon codewords. Large symbols spread the stream over several blocks,
/// codeword i (data, then error correction) in block i mod blocks. Only 144×144 has data that
/// doesn't divide evenly, so there the error correction starts with block 8, not block 0.
fn with_error_correction(data: &[u8], size: &Size) -> Vec<u8> {
    let gf = Gf::new();
    let generator = gf.generator(size.ec / size.blocks);
    let blocks = size.blocks;
    let mut out = data.to_vec();
    out.resize(data.len() + size.ec, 0);
    for b in 0..blocks {
        let block: Vec<u8> = data.iter().skip(b).step_by(blocks).copied().collect();
        let first = data.len() + (b + blocks - data.len() % blocks) % blocks;
        for (k, ec) in gf.remainder(&block, &generator).into_iter().enumerate() {
            out[first + k * blocks] = ec;
        }
    }
    out
}

/// Arithmetic in GF(256) modulo x⁸ + x⁵ + x³ + x² + 1 (0x12D, 301), Data Matrix's field.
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
                x ^= 0x12D;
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

    /// The generator polynomial (x − α¹)(x − α²)…(x − αⁿ), highest power first, without its
    /// leading 1.
    fn generator(&self, n: usize) -> Vec<u8> {
        let mut poly = vec![1u8];
        for &root in &self.exp[1..=n] {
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

/// What a module of the mapping matrix holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Cell {
    Empty,
    /// Bit `bit` (1 = most significant) of a codeword.
    Bit(usize, u8),
    /// The fixed pattern of the bottom-right corner, in sizes whose area isn't a whole number
    /// of codewords.
    Fixed(bool),
}

/// The codewords' modules in the mapping matrix.
fn place(codewords: &[u8], rows: usize, cols: usize) -> Vec<bool> {
    layout(rows, cols)
        .into_iter()
        .map(|cell| match cell {
            Cell::Bit(codeword, bit) => {
                codewords.get(codeword).is_some_and(|&c| c & (0x80 >> (bit - 1)) != 0)
            }
            Cell::Fixed(dark) => dark,
            Cell::Empty => false,
        })
        .collect()
}

/// Where each codeword bit goes (ISO/IEC 16022 annex F): codewords in the "utah" shape along
/// diagonals swept up-right then down-left, wrapping around the edges, with four special
/// shapes for the corners some sizes cut.
fn layout(rows: usize, cols: usize) -> Vec<Cell> {
    let mut m = Mapping { rows: rows as i32, cols: cols as i32, cells: vec![Cell::Empty; rows * cols] };
    let (nr, nc) = (m.rows, m.cols);
    let mut codeword = 0;
    let (mut row, mut col) = (4, 0);
    loop {
        let corner = if row == nr && col == 0 {
            Some(CORNER_A)
        } else if row == nr - 2 && col == 0 && nc % 4 != 0 {
            Some(CORNER_B)
        } else if row == nr - 2 && col == 0 && nc % 8 == 4 {
            Some(CORNER_C)
        } else if row == nr + 4 && col == 2 && nc % 8 == 0 {
            Some(CORNER_D)
        } else {
            None
        };
        if let Some(shape) = corner {
            m.corner(codeword, shape);
            codeword += 1;
        }
        // Up and to the right...
        loop {
            if row < nr && col >= 0 && m.empty(row, col) {
                m.utah(row, col, codeword);
                codeword += 1;
            }
            row -= 2;
            col += 2;
            if row < 0 || col >= nc {
                break;
            }
        }
        row += 1;
        col += 3;
        // ...then down and to the left.
        loop {
            if row >= 0 && col < nc && m.empty(row, col) {
                m.utah(row, col, codeword);
                codeword += 1;
            }
            row += 2;
            col -= 2;
            if row >= nr || col < 0 {
                break;
            }
        }
        row += 3;
        col += 1;
        if row >= nr && col >= nc {
            break;
        }
    }
    if m.empty(nr - 1, nc - 1) {
        let fixed = [
            (nr - 1, nc - 1, true),
            (nr - 2, nc - 2, true),
            (nr - 1, nc - 2, false),
            (nr - 2, nc - 1, false),
        ];
        for (r, c, dark) in fixed {
            m.cells[(r * nc + c) as usize] = Cell::Fixed(dark);
        }
    }
    m.cells
}

/// The corner shapes (row, column) by bit; negative positions count from the bottom or the
/// right edge.
const CORNER_A: [(i32, i32); 8] = [(-1, 0), (-1, 1), (-1, 2), (0, -2), (0, -1), (1, -1), (2, -1), (3, -1)];
const CORNER_B: [(i32, i32); 8] = [(-3, 0), (-2, 0), (-1, 0), (0, -4), (0, -3), (0, -2), (0, -1), (1, -1)];
const CORNER_C: [(i32, i32); 8] = [(-3, 0), (-2, 0), (-1, 0), (0, -2), (0, -1), (1, -1), (2, -1), (3, -1)];
const CORNER_D: [(i32, i32); 8] = [(-1, 0), (-1, -1), (0, -3), (0, -2), (0, -1), (1, -3), (1, -2), (1, -1)];

/// The mapping matrix being filled.
struct Mapping {
    rows: i32,
    cols: i32,
    cells: Vec<Cell>,
}

impl Mapping {
    fn empty(&self, row: i32, col: i32) -> bool {
        (0..self.rows).contains(&row)
            && (0..self.cols).contains(&col)
            && self.cells[(row * self.cols + col) as usize] == Cell::Empty
    }

    /// Puts a bit at (row, col); positions above or left of the matrix wrap round to the
    /// other side, shifted so the shape stays whole.
    fn module(&mut self, mut row: i32, mut col: i32, codeword: usize, bit: u8) {
        if row < 0 {
            row += self.rows;
            col += 4 - (self.rows + 4) % 8;
        }
        if col < 0 {
            col += self.cols;
            row += 4 - (self.cols + 4) % 8;
        }
        if (0..self.rows).contains(&row) && (0..self.cols).contains(&col) {
            self.cells[(row * self.cols + col) as usize] = Cell::Bit(codeword, bit);
        }
    }

    /// The usual shape: the codeword's bits in the two rows above (row, col) and its own,
    /// ending at (row, col).
    fn utah(&mut self, row: i32, col: i32, codeword: usize) {
        const SHAPE: [(i32, i32); 8] =
            [(-2, -2), (-2, -1), (-1, -2), (-1, -1), (-1, 0), (0, -2), (0, -1), (0, 0)];
        for (bit, (dr, dc)) in (1..).zip(SHAPE) {
            self.module(row + dr, col + dc, codeword, bit);
        }
    }

    fn corner(&mut self, codeword: usize, shape: [(i32, i32); 8]) {
        for (bit, (r, c)) in (1..).zip(shape) {
            let r = if r < 0 { self.rows + r } else { r };
            let c = if c < 0 { self.cols + c } else { c };
            self.module(r, c, codeword, bit);
        }
    }
}

/// The symbol: each data region framed by its finder (solid left and bottom edges) and its
/// clock track (alternating top and right edges); neighbouring frames make the alignment
/// patterns between regions.
fn draw(size: &Size, mapping: &[bool]) -> Vec<bool> {
    let (block_rows, block_cols) = (size.region_rows + 2, size.region_cols + 2);
    let mapping_cols = size.mapping().1;
    let mut dark = Vec::with_capacity(size.rows * size.cols);
    for y in 0..size.rows {
        let (by, iy) = (y / block_rows, y % block_rows);
        for x in 0..size.cols {
            let (bx, ix) = (x / block_cols, x % block_cols);
            dark.push(if ix == 0 || iy == block_rows - 1 {
                true
            } else if iy == 0 {
                ix % 2 == 0
            } else if ix == block_cols - 1 {
                iy % 2 == 1
            } else {
                let (r, c) = (by * size.region_rows + iy - 1, bx * size.region_cols + ix - 1);
                mapping[r * mapping_cols + c]
            });
        }
    }
    dark
}

/// GS1 Application Identifiers whose data has a predefined length, by their first two digits,
/// with the length of the whole field (AI included): the only fields no FNC1 has to close.
#[rustfmt::skip]
const PREDEFINED: [(&str, usize); 22] = [
    ("00", 20), ("01", 16), ("02", 16), ("03", 16), ("04", 18), ("11", 8), ("12", 8),
    ("13", 8), ("14", 8), ("15", 8), ("16", 8), ("17", 8), ("18", 8), ("19", 8), ("20", 4),
    ("31", 10), ("32", 10), ("33", 10), ("34", 10), ("35", 10), ("36", 10), ("41", 16),
];

/// A GS1 element string as tokens: FNC1 first, then each AI and its data, with FNC1 after each
/// field of variable length that isn't the last.
fn gs1_tokens(data: &str) -> Result<Vec<Token>, String> {
    let data = data.trim();
    let mut tokens = vec![Token::Fnc1];
    if !data.starts_with('(') {
        // Already an element string: GS (0x1D) marks where a field ends.
        if let Some(c) = data.chars().find(|&c| c != '\u{1d}' && !c.is_ascii_graphic()) {
            return Err(format!("Los datos GS1 no admiten «{c}»."));
        }
        tokens.extend(data.bytes().map(|b| if b == 0x1D { Token::Fnc1 } else { Token::Byte(b) }));
        return Ok(tokens);
    }
    let mut fields = Vec::new();
    let mut rest = data;
    while !rest.is_empty() {
        let (ai, after) = ai_at(rest).ok_or_else(|| {
            "Datos GS1 no válidos: cada campo empieza con su identificador entre paréntesis, como (01)."
                .to_string()
        })?;
        // The data runs to the next "(AI)".
        let end = after
            .match_indices('(')
            .map(|(i, _)| i)
            .find(|&i| ai_at(&after[i..]).is_some())
            .unwrap_or(after.len());
        fields.push((ai, after[..end].trim()));
        rest = &after[end..];
    }
    for (n, &(ai, value)) in fields.iter().enumerate() {
        if value.is_empty() {
            return Err(format!("El campo ({ai}) está vacío."));
        }
        if let Some(c) = value.chars().find(|c| !c.is_ascii_graphic()) {
            return Err(format!("El campo ({ai}) no admite «{c}»."));
        }
        let fixed =
            PREDEFINED.iter().find(|(prefix, _)| ai.starts_with(prefix)).map(|&(_, len)| len - ai.len());
        if let Some(len) = fixed {
            if value.len() != len || !value.bytes().all(|b| b.is_ascii_digit()) {
                return Err(format!("El campo ({ai}) lleva {len} cifras."));
            }
        }
        tokens.extend(ai.bytes().chain(value.bytes()).map(Token::Byte));
        if fixed.is_none() && n + 1 < fields.len() {
            tokens.push(Token::Fnc1);
        }
    }
    Ok(tokens)
}

/// The AI at the start of `s`, written "(" + two to four digits + ")", and what follows it.
fn ai_at(s: &str) -> Option<(&str, &str)> {
    let inner = s.strip_prefix('(')?;
    let close = inner.find(')')?;
    let ai = &inner[..close];
    ((2..=4).contains(&ai.len()) && ai.bytes().all(|b| b.is_ascii_digit()))
        .then_some((ai, &inner[close + 1..]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_are_consistent() {
        for s in SQUARE.iter().chain(&RECTANGULAR) {
            let (rows, cols) = s.mapping();
            assert_eq!(rows / s.region_rows * (s.region_rows + 2), s.rows);
            assert_eq!(cols / s.region_cols * (s.region_cols + 2), s.cols);
            assert_eq!(rows * cols / 8, s.data + s.ec, "{}×{}", s.rows, s.cols);
            assert_eq!(s.ec % s.blocks, 0);
        }
    }

    #[test]
    fn placement_uses_every_bit_once() {
        for s in SQUARE.iter().chain(&RECTANGULAR) {
            let (rows, cols) = s.mapping();
            let cells = layout(rows, cols);
            let mut seen = vec![[false; 8]; s.data + s.ec];
            let mut fixed = 0;
            for cell in cells {
                match cell {
                    Cell::Bit(codeword, bit) => {
                        let slot = &mut seen[codeword][usize::from(bit) - 1];
                        assert!(!*slot, "{}×{}: codeword {codeword} bit {bit} twice", s.rows, s.cols);
                        *slot = true;
                    }
                    Cell::Fixed(_) => fixed += 1,
                    Cell::Empty => panic!("{}×{}: module left empty", s.rows, s.cols),
                }
            }
            assert!(seen.iter().flatten().all(|&b| b));
            assert_eq!(fixed, rows * cols % 8);
        }
    }

    #[test]
    fn standard_example() {
        // "123456" in a 10×10 symbol: three digit pairs, then five error correction codewords.
        let data = ascii(&b"123456".map(Token::Byte));
        assert_eq!(data, [142, 164, 186]);
        let gf = Gf::new();
        assert_eq!(gf.remainder(&data, &gf.generator(5)), [114, 25, 5, 88, 102]);
    }

    #[test]
    fn encodation() {
        let bytes = |s: &str| ascii(&s.bytes().map(Token::Byte).collect::<Vec<_>>());
        assert_eq!(bytes("A1b23"), [66, 50, 99, 153]);
        assert_eq!(bytes("ñ"), [235, 0xC3 - 127, 235, 0xB1 - 127]);
        // Latin-1 text one byte per character; anything else UTF-8 behind ECI 26.
        assert_eq!(ascii(&text_tokens("año")), [98, 235, 0xF1 - 127, 112]);
        assert_eq!(ascii(&text_tokens("€")), [241, 27, 235, 0xE2 - 127, 235, 0x82 - 127, 235, 0xAC - 127]);
        let mut padded = vec![66];
        pad(&mut padded, 5);
        assert_eq!(padded, [66, 129, 70, 220, 115]);
    }

    #[test]
    fn gs1_fields() {
        use Token::{Byte, Fnc1};
        let tokens = gs1_tokens("(01)09501101530003(17)250101(10)AB12(21)X9").unwrap();
        let text = |s: &str| s.bytes().map(Byte).collect::<Vec<_>>();
        let expected: Vec<Token> = [vec![Fnc1], text("0109501101530003"), text("17250101"), text("10AB12")]
            .into_iter()
            .chain([vec![Fnc1], text("21X9")])
            .flatten()
            .collect();
        assert_eq!(tokens, expected);
        assert!(gs1_tokens("(01)123").is_err());
        assert!(gs1_tokens("(10)").is_err());
        assert!(gs1_tokens("01)123").is_ok());
        assert!(datamatrix("(01)09501101530003", false, true).is_ok());
    }

    #[test]
    fn sizes_chosen() {
        let dims = |data: &str, rect| match datamatrix(data, rect, false).unwrap() {
            Symbol::Matrix { w, h, .. } => (h, w),
            _ => (0, 0),
        };
        assert_eq!(dims("123456", false), (10, 10));
        assert_eq!(dims("ABCD", false), (12, 12));
        assert_eq!(dims("ABCD", true), (8, 18));
        assert_eq!(dims(&"A".repeat(49), true), (16, 48));
        assert_eq!(dims(&"A".repeat(50), true), (32, 32));
        assert_eq!(dims(&"9".repeat(3116), false), (144, 144));
        assert!(datamatrix(&"9".repeat(3117), false, false).is_err());
        assert!(datamatrix("", false, false).is_err());
    }
}
