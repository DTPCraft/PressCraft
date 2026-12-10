//! Writing aids for PressCraft: Hunspell-compatible spell checking, MyThes thesaurus,
//! dictionary discovery, personal dictionary, autocorrect, AutoText, counts and a cheap
//! language guess. Standard library only; the interface is Spanish, the code is not tied to
//! any window toolkit.
//!
//! How checking works: the `.dic` stems live in one hash table (never expanded); a word is
//! looked up as is, then by stripping prefixes and suffixes backwards (two levels of suffix,
//! prefix + suffix, continuation classes) and finally as a compound. Capitalisation follows
//! Hunspell: "Madrid" accepts "MADRID" but not "madrid", "casa" accepts "Casa" and "CASA".
//!
//! Read the dictionaries in place (LibreOffice, ONLYOFFICE, the system); never copy them.

#![allow(dead_code)]

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::hash::{BuildHasherDefault, Hasher};
use std::io::{BufRead, BufReader, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

// ---------------------------------------------------------------------------------------------
// Small tools: a fast hasher and an arena-backed string table
// ---------------------------------------------------------------------------------------------

/// FxHash-style hasher (fast, not for untrusted keys; the keys here are dictionary words).
#[derive(Default, Clone, Copy)]
struct Fx(u64);

const FX_SEED: u64 = 0x51_7c_c1_b7_27_22_0a_95;

impl Fx {
    #[inline]
    fn add(&mut self, w: u64) {
        self.0 = (self.0.rotate_left(5) ^ w).wrapping_mul(FX_SEED);
    }
}

impl Hasher for Fx {
    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        let mut b = bytes;
        while b.len() >= 8 {
            let mut a = [0u8; 8];
            a.copy_from_slice(&b[..8]);
            self.add(u64::from_le_bytes(a));
            b = &b[8..];
        }
        if b.len() >= 4 {
            let mut a = [0u8; 4];
            a.copy_from_slice(&b[..4]);
            self.add(u32::from_le_bytes(a) as u64);
            b = &b[4..];
        }
        for &x in b {
            self.add(x as u64);
        }
    }
    #[inline]
    fn write_u8(&mut self, i: u8) {
        self.add(i as u64)
    }
    #[inline]
    fn write_u32(&mut self, i: u32) {
        self.add(i as u64)
    }
    #[inline]
    fn write_u64(&mut self, i: u64) {
        self.add(i)
    }
    #[inline]
    fn write_usize(&mut self, i: usize) {
        self.add(i as u64)
    }
    #[inline]
    fn finish(&self) -> u64 {
        self.0
    }
}

type FastMap<K, V> = HashMap<K, V, BuildHasherDefault<Fx>>;
type FastSet<K> = HashSet<K, BuildHasherDefault<Fx>>;

/// Hash of a string with well mixed low bits (the tables below use a power-of-two mask).
#[inline]
fn hash_str(s: &str) -> u64 {
    let mut h = Fx(0);
    h.write(s.as_bytes());
    let x = h.0;
    let x = (x ^ (x >> 32)).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    x ^ (x >> 29)
}

#[derive(Clone, Copy)]
struct Ent {
    off: u32,
    len: u32,
    val: u32,
}

/// Strings stored one after another in a single buffer, found through an open-addressing table.
/// The same string may be stored several times (homonyms); `find` yields every value.
#[derive(Default, Clone)]
struct StrTable {
    arena: String,
    ents: Vec<Ent>,
    slots: Vec<u32>,
    mask: usize,
}

struct Finder<'a> {
    t: &'a StrTable,
    w: &'a str,
    pos: usize,
}

impl<'a> Iterator for Finder<'a> {
    type Item = u32;
    #[inline]
    fn next(&mut self) -> Option<u32> {
        if self.t.slots.is_empty() {
            return None;
        }
        loop {
            let s = self.t.slots[self.pos];
            if s == 0 {
                return None;
            }
            self.pos = (self.pos + 1) & self.t.mask;
            let e = &self.t.ents[(s - 1) as usize];
            if e.len as usize == self.w.len() {
                let a = e.off as usize;
                if self.t.arena.as_bytes()[a..a + e.len as usize] == *self.w.as_bytes() {
                    return Some(e.val);
                }
            }
        }
    }
}

impl StrTable {
    fn with_capacity(n: usize) -> StrTable {
        let mut t = StrTable::default();
        t.rebuild((n.max(8) * 2).next_power_of_two());
        t.ents.reserve(n);
        t
    }

    fn rebuild(&mut self, size: usize) {
        self.slots = vec![0u32; size];
        self.mask = size - 1;
        for i in 0..self.ents.len() {
            let e = self.ents[i];
            let a = e.off as usize;
            let w = &self.arena[a..a + e.len as usize];
            let mut p = (hash_str(w) as usize) & self.mask;
            while self.slots[p] != 0 {
                p = (p + 1) & self.mask;
            }
            self.slots[p] = (i + 1) as u32;
        }
    }

    /// Stores `w` with a value; false when the table would outgrow 32-bit offsets.
    fn insert(&mut self, w: &str, val: u32) -> bool {
        if self.arena.len() + w.len() >= u32::MAX as usize - 1 || self.ents.len() >= (u32::MAX / 4) as usize {
            return false;
        }
        if self.slots.is_empty() || (self.ents.len() + 1) * 2 > self.slots.len() {
            let n = (self.slots.len() * 2).max(16);
            self.rebuild(n);
        }
        let off = self.arena.len() as u32;
        self.arena.push_str(w);
        self.ents.push(Ent { off, len: w.len() as u32, val });
        let idx = self.ents.len() as u32;
        let mut p = (hash_str(w) as usize) & self.mask;
        while self.slots[p] != 0 {
            p = (p + 1) & self.mask;
        }
        self.slots[p] = idx;
        true
    }

    #[inline]
    fn find<'a>(&'a self, w: &'a str) -> Finder<'a> {
        let pos = if self.slots.is_empty() { 0 } else { (hash_str(w) as usize) & self.mask };
        Finder { t: self, w, pos }
    }

    #[inline]
    fn contains(&self, w: &str) -> bool {
        self.find(w).next().is_some()
    }

    #[inline]
    fn first(&self, w: &str) -> Option<u32> {
        self.find(w).next()
    }

    fn len(&self) -> usize {
        self.ents.len()
    }

    fn text(&self, e: &Ent) -> &str {
        let a = e.off as usize;
        &self.arena[a..a + e.len as usize]
    }
}

// ---------------------------------------------------------------------------------------------
// Text helpers
// ---------------------------------------------------------------------------------------------

/// Writes a file through a temporary neighbour and a rename, so a crash never leaves half a file.
fn write_atomic(path: &Path, data: &[u8]) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| format!("No se pudo crear la carpeta «{}»: {e}", dir.display()))?;
    }
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, data).map_err(|e| format!("No se pudo escribir «{}»: {e}", tmp.display()))?;
    fs::rename(&tmp, path).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        format!("No se pudo guardar «{}»: {e}", path.display())
    })
}

/// Escapes a field of a tab-separated text file (tab, line break and backslash).
fn esc_field(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' => o.push_str("\\\\"),
            '\t' => o.push_str("\\t"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            _ => o.push(c),
        }
    }
    o
}

fn unesc_field(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c != '\\' {
            o.push(c);
            continue;
        }
        match it.next() {
            Some('t') => o.push('\t'),
            Some('n') => o.push('\n'),
            Some('r') => o.push('\r'),
            Some('\\') => o.push('\\'),
            Some(x) => {
                o.push('\\');
                o.push(x);
            }
            None => o.push('\\'),
        }
    }
    o
}

fn is_apostrophe(c: char) -> bool {
    matches!(c, '\'' | '\u{2019}' | '\u{02BC}' | '\u{2018}' | '\u{0060}' | '\u{00B4}')
}

fn is_hyphen(c: char) -> bool {
    matches!(c, '-' | '\u{2010}' | '\u{2011}')
}

/// Combining marks (accents written as a separate character) belong to the word they follow.
fn is_combining(c: char) -> bool {
    matches!(c as u32, 0x0300..=0x036F | 0x1AB0..=0x1AFF | 0x1DC0..=0x1DFF | 0x20D0..=0x20FF | 0xFE20..=0xFE2F)
}

/// Word material for the tokenizer: letters, digits, combining marks and the soft hyphen.
fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || is_combining(c) || c == '\u{00AD}'
}


// ---------------------------------------------------------------------------------------------
// Character encodings (the SET line of an .aff file, the first line of thesaurus files)
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Enc {
    Utf8,
    Latin1,
    /// Bytes 0x80..=0xFF mapped through a table of 128 characters.
    Table(&'static str),
}

/// Finds an encoding by the name used in dictionaries ("UTF-8", "ISO8859-15", "Windows-1252", ...).
fn enc_by_name(name: &str) -> Option<Enc> {
    let n: String = name.chars().filter(|c| c.is_ascii_alphanumeric()).map(|c| c.to_ascii_uppercase()).collect();
    if n.is_empty() || n == "UTF8" {
        return Some(Enc::Utf8);
    }
    match n.as_str() {
        "LATIN1" | "L1" | "ISO88591" | "ISO8859" | "ASCII" | "USASCII" => return Some(Enc::Latin1),
        "LATIN2" => return Some(Enc::Table(T_ISO8859_2)),
        "LATIN9" | "LATIN0" => return Some(Enc::Table(T_ISO8859_15)),
        "KOI8R" => return Some(Enc::Table(T_KOI8_R)),
        "KOI8U" => return Some(Enc::Table(T_KOI8_U)),
        _ => {}
    }
    if let Some(num) = n.strip_prefix("ISO8859") {
        return Some(match num {
            "1" => Enc::Latin1,
            "2" => Enc::Table(T_ISO8859_2),
            "3" => Enc::Table(T_ISO8859_3),
            "4" => Enc::Table(T_ISO8859_4),
            "5" => Enc::Table(T_ISO8859_5),
            "7" => Enc::Table(T_ISO8859_7),
            "9" => Enc::Table(T_ISO8859_9),
            "10" => Enc::Table(T_ISO8859_10),
            "13" => Enc::Table(T_ISO8859_13),
            "15" => Enc::Table(T_ISO8859_15),
            "16" => Enc::Table(T_ISO8859_16),
            _ => return None,
        });
    }
    for pre in ["MICROSOFTCP", "WINDOWS", "WIN", "CP"] {
        if let Some(num) = n.strip_prefix(pre) {
            return Some(match num {
                "1250" => Enc::Table(T_CP1250),
                "1251" => Enc::Table(T_CP1251),
                "1252" => Enc::Table(T_CP1252),
                "1253" => Enc::Table(T_CP1253),
                "1254" => Enc::Table(T_CP1254),
                "1257" => Enc::Table(T_CP1257),
                _ => return None,
            });
        }
    }
    None
}

fn decode_bytes(bytes: &[u8], enc: Enc) -> String {
    match enc {
        Enc::Utf8 => {
            let b = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
            match std::str::from_utf8(b) {
                Ok(s) => s.to_owned(),
                Err(_) => decode_utf8_keeping_bytes(b),
            }
        }
        Enc::Latin1 => bytes.iter().map(|&b| b as char).collect(),
        Enc::Table(t) => {
            let tab: Vec<char> = t.chars().collect();
            bytes
                .iter()
                .map(|&b| if b < 0x80 { b as char } else { tab.get(b as usize - 128).copied().unwrap_or('\u{fffd}') })
                .collect()
        }
    }
}

/// Bytes that are not valid UTF-8 become the private-use characters U+F780..U+F7FF, so they
/// stay different from each other (a dictionary may use raw bytes as flags).
fn decode_utf8_keeping_bytes(mut b: &[u8]) -> String {
    let mut out = String::with_capacity(b.len());
    while !b.is_empty() {
        match std::str::from_utf8(b) {
            Ok(s) => {
                out.push_str(s);
                break;
            }
            Err(e) => {
                let (good, rest) = b.split_at(e.valid_up_to());
                out.push_str(std::str::from_utf8(good).unwrap_or(""));
                let bad = e.error_len().unwrap_or(rest.len()).max(1).min(rest.len());
                for &x in &rest[..bad] {
                    out.push(char::from_u32(0xF700 + x as u32).unwrap_or('\u{fffd}'));
                }
                b = &rest[bad..];
            }
        }
    }
    out
}

/// Guesses the encoding of a file that does not say: UTF-8 when it validates, otherwise Latin-1.
fn sniff_encoding(bytes: &[u8]) -> Enc {
    if std::str::from_utf8(bytes).is_ok() {
        Enc::Utf8
    } else {
        Enc::Latin1
    }
}

/// Reads the `SET` line near the top of an .aff file.
fn find_set_line(bytes: &[u8]) -> Option<String> {
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    for line in bytes.split(|&b| b == b'\n').take(400) {
        let t = line.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(line);
        if t.len() > 4 && t.starts_with(b"SET") && (t[3] == b' ' || t[3] == b'\t') {
            return Some(String::from_utf8_lossy(&t[4..]).trim().to_string());
        }
    }
    None
}

const T_ISO8859_2: &str = "\u{80}\u{81}\u{82}\u{83}\u{84}\u{85}\u{86}\u{87}\u{88}\u{89}\u{8a}\u{8b}\u{8c}\u{8d}\u{8e}\u{8f}\u{90}\u{91}\u{92}\u{93}\u{94}\u{95}\u{96}\u{97}\u{98}\u{99}\u{9a}\u{9b}\u{9c}\u{9d}\u{9e}\u{9f}\u{a0}Ą˘Ł¤ĽŚ§¨ŠŞŤŹ\u{ad}ŽŻ°ą˛ł´ľśˇ¸šşťź˝žżŔÁÂĂÄĹĆÇČÉĘËĚÍÎĎĐŃŇÓÔŐÖ×ŘŮÚŰÜÝŢßŕáâăäĺćçčéęëěíîďđńňóôőö÷řůúűüýţ˙";
const T_ISO8859_3: &str = "\u{80}\u{81}\u{82}\u{83}\u{84}\u{85}\u{86}\u{87}\u{88}\u{89}\u{8a}\u{8b}\u{8c}\u{8d}\u{8e}\u{8f}\u{90}\u{91}\u{92}\u{93}\u{94}\u{95}\u{96}\u{97}\u{98}\u{99}\u{9a}\u{9b}\u{9c}\u{9d}\u{9e}\u{9f}\u{a0}Ħ˘£¤\u{fffd}Ĥ§¨İŞĞĴ\u{ad}\u{fffd}Ż°ħ²³´µĥ·¸ışğĵ½\u{fffd}żÀÁÂ\u{fffd}ÄĊĈÇÈÉÊËÌÍÎÏ\u{fffd}ÑÒÓÔĠÖ×ĜÙÚÛÜŬŜßàáâ\u{fffd}äċĉçèéêëìíîï\u{fffd}ñòóôġö÷ĝùúûüŭŝ˙";
const T_ISO8859_4: &str = "\u{80}\u{81}\u{82}\u{83}\u{84}\u{85}\u{86}\u{87}\u{88}\u{89}\u{8a}\u{8b}\u{8c}\u{8d}\u{8e}\u{8f}\u{90}\u{91}\u{92}\u{93}\u{94}\u{95}\u{96}\u{97}\u{98}\u{99}\u{9a}\u{9b}\u{9c}\u{9d}\u{9e}\u{9f}\u{a0}ĄĸŖ¤ĨĻ§¨ŠĒĢŦ\u{ad}Ž¯°ą˛ŗ´ĩļˇ¸šēģŧŊžŋĀÁÂÃÄÅÆĮČÉĘËĖÍÎĪĐŅŌĶÔÕÖ×ØŲÚÛÜŨŪßāáâãäåæįčéęëėíîīđņōķôõö÷øųúûüũū˙";
const T_ISO8859_5: &str = "\u{80}\u{81}\u{82}\u{83}\u{84}\u{85}\u{86}\u{87}\u{88}\u{89}\u{8a}\u{8b}\u{8c}\u{8d}\u{8e}\u{8f}\u{90}\u{91}\u{92}\u{93}\u{94}\u{95}\u{96}\u{97}\u{98}\u{99}\u{9a}\u{9b}\u{9c}\u{9d}\u{9e}\u{9f}\u{a0}ЁЂЃЄЅІЇЈЉЊЋЌ\u{ad}ЎЏАБВГДЕЖЗИЙКЛМНОПРСТУФХЦЧШЩЪЫЬЭЮЯабвгдежзийклмнопрстуфхцчшщъыьэюя№ёђѓєѕіїјљњћќ§ўџ";
const T_ISO8859_7: &str = "\u{80}\u{81}\u{82}\u{83}\u{84}\u{85}\u{86}\u{87}\u{88}\u{89}\u{8a}\u{8b}\u{8c}\u{8d}\u{8e}\u{8f}\u{90}\u{91}\u{92}\u{93}\u{94}\u{95}\u{96}\u{97}\u{98}\u{99}\u{9a}\u{9b}\u{9c}\u{9d}\u{9e}\u{9f}\u{a0}‘’£€₯¦§¨©ͺ«¬\u{ad}\u{fffd}―°±²³΄΅Ά·ΈΉΊ»Ό½ΎΏΐΑΒΓΔΕΖΗΘΙΚΛΜΝΞΟΠΡ\u{fffd}ΣΤΥΦΧΨΩΪΫάέήίΰαβγδεζηθικλμνξοπρςστυφχψωϊϋόύώ\u{fffd}";
const T_ISO8859_9: &str = "\u{80}\u{81}\u{82}\u{83}\u{84}\u{85}\u{86}\u{87}\u{88}\u{89}\u{8a}\u{8b}\u{8c}\u{8d}\u{8e}\u{8f}\u{90}\u{91}\u{92}\u{93}\u{94}\u{95}\u{96}\u{97}\u{98}\u{99}\u{9a}\u{9b}\u{9c}\u{9d}\u{9e}\u{9f}\u{a0}¡¢£¤¥¦§¨©ª«¬\u{ad}®¯°±²³´µ¶·¸¹º»¼½¾¿ÀÁÂÃÄÅÆÇÈÉÊËÌÍÎÏĞÑÒÓÔÕÖ×ØÙÚÛÜİŞßàáâãäåæçèéêëìíîïğñòóôõö÷øùúûüışÿ";
const T_ISO8859_10: &str = "\u{80}\u{81}\u{82}\u{83}\u{84}\u{85}\u{86}\u{87}\u{88}\u{89}\u{8a}\u{8b}\u{8c}\u{8d}\u{8e}\u{8f}\u{90}\u{91}\u{92}\u{93}\u{94}\u{95}\u{96}\u{97}\u{98}\u{99}\u{9a}\u{9b}\u{9c}\u{9d}\u{9e}\u{9f}\u{a0}ĄĒĢĪĨĶ§ĻĐŠŦŽ\u{ad}ŪŊ°ąēģīĩķ·ļđšŧž―ūŋĀÁÂÃÄÅÆĮČÉĘËĖÍÎÏÐŅŌÓÔÕÖŨØŲÚÛÜÝÞßāáâãäåæįčéęëėíîïðņōóôõöũøųúûüýþĸ";
const T_ISO8859_13: &str = "\u{80}\u{81}\u{82}\u{83}\u{84}\u{85}\u{86}\u{87}\u{88}\u{89}\u{8a}\u{8b}\u{8c}\u{8d}\u{8e}\u{8f}\u{90}\u{91}\u{92}\u{93}\u{94}\u{95}\u{96}\u{97}\u{98}\u{99}\u{9a}\u{9b}\u{9c}\u{9d}\u{9e}\u{9f}\u{a0}”¢£¤„¦§Ø©Ŗ«¬\u{ad}®Æ°±²³“µ¶·ø¹ŗ»¼½¾æĄĮĀĆÄÅĘĒČÉŹĖĢĶĪĻŠŃŅÓŌÕÖ×ŲŁŚŪÜŻŽßąįāćäåęēčéźėģķīļšńņóōõö÷ųłśūüżž’";
const T_ISO8859_15: &str = "\u{80}\u{81}\u{82}\u{83}\u{84}\u{85}\u{86}\u{87}\u{88}\u{89}\u{8a}\u{8b}\u{8c}\u{8d}\u{8e}\u{8f}\u{90}\u{91}\u{92}\u{93}\u{94}\u{95}\u{96}\u{97}\u{98}\u{99}\u{9a}\u{9b}\u{9c}\u{9d}\u{9e}\u{9f}\u{a0}¡¢£€¥Š§š©ª«¬\u{ad}®¯°±²³Žµ¶·ž¹º»ŒœŸ¿ÀÁÂÃÄÅÆÇÈÉÊËÌÍÎÏÐÑÒÓÔÕÖ×ØÙÚÛÜÝÞßàáâãäåæçèéêëìíîïðñòóôõö÷øùúûüýþÿ";
const T_ISO8859_16: &str = "\u{80}\u{81}\u{82}\u{83}\u{84}\u{85}\u{86}\u{87}\u{88}\u{89}\u{8a}\u{8b}\u{8c}\u{8d}\u{8e}\u{8f}\u{90}\u{91}\u{92}\u{93}\u{94}\u{95}\u{96}\u{97}\u{98}\u{99}\u{9a}\u{9b}\u{9c}\u{9d}\u{9e}\u{9f}\u{a0}ĄąŁ€„Š§š©Ș«Ź\u{ad}źŻ°±ČłŽ”¶·žčș»ŒœŸżÀÁÂĂÄĆÆÇÈÉÊËÌÍÎÏĐŃÒÓÔŐÖŚŰÙÚÛÜĘȚßàáâăäćæçèéêëìíîïđńòóôőöśűùúûüęțÿ";
const T_CP1250: &str = "€\u{fffd}‚\u{fffd}„…†‡\u{fffd}‰Š‹ŚŤŽŹ\u{fffd}‘’“”•–—\u{fffd}™š›śťžź\u{a0}ˇ˘Ł¤Ą¦§¨©Ş«¬\u{ad}®Ż°±˛ł´µ¶·¸ąş»Ľ˝ľżŔÁÂĂÄĹĆÇČÉĘËĚÍÎĎĐŃŇÓÔŐÖ×ŘŮÚŰÜÝŢßŕáâăäĺćçčéęëěíîďđńňóôőö÷řůúűüýţ˙";
const T_CP1251: &str = "ЂЃ‚ѓ„…†‡€‰Љ‹ЊЌЋЏђ‘’“”•–—\u{fffd}™љ›њќћџ\u{a0}ЎўЈ¤Ґ¦§Ё©Є«¬\u{ad}®Ї°±Ііґµ¶·ё№є»јЅѕїАБВГДЕЖЗИЙКЛМНОПРСТУФХЦЧШЩЪЫЬЭЮЯабвгдежзийклмнопрстуфхцчшщъыьэюя";
const T_CP1252: &str = "€\u{fffd}‚ƒ„…†‡ˆ‰Š‹Œ\u{fffd}Ž\u{fffd}\u{fffd}‘’“”•–—˜™š›œ\u{fffd}žŸ\u{a0}¡¢£¤¥¦§¨©ª«¬\u{ad}®¯°±²³´µ¶·¸¹º»¼½¾¿ÀÁÂÃÄÅÆÇÈÉÊËÌÍÎÏÐÑÒÓÔÕÖ×ØÙÚÛÜÝÞßàáâãäåæçèéêëìíîïðñòóôõö÷øùúûüýþÿ";
const T_CP1253: &str = "€\u{fffd}‚ƒ„…†‡\u{fffd}‰\u{fffd}‹\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}‘’“”•–—\u{fffd}™\u{fffd}›\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{a0}΅Ά£¤¥¦§¨©\u{fffd}«¬\u{ad}®―°±²³΄µ¶·ΈΉΊ»Ό½ΎΏΐΑΒΓΔΕΖΗΘΙΚΛΜΝΞΟΠΡ\u{fffd}ΣΤΥΦΧΨΩΪΫάέήίΰαβγδεζηθικλμνξοπρςστυφχψωϊϋόύώ\u{fffd}";
const T_CP1254: &str = "€\u{fffd}‚ƒ„…†‡ˆ‰Š‹Œ\u{fffd}\u{fffd}\u{fffd}\u{fffd}‘’“”•–—˜™š›œ\u{fffd}\u{fffd}Ÿ\u{a0}¡¢£¤¥¦§¨©ª«¬\u{ad}®¯°±²³´µ¶·¸¹º»¼½¾¿ÀÁÂÃÄÅÆÇÈÉÊËÌÍÎÏĞÑÒÓÔÕÖ×ØÙÚÛÜİŞßàáâãäåæçèéêëìíîïğñòóôõö÷øùúûüışÿ";
const T_CP1257: &str = "€\u{fffd}‚\u{fffd}„…†‡\u{fffd}‰\u{fffd}‹\u{fffd}¨ˇ¸\u{fffd}‘’“”•–—\u{fffd}™\u{fffd}›\u{fffd}¯˛\u{fffd}\u{a0}\u{fffd}¢£¤\u{fffd}¦§Ø©Ŗ«¬\u{ad}®Æ°±²³´µ¶·ø¹ŗ»¼½¾æĄĮĀĆÄÅĘĒČÉŹĖĢĶĪĻŠŃŅÓŌÕÖ×ŲŁŚŪÜŻŽßąįāćäåęēčéźėģķīļšńņóōõö÷ųłśūüżž˙";
const T_KOI8_R: &str = "─│┌┐└┘├┤┬┴┼▀▄█▌▐░▒▓⌠■∙√≈≤≥\u{a0}⌡°²·÷═║╒ё╓╔╕╖╗╘╙╚╛╜╝╞╟╠╡Ё╢╣╤╥╦╧╨╩╪╫╬©юабцдефгхийклмнопярстужвьызшэщчъЮАБЦДЕФГХИЙКЛМНОПЯРСТУЖВЬЫЗШЭЩЧЪ";
const T_KOI8_U: &str = "─│┌┐└┘├┤┬┴┼▀▄█▌▐░▒▓⌠■∙√≈≤≥\u{a0}⌡°²·÷═║╒ёє╔ії╗╘╙╚╛ґ╝╞╟╠╡ЁЄ╣ІЇ╦╧╨╩╪Ґ╬©юабцдефгхийклмнопярстужвьызшэщчъЮАБЦДЕФГХИЙКЛМНОПЯРСТУЖВЬЫЗШЭЩЧЪ";

// ---------------------------------------------------------------------------------------------
// The affix file (.aff)
// ---------------------------------------------------------------------------------------------

type Flag = u32;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum FlagKind {
    /// One byte per flag (the default; in a UTF-8 file the bytes of a character are separate flags).
    Char,
    /// "FLAG UTF-8": one character per flag.
    Utf8,
    /// Two characters per flag.
    Long,
    /// Decimal numbers separated by commas.
    Num,
}

/// Flag sets shared between words: every distinct set gets an id (0 = no flags).
struct Pool {
    sets: Vec<Box<[Flag]>>,
    map: FastMap<Box<[Flag]>, u32>,
}

impl Pool {
    fn new() -> Pool {
        let mut p = Pool { sets: Vec::new(), map: FastMap::default() };
        p.sets.push(Box::new([]));
        p.map.insert(Box::new([]), 0);
        p
    }

    fn intern(&mut self, flags: &mut Vec<Flag>) -> u32 {
        if flags.is_empty() {
            return 0;
        }
        flags.sort_unstable();
        flags.dedup();
        if let Some(&id) = self.map.get(flags.as_slice()) {
            return id;
        }
        let id = self.sets.len() as u32;
        let b: Box<[Flag]> = flags.clone().into_boxed_slice();
        self.sets.push(b.clone());
        self.map.insert(b, id);
        id
    }
}

#[derive(Clone, Debug)]
enum CondItem {
    Any,
    Ch(char),
    /// Characters and whether the set is negated ("[^abc]").
    Set(Box<[char]>, bool),
}

impl CondItem {
    #[inline]
    fn test(&self, c: char) -> bool {
        match self {
            CondItem::Any => true,
            CondItem::Ch(x) => *x == c,
            CondItem::Set(v, neg) => v.contains(&c) != *neg,
        }
    }
}

/// The condition of an affix rule ("[^aeiou]y", "." ...). Empty means always true.
#[derive(Clone, Debug, Default)]
struct Cond {
    items: Vec<CondItem>,
}

impl Cond {
    fn parse(s: &str) -> Cond {
        if s == "." || s.is_empty() {
            return Cond::default();
        }
        let cs: Vec<char> = s.chars().collect();
        let mut items = Vec::new();
        let mut i = 0;
        while i < cs.len() {
            match cs[i] {
                '.' => items.push(CondItem::Any),
                '[' => {
                    if let Some(rel) = cs[i + 1..].iter().position(|&c| c == ']') {
                        let end = i + 1 + rel;
                        let mut set: Vec<char> = cs[i + 1..end].to_vec();
                        let neg = set.first() == Some(&'^');
                        if neg {
                            set.remove(0);
                        }
                        items.push(CondItem::Set(set.into_boxed_slice(), neg));
                        i = end;
                    } else {
                        items.push(CondItem::Ch('['));
                    }
                }
                c => items.push(CondItem::Ch(c)),
            }
            i += 1;
        }
        // A string of "." only is the same as no condition.
        if items.iter().all(|x| matches!(x, CondItem::Any)) && items.len() <= 1 {
            return Cond::default();
        }
        Cond { items }
    }

    /// Does the end of `stem` fit (suffix rules)?
    #[inline]
    fn matches_end(&self, stem: &str) -> bool {
        if self.items.is_empty() {
            return true;
        }
        let mut it = stem.chars().rev();
        for item in self.items.iter().rev() {
            match it.next() {
                Some(c) => {
                    if !item.test(c) {
                        return false;
                    }
                }
                None => return false,
            }
        }
        true
    }

    /// Does the start of `stem` fit (prefix rules)?
    #[inline]
    fn matches_start(&self, stem: &str) -> bool {
        if self.items.is_empty() {
            return true;
        }
        let mut it = stem.chars();
        for item in &self.items {
            match it.next() {
                Some(c) => {
                    if !item.test(c) {
                        return false;
                    }
                }
                None => return false,
            }
        }
        true
    }
}

/// One line of a PFX / SFX group.
#[derive(Clone, Debug)]
struct Rule {
    flag: Flag,
    /// May be combined with an affix of the other kind.
    cross: bool,
    strip: String,
    append: String,
    /// Continuation flags (id in the flag pool; 0 = none).
    cont: u32,
    cond: Cond,
    /// The rule's flag appears in the continuation class of another rule (so it can be the
    /// outer suffix of a two-level combination).
    chain_ok: bool,
}

/// Rules that share the same text to append, split by the text they strip.
struct Group {
    strip: Box<str>,
    rules: Vec<u32>,
    /// Some rule of the group has the COMPOUNDPERMITFLAG in its continuation class.
    permit: bool,
}

/// Rules of one kind (prefix or suffix) indexed by the text they add, for stripping backwards.
struct AffixIndex {
    rules: Vec<Rule>,
    buckets: FastMap<Box<str>, Vec<Group>>,
    /// Distinct lengths (bytes) of the added text, ascending.
    lens: Vec<usize>,
    by_flag: FastMap<Flag, Vec<u32>>,
}

impl AffixIndex {
    fn build(rules: Vec<Rule>) -> AffixIndex {
        let mut buckets: FastMap<Box<str>, Vec<Group>> = FastMap::default();
        let mut lens: Vec<usize> = Vec::new();
        let mut by_flag: FastMap<Flag, Vec<u32>> = FastMap::default();
        for (i, r) in rules.iter().enumerate() {
            let b = buckets.entry(r.append.clone().into_boxed_str()).or_default();
            match b.iter_mut().find(|g| *g.strip == *r.strip) {
                Some(g) => g.rules.push(i as u32),
                None => b.push(Group { strip: r.strip.clone().into_boxed_str(), rules: vec![i as u32], permit: false }),
            }
            lens.push(r.append.len());
            by_flag.entry(r.flag).or_default().push(i as u32);
        }
        lens.sort_unstable();
        lens.dedup();
        AffixIndex { rules, buckets, lens, by_flag }
    }

    fn mark_permit(&mut self, sets: &[Box<[Flag]>], permit: Flag) {
        if permit == 0 {
            return;
        }
        let rules = &self.rules;
        for groups in self.buckets.values_mut() {
            for g in groups.iter_mut() {
                g.permit = g.rules.iter().any(|&ri| sets[rules[ri as usize].cont as usize].binary_search(&permit).is_ok());
            }
        }
    }
}

struct CpdPattern {
    end: String,
    end_flag: Flag,
    begin: String,
    begin_flag: Flag,
    /// A replacement form (the pattern is then not a plain prohibition and is skipped).
    has_replacement: bool,
}

/// Everything the .aff says apart from the affix rules themselves.
struct Aff {
    enc: Enc,
    flag_kind: FlagKind,
    af: Vec<Vec<Flag>>,
    lang: String,
    try_chars: Vec<char>,
    key_rows: Vec<Vec<char>>,
    word_chars: Vec<char>,
    ignore: Vec<char>,
    iconv: Vec<(String, String)>,
    oconv: Vec<(String, String)>,
    rep: Vec<(String, String)>,
    map: Vec<Vec<String>>,
    breaks: Vec<String>,
    forbidden: Flag,
    keepcase: Flag,
    needaffix: Flag,
    onlyincompound: Flag,
    nosuggest: Flag,
    circumfix: Flag,
    cpd_flag: Flag,
    cpd_begin: Flag,
    cpd_middle: Flag,
    cpd_end: Flag,
    cpd_permit: Flag,
    cpd_forbid: Flag,
    cpd_min: usize,
    cpd_max: usize,
    /// Rules like "n*1t": each element is a flag and its quantifier (0 none, 1 '*', 2 '?').
    cpd_rules: Vec<Vec<(Flag, u8)>>,
    cpd_patterns: Vec<CpdPattern>,
    check_cpd_dup: bool,
    check_cpd_case: bool,
    check_cpd_triple: bool,
    check_sharps: bool,
    fullstrip: bool,
    turkic: bool,
}

impl Aff {
    fn new(enc: Enc) -> Aff {
        Aff {
            enc,
            flag_kind: FlagKind::Char,
            af: Vec::new(),
            lang: String::new(),
            try_chars: Vec::new(),
            key_rows: Vec::new(),
            word_chars: Vec::new(),
            ignore: Vec::new(),
            iconv: Vec::new(),
            oconv: Vec::new(),
            rep: Vec::new(),
            map: Vec::new(),
            breaks: vec!["-".to_string(), "^-".to_string(), "-$".to_string()],
            forbidden: 0,
            keepcase: 0,
            needaffix: 0,
            onlyincompound: 0,
            nosuggest: 0,
            circumfix: 0,
            cpd_flag: 0,
            cpd_begin: 0,
            cpd_middle: 0,
            cpd_end: 0,
            cpd_permit: 0,
            cpd_forbid: 0,
            cpd_min: 3,
            cpd_max: 0,
            cpd_rules: Vec::new(),
            cpd_patterns: Vec::new(),
            check_cpd_dup: false,
            check_cpd_case: false,
            check_cpd_triple: false,
            check_sharps: false,
            fullstrip: false,
            turkic: false,
        }
    }

    fn compound_enabled(&self) -> bool {
        self.cpd_flag != 0 || self.cpd_begin != 0 || self.cpd_middle != 0 || self.cpd_end != 0
    }

    /// Decodes a flag string by the declared type (no alias lookup).
    fn flags_kind(&self, s: &str, out: &mut Vec<Flag>) {
        match self.flag_kind {
            FlagKind::Char => {
                if self.enc == Enc::Utf8 {
                    for c in s.chars() {
                        let u = c as u32;
                        if (0xF780..=0xF7FF).contains(&u) {
                            out.push(u - 0xF700);
                        } else if u < 0x80 {
                            out.push(u);
                        } else {
                            let mut buf = [0u8; 4];
                            out.extend(c.encode_utf8(&mut buf).bytes().map(|x| x as u32));
                        }
                    }
                } else {
                    out.extend(s.chars().map(|c| c as u32));
                }
            }
            FlagKind::Utf8 => out.extend(s.chars().map(|c| c as u32)),
            FlagKind::Long => {
                let cs: Vec<char> = s.chars().collect();
                for p in cs.chunks(2) {
                    if p.len() == 2 {
                        out.push(((p[0] as u32) << 16) | (p[1] as u32 & 0xFFFF));
                    }
                }
            }
            FlagKind::Num => {
                for part in s.split(',') {
                    if let Ok(n) = part.trim().parse::<u32>() {
                        out.push(n);
                    }
                }
            }
        }
    }

    /// Decodes the flags of a dictionary entry or an affix rule (honours AF aliases).
    fn flags_of(&self, s: &str, out: &mut Vec<Flag>) {
        if !self.af.is_empty() && !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()) {
            if let Ok(n) = s.parse::<usize>() {
                if n >= 1 && n <= self.af.len() {
                    out.extend_from_slice(&self.af[n - 1]);
                }
            }
            return;
        }
        self.flags_kind(s, out)
    }

    /// The single flag named by a directive ("FORBIDDENWORD !").
    fn one_flag(&self, s: &str) -> Flag {
        let mut v = Vec::new();
        self.flags_kind(s, &mut v);
        v.first().copied().unwrap_or(0)
    }

    fn parse_cpd_rule(&self, pat: &str) -> Vec<(Flag, u8)> {
        let cs: Vec<char> = pat.chars().collect();
        let mut i = 0;
        let mut out = Vec::new();
        while i < cs.len() {
            let flag_str: String;
            if cs[i] == '(' {
                let end = cs[i..].iter().position(|&c| c == ')').map(|p| i + p).unwrap_or(cs.len());
                flag_str = cs[i + 1..end.min(cs.len())].iter().collect();
                i = end + 1;
            } else {
                flag_str = cs[i].to_string();
                i += 1;
            }
            let q = if i < cs.len() && cs[i] == '*' {
                i += 1;
                1
            } else if i < cs.len() && cs[i] == '?' {
                i += 1;
                2
            } else {
                0
            };
            let f = self.one_flag(&flag_str);
            if f != 0 {
                out.push((f, q));
            }
        }
        out
    }
}

/// An .aff file parsed: options, affix rules and the flag pool the rules use.
struct AffData {
    aff: Aff,
    prefixes: Vec<Rule>,
    suffixes: Vec<Rule>,
    pool: Pool,
}

fn all_digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

fn parse_aff(bytes: &[u8]) -> Result<AffData, String> {
    let enc = match find_set_line(bytes) {
        Some(n) => enc_by_name(&n).ok_or_else(|| format!("Codificación no admitida en el diccionario: {n}"))?,
        None => sniff_encoding(bytes),
    };
    let text = decode_bytes(bytes, enc);
    let mut aff = Aff::new(enc);
    let mut pool = Pool::new();

    // The FLAG line comes before any affix rule; the flags of later lines depend on it.
    for line in text.lines() {
        let l = line.trim_start_matches('\u{feff}');
        if l.starts_with("PFX") || l.starts_with("SFX") {
            break;
        }
        if let Some(rest) = l.strip_prefix("FLAG") {
            if rest.starts_with(char::is_whitespace) {
                aff.flag_kind = match rest.trim().to_ascii_lowercase().as_str() {
                    "long" => FlagKind::Long,
                    "num" => FlagKind::Num,
                    "utf-8" | "utf8" => FlagKind::Utf8,
                    _ => FlagKind::Char,
                };
                break;
            }
        }
    }

    let mut prefixes: Vec<Rule> = Vec::new();
    let mut suffixes: Vec<Rule> = Vec::new();
    let mut cross_of: FastMap<(bool, Flag), bool> = FastMap::default();
    let mut breaks_given = false;
    let mut af_count_read = false;
    let mut flagbuf: Vec<Flag> = Vec::new();

    for raw in text.lines() {
        let line = raw.trim_start_matches('\u{feff}').trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let toks: Vec<&str> = line.split_whitespace().collect();
        let key = toks[0];
        let arg = toks.get(1).copied().unwrap_or("");
        match key {
            "PFX" | "SFX" => {
                let is_pfx = key == "PFX";
                if toks.len() < 4 {
                    continue;
                }
                let flag = aff.one_flag(toks[1]);
                if flag == 0 {
                    continue;
                }
                // Header: "SFX A Y 14". A rule line has the text to strip as third field.
                // (a comment may follow the header: "SFX A Y 2 # plural").
                let header_tail = toks.len() == 4 || toks[4].starts_with('#');
                if header_tail && (toks[2] == "Y" || toks[2] == "N" || toks[2] == "y" || toks[2] == "n") && all_digits(toks[3]) {
                    cross_of.insert((is_pfx, flag), toks[2] == "Y" || toks[2] == "y");
                    continue;
                }
                let strip = if toks[2] == "0" { "" } else { toks[2] };
                let (add, cont) = match toks[3].split_once('/') {
                    Some((a, c)) => (a, c),
                    None => (toks[3], ""),
                };
                let add = if add == "0" { "" } else { add };
                let cond_s = match toks.get(4) {
                    Some(c) if !c.starts_with('#') => *c,
                    _ => ".",
                };
                flagbuf.clear();
                if !cont.is_empty() {
                    aff.flags_of(cont, &mut flagbuf);
                }
                let cont_id = pool.intern(&mut flagbuf);
                let rule = Rule {
                    flag,
                    cross: cross_of.get(&(is_pfx, flag)).copied().unwrap_or(false),
                    strip: strip.to_string(),
                    append: add.to_string(),
                    cont: cont_id,
                    cond: Cond::parse(cond_s),
                    chain_ok: false,
                };
                if is_pfx {
                    prefixes.push(rule);
                } else {
                    suffixes.push(rule);
                }
            }
            "TRY" => aff.try_chars = arg.chars().collect(),
            "KEY" => aff.key_rows = arg.split('|').map(|r| r.chars().collect()).collect(),
            "WORDCHARS" => aff.word_chars = arg.chars().collect(),
            "IGNORE" => aff.ignore = arg.chars().collect(),
            "LANG" => {
                aff.lang = arg.to_string();
                let l = arg.to_ascii_lowercase();
                aff.turkic = l.starts_with("tr") || l.starts_with("az");
            }
            "ICONV" | "OCONV" | "REP" => {
                if toks.len() == 2 && all_digits(arg) {
                    continue;
                }
                if toks.len() >= 3 {
                    let pair = (toks[1].to_string(), toks[2].to_string());
                    match key {
                        "ICONV" => aff.iconv.push(pair),
                        "OCONV" => aff.oconv.push(pair),
                        _ => aff.rep.push(pair),
                    }
                }
            }
            "MAP" => {
                if toks.len() == 2 && !all_digits(arg) {
                    aff.map.push(parse_map_group(arg));
                }
            }
            "BREAK" => {
                if toks.len() == 2 {
                    if all_digits(arg) {
                        if arg == "0" {
                            aff.breaks.clear();
                            breaks_given = true;
                        }
                    } else {
                        if !breaks_given {
                            aff.breaks.clear();
                            breaks_given = true;
                        }
                        aff.breaks.push(arg.to_string());
                    }
                }
            }
            "COMPOUNDRULE" => {
                if toks.len() == 2 && !all_digits(arg) {
                    let r = aff.parse_cpd_rule(arg);
                    if !r.is_empty() {
                        aff.cpd_rules.push(r);
                    }
                }
            }
            "CHECKCOMPOUNDPATTERN" => {
                if toks.len() >= 3 {
                    let split = |s: &str| match s.split_once('/') {
                        Some((a, f)) => (a.to_string(), aff.one_flag(f)),
                        None => (s.to_string(), 0),
                    };
                    let (end, end_flag) = split(toks[1]);
                    let (begin, begin_flag) = split(toks[2]);
                    let p = CpdPattern { end, end_flag, begin, begin_flag, has_replacement: toks.len() >= 4 && !toks[3].starts_with('#') };
                    aff.cpd_patterns.push(p);
                }
            }
            "AF" => {
                if toks.len() >= 2 {
                    if !af_count_read {
                        // The first AF line is the number of aliases.
                        af_count_read = true;
                    } else {
                        let mut v = Vec::new();
                        aff.flags_kind(arg, &mut v);
                        aff.af.push(v);
                    }
                }
            }
            "FORBIDDENWORD" => aff.forbidden = aff.one_flag(arg),
            "KEEPCASE" => aff.keepcase = aff.one_flag(arg),
            "NEEDAFFIX" | "PSEUDOROOT" => aff.needaffix = aff.one_flag(arg),
            "ONLYINCOMPOUND" => aff.onlyincompound = aff.one_flag(arg),
            "NOSUGGEST" => aff.nosuggest = aff.one_flag(arg),
            "CIRCUMFIX" => aff.circumfix = aff.one_flag(arg),
            "COMPOUNDFLAG" => aff.cpd_flag = aff.one_flag(arg),
            "COMPOUNDBEGIN" | "COMPOUNDFIRST" => aff.cpd_begin = aff.one_flag(arg),
            "COMPOUNDMIDDLE" => aff.cpd_middle = aff.one_flag(arg),
            "COMPOUNDEND" | "COMPOUNDLAST" => aff.cpd_end = aff.one_flag(arg),
            "COMPOUNDPERMITFLAG" => aff.cpd_permit = aff.one_flag(arg),
            "COMPOUNDFORBIDFLAG" => aff.cpd_forbid = aff.one_flag(arg),
            "COMPOUNDMIN" => {
                if let Ok(n) = arg.parse::<usize>() {
                    aff.cpd_min = n.max(1);
                }
            }
            "COMPOUNDWORDMAX" => {
                if let Ok(n) = arg.parse::<usize>() {
                    aff.cpd_max = n;
                }
            }
            "CHECKCOMPOUNDDUP" => aff.check_cpd_dup = true,
            "CHECKCOMPOUNDCASE" => aff.check_cpd_case = true,
            "CHECKCOMPOUNDTRIPLE" => aff.check_cpd_triple = true,
            "CHECKSHARPS" => aff.check_sharps = true,
            "FULLSTRIP" => aff.fullstrip = true,
            _ => {}
        }
    }

    // Which flags can follow another affix? Only those rules can be the outer half of a pair.
    let mut chain: FastSet<Flag> = FastSet::default();
    for r in prefixes.iter().chain(suffixes.iter()) {
        for &f in pool.sets[r.cont as usize].iter() {
            chain.insert(f);
        }
    }
    for r in prefixes.iter_mut().chain(suffixes.iter_mut()) {
        r.chain_ok = chain.contains(&r.flag);
    }
    Ok(AffData { aff, prefixes, suffixes, pool })
}

/// "aáä" or "(ss)ß": the units are single characters or parenthesised strings.
fn parse_map_group(s: &str) -> Vec<String> {
    let cs: Vec<char> = s.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < cs.len() {
        if cs[i] == '(' {
            if let Some(rel) = cs[i + 1..].iter().position(|&c| c == ')') {
                let end = i + 1 + rel;
                let u: String = cs[i + 1..end].iter().collect();
                if !u.is_empty() {
                    out.push(u);
                }
                i = end + 1;
                continue;
            }
        }
        out.push(cs[i].to_string());
        i += 1;
    }
    out
}


// ---------------------------------------------------------------------------------------------
// The speller: dictionary table, affix stripping, compounds, capitalisation
// ---------------------------------------------------------------------------------------------

/// Where a word sits inside a compound (the affix rules differ per position).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Cpd {
    Not,
    Begin,
    Other,
    End,
}

/// A part of a compound word, by its position.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Part {
    Begin = 0,
    Middle = 1,
    End = 2,
}

/// The outcome of looking a word up.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Res {
    No,
    /// A word marked as forbidden (or built from one).
    Forbidden,
    /// Accepted: the id of the flag set of the root word and whether it was built as a compound.
    Yes(u32, bool),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Cap {
    No,
    Init,
    All,
    Huh,
    HuhInit,
}

/// Hunspell's capitalisation classes.
fn cap_type(w: &str) -> Cap {
    let mut ncap = 0usize;
    let mut nneutral = 0usize;
    let mut len = 0usize;
    let mut first_cap = false;
    for (i, c) in w.chars().enumerate() {
        len += 1;
        if c.is_uppercase() {
            ncap += 1;
            if i == 0 {
                first_cap = true;
            }
        } else if !c.is_lowercase() {
            nneutral += 1;
        }
    }
    if ncap == 0 {
        Cap::No
    } else if ncap == 1 && first_cap {
        Cap::Init
    } else if ncap == len || ncap + nneutral == len {
        Cap::All
    } else if ncap > 1 && first_cap {
        Cap::HuhInit
    } else {
        Cap::Huh
    }
}

/// Replacement lists (ICONV / OCONV) indexed by the first character of what they replace.
#[derive(Default)]
struct ConvTable {
    pairs: Vec<(String, String)>,
    by_first: FastMap<char, Vec<u32>>,
}

impl ConvTable {
    fn new(pairs: Vec<(String, String)>) -> ConvTable {
        let mut by_first: FastMap<char, Vec<u32>> = FastMap::default();
        for (i, p) in pairs.iter().enumerate() {
            if let Some(c) = p.0.chars().next() {
                by_first.entry(c).or_default().push(i as u32);
            }
        }
        ConvTable { pairs, by_first }
    }

    fn is_empty(&self) -> bool {
        self.pairs.is_empty()
    }

    /// Longest match first, left to right.
    fn apply<'a>(&self, s: &'a str) -> Cow<'a, str> {
        if self.pairs.is_empty() || !s.chars().any(|c| self.by_first.contains_key(&c)) {
            return Cow::Borrowed(s);
        }
        let mut out = String::with_capacity(s.len() + 4);
        let mut changed = false;
        let mut i = 0;
        while i < s.len() {
            let rest = &s[i..];
            let c = match rest.chars().next() {
                Some(c) => c,
                None => break,
            };
            let mut best: Option<&(String, String)> = None;
            if let Some(list) = self.by_first.get(&c) {
                for &pi in list {
                    let p = &self.pairs[pi as usize];
                    if rest.starts_with(p.0.as_str()) && best.map_or(true, |b| p.0.len() > b.0.len()) {
                        best = Some(p);
                    }
                }
            }
            match best {
                Some(p) => {
                    out.push_str(&p.1);
                    i += p.0.len();
                    changed = true;
                }
                None => {
                    out.push(c);
                    i += c.len_utf8();
                }
            }
        }
        if changed {
            Cow::Owned(out)
        } else {
            Cow::Borrowed(s)
        }
    }
}

/// A Hunspell dictionary loaded for checking and suggesting.
pub struct Speller {
    aff: Aff,
    iconv: ConvTable,
    oconv: ConvTable,
    sets: Vec<Box<[Flag]>>,
    table: StrTable,
    /// Lowercase forms of words written with inner capitals ("McFoo", "iPad"); they are what
    /// an all-capitals "MCFOO" or "IPADS" is matched against.
    upper: StrTable,
    pfx: AffixIndex,
    sfx: AffixIndex,
    has_chain: bool,
    ignored: FastSet<String>,
    /// Keyboard neighbours of each character (KEY rows) for typo suggestions.
    neighbors: FastMap<char, Vec<char>>,
    /// Letters tried when inserting or replacing a character (TRY).
    try_letters: Vec<char>,
    /// Bigram signatures and lengths of the root words, built on the first suggestion.
    ngram: OnceLock<(Vec<u128>, Vec<u8>)>,
    /// Compound parts already judged (position + text -> flags of the root).
    cpd_cache: Mutex<FastMap<String, Option<u32>>>,
}

thread_local! {
    /// Set while suggesting for short words: no compound is tried for the candidates.
    static CPD_OFF: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Limits that keep a pathological word from taking long.
const CPD_BUDGET: u32 = 3000;
const MAX_BREAK_DEPTH: u8 = 6;

fn is_number_like(s: &str) -> bool {
    let mut has_digit = false;
    let mut prev_sep = true;
    for c in s.chars() {
        if c.is_numeric() {
            has_digit = true;
            prev_sep = false;
        } else if matches!(c, '.' | ',' | '-' | '\u{2212}') {
            if prev_sep {
                return false;
            }
            prev_sep = true;
        } else {
            return false;
        }
    }
    has_digit && !prev_sep
}

impl Speller {
    /// Loads a dictionary from its .aff and .dic files.
    pub fn load(aff: &Path, dic: &Path) -> Result<Speller, String> {
        let a = fs::read(aff).map_err(|e| format!("No se pudo leer el archivo de afijos «{}»: {e}", aff.display()))?;
        let d = fs::read(dic).map_err(|e| format!("No se pudo leer el diccionario «{}»: {e}", dic.display()))?;
        Speller::from_bytes(&a, &d)
    }

    /// Builds a speller from the contents of the two files.
    pub fn from_bytes(aff_bytes: &[u8], dic_bytes: &[u8]) -> Result<Speller, String> {
        let AffData { mut aff, prefixes, suffixes, mut pool } = parse_aff(aff_bytes)?;
        let dic_text = decode_bytes(dic_bytes, aff.enc);
        let (table, upper) = parse_dic(&dic_text, &aff, &mut pool)?;
        let has_chain = prefixes.iter().chain(suffixes.iter()).any(|r| r.chain_ok);
        let iconv = ConvTable::new(std::mem::take(&mut aff.iconv));
        let oconv = ConvTable::new(std::mem::take(&mut aff.oconv));
        let neighbors = build_neighbors(&aff);
        let try_letters = build_try_letters(&aff);
        let mut pfx = AffixIndex::build(prefixes);
        let mut sfx = AffixIndex::build(suffixes);
        pfx.mark_permit(&pool.sets, aff.cpd_permit);
        sfx.mark_permit(&pool.sets, aff.cpd_permit);
        Ok(Speller {
            aff,
            iconv,
            oconv,
            sets: pool.sets,
            table,
            upper,
            pfx,
            sfx,
            has_chain,
            ignored: FastSet::default(),
            neighbors,
            try_letters,
            ngram: OnceLock::new(),
            cpd_cache: Mutex::new(FastMap::default()),
        })
    }

    /// Number of dictionary entries (stems and added words).
    pub fn word_count(&self) -> usize {
        self.table.len()
    }

    /// Is the word spelled correctly? (Case rules, affixes, compounds, hyphenated words.)
    pub fn check(&self, word: &str) -> bool {
        matches!(self.verdict(word), Res::Yes(..))
    }

    /// Adds a word to the dictionary for this session (the caller stores it if it must last).
    pub fn add_word(&mut self, word: &str) {
        let w = word.trim();
        if w.is_empty() || self.table.contains(w) {
            return;
        }
        self.table.insert(w, 0);
        if let Ok(c) = self.cpd_cache.get_mut() {
            c.clear();
        }
    }

    /// Accepts the word (in any capitalisation) until the speller is dropped.
    pub fn ignore(&mut self, word: &str) {
        let w = word.trim();
        if !w.is_empty() {
            let l = self.lower_s(w);
            self.ignored.insert(l);
        }
    }

    // ----- flags and case -----

    #[inline]
    fn has(&self, set: u32, flag: Flag) -> bool {
        if flag == 0 || set == 0 {
            return false;
        }
        self.sets[set as usize].binary_search(&flag).is_ok()
    }

    fn lower_s(&self, s: &str) -> String {
        if self.aff.turkic && s.contains(['I', '\u{130}']) {
            let t: String = s.chars().map(|c| match c {
                'I' => '\u{131}',
                '\u{130}' => 'i',
                c => c,
            }).collect();
            return t.to_lowercase();
        }
        s.to_lowercase()
    }

    fn upper_s(&self, s: &str) -> String {
        if self.aff.turkic && s.contains(['i', '\u{131}']) {
            let t: String = s.chars().map(|c| match c {
                'i' => '\u{130}',
                '\u{131}' => 'I',
                c => c,
            }).collect();
            return t.to_uppercase();
        }
        s.to_uppercase()
    }

    fn init_cap_s(&self, s: &str) -> String {
        let mut it = s.chars();
        match it.next() {
            Some(c) => {
                let up: String = if self.aff.turkic && c == 'i' { "\u{130}".to_string() } else { c.to_uppercase().collect() };
                up + it.as_str()
            }
            None => String::new(),
        }
    }

    // ----- the full pipeline for one word -----

    /// Trims the punctuation around a word and applies ICONV and IGNORE.
    fn prepare<'a>(&self, word: &'a str) -> Cow<'a, str> {
        let a = &self.aff;
        let keep = |c: char| c.is_alphanumeric() || is_combining(c) || a.word_chars.contains(&c);
        let w = word.trim().trim_start_matches(|c: char| !keep(c)).trim_end_matches(|c: char| !keep(c) && c != '.');
        let conv = self.iconv.apply(w);
        if a.ignore.is_empty() || !conv.chars().any(|c| a.ignore.contains(&c)) {
            conv
        } else {
            Cow::Owned(conv.chars().filter(|c| !a.ignore.contains(c)).collect())
        }
    }

    /// Trims, converts and checks a word as typed.
    fn verdict(&self, word: &str) -> Res {
        let conv = self.prepare(word);
        if conv.is_empty() {
            return Res::Yes(0, false);
        }
        let base = conv.trim_end_matches('.');
        if base.is_empty() || is_number_like(base) {
            return Res::Yes(0, false);
        }
        if !self.ignored.is_empty() && self.ignored.contains(&self.lower_s(base)) {
            return Res::Yes(0, false);
        }
        // Entries such as "'gainst" or "tellin'" keep an apostrophe at the edge: try the word
        // with it first (it is quote marks, nothing to do with the word, in most other cases).
        let edge = word.trim().trim_start_matches(|c: char| !(c.is_alphanumeric() || is_combining(c) || is_apostrophe(c) || self.aff.word_chars.contains(&c)));
        let edge = edge.trim_end_matches(|c: char| !(c.is_alphanumeric() || is_combining(c) || is_apostrophe(c) || self.aff.word_chars.contains(&c)));
        if edge.len() > base.len() && edge.chars().any(|c| c.is_alphanumeric()) {
            let edge = self.iconv.apply(edge);
            if let r @ Res::Yes(..) = self.spell_word(&edge, 0) {
                return r;
            }
        }
        // Trailing dots: an abbreviation ("etc.") may be listed with its dot, otherwise the dot
        // is just punctuation.
        if base.len() != conv.len() {
            let r = self.spell_word(&conv[..base.len() + 1], 0);
            if let Res::Yes(..) = r {
                return r;
            }
        }
        self.spell_word(base, 0)
    }

    /// A word without surrounding punctuation: capitalisation rules, then breaking at hyphens.
    fn spell_word(&self, w: &str, depth: u8) -> Res {
        if w.is_empty() || is_number_like(w) {
            return Res::Yes(0, false);
        }
        let r = self.spell_cased(w);
        if r != Res::No || depth > MAX_BREAK_DEPTH {
            return r;
        }
        if let Some(r) = self.spell_breaks(w, depth) {
            return r;
        }
        Res::No
    }

    /// Breaks the word at the BREAK sequences (hyphens by default) and checks the pieces.
    fn spell_breaks(&self, w: &str, depth: u8) -> Option<Res> {
        for bp in &self.aff.breaks {
            if bp.is_empty() {
                continue;
            }
            if let Some(pat) = bp.strip_prefix('^') {
                if !pat.is_empty() && w.len() > pat.len() && w.starts_with(pat) {
                    if let r @ Res::Yes(..) = self.spell_word(&w[pat.len()..], depth + 1) {
                        return Some(r);
                    }
                }
            } else if let Some(pat) = bp.strip_suffix('$') {
                if !pat.is_empty() && w.len() > pat.len() && w.ends_with(pat) {
                    if let r @ Res::Yes(..) = self.spell_word(&w[..w.len() - pat.len()], depth + 1) {
                        return Some(r);
                    }
                }
            } else {
                for (i, _) in w.match_indices(bp.as_str()) {
                    if i == 0 || i + bp.len() >= w.len() {
                        continue;
                    }
                    let (l, r) = (&w[..i], &w[i + bp.len()..]);
                    if let Res::Yes(..) = self.spell_word(l, depth + 1) {
                        if let Res::Yes(..) = self.spell_word(r, depth + 1) {
                            return Some(Res::Yes(0, false));
                        }
                    }
                }
            }
        }
        None
    }

    /// Capitalisation rules like Hunspell: "casa" accepts "Casa" and "CASA", "Madrid" only
    /// "Madrid" and "MADRID". The forms are tried in turn; the first that is a word (or that is
    /// forbidden) decides.
    fn spell_cased(&self, w: &str) -> Res {
        // The word as typed decides alone when it is listed (or forbidden); a derived form
        // (lowercase, capitalised) only counts when it is a word.
        macro_rules! typed {
            ($e:expr) => {
                match $e {
                    Res::No => {}
                    r => return r,
                }
            };
        }
        macro_rules! hit {
            ($e:expr) => {
                if let r @ Res::Yes(..) = $e {
                    return r;
                }
            };
        }
        match cap_type(w) {
            Cap::No | Cap::Huh | Cap::HuhInit => typed!(self.checkword(w)),
            Cap::All => {
                typed!(self.checkword(w));
                let lower = self.lower_s(w);
                // Catalan, French, Italian: "SANT'ELIA" is "Sant'Elia".
                if let Some(ap) = lower.find('\'') {
                    if ap + 1 < lower.len() {
                        let mixed = format!("{}{}", &lower[..=ap], self.init_cap_s(&lower[ap + 1..]));
                        hit!(self.checkword(&mixed));
                        hit!(self.checkword(&self.init_cap_s(&mixed)));
                    }
                }
                if self.aff.check_sharps && w.contains("SS") {
                    hit!(self.spell_sharps(&lower));
                }
                typed!(self.keepcase_filter(self.checkword(&self.init_cap_s(&lower))));
                hit!(self.keepcase_filter(self.checkword(&lower)));
                // Words written with inner capitals ("iPad") also exist in capitals.
                hit!(self.checkword_in(&self.upper, &lower, false));
            }
            Cap::Init => {
                typed!(self.checkword(w));
                let lower = self.lower_s(w);
                hit!(self.keepcase_filter(self.checkword(&lower)));
            }
        }
        Res::No
    }

    /// A word marked KEEPCASE does not accept the all-capitals form.
    fn keepcase_filter(&self, r: Res) -> Res {
        match r {
            Res::Yes(fs, _) if self.has(fs, self.aff.keepcase) => Res::No,
            r => r,
        }
    }

    /// German "SS" may stand for "ß" ("STRASSE" is "Straße").
    fn spell_sharps(&self, lower: &str) -> Res {
        let mut pos: Vec<usize> = Vec::new();
        let mut i = 0;
        while let Some(rel) = lower[i..].find("ss") {
            pos.push(i + rel);
            i += rel + 2;
        }
        if pos.is_empty() || pos.len() > 5 {
            return Res::No;
        }
        for mask in 1u32..(1u32 << pos.len()) {
            let mut v = String::with_capacity(lower.len());
            let mut last = 0;
            for (k, &p) in pos.iter().enumerate() {
                if mask & (1 << k) != 0 {
                    v.push_str(&lower[last..p]);
                    v.push('ß');
                    last = p + 2;
                }
            }
            v.push_str(&lower[last..]);
            let r = self.checkword(&v);
            if r != Res::No {
                return r;
            }
            let r = self.checkword(&self.init_cap_s(&v));
            if r != Res::No {
                return r;
            }
        }
        Res::No
    }

    /// Looks one exact form up: the word itself, then with affixes, then as a compound.
    fn checkword(&self, w: &str) -> Res {
        self.checkword_in(&self.table, w, true)
    }

    fn checkword_in(&self, t: &StrTable, w: &str, compounds: bool) -> Res {
        let a = &self.aff;
        // Like Hunspell: only the first entry of a word decides about "forbidden".
        let mut found: Option<u32> = None;
        let mut first = true;
        for fs in t.find(w) {
            if first && self.has(fs, a.forbidden) {
                return Res::Forbidden;
            }
            first = false;
            if !self.has(fs, a.needaffix) && !self.has(fs, a.onlyincompound) {
                found = Some(fs);
                break;
            }
        }
        if let Some(fs) = found {
            return Res::Yes(fs, false);
        }
        if let Some(fs) = self.affix_check(t, w, 0, Cpd::Not) {
            if self.has(fs, a.forbidden) {
                return Res::Forbidden;
            }
            if !self.has(fs, a.onlyincompound) {
                return Res::Yes(fs, false);
            }
        }
        if compounds && (a.compound_enabled() || !a.cpd_rules.is_empty()) && !CPD_OFF.with(|c| c.get()) && self.compound_check(w) {
            return Res::Yes(0, true);
        }
        Res::No
    }

    // ----- affix stripping -----

    /// Tries prefix, suffix, prefix + suffix and the two-level combinations. Returns the flag
    /// set of the root word that explains the word.
    fn affix_check(&self, t: &StrTable, word: &str, needflag: Flag, cpd: Cpd) -> Option<u32> {
        if let Some(h) = self.prefix_check(t, word, needflag, cpd, false) {
            return Some(h);
        }
        if let Some(h) = self.suffix_check(t, word, None, 0, needflag, cpd) {
            return Some(h);
        }
        if self.has_chain {
            if let Some(h) = self.suffix_check_two(t, word, None, needflag) {
                return Some(h);
            }
            if let Some(h) = self.prefix_check(t, word, needflag, cpd, true) {
                return Some(h);
            }
        }
        None
    }

    fn prefix_check(&self, t: &StrTable, word: &str, needflag: Flag, cpd: Cpd, two: bool) -> Option<u32> {
        let a = &self.aff;
        let idx = &self.pfx;
        if idx.rules.is_empty() {
            return None;
        }
        // Inside a compound only prefixes with the permit flag may follow the first word.
        let inner = matches!(cpd, Cpd::End | Cpd::Other);
        if inner && a.cpd_permit == 0 {
            return None;
        }
        let mut buf = String::with_capacity(word.len() + 8);
        for &l in &idx.lens {
            if l > word.len() {
                break;
            }
            if !word.is_char_boundary(l) {
                continue;
            }
            let Some(groups) = idx.buckets.get(&word[..l]) else { continue };
            let rest = &word[l..];
            if rest.is_empty() && !a.fullstrip {
                continue;
            }
            for g in groups {
                if inner && !g.permit {
                    continue;
                }
                buf.clear();
                buf.push_str(&g.strip);
                buf.push_str(rest);
                let present = !two && t.contains(&buf);
                for &ri in &g.rules {
                    let r = &idx.rules[ri as usize];
                    if two && !r.cross {
                        continue;
                    }
                    if !present && !r.cross {
                        continue;
                    }
                    if !r.cond.matches_start(&buf) {
                        continue;
                    }
                    // Not alone in the text when it only belongs inside compounds; prefixes
                    // inside a compound need the permit flag.
                    if cpd == Cpd::Not && a.onlyincompound != 0 && self.has(r.cont, a.onlyincompound) {
                        continue;
                    }
                    if matches!(cpd, Cpd::End | Cpd::Other) && !(a.cpd_permit != 0 && self.has(r.cont, a.cpd_permit)) {
                        continue;
                    }
                    if two {
                        if let Some(h) = self.suffix_check_two(t, &buf, Some(r), needflag) {
                            return Some(h);
                        }
                        continue;
                    }
                    if present && !(a.needaffix != 0 && self.has(r.cont, a.needaffix)) {
                        for fs in t.find(&buf) {
                            if self.has(fs, r.flag)
                                && (needflag == 0 || self.has(fs, needflag) || self.has(r.cont, needflag))
                                && !(cpd == Cpd::Not && self.has(fs, a.onlyincompound))
                            {
                                return Some(fs);
                            }
                        }
                    }
                    if r.cross {
                        if let Some(h) = self.suffix_check(t, &buf, Some(r), 0, needflag, cpd) {
                            return Some(h);
                        }
                    }
                }
            }
        }
        None
    }

    /// May this suffix be used here (compound position, circumfix, needaffix, onlyincompound)?
    fn sfx_allowed(&self, r: &Rule, ppfx: Option<&Rule>, cclass: Flag, cpd: Cpd) -> bool {
        let a = &self.aff;
        if matches!(cpd, Cpd::Begin | Cpd::Other) && !(a.cpd_permit != 0 && self.has(r.cont, a.cpd_permit)) {
            return false;
        }
        if a.circumfix != 0 {
            let pc = ppfx.map_or(false, |p| self.has(p.cont, a.circumfix));
            let sc = self.has(r.cont, a.circumfix);
            if pc != sc {
                return false;
            }
        }
        if cpd == Cpd::Not && a.onlyincompound != 0 && self.has(r.cont, a.onlyincompound) {
            return false;
        }
        if a.needaffix != 0 && cclass == 0 && self.has(r.cont, a.needaffix) {
            // A suffix that only completes a word needs another affix next to it.
            match ppfx {
                Some(p) if !self.has(p.cont, a.needaffix) => {}
                _ => return false,
            }
        }
        true
    }

    /// Suffix stripping. `ppfx` is a prefix already taken off (cross product); `cclass` is the
    /// flag of an outer suffix that must be allowed to follow this one.
    fn suffix_check(&self, t: &StrTable, word: &str, ppfx: Option<&Rule>, cclass: Flag, needflag: Flag, cpd: Cpd) -> Option<u32> {
        let a = &self.aff;
        let idx = &self.sfx;
        if idx.rules.is_empty() {
            return None;
        }
        // Inside a compound only suffixes with the permit flag may follow a word that is not the last.
        let inner = matches!(cpd, Cpd::Begin | Cpd::Other);
        if inner && a.cpd_permit == 0 {
            return None;
        }
        let wl = word.len();
        let mut buf = String::with_capacity(wl + 8);
        for &l in &idx.lens {
            if l > wl {
                break;
            }
            let cut = wl - l;
            if !word.is_char_boundary(cut) {
                continue;
            }
            let Some(groups) = idx.buckets.get(&word[cut..]) else { continue };
            let rest = &word[..cut];
            if rest.is_empty() && !a.fullstrip {
                continue;
            }
            for g in groups {
                if inner && !g.permit {
                    continue;
                }
                buf.clear();
                buf.push_str(rest);
                buf.push_str(&g.strip);
                if !t.contains(&buf) {
                    continue;
                }
                for &ri in &g.rules {
                    let r = &idx.rules[ri as usize];
                    if ppfx.is_some() && !r.cross {
                        continue;
                    }
                    if cclass != 0 && !self.has(r.cont, cclass) {
                        continue;
                    }
                    if !r.cond.matches_end(&buf) {
                        continue;
                    }
                    if !self.sfx_allowed(r, ppfx, cclass, cpd) {
                        continue;
                    }
                    for fs in t.find(&buf) {
                        let by_prefix = ppfx.map_or(false, |p| self.has(p.cont, r.flag));
                        if !(self.has(fs, r.flag) || by_prefix) {
                            continue;
                        }
                        if let Some(p) = ppfx {
                            if !(self.has(fs, p.flag) || self.has(r.cont, p.flag)) {
                                continue;
                            }
                        }
                        if needflag != 0 && !(self.has(fs, needflag) || self.has(r.cont, needflag)) {
                            continue;
                        }
                        if cpd == Cpd::Not && self.has(fs, a.onlyincompound) {
                            continue;
                        }
                        return Some(fs);
                    }
                }
            }
        }
        None
    }

    /// Two suffixes: the outer one is taken off here, the inner one (which lists the outer
    /// one in its continuation class) by `suffix_check`.
    fn suffix_check_two(&self, t: &StrTable, word: &str, ppfx: Option<&Rule>, needflag: Flag) -> Option<u32> {
        let a = &self.aff;
        let idx = &self.sfx;
        if idx.rules.is_empty() {
            return None;
        }
        let wl = word.len();
        let mut buf = String::with_capacity(wl + 8);
        for &l in &idx.lens {
            if l > wl {
                break;
            }
            let cut = wl - l;
            if !word.is_char_boundary(cut) {
                continue;
            }
            let Some(groups) = idx.buckets.get(&word[cut..]) else { continue };
            let rest = &word[..cut];
            if rest.is_empty() && !a.fullstrip {
                continue;
            }
            for g in groups {
                buf.clear();
                buf.push_str(rest);
                buf.push_str(&g.strip);
                for &ri in &g.rules {
                    let r = &idx.rules[ri as usize];
                    if !r.chain_ok {
                        continue;
                    }
                    if ppfx.is_some() && !r.cross {
                        continue;
                    }
                    if !r.cond.matches_end(&buf) {
                        continue;
                    }
                    // A prefix the outer suffix already allows is not required of the root.
                    let pp = match ppfx {
                        Some(p) if self.has(r.cont, p.flag) => None,
                        other => other,
                    };
                    if let Some(h) = self.suffix_check(t, &buf, pp, r.flag, needflag, Cpd::Not) {
                        return Some(h);
                    }
                }
            }
        }
        None
    }

    // ----- compounds -----

    fn compound_check(&self, w: &str) -> bool {
        let a = &self.aff;
        if !a.cpd_rules.is_empty() && self.cpd_rule_check(w) {
            return true;
        }
        if !a.compound_enabled() {
            return false;
        }
        let mut ctx = CpdCtx { budget: CPD_BUDGET, memo: FastMap::default() };
        self.cpd_rec(&mut ctx, w, 0, 0, None)
    }

    /// Splits `w[start..]` into compound parts: the first parts need the begin / middle / compound
    /// flags, the last one the end / compound flag; affixes follow the permit rules. `prev` is
    /// the part before (start, end, flags of its root).
    fn cpd_rec(&self, ctx: &mut CpdCtx, w: &str, start: usize, num: usize, prev: Option<(usize, usize, u32)>) -> bool {
        let a = &self.aff;
        let rest = &w[start..];
        let min = a.cpd_min;
        let n_chars = rest.chars().count();
        if n_chars < min {
            return false;
        }
        let max_parts = if a.cpd_max > 0 { a.cpd_max } else { 6 };
        if num >= 1 {
            if let Some(f) = self.cpd_part(ctx, w, start, w.len(), Part::End) {
                if self.cpd_join_ok(w, prev, (start, w.len(), f)) {
                    return true;
                }
            }
        }
        if num + 2 > max_parts || n_chars < 2 * min {
            return false;
        }
        for (ci, (off, _)) in rest.char_indices().enumerate() {
            if ci < min {
                continue;
            }
            if n_chars - ci < min {
                break;
            }
            if ctx.budget == 0 {
                return false;
            }
            let end = start + off;
            let pos = if num == 0 { Part::Begin } else { Part::Middle };
            let Some(f) = self.cpd_part(ctx, w, start, end, pos) else { continue };
            if !self.cpd_join_ok(w, prev, (start, end, f)) {
                continue;
            }
            if self.cpd_rec(ctx, w, end, num + 1, Some((start, end, f))) {
                return true;
            }
        }
        false
    }

    /// Checks the seam between the previous part and this one (duplicates, capitals, triple
    /// letters, forbidden patterns).
    fn cpd_join_ok(&self, w: &str, prev: Option<(usize, usize, u32)>, cur: (usize, usize, u32)) -> bool {
        let a = &self.aff;
        let Some((ps, pe, pf)) = prev else { return true };
        let p = &w[ps..pe];
        let c = &w[cur.0..cur.1];
        if a.check_cpd_dup && p == c {
            return false;
        }
        let (pl, cf) = (p.chars().next_back(), c.chars().next());
        if a.check_cpd_case {
            if let (Some(x), Some(y)) = (pl, cf) {
                if (x.is_uppercase() || y.is_uppercase()) && x != '-' && y != '-' {
                    return false;
                }
            }
        }
        if a.check_cpd_triple {
            let mut pi = p.chars().rev();
            let (p1, p2) = (pi.next(), pi.next());
            let mut ci = c.chars();
            let (c1, c2) = (ci.next(), ci.next());
            if (p1.is_some() && p1 == p2 && p1 == c1) || (p1.is_some() && p1 == c1 && c1 == c2) {
                return false;
            }
        }
        for pat in &a.cpd_patterns {
            if pat.has_replacement {
                continue;
            }
            let end = if pat.end == "0" { "" } else { pat.end.as_str() };
            let begin = if pat.begin == "0" { "" } else { pat.begin.as_str() };
            if p.ends_with(end)
                && c.starts_with(begin)
                && (pat.end_flag == 0 || self.has(pf, pat.end_flag))
                && (pat.begin_flag == 0 || self.has(cur.2, pat.begin_flag))
            {
                return false;
            }
        }
        true
    }

    /// Is `w[s..e]` acceptable as a part at this position? Gives the flags of its root word.
    fn cpd_part(&self, ctx: &mut CpdCtx, w: &str, s: usize, e: usize, pos: Part) -> Option<u32> {
        let key = (s as u32, e as u32, pos as u8);
        if let Some(&b) = ctx.memo.get(&key) {
            return b;
        }
        if ctx.budget == 0 {
            return None;
        }
        ctx.budget -= 1;
        let r = self.cpd_part_check(&w[s..e], pos);
        ctx.memo.insert(key, r);
        r
    }

    fn cpd_part_check(&self, part: &str, pos: Part) -> Option<u32> {
        let key = format!("{}{}", pos as u8, part);
        if let Ok(c) = self.cpd_cache.lock() {
            if let Some(&r) = c.get(&key) {
                return r;
            }
        }
        let r = self.cpd_part_judge(part, pos);
        if let Ok(mut c) = self.cpd_cache.lock() {
            if c.len() > 100_000 {
                c.clear();
            }
            c.insert(key, r);
        }
        r
    }

    fn cpd_part_judge(&self, part: &str, pos: Part) -> Option<u32> {
        let a = &self.aff;
        let specific = match pos {
            Part::Begin => a.cpd_begin,
            Part::Middle => a.cpd_middle,
            Part::End => a.cpd_end,
        };
        for fs in self.table.find(part) {
            if self.has(fs, a.forbidden) || self.has(fs, a.needaffix) || self.has(fs, a.cpd_forbid) {
                continue;
            }
            if self.has(fs, a.cpd_flag) || self.has(fs, specific) {
                return Some(fs);
            }
        }
        let cp = match pos {
            Part::Begin => Cpd::Begin,
            Part::Middle => Cpd::Other,
            Part::End => Cpd::End,
        };
        for need in [a.cpd_flag, specific] {
            if need == 0 {
                continue;
            }
            if let Some(fs) = self.affix_check(&self.table, part, need, cp) {
                if !self.has(fs, a.forbidden) && !self.has(fs, a.cpd_forbid) {
                    return Some(fs);
                }
            }
        }
        None
    }

    /// COMPOUNDRULE patterns such as "n*1t" (numbers and ordinals): parts are plain stems.
    fn cpd_rule_check(&self, w: &str) -> bool {
        let mut steps = 0u32;
        self.aff.cpd_rules.iter().any(|rule| self.cpd_rule_rec(w, 0, rule, 0, &mut steps, 0))
    }

    fn cpd_rule_rec(&self, w: &str, pos: usize, rule: &[(Flag, u8)], ri: usize, steps: &mut u32, parts: usize) -> bool {
        *steps += 1;
        if *steps > 5000 || parts > 24 {
            return false;
        }
        if ri == rule.len() {
            return pos == w.len();
        }
        if pos == w.len() {
            return rule[ri..].iter().all(|&(_, q)| q != 0);
        }
        let (flag, q) = rule[ri];
        if q != 0 && self.cpd_rule_rec(w, pos, rule, ri + 1, steps, parts) {
            return true;
        }
        let rest = &w[pos..];
        for (ci, (off, c)) in rest.char_indices().enumerate() {
            if ci + 1 < self.aff.cpd_min {
                continue;
            }
            let end = pos + off + c.len_utf8();
            let part = &w[pos..end];
            if self.table.find(part).any(|fs| self.has(fs, flag)) {
                let next = if q == 1 { ri } else { ri + 1 };
                if self.cpd_rule_rec(w, end, rule, next, steps, parts + 1) {
                    return true;
                }
            }
        }
        false
    }
}

struct CpdCtx {
    budget: u32,
    memo: FastMap<(u32, u32, u8), Option<u32>>,
}

// ----- reading the .dic -----

/// Cuts the morphological fields off a dictionary line: they start at the first tab, or at a
/// space followed by a two-letter field name and a colon ("word/AB po:noun").
fn cut_morph(line: &str) -> &str {
    let b = line.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'\t' {
            return line[..i].trim_end();
        }
        if b[i] == b' ' && i + 3 < b.len() && b[i + 3] == b':' && b[i + 1].is_ascii_alphanumeric() && b[i + 2].is_ascii_alphanumeric() {
            return line[..i].trim_end();
        }
        i += 1;
    }
    line
}

/// Splits "word/FLAGS" at the first slash that is not escaped.
fn split_word_flags(line: &str) -> (Cow<'_, str>, &str) {
    let b = line.as_bytes();
    let mut i = 0;
    let mut escaped = false;
    while i < b.len() {
        if b[i] == b'/' && (i == 0 || b[i - 1] != b'\\') {
            let w = &line[..i];
            let word = if escaped { Cow::Owned(w.replace("\\/", "/")) } else { Cow::Borrowed(w) };
            return (word, &line[i + 1..]);
        }
        if b[i] == b'/' {
            escaped = true;
        }
        i += 1;
    }
    if escaped {
        (Cow::Owned(line.replace("\\/", "/")), "")
    } else {
        (Cow::Borrowed(line), "")
    }
}

fn parse_dic(text: &str, aff: &Aff, pool: &mut Pool) -> Result<(StrTable, StrTable), String> {
    let mut lines = text.lines().peekable();
    let mut est = 1024usize;
    if let Some(first) = lines.peek() {
        let t = first.trim().trim_start_matches('\u{feff}');
        if all_digits(t) {
            est = t.parse::<usize>().unwrap_or(1024).clamp(64, 8_000_000);
            lines.next();
        }
    }
    let mut table = StrTable::with_capacity(est + est / 8);
    let mut upper = StrTable::with_capacity(64);
    let mut flagbuf: Vec<Flag> = Vec::new();
    for raw in lines {
        let line = raw.trim_end();
        if line.is_empty() || line.starts_with('\t') {
            continue;
        }
        let line = line.trim_start_matches('\u{feff}');
        if line.starts_with("# ") || line.starts_with("#\t") || line == "#" {
            continue;
        }
        let line = cut_morph(line);
        let (word, flags) = split_word_flags(line);
        let word = word.trim();
        if word.is_empty() {
            continue;
        }
        flagbuf.clear();
        if !flags.is_empty() {
            aff.flags_of(flags.trim(), &mut flagbuf);
        }
        let id = pool.intern(&mut flagbuf);
        if !table.insert(word, id) {
            return Err("El diccionario es demasiado grande.".to_string());
        }
        // Words with inner capitals also match their all-capitals spelling.
        let forbidden = aff.forbidden != 0 && flagbuf.contains(&aff.forbidden);
        if !forbidden && word.chars().any(|c| c.is_uppercase()) {
            let add = match cap_type(word) {
                Cap::Huh | Cap::HuhInit => true,
                Cap::All => id != 0,
                _ => false,
            };
            if add {
                upper.insert(&word.to_lowercase(), id);
            }
        }
    }
    if table.len() == 0 {
        return Err("El diccionario no contiene palabras.".to_string());
    }
    Ok((table, upper))
}


// ---------------------------------------------------------------------------------------------
// Suggestions
// ---------------------------------------------------------------------------------------------

/// Letters of a keyboard row are neighbours of each other (KEY, or a QWERTY row as default).
fn build_neighbors(aff: &Aff) -> FastMap<char, Vec<char>> {
    let default_rows: Vec<Vec<char>> = ["qwertyuiop", "asdfghjklñ", "zxcvbnm"].iter().map(|r| r.chars().collect()).collect();
    let rows = if aff.key_rows.iter().any(|r| r.len() > 1) { &aff.key_rows } else { &default_rows };
    let mut map: FastMap<char, Vec<char>> = FastMap::default();
    for row in rows {
        for (i, &c) in row.iter().enumerate() {
            let e = map.entry(c).or_default();
            if i > 0 && !e.contains(&row[i - 1]) {
                e.push(row[i - 1]);
            }
            if i + 1 < row.len() && !e.contains(&row[i + 1]) {
                e.push(row[i + 1]);
            }
        }
    }
    map
}

/// The letters TRY lists (lowercase, no repeats, no punctuation but the apostrophe).
fn build_try_letters(aff: &Aff) -> Vec<char> {
    let mut out: Vec<char> = Vec::new();
    for &c in &aff.try_chars {
        for l in c.to_lowercase() {
            if (l.is_alphabetic() || is_apostrophe(l)) && !out.contains(&l) {
                out.push(l);
            }
        }
    }
    if out.is_empty() {
        out.extend("abcdefghijklmnopqrstuvwxyz".chars());
    }
    out
}

/// Base letter of an accented one ("é" -> "e"), for comparing typos with words.
fn fold_char(c: char) -> char {
    match c {
        'á' | 'à' | 'â' | 'ä' | 'ã' | 'å' | 'ā' | 'ă' | 'ą' => 'a',
        'é' | 'è' | 'ê' | 'ë' | 'ē' | 'ĕ' | 'ė' | 'ę' | 'ě' => 'e',
        'í' | 'ì' | 'î' | 'ï' | 'ī' | 'ĭ' | 'į' | 'ı' => 'i',
        'ó' | 'ò' | 'ô' | 'ö' | 'õ' | 'ø' | 'ō' | 'ŏ' | 'ő' => 'o',
        'ú' | 'ù' | 'û' | 'ü' | 'ū' | 'ŭ' | 'ů' | 'ű' | 'ų' => 'u',
        'ý' | 'ÿ' => 'y',
        'ñ' | 'ń' | 'ň' => 'n',
        'ç' | 'ć' | 'č' => 'c',
        'š' | 'ś' | 'ş' => 's',
        'ž' | 'ź' | 'ż' => 'z',
        'ł' => 'l',
        'đ' | 'ď' => 'd',
        'ř' => 'r',
        'ť' => 't',
        'ğ' => 'g',
        c => c,
    }
}

/// Cost of adding or removing one letter: repeated letters and a silent "h" are easy to slip.
fn indel_cost(s: &[char], i: usize) -> f32 {
    let c = s[i];
    if (i > 0 && s[i - 1] == c) || (i + 1 < s.len() && s[i + 1] == c) {
        0.7
    } else if c == 'h' {
        0.8
    } else {
        1.0
    }
}

fn sub_cost(x: char, y: char, nb: &FastMap<char, Vec<char>>) -> f32 {
    if fold_char(x) == fold_char(y) {
        return 0.3;
    }
    let near = |a: char, b: char| nb.get(&a).map_or(false, |v| v.contains(&b));
    if near(x, y) || near(y, x) {
        return 0.7;
    }
    let (p, q) = if x < y { (x, y) } else { (y, x) };
    if matches!((p, q), ('b', 'v') | ('s', 'z') | ('c', 's') | ('c', 'z') | ('g', 'j') | ('c', 'k') | ('k', 'q') | ('i', 'y')) {
        return 0.6;
    }
    1.0
}

/// Edit distance with weights (accents, neighbouring keys, doubled letters, swaps are cheap).
fn wdist(a: &[char], b: &[char], nb: &FastMap<char, Vec<char>>) -> f32 {
    let (n, m) = (a.len(), b.len());
    if n == 0 {
        return m as f32;
    }
    if m == 0 {
        return n as f32;
    }
    let w = m + 1;
    let mut d = vec![0f32; (n + 1) * w];
    for i in 1..=n {
        d[i * w] = d[(i - 1) * w] + indel_cost(a, i - 1);
    }
    for j in 1..=m {
        d[j] = d[j - 1] + indel_cost(b, j - 1);
    }
    for i in 1..=n {
        for j in 1..=m {
            let (x, y) = (a[i - 1], b[j - 1]);
            let sub = if x == y { 0.0 } else { sub_cost(x, y, nb) };
            let mut v = d[(i - 1) * w + j - 1] + sub;
            v = v.min(d[(i - 1) * w + j] + indel_cost(a, i - 1));
            v = v.min(d[i * w + j - 1] + indel_cost(b, j - 1));
            if i > 1 && j > 1 && x != y && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                v = v.min(d[(i - 2) * w + j - 2] + 0.8);
            }
            d[i * w + j] = v;
        }
    }
    let mut r = d[n * w + m];
    if a[0] != b[0] && fold_char(a[0]) != fold_char(b[0]) {
        r += 0.3;
    }
    r
}

/// Like `wdist`, but gives up (None) once the distance must be over `limit`; no allocation
/// for words up to 40 letters.
fn wdist_lim(a: &[char], b: &[char], nb: &FastMap<char, Vec<char>>, limit: f32) -> Option<f32> {
    let (n, m) = (a.len(), b.len());
    if n > 40 || m > 40 || n == 0 || m == 0 {
        let d = wdist(a, b, nb);
        return if d <= limit { Some(d) } else { None };
    }
    if (n as f32 - m as f32).abs() * 0.7 > limit {
        return None;
    }
    let mut rows = [[0f32; 41]; 3];
    for j in 1..=m {
        rows[0][j] = rows[0][j - 1] + indel_cost(b, j - 1);
    }
    let mut prev_min = 0f32;
    for i in 1..=n {
        let (cur, p1, p2) = (i % 3, (i - 1) % 3, (i + 1) % 3);
        rows[cur][0] = rows[p1][0] + indel_cost(a, i - 1);
        let mut row_min = rows[cur][0];
        for j in 1..=m {
            let (x, y) = (a[i - 1], b[j - 1]);
            let sub = if x == y { 0.0 } else { sub_cost(x, y, nb) };
            let mut v = rows[p1][j - 1] + sub;
            v = v.min(rows[p1][j] + indel_cost(a, i - 1));
            v = v.min(rows[cur][j - 1] + indel_cost(b, j - 1));
            if i > 1 && j > 1 && x != y && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                v = v.min(rows[p2][j - 2] + 0.8);
            }
            rows[cur][j] = v;
            if v < row_min {
                row_min = v;
            }
        }
        if row_min > limit && prev_min > limit {
            return None;
        }
        prev_min = row_min;
    }
    let mut r = rows[n % 3][m];
    if a[0] != b[0] && fold_char(a[0]) != fold_char(b[0]) {
        r += 0.3;
    }
    if r <= limit {
        Some(r)
    } else {
        None
    }
}

/// Bit set of the letter pairs of a word (a quick filter for similar words), and its length.
fn bigram_sig(chars: impl Iterator<Item = char>) -> (u128, usize) {
    let mut sig = 0u128;
    let mut prev = 0u32;
    let mut n = 0usize;
    for c in chars {
        let c = if c.is_ascii() { c.to_ascii_lowercase() } else { fold_char(c.to_lowercase().next().unwrap_or(c)) };
        let c = c as u32;
        if n > 0 {
            let h = (prev.wrapping_mul(31) ^ c.wrapping_mul(131)) % 128;
            sig |= 1u128 << h;
        }
        prev = c;
        n += 1;
    }
    (sig, n)
}

/// Keeps compounds off for the candidates of short words while it lives.
struct CpdOffGuard(bool);

impl CpdOffGuard {
    fn new(off: bool) -> CpdOffGuard {
        let was = CPD_OFF.with(|c| c.replace(off));
        CpdOffGuard(was)
    }
}

impl Drop for CpdOffGuard {
    fn drop(&mut self) {
        let was = self.0;
        CPD_OFF.with(|c| c.set(was));
    }
}

struct Cand {
    text: String,
    cost: f32,
    order: usize,
}

/// State of one `suggest` call.
struct SugCtx {
    /// The typed word in lowercase.
    typed: Vec<char>,
    cap: Cap,
    seen: FastSet<String>,
    out: Vec<Cand>,
    deadline: Instant,
    cpd_count: u32,
    order: usize,
}

const MAX_CANDS: usize = 400;

impl Speller {
    /// Up to `max` corrections for a misspelled word, best first. Empty for a correct word.
    pub fn suggest(&self, word: &str, max: usize) -> Vec<String> {
        if max == 0 {
            return Vec::new();
        }
        let prepared = self.prepare(word);
        let conv = prepared.trim_end_matches('.');
        if conv.is_empty() || matches!(self.verdict(conv), Res::Yes(..)) || is_number_like(conv) {
            return Vec::new();
        }
        let lower = self.lower_s(conv);
        let mut ctx = SugCtx {
            typed: lower.chars().collect(),
            cap: cap_type(conv),
            seen: FastSet::default(),
            out: Vec::new(),
            deadline: Instant::now() + Duration::from_millis(110),
            cpd_count: 0,
            order: 0,
        };
        ctx.seen.insert(conv.to_string());
        // Compounds are tried for the candidates of long words only.
        let _cpd = CpdOffGuard::new(ctx.typed.len() < 7);

        self.sug_case(&mut ctx, conv);
        self.sug_rep(&mut ctx, &lower);
        if conv != lower {
            self.sug_rep(&mut ctx, conv);
        }
        self.sug_map(&mut ctx);
        self.sug_edits(&mut ctx);
        self.sug_two_words(&mut ctx);
        let best = ctx.out.iter().map(|c| c.cost).fold(f32::MAX, f32::min);
        if (ctx.out.len() < max.max(5) || best > 1.1) && Instant::now() < ctx.deadline {
            self.sug_ngram(&mut ctx);
        }

        ctx.out.sort_by(|a, b| a.cost.partial_cmp(&b.cost).unwrap_or(std::cmp::Ordering::Equal).then(a.order.cmp(&b.order)));
        let mut res: Vec<String> = Vec::new();
        let mut seen: FastSet<String> = FastSet::default();
        for c in ctx.out {
            if seen.insert(self.lower_s(&c.text)) {
                res.push(self.oconv.apply(&c.text).into_owned());
                if res.len() >= max {
                    break;
                }
            }
        }
        res
    }

    /// A word is a good suggestion when it checks and is not marked NOSUGGEST.
    fn push_cand(&self, ctx: &mut SugCtx, text: String, bias: f32, compound: bool) {
        let lowered: Vec<char> = self.lower_s(&text).chars().collect();
        let d = wdist(&ctx.typed, &lowered, &self.neighbors);
        ctx.order += 1;
        let cost = d + bias + if compound { 0.5 } else { 0.0 };
        ctx.out.push(Cand { text, cost, order: ctx.order });
    }

    /// Checking used for candidates: capitalisation, hyphens, but none of the lenient fallbacks.
    fn spell_for_suggest(&self, w: &str) -> Res {
        let r = self.spell_cased(w);
        if r != Res::No {
            return r;
        }
        self.spell_breaks(w, 0).unwrap_or(Res::No)
    }

    /// Adds `s` (in the capitalisation of the typed word) when it is a word.
    fn try_cand(&self, ctx: &mut SugCtx, s: &str, bias: f32) {
        if s.is_empty() || ctx.out.len() >= MAX_CANDS {
            return;
        }
        if !ctx.seen.insert(s.to_string()) {
            return;
        }
        let mut forms: Vec<String> = Vec::with_capacity(3);
        match ctx.cap {
            Cap::Init => forms.push(self.init_cap_s(s)),
            Cap::All => forms.push(self.upper_s(s)),
            _ => {
                forms.push(s.to_string());
                // Words that only exist capitalised or in capitals ("Madrid", "ADN").
                let ic = self.init_cap_s(s);
                if ic != s && self.table.contains(&ic) {
                    forms.push(ic);
                }
                let up = self.upper_s(s);
                if up != s && self.table.contains(&up) {
                    forms.push(up);
                }
            }
        }
        for f in forms {
            if let Res::Yes(fs, comp) = self.spell_for_suggest(&f) {
                if self.has(fs, self.aff.nosuggest) {
                    continue;
                }
                if comp {
                    if ctx.cpd_count >= 3 {
                        continue;
                    }
                    ctx.cpd_count += 1;
                }
                self.push_cand(ctx, f, bias, comp);
                return;
            }
        }
    }

    /// The word with another capitalisation ("cAsa", "madrid" for "Madrid").
    fn sug_case(&self, ctx: &mut SugCtx, conv: &str) {
        let lower = self.lower_s(conv);
        let forms = [lower.clone(), self.init_cap_s(&lower), self.upper_s(&lower)];
        for f in forms {
            if f == conv {
                continue;
            }
            if let Res::Yes(fs, comp) = self.spell_for_suggest(&f) {
                if !self.has(fs, self.aff.nosuggest) && ctx.seen.insert(f.clone()) {
                    self.push_cand(ctx, f, -2.0, comp);
                }
            }
        }
    }

    /// REP rules: common misspellings of the language ("ke" -> "que").
    fn sug_rep(&self, ctx: &mut SugCtx, base: &str) {
        for (from, to) in &self.aff.rep {
            let mut f = from.as_str();
            let start = f.starts_with('^');
            if start {
                f = &f[1..];
            }
            let end = f.ends_with('$');
            if end {
                f = &f[..f.len() - 1];
            }
            if f.is_empty() {
                continue;
            }
            let f = f.replace('_', " ");
            let t = to.replace('_', " ");
            for (i, _) in base.match_indices(f.as_str()) {
                if (start && i != 0) || (end && i + f.len() != base.len()) {
                    continue;
                }
                let cand = format!("{}{}{}", &base[..i], t, &base[i + f.len()..]);
                if cand.contains(' ') {
                    let parts: Vec<&str> = cand.split(' ').collect();
                    let ok = parts.iter().all(|p| !p.is_empty() && matches!(self.spell_for_suggest(p), Res::Yes(..)));
                    if ok && ctx.seen.insert(cand.clone()) {
                        self.push_cand(ctx, cand, -0.2, false);
                    }
                } else {
                    self.try_cand(ctx, &cand, -0.4);
                }
            }
            if Instant::now() > ctx.deadline {
                return;
            }
        }
    }

    /// MAP groups: letters that look alike (accents, "ss" and "ß") swapped in the typed word.
    fn sug_map(&self, ctx: &mut SugCtx) {
        if self.aff.map.is_empty() {
            return;
        }
        let base: String = ctx.typed.iter().collect();
        let mut cur = String::new();
        let mut budget = 400i32;
        self.map_rec(ctx, &base, 0, &mut cur, 0, &mut budget);
    }

    fn map_rec(&self, ctx: &mut SugCtx, s: &str, i: usize, cur: &mut String, changes: u8, budget: &mut i32) {
        if *budget <= 0 || ctx.out.len() >= MAX_CANDS {
            return;
        }
        if i >= s.len() {
            if changes > 0 {
                *budget -= 1;
                let c = cur.clone();
                self.try_cand(ctx, &c, -0.3);
            }
            return;
        }
        let rest = &s[i..];
        if changes < 3 {
            for grp in &self.aff.map {
                for u in grp {
                    if !rest.starts_with(u.as_str()) {
                        continue;
                    }
                    for v in grp {
                        if v == u || v.chars().any(|c| c.is_uppercase()) {
                            continue;
                        }
                        let mark = cur.len();
                        cur.push_str(v);
                        self.map_rec(ctx, s, i + u.len(), cur, changes + 1, budget);
                        cur.truncate(mark);
                    }
                }
            }
        }
        let c = match rest.chars().next() {
            Some(c) => c,
            None => return,
        };
        let mark = cur.len();
        cur.push(c);
        self.map_rec(ctx, s, i + c.len_utf8(), cur, changes, budget);
        cur.truncate(mark);
    }

    /// One letter too many, missing, wrong, swapped or misplaced.
    fn sug_edits(&self, ctx: &mut SugCtx) {
        let w = ctx.typed.clone();
        let n = w.len();
        if n == 0 {
            return;
        }
        let mk = |v: &[char]| -> String { v.iter().collect() };
        // Swapped neighbours.
        for i in 0..n.saturating_sub(1) {
            if w[i] != w[i + 1] {
                let mut v = w.clone();
                v.swap(i, i + 1);
                self.try_cand(ctx, &mk(&v), 0.0);
            }
        }
        // Two swapped pairs in short words ("abcd" -> "badc").
        if n == 4 || n == 5 {
            let mut v = w.clone();
            v.swap(0, 1);
            v.swap(2, 3);
            self.try_cand(ctx, &mk(&v), 0.2);
            if n == 5 {
                let mut v = w.clone();
                v.swap(1, 2);
                v.swap(3, 4);
                self.try_cand(ctx, &mk(&v), 0.2);
            }
        }
        // Neighbouring keys.
        for i in 0..n {
            if let Some(nb) = self.neighbors.get(&w[i]) {
                for &c in nb {
                    let mut v = w.clone();
                    v[i] = c;
                    self.try_cand(ctx, &mk(&v), 0.0);
                }
            }
        }
        // A letter too many, and a letter written twice.
        if n > 1 {
            for i in 0..n {
                let mut v = w.clone();
                v.remove(i);
                self.try_cand(ctx, &mk(&v), 0.0);
            }
        }
        for i in 0..n {
            let mut v = w.clone();
            v.insert(i, w[i]);
            self.try_cand(ctx, &mk(&v), 0.0);
        }
        // Forgotten and wrong letters: the most common letters of the language first.
        let hot = self.try_letters.len().min(16);
        for range in [0..hot, hot..self.try_letters.len()] {
            if Instant::now() > ctx.deadline {
                return;
            }
            for i in 0..=n {
                for &c in &self.try_letters[range.clone()] {
                    let mut v = w.clone();
                    v.insert(i, c);
                    self.try_cand(ctx, &mk(&v), 0.0);
                }
                if Instant::now() > ctx.deadline {
                    return;
                }
            }
            for i in 0..n {
                for &c in &self.try_letters[range.clone()] {
                    if c != w[i] {
                        let mut v = w.clone();
                        v[i] = c;
                        self.try_cand(ctx, &mk(&v), 0.0);
                    }
                }
                if Instant::now() > ctx.deadline {
                    return;
                }
            }
        }
        // Swapped letters a little further apart, and a letter moved a few places.
        for i in 0..n {
            for j in (i + 2)..n.min(i + 5) {
                if w[i] != w[j] {
                    let mut v = w.clone();
                    v.swap(i, j);
                    self.try_cand(ctx, &mk(&v), 0.3);
                }
            }
        }
        if (4..=14).contains(&n) {
            for i in 0..n {
                for j in 0..n {
                    let d = if i > j { i - j } else { j - i };
                    if (2..=4).contains(&d) {
                        let mut v = w.clone();
                        let c = v.remove(i);
                        v.insert(j, c);
                        self.try_cand(ctx, &mk(&v), 0.3);
                    }
                }
            }
        }
        // "vacacation" -> "vacation": a pair of letters written twice.
        if n >= 4 {
            for i in 0..n - 3 {
                if w[i] == w[i + 2] && w[i + 1] == w[i + 3] {
                    let mut v = w.clone();
                    v.drain(i + 2..i + 4);
                    self.try_cand(ctx, &mk(&v), 0.0);
                }
            }
        }
    }

    /// Two words run together ("enla" -> "en la").
    fn sug_two_words(&self, ctx: &mut SugCtx) {
        let w = ctx.typed.clone();
        let n = w.len();
        if !(4..=40).contains(&n) {
            return;
        }
        let ok = |s: &str| -> bool {
            match self.spell_for_suggest(s) {
                Res::Yes(fs, false) => !self.has(fs, self.aff.nosuggest),
                _ => false,
            }
        };
        for i in 1..n {
            let (l, r) = (&w[..i], &w[i..]);
            let short = |s: &[char]| s.len() == 1 && "aeiouy".contains(s[0]);
            let allowed = (l.len() >= 2 && r.len() >= 2) || (short(l) && r.len() >= 3) || (short(r) && l.len() >= 3);
            if !allowed {
                continue;
            }
            let (ls, rs): (String, String) = (l.iter().collect(), r.iter().collect());
            if ok(&ls) && ok(&rs) {
                let text = match ctx.cap {
                    Cap::Init => format!("{} {}", self.init_cap_s(&ls), rs),
                    Cap::All => format!("{} {}", self.upper_s(&ls), self.upper_s(&rs)),
                    _ => format!("{ls} {rs}"),
                };
                if ctx.seen.insert(text.clone()) {
                    self.push_cand(ctx, text, 0.15, false);
                }
            }
        }
    }

    /// Letter-pair signatures of all the root words (built once, on the first need).
    fn ngram_index(&self) -> &(Vec<u128>, Vec<u8>) {
        self.ngram.get_or_init(|| {
            let mut sigs = Vec::with_capacity(self.table.ents.len());
            let mut lens = Vec::with_capacity(self.table.ents.len());
            for e in &self.table.ents {
                let (sig, n) = bigram_sig(self.table.text(e).chars());
                sigs.push(sig);
                lens.push(n.min(255) as u8);
            }
            (sigs, lens)
        })
    }

    /// Words that only share some letter pairs with the typed one, with all their endings.
    fn sug_ngram(&self, ctx: &mut SugCtx) {
        let typed = ctx.typed.clone();
        let lt = typed.len();
        if lt < 3 {
            return;
        }
        let (sig_t, _) = bigram_sig(typed.iter().copied());
        let need = ((lt as i32 - 1) * 2 / 5).max(1);
        let (sigs, lens) = self.ngram_index();
        let mut short: Vec<(i32, u32)> = Vec::new();
        for i in 0..sigs.len().min(self.table.ents.len()) {
            let diff = (lens[i] as i32 - lt as i32).abs();
            if diff > 3 {
                continue;
            }
            let common = (sigs[i] & sig_t).count_ones() as i32;
            if common < need {
                continue;
            }
            let text = self.table.text(&self.table.ents[i]);
            let prefix = text.chars().zip(typed.iter()).take(3).take_while(|(a, b)| a.to_lowercase().next() == Some(**b)).count() as i32;
            short.push((common * 3 + prefix * 2 - diff * 2, i as u32));
        }
        short.sort_unstable_by(|a, b| b.cmp(a));
        short.truncate(24);

        let limit = if lt <= 4 { 1.6 } else if lt <= 7 { 2.2 } else { 2.8 };
        let mut scored: Vec<(f32, String)> = Vec::new();
        let mut forms: Vec<String> = Vec::new();
        let mut fc: Vec<char> = Vec::new();
        for (_, ei) in short {
            if Instant::now() > ctx.deadline {
                break;
            }
            let e = self.table.ents[ei as usize];
            let fs = e.val;
            let a = &self.aff;
            if self.has(fs, a.forbidden) || self.has(fs, a.nosuggest) || self.has(fs, a.onlyincompound) {
                continue;
            }
            forms.clear();
            self.expand_forms(self.table.text(&e), fs, &mut forms);
            for f in forms.iter() {
                fc.clear();
                fc.extend(f.chars().flat_map(|c| c.to_lowercase()));
                if let Some(d) = wdist_lim(&typed, &fc, &self.neighbors, limit) {
                    scored.push((d, f.clone()));
                }
            }
        }
        scored.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
        let mut checked = 0;
        for (d, f) in scored {
            if checked >= 14 || Instant::now() > ctx.deadline {
                break;
            }
            let text = match ctx.cap {
                Cap::Init => {
                    if f.chars().any(|c| c.is_uppercase()) {
                        f
                    } else {
                        self.init_cap_s(&f)
                    }
                }
                Cap::All => self.upper_s(&f),
                _ => f,
            };
            if !ctx.seen.insert(text.clone()) {
                continue;
            }
            checked += 1;
            if let Res::Yes(fs, false) = self.spell_for_suggest(&text) {
                if !self.has(fs, self.aff.nosuggest) {
                    ctx.order += 1;
                    let order = ctx.order;
                    ctx.out.push(Cand { text, cost: d + 0.35, order });
                }
            }
        }
    }

    /// All the forms the dictionary derives from a root word (the word itself and every
    /// word its affix flags produce). Handy for tests and for dictionary tools.
    pub fn forms_of(&self, stem: &str) -> Vec<String> {
        let mut out = Vec::new();
        for fs in self.table.find(stem) {
            self.expand_forms(stem, fs, &mut out);
        }
        out.sort();
        out.dedup();
        out
    }

    /// Every form a root word can take with the affixes its flags allow (for suggestions).
    fn expand_forms(&self, stem: &str, fs: u32, out: &mut Vec<String>) {
        let a = &self.aff;
        if !self.has(fs, a.needaffix) {
            out.push(stem.to_string());
        }
        let flags = &self.sets[fs as usize];
        let mut sfx_forms: Vec<(String, u32)> = Vec::new();
        for &f in flags.iter() {
            let Some(list) = self.sfx.by_flag.get(&f) else { continue };
            for &ri in list {
                let r = &self.sfx.rules[ri as usize];
                if self.has(r.cont, a.onlyincompound) || !stem.ends_with(r.strip.as_str()) || !r.cond.matches_end(stem) {
                    continue;
                }
                let base = &stem[..stem.len() - r.strip.len()];
                if base.is_empty() && !a.fullstrip {
                    continue;
                }
                let form = format!("{base}{}", r.append);
                if !self.has(r.cont, a.needaffix) {
                    out.push(form.clone());
                }
                if r.cont != 0 {
                    for &cf in self.sets[r.cont as usize].iter() {
                        let Some(l2) = self.sfx.by_flag.get(&cf) else { continue };
                        for &r2i in l2 {
                            let r2 = &self.sfx.rules[r2i as usize];
                            if form.ends_with(r2.strip.as_str()) && r2.cond.matches_end(&form) {
                                let b2 = &form[..form.len() - r2.strip.len()];
                                if !b2.is_empty() {
                                    out.push(format!("{b2}{}", r2.append));
                                }
                            }
                        }
                    }
                }
                if r.cross {
                    sfx_forms.push((form, ri));
                }
                if out.len() > 6000 {
                    return;
                }
            }
        }
        for &f in flags.iter() {
            let Some(list) = self.pfx.by_flag.get(&f) else { continue };
            for &ri in list {
                let p = &self.pfx.rules[ri as usize];
                if self.has(p.cont, a.onlyincompound) || !stem.starts_with(p.strip.as_str()) || !p.cond.matches_start(stem) {
                    continue;
                }
                let pf = format!("{}{}", p.append, &stem[p.strip.len()..]);
                if !self.has(p.cont, a.needaffix) {
                    out.push(pf);
                }
                if p.cross {
                    for (sf, _) in &sfx_forms {
                        if sf.starts_with(p.strip.as_str()) {
                            out.push(format!("{}{}", p.append, &sf[p.strip.len()..]));
                        }
                    }
                }
                if out.len() > 6000 {
                    return;
                }
            }
        }
    }
}


// DEBUG-BEGIN
impl Speller {
    #[doc(hidden)]
    pub fn debug_path(&self, w: &str) -> String {
        let mut s = String::new();
        let ex: Vec<u32> = self.table.find(w).collect();
        s.push_str(&format!("exact={:?} ", ex));
        for &e in &ex {
            s.push_str(&format!("set{}={:?} ", e, self.sets[e as usize]));
        }
        s.push_str(&format!("forbidden={} keepcase={} needaffix={} onlyincompound={} ", self.aff.forbidden, self.aff.keepcase, self.aff.needaffix, self.aff.onlyincompound));
        let a = self.affix_check(&self.table, w, 0, Cpd::Not);
        s.push_str(&format!("affix={:?} ", a));
        if let Some(fs) = a {
            s.push_str(&format!("rootflags={:?} ", self.sets[fs as usize]));
        }
        s.push_str(&format!("cpdrule={} ", self.cpd_rule_check(w)));
        s.push_str(&format!("cpd={} ", self.compound_check(w)));
        s.push_str(&format!("verdict={:?} ", self.verdict(w)));
        s
    }
}
impl Speller {
    #[doc(hidden)]
    pub fn debug_phases(&self, word: &str) -> String {
        let prepared = self.prepare(word);
        let conv = prepared.trim_end_matches('.');
        let lower = self.lower_s(conv);
        let mut ctx = SugCtx {
            typed: lower.chars().collect(),
            cap: cap_type(conv),
            seen: FastSet::default(),
            out: Vec::new(),
            deadline: Instant::now() + Duration::from_millis(10_000),
            cpd_count: 0,
            order: 0,
        };
        let mut s = String::new();
        let t = Instant::now();
        self.sug_case(&mut ctx, conv);
        self.sug_rep(&mut ctx, &lower);
        s.push_str(&format!("rep {:?} ({} cands) ", t.elapsed(), ctx.out.len()));
        let t = Instant::now();
        self.sug_map(&mut ctx);
        s.push_str(&format!("map {:?} ({}) ", t.elapsed(), ctx.out.len()));
        let t = Instant::now();
        self.sug_edits(&mut ctx);
        s.push_str(&format!("edits {:?} ({}) seen={} ", t.elapsed(), ctx.out.len(), ctx.seen.len()));
        let t = Instant::now();
        self.sug_two_words(&mut ctx);
        s.push_str(&format!("two {:?} ({}) ", t.elapsed(), ctx.out.len()));
        let t = Instant::now();
        self.sug_ngram(&mut ctx);
        s.push_str(&format!("ngram {:?} ({}) ", t.elapsed(), ctx.out.len()));
        s
    }
}
impl Speller {
    #[doc(hidden)]
    pub fn debug_split(&self, w: &str, n: u32) -> String {
        let t = &self.table;
        let mut out = String::new();
        let i = Instant::now();
        for _ in 0..n { std::hint::black_box(self.prefix_check(t, w, 0, Cpd::Not, false)); }
        out.push_str(&format!("prefix {:?} ", i.elapsed() / n));
        let i = Instant::now();
        for _ in 0..n { std::hint::black_box(self.suffix_check(t, w, None, 0, 0, Cpd::Not)); }
        out.push_str(&format!("suffix {:?} ", i.elapsed() / n));
        let i = Instant::now();
        for _ in 0..n { std::hint::black_box(self.suffix_check_two(t, w, None, 0)); }
        out.push_str(&format!("suffix2 {:?} ", i.elapsed() / n));
        let i = Instant::now();
        for _ in 0..n { std::hint::black_box(self.prefix_check(t, w, 0, Cpd::Not, true)); }
        out.push_str(&format!("prefix2 {:?} ", i.elapsed() / n));
        let i = Instant::now();
        for _ in 0..n { std::hint::black_box(self.checkword(w)); }
        out.push_str(&format!("checkword {:?} ", i.elapsed() / n));
        let i = Instant::now();
        for _ in 0..n { std::hint::black_box(self.verdict(w)); }
        out.push_str(&format!("verdict {:?} ", i.elapsed() / n));
        out
    }
}
// DEBUG-END

// ---------------------------------------------------------------------------------------------
// Checking whole texts: words, languages, a cache
// ---------------------------------------------------------------------------------------------

/// A candidate word found in a text.
struct Tok {
    start: usize,
    end: usize,
    has_digit: bool,
    has_underscore: bool,
    /// The next character is a dot (an abbreviation such as "etc." may be listed with it).
    dot_after: bool,
    /// "p.ej.", "a.m.", "U.S.A.": letters and dots, taken as an abbreviation.
    abbreviation: bool,
}

fn is_joiner(c: char) -> bool {
    is_apostrophe(c) || is_hyphen(c) || c == '\u{00B7}'
}

fn is_tld(s: &str) -> bool {
    matches!(
        s,
        "com" | "org" | "net" | "edu" | "gov" | "int" | "info" | "biz" | "io" | "app" | "dev" | "eu" | "es" | "mx" | "ar" | "cl" | "co" | "pe"
            | "uy" | "ve" | "uk" | "de" | "fr" | "it" | "pt" | "br" | "nl" | "us" | "ca" | "ru" | "cn" | "jp" | "ch" | "at" | "be" | "se" | "no"
            | "dk" | "fi" | "pl" | "cat" | "xyz" | "online" | "site" | "shop" | "blog" | "tv" | "me" | "ai"
    )
}

/// Web addresses, e-mail addresses, paths and domain names are not words to check.
fn skip_chunk(chunk: &str) -> bool {
    let c = chunk.trim_matches(|c: char| !(c.is_alphanumeric() || c == '/' || c == '~' || c == '\\'));
    if c.len() < 4 {
        return false;
    }
    let l = c.to_lowercase();
    if l.contains("://") || l.starts_with("www.") || l.starts_with("mailto:") || l.starts_with("file:") || l.starts_with("ftp.") {
        return true;
    }
    if let Some(at) = c.find('@') {
        if at > 0 && c[at + 1..].contains('.') {
            return true;
        }
    }
    // Paths: "/usr/bin", "~/Documentos", "C:\Users".
    if (c.starts_with('/') && c[1..].contains('/')) || c.starts_with("~/") || c.starts_with("./") || c.starts_with("../") {
        return true;
    }
    let b = c.as_bytes();
    if b.len() > 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/') {
        return true;
    }
    // Domain names: "ejemplo.com", "mi-sitio.org".
    if let Some(dot) = l.rfind('.') {
        let (host, tld) = (&l[..dot], &l[dot + 1..]);
        if is_tld(tld) && !host.is_empty() && host.chars().all(|ch| ch.is_alphanumeric() || ch == '-' || ch == '.') && host.chars().any(|ch| ch.is_alphabetic()) {
            return true;
        }
    }
    false
}

/// Finds the words of a text (byte ranges), skipping addresses; apostrophes and hyphens
/// between letters stay inside the word.
fn scan_words(text: &str) -> Vec<Tok> {
    let cs: Vec<(usize, char)> = text.char_indices().collect();
    let n = cs.len();
    let at = |i: usize| -> usize { if i < n { cs[i].0 } else { text.len() } };
    let mut out = Vec::new();
    let mut i = 0;
    while i < n {
        if cs[i].1.is_whitespace() {
            i += 1;
            continue;
        }
        let mut j = i;
        while j < n && !cs[j].1.is_whitespace() {
            j += 1;
        }
        if skip_chunk(&text[at(i)..at(j)]) {
            i = j;
            continue;
        }
        let mut k = i;
        while k < j {
            let c = cs[k].1;
            if !(is_word_char(c) || c == '_') {
                k += 1;
                continue;
            }
            let s = k;
            let mut e = k;
            let mut has_digit = false;
            let mut has_us = false;
            loop {
                if e < j && (is_word_char(cs[e].1) || cs[e].1 == '_') {
                    if cs[e].1.is_numeric() {
                        has_digit = true;
                    }
                    if cs[e].1 == '_' {
                        has_us = true;
                    }
                    e += 1;
                    continue;
                }
                if e > s && e + 1 < j && is_word_char(cs[e + 1].1) {
                    let jc = cs[e].1;
                    let prev_digit = cs[e - 1].1.is_numeric();
                    let next_digit = cs[e + 1].1.is_numeric();
                    if is_joiner(jc) || ((jc == '.' || jc == ',') && prev_digit && next_digit) {
                        e += 1;
                        continue;
                    }
                }
                break;
            }
            // Abbreviations written with dots: "p.ej.", "a.m.", "U.S.A.".
            let mut p = e;
            let mut segs = 1usize;
            let mut all_short = e - s <= 3;
            let mut all_single = e - s == 1;
            let mut ended_dot = false;
            while p < j && cs[p].1 == '.' && all_short {
                if p + 1 < j && cs[p + 1].1.is_alphabetic() {
                    let mut q = p + 1;
                    while q < j && cs[q].1.is_alphabetic() {
                        q += 1;
                    }
                    if q - (p + 1) > 3 {
                        all_short = false;
                        break;
                    }
                    if q - (p + 1) != 1 {
                        all_single = false;
                    }
                    segs += 1;
                    p = q;
                } else {
                    ended_dot = true;
                    p += 1;
                    break;
                }
            }
            if segs >= 2 && all_short && (ended_dot || all_single) {
                out.push(Tok { start: at(s), end: at(p), has_digit, has_underscore: has_us, dot_after: false, abbreviation: true });
                k = p;
                continue;
            }
            let after_hash = s > i && matches!(cs[s - 1].1, '#' | '@');
            if !after_hash {
                out.push(Tok { start: at(s), end: at(e), has_digit, has_underscore: has_us, dot_after: e < j && cs[e].1 == '.', abbreviation: false });
            }
            k = e;
        }
        i = j;
    }
    out
}

struct Slot {
    speller: Option<Speller>,
    cache: HashMap<String, bool>,
}

/// Spell checker for several languages: dictionaries load the first time a language is used,
/// words already checked are remembered, personal words and ignored words apply everywhere.
pub struct Checker {
    /// Do not mark words written in capitals ("NASA", "PDF").
    pub ignore_uppercase: bool,
    /// Do not mark words that contain digits ("mp3", "A4").
    pub ignore_with_digits: bool,
    dicts: Option<Vec<DictInfo>>,
    langs: HashMap<String, Slot>,
    personal: Vec<String>,
    ignored: Vec<String>,
}

impl Default for Checker {
    fn default() -> Checker {
        Checker::new()
    }
}

fn norm_lang(l: &str) -> String {
    l.trim().replace('-', "_")
}

/// The usual region of a language, to choose among several dictionaries of it ("es" -> es_ES).
fn default_region(prim: &str) -> String {
    match prim {
        "en" => "US".to_string(),
        "sv" => "SE".to_string(),
        "da" => "DK".to_string(),
        "el" => "GR".to_string(),
        "cs" => "CZ".to_string(),
        "uk" => "UA".to_string(),
        "nb" | "nn" | "no" => "NO".to_string(),
        "sl" => "SI".to_string(),
        "ko" => "KR".to_string(),
        "gl" | "eu" | "ca" => "ES".to_string(),
        "oc" => "FR".to_string(),
        "lb" => "LU".to_string(),
        "vi" => "VN".to_string(),
        "kk" => "KZ".to_string(),
        "et" => "EE".to_string(),
        "he" => "IL".to_string(),
        "ar" => "SA".to_string(),
        "sr" => "RS".to_string(),
        p => p.to_uppercase(),
    }
}

/// Picks the dictionary for a language code ("es", "es-ES", "es_MX").
fn pick_dict<'a>(dicts: &'a [DictInfo], lang: &str) -> Option<&'a DictInfo> {
    let want = norm_lang(lang);
    if want.is_empty() {
        return None;
    }
    if let Some(d) = dicts.iter().find(|d| d.lang.eq_ignore_ascii_case(&want)) {
        return Some(d);
    }
    let prim = want.split('_').next().unwrap_or("").to_ascii_lowercase();
    let same: Vec<&DictInfo> = dicts.iter().filter(|d| d.lang.split('_').next().map_or(false, |p| p.eq_ignore_ascii_case(&prim))).collect();
    if same.is_empty() {
        return None;
    }
    let home = format!("{prim}_{}", default_region(&prim));
    same.iter().find(|d| d.lang.eq_ignore_ascii_case(&home)).copied().or_else(|| same.first().copied())
}

impl Checker {
    /// A checker that finds the installed dictionaries the first time it needs them.
    pub fn new() -> Checker {
        Checker { ignore_uppercase: true, ignore_with_digits: true, dicts: None, langs: HashMap::new(), personal: Vec::new(), ignored: Vec::new() }
    }

    /// A checker over a given list of dictionaries (see `find_dictionaries`).
    pub fn with_dictionaries(dicts: Vec<DictInfo>) -> Checker {
        let mut c = Checker::new();
        c.dicts = Some(dicts);
        c
    }

    /// The dictionaries available (searched on the first call).
    pub fn dictionaries(&mut self) -> &[DictInfo] {
        self.dicts.get_or_insert_with(find_dictionaries)
    }

    /// The code of the dictionary that serves a language ("es" -> "es_ES"), if there is one.
    pub fn resolve(&mut self, lang: &str) -> Option<String> {
        let d = self.dicts.get_or_insert_with(find_dictionaries);
        pick_dict(d, lang).map(|d| d.lang.clone())
    }

    pub fn has_language(&mut self, lang: &str) -> bool {
        self.resolve(lang).is_some()
    }

    /// Words added to the personal dictionary (apply to every language).
    pub fn personal(&self) -> &[String] {
        &self.personal
    }

    /// Replaces the personal dictionary (after `load_personal`). Words that were removed leave
    /// the dictionaries already loaded (they load again when next used).
    pub fn set_personal(&mut self, words: Vec<String>) {
        let kept = self.personal.iter().all(|p| words.contains(p));
        self.personal = words;
        if !kept {
            self.langs.clear();
            return;
        }
        for slot in self.langs.values_mut() {
            slot.cache.clear();
            if let Some(sp) = slot.speller.as_mut() {
                for w in &self.personal {
                    sp.add_word(w);
                }
            }
        }
    }

    /// Adds a word to the personal dictionary; store it with `save_personal(checker.personal())`.
    pub fn add_word(&mut self, word: &str) {
        let w = word.trim();
        if w.is_empty() {
            return;
        }
        if !self.personal.iter().any(|p| p == w) {
            self.personal.push(w.to_string());
        }
        for slot in self.langs.values_mut() {
            slot.cache.clear();
            if let Some(sp) = slot.speller.as_mut() {
                sp.add_word(w);
            }
        }
    }

    /// Accepts the word for the rest of the session ("Omitir todo").
    pub fn ignore_word(&mut self, word: &str) {
        let w = word.trim();
        if w.is_empty() {
            return;
        }
        self.ignored.push(w.to_string());
        for slot in self.langs.values_mut() {
            slot.cache.clear();
            if let Some(sp) = slot.speller.as_mut() {
                sp.ignore(w);
            }
        }
    }

    /// Loads the speller of a language when it is first used.
    fn slot(&mut self, lang: &str) -> Option<&mut Slot> {
        let info = {
            let d = self.dicts.get_or_insert_with(find_dictionaries);
            pick_dict(d, lang)?.clone()
        };
        if !self.langs.contains_key(&info.lang) {
            let speller = Speller::load(&info.aff, &info.dic).ok().map(|mut sp| {
                for w in &self.personal {
                    sp.add_word(w);
                }
                for w in &self.ignored {
                    sp.ignore(w);
                }
                sp
            });
            self.langs.insert(info.lang.clone(), Slot { speller, cache: HashMap::new() });
        }
        let slot = self.langs.get_mut(&info.lang)?;
        if slot.speller.is_none() {
            return None;
        }
        Some(slot)
    }

    /// The speller of a language, loading it if needed.
    pub fn speller(&mut self, lang: &str) -> Option<&mut Speller> {
        self.slot(lang)?.speller.as_mut()
    }

    /// Is the word right in that language? True also when there is no dictionary for it.
    pub fn check_word(&mut self, lang: &str, word: &str) -> bool {
        match self.slot(lang) {
            Some(slot) => slot.speller.as_ref().map_or(true, |sp| sp.check(word)),
            None => true,
        }
    }

    /// Corrections for a word, best first (empty without a dictionary).
    pub fn suggest(&mut self, lang: &str, word: &str, max: usize) -> Vec<String> {
        match self.slot(lang) {
            Some(slot) => slot.speller.as_ref().map_or_else(Vec::new, |sp| sp.suggest(word, max)),
            None => Vec::new(),
        }
    }

    /// Byte ranges (start, end) of the misspelled words of a text. Numbers, web and e-mail
    /// addresses, one-letter words, and (by the options) words in capitals or with digits are
    /// skipped; a hyphenated word marks only the parts that are wrong.
    pub fn check_text(&mut self, lang: &str, text: &str) -> Vec<(usize, usize)> {
        let (iu, id) = (self.ignore_uppercase, self.ignore_with_digits);
        let Some(slot) = self.slot(lang) else { return Vec::new() };
        let Slot { speller, cache } = slot;
        let Some(sp) = speller.as_ref() else { return Vec::new() };
        if cache.len() > 60_000 {
            cache.clear();
        }
        let mut out = Vec::new();
        let check_cached = |w: &str, dot: bool, cache: &mut HashMap<String, bool>| -> bool {
            let key = if dot { format!("{w}.") } else { w.to_string() };
            if let Some(&b) = cache.get(&key) {
                return b;
            }
            let b = sp.check(&key);
            cache.insert(key, b);
            b
        };
        for t in scan_words(text) {
            if t.abbreviation || t.has_underscore {
                continue;
            }
            let raw = &text[t.start..t.end];
            let word: Cow<str> = if raw.contains('\u{00AD}') { Cow::Owned(raw.replace('\u{00AD}', "")) } else { Cow::Borrowed(raw) };
            let letters = word.chars().filter(|c| c.is_alphabetic()).count();
            if letters < 2 && !t.has_digit {
                continue;
            }
            if t.has_digit && (id || letters == 0) {
                continue;
            }
            if iu && letters >= 2 && !word.chars().any(|c| c.is_lowercase()) {
                continue;
            }
            if check_cached(&word, t.dot_after, cache) {
                continue;
            }
            if word.chars().any(is_hyphen) {
                // Mark the parts that are wrong rather than the whole hyphenated word.
                let mut bad_parts = Vec::new();
                let mut off = t.start;
                for part in raw.split(is_hyphen) {
                    let (ps, pe) = (off, off + part.len());
                    off = pe + raw[pe - t.start..].chars().next().map_or(0, |c| c.len_utf8());
                    let clean: Cow<str> = if part.contains('\u{00AD}') { Cow::Owned(part.replace('\u{00AD}', "")) } else { Cow::Borrowed(part) };
                    if clean.chars().filter(|c| c.is_alphabetic()).count() < 2 {
                        continue;
                    }
                    if !check_cached(&clean, false, cache) {
                        bad_parts.push((ps, pe));
                    }
                }
                if bad_parts.is_empty() {
                    out.push((t.start, t.end));
                } else {
                    out.extend(bad_parts);
                }
                continue;
            }
            out.push((t.start, t.end));
        }
        out
    }
}


// ---------------------------------------------------------------------------------------------
// Finding dictionaries on this computer
// ---------------------------------------------------------------------------------------------

/// A dictionary found on this computer.
#[derive(Clone, Debug, PartialEq)]
pub struct DictInfo {
    /// Language code with an underscore: "es_ES", "en_US", "ca_ES_valencia".
    pub lang: String,
    /// Name in Spanish: "Español (España)", "Inglés (EE. UU.)".
    pub name: String,
    pub aff: PathBuf,
    pub dic: PathBuf,
    /// MyThes thesaurus files (index, data) of the language, when there are some.
    pub thesaurus: Option<(PathBuf, PathBuf)>,
}

fn home_dir() -> PathBuf {
    for var in ["HOME", "USERPROFILE"] {
        if let Some(h) = std::env::var_os(var) {
            if !h.is_empty() {
                return PathBuf::from(h);
            }
        }
    }
    PathBuf::from(".")
}

/// The folder where PressCraft keeps the user's dictionaries, personal words, autocorrect and
/// AutoText (it may not exist yet).
pub fn user_dict_dir() -> PathBuf {
    if cfg!(target_os = "windows") {
        let base = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(|| home_dir().join("AppData").join("Roaming"));
        base.join("PressCraft").join("Diccionarios")
    } else if cfg!(target_os = "macos") {
        home_dir().join("Library").join("Application Support").join("PressCraft").join("Diccionarios")
    } else {
        home_dir().join(".local").join("share").join("PressCraft").join("Diccionarios")
    }
}

/// Sub-folders of `parent` whose name starts with `prefix`, in name order.
fn list_dirs(parent: &Path, prefix: &str) -> Vec<PathBuf> {
    let Ok(rd) = fs::read_dir(parent) else { return Vec::new() };
    let mut v: Vec<PathBuf> = rd
        .filter_map(|e| e.ok())
        .filter(|e| e.path().is_dir() && e.file_name().to_string_lossy().starts_with(prefix))
        .map(|e| e.path())
        .collect();
    v.sort();
    v
}

/// Folders to search, with their rank: 0 the user's own, 1 LibreOffice, 2 ONLYOFFICE, 3 the system.
fn dictionary_roots() -> Vec<(u8, PathBuf)> {
    let home = home_dir();
    let mut v: Vec<(u8, PathBuf)> = Vec::new();
    let ud = user_dict_dir();
    v.push((0, ud.clone()));
    for sub in list_dirs(&ud, "") {
        v.push((0, sub));
    }
    if cfg!(target_os = "macos") {
        v.push((0, home.join("Library").join("Spelling")));
    }
    let mut lo: Vec<PathBuf> = vec![
        PathBuf::from("/Applications/LibreOffice.app/Contents/Resources/extensions"),
        home.join("Applications/LibreOffice.app/Contents/Resources/extensions"),
        PathBuf::from("/usr/lib/libreoffice/share/extensions"),
        PathBuf::from("/usr/lib64/libreoffice/share/extensions"),
        PathBuf::from("/usr/local/lib/libreoffice/share/extensions"),
        PathBuf::from(r"C:\Program Files\LibreOffice\share\extensions"),
        PathBuf::from(r"C:\Program Files (x86)\LibreOffice\share\extensions"),
    ];
    for opt in list_dirs(Path::new("/opt"), "libreoffice") {
        lo.push(opt.join("share").join("extensions"));
    }
    for parent in lo {
        for d in list_dirs(&parent, "dict-") {
            v.push((1, d));
        }
    }
    for parent in [
        "/Applications/ONLYOFFICE.app/Contents/Resources/dictionaries",
        "/opt/onlyoffice/desktopeditors/dictionaries",
        r"C:\Program Files\ONLYOFFICE\DesktopEditors\dictionaries",
        r"C:\Program Files (x86)\ONLYOFFICE\DesktopEditors\dictionaries",
    ] {
        for d in list_dirs(Path::new(parent), "") {
            v.push((2, d));
        }
    }
    for dir in [
        "/usr/share/hunspell",
        "/usr/share/myspell/dicts",
        "/usr/share/myspell",
        "/usr/share/mythes",
        "/usr/local/share/hunspell",
        "/opt/homebrew/share/hunspell",
        "/Library/Spelling",
    ] {
        v.push((3, PathBuf::from(dir)));
    }
    v
}

struct FoundDict {
    lang: String,
    aff: PathBuf,
    dic: PathBuf,
    rank: u8,
}

struct FoundThes {
    locales: Vec<String>,
    idx: PathBuf,
    dat: PathBuf,
    rank: u8,
}

/// The text of a `<prop oor:name="..."><value>...</value>` in a LibreOffice dictionaries.xcu node.
fn xcu_value<'a>(seg: &'a str, prop: &str) -> Option<&'a str> {
    let key = format!("oor:name=\"{prop}\"");
    let p = seg.find(&key)?;
    let rest = &seg[p..];
    let v0 = rest.find("<value>")? + 7;
    let v1 = rest[v0..].find("</value>")? + v0;
    Some(rest[v0..v1].trim())
}

/// Reads LibreOffice's list of the dictionaries of an extension folder.
fn parse_xcu(dir: &Path, text: &str, rank: u8, found: &mut Vec<FoundDict>, thes: &mut Vec<FoundThes>, claimed: &mut Vec<PathBuf>) {
    for seg in text.split("<node ").skip(1) {
        let (Some(format), Some(locs)) = (xcu_value(seg, "Format"), xcu_value(seg, "Locations")) else { continue };
        let locales: Vec<String> = xcu_value(seg, "Locales").unwrap_or("").split_whitespace().map(norm_lang).collect();
        let paths: Vec<PathBuf> = locs.split_whitespace().map(|p| dir.join(p.replace("%origin%", "").trim_start_matches('/'))).collect();
        let with_ext = |ext: &str| paths.iter().find(|p| p.extension().map_or(false, |e| e == ext)).cloned();
        match format {
            "DICT_SPELL" => {
                if let (Some(aff), Some(dic)) = (with_ext("aff"), with_ext("dic")) {
                    if aff.exists() && dic.exists() {
                        let lang = locales.first().cloned().unwrap_or_else(|| aff.file_stem().map(|s| norm_lang(&s.to_string_lossy())).unwrap_or_default());
                        claimed.push(aff.clone());
                        found.push(FoundDict { lang, aff, dic, rank });
                    }
                }
            }
            "DICT_THES" => {
                let dat = with_ext("dat");
                let idx = with_ext("idx").or_else(|| dat.as_ref().map(|d| d.with_extension("idx")));
                if let (Some(dat), Some(idx)) = (dat, idx) {
                    if dat.exists() && idx.exists() {
                        thes.push(FoundThes { locales, idx, dat, rank });
                    }
                }
            }
            _ => {}
        }
    }
}

/// "th_es_v2.idx" -> "es", "th_en_US_v2.idx" -> "en_US", "thes_fr.idx" -> "fr".
fn thesaurus_locale(file: &str) -> String {
    let stem = file.trim_end_matches(".idx");
    let stem = stem.strip_prefix("thes_").or_else(|| stem.strip_prefix("th_")).unwrap_or(stem);
    let keep: Vec<&str> = stem
        .split('_')
        .filter(|p| !(p.len() == 2 && p.starts_with('v') && p[1..].chars().all(|c| c.is_ascii_digit())) && !p.eq_ignore_ascii_case("thes") && !p.eq_ignore_ascii_case("thesaurus"))
        .collect();
    keep.join("_")
}

/// Does the text look like a language code ("es", "pt_BR", "sr_Latn_RS")?
fn plausible_lang(l: &str) -> bool {
    let first = l.split('_').next().unwrap_or("");
    (2..=3).contains(&first.len()) && first.chars().all(|c| c.is_ascii_lowercase())
}

fn scan_dir(dir: &Path, rank: u8, found: &mut Vec<FoundDict>, thes: &mut Vec<FoundThes>) {
    let Ok(rd) = fs::read_dir(dir) else { return };
    let mut names: Vec<String> = rd.filter_map(|e| e.ok()).filter_map(|e| e.file_name().into_string().ok()).collect();
    names.sort();
    let mut claimed: Vec<PathBuf> = Vec::new();
    if names.iter().any(|n| n == "dictionaries.xcu") {
        if let Ok(text) = fs::read_to_string(dir.join("dictionaries.xcu")) {
            parse_xcu(dir, &text, rank, found, thes, &mut claimed);
        }
    }
    for n in &names {
        if let Some(stem) = n.strip_suffix(".aff") {
            let aff = dir.join(n);
            let dic = dir.join(format!("{stem}.dic"));
            let lang = norm_lang(stem);
            if claimed.contains(&aff) || !dic.is_file() || !plausible_lang(&lang) || stem.starts_with("hyph") || stem.ends_with("_oo3") {
                continue;
            }
            found.push(FoundDict { lang, aff, dic, rank });
        } else if (n.starts_with("th_") || n.starts_with("thes_")) && n.ends_with(".idx") {
            let idx = dir.join(n);
            let dat = idx.with_extension("dat");
            let loc = thesaurus_locale(n);
            if dat.is_file() && plausible_lang(&loc) && !thes.iter().any(|t| t.idx == idx) {
                thes.push(FoundThes { locales: vec![loc], idx, dat, rank });
            }
        }
    }
}

/// Dictionaries installed for the user, LibreOffice, ONLYOFFICE or the system, one per
/// language (the user's folder wins, then LibreOffice, ONLYOFFICE and the system), by name.
pub fn find_dictionaries() -> Vec<DictInfo> {
    let mut found: Vec<FoundDict> = Vec::new();
    let mut thes: Vec<FoundThes> = Vec::new();
    let mut seen_dirs: HashSet<PathBuf> = HashSet::new();
    for (rank, dir) in dictionary_roots() {
        if seen_dirs.insert(dir.clone()) {
            scan_dir(&dir, rank, &mut found, &mut thes);
        }
    }
    assemble(found, thes)
}

/// One dictionary per language (lowest rank first), each with the thesaurus that fits it.
fn assemble(mut found: Vec<FoundDict>, mut thes: Vec<FoundThes>) -> Vec<DictInfo> {
    found.sort_by_key(|f| f.rank);
    thes.sort_by_key(|t| t.rank);
    let mut langs: HashSet<String> = HashSet::new();
    let mut out: Vec<DictInfo> = Vec::new();
    for f in found {
        if !langs.insert(f.lang.to_ascii_lowercase()) {
            continue;
        }
        let prim = f.lang.split('_').next().unwrap_or("").to_ascii_lowercase();
        let exact = thes.iter().find(|t| t.locales.iter().any(|l| l.eq_ignore_ascii_case(&f.lang)));
        let by_lang = || {
            let home = format!("{prim}_{}", default_region(&prim));
            let same: Vec<&FoundThes> = thes.iter().filter(|t| t.locales.iter().any(|l| l.split('_').next().map_or(false, |p| p.eq_ignore_ascii_case(&prim)))).collect();
            same.iter().find(|t| t.locales.iter().any(|l| l.eq_ignore_ascii_case(&home))).copied().or_else(|| same.first().copied())
        };
        let thesaurus = exact.or_else(by_lang).map(|t| (t.idx.clone(), t.dat.clone()));
        out.push(DictInfo { name: display_name(&f.lang), lang: f.lang, aff: f.aff, dic: f.dic, thesaurus });
    }
    out.sort_by(|a, b| fold_key(&a.name).cmp(&fold_key(&b.name)).then(a.lang.cmp(&b.lang)));
    out
}

/// Lowercase without accents, for sorting names.
fn fold_key(s: &str) -> String {
    s.chars().flat_map(|c| c.to_lowercase()).map(fold_char).collect()
}

// ----- names in Spanish -----

fn language_name(code: &str) -> Option<&'static str> {
    Some(match code {
        "es" => "Español",
        "en" => "Inglés",
        "fr" => "Francés",
        "de" => "Alemán",
        "it" => "Italiano",
        "pt" => "Portugués",
        "ca" => "Catalán",
        "gl" => "Gallego",
        "eu" => "Euskera",
        "nl" => "Neerlandés",
        "ru" => "Ruso",
        "pl" => "Polaco",
        "sv" => "Sueco",
        "da" => "Danés",
        "nb" => "Noruego (bokmål)",
        "nn" => "Noruego (nynorsk)",
        "no" => "Noruego",
        "fi" => "Finés",
        "hu" => "Húngaro",
        "cs" => "Checo",
        "sk" => "Eslovaco",
        "ro" => "Rumano",
        "el" => "Griego",
        "tr" => "Turco",
        "uk" => "Ucraniano",
        "bg" => "Búlgaro",
        "hr" => "Croata",
        "sl" => "Esloveno",
        "sr" => "Serbio",
        "lt" => "Lituano",
        "lv" => "Letón",
        "et" => "Estonio",
        "ar" => "Árabe",
        "he" => "Hebreo",
        "fa" => "Persa",
        "hi" => "Hindi",
        "ko" => "Coreano",
        "ja" => "Japonés",
        "zh" => "Chino",
        "vi" => "Vietnamita",
        "id" => "Indonesio",
        "kk" => "Kazajo",
        "lb" => "Luxemburgués",
        "mn" => "Mongol",
        "oc" => "Occitano",
        "az" => "Azerí",
        "uz" => "Uzbeko",
        "th" => "Tailandés",
        "ms" => "Malayo",
        "af" => "Afrikáans",
        "sq" => "Albanés",
        "be" => "Bielorruso",
        "mk" => "Macedonio",
        "is" => "Islandés",
        "ga" => "Irlandés",
        "cy" => "Galés",
        "la" => "Latín",
        "eo" => "Esperanto",
        "br" => "Bretón",
        "mt" => "Maltés",
        "ka" => "Georgiano",
        "hy" => "Armenio",
        "ta" => "Tamil",
        "bn" => "Bengalí",
        "ur" => "Urdu",
        "sw" => "Suajili",
        "tl" => "Tagalo",
        "ne" => "Nepalí",
        "km" => "Jemer",
        "lo" => "Lao",
        "my" => "Birmano",
        "gd" => "Gaélico escocés",
        _ => return None,
    })
}

fn region_name(code: &str) -> Option<&'static str> {
    Some(match code {
        "ES" => "España",
        "MX" => "México",
        "AR" => "Argentina",
        "BO" => "Bolivia",
        "CL" => "Chile",
        "CO" => "Colombia",
        "CR" => "Costa Rica",
        "CU" => "Cuba",
        "DO" => "Rep. Dominicana",
        "EC" => "Ecuador",
        "GQ" => "Guinea Ecuatorial",
        "GT" => "Guatemala",
        "HN" => "Honduras",
        "NI" => "Nicaragua",
        "PA" => "Panamá",
        "PE" => "Perú",
        "PH" => "Filipinas",
        "PR" => "Puerto Rico",
        "PY" => "Paraguay",
        "SV" => "El Salvador",
        "UY" => "Uruguay",
        "VE" => "Venezuela",
        "US" => "EE. UU.",
        "GB" => "Reino Unido",
        "AU" => "Australia",
        "CA" => "Canadá",
        "ZA" => "Sudáfrica",
        "IE" => "Irlanda",
        "NZ" => "Nueva Zelanda",
        "IN" => "India",
        "NA" => "Namibia",
        "ZW" => "Zimbabue",
        "JM" => "Jamaica",
        "BZ" => "Belice",
        "BS" => "Bahamas",
        "TT" => "Trinidad y Tobago",
        "GH" => "Ghana",
        "MW" => "Malaui",
        "IL" => "Israel",
        "FR" => "Francia",
        "BE" => "Bélgica",
        "CH" => "Suiza",
        "LU" => "Luxemburgo",
        "MC" => "Mónaco",
        "AT" => "Austria",
        "DE" => "Alemania",
        "LI" => "Liechtenstein",
        "IT" => "Italia",
        "PT" => "Portugal",
        "BR" => "Brasil",
        "AO" => "Angola",
        "MZ" => "Mozambique",
        "NL" => "Países Bajos",
        "RU" => "Rusia",
        "PL" => "Polonia",
        "SE" => "Suecia",
        "DK" => "Dinamarca",
        "NO" => "Noruega",
        "FI" => "Finlandia",
        "HU" => "Hungría",
        "CZ" => "Chequia",
        "SK" => "Eslovaquia",
        "RO" => "Rumanía",
        "GR" => "Grecia",
        "TR" => "Turquía",
        "UA" => "Ucrania",
        "BG" => "Bulgaria",
        "HR" => "Croacia",
        "SI" => "Eslovenia",
        "RS" => "Serbia",
        "LT" => "Lituania",
        "LV" => "Letonia",
        "EE" => "Estonia",
        "SA" => "Arabia Saudí",
        "KR" => "Corea del Sur",
        "JP" => "Japón",
        "CN" => "China",
        "VN" => "Vietnam",
        "ID" => "Indonesia",
        "KZ" => "Kazajistán",
        "MN" => "Mongolia",
        "AZ" => "Azerbaiyán",
        "UZ" => "Uzbekistán",
        _ => return None,
    })
}

/// The name of a dictionary's language in Spanish: "es_ES" -> "Español (España)",
/// "en_US" -> "Inglés (EE. UU.)", "ca_ES_valencia" -> "Catalán (valenciano)"; unknown codes
/// come back as they are.
pub fn display_name(lang: &str) -> String {
    let norm = norm_lang(lang);
    let mut parts = norm.split('_');
    let l = parts.next().unwrap_or("").to_ascii_lowercase();
    let (mut script, mut region, mut variant): (Option<String>, Option<String>, Option<String>) = (None, None, None);
    for p in parts {
        let alpha = p.chars().all(|c| c.is_ascii_alphabetic());
        if p.len() == 4 && alpha && script.is_none() {
            script = Some(p.to_string());
        } else if ((p.len() == 2 && alpha) || (p.len() == 3 && p.chars().all(|c| c.is_ascii_digit()))) && region.is_none() {
            region = Some(p.to_uppercase());
        } else {
            variant = Some(p.to_string());
        }
    }
    let Some(base) = language_name(&l) else { return lang.to_string() };
    let mut notes: Vec<String> = Vec::new();
    if let Some(s) = &script {
        notes.push(
            match s.to_ascii_lowercase().as_str() {
                "latn" => "latino",
                "cyrl" => "cirílico",
                "arab" => "árabe",
                "hans" => "simplificado",
                "hant" => "tradicional",
                _ => s.as_str(),
            }
            .to_string(),
        );
    }
    if let Some(v) = &variant {
        notes.push(match v.to_ascii_lowercase().as_str() {
            "valencia" => "valenciano".to_string(),
            "1990" => "ortografía de 1990".to_string(),
            other => other.to_string(),
        });
    }
    if let Some(r) = &region {
        let always = matches!(l.as_str(), "es" | "en" | "de" | "pt");
        if always || *r != default_region(&l) {
            notes.push(region_name(r).map(|s| s.to_string()).unwrap_or_else(|| r.clone()));
        }
    }
    if notes.is_empty() {
        base.to_string()
    } else {
        format!("{base} ({})", notes.join(", "))
    }
}

// ----- personal dictionary -----

fn load_personal_from(dir: &Path) -> Vec<String> {
    let Ok(bytes) = fs::read(dir.join("Personal.dic")) else { return Vec::new() };
    let text = decode_bytes(&bytes, Enc::Utf8);
    let mut seen: HashSet<&str> = HashSet::new();
    let mut out = Vec::new();
    for line in text.lines() {
        let w = line.trim();
        if !w.is_empty() && !w.starts_with('#') && seen.insert(w) {
            out.push(w.to_string());
        }
    }
    out
}

fn save_personal_to(dir: &Path, words: &[String]) -> Result<(), String> {
    let mut seen: HashSet<&str> = HashSet::new();
    let mut text = String::new();
    for w in words {
        let w = w.trim();
        if !w.is_empty() && !w.contains('\n') && seen.insert(w) {
            text.push_str(w);
            text.push('\n');
        }
    }
    write_atomic(&dir.join("Personal.dic"), text.as_bytes())
}

/// The words of the user's personal dictionary (`Personal.dic` in `user_dict_dir()`).
pub fn load_personal() -> Vec<String> {
    load_personal_from(&user_dict_dir())
}

/// Stores the personal dictionary: one word per line.
pub fn save_personal(words: &[String]) -> Result<(), String> {
    save_personal_to(&user_dict_dir(), words)
}


// ---------------------------------------------------------------------------------------------
// Thesaurus (MyThes: an .idx index of "word|offset" lines and a .dat file read on demand)
// ---------------------------------------------------------------------------------------------

/// How a word of a thesaurus entry relates to the word looked up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SynKind {
    Synonym,
    /// "(generic term)": a broader word.
    Generic,
    Related,
    Similar,
    Antonym,
}

impl SynKind {
    /// Text to show next to the word, in Spanish ("" for a plain synonym).
    pub fn label(self) -> &'static str {
        match self {
            SynKind::Synonym => "",
            SynKind::Generic => "término genérico",
            SynKind::Related => "término relacionado",
            SynKind::Similar => "término similar",
            SynKind::Antonym => "antónimo",
        }
    }
}

/// One sense of a word with its synonyms.
#[derive(Clone, Debug, PartialEq)]
pub struct Meaning {
    /// Part of speech as the file gives it ("(Sustantivo)"); English tags are translated
    /// ("(noun)" -> "(sustantivo)") and the "-" some files use becomes empty.
    pub pos: String,
    /// The words, without annotations such as "(generic term)".
    pub synonyms: Vec<String>,
    /// How each word relates to the entry; same length as `synonyms`.
    pub kinds: Vec<SynKind>,
}

enum DatSource {
    File(PathBuf),
    Memory(Vec<u8>),
}

/// A MyThes thesaurus. The index is loaded; the data file is read only where a word needs it.
pub struct Thesaurus {
    index: StrTable,
    dat: DatSource,
    dat_enc: Enc,
}

fn translate_pos(pos: &str) -> String {
    let p = pos.trim();
    if p == "-" || p.is_empty() {
        return String::new();
    }
    match p.to_lowercase().as_str() {
        "(noun)" => "(sustantivo)".to_string(),
        "(verb)" => "(verbo)".to_string(),
        "(adj)" => "(adjetivo)".to_string(),
        "(adv)" => "(adverbio)".to_string(),
        _ => p.to_string(),
    }
}

/// "city (generic term)" -> ("city", Generic).
fn split_annotation(s: &str) -> (String, SynKind) {
    let t = s.trim();
    if t.ends_with(')') {
        if let Some(open) = t.rfind(" (") {
            let inner = t[open + 2..t.len() - 1].trim().to_lowercase();
            let kind = match inner.as_str() {
                "generic term" | "término genérico" | "terme générique" | "oberbegriff" => Some(SynKind::Generic),
                "related term" | "término relacionado" | "terme associé" | "verwandter begriff" => Some(SynKind::Related),
                "similar term" | "término similar" | "terme similaire" | "ähnlicher begriff" => Some(SynKind::Similar),
                "antonym" | "antónimo" | "antonyme" | "gegenteil" => Some(SynKind::Antonym),
                _ => None,
            };
            if let Some(k) = kind {
                return (t[..open].trim_end().to_string(), k);
            }
        }
    }
    (t.to_string(), SynKind::Synonym)
}

fn first_line(bytes: &[u8]) -> &[u8] {
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    let end = bytes.iter().position(|&b| b == b'\n').unwrap_or(bytes.len());
    let l = &bytes[..end];
    l.strip_suffix(b"\r").unwrap_or(l)
}

impl Thesaurus {
    /// Loads a thesaurus from its index (.idx) and data (.dat) files.
    pub fn load(idx: &Path, dat: &Path) -> Result<Thesaurus, String> {
        let ib = fs::read(idx).map_err(|e| format!("No se pudo leer el índice del tesauro «{}»: {e}", idx.display()))?;
        let meta = fs::metadata(dat).map_err(|e| format!("No se pudo leer el tesauro «{}»: {e}", dat.display()))?;
        if meta.len() >= u32::MAX as u64 {
            return Err("El tesauro es demasiado grande.".to_string());
        }
        // Only the first line of the data file is needed now (its encoding).
        let mut head = Vec::new();
        {
            let f = fs::File::open(dat).map_err(|e| format!("No se pudo abrir el tesauro «{}»: {e}", dat.display()))?;
            BufReader::new(f).read_until(b'\n', &mut head).map_err(|e| format!("No se pudo leer el tesauro «{}»: {e}", dat.display()))?;
        }
        Thesaurus::build(&ib, &head, DatSource::File(dat.to_path_buf()))
    }

    /// A thesaurus held in memory (the contents of both files).
    pub fn from_bytes(idx: &[u8], dat: Vec<u8>) -> Result<Thesaurus, String> {
        let head = first_line(&dat).to_vec();
        Thesaurus::build(idx, &head, DatSource::Memory(dat))
    }

    fn build(idx: &[u8], dat_head: &[u8], dat: DatSource) -> Result<Thesaurus, String> {
        let name = String::from_utf8_lossy(first_line(idx)).trim().to_string();
        let idx_enc = enc_by_name(&name).unwrap_or(Enc::Utf8);
        let dname = String::from_utf8_lossy(first_line(dat_head)).trim().to_string();
        let dat_enc = enc_by_name(&dname).unwrap_or(idx_enc);
        let text = decode_bytes(idx, idx_enc);
        let mut lines = text.lines();
        lines.next();
        let mut index = StrTable::with_capacity(text.len() / 14 + 16);
        let mut n = 0usize;
        for line in lines {
            let Some((word, off)) = line.rsplit_once('|') else { continue };
            let Ok(off) = off.trim().parse::<u32>() else { continue };
            let w = word.trim();
            if !w.is_empty() {
                index.insert(w, off);
                n += 1;
            }
        }
        if n == 0 {
            return Err("El índice del tesauro está vacío.".to_string());
        }
        Ok(Thesaurus { index, dat, dat_enc })
    }

    /// Number of entries of the index.
    pub fn len(&self) -> usize {
        self.index.len()
    }

    /// Reads the lines of the entry at an offset of the data file.
    fn read_entry(&self, off: u32) -> Option<Vec<String>> {
        let mut raw_lines: Vec<Vec<u8>> = Vec::new();
        let mut read = |r: &mut dyn BufRead| -> Option<usize> {
            let mut head = Vec::new();
            r.read_until(b'\n', &mut head).ok()?;
            let count = {
                let t = String::from_utf8_lossy(&head).trim().to_string();
                t.rsplit_once('|')?.1.trim().parse::<usize>().ok()?
            };
            for _ in 0..count.min(300) {
                let mut l = Vec::new();
                if r.read_until(b'\n', &mut l).ok()? == 0 {
                    break;
                }
                raw_lines.push(l);
            }
            Some(count)
        };
        match &self.dat {
            DatSource::File(p) => {
                let mut f = fs::File::open(p).ok()?;
                f.seek(SeekFrom::Start(off as u64)).ok()?;
                let mut r = BufReader::new(f);
                read(&mut r)?;
            }
            DatSource::Memory(b) => {
                let start = (off as usize).min(b.len());
                let mut r: &[u8] = &b[start..];
                read(&mut r)?;
            }
        }
        Some(
            raw_lines
                .into_iter()
                .map(|mut l| {
                    while l.last().map_or(false, |&c| c == b'\n' || c == b'\r') {
                        l.pop();
                    }
                    decode_bytes(&l, self.dat_enc)
                })
                .collect(),
        )
    }

    /// The meanings of a word with their synonyms (empty when the word is not there). The
    /// word is tried as written, in lowercase and with a lowercase first letter.
    pub fn lookup(&self, word: &str) -> Vec<Meaning> {
        let w = word.trim();
        if w.is_empty() {
            return Vec::new();
        }
        let lower = w.to_lowercase();
        let mut first_lower = String::new();
        let mut it = w.chars();
        if let Some(c) = it.next() {
            first_lower.extend(c.to_lowercase());
            first_lower.push_str(it.as_str());
        }
        for key in [w, lower.as_str(), first_lower.as_str()] {
            let offs: Vec<u32> = self.index.find(key).collect();
            if offs.is_empty() {
                continue;
            }
            let mut out: Vec<Meaning> = Vec::new();
            for off in offs {
                let Some(lines) = self.read_entry(off) else { continue };
                for line in lines {
                    let mut fields = line.split('|');
                    let pos = translate_pos(fields.next().unwrap_or(""));
                    let mut synonyms: Vec<String> = Vec::new();
                    let mut kinds: Vec<SynKind> = Vec::new();
                    for f in fields {
                        let (text, kind) = split_annotation(f);
                        if text.is_empty() || synonyms.contains(&text) {
                            continue;
                        }
                        synonyms.push(text);
                        kinds.push(kind);
                    }
                    if !synonyms.is_empty() {
                        out.push(Meaning { pos, synonyms, kinds });
                    }
                }
            }
            if !out.is_empty() {
                return out;
            }
        }
        Vec::new()
    }
}


// ---------------------------------------------------------------------------------------------
// Autocorrect while typing, and AutoText
// ---------------------------------------------------------------------------------------------

/// A change to the text before the caret: replace `start..end` (byte offsets of the text given
/// to `AutoCorrect::apply`) by `replacement`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edit {
    pub start: usize,
    pub end: usize,
    pub replacement: String,
}

/// Autocorrect options and the replacement list.
///
/// The editor calls `apply` after each typed character with the paragraph text up to the caret.
/// That text already ends with the typed character (for a line break, which is not part of the
/// paragraph, it is the text before the break). When `apply` gives an edit, replace that range
/// and put the caret after the replacement (plus what followed the range, if anything).
#[derive(Clone, Debug, PartialEq)]
pub struct AutoCorrect {
    /// Pairs "typed" -> "replacement"; case is ignored when matching and follows the typed word.
    pub replacements: Vec<(String, String)>,
    /// Capital letter at the start of each sentence.
    pub capitalize_sentences: bool,
    /// "HOla" becomes "Hola".
    pub two_initial_caps: bool,
    /// Straight quotes become curly ones: “ ” ‘ ’.
    pub smart_quotes: bool,
    /// "--" and " - " between words become dashes: — and –.
    pub dashes: bool,
    /// "..." becomes "…" (as soon as the third dot is typed).
    pub ellipsis: bool,
    pub enabled: bool,
}

impl Default for AutoCorrect {
    fn default() -> AutoCorrect {
        let pairs: &[(&str, &str)] = &[
            ("(c)", "©"),
            ("(r)", "®"),
            ("(tm)", "™"),
            ("-->", "→"),
            ("<--", "←"),
            ("==>", "⇒"),
            ("<==", "⇐"),
            ("+/-", "±"),
            ("1/2", "½"),
            ("1/4", "¼"),
            ("3/4", "¾"),
            ("1/3", "⅓"),
            ("2/3", "⅔"),
            ("qeu", "que"),
            ("porqe", "porque"),
            ("tambien", "también"),
            ("despues", "después"),
            ("aqui", "aquí"),
            ("alli", "allí"),
            ("ahi", "ahí"),
            ("asi", "así"),
            ("informacion", "información"),
            ("ilustracion", "ilustración"),
            ("composicion", "composición"),
            ("maquetacion", "maquetación"),
            ("tipografia", "tipografía"),
            ("diseno", "diseño"),
            ("disenador", "diseñador"),
            ("espanol", "español"),
            ("senor", "señor"),
            ("pequeno", "pequeño"),
            ("manana", "mañana"),
            ("exelente", "excelente"),
            ("ortografia", "ortografía"),
            ("teh", "the"),
            ("recieve", "receive"),
            ("seperate", "separate"),
            ("occured", "occurred"),
        ];
        AutoCorrect {
            replacements: pairs.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect(),
            capitalize_sentences: true,
            two_initial_caps: true,
            smart_quotes: true,
            dashes: true,
            ellipsis: true,
            enabled: true,
        }
    }
}

/// Words whose final dot does not end a sentence (lowercase, without the dot).
fn is_abbreviation(w: &str) -> bool {
    let l = w.to_lowercase();
    let n = l.chars().count();
    if n == 1 || l.chars().all(|c| c.is_numeric()) {
        return true;
    }
    matches!(
        l.as_str(),
        "sr" | "sra" | "srta" | "dr" | "dra" | "ud" | "uds" | "vd" | "vds" | "etc" | "pág" | "págs" | "cap" | "núm" | "tel" | "fig" | "figs" | "vol"
            | "vols" | "ej" | "av" | "avda" | "dpto" | "cía" | "ed" | "aprox" | "máx" | "mín" | "atte" | "cf" | "vs" | "mr" | "mrs" | "ms" | "st"
            | "jr" | "inc" | "ltd" | "co" | "no" | "est" | "dept" | "approx" | "pp" | "prof" | "lic" | "ing" | "arq" | "gral" | "excmo" | "ilmo"
            | "sta" | "sto" | "pza" | "admón" | "ee" | "uu"
    )
}

/// Characters that, once typed after a word, make autocorrect look at that word.
fn is_trigger(c: char) -> bool {
    c.is_whitespace() || matches!(c, '.' | ',' | ';' | ':' | '!' | '?' | ')' | ']' | '}' | '\u{201D}' | '\u{2019}' | '»' | '…' | '"' | '—' | '–')
}

/// Does a quote typed after `before` open (true) or close?
fn quote_opens(before: &str) -> bool {
    match before.chars().next_back() {
        None => true,
        Some(c) => c.is_whitespace() || matches!(c, '(' | '[' | '{' | '<' | '—' | '–' | '/' | '\u{201C}' | '\u{2018}' | '«' | '¿' | '¡' | '-'),
    }
}

/// Byte index where `needle` starts when `hay` ends with it (ignoring case), if it does.
fn ends_with_ci(hay: &str, needle: &str) -> Option<usize> {
    if needle.is_empty() || needle.len() > hay.len() * 4 {
        return None;
    }
    let mut h = hay.char_indices().rev();
    let mut start = hay.len();
    for nc in needle.chars().rev() {
        let (i, hc) = h.next()?;
        if !(hc == nc || hc.to_lowercase().eq(nc.to_lowercase())) {
            return None;
        }
        start = i;
    }
    Some(start)
}

fn capitalize_first(s: &str) -> String {
    let mut it = s.chars();
    match it.next() {
        Some(c) => c.to_uppercase().collect::<String>() + it.as_str(),
        None => String::new(),
    }
}

impl AutoCorrect {
    /// Is the character at `pos` the first of a sentence (start of the paragraph, or after
    /// ". ", "? ", "! " with quotes and brackets around)?
    fn sentence_start(&self, body: &str, pos: usize) -> bool {
        let before = &body[..pos];
        let trimmed = before.trim_end_matches(|c: char| matches!(c, '"' | '\u{201C}' | '\u{2018}' | '\'' | '(' | '[' | '«' | '¿' | '¡' | '—' | '–'));
        if trimmed.is_empty() {
            return true;
        }
        if !trimmed.ends_with(char::is_whitespace) {
            return false;
        }
        let t = trimmed.trim_end();
        if t.is_empty() {
            return true;
        }
        let t2 = t.trim_end_matches(|c: char| matches!(c, '"' | '\u{201D}' | '\u{2019}' | '\'' | ')' | ']' | '»'));
        match t2.chars().next_back() {
            Some('?') | Some('!') => true,
            // An ellipsis does not end the sentence: "espera... y luego".
            Some('…') => false,
            Some('.') if t2.ends_with("..") => false,
            Some('.') => {
                // "Sr. Pérez", "J. Pérez", "p. ej. esto": the dot belongs to an abbreviation.
                let stem = t2.trim_end_matches('.');
                let word_start = stem.rfind(|c: char| !(c.is_alphanumeric() || c == '.')).map_or(0, |i| i + stem[i..].chars().next().map_or(1, |c| c.len_utf8()));
                let word = &stem[word_start..];
                !(word.is_empty() || is_abbreviation(word) || word.contains('.'))
            }
            _ => false,
        }
    }

    /// The correction of the word that ends the text (the typed boundary character comes
    /// next): (start of the range replaced, new text).
    fn fix_word(&self, body: &str, typed: char) -> Option<(usize, String)> {
        // The last chunk without spaces, the longest thing a replacement can match.
        let chunk_start = {
            let mut start = body.len();
            let mut n = 0;
            for (i, c) in body.char_indices().rev() {
                if c.is_whitespace() || n >= 40 {
                    break;
                }
                start = i;
                n += 1;
            }
            start
        };
        let chunk = &body[chunk_start..];
        if chunk.is_empty() {
            return None;
        }
        // 1. The list of replacements: the longest entry that fits at the end.
        let mut best: Option<(usize, &str)> = None;
        for (from, to) in &self.replacements {
            if from.is_empty() || to.is_empty() {
                continue;
            }
            if let Some(i) = ends_with_ci(chunk, from) {
                let start = chunk_start + i;
                let first = from.chars().next().unwrap_or(' ');
                let left_ok = !first.is_alphanumeric() || body[..start].chars().next_back().map_or(true, |c| !c.is_alphanumeric());
                if left_ok && best.map_or(true, |(s, _)| start < s) {
                    best = Some((start, to.as_str()));
                }
            }
        }
        if let Some((start, to)) = best {
            let typed_text = &body[start..];
            let letters: Vec<char> = typed_text.chars().filter(|c| c.is_alphabetic()).collect();
            let mut new = if letters.len() >= 2 && letters.iter().all(|c| c.is_uppercase()) {
                to.to_uppercase()
            } else if letters.first().map_or(false, |c| c.is_uppercase()) {
                capitalize_first(to)
            } else {
                to.to_string()
            };
            if self.capitalize_sentences && self.sentence_start(body, start) && new.chars().next().map_or(false, |c| c.is_lowercase()) {
                new = capitalize_first(&new);
            }
            if new != typed_text {
                return Some((start, new));
            }
            return None;
        }
        // 2. Letters only: two initial capitals, capital at the start of a sentence.
        let word_start = {
            let mut start = body.len();
            for (i, c) in body.char_indices().rev() {
                if !(c.is_alphabetic() || is_combining(c)) {
                    break;
                }
                start = i;
            }
            start
        };
        let word = &body[word_start..];
        if word.is_empty() {
            return None;
        }
        // Not a word of its own: part of a number, an address or a hyphenated word.
        let prev = body[..word_start].chars().next_back();
        if prev.map_or(false, |c| c.is_alphanumeric() || matches!(c, '@' | '/' | '#' | '\\' | '_' | '\'' | '\u{2019}' | '-' | '.' | '\u{00B7}')) {
            return None;
        }
        let cs: Vec<char> = word.chars().collect();
        let mut new = word.to_string();
        if self.two_initial_caps && cs.len() >= 3 && cs[0].is_uppercase() && cs[1].is_uppercase() && cs[2..].iter().all(|c| c.is_lowercase()) && !(cs.len() == 3 && cs[2] == 's') {
            let rest: String = cs[1..].iter().flat_map(|c| c.to_lowercase()).collect();
            new = format!("{}{}", cs[0], rest);
        }
        if self.capitalize_sentences && cs[0].is_lowercase() && cs[1..].iter().all(|c| !c.is_uppercase()) && self.sentence_start(body, word_start) {
            let url_like = typed == '.' && (chunk.contains('/') || chunk.contains('@') || chunk.contains(':') || word.eq_ignore_ascii_case("www"));
            if !url_like {
                new = capitalize_first(&new);
            }
        }
        if new != word {
            Some((word_start, new))
        } else {
            None
        }
    }

    /// Dashes between words: "a -- b" and "a - b" give "a – b", "a--b" gives "a—b".
    /// Looks at the word that ends the text; returns the range of the dashes and what replaces them.
    fn fix_dashes(&self, body: &str) -> Option<(usize, usize, &'static str)> {
        let word_start = body.rfind(|c: char| !(c.is_alphanumeric() || is_combining(c))).map_or(0, |i| i + body[i..].chars().next().map_or(1, |c| c.len_utf8()));
        if word_start == body.len() {
            return None;
        }
        let before = &body[..word_start];
        for dash in [" -- ", " - "] {
            if before.ends_with(dash) {
                let ds = before.len() - dash.len();
                if body[..ds].chars().next_back().map_or(false, |c| !c.is_whitespace()) {
                    return Some((ds + 1, before.len() - 1, "–"));
                }
                return None;
            }
        }
        if before.ends_with("--") && !before.ends_with("---") {
            let ds = before.len() - 2;
            if body[..ds].chars().next_back().map_or(false, |c| c.is_alphanumeric() || matches!(c, '.' | ',' | ';' | ':' | '!' | '?' | ')' | '\u{201D}' | '»')) {
                return Some((ds, before.len(), "—"));
            }
        }
        None
    }

    /// What to change after a character was typed, if anything. `para_before_caret` is the text of
    /// the paragraph up to the caret, already ending with `typed` (for Enter, which is not part
    /// of the paragraph, it is the text before the break).
    pub fn apply(&self, para_before_caret: &str, typed: char) -> Option<Edit> {
        if !self.enabled {
            return None;
        }
        let text = para_before_caret;
        let newline = typed == '\n' || typed == '\r';
        let body: &str = if newline { text.strip_suffix(typed).unwrap_or(text) } else { text.strip_suffix(typed)? };
        let end_all = text.len();
        // Typed pieces such as "(c)" and "-->" are replaced the moment they are complete.
        if !typed.is_alphanumeric() && !newline {
            let mut best: Option<(usize, &str)> = None;
            for (from, to) in &self.replacements {
                if from.is_empty() || to.is_empty() || !from.ends_with(typed) {
                    continue;
                }
                if let Some(i) = ends_with_ci(text, from) {
                    let first = from.chars().next().unwrap_or(' ');
                    let left_ok = !first.is_alphanumeric() || text[..i].chars().next_back().map_or(true, |c| !c.is_alphanumeric());
                    if left_ok && best.map_or(true, |(s, _)| i < s) {
                        best = Some((i, to.as_str()));
                    }
                }
            }
            if let Some((i, to)) = best {
                return Some(Edit { start: i, end: end_all, replacement: to.to_string() });
            }
            if self.ellipsis && typed == '.' && body.ends_with("..") && !body.ends_with("...") {
                return Some(Edit { start: body.len() - 2, end: end_all, replacement: "\u{2026}".to_string() });
            }
        }
        // Curly quotes replace the typed quote.
        let quote = if self.smart_quotes && (typed == '"' || typed == '\'') {
            Some(match (typed, quote_opens(body)) {
                ('"', true) => '\u{201C}',
                ('"', false) => '\u{201D}',
                (_, true) => '\u{2018}',
                (_, false) => '\u{2019}',
            })
        } else {
            None
        };
        // The word before a boundary (replacements, capitals) and the dashes before it.
        let trigger = newline || is_trigger(typed);
        let word_fix = if trigger && typed != '\'' { self.fix_word(body, typed) } else { None };
        let dash_fix = if self.dashes && trigger && !matches!(typed, '\u{2014}' | '\u{2013}') { self.fix_dashes(body) } else { None };
        if quote.is_none() && word_fix.is_none() && dash_fix.is_none() {
            return None;
        }
        // One range from the first change to the end of what was typed.
        let mut start = body.len();
        let mut out = String::new();
        let mut cursor = 0usize;
        if let Some((ds, de, rep)) = dash_fix {
            start = ds;
            out.push_str(rep);
            cursor = de;
        }
        match &word_fix {
            Some((ws, new)) => {
                if dash_fix.is_none() {
                    start = *ws;
                } else {
                    out.push_str(&body[cursor..*ws]);
                }
                out.push_str(new);
            }
            None => {
                if dash_fix.is_some() {
                    out.push_str(&body[cursor..]);
                }
            }
        }
        let end = match quote {
            Some(q) => {
                out.push(q);
                end_all
            }
            None => body.len(),
        };
        Some(Edit { start, end, replacement: out })
    }
}

// ----- files -----

fn parse_bool(v: &str) -> bool {
    matches!(v.trim(), "1" | "true" | "sí" | "si" | "yes")
}

fn autocorrect_to_text(a: &AutoCorrect) -> String {
    let mut t = String::from("# PressCraft: autocorrección. Opciones con @, después pares «escrito<tab>reemplazo».\n");
    for (k, v) in [
        ("enabled", a.enabled),
        ("capitalize_sentences", a.capitalize_sentences),
        ("two_initial_caps", a.two_initial_caps),
        ("smart_quotes", a.smart_quotes),
        ("dashes", a.dashes),
        ("ellipsis", a.ellipsis),
    ] {
        t.push_str(&format!("@{k}\t{}\n", if v { 1 } else { 0 }));
    }
    for (f, r) in &a.replacements {
        t.push_str(&format!("{}\t{}\n", esc_field(f), esc_field(r)));
    }
    t
}

fn autocorrect_from_text(text: &str) -> AutoCorrect {
    let mut a = AutoCorrect::default();
    a.replacements.clear();
    for line in text.lines() {
        if line.trim().is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((k, v)) = line.split_once('\t') else { continue };
        if let Some(opt) = k.strip_prefix('@') {
            let b = parse_bool(v);
            match opt {
                "enabled" => a.enabled = b,
                "capitalize_sentences" => a.capitalize_sentences = b,
                "two_initial_caps" => a.two_initial_caps = b,
                "smart_quotes" => a.smart_quotes = b,
                "dashes" => a.dashes = b,
                "ellipsis" => a.ellipsis = b,
                _ => {}
            }
        } else {
            let (f, r) = (unesc_field(k), unesc_field(v));
            if !f.is_empty() && !r.is_empty() {
                a.replacements.push((f, r));
            }
        }
    }
    a
}

fn load_autocorrect_from(dir: &Path) -> AutoCorrect {
    match fs::read(dir.join("AutoCorrect.txt")) {
        Ok(b) => autocorrect_from_text(&decode_bytes(&b, Enc::Utf8)),
        Err(_) => AutoCorrect::default(),
    }
}

fn save_autocorrect_to(dir: &Path, a: &AutoCorrect) -> Result<(), String> {
    write_atomic(&dir.join("AutoCorrect.txt"), autocorrect_to_text(a).as_bytes())
}

/// The user's autocorrect (`AutoCorrect.txt` in `user_dict_dir()`), or the default list.
pub fn load_autocorrect() -> AutoCorrect {
    load_autocorrect_from(&user_dict_dir())
}

pub fn save_autocorrect(a: &AutoCorrect) -> Result<(), String> {
    save_autocorrect_to(&user_dict_dir(), a)
}

/// Named snippets of text with a short key to expand them.
#[derive(Clone, Debug, PartialEq)]
pub struct AutoText {
    /// (name, shortcut, text)
    pub entries: Vec<(String, String, String)>,
}

impl Default for AutoText {
    fn default() -> AutoText {
        AutoText {
            entries: vec![
                ("Saludo".to_string(), "sld".to_string(), "Buenos días:\n\nEspero que se encuentre bien.".to_string()),
                ("Despedida".to_string(), "dsp".to_string(), "Quedo a su disposición para cualquier consulta.\n\nUn cordial saludo,".to_string()),
                ("Firma".to_string(), "frm".to_string(), "Nombre y apellidos\nCargo\nTeléfono · correo electrónico".to_string()),
            ],
        }
    }
}

impl AutoText {
    /// The text for a shortcut (the key is compared ignoring case).
    pub fn find_shortcut(&self, shortcut: &str) -> Option<&str> {
        let s = shortcut.trim();
        if s.is_empty() {
            return None;
        }
        self.entries.iter().find(|e| e.1.eq_ignore_ascii_case(s) || e.1.to_lowercase() == s.to_lowercase()).map(|e| e.2.as_str())
    }

    fn to_text(&self) -> String {
        let mut t = String::from("# PressCraft: AutoTexto. Una entrada por línea: nombre<tab>atajo<tab>texto.\n");
        for (n, s, x) in &self.entries {
            t.push_str(&format!("{}\t{}\t{}\n", esc_field(n), esc_field(s), esc_field(x)));
        }
        t
    }

    fn from_text(text: &str) -> AutoText {
        let mut entries = Vec::new();
        for line in text.lines() {
            if line.trim().is_empty() || line.starts_with('#') {
                continue;
            }
            let mut f = line.splitn(3, '\t');
            let (Some(n), Some(s), Some(x)) = (f.next(), f.next(), f.next()) else { continue };
            let name = unesc_field(n);
            if !name.is_empty() {
                entries.push((name, unesc_field(s), unesc_field(x)));
            }
        }
        AutoText { entries }
    }

    fn load_from(dir: &Path) -> AutoText {
        match fs::read(dir.join("AutoText.txt")) {
            Ok(b) => AutoText::from_text(&decode_bytes(&b, Enc::Utf8)),
            Err(_) => AutoText::default(),
        }
    }

    fn save_to(&self, dir: &Path) -> Result<(), String> {
        write_atomic(&dir.join("AutoText.txt"), self.to_text().as_bytes())
    }

    /// The user's AutoText (`AutoText.txt` in `user_dict_dir()`), or the default examples.
    pub fn load() -> AutoText {
        AutoText::load_from(&user_dict_dir())
    }

    pub fn save(&self) -> Result<(), String> {
        self.save_to(&user_dict_dir())
    }
}


// ---------------------------------------------------------------------------------------------
// Counts and a guess of the language
// ---------------------------------------------------------------------------------------------

/// What the counting dialog shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    pub words: usize,
    /// Characters with spaces (line breaks are not counted).
    pub chars: usize,
    pub chars_no_spaces: usize,
    /// Paragraphs that have some text.
    pub paragraphs: usize,
    pub sentences: usize,
}

/// Counts words (runs of letters and digits, with apostrophes and hyphens inside, and the dot
/// or comma inside a number), characters, paragraphs and sentences.
pub fn count(text: &str) -> Counts {
    let mut c = Counts::default();
    let cs: Vec<char> = text.chars().collect();
    let n = cs.len();
    let wc = |ch: char| ch.is_alphanumeric() || is_combining(ch);
    let mut i = 0;
    while i < n {
        if !cs[i].is_alphanumeric() {
            i += 1;
            continue;
        }
        c.words += 1;
        let mut e = i + 1;
        loop {
            if e < n && wc(cs[e]) {
                e += 1;
                continue;
            }
            if e + 1 < n && wc(cs[e + 1]) && wc(cs[e - 1]) {
                let j = cs[e];
                let both_digits = cs[e - 1].is_numeric() && cs[e + 1].is_numeric();
                if is_joiner(j) || ((j == '.' || j == ',') && both_digits) {
                    e += 1;
                    continue;
                }
            }
            break;
        }
        i = e;
    }
    for ch in text.chars() {
        if matches!(ch, '\n' | '\r' | '\u{2028}' | '\u{2029}') {
            continue;
        }
        c.chars += 1;
        if !ch.is_whitespace() && ch != '\u{200B}' {
            c.chars_no_spaces += 1;
        }
    }
    for para in text.split(|ch| matches!(ch, '\n' | '\r' | '\u{2029}')) {
        if para.chars().any(|ch| !ch.is_whitespace()) {
            c.paragraphs += 1;
            c.sentences += count_sentences(para);
        }
    }
    c
}

fn count_sentences(para: &str) -> usize {
    let cs: Vec<char> = para.chars().collect();
    let n = cs.len();
    let mut sentences = 0;
    let mut has_word = false;
    let mut last_word = String::new();
    let mut i = 0;
    while i < n {
        let ch = cs[i];
        if ch.is_alphanumeric() {
            if i == 0 || !cs[i - 1].is_alphanumeric() {
                last_word.clear();
            }
            has_word = true;
            last_word.push(ch);
            i += 1;
            continue;
        }
        if matches!(ch, '.' | '!' | '?' | '\u{2026}') {
            let mut j = i;
            while j < n && matches!(cs[j], '.' | '!' | '?' | '\u{2026}') {
                j += 1;
            }
            let mut k = j;
            while k < n && matches!(cs[k], '"' | '\u{201D}' | '\u{2019}' | '\'' | ')' | ']' | '»') {
                k += 1;
            }
            let at_end = k >= n;
            let boundary = at_end || cs[k].is_whitespace();
            let single_dot = j - i == 1 && ch == '.';
            if boundary && has_word && !(single_dot && !at_end && is_abbreviation(&last_word)) {
                sentences += 1;
                has_word = false;
                last_word.clear();
            }
            i = k.max(i + 1);
            continue;
        }
        i += 1;
    }
    if has_word {
        sentences += 1;
    }
    sentences
}

// ----- language guess -----

const STOP_ES: &str = "el la los las de del que y en un una unos unas es son por con para no se su sus al lo como más pero ya este esta esto estos estas muy sin sobre también entre cuando hasta desde donde porque ser fue hay está están tiene tienen hacer todo todos nos les me mi tu te usted ellos ella ellas si sí nada otro otra otros otras así aquí allí ahora bien solo cada mismo mucho muchos poco era eran han ha he puede pueden tan qué cómo cuál quién esa ese eso";
const STOP_EN: &str = "the of and to in is that it for was on with as be by at this are from or an have not but they his her you which had were has will would there their what so up out if about who get all can said we been one more when your than them these some into only other just like him time two its also very after over any how our my no do did such because may should could she he i me is am";
const STOP_FR: &str = "le la les de des du un une et est en que qui dans pour pas sur au aux avec ce cette ces son sa ses ne se il elle ils elles nous vous je tu plus par mais ou où donc car si comme tout très être avoir fait été sont ont était cela leur leurs aussi y a bien même sans sous entre vers chez dont quand alors encore déjà c' d' l' j' n' qu' s'";
const STOP_DE: &str = "der die das den dem des und ist ein eine einen einem einer zu von mit auf für nicht sich auch es an als bei nach aus wie wird sind oder werden dass aber noch nur wenn hat haben ich du er sie wir ihr sein seine ihre im am um über unter durch bis kann können soll muss ganz sehr schon mehr vor zum zur wurde war waren";
const STOP_IT: &str = "il lo la i gli le di che e è un una in per con non si da del della dei delle al alla ai alle come più ma anche questo questa sono ha ho suo sua suoi loro nel nella nei nelle sul sulla tra fra essere stato era molto tutto tutti già ancora quando dove perché però se mi ti ci vi l' dell' nell' un'";
const STOP_PT: &str = "o a os as de do da dos das em no na nos nas um uma uns umas é são por para com não se que e ao aos à às como mais mas seu sua seus suas ou ser foi está estão tem têm há muito também já só pelo pela pelos pelas até isso esse essa este esta entre quando sem sobre você nós eles elas";
const STOP_CA: &str = "el la els les de del dels que i en un una uns unes és són per amb no es al als com més però seu seva seus seves ja o aquest aquesta això molt també entre quan sense sobre fins des on perquè ser va ha han hi li ens us nosaltres vosaltres ells elles aquí allí ara bé només cada mateix l' d' s' n'";

/// Guesses the language of a text from common words. `available` are the language codes the
/// app can use ("es_ES", "en-US", ...); the answer is one of them, or None when the text is too
/// short, the guess is not clear or there is no dictionary for the language.
pub fn guess_language(text: &str, available: &[String]) -> Option<String> {
    let lists: [(&str, &str); 7] = [("es", STOP_ES), ("en", STOP_EN), ("fr", STOP_FR), ("de", STOP_DE), ("it", STOP_IT), ("pt", STOP_PT), ("ca", STOP_CA)];
    let lower = text.to_lowercase();
    let mut words: Vec<String> = Vec::new();
    for w in lower.split(|c: char| !(c.is_alphabetic() || is_apostrophe(c) || c == '\u{00B7}')).filter(|w| !w.is_empty()).take(600) {
        // "l'amour" counts as the word "l'" and the word "amour".
        match w.find(is_apostrophe) {
            Some(i) if i + w[i..].chars().next().map_or(1, |c| c.len_utf8()) < w.len() => {
                let l = i + w[i..].chars().next().map_or(1, |c| c.len_utf8());
                words.push(format!("{}'", &w[..i]));
                words.push(w[l..].to_string());
            }
            _ => words.push(w.replace(is_apostrophe, "'")),
        }
    }
    let n = words.len();
    if n < 3 {
        return None;
    }
    let mut scores: Vec<(&str, f32)> = Vec::new();
    for (code, list) in lists {
        let set: HashSet<&str> = list.split_whitespace().collect();
        let hits = words.iter().filter(|w| set.contains(w.as_str())).count();
        scores.push((code, hits as f32));
    }
    // Letters that belong to some languages only.
    let has = |chars: &str| lower.chars().filter(|c| chars.contains(*c)).count().min(3) as f32;
    for (code, s) in scores.iter_mut() {
        match *code {
            "es" => *s += has("ñ¿¡"),
            "pt" => *s += has("ãõ"),
            "fr" => *s += has("œ"),
            "de" => *s += has("ß"),
            "ca" => *s += has("·"),
            _ => {}
        }
    }
    scores.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    let (best, top) = scores[0];
    let second = scores[1].1;
    if top < 2.0 || top / (n as f32) < 0.12 || top < second * 1.2 + 0.5 {
        return None;
    }
    let cands: Vec<&String> = available.iter().filter(|a| norm_lang(a).split('_').next().map_or(false, |p| p.eq_ignore_ascii_case(best))).collect();
    let home = format!("{best}_{}", default_region(best));
    cands.iter().find(|a| norm_lang(a).eq_ignore_ascii_case(&home)).or_else(|| cands.first()).map(|a| (*a).clone())
}

// ---------------------------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::OnceLock;

    const ES_AFF: &[u8] = include_bytes!("testdata/spell/es.aff");
    const ES_DIC: &[u8] = include_bytes!("testdata/spell/es.dic");
    const L1_AFF: &[u8] = include_bytes!("testdata/spell/latin1.aff");
    const L1_DIC: &[u8] = include_bytes!("testdata/spell/latin1.dic");
    const CPD_AFF: &[u8] = include_bytes!("testdata/spell/cpd.aff");
    const CPD_DIC: &[u8] = include_bytes!("testdata/spell/cpd.dic");
    const NUM_AFF: &[u8] = include_bytes!("testdata/spell/num.aff");
    const NUM_DIC: &[u8] = include_bytes!("testdata/spell/num.dic");
    const TH_IDX: &[u8] = include_bytes!("testdata/spell/th.idx");
    const TH_DAT: &[u8] = include_bytes!("testdata/spell/th.dat");

    fn es() -> Speller {
        Speller::from_bytes(ES_AFF, ES_DIC).expect("es")
    }

    /// The fixtures written to a folder (for the tests that go through files).
    fn fixture_dir() -> &'static Path {
        static DIR: OnceLock<PathBuf> = OnceLock::new();
        DIR.get_or_init(|| {
            let d = std::env::temp_dir().join("presscraft-spell-fixtures");
            fs::create_dir_all(&d).expect("temp folder");
            for (name, data) in [("es.aff", ES_AFF), ("es.dic", ES_DIC), ("th.idx", TH_IDX), ("th.dat", TH_DAT)] {
                fs::write(d.join(name), data).expect("fixture");
            }
            d
        })
    }

    fn tmp_dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("presscraft-spell-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).expect("temp folder");
        d
    }

    fn all_ok(sp: &Speller, words: &[&str]) {
        for w in words {
            assert!(sp.check(w), "should be accepted: {w}");
        }
    }

    fn none_ok(sp: &Speller, words: &[&str]) {
        for w in words {
            assert!(!sp.check(w), "should be rejected: {w}");
        }
    }

    // ----- checking -----

    #[test]
    fn affixes_with_conditions_and_cross_product() {
        let sp = es();
        all_ok(&sp, &["casa", "casas", "flor", "flores", "luces", "recasa", "recasas", "mesas", "remesa", "remesas", "mesito", "deshacer", "rehacer", "rápidamente", "fácilmente", "árboles"]);
        // The condition keeps "-s" for vowels and "-es" for consonants; the diminutive has no cross product.
        none_ok(&sp, &["flors", "casaes", "luzes", "remesito", "desrehacer", "rapidamente", "cassa", "casass"]);
    }

    #[test]
    fn two_level_suffixes() {
        let sp = es();
        all_ok(&sp, &["cantar", "cantando", "cantandolo", "cantandose"]);
        none_ok(&sp, &["cantarlo", "cantandos", "cantandolos"]);
    }

    #[test]
    fn special_flags() {
        let sp = es();
        // NEEDAFFIX: "tabl" is only a root.
        all_ok(&sp, &["tabla", "tablas"]);
        none_ok(&sp, &["tabl"]);
        // FORBIDDENWORD, KEEPCASE, NOSUGGEST.
        none_ok(&sp, &["haiga", "Haiga", "HAIGA"]);
        all_ok(&sp, &["hay", "ohm", "xyzzy"]);
        none_ok(&sp, &["Ohm", "OHM"]);
    }

    #[test]
    fn capitalisation_follows_hunspell() {
        let sp = es();
        all_ok(&sp, &["Madrid", "MADRID", "casa", "Casa", "CASA", "iPhone", "IPHONE", "NASA", "ADN", "Pérez", "PÉREZ", "Pérezes", "ñu", "Ñu", "ÑU"]);
        none_ok(&sp, &["madrid", "mADRID", "iphone", "Iphone", "nasa", "Nasa", "adn", "pérez"]);
    }

    #[test]
    fn conversion_hyphens_numbers_and_dots() {
        let sp = es();
        // ICONV: the typographic apostrophe.
        all_ok(&sp, &["don't", "don\u{2019}t", "o\u{2019}clock"]);
        // BREAK: hyphenated words are checked by parts.
        all_ok(&sp, &["teórico-práctico", "Teórico-Práctico", "-casa", "casa-"]);
        none_ok(&sp, &["teórico-cassa", "cassa-casa"]);
        // Numbers, punctuation and abbreviation dots around a word.
        all_ok(&sp, &["123", "3,14", "1.000", "-5", "(casa)", "«casa»", "\"casa\"", "casa.", "casa,", "¿casa?"]);
        none_ok(&sp, &["12a", "cassa.", "(cassa)"]);
        assert!(sp.check(""));
        assert!(sp.check("  "));
        assert!(sp.check("..."));
    }

    #[test]
    fn latin1_numeric_flags_and_aliases() {
        let sp = Speller::from_bytes(L1_AFF, L1_DIC).expect("latin1");
        // "niño/1" uses the alias with flags 1,2; "año/2" the alias with flag 1.
        all_ok(&sp, &["niño", "niños", "niñito", "año", "años", "canción", "canciones", "árbol", "árboles", "señor", "señores", "ola", "Año"]);
        none_ok(&sp, &["ano", "niñs", "añito", "cancións", "árbolito"]);
        assert!(sp.suggest("nino", 5).contains(&"niño".to_string()));
    }

    #[test]
    fn compounds() {
        let sp = Speller::from_bytes(CPD_AFF, CPD_DIC).expect("cpd");
        // begin + end, begin + middle + end, the linking s allowed inside a compound.
        all_ok(&sp, &["Haus", "Hausen", "Haustür", "Haustürschlüssel", "Arbeits", "Arbeitsplatz", "Hauslinge", "Hausgarten", "Gartenplatz", "Gartengarten", "Platzplatz", "Haus-Tür"]);
        // Parts need their flags and COMPOUNDMIN, "linge" only exists inside compounds, a root
        // that needs an affix is no word, forbidden words stay forbidden, equal parts are refused.
        none_ok(&sp, &["linge", "Hausa", "Arbeitplatz", "haustür", "gartengarten", "Haustüre", "Ding", "Haus-Cassa"]);
        all_ok(&sp, &["Dingen"]);
    }

    #[test]
    fn compound_rules_for_ordinals() {
        let sp = Speller::from_bytes(NUM_AFF, NUM_DIC).expect("num");
        all_ok(&sp, &["1st", "2nd", "3rd", "4th", "11th", "21st", "22nd", "23rd", "101st", "111th", "112th", "1000th", "12", "1,000", "casa"]);
        none_ok(&sp, &["1th", "2th", "21th", "22st", "1s", "5nd", "st", "th", "12nd"]);
    }

    #[test]
    fn session_words() {
        let mut sp = es();
        assert!(!sp.check("Presscraft"));
        sp.add_word("Presscraft");
        assert!(sp.check("Presscraft"));
        assert!(sp.check("PRESSCRAFT"));
        assert!(!sp.check("presscraft"));
        assert!(!sp.check("zorbo"));
        sp.ignore("Zorbo");
        assert!(sp.check("zorbo") && sp.check("Zorbo") && sp.check("ZORBO"));
    }

    #[test]
    fn forms_of_a_root() {
        let sp = es();
        let f = sp.forms_of("casa");
        for w in ["casa", "casas", "recasa", "recasas"] {
            assert!(f.contains(&w.to_string()), "{w} in {f:?}");
        }
        assert!(!f.contains(&"mesito".to_string()));
        let f = sp.forms_of("cantar");
        assert!(f.contains(&"cantando".to_string()) && f.contains(&"cantandolo".to_string()), "{f:?}");
        assert!(!sp.forms_of("tabl").contains(&"tabl".to_string()));
    }

    #[test]
    fn bad_input_is_an_error_not_a_panic() {
        assert!(Speller::from_bytes(b"SET KLINGON\n", b"1\na\n").is_err());
        assert!(Speller::from_bytes(b"SET UTF-8\n", b"").is_err());
        assert!(Speller::load(Path::new("/no/such/file.aff"), Path::new("/no/such/file.dic")).is_err());
        let sp = Speller::from_bytes(b"SET UTF-8\nSFX A Y x\nSFX A 0 s [\nPFX\nREP\nMAP\nCOMPOUNDRULE (\n", b"2\ncasa/A\nmesa/\n").expect("tolerant");
        assert!(sp.check("casa") && sp.check("mesa"));
        assert!(Thesaurus::from_bytes(b"UTF-8\n", b"UTF-8\n".to_vec()).is_err());
        // Odd strings must not panic.
        for w in ["\u{0}", "\u{fffd}\u{fffd}", "a\u{301}", "-", "--", "''", "...", "x".repeat(300).as_str(), "ß-ß-ß-ß-ß-ß-ß-ß-ß-ß"] {
            let _ = sp.check(w);
            let _ = sp.suggest(w, 3);
        }
    }

    // ----- suggestions -----

    #[test]
    fn suggestions() {
        let sp = es();
        let first = |w: &str| sp.suggest(w, 6).into_iter().next().unwrap_or_default();
        let has = |w: &str, s: &str| sp.suggest(w, 8).iter().any(|x| x == s);
        // A repeated letter is the likeliest slip.
        assert_eq!(first("cassa"), "casa");
        // REP: "ki" is "qui".
        assert!(has("kiero", "quiero"));
        // MAP and TRY: the missing accent.
        assert!(has("rapido", "rápido"));
        assert!(has("rapidamente", "rápidamente"));
        assert!(has("facilmente", "fácilmente"));
        // Missing, extra and swapped letters, a neighbouring key.
        assert!(has("libr", "libro"));
        assert!(has("libor", "libro"));
        assert!(has("cqsa", "casa"));
        assert!(has("caasa", "casa"));
        // Capitalisation is kept, and words that need capitals get them.
        assert_eq!(first("Cassa"), "Casa");
        assert_eq!(first("CASSA"), "CASA");
        assert!(has("madrid", "Madrid"));
        assert!(has("cAsa", "casa"));
        // Words run together.
        assert!(has("enla", "en la"));
        // NOSUGGEST words are never offered; forbidden ones neither; correct words need nothing.
        assert!(!sp.suggest("xyzy", 20).contains(&"xyzzy".to_string()));
        assert!(!sp.suggest("haig", 20).contains(&"haiga".to_string()));
        assert!(sp.suggest("casas", 5).is_empty());
        assert!(sp.suggest("", 5).is_empty());
        assert!(sp.suggest("cassa", 0).is_empty());
        assert!(sp.suggest("cassa", 3).len() <= 3);
        // Affixed words are offered too: "casas" for "cassas".
        assert!(has("cassas", "casas"));
        // Typographic apostrophe in the typed word.
        assert!(sp.suggest("don’t", 3).is_empty());
    }

    #[test]
    fn suggestions_are_quick() {
        let sp = es();
        let t = Instant::now();
        for w in ["cassa", "rapidamente", "exelentisimo", "ortografiaa", "zzzzzzzz", "abcdefghijklmnopqrstuvwxyz"] {
            let _ = sp.suggest(w, 8);
        }
        assert!(t.elapsed() < Duration::from_millis(1500), "{:?}", t.elapsed());
    }

    // ----- whole texts -----

    fn es_checker() -> Checker {
        let d = fixture_dir();
        let info = DictInfo { lang: "es_ES".into(), name: display_name("es_ES"), aff: d.join("es.aff"), dic: d.join("es.dic"), thesaurus: Some((d.join("th.idx"), d.join("th.dat"))) };
        Checker::with_dictionaries(vec![info])
    }

    fn marked<'a>(text: &'a str, ranges: &[(usize, usize)]) -> Vec<&'a str> {
        ranges.iter().map(|&(s, e)| &text[s..e]).collect()
    }

    #[test]
    fn tokenizer_ranges() {
        let mut ch = es_checker();
        let text = "La casa y la cassa; flor https://example.com/casa o hay ana@example.com. Hay 3 mesas, 25 flores y mp3. Teórico-cassa NASA UNESCO don’t, «cassa» (cassa) p.ej. casa.";
        let r = ch.check_text("es", text);
        let words = marked(text, &r);
        assert_eq!(words, vec!["cassa", "cassa", "cassa", "cassa"], "{r:?}");
        // The first one is where it should be, and the hyphenated word marks only its wrong part.
        assert_eq!(r[0].0, text.find("cassa").unwrap());
        let hy = text.find("Teórico-cassa").unwrap();
        assert!(r.iter().any(|&(s, e)| s == hy + "Teórico-".len() && e == hy + "Teórico-cassa".len()));
        // Options.
        ch.ignore_uppercase = false;
        ch.ignore_with_digits = false;
        let r = ch.check_text("es", "mp3 UNESCO NASA a b");
        assert_eq!(marked("mp3 UNESCO NASA a b", &r), vec!["mp3", "UNESCO"]);
        // Several languages: none installed for "xx", the code "es" and "es-MX" find es_ES.
        assert!(ch.check_text("xx", "cassa").is_empty());
        assert_eq!(ch.resolve("es").as_deref(), Some("es_ES"));
        assert_eq!(ch.resolve("es-MX").as_deref(), Some("es_ES"));
        assert!(ch.resolve("fr").is_none());
        assert!(ch.check_word("xx", "cassa"));
        assert!(!ch.check_word("es", "cassa"));
        assert!(ch.suggest("es", "cassa", 3).contains(&"casa".to_string()));
    }

    #[test]
    fn scan_skips_addresses_and_keeps_inner_marks() {
        let spans = |t: &str| -> Vec<String> { scan_words(t).iter().map(|k| t[k.start..k.end].to_string()).collect() };
        assert_eq!(spans("l'amour, e-mail; col·legi"), vec!["l'amour", "e-mail", "col·legi"]);
        assert_eq!(spans("'hola' \"adiós\" ¿qué?"), vec!["hola", "adiós", "qué"]);
        assert_eq!(spans("ver www.ejemplo.es y ejemplo.com o /usr/bin/env o a@b.cd fin"), vec!["ver", "y", "o", "o", "fin"]);
        assert_eq!(spans("p.ej. U.S.A. a.m. etc."), vec!["p.ej.", "U.S.A.", "a.m.", "etc"]);
        assert_eq!(spans("3.14 1,000 mp3 x_y"), vec!["3.14", "1,000", "mp3", "x_y"]);
        assert_eq!(spans("#etiqueta @usuario palabra"), vec!["palabra"]);
        let t = "te\u{301}orico";
        assert_eq!(spans(t), vec![t.to_string()]);
    }

    #[test]
    fn checker_personal_and_ignored_words() {
        let mut ch = es_checker();
        let text = "Presscraft zorbo";
        assert_eq!(marked(text, &ch.check_text("es", text)), vec!["Presscraft", "zorbo"]);
        ch.add_word("Presscraft");
        ch.ignore_word("zorbo");
        assert!(ch.check_text("es", text).is_empty());
        assert_eq!(ch.personal(), &["Presscraft".to_string()]);
        ch.set_personal(vec![]);
        assert_eq!(marked(text, &ch.check_text("es", text)), vec!["Presscraft"]);
    }

    // ----- thesaurus -----

    fn check_thesaurus(th: &Thesaurus) {
        let m = th.lookup("casa");
        assert_eq!(m.len(), 2);
        assert_eq!(m[0].pos, "(sustantivo)");
        assert_eq!(m[0].synonyms, vec!["hogar", "vivienda", "domicilio", "edificio", "techo"]);
        assert_eq!(m[0].kinds[3], SynKind::Generic);
        assert_eq!(m[0].kinds[4], SynKind::Related);
        assert_eq!(m[0].kinds[0], SynKind::Synonym);
        assert_eq!(SynKind::Generic.label(), "término genérico");
        assert_eq!(m[1].synonyms, vec!["familia", "linaje"]);
        // Capitals and the other tags.
        assert_eq!(th.lookup("Casa").len(), 2);
        let b = th.lookup("bonito");
        assert_eq!(b[0].pos, "(adjetivo)");
        assert_eq!(b[1].synonyms, vec!["feo", "vistoso"]);
        assert_eq!(b[1].kinds, vec![SynKind::Antonym, SynKind::Similar]);
        // "-" means no part of speech; Latin-1 letters come out right.
        let m = th.lookup("mañana");
        assert_eq!(m[0].pos, "");
        assert_eq!(m[0].synonyms, vec!["temprano", "amanecer"]);
        assert!(th.lookup("inexistente").is_empty());
        assert!(th.lookup("").is_empty());
        assert_eq!(th.len(), 3);
    }

    #[test]
    fn thesaurus_from_memory_and_from_files() {
        check_thesaurus(&Thesaurus::from_bytes(TH_IDX, TH_DAT.to_vec()).expect("th"));
        let d = fixture_dir();
        check_thesaurus(&Thesaurus::load(&d.join("th.idx"), &d.join("th.dat")).expect("th files"));
        assert!(Thesaurus::load(&d.join("none.idx"), &d.join("none.dat")).is_err());
    }

    // ----- autocorrect -----

    /// Types the text one character at a time, applying each edit the way an editor would.
    fn typed(ac: &AutoCorrect, s: &str) -> String {
        let mut text = String::new();
        for c in s.chars() {
            text.push(c);
            if let Some(e) = ac.apply(&text, c) {
                text.replace_range(e.start..e.end, &e.replacement);
            }
        }
        text
    }

    #[test]
    fn autocorrect_capitals_and_replacements() {
        let ac = AutoCorrect::default();
        assert_eq!(typed(&ac, "hola. como estas? bien "), "Hola. Como estas? Bien ");
        assert_eq!(typed(&ac, "Espera... y luego "), "Espera… y luego ");
        assert_eq!(typed(&ac, "tambien qeu asi "), "También que así ");
        assert_eq!(typed(&ac, "dice tambien "), "Dice también ");
        assert_eq!(typed(&ac, "Dice tambien y asi "), "Dice también y así ");
        assert_eq!(typed(&ac, "Tambien "), "También ");
        assert_eq!(typed(&ac, "TAMBIEN "), "TAMBIÉN ");
        assert_eq!(typed(&ac, "HOla mundo"), "Hola mundo");
        assert_eq!(typed(&ac, "IDs y PCs "), "IDs y PCs ");
        assert_eq!(typed(&ac, "1/2 taza "), "½ taza ");
        assert_eq!(typed(&ac, "Es el 11/2/2026 "), "Es el 11/2/2026 ");
        // Abbreviations do not end the sentence; mixed-case words stay.
        assert_eq!(typed(&ac, "Uno, etc. y tres "), "Uno, etc. y tres ");
        assert_eq!(typed(&ac, "Sr. pérez "), "Sr. pérez ");
        assert_eq!(typed(&ac, "iPhone es bueno "), "iPhone es bueno ");
        assert_eq!(typed(&ac, "www.casa.com "), "www.casa.com ");
        assert_eq!(typed(&ac, "¿como estas? "), "¿Como estas? ");
        assert_eq!(typed(&ac, "Dijo: \"hola. adios\" "), "Dijo: “hola. Adios” ");
    }

    #[test]
    fn autocorrect_symbols_dashes_quotes() {
        let ac = AutoCorrect::default();
        assert_eq!(typed(&ac, "(c) 2026 (R) (TM)"), "© 2026 ® ™");
        assert_eq!(typed(&ac, "a --> b <-- c"), "A → b ← c");
        assert_eq!(typed(&ac, "Casa -- hola "), "Casa – hola ");
        assert_eq!(typed(&ac, "Casa - hola "), "Casa – hola ");
        assert_eq!(typed(&ac, "Casa--hola "), "Casa—hola ");
        assert_eq!(typed(&ac, "- elemento "), "- elemento ");
        assert_eq!(typed(&ac, "Dijo \"hola\" y 'adiós'"), "Dijo “hola” y ‘adiós’");
        assert_eq!(typed(&ac, "don't"), "don’t");
        assert_eq!(typed(&ac, "(\"casa\")"), "(“Casa”)");
        // One edit when the quote closes after a word to correct.
        assert_eq!(typed(&ac, "Dijo \"tambien\""), "Dijo “también”");
    }

    #[test]
    fn autocorrect_options_and_contract() {
        let mut ac = AutoCorrect::default();
        // The edit refers to the text given, which already ends with the typed character.
        let e = ac.apply("a (c)", ')').expect("edit");
        assert_eq!((e.start, e.end, e.replacement.as_str()), (2, 5, "©"));
        let e = ac.apply("la tambien ", ' ').expect("edit");
        assert_eq!((e.start, e.end, e.replacement.as_str()), (3, 10, "también"));
        let e = ac.apply("dijo \"", '"').expect("edit");
        assert_eq!((e.start, e.end, e.replacement.as_str()), (5, 6, "“"));
        // A line break is not in the text: the edit still fixes the last word.
        let e = ac.apply("uno tambien", '\n').expect("edit");
        assert_eq!((e.start, e.end, e.replacement.as_str()), (4, 11, "también"));
        // The text must end with the typed character.
        assert!(ac.apply("casa", ' ').is_none());
        assert!(ac.apply("", 'a').is_none());
        assert!(ac.apply("casa", 'a').is_none());
        // Options off.
        ac.smart_quotes = false;
        ac.capitalize_sentences = false;
        ac.two_initial_caps = false;
        ac.dashes = false;
        ac.ellipsis = false;
        assert_eq!(typed(&ac, "hola. \"como\" -- HOla... "), "hola. \"como\" -- HOla... ");
        assert_eq!(typed(&ac, "tambien (c) "), "también © ");
        ac.enabled = false;
        assert_eq!(typed(&ac, "tambien (c) "), "tambien (c) ");
        assert!(ac.apply("tambien ", ' ').is_none());
    }

    #[test]
    fn autocorrect_and_autotext_files() {
        let d = tmp_dir("files");
        let mut ac = AutoCorrect::default();
        assert_eq!(load_autocorrect_from(&d), ac);
        ac.replacements.push(("ms\tx".to_string(), "más\nmenos\\".to_string()));
        ac.replacements.retain(|(f, _)| f != "teh");
        ac.smart_quotes = false;
        ac.enabled = false;
        save_autocorrect_to(&d, &ac).expect("save");
        assert_eq!(load_autocorrect_from(&d), ac);
        assert!(ac.replacements.len() > 30);

        let mut at = AutoText::default();
        assert_eq!(at.entries.len(), 3);
        assert_eq!(AutoText::load_from(&d), at);
        at.entries.push(("Dos\tlíneas".to_string(), "dl".to_string(), "uno\ndos\t\\fin".to_string()));
        at.save_to(&d).expect("save");
        assert_eq!(AutoText::load_from(&d), at);
        assert_eq!(at.find_shortcut("DL"), Some("uno\ndos\t\\fin"));
        assert_eq!(at.find_shortcut("sld"), Some(at.entries[0].2.as_str()));
        assert_eq!(at.find_shortcut("nada"), None);
        assert_eq!(at.find_shortcut(""), None);

        save_personal_to(&d, &["Zorbo".to_string(), "zorbo".to_string(), "Zorbo".to_string(), " ".to_string(), "Pérez".to_string()]).expect("save");
        assert_eq!(load_personal_from(&d), vec!["Zorbo", "zorbo", "Pérez"]);
        assert!(load_personal_from(&d.join("none")).is_empty());
        let _ = fs::remove_dir_all(&d);
    }

    // ----- counts and language -----

    #[test]
    fn counting() {
        let t = "Hola, mundo. ¿Qué tal? Bien.\n\nSegundo párrafo: l'amour, e-mail, 3,14 y rock-and-roll.";
        let c = count(t);
        assert_eq!(c.words, 12);
        assert_eq!(c.paragraphs, 2);
        assert_eq!(c.sentences, 4);
        assert_eq!(c.chars, t.chars().filter(|&ch| ch != '\n').count());
        assert_eq!(c.chars_no_spaces, t.chars().filter(|ch| !ch.is_whitespace()).count());
        assert_eq!(count(""), Counts::default());
        assert_eq!(count("  \n \n").paragraphs, 0);
        let c = count("El Sr. Pérez vive en la c. 5 y dijo 3.5 veces: no.");
        assert_eq!(c.sentences, 1, "{c:?}");
        assert_eq!(count("Sin punto final").sentences, 1);
        assert_eq!(count("¿Cómo?! Bien... ya.").sentences, 3);
        assert_eq!(count("a\u{301}b").words, 1);
    }

    #[test]
    fn language_guess() {
        let av: Vec<String> = ["en_US", "es_ES", "fr_FR", "de_DE", "it_IT", "pt_BR", "ca_ES"].iter().map(|s| s.to_string()).collect();
        let g = |t: &str| guess_language(t, &av);
        assert_eq!(g("La casa de mi abuela está en el pueblo y tiene un jardín muy grande").as_deref(), Some("es_ES"));
        assert_eq!(g("The house of my grandmother is in the village and it has a very big garden").as_deref(), Some("en_US"));
        assert_eq!(g("La maison de ma grand-mère est dans le village et elle a un très grand jardin").as_deref(), Some("fr_FR"));
        assert_eq!(g("Das Haus meiner Großmutter ist in dem Dorf und es hat einen sehr großen Garten").as_deref(), Some("de_DE"));
        assert_eq!(g("La casa di mia nonna è nel paese e ha un giardino molto grande").as_deref(), Some("it_IT"));
        assert_eq!(g("A casa da minha avó fica na aldeia e tem um jardim muito grande também").as_deref(), Some("pt_BR"));
        assert_eq!(g("La casa de la meva àvia és al poble i té un jardí molt gran també").as_deref(), Some("ca_ES"));
        assert_eq!(g("ok"), None);
        assert_eq!(g("xyzzy plugh qwerty"), None);
        assert_eq!(guess_language("La casa de mi abuela está en el pueblo y tiene un jardín", &["en_US".to_string()]), None);
        assert_eq!(guess_language("La casa de mi abuela está en el pueblo y tiene un jardín", &["es-MX".to_string()]).as_deref(), Some("es-MX"));
    }

    // ----- names and discovery -----

    #[test]
    fn names_in_spanish() {
        assert_eq!(display_name("es_ES"), "Español (España)");
        assert_eq!(display_name("es_MX"), "Español (México)");
        assert_eq!(display_name("es"), "Español");
        assert_eq!(display_name("en_US"), "Inglés (EE. UU.)");
        assert_eq!(display_name("en-GB"), "Inglés (Reino Unido)");
        assert_eq!(display_name("pt_BR"), "Portugués (Brasil)");
        assert_eq!(display_name("de_AT"), "Alemán (Austria)");
        assert_eq!(display_name("fr_FR"), "Francés");
        assert_eq!(display_name("fr_CA"), "Francés (Canadá)");
        assert_eq!(display_name("ca_ES"), "Catalán");
        assert_eq!(display_name("ca_ES_valencia"), "Catalán (valenciano)");
        assert_eq!(display_name("sr_Latn_RS"), "Serbio (latino)");
        assert_eq!(display_name("nb_NO"), "Noruego (bokmål)");
        assert_eq!(display_name("nl_NL"), "Neerlandés");
        assert_eq!(display_name("xx_YY"), "xx_YY");
    }

    #[test]
    fn discovery_reads_extension_folders_and_loose_files() {
        let root = tmp_dir("disc");
        let lo = root.join("dict-es");
        fs::create_dir_all(&lo).unwrap();
        for f in ["es_ES.aff", "es_ES.dic", "es_MX.aff", "es_MX.dic", "th_es_v2.dat", "th_es_v2.idx", "hyph_es.dic"] {
            fs::write(lo.join(f), b"x").unwrap();
        }
        fs::write(
            lo.join("dictionaries.xcu"),
            r#"<?xml version="1.0"?>
<oor:component-data>
 <node oor:name="ServiceManager"><node oor:name="Dictionaries">
  <node oor:name="HunSpellDic_es_ES" oor:op="fuse">
   <prop oor:name="Locations" oor:type="oor:string-list"><value>%origin%/es_ES.aff %origin%/es_ES.dic</value></prop>
   <prop oor:name="Format" oor:type="xs:string"><value>DICT_SPELL</value></prop>
   <prop oor:name="Locales" oor:type="oor:string-list"><value>es-ES</value></prop>
  </node>
  <node oor:name="HunSpellDic_es_MX" oor:op="fuse">
   <prop oor:name="Locations" oor:type="oor:string-list"><value>%origin%/es_MX.aff %origin%/es_MX.dic</value></prop>
   <prop oor:name="Format" oor:type="xs:string"><value>DICT_SPELL</value></prop>
   <prop oor:name="Locales" oor:type="oor:string-list"><value>es-MX</value></prop>
  </node>
  <node oor:name="ThesDic_es" oor:op="fuse">
   <prop oor:name="Locations" oor:type="oor:string-list"><value>%origin%/th_es_v2.dat %origin%/th_es_v2.idx</value></prop>
   <prop oor:name="Format" oor:type="xs:string"><value>DICT_THES</value></prop>
   <prop oor:name="Locales" oor:type="oor:string-list"><value>es-ES es-MX</value></prop>
  </node>
 </node></node>
</oor:component-data>"#,
        )
        .unwrap();
        let sys = root.join("hunspell");
        fs::create_dir_all(&sys).unwrap();
        for f in ["en_US.aff", "en_US.dic", "es_ES.aff", "es_ES.dic", "en_GB.aff", "th_en_US_v2.idx", "th_en_US_v2.dat", "README.txt", "ru_RU_oo3.aff", "ru_RU_oo3.dic"] {
            fs::write(sys.join(f), b"x").unwrap();
        }
        let (mut found, mut thes) = (Vec::new(), Vec::new());
        scan_dir(&sys, 3, &mut found, &mut thes);
        scan_dir(&lo, 1, &mut found, &mut thes);
        let out = assemble(found, thes);
        let langs: Vec<&str> = out.iter().map(|d| d.lang.as_str()).collect();
        // en_GB has no .dic, "_oo3" is skipped, es_ES is taken once and from the extension (rank 1).
        assert_eq!(langs, vec!["es_ES", "es_MX", "en_US"]);
        let es = out.iter().find(|d| d.lang == "es_ES").unwrap();
        assert!(es.aff.starts_with(&lo));
        assert_eq!(es.name, "Español (España)");
        assert!(es.thesaurus.as_ref().unwrap().0.ends_with("th_es_v2.idx"));
        assert!(out.iter().find(|d| d.lang == "es_MX").unwrap().thesaurus.is_some());
        let en = out.iter().find(|d| d.lang == "en_US").unwrap();
        assert_eq!(en.name, "Inglés (EE. UU.)");
        assert!(en.thesaurus.as_ref().unwrap().1.ends_with("th_en_US_v2.dat"));
        let mut ch = Checker::with_dictionaries(out);
        assert_eq!(ch.resolve("en").as_deref(), Some("en_US"));
        assert_eq!(ch.resolve("es").as_deref(), Some("es_ES"));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn user_folder_and_find_dictionaries_are_sane() {
        let d = user_dict_dir();
        assert!(d.ends_with("Diccionarios"));
        assert!(d.to_string_lossy().contains("PressCraft"));
        let found = find_dictionaries();
        let mut seen = HashSet::new();
        for f in &found {
            assert!(seen.insert(f.lang.to_ascii_lowercase()), "repeated language {}", f.lang);
            assert!(f.aff.is_file() && f.dic.is_file());
            assert!(!f.name.is_empty());
        }
    }

    // ----- the real dictionaries of this computer (skipped where they are not installed) -----

    fn real(path: &str) -> Option<PathBuf> {
        let p = PathBuf::from(path);
        if p.exists() {
            Some(p)
        } else {
            None
        }
    }

    fn load_timed(aff: &Path, dic: &Path) -> Speller {
        let t = Instant::now();
        let sp = Speller::load(aff, dic).expect("real dictionary");
        println!("loaded {} ({} words) in {:?}", dic.display(), sp.word_count(), t.elapsed());
        sp
    }

    #[test]
    fn real_spanish_english_german() {
        let lo = "/Applications/LibreOffice.app/Contents/Resources/extensions";
        let es_aff = real(&format!("{lo}/dict-es/es_ES.aff"));
        if let (Some(aff), Some(dic)) = (es_aff, real(&format!("{lo}/dict-es/es_ES.dic"))) {
            let sp = load_timed(&aff, &dic);
            all_ok(&sp, &["casa", "casas", "rápidamente", "desarrollaríamos", "comiéndoselo", "Madrid", "MADRID", "Casa", "hermosa", "teléfono"]);
            none_ok(&sp, &["cassa", "rapidamente", "madrid", "desarollo", "kasa"]);
            let t = Instant::now();
            let s1 = sp.suggest("cassa", 8);
            let s2 = sp.suggest("rapidamente", 8);
            let s3 = sp.suggest("desarollo", 8);
            println!("es_ES suggestions in {:?}: {s1:?} {s2:?} {s3:?}", t.elapsed());
            assert!(s1.contains(&"casa".to_string()), "{s1:?}");
            assert!(s2.contains(&"rápidamente".to_string()), "{s2:?}");
            assert!(s3.contains(&"desarrollo".to_string()), "{s3:?}");
            let t = Instant::now();
            for _ in 0..1000 {
                assert!(sp.check("rápidamente"));
                assert!(!sp.check("rapidamente"));
            }
            println!("2000 checks in {:?}", t.elapsed());
            if let (Some(idx), Some(dat)) = (real(&format!("{lo}/dict-es/th_es_v2.idx")), real(&format!("{lo}/dict-es/th_es_v2.dat"))) {
                let t = Instant::now();
                let th = Thesaurus::load(&idx, &dat).expect("thesaurus");
                println!("es thesaurus: {} entries in {:?}", th.len(), t.elapsed());
                let t = Instant::now();
                let m = th.lookup("casa");
                println!("lookup 'casa' in {:?}: {:?}", t.elapsed(), m.first());
                assert!(!m.is_empty());
                assert!(m.iter().any(|x| x.synonyms.iter().any(|s| s == "hogar")), "{m:?}");
            }
        }
        if let (Some(aff), Some(dic)) = (real(&format!("{lo}/dict-en/en_US.aff")), real(&format!("{lo}/dict-en/en_US.dic"))) {
            let sp = load_timed(&aff, &dic);
            all_ok(&sp, &["running", "unhappiness", "house", "don't", "don\u{2019}t", "McDonald's", "iPod", "IPOD", "1st", "21st"]);
            none_ok(&sp, &["recieve", "runing", "houze"]);
            let s = sp.suggest("recieve", 8);
            println!("en_US 'recieve': {s:?}");
            assert!(s.contains(&"receive".to_string()), "{s:?}");
            let th = {
                let (i, d) = (real(&format!("{lo}/dict-en/th_en_US_v2.idx")), real(&format!("{lo}/dict-en/th_en_US_v2.dat")));
                match (i, d) {
                    (Some(i), Some(d)) => {
                        let t = Instant::now();
                        let th = Thesaurus::load(&i, &d).expect("en thesaurus");
                        println!("en thesaurus: {} entries in {:?}", th.len(), t.elapsed());
                        Some(th)
                    }
                    _ => None,
                }
            };
            if let Some(th) = th {
                let m = th.lookup("house");
                assert!(!m.is_empty());
                assert!(m[0].pos.starts_with('('));
            }
        }
        let oo = "/Applications/ONLYOFFICE.app/Contents/Resources/dictionaries";
        if let (Some(aff), Some(dic)) = (real(&format!("{oo}/de_DE/de_DE.aff")), real(&format!("{oo}/de_DE/de_DE.dic"))) {
            let sp = load_timed(&aff, &dic);
            all_ok(&sp, &["Arbeitsplatz", "Haustür", "Straße", "STRASSE", "Donaudampfschifffahrt", "Haus"]);
            none_ok(&sp, &["Arbeitsplats", "haustür", "Hauss"]);
            let t = Instant::now();
            let s = sp.suggest("Haustuer", 8);
            println!("de_DE 'Haustuer' in {:?}: {s:?}", t.elapsed());
            assert!(s.contains(&"Haustür".to_string()), "{s:?}");
            let t = Instant::now();
            let s = sp.suggest("Arbeitsplats", 8);
            println!("de_DE 'Arbeitsplats' in {:?}: {s:?}", t.elapsed());
            assert!(s.iter().all(|w| sp.check(w)), "{s:?}");
        }
        // The discovery finds them too and ties the thesaurus to Spanish.
        let found = find_dictionaries();
        if real(&format!("{lo}/dict-es/es_ES.aff")).is_some() {
            let es = found.iter().find(|d| d.lang == "es_ES").expect("es_ES found");
            assert_eq!(es.name, "Español (España)");
            assert!(es.thesaurus.is_some());
        }
        if real(&format!("{lo}/dict-en/en_US.aff")).is_some() {
            assert!(found.iter().any(|d| d.lang == "en_US" && d.thesaurus.is_some()));
        }
    }
}
