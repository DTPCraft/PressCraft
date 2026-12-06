//! Linear (1D) barcodes. Each encoder checks its data and returns the symbol's own modules, left
//! to right, without quiet zones (the renderer adds them). Symbologies of narrow and wide
//! elements draw wide ones 3 modules wide, the ratio scanners tell apart most easily (MSI keeps
//! 2: each of its bits is 3 modules). All-digit codes ignore the spaces people type between
//! groups. `guards` ranges are half-open: (start, end) covers modules start..end.

use super::Symbol;

// ---------------------------------------------------------------------------------------------
// Shared helpers

const NO_DATA: &str = "No hay datos que codificar.";

/// Modules in a wide bar or space.
const WIDE: usize = 3;

/// A character as shown in an error message: control characters by their code point.
fn shown(c: char) -> String {
    if c.is_control() {
        format!("U+{:04X}", u32::from(c))
    } else {
        c.to_string()
    }
}

fn bad_char(name: &str, c: char) -> String {
    format!("{name} no admite «{}».", shown(c))
}

/// Spanish "or" before a number: "u" when the number's name starts with an o (8, 11).
fn or_before(n: usize) -> &'static str {
    if matches!(n, 8 | 11) {
        "u"
    } else {
        "o"
    }
}

/// Appends `n` modules of one colour.
fn run(m: &mut Vec<bool>, dark: bool, n: usize) {
    m.resize(m.len() + n, dark);
}

/// Appends the low `n` bits of `pattern`, most significant first; 1 is a bar.
fn bits(m: &mut Vec<bool>, pattern: u32, n: u32) {
    m.extend((0..n).rev().map(|i| (pattern >> i) & 1 == 1));
}

/// Appends `n` alternating elements, bar first, from a narrow/wide pattern whose most
/// significant bit is the first element (1 is wide).
fn narrow_wide(m: &mut Vec<bool>, pattern: u32, n: u32) {
    for i in 0..n {
        let wide = (pattern >> (n - 1 - i)) & 1 == 1;
        run(m, i % 2 == 0, if wide { WIDE } else { 1 });
    }
}

/// Appends bar and space widths written as digits (bar first).
fn widths(m: &mut Vec<bool>, pattern: &str) {
    for (i, w) in pattern.bytes().enumerate() {
        run(m, i % 2 == 0, usize::from(w - b'0'));
    }
}

/// A symbol of plain bars: no guards, all full height.
fn plain(modules: Vec<bool>, text: String) -> Symbol {
    Symbol::Linear { modules, text, guards: Vec::new(), tall: None }
}

/// The decimal digits in `data`, skipping the separators in `skip` (spaces people write
/// between groups of digits).
fn digits(name: &str, data: &str, skip: &[char]) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity(data.len());
    for c in data.chars().filter(|c| !skip.contains(c)) {
        let d = c.to_digit(10).ok_or_else(|| bad_char(name, c))?;
        out.push(d as u8);
    }
    if out.is_empty() {
        return Err(NO_DATA.into());
    }
    Ok(out)
}

fn digit_text(d: &[u8]) -> String {
    d.iter().map(|&x| char::from(b'0' + x)).collect()
}

/// The GS1 check digit (EAN, UPC, ITF): weights 3, 1, 3... from the rightmost digit.
fn mod10_check(d: &[u8]) -> u8 {
    let sum: u32 = d.iter().rev().zip([3, 1].iter().cycle()).map(|(&x, w)| u32::from(x) * w).sum();
    ((10 - sum % 10) % 10) as u8
}

/// `n` digits get their check digit appended; `n + 1` must already end with the right one.
fn checked(name: &str, mut d: Vec<u8>, n: usize) -> Result<Vec<u8>, String> {
    if d.len() == n {
        d.push(mod10_check(&d));
    } else if d.len() == n + 1 {
        let c = mod10_check(&d[..n]);
        if d[n] != c {
            return Err(format!(
                "El dígito de control de {name} no es correcto (debería ser {c})."
            ));
        }
    } else {
        return Err(format!("{name} necesita {n} {} {} cifras.", or_before(n + 1), n + 1));
    }
    Ok(d)
}

/// Sum of values weighted 1, 2... `cycle`, 1, 2... from the rightmost (Code 93, Code 11).
fn weighted(values: &[usize], cycle: usize) -> usize {
    values.iter().rev().enumerate().map(|(i, &v)| v * (i % cycle + 1)).sum()
}

// ---------------------------------------------------------------------------------------------
// Code 128

/// Bar and space widths of Code 128's values 0-102, the start codes A, B and C (103-105) and
/// the stop pattern with its final bar (106).
const C128: [&str; 107] = [
    "212222", "222122", "222221", "121223", "121322", "131222", "122213", "122312", "132212",
    "221213", "221312", "231212", "112232", "122132", "122231", "113222", "123122", "123221",
    "223211", "221132", "221231", "213212", "223112", "312131", "311222", "321122", "321221",
    "312212", "322112", "322211", "212123", "212321", "232121", "111323", "131123", "131321",
    "112313", "132113", "132311", "211313", "231113", "231311", "112133", "112331", "132131",
    "113123", "113321", "133121", "313121", "211331", "231131", "213113", "213311", "213131",
    "311123", "311321", "331121", "312113", "312311", "332111", "314111", "221411", "431111",
    "111224", "111422", "121124", "121421", "141122", "141221", "112214", "112412", "122114",
    "122411", "142112", "142211", "241211", "221114", "413111", "241112", "134111", "111242",
    "121142", "121241", "114212", "124112", "124211", "411212", "421112", "421211", "212141",
    "214121", "412121", "111143", "111341", "131141", "114113", "114311", "411113", "411311",
    "113141", "114131", "311141", "411131", "211412", "211214", "211232", "2331112",
];
const C128_FNC1: u8 = 102;
const C128_SHIFT: u8 = 98;
const C128_STOP: u8 = 106;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Set {
    A,
    B,
    C,
}

impl Set {
    const ALL: [Set; 3] = [Set::A, Set::B, Set::C];

    fn start(self) -> u8 {
        103 + self as u8
    }

    /// The value that latches to this set (the same from either of the other two).
    fn latch(self) -> u8 {
        match self {
            Set::A => 101,
            Set::B => 100,
            Set::C => 99,
        }
    }

    fn fnc4(self) -> u8 {
        if self == Set::A {
            101
        } else {
            100
        }
    }

    /// The set Shift borrows one character from.
    fn shifted(self) -> Set {
        if self == Set::A {
            Set::B
        } else {
            Set::A
        }
    }

    /// An ASCII byte's value in A (controls, space to _) or B (space to DEL).
    fn value(self, b: u8) -> Option<u8> {
        match self {
            Set::A if b < 32 => Some(b + 64),
            Set::A if b < 96 => Some(b - 32),
            Set::B if (32..128).contains(&b) => Some(b - 32),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Item {
    /// A byte: ASCII, or ISO 8859-1 (128-255, written with FNC4).
    Byte(u8),
    Fnc1,
}

/// The values that encode one item (or a digit pair in C) and where the data goes on.
#[derive(Clone, Copy, Debug)]
struct Emit {
    values: [u8; 2],
    len: usize,
    next: usize,
}

impl Emit {
    fn one(v: u8, next: usize) -> Self {
        Emit { values: [v, 0], len: 1, next }
    }

    fn two(a: u8, b: u8, next: usize) -> Self {
        Emit { values: [a, b], len: 2, next }
    }
}

/// How set `s` encodes the item at `i` without latching, if it can: a digit pair in C, a
/// character of the set, FNC4 + character, or Shift + a character of the other of A and B.
fn c128_emit(items: &[Item], i: usize, s: Set) -> Option<Emit> {
    match items[i] {
        Item::Fnc1 => Some(Emit::one(C128_FNC1, i + 1)),
        Item::Byte(a) if s == Set::C => match items.get(i + 1) {
            Some(&Item::Byte(b)) if a.is_ascii_digit() && b.is_ascii_digit() => {
                Some(Emit::one((a - b'0') * 10 + (b - b'0'), i + 2))
            }
            _ => None,
        },
        Item::Byte(b) => {
            if let Some(v) = s.value(b) {
                Some(Emit::one(v, i + 1))
            } else if let Some(v) = b.checked_sub(128).and_then(|low| s.value(low)) {
                Some(Emit::two(s.fnc4(), v, i + 1))
            } else {
                s.shifted().value(b).map(|v| Emit::two(C128_SHIFT, v, i + 1))
            }
        }
    }
}

/// The shortest run of values for `items`, start code first (dynamic programming over the
/// position and the current set, from the end).
fn c128_values(items: &[Item]) -> Vec<u8> {
    const NEVER: usize = usize::MAX / 4;
    let n = items.len();
    // cost[i][s]: fewest values for items[i..] with set s current at i; own[i][s] how s goes
    // on by itself, latch[i][s] the set to latch to first when that is shorter.
    let mut cost = vec![[0; 3]; n + 1];
    let mut own = vec![[None::<Emit>; 3]; n];
    let mut latch = vec![[None::<Set>; 3]; n];
    let mut stay = vec![[NEVER; 3]; n];
    for i in (0..n).rev() {
        for s in Set::ALL {
            if let Some(e) = c128_emit(items, i, s) {
                stay[i][s as usize] = e.len + cost[e.next][s as usize];
                own[i][s as usize] = Some(e);
            }
        }
        for s in Set::ALL {
            let mut best = stay[i][s as usize];
            for t in Set::ALL {
                if t != s && stay[i][t as usize] + 1 < best {
                    best = stay[i][t as usize] + 1;
                    latch[i][s as usize] = Some(t);
                }
            }
            cost[i][s as usize] = best;
        }
    }
    // Start in the set that is shortest without a latch (B first on ties, the usual one): a
    // latch right after the start is never shorter, and GS1 needs FNC1 straight after it.
    let first = |s: Set| stay.first().map_or(0, |row| row[s as usize]);
    let mut set = [Set::B, Set::C, Set::A].into_iter().min_by_key(|&s| first(s)).unwrap_or(Set::B);
    let mut out = vec![set.start()];
    let mut i = 0;
    while i < n {
        if let Some(t) = latch[i][set as usize] {
            out.push(t.latch());
            set = t;
        }
        // A latch is only chosen towards a set that can go on.
        let Some(e) = own[i][set as usize] else { break };
        out.extend_from_slice(&e.values[..e.len]);
        i = e.next;
    }
    out
}

/// GS1 element strings written with their application identifiers in brackets, e.g.
/// `(01)09501101530003(17)250101(10)AB12`: FNC1 first, and after every element of variable
/// length but the last. Text without brackets is encoded as written, after FNC1 (a GS
/// character, U+001D, separates elements there).
fn gs1_items(data: &str) -> Result<Vec<Item>, String> {
    const NAME: &str = "GS1-128";
    let byte = |c: char| {
        // GS1's character set 82.
        if c.is_ascii_alphanumeric() || "!\"%&'()*+,-./:;<=>?_".contains(c) {
            Ok(Item::Byte(c as u8))
        } else {
            Err(bad_char(NAME, c))
        }
    };
    let mut items = vec![Item::Fnc1];
    if !data.starts_with('(') {
        for c in data.chars() {
            items.push(if c == '\u{1d}' { Item::Fnc1 } else { byte(c)? });
        }
        return Ok(items);
    }
    let mut rest = data;
    while let Some(tail) = rest.strip_prefix('(') {
        let Some((ai, tail)) = tail.split_once(')') else {
            return Err("GS1-128: falta «)» tras un identificador.".into());
        };
        if !(2..=4).contains(&ai.len()) || !ai.bytes().all(|b| b.is_ascii_digit()) {
            return Err(format!("GS1-128: «({ai})» no es un identificador de aplicación."));
        }
        let (value, next) = tail.split_at(tail.find('(').unwrap_or(tail.len()));
        if value.is_empty() {
            return Err(format!("GS1-128: falta el dato de ({ai})."));
        }
        let fixed = gs1_predefined(ai);
        if let Some(len) = fixed {
            let want = len.saturating_sub(ai.len());
            if value.len() != want || !value.bytes().all(|b| b.is_ascii_digit()) {
                return Err(format!("GS1-128: ({ai}) necesita {want} cifras."));
            }
        }
        items.extend(ai.bytes().map(Item::Byte));
        for c in value.chars() {
            items.push(byte(c)?);
        }
        rest = next;
        if !rest.is_empty() && fixed.is_none() {
            items.push(Item::Fnc1);
        }
    }
    Ok(items)
}

/// Length (identifier and data) of the elements whose first two digits fix it, per the GS1
/// General Specifications: only these need no FNC1 after them.
fn gs1_predefined(ai: &str) -> Option<usize> {
    Some(match ai.get(..2)? {
        "00" => 20,
        "01" | "02" | "03" | "41" => 16,
        "04" => 18,
        "11" | "12" | "13" | "14" | "15" | "16" | "17" | "18" | "19" => 8,
        "20" => 4,
        "31" | "32" | "33" | "34" | "35" | "36" => 10,
        _ => return None,
    })
}

/// Code 128 (ISO/IEC 15417) with the shortest mix of sets A, B and C; ISO 8859-1 letters
/// (ñ, á...) go with FNC4. With `gs1`, GS1-128: see [`gs1_items`].
pub fn code128(data: &str, gs1: bool) -> Result<Symbol, String> {
    if data.is_empty() {
        return Err(NO_DATA.into());
    }
    let items = if gs1 {
        gs1_items(data)?
    } else {
        data.chars()
            .map(|c| u8::try_from(c).map(Item::Byte).map_err(|_| bad_char("Code 128", c)))
            .collect::<Result<Vec<_>, _>>()?
    };
    let mut values = c128_values(&items);
    let sum: usize = values.iter().enumerate().map(|(i, &v)| usize::from(v) * i.max(1)).sum();
    values.push((sum % 103) as u8);
    values.push(C128_STOP);
    let mut m = Vec::with_capacity(values.len() * 11 + 2);
    for &v in &values {
        widths(&mut m, C128[usize::from(v)]);
    }
    Ok(plain(m, data.to_string()))
}

// ---------------------------------------------------------------------------------------------
// Code 39 and Code 93

/// The 43 characters of Code 39 and Code 93, in value order.
const C39_CHARS: &[u8; 43] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ-. $/+%";

/// Code 39's characters as 9 narrow/wide elements (first bar in bit 8).
const C39: [u32; 43] = [
    0x034, 0x121, 0x061, 0x160, 0x031, 0x130, 0x070, 0x025, 0x124, 0x064, 0x109, 0x049, 0x148,
    0x019, 0x118, 0x058, 0x00D, 0x10C, 0x04C, 0x01C, 0x103, 0x043, 0x142, 0x013, 0x112, 0x052,
    0x007, 0x106, 0x046, 0x016, 0x181, 0x0C1, 0x1C0, 0x091, 0x190, 0x0D0, 0x085, 0x184, 0x0C4,
    0x0A8, 0x0A2, 0x08A, 0x02A,
];
/// Code 39's start and stop character, `*`.
const C39_STAR: u32 = 0x094;

fn c39_value(b: u8) -> Option<usize> {
    C39_CHARS.iter().position(|&x| x == b)
}

/// How full ASCII writes an ASCII byte: a shift character ($ % / +) and a capital, or None and
/// the byte itself (space, - . digits and capitals).
fn full_ascii_pair(b: u8) -> (Option<u8>, u8) {
    match b {
        0 => (Some(b'%'), b'U'),
        1..=26 => (Some(b'$'), b'A' + b - 1),
        27..=31 => (Some(b'%'), b'A' + b - 27),
        b'!'..=b',' => (Some(b'/'), b'A' + b - b'!'),
        b'/' => (Some(b'/'), b'O'),
        b':' => (Some(b'/'), b'Z'),
        b';'..=b'?' => (Some(b'%'), b'F' + b - b';'),
        b'@' => (Some(b'%'), b'V'),
        b'['..=b'_' => (Some(b'%'), b'K' + b - b'['),
        b'`' => (Some(b'%'), b'W'),
        b'a'..=b'z' => (Some(b'+'), b - 32),
        b'{'..=127 => (Some(b'%'), b'P' + b - b'{'),
        _ => (None, b),
    }
}

/// Code 39 (ISO/IEC 16388): `*` start and stop, a narrow space between characters. `check`
/// adds the mod-43 check character; `full_ascii` writes any ASCII character with the standard
/// pairs ($A, %U, /A, +A...). The text has no asterisks.
pub fn code39(data: &str, check: bool, full_ascii: bool) -> Result<Symbol, String> {
    if data.is_empty() {
        return Err(NO_DATA.into());
    }
    let mut values = Vec::with_capacity(data.len());
    for c in data.chars() {
        let byte = u8::try_from(c).ok().filter(u8::is_ascii);
        if full_ascii {
            let Some(b) = byte else { return Err(bad_char("Code 39", c)) };
            let (shift, base) = full_ascii_pair(b);
            values.extend(shift.into_iter().chain([base]).filter_map(c39_value));
        } else {
            match byte.and_then(c39_value) {
                Some(v) => values.push(v),
                None if byte.is_some() => {
                    return Err(format!("Code 39 no admite «{}» sin ASCII completo.", shown(c)))
                }
                None => return Err(bad_char("Code 39", c)),
            }
        }
    }
    if check {
        values.push(values.iter().sum::<usize>() % 43);
    }
    let mut m = Vec::with_capacity((values.len() + 2) * 16);
    narrow_wide(&mut m, C39_STAR, 9);
    for &v in &values {
        run(&mut m, false, 1);
        narrow_wide(&mut m, C39[v], 9);
    }
    run(&mut m, false, 1);
    narrow_wide(&mut m, C39_STAR, 9);
    Ok(plain(m, data.to_string()))
}

/// Code 93's 9-module patterns: the 43 characters, the shifts ($) (%) (/) (+) and the start
/// and stop character.
const C93: [u32; 48] = [
    0x114, 0x148, 0x144, 0x142, 0x128, 0x124, 0x122, 0x150, 0x112, 0x10A, 0x1A8, 0x1A4, 0x1A2,
    0x194, 0x192, 0x18A, 0x168, 0x164, 0x162, 0x134, 0x11A, 0x158, 0x14C, 0x146, 0x12C, 0x116,
    0x1B4, 0x1B2, 0x1AC, 0x1A6, 0x196, 0x19A, 0x16C, 0x166, 0x136, 0x13A, 0x12E, 0x1D4, 0x1D2,
    0x1CA, 0x16E, 0x176, 0x1AE, 0x126, 0x1DA, 0x1D6, 0x132, 0x15E,
];
const C93_START_STOP: usize = 47;

/// Code 93: check characters C and K, a termination bar after the stop. `full_ascii` writes
/// other ASCII characters with the shifts ($) (%) (/) (+); its own 43 stay as they are.
pub fn code93(data: &str, full_ascii: bool) -> Result<Symbol, String> {
    if data.is_empty() {
        return Err(NO_DATA.into());
    }
    let mut values = Vec::with_capacity(data.len() + 2);
    for c in data.chars() {
        let byte = u8::try_from(c).ok().filter(u8::is_ascii);
        if let Some(v) = byte.and_then(c39_value) {
            values.push(v);
            continue;
        }
        match byte {
            Some(b) if full_ascii => {
                let (shift, base) = full_ascii_pair(b);
                let shift = shift.and_then(|s| b"$%/+".iter().position(|&x| x == s));
                values.extend(shift.map(|s| 43 + s).into_iter().chain(c39_value(base)));
            }
            Some(_) => return Err(format!("Code 93 no admite «{}» sin ASCII completo.", shown(c))),
            None => return Err(bad_char("Code 93", c)),
        }
    }
    values.push(weighted(&values, 20) % 47);
    values.push(weighted(&values, 15) % 47);
    let mut m = Vec::with_capacity((values.len() + 2) * 9 + 1);
    bits(&mut m, C93[C93_START_STOP], 9);
    for &v in &values {
        bits(&mut m, C93[v], 9);
    }
    bits(&mut m, C93[C93_START_STOP], 9);
    run(&mut m, true, 1);
    Ok(plain(m, data.to_string()))
}

// ---------------------------------------------------------------------------------------------
// Codabar

const CODABAR_CHARS: &[u8; 20] = b"0123456789-$:/.+ABCD";
/// Codabar's characters as 7 narrow/wide elements (first bar in bit 6).
const CODABAR: [u32; 20] = [
    0x03, 0x06, 0x09, 0x60, 0x12, 0x42, 0x21, 0x24, 0x30, 0x48, 0x0C, 0x18, 0x45, 0x51, 0x54, 0x15,
    0x1A, 0x29, 0x0B, 0x0E,
];

/// Codabar: digits and `- $ : / . +` between a start and a stop character (A, B, C or D);
/// data without them gets A and B. A narrow space separates characters.
pub fn codabar(data: &str) -> Result<Symbol, String> {
    const ENDS: &str = "Codabar necesita A, B, C o D al principio y al final.";
    let chars: Vec<char> = data.chars().map(|c| c.to_ascii_uppercase()).collect();
    let is_end = |c: &char| matches!(c, 'A'..='D');
    let starts = chars.first().is_some_and(is_end);
    let ends = chars.last().is_some_and(is_end);
    let full = match (starts, ends) {
        _ if chars.is_empty() => return Err(NO_DATA.into()),
        (true, true) if chars.len() >= 2 => chars,
        (false, false) => [vec!['A'], chars, vec!['B']].concat(),
        _ => return Err(ENDS.into()),
    };
    if full.len() < 3 {
        return Err(NO_DATA.into());
    }
    let mut m = Vec::with_capacity(full.len() * 11);
    for (i, &c) in full.iter().enumerate() {
        let inner = i > 0 && i + 1 < full.len();
        if inner && is_end(&c) {
            return Err(ENDS.into());
        }
        let v = u8::try_from(c)
            .ok()
            .and_then(|b| CODABAR_CHARS.iter().position(|&x| x == b))
            .ok_or_else(|| bad_char("Codabar", c))?;
        if i > 0 {
            run(&mut m, false, 1);
        }
        narrow_wide(&mut m, CODABAR[v], 7);
    }
    Ok(plain(m, data.to_string()))
}

// ---------------------------------------------------------------------------------------------
// 2 of 5 family

/// Each digit's five elements, two of them wide (first element in bit 4).
const TWO_OF_FIVE: [u32; 10] =
    [0b00110, 0b10001, 0b01001, 0b11000, 0b00101, 0b10100, 0b01100, 0b00011, 0b10010, 0b01010];

/// Interleaved 2 of 5 bars for an even number of digits: each pair's first digit in the bars,
/// the second in the spaces between them.
fn itf_modules(d: &[u8]) -> Vec<bool> {
    let mut m = Vec::with_capacity(d.len() * 9 + 9);
    bits(&mut m, 0b1010, 4);
    for pair in d.chunks_exact(2) {
        let (bars, spaces) = (TWO_OF_FIVE[usize::from(pair[0])], TWO_OF_FIVE[usize::from(pair[1])]);
        for k in (0..5).rev() {
            run(&mut m, true, if (bars >> k) & 1 == 1 { WIDE } else { 1 });
            run(&mut m, false, if (spaces >> k) & 1 == 1 { WIDE } else { 1 });
        }
    }
    run(&mut m, true, WIDE);
    run(&mut m, false, 1);
    run(&mut m, true, 1);
    m
}

/// Interleaved 2 of 5: `check` appends the mod-10 check digit, then a leading 0 makes the
/// count even. The text shows every digit encoded.
pub fn itf(data: &str, check: bool) -> Result<Symbol, String> {
    let mut d = digits("ITF", data, &[' '])?;
    if check {
        d.push(mod10_check(&d));
    }
    if d.len() % 2 == 1 {
        d.insert(0, 0);
    }
    Ok(plain(itf_modules(&d), digit_text(&d)))
}

/// ITF-14: 13 digits (check digit added) or 14 (check digit verified). No bearer bars.
pub fn itf14(data: &str) -> Result<Symbol, String> {
    let d = checked("ITF-14", digits("ITF-14", data, &[' '])?, 13)?;
    Ok(plain(itf_modules(&d), digit_text(&d)))
}

/// Standard (Industrial) 2 of 5: only the bars carry data, every space is narrow.
pub fn standard2of5(data: &str) -> Result<Symbol, String> {
    let d = digits("Standard 2 of 5", data, &[' '])?;
    let mut m = Vec::with_capacity(d.len() * 14 + 19);
    widths(&mut m, "313111");
    for &x in &d {
        let p = TWO_OF_FIVE[usize::from(x)];
        for k in (0..5).rev() {
            run(&mut m, true, if (p >> k) & 1 == 1 { WIDE } else { 1 });
            run(&mut m, false, 1);
        }
    }
    widths(&mut m, "31113");
    Ok(plain(m, digit_text(&d)))
}

// ---------------------------------------------------------------------------------------------
// Code 11 and MSI Plessey

const C11_CHARS: &[u8; 11] = b"0123456789-";
/// Code 11's characters and the start/stop character as 5 narrow/wide elements (bit 4 first).
const C11: [u32; 12] = [
    0b00001, 0b10001, 0b01001, 0b11000, 0b00101, 0b10100, 0b01100, 0b00011, 0b10010, 0b10000,
    0b00100, 0b00110,
];
const C11_START_STOP: usize = 11;

/// Code 11: digits and `-`, check character C (weights 1-10) and, from 10 characters, K
/// (weights 1-9). The text shows the data without them.
pub fn code11(data: &str) -> Result<Symbol, String> {
    if data.is_empty() {
        return Err(NO_DATA.into());
    }
    let mut values = data
        .chars()
        .map(|c| {
            u8::try_from(c)
                .ok()
                .and_then(|b| C11_CHARS.iter().position(|&x| x == b))
                .ok_or_else(|| bad_char("Code 11", c))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let long = values.len() >= 10;
    values.push(weighted(&values, 10) % 11);
    if long {
        values.push(weighted(&values, 9) % 11);
    }
    let mut m = Vec::with_capacity((values.len() + 2) * 10);
    narrow_wide(&mut m, C11[C11_START_STOP], 5);
    for &v in &values {
        run(&mut m, false, 1);
        narrow_wide(&mut m, C11[v], 5);
    }
    run(&mut m, false, 1);
    narrow_wide(&mut m, C11[C11_START_STOP], 5);
    Ok(plain(m, data.to_string()))
}

/// MSI's mod 10 (Luhn): every other digit doubled, from the rightmost.
fn luhn_check(d: &[u8]) -> u8 {
    let sum: u32 = d
        .iter()
        .rev()
        .enumerate()
        .map(|(i, &x)| {
            let x = u32::from(x) * if i % 2 == 0 { 2 } else { 1 };
            x / 10 + x % 10
        })
        .sum();
    ((10 - sum % 10) % 10) as u8
}

/// MSI Plessey with its mod-10 check digit: each digit is 4 bits, most significant first; a 0
/// bit is a narrow bar and a wide space, a 1 bit the opposite (wide = 2 narrow, as each bit
/// takes 3 modules).
pub fn msi(data: &str) -> Result<Symbol, String> {
    let mut d = digits("MSI", data, &[' '])?;
    d.push(luhn_check(&d));
    let mut m = Vec::with_capacity(d.len() * 12 + 7);
    bits(&mut m, 0b110, 3);
    for &x in &d {
        for k in (0..4).rev() {
            bits(&mut m, if (x >> k) & 1 == 1 { 0b110 } else { 0b100 }, 3);
        }
    }
    bits(&mut m, 0b1001, 4);
    Ok(plain(m, digit_text(&d)))
}

// ---------------------------------------------------------------------------------------------
// EAN and UPC

/// L (odd parity) patterns; R is their complement and G (even parity) R reversed.
const EAN_L: [u32; 10] = [0x0D, 0x19, 0x13, 0x3D, 0x23, 0x31, 0x2F, 0x3B, 0x37, 0x0B];
/// Which of EAN-13's left six digits use G, by its first digit (most significant bit first).
const EAN13_PARITY: [u32; 10] = [0x00, 0x0B, 0x0D, 0x0E, 0x13, 0x19, 0x1C, 0x15, 0x16, 0x1A];
/// Which of UPC-E's six digits use G (even parity) in number system 0, by the check digit;
/// number system 1 uses the opposite.
const UPCE_PARITY: [u32; 10] = [0x38, 0x34, 0x32, 0x31, 0x2C, 0x26, 0x23, 0x2A, 0x29, 0x25];

fn ean_r(d: u8) -> u32 {
    !EAN_L[usize::from(d)] & 0x7F
}

fn ean_g(d: u8) -> u32 {
    ean_r(d).reverse_bits() >> 25
}

/// Digits of a left half: L, or G where `parity` has a 1 (most significant bit first).
fn ean_left(m: &mut Vec<bool>, d: &[u8], parity: u32) {
    for (i, &x) in d.iter().enumerate() {
        let g = (parity >> (d.len() - 1 - i)) & 1 == 1;
        bits(m, if g { ean_g(x) } else { EAN_L[usize::from(x)] }, 7);
    }
}

fn ean_right(m: &mut Vec<bool>, d: &[u8]) {
    for &x in d {
        bits(m, ean_r(x), 7);
    }
}

/// EAN-13's 95 modules for 13 digits: the first digit sets the left half's parities.
fn ean13_modules(d: &[u8]) -> Vec<bool> {
    let mut m = Vec::with_capacity(95);
    bits(&mut m, 0b101, 3);
    ean_left(&mut m, &d[1..7], EAN13_PARITY[usize::from(d[0])]);
    bits(&mut m, 0b01010, 5);
    ean_right(&mut m, &d[7..13]);
    bits(&mut m, 0b101, 3);
    m
}

/// EAN-13: 12 digits (check digit added) or 13 (check digit verified).
pub fn ean13(data: &str) -> Result<Symbol, String> {
    let d = checked("EAN-13", digits("EAN-13", data, &[' '])?, 12)?;
    Ok(ean13_symbol(&d))
}

fn ean13_symbol(d: &[u8]) -> Symbol {
    Symbol::Linear {
        modules: ean13_modules(d),
        text: digit_text(d),
        guards: vec![(0, 3), (45, 50), (92, 95)],
        tall: None,
    }
}

/// EAN-8: 7 digits (check digit added) or 8 (check digit verified).
pub fn ean8(data: &str) -> Result<Symbol, String> {
    let d = checked("EAN-8", digits("EAN-8", data, &[' '])?, 7)?;
    let mut m = Vec::with_capacity(67);
    bits(&mut m, 0b101, 3);
    ean_left(&mut m, &d[..4], 0);
    bits(&mut m, 0b01010, 5);
    ean_right(&mut m, &d[4..]);
    bits(&mut m, 0b101, 3);
    Ok(Symbol::Linear {
        modules: m,
        text: digit_text(&d),
        guards: vec![(0, 3), (31, 36), (64, 67)],
        tall: None,
    })
}

/// UPC-A: 11 digits (check digit added) or 12 (check digit verified). It is EAN-13 with a
/// leading 0; the first and last digits' bars are drawn long, like the guards.
pub fn upca(data: &str) -> Result<Symbol, String> {
    let d = checked("UPC-A", digits("UPC-A", data, &[' '])?, 11)?;
    let full: Vec<u8> = std::iter::once(0).chain(d.iter().copied()).collect();
    Ok(Symbol::Linear {
        modules: ean13_modules(&full),
        text: digit_text(&d),
        guards: vec![(0, 10), (45, 50), (85, 95)],
        tall: None,
    })
}

/// The UPC-A (without its check digit) a UPC-E stands for.
fn upce_expand(ns: u8, e: [u8; 6]) -> [u8; 11] {
    let [d1, d2, d3, d4, d5, d6] = e;
    let body = match d6 {
        0..=2 => [d1, d2, d6, 0, 0, 0, 0, d3, d4, d5],
        3 => [d1, d2, d3, 0, 0, 0, 0, 0, d4, d5],
        4 => [d1, d2, d3, d4, 0, 0, 0, 0, 0, d5],
        _ => [d1, d2, d3, d4, d5, 0, 0, 0, 0, d6],
    };
    let mut out = [ns; 11];
    out[1..].copy_from_slice(&body);
    out
}

/// The six UPC-E digits for a UPC-A's manufacturer and product codes (5 + 5 digits), when
/// its zeros allow it.
fn upce_compress(a: &[u8]) -> Option<[u8; 6]> {
    let (m, p) = a.split_at(5);
    if m[3..] == [0, 0] && m[2] <= 2 && p[..2] == [0, 0] {
        Some([m[0], m[1], p[2], p[3], p[4], m[2]])
    } else if m[3..] == [0, 0] && p[..3] == [0, 0, 0] {
        Some([m[0], m[1], m[2], p[3], p[4], 3])
    } else if m[4] == 0 && p[..4] == [0, 0, 0, 0] {
        Some([m[0], m[1], m[2], m[3], p[4], 4])
    } else if p[..4] == [0, 0, 0, 0] && p[4] >= 5 {
        Some([m[0], m[1], m[2], m[3], m[4], p[4]])
    } else {
        None
    }
}

/// UPC-E (zero-suppressed UPC-A): 6 digits (number system 0), 7 (number system and 6), 8
/// (with the check digit, verified) or a 12-digit UPC-A that can be compressed. The check
/// digit comes from the expanded UPC-A; the text is the 8 digits.
pub fn upce(data: &str) -> Result<Symbol, String> {
    const NAME: &str = "UPC-E";
    let d = digits(NAME, data, &[' '])?;
    let six = |s: &[u8]| -> [u8; 6] {
        let mut out = [0; 6];
        out.copy_from_slice(s);
        out
    };
    let (ns, e, given) = match d.len() {
        6 => (0, six(&d), None),
        7 => (d[0], six(&d[1..]), None),
        8 => (d[0], six(&d[1..7]), Some(d[7])),
        12 => {
            let c = mod10_check(&d[..11]);
            if d[11] != c {
                return Err(format!(
                    "El dígito de control de UPC-A no es correcto (debería ser {c})."
                ));
            }
            let e = upce_compress(&d[1..11]).ok_or("Este UPC-A no se puede comprimir en UPC-E.")?;
            (d[0], e, None)
        }
        _ => return Err("UPC-E necesita 6, 7 u 8 cifras, o un UPC-A de 12.".into()),
    };
    if ns > 1 {
        return Err("UPC-E solo admite el sistema de numeración 0 o 1.".into());
    }
    let c = mod10_check(&upce_expand(ns, e));
    if given.is_some_and(|g| g != c) {
        return Err(format!("El dígito de control de {NAME} no es correcto (debería ser {c})."));
    }
    let parity = UPCE_PARITY[usize::from(c)] ^ if ns == 1 { 0x3F } else { 0 };
    let mut m = Vec::with_capacity(51);
    bits(&mut m, 0b101, 3);
    ean_left(&mut m, &e, parity);
    bits(&mut m, 0b010101, 6);
    let all: Vec<u8> = [&[ns][..], &e, &[c]].concat();
    Ok(Symbol::Linear {
        modules: m,
        text: digit_text(&all),
        guards: vec![(0, 3), (45, 51)],
        tall: None,
    })
}

/// An ISBN-10 or ISBN-13 (hyphens, spaces and an "ISBN" label allowed) as its EAN-13: an
/// ISBN-10 becomes 978 + its first nine digits + a new check digit.
pub fn isbn13(data: &str) -> Result<Symbol, String> {
    let mut rest = data.trim();
    if rest.get(..4).is_some_and(|h| h.eq_ignore_ascii_case("isbn")) {
        rest = &rest[4..];
        rest = rest.strip_prefix("-13").or_else(|| rest.strip_prefix("-10")).unwrap_or(rest);
        rest = rest.trim_start_matches(|c: char| c == ':' || c.is_whitespace());
    }
    let mut d = Vec::with_capacity(13);
    for c in rest.chars().filter(|&c| c != '-' && !c.is_whitespace()) {
        match c.to_digit(10) {
            Some(v) => d.push(v as u8),
            // X (ten) is only an ISBN-10's check digit.
            None if matches!(c, 'X' | 'x') && d.len() == 9 => d.push(10),
            None => return Err(bad_char("ISBN", c)),
        }
    }
    let ean = match d.len() {
        0 => return Err(NO_DATA.into()),
        10 => {
            let sum: u32 = d[..9].iter().zip((2..=10).rev()).map(|(&x, w)| u32::from(x) * w).sum();
            let c = ((11 - sum % 11) % 11) as u8;
            if d[9] != c {
                let shown = if c == 10 { 'X' } else { char::from(b'0' + c) };
                return Err(format!(
                    "El dígito de control del ISBN no es correcto (debería ser {shown})."
                ));
            }
            let mut ean = [&[9, 7, 8][..], &d[..9]].concat();
            ean.push(mod10_check(&ean));
            ean
        }
        13 if d.contains(&10) => return Err(bad_char("ISBN", 'X')),
        13 => {
            if !d.starts_with(&[9, 7, 8]) && !d.starts_with(&[9, 7, 9]) {
                return Err("Un ISBN de 13 cifras empieza por 978 o 979.".into());
            }
            let c = mod10_check(&d[..12]);
            if d[12] != c {
                return Err(format!(
                    "El dígito de control del ISBN no es correcto (debería ser {c})."
                ));
            }
            d
        }
        _ => return Err("El ISBN necesita 10 o 13 cifras.".into()),
    };
    Ok(ean13_symbol(&ean))
}

// ---------------------------------------------------------------------------------------------
// USPS postal codes and Pharmacode

/// POSTNET digits as five bars, 1 full height (two per digit, weights 7 4 2 1 0); PLANET's are
/// the opposite.
const POSTNET: [u32; 10] =
    [0b11000, 0b00011, 0b00101, 0b00110, 0b01001, 0b01010, 0b01100, 0b10001, 0b10010, 0b10100];

/// POSTNET or PLANET: the digits and their mod-10 check digit between two full-height frame
/// bars; each bar is a dark module followed by a light one (none after the last).
fn postal(name: &str, data: &str, lengths: &[usize], planet: bool) -> Result<Symbol, String> {
    let mut d = digits(name, data, &['-', ' '])?;
    if !lengths.contains(&d.len()) {
        let list = match lengths {
            [a, b, c] => format!("{a}, {b} {} {c}", or_before(*c)),
            [a, b] => format!("{a} {} {b}", or_before(*b)),
            _ => String::new(),
        };
        return Err(format!("{name} necesita {list} cifras."));
    }
    let text = digit_text(&d);
    let sum: u32 = d.iter().map(|&x| u32::from(x)).sum();
    d.push(((10 - sum % 10) % 10) as u8);
    let flip = if planet { 0b11111 } else { 0 };
    let mut full = vec![true];
    for &x in &d {
        let p = POSTNET[usize::from(x)] ^ flip;
        full.extend((0..5).rev().map(|k| (p >> k) & 1 == 1));
    }
    full.push(true);
    let mut modules = Vec::with_capacity(full.len() * 2);
    let mut tall = Vec::with_capacity(full.len() * 2);
    for (i, &f) in full.iter().enumerate() {
        if i > 0 {
            modules.push(false);
            tall.push(false);
        }
        modules.push(true);
        tall.push(f);
    }
    Ok(Symbol::Linear { modules, text, guards: Vec::new(), tall: Some(tall) })
}

/// USPS POSTNET: a ZIP code of 5, 9 or 11 digits (hyphens allowed) and its check digit.
pub fn postnet(data: &str) -> Result<Symbol, String> {
    postal("POSTNET", data, &[5, 9, 11], false)
}

/// USPS PLANET: 11 or 13 digits and their check digit.
pub fn planet(data: &str) -> Result<Symbol, String> {
    postal("PLANET", data, &[11, 13], true)
}

/// One-track Pharmacode for 3 to 131070: bars from the right are worth 2^i when narrow and
/// 2^(i+1) when wide. Narrow bars are 1 module, wide bars 3, spaces 2.
pub fn pharmacode(data: &str) -> Result<Symbol, String> {
    const RANGE: &str = "Pharmacode admite valores de 3 a 131070.";
    let d = digits("Pharmacode", data.trim(), &[])?;
    let value = d.iter().try_fold(0u32, |v, &x| v.checked_mul(10)?.checked_add(u32::from(x)));
    let value = value.filter(|v| (3..=131_070).contains(v)).ok_or(RANGE)?;
    // Bars come out right to left: an even remainder needs a wide bar.
    let mut wide = Vec::new();
    let mut n = value;
    while n > 0 {
        let w = n % 2 == 0;
        wide.push(w);
        n = (n - if w { 2 } else { 1 }) / 2;
    }
    let mut m = Vec::with_capacity(wide.len() * 5);
    for (i, &w) in wide.iter().rev().enumerate() {
        if i > 0 {
            run(&mut m, false, 2);
        }
        run(&mut m, true, if w { 3 } else { 1 });
    }
    Ok(plain(m, value.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ones(m: &[bool]) -> String {
        m.iter().map(|&b| if b { '1' } else { '0' }).collect()
    }

    fn modules(s: &Symbol) -> String {
        match s {
            Symbol::Linear { modules, .. } => ones(modules),
            _ => panic!("not linear"),
        }
    }

    fn text(s: &Symbol) -> &str {
        match s {
            Symbol::Linear { text, .. } => text,
            _ => panic!("not linear"),
        }
    }

    #[test]
    fn code128_table_is_well_formed() {
        for (v, p) in C128.iter().enumerate() {
            let w: Vec<u32> = p.bytes().map(|b| u32::from(b - b'0')).collect();
            let total: u32 = w.iter().sum();
            assert_eq!(total, if v == 106 { 13 } else { 11 }, "value {v}");
            // Bars add up to an even number of modules, spaces to an odd one.
            let bars: u32 = w.iter().step_by(2).sum();
            assert_eq!(bars % 2, 0, "value {v}");
        }
        let mut sorted = C128.to_vec();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), 107);
    }

    #[test]
    fn code128_picks_the_shortest_sets() {
        let items = |s: &str| s.bytes().map(Item::Byte).collect::<Vec<_>>();
        // Start C and pairs.
        assert_eq!(c128_values(&items("123456")), vec![105, 12, 34, 56]);
        // Odd digits: B is as short as C + latch, and preferred.
        assert_eq!(c128_values(&items("123")), vec![104, 17, 18, 19]);
        // Four digits at the end are worth a latch to C.
        assert_eq!(c128_values(&items("AB1234")), vec![104, 33, 34, 99, 12, 34]);
        // A control character in B data: Shift, not a latch.
        assert_eq!(c128_values(&items("a\tb")), vec![104, 65, 98, 73, 66]);
        // Several controls: start in A.
        assert_eq!(c128_values(&items("\t\tA")), vec![103, 73, 73, 33]);
        // Latin-1 letters: FNC4 + the character 128 below.
        assert_eq!(c128_values(&[Item::Byte(0xF1)]), vec![104, 100, 81]);
    }

    #[test]
    fn code128_known_symbol() {
        // "Wikipedia" in set B: Start B (104), W i k i p e d i a (55 73 75 73 80 69 68 73 65),
        // check (104 + 1*55 + 2*73 + 3*75 + 4*73 + 5*80 + 6*69 + 7*68 + 8*73 + 9*65) mod 103
        // = 3281 mod 103 = 88, stop.
        let s = code128("Wikipedia", false).unwrap();
        let mut want = String::new();
        for v in [104usize, 55, 73, 75, 73, 80, 69, 68, 73, 65, 88, 106] {
            for (i, w) in C128[v].bytes().enumerate() {
                for _ in 0..(w - b'0') {
                    want.push(if i % 2 == 0 { '1' } else { '0' });
                }
            }
        }
        assert_eq!(modules(&s), want);
        assert_eq!(text(&s), "Wikipedia");
    }

    #[test]
    fn gs1_inserts_fnc1_after_variable_elements() {
        let items = gs1_items("(01)09501101530003(10)AB12(21)X").unwrap();
        let fnc1: Vec<usize> =
            items.iter().enumerate().filter(|&(_, it)| *it == Item::Fnc1).map(|(i, _)| i).collect();
        // First, and after "10AB12" (variable, not last); none after (01) or the last element.
        assert_eq!(fnc1, vec![0, 1 + 16 + 6]);
        let v = c128_values(&items);
        assert_eq!(&v[..2], &[105, 102]);
        assert!(gs1_items("(01)123").is_err());
        assert!(gs1_items("(1)5").is_err());
        assert!(gs1_items("(10)A B").is_err());
    }

    #[test]
    fn msi_1234567() {
        // MSI Plessey "1234567": Luhn check 4 (odd places from the right 1357 * 2 = 2714,
        // digits 2+7+1+4 = 14, plus 2+4+6 = 26, 10 - 6 = 4). Start 110, each digit's 4 bits
        // (0 = 100, 1 = 110), stop 1001.
        let s = msi("1234567").unwrap();
        let want = [
            "110",
            "100100100110", // 1 = 0001
            "100100110100", // 2 = 0010
            "100100110110", // 3 = 0011
            "100110100100", // 4 = 0100
            "100110100110", // 5 = 0101
            "100110110100", // 6 = 0110
            "100110110110", // 7 = 0111
            "100110100100", // check 4 = 0100
            "1001",
        ]
        .concat();
        assert_eq!(modules(&s), want);
        assert_eq!(text(&s), "12345674");
    }

    #[test]
    fn code11_123_45() {
        // Code 11 "123-45": C = (5*1 + 4*2 + 10*3 + 3*4 + 2*5 + 1*6) mod 11 = 71 mod 11 = 5;
        // under 10 characters, so no K. Elements bar/space/bar/space/bar, wide = 3, a narrow
        // space between characters.
        let star = "101110001"; // n n w w n
        let c = |s: &str| s.to_string();
        let want = [
            c(star),
            c("111010111"), // 1 = w n n n w
            c("100010111"), // 2 = n w n n w
            c("111000101"), // 3 = w w n n n
            c("1011101"),   // - = n n w n n
            c("101110111"), // 4 = n n w n w
            c("111011101"), // 5 = w n w n n
            c("111011101"), // C = 5
            c(star),
        ]
        .join("0");
        let s = code11("123-45").unwrap();
        assert_eq!(modules(&s), want);
        assert_eq!(text(&s), "123-45");
    }

    #[test]
    fn code11_k_from_ten_characters() {
        // "1234567890": C = 210 mod 11 = 1; K over "12345678901" with weights 1-9 from the
        // right = 229 mod 11 = 9.
        let s = code11("1234567890").unwrap();
        let star = "101110001";
        let zero = "1010111"; // 0 = n n n n w
        let one = "111010111"; // 1 = w n n n w
        let nine = "1110101"; // 9 = w n n n n
        let m = modules(&s);
        // ... 9, 0, C = 1, K = 9, stop.
        let tail = [nine, zero, one, nine, star].join("0");
        assert!(m.ends_with(&tail), "{m}");
        assert_eq!(weighted(&[1, 2, 3, 4, 5, 6, 7, 8, 9, 0], 10) % 11, 1);
        assert_eq!(weighted(&[1, 2, 3, 4, 5, 6, 7, 8, 9, 0, 1], 9) % 11, 9);
        // Nine characters get no K: "123456789" has C = 165 mod 11 = 0, then the stop.
        // Widths: start 9, digits 1-8 are 9 modules, 9 and 0 are 7, gaps 1.
        let short = modules(&code11("123456789").unwrap());
        assert!(short.ends_with(&[nine, zero, star].join("0")), "{short}");
        assert_eq!(short.len(), 9 + 8 * 10 + 8 + 8 + 1 + 9);
    }

    #[test]
    fn standard2of5_12() {
        // Start = wide, wide, narrow bars; each digit 5 bars (2 wide) with narrow spaces;
        // stop = wide, narrow, wide bars.
        let want = [
            "1110111010",     // start 3 1 3 1 1 1
            "11101010101110", // 1 = w n n n w
            "10111010101110", // 2 = n w n n w
            "111010111",      // stop 3 1 1 1 3
        ]
        .concat();
        let s = standard2of5("12").unwrap();
        assert_eq!(modules(&s), want);
    }

    /// The modules, and each bar's height (1 full, 0 half) in order.
    fn tall(s: &Symbol) -> (String, String) {
        let Symbol::Linear { modules, tall: Some(t), .. } = s else { panic!("no tall bars") };
        assert_eq!(modules.len(), t.len());
        let mut bars = String::new();
        for (i, (&m, &t)) in modules.iter().zip(t).enumerate() {
            if m {
                assert_eq!(i % 2, 0, "bars every other module");
                bars.push(if t { '1' } else { '0' });
            }
        }
        (ones(modules), bars)
    }

    #[test]
    fn postnet_12345() {
        // Digits 1 2 3 4 5 sum 15, check 5. Frame, 00011 00101 00110 01001 01010, check
        // 01010, frame (1 = full bar).
        let s = postnet("12345").unwrap();
        let (m, bars) = tall(&s);
        assert_eq!(bars, ["1", "00011", "00101", "00110", "01001", "01010", "01010", "1"].concat());
        assert_eq!(m, "10".repeat(31) + "1");
        assert_eq!(text(&s), "12345");
        assert!(postnet("12345-6789").is_ok());
        assert_eq!(postnet("1234").unwrap_err(), "POSTNET necesita 5, 9 u 11 cifras.");
    }

    #[test]
    fn planet_12345678901() {
        // Sum 46, check 4. PLANET digits have 3 full bars: 1 11100, 2 11010, 3 11001,
        // 4 10110, 5 10101, 6 10011, 7 01110, 8 01101, 9 01011, 0 00111.
        let s = planet("12345678901").unwrap();
        let (_, bars) = tall(&s);
        let want = [
            "1", "11100", "11010", "11001", "10110", "10101", "10011", "01110", "01101", "01011",
            "00111", "11100", "10110", "1",
        ]
        .concat();
        assert_eq!(bars, want);
        assert_eq!(planet("123").unwrap_err(), "PLANET necesita 11 o 13 cifras.");
    }

    #[test]
    fn pharmacode_1234() {
        // 1234 = bars from the right W W N N W N W W N N (2+4+4+8+32+32+128+256+256+512),
        // so left to right N N W W N W N N W W.
        let want = ["1", "1", "111", "111", "1", "111", "1", "1", "111", "111"].join("00");
        assert_eq!(modules(&pharmacode("1234").unwrap()), want);
        assert_eq!(modules(&pharmacode("3").unwrap()), "1001");
        assert_eq!(modules(&pharmacode("131070").unwrap()), vec!["111"; 16].join("00"));
        assert!(pharmacode("2").is_err());
        assert!(pharmacode("131071").is_err());
        assert!(pharmacode("99999999999").is_err());
    }

    #[test]
    fn ean_checks() {
        assert_eq!(text(&ean13("590123412345").unwrap()), "5901234123457");
        assert_eq!(
            ean13("5901234123450").unwrap_err(),
            "El dígito de control de EAN-13 no es correcto (debería ser 7)."
        );
        assert_eq!(ean13("123").unwrap_err(), "EAN-13 necesita 12 o 13 cifras.");
        assert_eq!(ean8("123").unwrap_err(), "EAN-8 necesita 7 u 8 cifras.");
        assert_eq!(ean13("59012341234A").unwrap_err(), "EAN-13 no admite «A».");
        assert_eq!(ean13("").unwrap_err(), NO_DATA);
        assert_eq!(text(&upca("03600029145").unwrap()), "036000291452");
        assert_eq!(text(&isbn13("0-306-40615-2").unwrap()), "9780306406157");
        assert_eq!(text(&isbn13("ISBN 978-0-306-40615-7").unwrap()), "9780306406157");
        assert_eq!(text(&isbn13("0-8044-2957-X").unwrap()), "9780804429573");
        assert!(isbn13("0-306-40615-3").is_err());
    }

    #[test]
    fn ean13_known_modules() {
        // 5901234123457: first digit 5 = L G G L L G for 9 0 1 2 3 4, then R for 123457.
        let want = [
            "101",     // start guard
            "0001011", // 9 L
            "0100111", // 0 G
            "0110011", // 1 G
            "0010011", // 2 L
            "0111101", // 3 L
            "0011101", // 4 G
            "01010",   // middle guard
            "1100110", // 1 R
            "1101100", // 2 R
            "1000010", // 3 R
            "1011100", // 4 R
            "1001110", // 5 R
            "1000100", // 7 R
            "101",     // end guard
        ]
        .concat();
        assert_eq!(modules(&ean13("5901234123457").unwrap()), want);
    }

    #[test]
    fn upce_expands_and_compresses() {
        assert_eq!(upce_expand(0, [1, 2, 3, 4, 5, 6]), [0, 1, 2, 3, 4, 5, 0, 0, 0, 0, 6]);
        assert_eq!(text(&upce("123456").unwrap()), "01234565");
        assert_eq!(text(&upce("012345000065").unwrap()), "01234565");
        assert!(upce("01234560").is_err());
        assert!(upce("012345678905").is_err());
        assert!(upce("2123456").is_err());
        // Every compressible UPC-A comes back from its UPC-E.
        for last in 0..10u8 {
            for x in 0..1000u32 {
                let six = [
                    (x / 100) as u8,
                    (x / 10 % 10) as u8,
                    (x % 10) as u8,
                    ((x * 7) % 10) as u8,
                    ((x * 3) % 10) as u8,
                    last,
                ];
                let a = upce_expand(0, six);
                let e = upce_compress(&a[1..]).expect("compressible");
                assert_eq!(upce_expand(0, e), a, "{six:?}");
            }
        }
    }

    #[test]
    fn errors_name_the_first_bad_character() {
        assert_eq!(code39("AB€", false, false).unwrap_err(), "Code 39 no admite «€».");
        assert_eq!(
            code39("abc", false, false).unwrap_err(),
            "Code 39 no admite «a» sin ASCII completo."
        );
        assert_eq!(code128("日本", false).unwrap_err(), "Code 128 no admite «日».");
        assert_eq!(
            codabar("12A34").unwrap_err(),
            "Codabar necesita A, B, C o D al principio y al final."
        );
        assert_eq!(code11("12a").unwrap_err(), "Code 11 no admite «a».");
        assert_eq!(itf("12\u{7}", false).unwrap_err(), "ITF no admite «U+0007».");
        assert_eq!(text(&itf("12 34", false).unwrap()), "1234");
        assert_eq!(itf(" ", false).unwrap_err(), NO_DATA);
        assert_eq!(code93("", false).unwrap_err(), NO_DATA);
    }
}
