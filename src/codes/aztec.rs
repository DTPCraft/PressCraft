//! Aztec Code (ISO/IEC 24778): a square symbol grown in layers around a central bullseye.
//! Compact symbols (1 to 4 layers) have a two-ring bullseye; full-range ones (1 to 32 layers)
//! a three-ring one and a reference grid every 16 modules. A mode message around the
//! bullseye tells readers the size; Reed-Solomon codewords protect it and the data.

use super::Symbol;

/// Makes an Aztec Code: the smallest symbol whose error correction covers at least
/// `ecc_percent` of it plus three codewords.
pub fn aztec(data: &str, ecc_percent: u8) -> Result<Symbol, String> {
    if data.is_empty() {
        return Err("Escribe los datos que guardará el código.".into());
    }
    if ecc_percent > 90 {
        return Err("La corrección de errores de Aztec va del 0 al 90 %.".into());
    }
    let bits = encode(data.as_bytes());
    let (size, data_words, words) = choose(&bits, usize::from(ecc_percent))
        .ok_or_else(|| "Demasiados datos para un código Aztec.".to_string())?;
    Ok(draw(size, data_words, &words))
}

/// One of the symbol sizes.
#[derive(Clone, Copy, Debug)]
struct Size {
    compact: bool,
    layers: usize,
}

impl Size {
    /// Sides without the reference grid lines.
    fn base(self) -> usize {
        if self.compact {
            11 + 4 * self.layers
        } else {
            14 + 4 * self.layers
        }
    }

    /// Modules per side.
    fn side(self) -> usize {
        let base = self.base();
        if self.compact {
            base
        } else {
            // The central grid line, plus one each way every 15 modules of data.
            base + 1 + 2 * ((base / 2 - 1) / 15)
        }
    }

    /// Bits the layers hold.
    fn capacity(self) -> usize {
        (if self.compact { 88 } else { 112 } + 16 * self.layers) * self.layers
    }

    /// Codeword size in bits.
    fn word(self) -> usize {
        match self.layers {
            0..=2 => 6,
            3..=8 => 8,
            9..=22 => 10,
            _ => 12,
        }
    }

    /// The mode message counts data codewords in 6 bits (compact) or 11.
    fn max_data_words(self) -> usize {
        if self.compact {
            64
        } else {
            2048
        }
    }
}

/// The smallest size that fits, the number of data codewords and all the codewords (data,
/// then check words).
fn choose(bits: &[bool], ecc_percent: usize) -> Option<(Size, usize, Vec<u16>)> {
    let mut sizes: Vec<Size> = (1..=4)
        .map(|layers| Size { compact: true, layers })
        .chain((1..=32).map(|layers| Size { compact: false, layers }))
        .collect();
    // Smaller symbols first; at the same size a compact one holds more.
    sizes.sort_by_key(|s| (s.side(), !s.compact));
    for size in sizes {
        let word = size.word();
        let total = size.capacity() / word;
        let mut words = stuff(bits, word);
        let check = (total * ecc_percent).div_ceil(100) + 3;
        if words.len() > size.max_data_words() || words.len() + check > total {
            continue;
        }
        let data_words = words.len();
        let ecc = Gf::new(word).check_words(&words, total - data_words);
        words.extend(ecc);
        return Some((size, data_words, words));
    }
    None
}

/// Cuts the bits into codewords, never all zeros or all ones: when the first `word - 1` bits
/// are all equal, the last bit is their opposite and the data bit moves on to the next word.
/// The last word is padded with ones.
fn stuff(bits: &[bool], word: usize) -> Vec<u16> {
    let mut words = Vec::with_capacity(bits.len() / word + 1);
    let top = (1u16 << word) - 2;
    let mut i = 0;
    while i < bits.len() {
        let mut w = 0u16;
        for j in 0..word {
            w = w << 1 | u16::from(bits.get(i + j).copied().unwrap_or(true));
        }
        if w & top == top {
            words.push(top);
            i += word - 1;
        } else if w & top == 0 {
            words.push(1);
            i += word - 1;
        } else {
            words.push(w);
            i += word;
        }
    }
    words
}

/// The symbol for a size and its codewords.
fn draw(size: Size, data_words: usize, words: &[u16]) -> Symbol {
    let side = size.side();
    let c = side / 2;
    let mut dark = vec![false; side * side];
    let mut set = |x: usize, y: usize, on: bool| dark[y * side + x] = on;

    if !size.compact {
        // Reference grid: every 16 modules from the centre, dots on every other module.
        for j in (0..c).step_by(16) {
            for k in (c % 2..side).step_by(2) {
                for line in [c - j, c + j] {
                    set(line, k, true);
                    set(k, line, true);
                }
            }
        }
    }

    // Bullseye: dark rings at even distances from the centre, then the mode message ring.
    let ring = if size.compact { 5 } else { 7 };
    for y in c - ring..=c + ring {
        for x in c - ring..=c + ring {
            let d = x.abs_diff(c).max(y.abs_diff(c));
            set(x, y, d < ring && d % 2 == 0);
        }
    }
    // Orientation marks at the corners of the mode message ring: three, two, one and none.
    let (lo, hi) = (c - ring, c + ring);
    for (x, y) in [(lo, lo), (lo + 1, lo), (lo, lo + 1), (hi, lo), (hi, lo + 1), (hi, hi - 1)] {
        set(x, y, true);
    }

    // Mode message: the size in data words and layers, with its own check words, clockwise
    // from the top left, skipping the corners (and the grid line in full symbols).
    let mode = mode_message(size, data_words);
    let per_side = if size.compact { 7 } else { 10 };
    for i in 0..per_side {
        let offset = if size.compact { c - 3 + i } else { c - 5 + i + i / 5 };
        set(offset, lo, mode[i]);
        set(hi, offset, mode[i + per_side]);
        set(offset, hi, mode[3 * per_side - 1 - i]);
        set(lo, offset, mode[4 * per_side - 1 - i]);
    }

    // Data: start padding then every codeword, most significant bit first.
    let word = size.word();
    let pad = size.capacity() % word;
    let stream: Vec<bool> = std::iter::repeat_n(false, pad)
        .chain(words.iter().flat_map(|&w| (0..word).rev().map(move |b| w >> b & 1 == 1)))
        .collect();

    // Layers from the outside in, each a counterclockwise spiral of dominoes (two modules
    // across the layer) from its top left corner, down the left side first.
    let base = size.base();
    let place = |i: usize| -> usize {
        if size.compact {
            return i;
        }
        let half = base / 2;
        if i >= half {
            let j = i - half;
            c + 1 + j + j / 15
        } else {
            let j = half - 1 - i;
            c - 1 - j - j / 15
        }
    };
    let mut bit = stream.iter();
    for layer in 0..size.layers {
        let lo = 2 * layer;
        let hi = base - 1 - lo;
        let len = base - 2 - 4 * layer;
        for side_index in 0..4 {
            for j in 0..len {
                for k in 0..2 {
                    let (x, y) = match side_index {
                        0 => (lo + k, lo + j),
                        1 => (lo + j, hi - k),
                        2 => (hi - k, hi - j),
                        _ => (hi - j, lo + k),
                    };
                    let on = *bit.next().expect("the stream fills the layers");
                    set(place(x), place(y), on);
                }
            }
        }
    }
    Symbol::Matrix { w: side, h: side, dark, row_h: 1.0 }
}

/// The mode message bits: layers - 1 and data words - 1 (2 + 6 bits compact, 5 + 11 full),
/// as 4-bit words followed by 5 or 6 check words over GF(16).
fn mode_message(size: Size, data_words: usize) -> Vec<bool> {
    let (value, data_nibbles, check) = if size.compact {
        (((size.layers - 1) << 6) | (data_words - 1), 2, 5)
    } else {
        (((size.layers - 1) << 11) | (data_words - 1), 4, 6)
    };
    let nibbles: Vec<u16> = (0..data_nibbles)
        .rev()
        .map(|i| (value >> (4 * i) & 0xf) as u16)
        .collect();
    let gf = Gf::new(4);
    nibbles
        .iter()
        .copied()
        .chain(gf.check_words(&nibbles, check))
        .flat_map(|n| (0..4).rev().map(move |b| n >> b & 1 == 1))
        .collect()
}

// ---------------------------------------------------------------------------------------
// Reed-Solomon over GF(2^m)

struct Gf {
    exp: Vec<u16>,
    log: Vec<u16>,
}

impl Gf {
    /// The field for `bits`-bit words, with the primitive polynomial the standard gives it.
    fn new(bits: usize) -> Gf {
        let poly: u32 = match bits {
            4 => 0x13,
            6 => 0x43,
            8 => 0x12d,
            10 => 0x409,
            _ => 0x1069,
        };
        let size = 1usize << bits;
        let mut exp = vec![0u16; size];
        let mut log = vec![0u16; size];
        let mut x = 1u32;
        for (i, e) in exp.iter_mut().enumerate().take(size - 1) {
            *e = x as u16;
            log[x as usize] = i as u16;
            x <<= 1;
            if x as usize >= size {
                x ^= poly;
            }
        }
        Gf { exp, log }
    }

    fn mul(&self, a: u16, b: u16) -> u16 {
        if a == 0 || b == 0 {
            return 0;
        }
        let n = self.exp.len() - 1;
        self.exp[(self.log[a as usize] as usize + self.log[b as usize] as usize) % n]
    }

    /// `n` check words for `data`: the remainder of data·x^n divided by
    /// (x - α)(x - α²)…(x - α^n).
    fn check_words(&self, data: &[u16], n: usize) -> Vec<u16> {
        let mut gen = vec![1u16];
        for i in 1..=n {
            let root = self.exp[i % (self.exp.len() - 1)];
            let mut next = vec![0u16; gen.len() + 1];
            for (j, &g) in gen.iter().enumerate() {
                next[j] ^= g;
                next[j + 1] ^= self.mul(g, root);
            }
            gen = next;
        }
        let mut rem = vec![0u16; n];
        for &d in data {
            let factor = d ^ rem[0];
            rem.rotate_left(1);
            rem[n - 1] = 0;
            for (r, &g) in rem.iter_mut().zip(&gen[1..]) {
                *r ^= self.mul(g, factor);
            }
        }
        rem
    }
}

// ---------------------------------------------------------------------------------------
// High-level encoding

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Mode {
    Upper,
    Lower,
    Mixed,
    Punct,
    Digit,
}

const MODES: [Mode; 5] = [Mode::Upper, Mode::Lower, Mode::Digit, Mode::Mixed, Mode::Punct];

impl Mode {
    fn bits(self) -> usize {
        if self == Mode::Digit {
            4
        } else {
            5
        }
    }
}

/// The code of a character in a mode.
fn code(mode: Mode, b: u8) -> Option<u8> {
    match (mode, b) {
        (Mode::Upper | Mode::Lower | Mode::Mixed | Mode::Digit, b' ') => Some(1),
        (Mode::Upper, b'A'..=b'Z') => Some(b - b'A' + 2),
        (Mode::Lower, b'a'..=b'z') => Some(b - b'a' + 2),
        (Mode::Mixed, 1..=13) => Some(b + 1),
        (Mode::Mixed, 27..=31) => Some(b - 12),
        (Mode::Mixed, _) => {
            let at = b"@\\^_`|~\x7f".iter().position(|&m| m == b)?;
            Some(20 + at as u8)
        }
        (Mode::Punct, b'\r') => Some(1),
        (Mode::Punct, b'!'..=b'/') => Some(b - b'!' + 6),
        (Mode::Punct, b':'..=b'?') => Some(b - b':' + 21),
        (Mode::Punct, b'[') => Some(27),
        (Mode::Punct, b']') => Some(28),
        (Mode::Punct, b'{') => Some(29),
        (Mode::Punct, b'}') => Some(30),
        (Mode::Digit, b'0'..=b'9') => Some(b - b'0' + 2),
        (Mode::Digit, b',') => Some(12),
        (Mode::Digit, b'.') => Some(13),
        _ => None,
    }
}

/// Punctuation mode's two-character codes.
fn pair(bytes: &[u8], i: usize) -> Option<u8> {
    match bytes.get(i..i + 2)? {
        b"\r\n" => Some(2),
        b". " => Some(3),
        b", " => Some(4),
        b": " => Some(5),
        _ => None,
    }
}

/// Codes that latch from one mode to another, each in the bit width of the mode it's read in.
fn latch(from: Mode, to: Mode) -> &'static [(Mode, u8)] {
    use Mode::*;
    match (from, to) {
        (Upper, Lower) => &[(Upper, 28)],
        (Upper, Mixed) => &[(Upper, 29)],
        (Upper, Digit) => &[(Upper, 30)],
        (Upper, Punct) => &[(Upper, 29), (Mixed, 30)],
        // No latch from Lower to Upper: through Digit is the shortest way.
        (Lower, Upper) => &[(Lower, 30), (Digit, 14)],
        (Lower, Mixed) => &[(Lower, 29)],
        (Lower, Digit) => &[(Lower, 30)],
        (Lower, Punct) => &[(Lower, 29), (Mixed, 30)],
        (Mixed, Upper) => &[(Mixed, 29)],
        (Mixed, Lower) => &[(Mixed, 28)],
        (Mixed, Punct) => &[(Mixed, 30)],
        (Mixed, Digit) => &[(Mixed, 29), (Upper, 30)],
        (Punct, Upper) => &[(Punct, 31)],
        (Punct, Lower) => &[(Punct, 31), (Upper, 28)],
        (Punct, Mixed) => &[(Punct, 31), (Upper, 29)],
        (Punct, Digit) => &[(Punct, 31), (Upper, 30)],
        (Digit, Upper) => &[(Digit, 14)],
        (Digit, Lower) => &[(Digit, 14), (Upper, 28)],
        (Digit, Mixed) => &[(Digit, 14), (Upper, 29)],
        (Digit, Punct) => &[(Digit, 14), (Upper, 29), (Mixed, 30)],
        _ => &[],
    }
}

fn latch_cost(from: Mode, to: Mode) -> usize {
    latch(from, to).iter().map(|(m, _)| m.bits()).sum()
}

/// Characters from `i` that `mode` takes one after another (a punctuation pair counts two).
fn run(bytes: &[u8], mut i: usize, mode: Mode) -> usize {
    let start = i;
    while i < bytes.len() {
        if mode == Mode::Punct && pair(bytes, i).is_some() {
            i += 2;
        } else if code(mode, bytes[i]).is_some() {
            i += 1;
        } else {
            break;
        }
    }
    i - start
}

/// Whether some mode can write the byte (else it goes through binary shift).
fn encodable(bytes: &[u8], i: usize) -> bool {
    MODES.iter().any(|&m| code(m, bytes[i]).is_some()) || pair(bytes, i).is_some()
}

struct Bits(Vec<bool>);

impl Bits {
    fn put(&mut self, value: usize, n: usize) {
        self.0.extend((0..n).rev().map(|b| value >> b & 1 == 1));
    }
}

/// The message bits, from Upper mode where readers start.
fn encode(bytes: &[u8]) -> Vec<bool> {
    let mut out = Bits(Vec::with_capacity(bytes.len() * 6));
    if !bytes.is_ascii() {
        // ECI 26 (UTF-8): punctuation shift, FLG(2), then the digits "26".
        out.put(0, 5);
        out.put(0, 5);
        out.put(2, 3);
        out.put(2 + 2, 4);
        out.put(6 + 2, 4);
    }
    let mut mode = Mode::Upper;
    let mut i = 0;
    while i < bytes.len() {
        if mode == Mode::Punct {
            if let Some(p) = pair(bytes, i) {
                out.put(p.into(), 5);
                i += 2;
                continue;
            }
        }
        if let Some(v) = code(mode, bytes[i]) {
            out.put(v.into(), mode.bits());
            i += 1;
            continue;
        }
        if !encodable(bytes, i) {
            // Binary shift exists in Upper, Lower and Mixed only.
            if matches!(mode, Mode::Punct | Mode::Digit) {
                for &(m, v) in latch(mode, Mode::Upper) {
                    out.put(v.into(), m.bits());
                }
                mode = Mode::Upper;
            }
            let end = (i..bytes.len()).find(|&j| encodable(bytes, j)).unwrap_or(bytes.len());
            for chunk in bytes[i..end].chunks(2047 + 31) {
                out.put(31, 5);
                if chunk.len() <= 31 {
                    out.put(chunk.len(), 5);
                } else {
                    out.put(0, 5);
                    out.put(chunk.len() - 31, 11);
                }
                for &b in chunk {
                    out.put(b.into(), 8);
                }
            }
            i = end;
            continue;
        }
        // The mode that takes the most characters from here; ties go to the cheapest latch.
        let target = MODES
            .iter()
            .copied()
            .filter(|&m| m != mode)
            .max_by_key(|&m| (run(bytes, i, m), std::cmp::Reverse(latch_cost(mode, m))))
            .expect("some mode takes the character");
        let stretch = run(bytes, i, target);
        let shift = match (mode, target) {
            (Mode::Upper | Mode::Lower | Mode::Mixed | Mode::Digit, Mode::Punct) => Some(0),
            (Mode::Lower, Mode::Upper) => Some(28),
            (Mode::Digit, Mode::Upper) => Some(15),
            _ => None,
        };
        let one = if target == Mode::Punct && pair(bytes, i).is_some() { 2 } else { 1 };
        match shift {
            // A short stretch goes in with a shift, then back to the current mode.
            Some(s) if stretch < 3 || stretch == one => {
                out.put(s, mode.bits());
                let v = if one == 2 {
                    pair(bytes, i).expect("pair")
                } else {
                    code(target, bytes[i]).expect("target takes it")
                };
                out.put(v.into(), target.bits());
                i += one;
            }
            _ => {
                for &(m, v) in latch(mode, target) {
                    out.put(v.into(), m.bits());
                }
                mode = target;
            }
        }
    }
    out.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes() {
        let s = |compact, layers| Size { compact, layers }.side();
        assert_eq!([s(true, 1), s(true, 4)], [15, 27]);
        assert_eq!([s(false, 1), s(false, 4), s(false, 5), s(false, 12), s(false, 32)], [19, 31, 37, 67, 151]);
    }

    #[test]
    fn stuffing() {
        // 000000 → 000001 and the zero goes on.
        let bits = [false; 6];
        assert_eq!(stuff(&bits, 6), [0b000001, 0b011111]);
        // 11111 → 111110: the stuffed zero ends the data.
        assert_eq!(stuff(&[true; 5], 6), [0b111110]);
    }

    #[test]
    fn upper_text() {
        let bits = encode(b"AB");
        assert_eq!(bits.len(), 10);
    }

    #[test]
    fn errors_in_spanish() {
        assert!(aztec("", 23).is_err());
        assert!(aztec("x", 95).is_err());
        assert!(aztec(&"x".repeat(5000), 23).is_err());
    }
}
