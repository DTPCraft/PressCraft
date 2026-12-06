//! MaxiCode (ISO/IEC 16023): 33 rows of hexagons (30 in even rows, 29 in odd rows, which sit
//! half a module to the right) around a bullseye. 144 six-bit codewords: a primary message of
//! 10 data and 10 check codewords next to the bullseye, and a secondary message whose
//! codewords alternate between two Reed-Solomon blocks, all over GF(64).

use super::Symbol;

const ROWS: usize = 33;
const COLS: usize = 30;

/// Numeric Shift (in every code set): the next five codewords hold nine digits.
const NS: u8 = 31;
/// Padding (in sets A and B).
const PAD: u8 = 33;
/// Latches and shifts. In every set 60, 61 and 62 shift to sets C, D and E (or, in that set
/// itself, lock it in); A and B shift to each other with 59 and latch with 63; C, D and E
/// latch to A with 58 and to B with 63.
const SHIFT_AB: u8 = 59;
const LATCH_AB: u8 = 63;
const LATCH_A: u8 = 58;
const LATCH_B: u8 = 63;
const TWO_SHIFT_A: u8 = 56;
const THREE_SHIFT_A: u8 = 57;

/// Makes a MaxiCode. Mode 4 (standard symbol) and 5 (more error correction) take any text in
/// Latin-1; modes 2 and 3 (structured carrier message) take `postal|country|service|message`
/// with a numeric postal code of up to 9 digits (mode 2) or up to 6 letters and digits
/// (mode 3), and country and service class numbers of up to 3 digits.
pub fn maxicode(data: &str, mode: u8) -> Result<Symbol, String> {
    let codewords = match mode {
        2 | 3 => structured(data, mode)?,
        4 | 5 => standard(data, mode)?,
        _ => return Err("MaxiCode admite los modos 2, 3, 4 y 5.".into()),
    };
    let mut dark = vec![false; ROWS * COLS];
    for (cell, d) in module_map().iter().zip(dark.iter_mut()) {
        *d = match *cell {
            Cell::Bit(b) => codewords[b / 6] >> (5 - b % 6) & 1 == 1,
            Cell::Dark => true,
            Cell::Light => false,
        };
    }
    Ok(Symbol::Hex { dark })
}

/// Modes 4 and 5: the mode, then the message from the primary into the secondary message.
fn standard(data: &str, mode: u8) -> Result<[u8; 144], String> {
    if data.is_empty() {
        return Err("Escribe los datos que guardará el código.".into());
    }
    let secondary_data = if mode == 5 { 68 } else { 84 };
    let message = encode(&latin1(data)?, 9 + secondary_data)?;
    let mut primary = [0u8; 10];
    primary[0] = mode;
    primary[1..].copy_from_slice(&message[..9]);
    Ok(assemble(primary, &message[9..]))
}

/// Modes 2 and 3: postal code, country and service class in the primary message, the text in
/// the secondary one.
fn structured(data: &str, mode: u8) -> Result<[u8; 144], String> {
    let parts: Vec<&str> = data.splitn(4, '|').collect();
    let [postal, country, service, message] = parts[..] else {
        return Err(
            "Para los modos 2 y 3 escribe código postal|país|servicio|mensaje.".into(),
        );
    };
    let number = |s: &str, what: &str| -> Result<u64, String> {
        let s = s.trim();
        if s.is_empty() || s.len() > 3 || !s.bytes().all(|b| b.is_ascii_digit()) {
            return Err(format!("El {what} debe ser un número de 1 a 3 cifras."));
        }
        Ok(s.parse().expect("digits"))
    };
    let country = number(country, "código de país")?;
    let service = number(service, "tipo de servicio")?;
    let postal = postal.trim();
    // Postal code and its length (mode 2) or six characters (mode 3) fill bits 4 to 39.
    let postal_bits: u64 = if mode == 2 {
        if postal.is_empty() || postal.len() > 9 || !postal.bytes().all(|b| b.is_ascii_digit()) {
            return Err(
                "En el modo 2 el código postal es de 1 a 9 cifras (usa el modo 3 si lleva letras)."
                    .into(),
            );
        }
        postal.parse::<u64>().expect("digits") | (postal.len() as u64) << 30
    } else {
        let upper = postal.to_ascii_uppercase();
        if postal.is_empty()
            || upper.len() > 6
            || !upper.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b' ')
        {
            return Err("En el modo 3 el código postal es de 1 a 6 letras o cifras.".into());
        }
        // Set A values, padded with spaces, the first character in the highest bits.
        format!("{upper:<6}")
            .bytes()
            .fold(0, |v, b| v << 6 | u64::from(value(Set::A, b).expect("set A")))
    };
    let bits = u64::from(mode) | postal_bits << 4 | country << 40 | service << 50;
    let mut primary = [0u8; 10];
    for (i, cw) in primary.iter_mut().enumerate() {
        *cw = (bits >> (6 * i) & 63) as u8;
    }
    let message = encode(&latin1(message)?, 84)?;
    Ok(assemble(primary, &message))
}

fn latin1(text: &str) -> Result<Vec<u8>, String> {
    text.chars()
        .map(|c| u8::try_from(u32::from(c)).ok())
        .collect::<Option<Vec<u8>>>()
        .ok_or_else(|| "MaxiCode solo admite caracteres latinos (ISO 8859-1).".into())
}

/// All 144 codewords: the primary message with its 10 check codewords, then the secondary
/// message, whose odd and even codewords each get half the check codewords (40 for 84 data
/// codewords, 56 for 68), interleaved the same way.
fn assemble(primary: [u8; 10], secondary: &[u8]) -> [u8; 144] {
    let mut out = [0u8; 144];
    out[..10].copy_from_slice(&primary);
    out[10..20].copy_from_slice(&check_words(&primary, 10));
    let data = secondary.len();
    let half_check = (124 - data) / 2;
    out[20..20 + data].copy_from_slice(secondary);
    for parity in 0..2 {
        let block: Vec<u8> = secondary.iter().skip(parity).step_by(2).copied().collect();
        for (j, c) in check_words(&block, half_check).into_iter().enumerate() {
            out[20 + data + 2 * j + parity] = c;
        }
    }
    out
}

// ---------------------------------------------------------------------------------------
// Reed-Solomon over GF(64) (x^6 + x + 1), generator (x - α)(x - α²)…(x - α^n)

fn gf_tables() -> ([u8; 63], [u8; 64]) {
    let mut exp = [0u8; 63];
    let mut log = [0u8; 64];
    let mut x = 1u16;
    for (i, e) in exp.iter_mut().enumerate() {
        *e = x as u8;
        log[x as usize] = i as u8;
        x <<= 1;
        if x & 64 != 0 {
            x ^= 0x43;
        }
    }
    (exp, log)
}

fn gf_mul(a: u8, b: u8, exp: &[u8; 63], log: &[u8; 64]) -> u8 {
    if a == 0 || b == 0 {
        0
    } else {
        exp[(log[a as usize] as usize + log[b as usize] as usize) % 63]
    }
}

fn check_words(data: &[u8], n: usize) -> Vec<u8> {
    let (exp, log) = gf_tables();
    let mut gen = vec![1u8];
    for i in 1..=n {
        let root = exp[i % 63];
        let mut next = vec![0u8; gen.len() + 1];
        for (j, &g) in gen.iter().enumerate() {
            next[j] ^= g;
            next[j + 1] ^= gf_mul(g, root, &exp, &log);
        }
        gen = next;
    }
    let mut rem = vec![0u8; n];
    for &d in data {
        let factor = d ^ rem[0];
        rem.rotate_left(1);
        rem[n - 1] = 0;
        for (r, &g) in rem.iter_mut().zip(&gen[1..]) {
            *r ^= gf_mul(g, factor, &exp, &log);
        }
    }
    rem
}

// ---------------------------------------------------------------------------------------
// Code sets

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Set {
    A,
    B,
    C,
    D,
    E,
}

/// The value of a Latin-1 character in a code set.
fn value(set: Set, c: u8) -> Option<u8> {
    let at = |list: &[u8], first: u8| list.iter().position(|&x| x == c).map(|p| first + p as u8);
    match set {
        Set::A => match c {
            b'\r' => Some(0),
            b'A'..=b'Z' => Some(c - b'A' + 1),
            0x1c..=0x1e => Some(c),
            b' ' => Some(32),
            b'"'..=b'/' => Some(c - b'"' + 34),
            b'0'..=b'9' => Some(c - b'0' + 48),
            b':' => Some(58),
            _ => None,
        },
        Set::B => match c {
            b'`' => Some(0),
            b'a'..=b'z' => Some(c - b'a' + 1),
            0x1c..=0x1e => Some(c),
            b'{' => Some(32),
            _ => at(b"}~\x7f;<=>?[\\]^_ ,./:@!|", 34),
        },
        Set::C => match c {
            0xc0..=0xda => Some(c - 0xc0),
            0x1c..=0x1e => Some(c),
            0xdb..=0xdf => Some(c - 0xdb + 32),
            0x80..=0x89 => Some(c - 0x80 + 48),
            b' ' => Some(59),
            _ => at(&[0xaa, 0xac, 0xb1, 0xb2, 0xb3, 0xb5, 0xb9, 0xba, 0xbc, 0xbd, 0xbe], 37),
        },
        Set::D => match c {
            0xe0..=0xfa => Some(c - 0xe0),
            0x1c..=0x1e => Some(c),
            0xfb..=0xff => Some(c - 0xfb + 32),
            0x8a..=0x94 => Some(c - 0x8a + 47),
            b' ' => Some(59),
            _ => at(&[0xa1, 0xa8, 0xab, 0xaf, 0xb0, 0xb4, 0xb7, 0xb8, 0xbb, 0xbf], 37),
        },
        Set::E => match c {
            0x00..=0x1a => Some(c),
            0x1b => Some(30),
            0x1c..=0x1f => Some(c + 4),
            0x95..=0x9e => Some(c - 0x95 + 48),
            b' ' => Some(59),
            _ => at(&[0x9f, 0xa0, 0xa2, 0xa3, 0xa4, 0xa5, 0xa6, 0xa7, 0xa9, 0xad, 0xae, 0xb6], 36),
        },
    }
}

/// The code that shifts to (or, from the set itself, locks in) C, D or E.
fn cde_code(set: Set) -> u8 {
    match set {
        Set::C => 60,
        Set::D => 61,
        _ => 62,
    }
}

/// The message as `len` codewords, starting in set A and padded.
fn encode(text: &[u8], len: usize) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity(len);
    let mut set = Set::A;
    let mut i = 0;
    while i < text.len() {
        let digits = text[i..].iter().take_while(|b| b.is_ascii_digit()).count();
        if digits >= 9 {
            let v = text[i..i + 9].iter().fold(0u32, |v, d| v * 10 + u32::from(d - b'0'));
            out.push(NS);
            out.extend((0..5).rev().map(|k| (v >> (6 * k) & 63) as u8));
            i += 9;
            continue;
        }
        let c = text[i];
        if let Some(v) = value(set, c) {
            out.push(v);
            i += 1;
            continue;
        }
        let target = [Set::A, Set::B, Set::C, Set::D, Set::E]
            .into_iter()
            .find(|&s| value(s, c).is_some())
            .expect("every Latin-1 character is in some set");
        let run = text[i..].iter().take_while(|&&b| value(target, b).is_some()).count();
        match (set, target) {
            (Set::A, Set::B) | (Set::B, Set::A) => {
                // B has shifts back to A for up to three characters.
                if run >= if set == Set::A { 2 } else { 4 } {
                    out.push(LATCH_AB);
                    set = target;
                } else if set == Set::B && run >= 2 {
                    // Two or three characters of A from B.
                    out.push(if run == 2 { TWO_SHIFT_A } else { THREE_SHIFT_A });
                    out.extend(text[i..i + run].iter().map(|&b| value(Set::A, b).expect("A")));
                    i += run;
                } else {
                    out.extend([SHIFT_AB, value(target, c).expect("target")]);
                    i += 1;
                }
            }
            (_, Set::C | Set::D | Set::E) => {
                let code = cde_code(target);
                if run >= 2 {
                    // Shift, then the target's own code locks it in.
                    out.extend([code, code]);
                    set = target;
                } else {
                    out.extend([code, value(target, c).expect("target")]);
                    i += 1;
                }
            }
            (_, Set::A) => {
                out.push(LATCH_A);
                set = Set::A;
            }
            (_, Set::B) => {
                out.push(LATCH_B);
                set = Set::B;
            }
        }
    }
    if out.len() < len && !matches!(set, Set::A | Set::B) {
        // Only A and B have the pad character.
        out.push(LATCH_A);
    }
    if out.len() > len {
        return Err("Demasiados datos para un MaxiCode.".into());
    }
    out.resize(len, PAD);
    Ok(out)
}

// ---------------------------------------------------------------------------------------
// Module map

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Cell {
    /// Bit `b % 6` (0 the most significant) of codeword `b / 6`.
    Bit(usize),
    Dark,
    Light,
}

/// Top left modules of the 3 × 2 blocks of primary codewords 9 to 19, next to the bullseye.
const PRIMARY_BLOCKS: [(usize, usize); 11] = [
    (12, 8),
    (18, 8),
    (21, 18),
    (21, 8),
    (9, 8),
    (12, 20),
    (18, 20),
    (18, 6),
    (12, 6),
    (9, 20),
    (21, 20),
];

/// Bits 0 to 53 (primary codewords 0 to 8), which wrap around the bullseye where whole
/// blocks don't fit: (row, column) in bit order.
const INNER: [(usize, usize); 54] = [
    (15, 19), (17, 19), (9, 16), (10, 16), (11, 17), (11, 16),
    (22, 13), (22, 12), (23, 13), (23, 12), (21, 17), (22, 16),
    (9, 13), (9, 12), (10, 13), (10, 12), (12, 10), (20, 10),
    (20, 18), (12, 19), (12, 18), (13, 19), (13, 18), (14, 19),
    (23, 15), (23, 14), (18, 19), (19, 19), (19, 18), (20, 19),
    (15, 8), (17, 8), (21, 10), (23, 11), (22, 15), (22, 14),
    (9, 15), (9, 14), (10, 15), (10, 14), (10, 10), (11, 10),
    (17, 21), (9, 19), (9, 18), (10, 19), (11, 19), (11, 18),
    (15, 6), (16, 6), (17, 7), (17, 6), (15, 21), (15, 20),
];

/// Dark modules of the orientation pattern (six groups of three around the bullseye, with
/// three, none, two, two, two and two dark) and the two filler modules at the top right.
const FIXED_DARK: [(usize, usize); 13] = [
    (9, 10),
    (9, 11),
    (10, 11),
    (15, 7),
    (16, 8),
    (16, 20),
    (17, 20),
    (22, 10),
    (23, 10),
    (22, 17),
    (23, 17),
    (0, 28),
    (0, 29),
];

/// What every module (row by row) shows. Codewords take 3 × 2 blocks, the most significant bit
/// at the block's top right, then right to left and down. The secondary message fills bands
/// of three rows, alternately left to right and right to left, around the primary message;
/// its last 8 codewords run down the two right columns.
fn module_map() -> [Cell; ROWS * COLS] {
    fn block(map: &mut [Cell; ROWS * COLS], row: usize, col: usize, cw: usize) {
        for m in 0..3 {
            map[(row + m) * COLS + col + 1] = Cell::Bit(6 * cw + 2 * m);
            map[(row + m) * COLS + col] = Cell::Bit(6 * cw + 2 * m + 1);
        }
    }
    let mut map = [Cell::Light; ROWS * COLS];
    let mut cw = 20;
    for band in 0..11 {
        let mut cols: Vec<usize> = match band {
            3 | 7 => vec![0, 2, 4, 6, 22, 24, 26],
            4..=6 => vec![0, 2, 4, 22, 24, 26],
            _ => (0..28).step_by(2).collect(),
        };
        if band % 2 == 1 {
            cols.reverse();
        }
        for col in cols {
            block(&mut map, 3 * band, col, cw);
            cw += 1;
        }
    }
    for (k, &(row, col)) in PRIMARY_BLOCKS.iter().enumerate() {
        block(&mut map, row, col, 9 + k);
    }
    for (b, &(row, col)) in INNER.iter().enumerate() {
        map[row * COLS + col] = Cell::Bit(b);
    }
    // Codewords 136 to 143: three modules per pair of rows down columns 28 and 29.
    for p in 0..16 {
        let first = 6 * 136 + 3 * p;
        map[(2 * p + 1) * COLS + 28] = Cell::Bit(first);
        map[(2 * p + 2) * COLS + 29] = Cell::Bit(first + 1);
        map[(2 * p + 2) * COLS + 28] = Cell::Bit(first + 2);
    }
    for &(row, col) in &FIXED_DARK {
        map[row * COLS + col] = Cell::Dark;
    }
    map
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Row and column of the bullseye's centre, and the distance between two modules in module
    /// widths (odd rows sit half a module to the right; rows are √3/2 apart).
    fn distance_to_centre(row: usize, col: usize) -> f64 {
        let x = col as f64 + if row % 2 == 1 { 0.5 } else { 0.0 } - 14.0;
        let y = (row as f64 - 16.0) * 3f64.sqrt() / 2.0;
        (x * x + y * y).sqrt()
    }

    #[test]
    fn module_map_holds_every_bit_once() {
        let map = module_map();
        let mut seen = vec![0; 864];
        for cell in map {
            if let Cell::Bit(b) = cell {
                seen[b] += 1;
            }
        }
        assert!(seen.iter().all(|&n| n == 1), "every one of the 864 bits exactly once");
        // 864 data + 18 orientation + 2 filler = 884 modules; the rest is the bullseye area
        // (90 modules) and the missing 30th module of the 16 odd rows.
        let light: Vec<usize> = (0..ROWS * COLS).filter(|&i| map[i] == Cell::Light).collect();
        assert_eq!(map.iter().filter(|c| **c == Cell::Dark).count(), 13);
        assert_eq!(light.len(), 990 - 864 - 13);
        let odd_ends = light.iter().filter(|&&i| (i / COLS) % 2 == 1 && i % COLS == 29).count();
        assert_eq!(odd_ends, 16);
        // Light orientation modules: none in the top right group, one in each two-dark group.
        let orientation_light = [(9, 17), (10, 17), (10, 18), (16, 7), (16, 21), (22, 11), (23, 16)];
        for (r, c) in orientation_light {
            assert_eq!(map[r * COLS + c], Cell::Light);
        }
        let bullseye: Vec<usize> = light
            .iter()
            .copied()
            .filter(|&i| !((i / COLS) % 2 == 1 && i % COLS == 29))
            .filter(|&i| !orientation_light.contains(&(i / COLS, i % COLS)))
            .collect();
        assert_eq!(bullseye.len(), 90);
        // The bullseye area is a disc around the centre and every data module lies outside it.
        assert!(bullseye.iter().all(|&i| distance_to_centre(i / COLS, i % COLS) < 5.6));
        for (i, cell) in map.iter().enumerate() {
            if matches!(cell, Cell::Bit(_)) {
                assert!(distance_to_centre(i / COLS, i % COLS) > 4.9, "module {i}");
            }
        }
        // The six orientation groups sit 60° apart at the same distance.
        let groups = [
            [(9, 10), (9, 11), (10, 11)],
            [(9, 17), (10, 17), (10, 18)],
            [(15, 7), (16, 7), (16, 8)],
            [(16, 20), (16, 21), (17, 20)],
            [(22, 10), (22, 11), (23, 10)],
            [(22, 17), (23, 16), (23, 17)],
        ];
        let mut angles: Vec<f64> = groups
            .iter()
            .map(|g| {
                let (mut x, mut y) = (0.0, 0.0);
                for &(r, c) in g {
                    x += c as f64 + if r % 2 == 1 { 0.5 } else { 0.0 } - 14.0;
                    y += (16.0 - r as f64) * 3f64.sqrt() / 2.0;
                }
                assert!(((x * x + y * y).sqrt() / 3.0 - 6.5).abs() < 0.05);
                y.atan2(x).to_degrees().rem_euclid(360.0)
            })
            .collect();
        angles.sort_by(f64::total_cmp);
        for pair in angles.windows(2) {
            assert!((pair[1] - pair[0] - 60.0).abs() < 0.5, "{angles:?}");
        }
    }

    /// Codewords read back from the modules through the map.
    fn read_back(dark: &[bool]) -> [u8; 144] {
        let mut cws = [0u8; 144];
        for (cell, &d) in module_map().iter().zip(dark) {
            if let (Cell::Bit(b), true) = (cell, d) {
                cws[b / 6] |= 1 << (5 - b % 6);
            }
        }
        cws
    }

    /// Whether data + check words form a codeword: zero at α^1..α^n.
    fn syndromes_zero(block: &[u8], n: usize) -> bool {
        let (exp, log) = gf_tables();
        (1..=n).all(|i| {
            let x = exp[i % 63];
            block.iter().fold(0u8, |acc, &c| gf_mul(acc, x, &exp, &log) ^ c) == 0
        })
    }

    /// A small decoder of the code sets (shifts, latches, locks, numeric shift, padding).
    fn decode_text(cws: &[u8]) -> Vec<u8> {
        let sets = [Set::A, Set::B, Set::C, Set::D, Set::E];
        let lookup = |set: Set, v: u8| (0..=255u8).find(|&c| value(set, c) == Some(v));
        let mut out = Vec::new();
        let (mut set, mut back, mut shift) = (Set::A, Set::A, 0);
        let mut i = 0;
        while i < cws.len() {
            let v = cws[i];
            i += 1;
            let mut shifted = false;
            match (set, v) {
                (_, NS) => {
                    let n = cws[i..i + 5].iter().fold(0u32, |a, &c| a << 6 | u32::from(c));
                    out.extend(format!("{n:09}").bytes());
                    i += 5;
                }
                (Set::A | Set::B, PAD) | (Set::E, 28 | 29) => {}
                (Set::A, 59) | (Set::B, 59) => {
                    back = set;
                    set = if set == Set::A { Set::B } else { Set::A };
                    shift = 1;
                    shifted = true;
                }
                (Set::B, 56 | 57) => {
                    back = set;
                    set = Set::A;
                    shift = (v - 54) as usize;
                    shifted = true;
                }
                (Set::A, 63) => set = Set::B,
                (Set::B, 63) => set = Set::A,
                (Set::C | Set::D | Set::E, 58) => set = Set::A,
                (Set::C | Set::D | Set::E, 63) => set = Set::B,
                (_, 60..=62) => {
                    let target = sets[(v - 58) as usize];
                    if target == set {
                        // Lock in: stay after the shift ends.
                        shift = 0;
                        back = set;
                    } else {
                        back = if shift > 0 { back } else { set };
                        set = target;
                        shift = 1;
                        shifted = true;
                    }
                }
                _ => out.push(lookup(set, v).unwrap_or_else(|| panic!("{v} in {set:?}"))),
            }
            if !shifted && shift > 0 {
                shift -= 1;
                if shift == 0 {
                    set = back;
                }
            }
        }
        out
    }

    fn symbol(data: &str, mode: u8) -> [u8; 144] {
        let Ok(Symbol::Hex { dark }) = maxicode(data, mode) else { panic!("symbol") };
        assert_eq!(dark.len(), ROWS * COLS);
        read_back(&dark)
    }

    #[test]
    fn mode_4_round_trip() {
        let text = "PressCraft MaxiCode: Mixed case, digits 123456789012 and symbols #$%&/!?@[]{}";
        let cws = symbol(text, 4);
        assert_eq!(cws[0], 4);
        assert!(syndromes_zero(&cws[..20], 10));
        let secondary = &cws[20..];
        let even: Vec<u8> = secondary.iter().step_by(2).copied().collect();
        let odd: Vec<u8> = secondary.iter().skip(1).step_by(2).copied().collect();
        assert!(syndromes_zero(&even, 20) && syndromes_zero(&odd, 20));
        let message: Vec<u8> = cws[1..10].iter().chain(&cws[20..104]).copied().collect();
        assert_eq!(decode_text(&message), text.as_bytes());
    }

    #[test]
    fn mode_5_round_trip() {
        let text = "Enhanced error correction";
        let cws = symbol(text, 5);
        assert_eq!(cws[0], 5);
        let secondary = &cws[20..];
        let even: Vec<u8> = secondary.iter().step_by(2).copied().collect();
        let odd: Vec<u8> = secondary.iter().skip(1).step_by(2).copied().collect();
        assert!(syndromes_zero(&even, 28) && syndromes_zero(&odd, 28));
        let message: Vec<u8> = cws[1..10].iter().chain(&cws[20..88]).copied().collect();
        assert_eq!(decode_text(&message), text.as_bytes());
    }

    #[test]
    fn latin1_sets() {
        let text = "Ñandú, pingüino, CORAZÓN, Èè, ±²³, ¿¡? control\u{1}\u{1b} \u{9f}\u{a0}¢ end";
        let cws = symbol(text, 4);
        let message: Vec<u8> = cws[1..10].iter().chain(&cws[20..104]).copied().collect();
        let expected: Vec<u8> = text.chars().map(|c| c as u32 as u8).collect();
        assert_eq!(decode_text(&message), expected);
        // Every Latin-1 character has exactly one home among C, D and E above 0x7F.
        for c in 0x80..=0xffu8 {
            let homes = [Set::C, Set::D, Set::E].iter().filter(|&&s| value(s, c).is_some()).count();
            assert_eq!(homes, 1, "{c:#x}");
        }
        for c in 0x20..0x7fu8 {
            assert!(value(Set::A, c).is_some() || value(Set::B, c).is_some(), "{c:#x}");
        }
    }

    /// Reads a field of the primary message as the standard lists it: 1-based bit numbers
    /// (bit 1 the most significant of the first codeword), most significant first.
    fn field(cws: &[u8], bits: &[usize]) -> u64 {
        bits.iter().fold(0, |v, &b| v << 1 | u64::from(cws[(b - 1) / 6] >> (5 - (b - 1) % 6) & 1))
    }

    #[test]
    fn structured_carrier_message() {
        let cws = symbol("152382802|840|1|Paquete de prueba", 2);
        assert_eq!(cws[0] & 15, 2);
        let postal = [33, 34, 35, 36, 25, 26, 27, 28, 29, 30, 19, 20, 21, 22, 23, 24, 13, 14, 15, 16, 17, 18, 7, 8, 9, 10, 11, 12, 1, 2];
        assert_eq!(field(&cws, &postal), 152382802);
        assert_eq!(field(&cws, &[39, 40, 41, 42, 31, 32]), 9);
        assert_eq!(field(&cws, &[53, 54, 43, 44, 45, 46, 47, 48, 37, 38]), 840);
        assert_eq!(field(&cws, &[55, 56, 57, 58, 59, 60, 49, 50, 51, 52]), 1);
        assert!(syndromes_zero(&cws[..20], 10));
        assert_eq!(decode_text(&cws[20..104]), b"Paquete de prueba");

        let cws = symbol("B1050|056|999|Mensaje", 3);
        assert_eq!(cws[0] & 15, 3);
        let chars = [
            [39, 40, 41, 42, 31, 32],
            [33, 34, 35, 36, 25, 26],
            [27, 28, 29, 30, 19, 20],
            [21, 22, 23, 24, 13, 14],
            [15, 16, 17, 18, 7, 8],
            [9, 10, 11, 12, 1, 2],
        ];
        let postal: Vec<u8> = chars
            .iter()
            .map(|bits| {
                let v = field(&cws, bits) as u8;
                (0..=255u8).find(|&c| value(Set::A, c) == Some(v)).expect("set A")
            })
            .collect();
        assert_eq!(postal, b"B1050 ");
        assert_eq!(field(&cws, &[53, 54, 43, 44, 45, 46, 47, 48, 37, 38]), 56);
        assert_eq!(field(&cws, &[55, 56, 57, 58, 59, 60, 49, 50, 51, 52]), 999);
    }

    #[test]
    fn errors_in_spanish() {
        assert!(maxicode("x", 1).is_err());
        assert!(maxicode("€", 4).is_err());
        assert!(maxicode(&"x".repeat(200), 4).is_err());
        assert!(maxicode("12345|840|001", 2).is_err());
        assert!(maxicode("ABC|840|001|x", 2).is_err());
        assert!(maxicode("ABCDEFG|840|001|x", 3).is_err());
        assert!(maxicode("12345|8400|001|x", 2).is_err());
        assert!(maxicode("", 4).is_err());
        assert!(maxicode("12345|840|001|", 2).is_ok());
    }

    #[test]
    fn capacity() {
        assert!(maxicode(&"A".repeat(93), 4).is_ok());
        assert!(maxicode(&"A".repeat(94), 4).is_err());
        assert!(maxicode(&"A".repeat(77), 5).is_ok());
        assert!(maxicode(&"A".repeat(78), 5).is_err());
        // Nine digits take six codewords.
        assert!(maxicode(&"123456789".repeat(15), 4).is_ok());
    }
}
