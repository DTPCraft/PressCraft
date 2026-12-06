//! PDF417 (ISO/IEC 15438): rows of 17-module codewords between a start and a stop pattern,
//! each row framed by left and right row indicators, protected by Reed-Solomon error
//! correction over GF(929). Data goes in with Text, Numeric and Byte Compaction.

use super::Symbol;
use std::sync::OnceLock;

/// `ecc` value that picks the recommended error correction level.
const AUTO_ECC: u8 = 255;
/// The most codewords a symbol holds: length descriptor, data, padding and error correction.
const MAX_CODEWORDS: usize = 928;

const LATCH_TEXT: u16 = 900;
const LATCH_BYTE: u16 = 901;
const LATCH_NUMERIC: u16 = 902;
const SHIFT_BYTE: u16 = 913;
/// Byte Compaction latch used when the byte count is a multiple of 6.
const LATCH_BYTE_6: u16 = 924;
const ECI: u16 = 927;
/// ECI 26 tells readers the bytes are UTF-8.
const ECI_UTF8: u16 = 26;
/// Padding codeword (a Text Compaction latch, which readers ignore at the end).
const PAD: u16 = 900;

/// Bar and space widths of the start pattern (17 modules) and the stop pattern (18 modules).
const START: [u8; 8] = [8, 1, 1, 1, 1, 1, 1, 3];
const STOP: [u8; 9] = [7, 1, 1, 3, 1, 1, 1, 2, 1];

/// Digit runs at least this long go into Numeric Compaction (shorter ones are cheaper as text).
const MIN_NUMERIC_RUN: usize = 13;
/// Text runs at least this long are worth leaving Byte Compaction for.
const MIN_TEXT_RUN: usize = 5;

/// Makes a PDF417 symbol. `columns` is the number of data columns (1 to 30), 0 to choose one
/// for a symbol about three times as wide as tall; `ecc` the error correction level (0 to 8),
/// 255 for the level the standard recommends for the amount of data.
pub fn pdf417(data: &str, columns: usize, ecc: u8) -> Result<Symbol, String> {
    if data.is_empty() {
        return Err("Escribe los datos que guardará el código.".into());
    }
    if columns > 30 {
        return Err("Un PDF417 tiene de 1 a 30 columnas de datos.".into());
    }
    if ecc > 8 && ecc != AUTO_ECC {
        return Err("El nivel de corrección de errores de PDF417 va de 0 a 8.".into());
    }
    let body = encode(data.as_bytes());
    // The symbol length descriptor comes first.
    let needed = body.len() + 1;
    let level = if ecc == AUTO_ECC { auto_level(needed) } else { ecc };
    let ec_count = 2usize << level;
    let total = needed + ec_count;
    if total > MAX_CODEWORDS {
        return Err(if ecc == AUTO_ECC || needed + 2 > MAX_CODEWORDS {
            "Demasiados datos para un código PDF417.".into()
        } else {
            "Demasiados datos para este nivel de corrección; prueba con uno más bajo.".into()
        });
    }
    let (cols, rows) = if columns == 0 {
        auto_shape(total)
    } else {
        let rows = total.div_ceil(columns).max(3);
        if rows > 90 || rows * columns > MAX_CODEWORDS {
            return Err(format!(
                "Los datos no caben en {columns} columnas; prueba con más columnas."
            ));
        }
        (columns, rows)
    };

    // Length descriptor, data, then padding up to the error correction.
    let data_count = rows * cols - ec_count;
    let mut codewords = Vec::with_capacity(rows * cols);
    codewords.push(data_count as u16);
    codewords.extend_from_slice(&body);
    codewords.resize(data_count, PAD);
    let check = error_correction(&codewords, ec_count);
    codewords.extend(check);

    let width = 17 * cols + 69;
    let table = patterns();
    let mut dark = Vec::with_capacity(width * rows);
    for (row, cells) in codewords.chunks(cols).enumerate() {
        let cluster = row % 3;
        let (left, right) = row_indicators(row, rows, cols, level as usize);
        push_widths(&mut dark, &START);
        push_pattern(&mut dark, table[cluster][left]);
        for &cw in cells {
            push_pattern(&mut dark, table[cluster][cw as usize]);
        }
        push_pattern(&mut dark, table[cluster][right]);
        push_widths(&mut dark, &STOP);
    }
    Ok(Symbol::Matrix { w: width, h: rows, dark, row_h: 3.0 })
}

/// The recommended level for a number of data codewords, lowered when the symbol would
/// otherwise run out of room.
fn auto_level(data: usize) -> u8 {
    let mut level: u8 = match data {
        0..=40 => 2,
        41..=160 => 3,
        161..=320 => 4,
        _ => 5,
    };
    while level > 0 && data + (2usize << level) > MAX_CODEWORDS {
        level -= 1;
    }
    level
}

/// Columns and rows for `total` codewords, nearest to 3:1 wide to tall (rows are three
/// modules tall).
fn auto_shape(total: usize) -> (usize, usize) {
    let mut best = (29, total.div_ceil(29).max(3));
    let mut best_score = f64::INFINITY;
    for cols in 1..=30 {
        let rows = total.div_ceil(cols).max(3);
        if rows > 90 || rows * cols > MAX_CODEWORDS {
            continue;
        }
        let aspect = (17 * cols + 69) as f64 / (3 * rows) as f64;
        let score = (aspect / 3.0).ln().abs();
        if score < best_score {
            best_score = score;
            best = (cols, rows);
        }
    }
    best
}

/// Left and right row indicator values: between them, every three rows tell a reader the
/// row count, the column count and the error correction level.
fn row_indicators(row: usize, rows: usize, cols: usize, level: usize) -> (usize, usize) {
    let base = 30 * (row / 3);
    let row_info = (rows - 1) / 3;
    let level_info = 3 * level + (rows - 1) % 3;
    let col_info = cols - 1;
    match row % 3 {
        0 => (base + row_info, base + col_info),
        1 => (base + level_info, base + row_info),
        _ => (base + col_info, base + level_info),
    }
}

fn push_widths(dark: &mut Vec<bool>, widths: &[u8]) {
    for (i, &w) in widths.iter().enumerate() {
        dark.extend(std::iter::repeat_n(i % 2 == 0, w as usize));
    }
}

/// A 17-module codeword pattern (first module in bit 16).
fn push_pattern(dark: &mut Vec<bool>, bits: u32) {
    dark.extend((0..17).rev().map(|i| bits >> i & 1 == 1));
}

// ---------------------------------------------------------------------------------------
// Codeword patterns

/// Which candidate patterns the standard's codeword table uses, one bit per candidate (bit j
/// of word i is candidate 64·i + j), for clusters 0, 3 and 6. See `patterns`.
const CHOSEN: [&[u64]; 3] = [
    &[
        0xffa3c3fc0bfcb2ff, 0xbfeaffef3f8ffebe, 0xaa2affeaffbffebe, 0xfffbafcaff0bff82,
        0xf04eb5f04b5d55f3, 0x57cb579adeffff36, 0xdbcdbad7fffeef4f, 0x1495514adeafffeb,
        0x77fff7d7fd5f7c00, 0x7ffdbcbd9f136e6b, 0xf133cb275f56eb9f, 0x69aff7b3fff7d6ce,
        0x5f677fb7ff5dbd5b, 0xfefec8000292a555, 0xffbb7ab75cfbefff, 0xeedeadb4e6fbd5bf,
        0xf3b9ceffb3bfddff, 0xaaaaaf777f6ff7ff, 0x7f55aff3eaab200a, 0x7f5dfddaedf75d7f,
        0x00007fffdf7777f7,
    ],
    &[
        0x7fbfffffffffffff, 0xfff7ffffffffffff, 0xffffffffffffffff, 0xffffffffff3f7fff,
        0xef57fbd9fbffff7f, 0xdbfffef6f57fbd5f, 0xeff7fffdbfdbfdbf, 0xffffcfffffffeff7,
        0x6ff6ff6fffffffff, 0xedff5ffdfffff6ff, 0xffffffffffedfedf, 0xdfdfffffffffffff,
        0xffffffffffffdfdf, 0xffffffff7fffffff, 0xffcfcfffffffffff, 0x0000000ffeffffff,
    ],
    &[
        0x7ff7fffffeffe7ff, 0x7fffffffffffffff, 0xfffffffffffbffff, 0xdbffffffffdffbd5,
        0xffffffffefffffff, 0xffffffff6fffffff, 0xfff6fffffedfdeaf, 0xbffffbfffffff7ff,
        0xbd5ffffffeefffff, 0xdfffffdbfffffdbf, 0xfffbffffffcfffff, 0xfdbfbd5fffffedff,
        0xfffc7ffbffff6fff, 0xfeffffbdfffeffff, 0xff7ffffffffffff6, 0x00000000ffffffff,
    ],
];

/// The codeword table: for each row cluster (rows 0, 1, 2 mod 3 use clusters 0, 3 and 6) the
/// 17-module pattern of every codeword value.
///
/// A pattern is four bars and four spaces of 1 to 6 modules; its cluster is
/// (b1 - b2 + b3 - b4) mod 9 over the bar widths. The standard numbers the patterns it picks
/// from each cluster in ascending order of the edge-to-similar-edge distances t2..t6
/// (t_i = e_i + e_(i+1) over the eight widths), the measurements readers decode by, so the
/// table follows from the candidates in that order and the CHOSEN bits.
fn patterns() -> &'static [Vec<u32>; 3] {
    static TABLE: OnceLock<[Vec<u32>; 3]> = OnceLock::new();
    TABLE.get_or_init(|| {
        let mut all = Vec::new();
        compositions(&mut Vec::with_capacity(8), 17, &mut all);
        std::array::from_fn(|c| {
            let mut candidates: Vec<[u8; 8]> = all
                .iter()
                .filter(|e| {
                    let k = e[0] as i32 - e[2] as i32 + e[4] as i32 - e[6] as i32;
                    k.rem_euclid(9) as usize == 3 * c
                })
                .copied()
                .collect();
            candidates.sort_by_key(|e| {
                [e[1] + e[2], e[2] + e[3], e[3] + e[4], e[4] + e[5], e[5] + e[6], e[0]]
            });
            let chosen = CHOSEN[c];
            let table: Vec<u32> = candidates
                .iter()
                .enumerate()
                .filter(|(i, _)| chosen.get(i / 64).is_some_and(|w| w >> (i % 64) & 1 == 1))
                .map(|(_, e)| widths_to_bits(e))
                .collect();
            debug_assert_eq!(table.len(), 929);
            table
        })
    })
}

/// Every way to split `left` modules into the remaining elements, each 1 to 6 wide.
fn compositions(prefix: &mut Vec<u8>, left: u8, out: &mut Vec<[u8; 8]>) {
    let slots = 8 - prefix.len() as u8;
    if slots == 0 {
        if left == 0 {
            out.push(prefix.as_slice().try_into().expect("eight widths"));
        }
        return;
    }
    for w in 1..=6u8 {
        let rest = left.saturating_sub(w);
        if w <= left && rest >= slots - 1 && rest <= 6 * (slots - 1) {
            prefix.push(w);
            compositions(prefix, rest, out);
            prefix.pop();
        }
    }
}

fn widths_to_bits(widths: &[u8]) -> u32 {
    let mut bits = 0u32;
    for (i, &w) in widths.iter().enumerate() {
        for _ in 0..w {
            bits = bits << 1 | u32::from(i % 2 == 0);
        }
    }
    bits
}

// ---------------------------------------------------------------------------------------
// Error correction

/// Reed-Solomon check codewords over GF(929) with the generator (x - 3)(x - 3²)…(x - 3^k):
/// the remainder of data·x^k divided by the generator, negated.
fn error_correction(data: &[u16], k: usize) -> Vec<u16> {
    const P: u32 = 929;
    // Generator coefficients, highest degree first (gen[0] = 1).
    let mut gen = vec![1u32];
    let mut root = 1u32;
    for _ in 0..k {
        root = root * 3 % P;
        let mut next = vec![0u32; gen.len() + 1];
        for (i, &g) in gen.iter().enumerate() {
            next[i] = (next[i] + g) % P;
            next[i + 1] = (next[i + 1] + (P - root) * g) % P;
        }
        gen = next;
    }
    let mut rem = vec![0u32; k];
    for &d in data {
        let factor = (u32::from(d) + rem[0]) % P;
        for j in 0..k {
            let carried = if j + 1 < k { rem[j + 1] } else { 0 };
            rem[j] = (carried + P - factor * gen[j + 1] % P) % P;
        }
    }
    rem.iter().map(|&r| ((P - r) % P) as u16).collect()
}

// ---------------------------------------------------------------------------------------
// High-level encoding

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Text,
    Byte,
    Numeric,
}

/// Text Compaction sub-modes.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Sub {
    Alpha,
    Lower,
    Mixed,
    Punct,
}

/// Mixed sub-mode characters, values 0 to 24 (25 latches to Punct, 26 is a space).
const MIXED: &[u8] = b"0123456789&\r\t,:#-.$/+%*=^";
/// Punctuation sub-mode characters, values 0 to 28 (29 latches back to Alpha).
const PUNCT: &[u8] = b";<>@[\\]_`~!\r\t,:\n-.$/\"|*()?{}'";

/// The data codewords for `bytes`, starting where readers start: Text Compaction, Alpha.
fn encode(bytes: &[u8]) -> Vec<u16> {
    let mut out = Vec::new();
    if !bytes.is_ascii() {
        // Without it readers take the bytes as Latin-1.
        out.extend([ECI, ECI_UTF8]);
    }
    let mut mode = Mode::Text;
    let mut sub = Sub::Alpha;
    let mut i = 0;
    while i < bytes.len() {
        let digits = digit_run(bytes, i);
        if digits >= MIN_NUMERIC_RUN {
            if mode != Mode::Numeric {
                out.push(LATCH_NUMERIC);
                mode = Mode::Numeric;
            }
            numeric(&bytes[i..i + digits], &mut out);
            i += digits;
            continue;
        }
        let text = text_run(bytes, i);
        if text > 0 && (mode != Mode::Byte || text >= MIN_TEXT_RUN) {
            if mode != Mode::Text {
                // A latch to Text Compaction restarts in Alpha.
                out.push(LATCH_TEXT);
                mode = Mode::Text;
                sub = Sub::Alpha;
            }
            text_codewords(&bytes[i..i + text], &mut sub, &mut out);
            i += text;
            continue;
        }
        let run = byte_run(bytes, i);
        if run == 1 && mode == Mode::Text {
            // One byte inside text: shift for it and stay in the same text sub-mode.
            out.extend([SHIFT_BYTE, u16::from(bytes[i])]);
        } else {
            byte_codewords(&bytes[i..i + run], &mut out);
            mode = Mode::Byte;
        }
        i += run;
    }
    out
}

fn digit_run(bytes: &[u8], from: usize) -> usize {
    bytes[from..].iter().take_while(|b| b.is_ascii_digit()).count()
}

fn is_text(b: u8) -> bool {
    matches!(b, b' '..=b'~' | b'\t' | b'\n' | b'\r')
}

/// Characters from `from` that Text Compaction can take, stopping before a digit run long
/// enough for Numeric Compaction.
fn text_run(bytes: &[u8], from: usize) -> usize {
    let mut i = from;
    while i < bytes.len() && is_text(bytes[i]) {
        if digit_run(bytes, i) >= MIN_NUMERIC_RUN {
            break;
        }
        i += 1;
    }
    i - from
}

/// Bytes from `from` up to the next stretch worth another mode (always at least one).
fn byte_run(bytes: &[u8], from: usize) -> usize {
    let mut i = from + 1;
    while i < bytes.len()
        && digit_run(bytes, i) < MIN_NUMERIC_RUN
        && text_run(bytes, i) < MIN_TEXT_RUN
    {
        i += 1;
    }
    i - from
}

/// Numeric Compaction: up to 44 digits at a time, with a leading 1, written in base 900.
fn numeric(digits: &[u8], out: &mut Vec<u16>) {
    for group in digits.chunks(44) {
        let mut number: Vec<u32> = std::iter::once(1)
            .chain(group.iter().map(|d| u32::from(d - b'0')))
            .collect();
        let mut words = Vec::new();
        while !number.is_empty() {
            // Long division of the decimal digits by 900.
            let mut rem = 0u32;
            let mut quotient = Vec::with_capacity(number.len());
            for &d in &number {
                let cur = rem * 10 + d;
                let q = cur / 900;
                rem = cur % 900;
                if !(quotient.is_empty() && q == 0) {
                    quotient.push(q);
                }
            }
            words.push(rem as u16);
            number = quotient;
        }
        out.extend(words.iter().rev());
    }
}

/// Byte Compaction: six bytes become five base-900 codewords; a short tail goes one byte per
/// codeword (latch 901), so whole groups only latch with 924.
fn byte_codewords(bytes: &[u8], out: &mut Vec<u16>) {
    out.push(if bytes.len() % 6 == 0 { LATCH_BYTE_6 } else { LATCH_BYTE });
    let mut groups = bytes.chunks_exact(6);
    for group in &mut groups {
        let mut value = group.iter().fold(0u64, |v, &b| v << 8 | u64::from(b));
        let mut words = [0u16; 5];
        for w in words.iter_mut().rev() {
            *w = (value % 900) as u16;
            value /= 900;
        }
        out.extend(words);
    }
    out.extend(groups.remainder().iter().map(|&b| u16::from(b)));
}

/// Text Compaction: two base-30 values per codeword, moving between sub-modes as needed.
fn text_codewords(text: &[u8], sub: &mut Sub, out: &mut Vec<u16>) {
    let mut values: Vec<u8> = Vec::with_capacity(text.len() * 2);
    let mut i = 0;
    while i < text.len() {
        let c = text[i];
        if let Some(v) = value_in(*sub, c) {
            values.push(v);
            i += 1;
            continue;
        }
        let next = text.get(i + 1).copied();
        let next_in = |s: Sub| next.is_some_and(|n| value_in(s, n).is_some());
        if c.is_ascii_uppercase() {
            match *sub {
                // No latch from Lower to Alpha: shift for one letter, or go through Mixed.
                Sub::Lower if !next.is_some_and(|n| n.is_ascii_uppercase()) => {
                    values.extend([27, c - b'A']);
                    i += 1;
                }
                Sub::Lower => {
                    values.extend([28, 28]);
                    *sub = Sub::Alpha;
                }
                Sub::Mixed => {
                    values.push(28);
                    *sub = Sub::Alpha;
                }
                _ => {
                    values.push(29);
                    *sub = Sub::Alpha;
                }
            }
        } else if c.is_ascii_lowercase() {
            match *sub {
                Sub::Alpha | Sub::Mixed => {
                    values.push(27);
                    *sub = Sub::Lower;
                }
                _ => {
                    values.push(29);
                    *sub = Sub::Alpha;
                }
            }
        } else if c == b' ' {
            // Only Punct lacks a space.
            values.push(29);
            *sub = Sub::Alpha;
        } else if MIXED.contains(&c) {
            match *sub {
                Sub::Alpha | Sub::Lower => match position(PUNCT, c) {
                    // Also a punctuation mark and alone: shift for it instead of latching.
                    Some(p) if !next_in(Sub::Mixed) => {
                        values.extend([29, p]);
                        i += 1;
                    }
                    _ => {
                        values.push(28);
                        *sub = Sub::Mixed;
                    }
                },
                // In Punct, a character only Mixed has: back to Alpha first.
                _ => {
                    values.push(29);
                    *sub = Sub::Alpha;
                }
            }
        } else if let Some(p) = position(PUNCT, c) {
            let stay = next_in(Sub::Punct);
            match *sub {
                Sub::Alpha | Sub::Lower if stay => {
                    values.extend([28, 25]);
                    *sub = Sub::Punct;
                }
                Sub::Mixed if stay => {
                    values.push(25);
                    *sub = Sub::Punct;
                }
                _ => {
                    values.extend([29, p]);
                    i += 1;
                }
            }
        } else {
            unreachable!("text_run only lets text characters through");
        }
    }
    if values.len() % 2 == 1 {
        // A trailing shift to Punct pads the last codeword and reads as nothing.
        values.push(29);
    }
    out.extend(values.chunks(2).map(|p| u16::from(p[0]) * 30 + u16::from(p[1])));
}

fn position(set: &[u8], c: u8) -> Option<u8> {
    set.iter().position(|&s| s == c).map(|p| p as u8)
}

/// The value of `c` in a sub-mode, if it has one there.
fn value_in(sub: Sub, c: u8) -> Option<u8> {
    match sub {
        Sub::Alpha if c.is_ascii_uppercase() => Some(c - b'A'),
        Sub::Lower if c.is_ascii_lowercase() => Some(c - b'a'),
        Sub::Alpha | Sub::Lower | Sub::Mixed if c == b' ' => Some(26),
        Sub::Mixed => position(MIXED, c),
        Sub::Punct => position(PUNCT, c),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn widths(bits: u32) -> String {
        let mut out = String::new();
        let mut run = 0;
        let mut last = true;
        for i in (0..17).rev() {
            let b = bits >> i & 1 == 1;
            if b != last {
                out.push(char::from(b'0' + run));
                run = 0;
                last = b;
            }
            run += 1;
        }
        out.push(char::from(b'0' + run));
        out
    }

    #[test]
    fn table_starts_like_the_standard() {
        let t = patterns();
        assert!(t.iter().all(|c| c.len() == 929));
        assert_eq!(widths(t[0][0]), "31111136");
        assert_eq!(widths(t[0][1]), "41111144");
        assert_eq!(widths(t[0][2]), "51111152");
        assert_eq!(widths(t[1][0]), "51111125");
        assert_eq!(widths(t[2][0]), "21111155");
        // Every pattern is distinct within its cluster.
        for c in t {
            let mut s = c.clone();
            s.sort_unstable();
            s.dedup();
            assert_eq!(s.len(), 929);
        }
    }

    #[test]
    fn error_correction_matches_a_known_symbol() {
        // "HELLO" as made by another encoder: length 4, three text codewords, level 2.
        let data = [4, 214, 341, 449];
        assert_eq!(error_correction(&data, 8), [187, 453, 75, 910, 264, 321, 791, 104]);
    }

    #[test]
    fn text_compaction() {
        assert_eq!(encode(b"HELLO"), [214, 341, 449]);
        // Lower case latch, then a space.
        assert_eq!(encode(b"Ab c"), [27, 30 + 26, 2 * 30 + 29]);
    }

    #[test]
    fn numeric_compaction() {
        // 1 + "0000000000000" in base 900.
        let mut out = Vec::new();
        numeric(b"0000000000000", &mut out);
        let mut v: u128 = 0;
        for &w in &out {
            v = v * 900 + u128::from(w);
        }
        assert_eq!(v, 10_000_000_000_000);
    }

    #[test]
    fn errors_in_spanish() {
        assert!(pdf417("", 0, 255).is_err());
        assert!(pdf417("x", 31, 255).is_err());
        assert!(pdf417("x", 0, 9).is_err());
        assert!(pdf417(&"x".repeat(3000), 0, 255).is_err());
    }

    #[test]
    fn shape() {
        let Ok(Symbol::Matrix { w, h, dark, row_h }) = pdf417("PressCraft", 3, 2) else {
            panic!("symbol");
        };
        assert_eq!(w, 17 * 3 + 69);
        assert_eq!(dark.len(), w * h);
        assert_eq!(row_h, 3.0);
        assert!(h >= 3);
    }
}
