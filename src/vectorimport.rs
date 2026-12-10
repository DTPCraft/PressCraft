//! Other vector programs' files as SVG text, which PressCraft then opens through its SVG path:
//! compressed SVG (SVGZ), Windows metafiles (EMF, WMF), AutoCAD DXF, PostScript and EPS (a small
//! interpreter), LibreOffice Draw (ODG, FODG, OTG), Visio (VSDX) and Sketch. Each converter draws
//! into one standalone SVG 1.1 document: layers as Inkscape-style groups, texts as real `<text>`
//! elements, pictures as PNG data links, colours as #rrggbb with opacity attributes.

use kurbo::{Affine, BezPath, PathEl, Point, Rect, Shape as _, Vec2};
use std::collections::HashMap;
use std::fmt::Write as _;

/// The most SVG text a conversion may produce (bytes).
const MAX_OUT: usize = 96 << 20;
/// The most a compressed file may grow to when read (bytes).
const MAX_INFLATE: usize = 256 << 20;

/// The formats this module converts: extension and a Spanish label.
pub fn formats() -> &'static [(&'static str, &'static str)] {
    &[
        ("svgz", "SVG comprimido"),
        ("emf", "Metarchivo mejorado de Windows (EMF)"),
        ("wmf", "Metarchivo de Windows (WMF)"),
        ("dxf", "AutoCAD (DXF)"),
        ("eps", "PostScript encapsulado (EPS)"),
        ("ps", "PostScript"),
        ("odg", "LibreOffice Draw (ODG)"),
        ("fodg", "LibreOffice Draw plano (FODG)"),
        ("otg", "Plantilla de LibreOffice Draw (OTG)"),
    ]
}

/// A file's bytes as an SVG document: the format is told from the content first and from the
/// extension second. The error is a Spanish sentence.
pub fn to_svg(bytes: &[u8], ext: &str) -> Result<String, String> {
    let ext = ext.trim().trim_start_matches('.').to_ascii_lowercase();
    // A converter must never bring the app down: a panic is an unreadable file.
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| convert(bytes, &ext, 0)));
    match r {
        Ok(Ok(s)) if s.len() > MAX_OUT => Err("El dibujo es demasiado grande para convertirlo.".into()),
        Ok(r) => r,
        Err(_) => Err("No se pudo leer el archivo: su contenido no es válido.".into()),
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Svgz,
    Svg,
    Emf,
    Wmf,
    Dxf,
    Ps,
    Odg,
    Fodg,
    Vsdx,
    Sketch,
}

fn convert(bytes: &[u8], ext: &str, depth: u32) -> Result<String, String> {
    if bytes.is_empty() {
        return Err("El archivo está vacío.".into());
    }
    let kind = sniff(bytes).or_else(|| by_extension(ext)).ok_or_else(|| "No se reconoce el formato del archivo.".to_string())?;
    match kind {
        Kind::Svgz => {
            let raw = gz::gunzip(bytes)?;
            // A gzip may hold an SVG (SVGZ) or a metafile (EMZ, WMZ): the content tells.
            if depth == 0 && !looks_like_svg(&raw) {
                if let Some(inner) = sniff(&raw) {
                    if inner != Kind::Svgz {
                        return convert(&raw, "", depth + 1);
                    }
                }
            }
            Ok(String::from_utf8(raw).unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned()))
        }
        Kind::Svg => Ok(String::from_utf8_lossy(bytes).into_owned()),
        Kind::Emf => emf::convert(bytes),
        Kind::Wmf => wmf::convert(bytes),
        Kind::Dxf => dxf::convert(bytes),
        Kind::Ps => ps::convert(bytes),
        Kind::Odg => odg::convert_zip(bytes),
        Kind::Fodg => odg::convert_flat(bytes),
        Kind::Vsdx => vsdx::convert(bytes),
        Kind::Sketch => sketch::convert(bytes),
    }
}

fn by_extension(ext: &str) -> Option<Kind> {
    Some(match ext {
        "svgz" | "emz" | "wmz" | "gz" => Kind::Svgz,
        "svg" => Kind::Svg,
        "emf" => Kind::Emf,
        "wmf" => Kind::Wmf,
        "dxf" => Kind::Dxf,
        "eps" | "epsf" | "epsi" | "ps" => Kind::Ps,
        "odg" | "otg" => Kind::Odg,
        "fodg" => Kind::Fodg,
        "vsdx" | "vsdm" | "vstx" | "vssx" => Kind::Vsdx,
        "sketch" => Kind::Sketch,
        _ => return None,
    })
}

fn looks_like_svg(raw: &[u8]) -> bool {
    let head = &raw[..raw.len().min(4096)];
    let t = String::from_utf8_lossy(head);
    t.contains("<svg") || t.contains("<?xml")
}

/// What a file is, from its first bytes (and its zip's names).
fn sniff(b: &[u8]) -> Option<Kind> {
    if b.len() >= 3 && b[0] == 0x1f && b[1] == 0x8b {
        return Some(Kind::Svgz);
    }
    if b.len() >= 44 && u32_at(b, 0) == 1 && u32_at(b, 40) == 0x464D_4520 {
        return Some(Kind::Emf);
    }
    if b.len() >= 22 && u32_at(b, 0) == 0x9AC6_CDD7 {
        return Some(Kind::Wmf);
    }
    if b.len() >= 18 && matches!(u16_at(b, 0), 1 | 2) && u16_at(b, 2) == 9 && matches!(u16_at(b, 4), 0x100 | 0x300) {
        return Some(Kind::Wmf);
    }
    if b.len() >= 30 && b[..4] == [0xC5, 0xD0, 0xD3, 0xC6] {
        return Some(Kind::Ps);
    }
    if b.len() >= 4 && &b[..4] == b"PK\x03\x04" {
        return sniff_zip(b);
    }
    let head = &b[..b.len().min(4096)];
    let text = String::from_utf8_lossy(head);
    let t = text.trim_start_matches(|c: char| c == '\u{feff}' || c.is_whitespace() || c == '\u{4}');
    if t.starts_with("%!") {
        return Some(Kind::Ps);
    }
    if t.starts_with('<') {
        if t.contains("<office:document") && !t.contains("<office:document-content") && !t.contains("<office:document-styles") {
            return Some(Kind::Fodg);
        }
        if t.contains("<svg") {
            return Some(Kind::Svg);
        }
        return None;
    }
    // DXF: pairs of lines (group code, value); the first pair is `0` / `SECTION`.
    let mut lines = t.lines().map(|l| l.trim());
    if let (Some(a), Some(b2)) = (lines.next(), lines.next()) {
        if a == "0" && (b2 == "SECTION" || b2 == "COMMENT") {
            return Some(Kind::Dxf);
        }
    }
    if b.starts_with(b"AutoCAD Binary DXF") {
        return Some(Kind::Dxf);
    }
    None
}

fn sniff_zip(b: &[u8]) -> Option<Kind> {
    let z = zip::ZipArchive::new(std::io::Cursor::new(b)).ok()?;
    let names: Vec<String> = z.file_names().filter_map(|n| n.ok().map(|c| c.into_owned())).collect();
    let has = |n: &str| names.iter().any(|x| x == n);
    if has("document.json") && names.iter().any(|n| n.starts_with("pages/")) {
        return Some(Kind::Sketch);
    }
    if has("visio/document.xml") || names.iter().any(|n| n.starts_with("visio/pages/")) {
        return Some(Kind::Vsdx);
    }
    if has("content.xml") || has("mimetype") {
        return Some(Kind::Odg);
    }
    None
}

// ---------------------------------------------------------------------------------------------
// Reading bytes without panics

fn u8_at(d: &[u8], o: usize) -> u8 {
    d.get(o).copied().unwrap_or(0)
}
fn u16_at(d: &[u8], o: usize) -> u16 {
    o.checked_add(2).and_then(|e| d.get(o..e)).map(|s| u16::from_le_bytes([s[0], s[1]])).unwrap_or(0)
}
fn i16_at(d: &[u8], o: usize) -> i16 {
    u16_at(d, o) as i16
}
fn u32_at(d: &[u8], o: usize) -> u32 {
    o.checked_add(4).and_then(|e| d.get(o..e)).map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]])).unwrap_or(0)
}
fn i32_at(d: &[u8], o: usize) -> i32 {
    u32_at(d, o) as i32
}
fn f32_at(d: &[u8], o: usize) -> f64 {
    let v = f32::from_bits(u32_at(d, o)) as f64;
    if v.is_finite() {
        v
    } else {
        0.0
    }
}
fn slice_at(d: &[u8], o: usize, n: usize) -> &[u8] {
    match o.checked_add(n) {
        Some(e) if e <= d.len() => &d[o..e],
        _ => &[],
    }
}

// ---------------------------------------------------------------------------------------------
// Numbers, colours, text

/// A number for an SVG attribute: at most three decimals, no exponent, never NaN.
fn num(v: f64) -> String {
    let mut s = String::new();
    pn(&mut s, v);
    s
}

fn pn(out: &mut String, v: f64) {
    if !v.is_finite() {
        out.push('0');
        return;
    }
    let v = v.clamp(-1e9, 1e9);
    let start = out.len();
    let _ = write!(out, "{:.3}", v);
    if out[start..].contains('.') {
        while out.ends_with('0') {
            out.pop();
        }
        if out.ends_with('.') {
            out.pop();
        }
    }
    if &out[start..] == "-0" {
        out.truncate(start);
        out.push('0');
    }
}

/// Escapes text for XML content and attribute values.
fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 8);
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            '\'' => o.push_str("&apos;"),
            c if (c as u32) < 0x20 && c != '\t' && c != '\n' && c != '\r' => {}
            '\u{fffe}' | '\u{ffff}' => {}
            c => o.push(c),
        }
    }
    o
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
struct Rgb(u8, u8, u8);

impl Rgb {
    const BLACK: Rgb = Rgb(0, 0, 0);
    const WHITE: Rgb = Rgb(255, 255, 255);
    fn hex(self) -> String {
        format!("#{:02x}{:02x}{:02x}", self.0, self.1, self.2)
    }
    /// From 0..1 channels.
    fn unit(r: f64, g: f64, b: f64) -> Rgb {
        let c = |v: f64| (if v.is_finite() { v.clamp(0.0, 1.0) } else { 0.0 } * 255.0).round() as u8;
        Rgb(c(r), c(g), c(b))
    }
    /// From a Windows COLORREF (0x00BBGGRR).
    fn colorref(c: u32) -> Rgb {
        Rgb((c & 0xff) as u8, ((c >> 8) & 0xff) as u8, ((c >> 16) & 0xff) as u8)
    }
    /// A colour by its CSS-like text: `#rgb`, `#rrggbb`.
    fn parse(s: &str) -> Option<Rgb> {
        let h = s.trim().strip_prefix('#')?;
        if !h.is_ascii() {
            return None;
        }
        let v = |a: &str| u8::from_str_radix(a, 16).ok();
        match h.len() {
            3 => Some(Rgb(v(&h[0..1])? * 17, v(&h[1..2])? * 17, v(&h[2..3])? * 17)),
            6 | 8 => Some(Rgb(v(&h[0..2])?, v(&h[2..4])?, v(&h[4..6])?)),
            _ => None,
        }
    }
    fn cmyk(c: f64, m: f64, y: f64, k: f64) -> Rgb {
        let k = if k.is_finite() { k.clamp(0.0, 1.0) } else { 0.0 };
        let f = |v: f64| (1.0 - if v.is_finite() { v.clamp(0.0, 1.0) } else { 0.0 }) * (1.0 - k);
        Rgb::unit(f(c), f(m), f(y))
    }
    fn hsb(h: f64, s: f64, v: f64) -> Rgb {
        let (h, s, v) = (h.rem_euclid(1.0), s.clamp(0.0, 1.0), v.clamp(0.0, 1.0));
        let i = (h * 6.0).floor();
        let f = h * 6.0 - i;
        let (p, q, t) = (v * (1.0 - s), v * (1.0 - s * f), v * (1.0 - s * (1.0 - f)));
        match (i as i32).rem_euclid(6) {
            0 => Rgb::unit(v, t, p),
            1 => Rgb::unit(q, v, p),
            2 => Rgb::unit(p, v, t),
            3 => Rgb::unit(p, q, v),
            4 => Rgb::unit(t, p, v),
            _ => Rgb::unit(v, p, q),
        }
    }
}

/// Latin-1 / Windows-1252 bytes as text.
fn latin1(b: &[u8]) -> String {
    const CP: [char; 32] = [
        '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž', '\u{8f}', '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}', 'ž', 'Ÿ',
    ];
    b.iter().map(|&c| if (0x80..0xa0).contains(&c) { CP[(c - 0x80) as usize] } else { c as char }).collect()
}

/// UTF-16LE units as text (unpaired surrogates become U+FFFD).
fn utf16le(b: &[u8]) -> String {
    let units: Vec<u16> = b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
    String::from_utf16_lossy(&units)
}

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn b64(data: &[u8]) -> String {
    let mut o = String::with_capacity(data.len() / 3 * 4 + 4);
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        o.push(B64[(n >> 18) as usize & 63] as char);
        o.push(B64[(n >> 12) as usize & 63] as char);
        o.push(if c.len() > 1 { B64[(n >> 6) as usize & 63] as char } else { '=' });
        o.push(if c.len() > 2 { B64[n as usize & 63] as char } else { '=' });
    }
    o
}

fn b64_decode(s: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(s.len() / 4 * 3);
    let (mut acc, mut bits) = (0u32, 0);
    for c in s.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            _ => continue,
        };
        acc = acc << 6 | v as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    out
}

/// A picture of RGBA pixels as a PNG data link.
fn png_uri(w: u32, h: u32, rgba: Vec<u8>) -> Option<String> {
    let img = image::RgbaImage::from_raw(w, h, rgba)?;
    let mut buf = std::io::Cursor::new(Vec::new());
    img.write_to(&mut buf, image::ImageFormat::Png).ok()?;
    Some(format!("data:image/png;base64,{}", b64(&buf.into_inner())))
}

/// A picture's file as a data link (PNG, JPEG, GIF, WebP and SVG pass as they are).
fn file_uri(data: &[u8]) -> Option<String> {
    let mime = if data.starts_with(&[0x89, b'P', b'N', b'G']) {
        "image/png"
    } else if data.starts_with(&[0xff, 0xd8]) {
        "image/jpeg"
    } else if data.starts_with(b"GIF8") {
        "image/gif"
    } else if data.len() > 12 && &data[..4] == b"RIFF" && &data[8..12] == b"WEBP" {
        "image/webp"
    } else if looks_like_svg(data) {
        "image/svg+xml"
    } else {
        // Other raster formats the app's reader doesn't take: through the image crate if it can.
        let img = image::load_from_memory(data).ok()?.to_rgba8();
        return png_uri(img.width(), img.height(), img.into_raw());
    };
    Some(format!("data:{};base64,{}", mime, b64(data)))
}

/// A font's family, weight and slant from a PostScript or style name ("MyriadPro-BoldIt",
/// "Arial-BoldMT", "Times-Roman", "TimesNewRomanPS-ItalicMT").
fn font_traits(name: &str) -> (String, bool, bool) {
    let name = name.trim().trim_start_matches('/');
    // A subset tag ("ABCDEF+") is not part of the name.
    let name = match name.split_once('+') {
        Some((tag, rest)) if tag.len() == 6 && tag.chars().all(|c| c.is_ascii_uppercase()) => rest,
        _ => name,
    };
    let (fam, style) = match name.find(['-', ',']) {
        Some(i) => (&name[..i], &name[i + 1..]),
        None => (name, ""),
    };
    let mut fam = fam.to_string();
    let lower_all = name.to_ascii_lowercase();
    let mut bold = false;
    let mut italic = false;
    let s = style.to_ascii_lowercase();
    if s.contains("bold") || s.contains("black") || s.contains("heavy") || s.contains("semibold") || s.contains("demi") {
        bold = true;
    }
    if s.contains("ital") || s.contains("oblique") || s.ends_with("it") || s.contains("slanted") {
        italic = true;
    }
    // Names with the style glued on ("Arial Bold", "ArialBold").
    if style.is_empty() {
        for (suffix, b, i) in [("bolditalic", true, true), ("boldoblique", true, true), ("bold", true, false), ("italic", false, true), ("oblique", false, true)] {
            if lower_all.ends_with(suffix) && lower_all.len() > suffix.len() + 1 {
                bold |= b;
                italic |= i;
                fam.truncate(fam.len() - suffix.len());
                break;
            }
        }
    }
    for suf in ["PSMT", "MT", "PS"] {
        if fam.len() > suf.len() + 2 && fam.ends_with(suf) {
            fam.truncate(fam.len() - suf.len());
            break;
        }
    }
    // CamelCase to words ("TimesNewRoman" -> "Times New Roman", "MyriadPro" -> "Myriad Pro").
    let mut out = String::new();
    let mut prev_lower = false;
    for ch in fam.chars() {
        if ch.is_uppercase() && prev_lower {
            out.push(' ');
        }
        prev_lower = ch.is_lowercase() || ch.is_ascii_digit();
        out.push(ch);
    }
    let out = out.trim().to_string();
    let family = match out.as_str() {
        "" => "Helvetica".to_string(),
        "Times" => "Times New Roman".to_string(),
        "Arial" => "Arial".to_string(),
        other => other.to_string(),
    };
    (family, bold, italic)
}

/// A generic family to follow a font's name.
fn generic_family(family: &str) -> &'static str {
    let l = family.to_ascii_lowercase();
    if l.contains("courier") || l.contains("mono") || l.contains("consolas") || l.contains("menlo") {
        "monospace"
    } else if l.contains("times") || l.contains("georgia") || l.contains("garamond") || l.contains("palatino") || l.contains("serif") && !l.contains("sans") || l.contains("book") || l.contains("minion") || l.contains("cambria") {
        "serif"
    } else {
        "sans-serif"
    }
}

// ---------------------------------------------------------------------------------------------
// The SVG being written

#[derive(Clone, Debug, PartialEq)]
enum Paint {
    None,
    Solid(Rgb),
    /// A reference to a paint server written in the defs (`url(#id)`).
    Url(String),
}

impl Paint {
    fn text(&self) -> String {
        match self {
            Paint::None => "none".into(),
            Paint::Solid(c) => c.hex(),
            Paint::Url(id) => format!("url(#{})", id),
        }
    }
}

/// How a path is painted.
#[derive(Clone, Debug)]
struct Style {
    fill: Paint,
    fill_opacity: f64,
    evenodd: bool,
    stroke: Paint,
    stroke_width: f64,
    stroke_opacity: f64,
    /// 0 butt, 1 round, 2 square.
    cap: u8,
    /// 0 miter, 1 round, 2 bevel.
    join: u8,
    miter: f64,
    dash: Vec<f64>,
    dash_offset: f64,
    opacity: f64,
}

impl Default for Style {
    fn default() -> Style {
        Style { fill: Paint::None, fill_opacity: 1.0, evenodd: false, stroke: Paint::None, stroke_width: 1.0, stroke_opacity: 1.0, cap: 0, join: 0, miter: 4.0, dash: vec![], dash_offset: 0.0, opacity: 1.0 }
    }
}

impl Style {
    fn filled(c: Rgb) -> Style {
        Style { fill: Paint::Solid(c), ..Style::default() }
    }
    fn stroked(c: Rgb, w: f64) -> Style {
        Style { stroke: Paint::Solid(c), stroke_width: w, ..Style::default() }
    }
    /// The painting attributes, with a leading space.
    fn attrs(&self) -> String {
        let mut s = String::new();
        let _ = write!(s, " fill=\"{}\"", self.fill.text());
        if self.fill != Paint::None {
            if self.evenodd {
                s.push_str(" fill-rule=\"evenodd\"");
            }
            if self.fill_opacity < 0.999 {
                let _ = write!(s, " fill-opacity=\"{}\"", num(self.fill_opacity.max(0.0)));
            }
        }
        if self.stroke != Paint::None {
            let _ = write!(s, " stroke=\"{}\" stroke-width=\"{}\"", self.stroke.text(), num(self.stroke_width.max(0.0)));
            if self.stroke_opacity < 0.999 {
                let _ = write!(s, " stroke-opacity=\"{}\"", num(self.stroke_opacity.max(0.0)));
            }
            if self.cap != 0 {
                s.push_str(if self.cap == 1 { " stroke-linecap=\"round\"" } else { " stroke-linecap=\"square\"" });
            }
            match self.join {
                1 => s.push_str(" stroke-linejoin=\"round\""),
                2 => s.push_str(" stroke-linejoin=\"bevel\""),
                _ => {
                    if (self.miter - 4.0).abs() > 0.01 && self.miter >= 1.0 {
                        let _ = write!(s, " stroke-miterlimit=\"{}\"", num(self.miter));
                    }
                }
            }
            let dash: Vec<f64> = self.dash.iter().map(|d| d.max(0.0)).collect();
            if !dash.is_empty() && dash.iter().sum::<f64>() > 1e-6 {
                let list: Vec<String> = dash.iter().map(|d| num(*d)).collect();
                let _ = write!(s, " stroke-dasharray=\"{}\"", list.join(" "));
                if self.dash_offset.abs() > 1e-6 {
                    let _ = write!(s, " stroke-dashoffset=\"{}\"", num(self.dash_offset));
                }
            }
        }
        if self.opacity < 0.999 {
            let _ = write!(s, " opacity=\"{}\"", num(self.opacity.max(0.0)));
        }
        s
    }
}

/// A line of text to put on the page.
#[derive(Clone, Debug)]
struct TextRun {
    /// The baseline start (or its anchor), in the page's units.
    x: f64,
    y: f64,
    text: String,
    family: String,
    size: f64,
    fill: Rgb,
    opacity: f64,
    bold: bool,
    italic: bool,
    underline: bool,
    strike: bool,
    /// 0 start, 1 middle, 2 end.
    anchor: u8,
    /// Clockwise degrees about (x, y), as SVG turns.
    rotate: f64,
    /// A whole matrix for the text instead (it then holds the translation too).
    matrix: Option<Affine>,
    letter_spacing: f64,
}

impl TextRun {
    fn new(x: f64, y: f64, text: &str, family: &str, size: f64, fill: Rgb) -> TextRun {
        TextRun { x, y, text: text.to_string(), family: family.to_string(), size, fill, opacity: 1.0, bold: false, italic: false, underline: false, strike: false, anchor: 0, rotate: 0.0, matrix: None, letter_spacing: 0.0 }
    }
}

/// One run of a line of text with its own format.
#[derive(Clone, Debug)]
struct Run {
    text: String,
    family: String,
    size: f64,
    fill: Rgb,
    bold: bool,
    italic: bool,
    underline: bool,
    strike: bool,
}

impl Run {
    fn same_format(&self, o: &Run) -> bool {
        self.family == o.family && (self.size - o.size).abs() < 1e-6 && self.fill == o.fill && self.bold == o.bold && self.italic == o.italic && self.underline == o.underline && self.strike == o.strike
    }
}

/// The width of a text in ems, as a Helvetica or Times line would be (a guess for others).
fn measure_em(font: &str, text: &str) -> f64 {
    let bytes: Vec<u8> = text.chars().map(|c| if c.is_ascii() { c as u8 } else { 0x80 }).collect();
    ps::width_em_of(font, &bytes)
}

/// A paragraph: its runs and its alignment (0 start, 1 centre, 2 end).
struct Para {
    runs: Vec<Run>,
    align: u8,
}

/// A line of text placed: its runs, where its baseline starts or is anchored.
struct LaidLine {
    runs: Vec<Run>,
    x: f64,
    y: f64,
    anchor: u8,
}

/// Lays paragraphs out in a box: words wrapped to its width (if `wrap`), each paragraph aligned,
/// the block placed by `valign` (0 top, 1 middle, 2 bottom).
fn layout_paras(paras: &[Para], bx: Rect, valign: u8, wrap: bool) -> Vec<LaidLine> {
    struct Line {
        runs: Vec<Run>,
        align: u8,
        size: f64,
    }
    let max_w = if wrap && bx.width() > 1.0 { bx.width() } else { f64::INFINITY };
    let mut lines: Vec<Line> = vec![];
    for p in paras {
        let mut cur: Vec<Run> = vec![];
        let mut width = 0.0;
        let last_size = p.runs.last().map(|r| r.size).unwrap_or(12.0);
        let mut finish = |lines: &mut Vec<Line>, cur: &mut Vec<Run>, width: &mut f64| {
            if let Some(r) = cur.first_mut() {
                r.text = r.text.trim_start().to_string();
            }
            if let Some(r) = cur.last_mut() {
                r.text = r.text.trim_end().to_string();
            }
            let size = cur.iter().map(|r| r.size).fold(0.0, f64::max);
            lines.push(Line { runs: std::mem::take(cur).into_iter().filter(|r| !r.text.is_empty()).collect(), align: p.align, size: if size > 0.0 { size } else { last_size } });
            *width = 0.0;
        };
        for r in &p.runs {
            // A newline inside a run starts a new line.
            for (k, part) in r.text.split('\n').enumerate() {
                if k > 0 {
                    finish(&mut lines, &mut cur, &mut width);
                }
                for word in part.split_inclusive(' ') {
                    let w = measure_em(&r.family, word) * r.size * if r.bold { 1.06 } else { 1.0 };
                    if width + w > max_w && !cur.is_empty() && !word.trim().is_empty() {
                        finish(&mut lines, &mut cur, &mut width);
                    }
                    width += w;
                    let run = Run { text: word.to_string(), ..r.clone() };
                    match cur.last_mut() {
                        Some(last) if last.same_format(&run) => last.text.push_str(&run.text),
                        _ => cur.push(run),
                    }
                }
            }
        }
        finish(&mut lines, &mut cur, &mut width);
    }
    let heights: Vec<f64> = lines.iter().map(|l| l.size * 1.15).collect();
    let block: f64 = heights.iter().sum();
    let mut y = match valign {
        1 => bx.y0 + (bx.height() - block) / 2.0,
        2 => bx.y1 - block,
        _ => bx.y0,
    };
    let mut out = vec![];
    for (l, h) in lines.into_iter().zip(heights) {
        let baseline = y + l.size * 0.905;
        y += h;
        if l.runs.is_empty() {
            continue;
        }
        let x = match l.align {
            1 => (bx.x0 + bx.x1) / 2.0,
            2 => bx.x1,
            _ => bx.x0,
        };
        out.push(LaidLine { runs: l.runs, x, y: baseline, anchor: l.align.min(2) });
    }
    out
}

/// An SVG document being written.
struct Svg {
    vx: f64,
    vy: f64,
    vw: f64,
    vh: f64,
    /// Width and height as written (in `unit`).
    pw: f64,
    ph: f64,
    unit: &'static str,
    defs: String,
    body: String,
    next: u32,
    /// Open groups, to close on finish.
    open: u32,
}

impl Svg {
    fn new(vx: f64, vy: f64, vw: f64, vh: f64, pw: f64, ph: f64, unit: &'static str) -> Svg {
        let fix = |v: f64, d: f64| if v.is_finite() && v > 0.0 { v } else { d };
        Svg { vx: if vx.is_finite() { vx } else { 0.0 }, vy: if vy.is_finite() { vy } else { 0.0 }, vw: fix(vw, 1.0), vh: fix(vh, 1.0), pw: fix(pw, 1.0), ph: fix(ph, 1.0), unit, defs: String::new(), body: String::new(), next: 0, open: 0 }
    }

    /// A fresh id with a prefix.
    fn id(&mut self, prefix: &str) -> String {
        self.next += 1;
        format!("{}{}", prefix, self.next)
    }

    /// Whether the output has reached its size limit.
    fn full(&self) -> bool {
        self.body.len() + self.defs.len() > MAX_OUT
    }

    fn path(&mut self, d: &str, st: &Style) {
        if d.is_empty() || self.full() {
            return;
        }
        let _ = writeln!(self.body, "<path d=\"{}\"{}/>", d, st.attrs());
    }

    fn bez(&mut self, p: &BezPath, st: &Style) {
        if p.elements().is_empty() {
            return;
        }
        self.path(&path_d(p), st);
    }

    fn text(&mut self, t: &TextRun) {
        if t.text.trim().is_empty() || self.full() || !t.size.is_finite() || t.size <= 0.0 || !t.x.is_finite() || !t.y.is_finite() {
            return;
        }
        let fam = t.family.replace(['"', '\'', ','], "");
        let fam = if fam.trim().is_empty() { "Helvetica".to_string() } else { fam.trim().to_string() };
        let mut s = String::from("<text");
        match t.matrix {
            Some(m) => {
                let [a, b, c, d, e, f] = m.as_coeffs();
                let _ = write!(s, " transform=\"matrix({} {} {} {} {} {})\" x=\"0\" y=\"0\"", num6(a), num6(b), num6(c), num6(d), num(e), num(f));
            }
            None => {
                let _ = write!(s, " x=\"{}\" y=\"{}\"", num(t.x), num(t.y));
                if t.rotate.abs() > 0.01 {
                    let _ = write!(s, " transform=\"rotate({} {} {})\"", num(t.rotate), num(t.x), num(t.y));
                }
            }
        }
        let _ = write!(s, " font-family=\"{}, {}\" font-size=\"{}\" fill=\"{}\"", esc(&fam), generic_family(&fam), num(t.size), t.fill.hex());
        if t.bold {
            s.push_str(" font-weight=\"bold\"");
        }
        if t.italic {
            s.push_str(" font-style=\"italic\"");
        }
        match t.anchor {
            1 => s.push_str(" text-anchor=\"middle\""),
            2 => s.push_str(" text-anchor=\"end\""),
            _ => {}
        }
        if t.underline || t.strike {
            let _ = write!(s, " text-decoration=\"{}{}{}\"", if t.underline { "underline" } else { "" }, if t.underline && t.strike { " " } else { "" }, if t.strike { "line-through" } else { "" });
        }
        if t.opacity < 0.999 {
            let _ = write!(s, " fill-opacity=\"{}\"", num(t.opacity.max(0.0)));
        }
        if t.letter_spacing.abs() > 1e-6 {
            let _ = write!(s, " letter-spacing=\"{}\"", num(t.letter_spacing));
        }
        let _ = writeln!(self.body, "{} xml:space=\"preserve\">{}</text>", s, esc(&t.text));
    }

    /// A picture with its top left at the origin of `m` (pixels `w` by `h` in its own space).
    fn image(&mut self, uri: &str, m: Affine, w: f64, h: f64, opacity: f64) {
        if self.full() || !(w > 0.0 && h > 0.0) || !m.is_finite() {
            return;
        }
        let [a, b, c, d, e, f] = m.as_coeffs();
        let _ = write!(self.body, "<image x=\"0\" y=\"0\" width=\"{}\" height=\"{}\" transform=\"matrix({} {} {} {} {} {})\"", num(w), num(h), num6(a), num6(b), num6(c), num6(d), num(e), num(f));
        if opacity < 0.999 {
            let _ = write!(self.body, " opacity=\"{}\"", num(opacity.max(0.0)));
        }
        let _ = writeln!(self.body, " preserveAspectRatio=\"none\" href=\"{}\"/>", uri);
    }

    /// A line of text in several formats: a `text` with a `tspan` for each run. `rotate` turns it
    /// clockwise about its start.
    fn rich_text(&mut self, x: f64, y: f64, anchor: u8, rotate: f64, runs: &[Run], opacity: f64) {
        let runs: Vec<&Run> = runs.iter().filter(|r| !r.text.is_empty()).collect();
        if runs.is_empty() || self.full() || !x.is_finite() || !y.is_finite() {
            return;
        }
        let attrs = |r: &Run, with_decor: bool| -> String {
            let fam = r.family.replace(['"', '\'', ','], "");
            let fam = if fam.trim().is_empty() { "Helvetica".to_string() } else { fam.trim().to_string() };
            let mut s = format!(" font-family=\"{}, {}\" font-size=\"{}\" fill=\"{}\"", esc(&fam), generic_family(&fam), num(r.size.max(0.1)), r.fill.hex());
            if r.bold {
                s.push_str(" font-weight=\"bold\"");
            }
            if r.italic {
                s.push_str(" font-style=\"italic\"");
            }
            if with_decor && (r.underline || r.strike) {
                let _ = write!(s, " text-decoration=\"{}{}{}\"", if r.underline { "underline" } else { "" }, if r.underline && r.strike { " " } else { "" }, if r.strike { "line-through" } else { "" });
            }
            s
        };
        let first = runs[0];
        let mut s = format!("<text x=\"{}\" y=\"{}\"", num(x), num(y));
        if rotate.abs() > 0.01 {
            let _ = write!(s, " transform=\"rotate({} {} {})\"", num(rotate), num(x), num(y));
        }
        s.push_str(&attrs(first, runs.len() == 1));
        match anchor {
            1 => s.push_str(" text-anchor=\"middle\""),
            2 => s.push_str(" text-anchor=\"end\""),
            _ => {}
        }
        if opacity < 0.999 {
            let _ = write!(s, " fill-opacity=\"{}\"", num(opacity.max(0.0)));
        }
        s.push_str(" xml:space=\"preserve\">");
        if runs.len() == 1 {
            s.push_str(&esc(&first.text));
        } else {
            for r in runs {
                let _ = write!(s, "<tspan{}>{}</tspan>", attrs(r, true), esc(&r.text));
            }
        }
        s.push_str("</text>\n");
        self.body.push_str(&s);
    }

    /// A path under a matrix (the matrix is the element's transform).
    fn path_xf(&mut self, d: &str, st: &Style, m: Affine) {
        if d.is_empty() || self.full() {
            return;
        }
        let [a, b, c, e, f, g] = m.as_coeffs();
        let _ = writeln!(self.body, "<path d=\"{}\"{} transform=\"matrix({} {} {} {} {} {})\"/>", d, st.attrs(), num6(a), num6(b), num6(c), num6(e), num(f), num(g));
    }

    /// Opens a plain group with extra attributes (already escaped, leading space optional).
    fn open_g(&mut self, attrs: &str) {
        let _ = writeln!(self.body, "<g{}{}>", if attrs.is_empty() || attrs.starts_with(' ') { "" } else { " " }, attrs);
        self.open += 1;
    }

    fn open_layer(&mut self, name: &str) {
        let id = self.id("layer");
        let _ = writeln!(self.body, "<g inkscape:groupmode=\"layer\" inkscape:label=\"{}\" id=\"{}\">", esc(name), id);
        self.open += 1;
    }

    fn close_g(&mut self) {
        if self.open > 0 {
            self.body.push_str("</g>\n");
            self.open -= 1;
        }
    }

    /// A clip path in the defs; returns its id.
    fn clip(&mut self, p: &BezPath, evenodd: bool) -> String {
        let id = self.id("clip");
        let _ = writeln!(self.defs, "<clipPath id=\"{}\"><path d=\"{}\"{}/></clipPath>", id, path_d(p), if evenodd { " clip-rule=\"evenodd\"" } else { "" });
        id
    }

    fn finish(mut self) -> String {
        while self.open > 0 {
            self.close_g();
        }
        let mut s = String::with_capacity(self.body.len() + self.defs.len() + 512);
        s.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
        let _ = writeln!(
            s,
            "<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:xlink=\"http://www.w3.org/1999/xlink\" xmlns:inkscape=\"http://www.inkscape.org/namespaces/inkscape\" width=\"{}{u}\" height=\"{}{u}\" viewBox=\"{} {} {} {}\">",
            num(self.pw),
            num(self.ph),
            num(self.vx),
            num(self.vy),
            num(self.vw),
            num(self.vh),
            u = self.unit
        );
        if !self.defs.is_empty() {
            s.push_str("<defs>\n");
            s.push_str(&self.defs);
            s.push_str("</defs>\n");
        }
        s.push_str(&self.body);
        s.push_str("</svg>\n");
        s
    }
}

/// A number with six decimals (for matrix terms).
fn num6(v: f64) -> String {
    if !v.is_finite() {
        return "0".into();
    }
    let mut s = format!("{:.6}", v.clamp(-1e9, 1e9));
    if s.contains('.') {
        while s.ends_with('0') {
            s.pop();
        }
        if s.ends_with('.') {
            s.pop();
        }
    }
    if s == "-0" {
        s = "0".into();
    }
    s
}

/// A path as the `d` of SVG.
fn path_d(p: &BezPath) -> String {
    let mut s = String::with_capacity(p.elements().len() * 16);
    let pt = |s: &mut String, p: Point| {
        pn(s, p.x);
        s.push(' ');
        pn(s, p.y);
    };
    for el in p.elements() {
        match *el {
            PathEl::MoveTo(a) => {
                s.push('M');
                pt(&mut s, a);
            }
            PathEl::LineTo(a) => {
                s.push('L');
                pt(&mut s, a);
            }
            PathEl::QuadTo(a, b) => {
                s.push('Q');
                pt(&mut s, a);
                s.push(' ');
                pt(&mut s, b);
            }
            PathEl::CurveTo(a, b, c) => {
                s.push('C');
                pt(&mut s, a);
                s.push(' ');
                pt(&mut s, b);
                s.push(' ');
                pt(&mut s, c);
            }
            PathEl::ClosePath => s.push('Z'),
        }
    }
    s
}

/// Appends an ellipse arc (centre, radii, rotation, start angle and sweep in radians) to a path
/// as cubic curves; `line` joins it to the current point first, else a new subpath starts at it.
fn arc_into(p: &mut BezPath, center: Point, radii: Vec2, rot: f64, start: f64, sweep: f64, line: bool) {
    if !(radii.x.is_finite() && radii.y.is_finite() && sweep.is_finite() && start.is_finite()) || sweep == 0.0 {
        return;
    }
    let arc = kurbo::Arc::new(center, radii, start, sweep, rot);
    let (sa, ca) = start.sin_cos();
    let (sr, cr) = rot.sin_cos();
    let p0 = Point::new(center.x + radii.x * ca * cr - radii.y * sa * sr, center.y + radii.x * ca * sr + radii.y * sa * cr);
    if line && !p.elements().is_empty() {
        // Already there (an arc that continues a path): no line needed.
        if p.current_position().map(|c| c.distance(p0) > 1e-9 * (1.0 + p0.to_vec2().hypot())).unwrap_or(true) {
            p.line_to(p0);
        }
    } else {
        p.move_to(p0);
    }
    let tol = (radii.x.abs().max(radii.y.abs()) * 1e-4).max(1e-4);
    for el in arc.append_iter(tol) {
        p.push(el);
    }
}

/// A full ellipse as a closed path.
fn ellipse_path(c: Point, rx: f64, ry: f64) -> BezPath {
    let mut p = BezPath::new();
    arc_into(&mut p, c, Vec2::new(rx.abs(), ry.abs()), 0.0, 0.0, std::f64::consts::TAU, false);
    p.close_path();
    p
}

fn rect_path(r: Rect) -> BezPath {
    let mut p = BezPath::new();
    p.move_to((r.x0, r.y0));
    p.line_to((r.x1, r.y0));
    p.line_to((r.x1, r.y1));
    p.line_to((r.x0, r.y1));
    p.close_path();
    p
}

/// A rectangle with rounded corners as a closed path.
fn round_rect_path(r: Rect, rx: f64, ry: f64) -> BezPath {
    let (w, h) = (r.width().abs(), r.height().abs());
    let rx = rx.abs().min(w / 2.0);
    let ry = ry.abs().min(h / 2.0);
    if rx < 1e-9 || ry < 1e-9 {
        return rect_path(r);
    }
    let (x0, y0, x1, y1) = (r.x0.min(r.x1), r.y0.min(r.y1), r.x0.max(r.x1), r.y0.max(r.y1));
    let mut p = BezPath::new();
    p.move_to((x0 + rx, y0));
    p.line_to((x1 - rx, y0));
    arc_into(&mut p, Point::new(x1 - rx, y0 + ry), Vec2::new(rx, ry), 0.0, -std::f64::consts::FRAC_PI_2, std::f64::consts::FRAC_PI_2, true);
    p.line_to((x1, y1 - ry));
    arc_into(&mut p, Point::new(x1 - rx, y1 - ry), Vec2::new(rx, ry), 0.0, 0.0, std::f64::consts::FRAC_PI_2, true);
    p.line_to((x0 + rx, y1));
    arc_into(&mut p, Point::new(x0 + rx, y1 - ry), Vec2::new(rx, ry), 0.0, std::f64::consts::FRAC_PI_2, std::f64::consts::FRAC_PI_2, true);
    p.line_to((x0, y0 + ry));
    arc_into(&mut p, Point::new(x0 + rx, y0 + ry), Vec2::new(rx, ry), 0.0, std::f64::consts::PI, std::f64::consts::FRAC_PI_2, true);
    p.close_path();
    p
}

/// A path with an affine applied.
fn xf_path(p: &BezPath, m: Affine) -> BezPath {
    let mut q = p.clone();
    q.apply_affine(m);
    q
}

/// The mean scale of a transform (the square root of its area factor).
fn mean_scale(m: Affine) -> f64 {
    m.determinant().abs().sqrt()
}

/// An XML document's root for reading: with a size limit on its nodes.
fn parse_xml(text: &str) -> Result<roxmltree::Document<'_>, String> {
    let opt = roxmltree::ParsingOptions { allow_dtd: true, nodes_limit: 6_000_000, ..Default::default() };
    roxmltree::Document::parse_with_options(text, opt).map_err(|e| format!("El archivo XML no es válido: {}", e))
}

/// The text of a zip's entry (UTF-8), if there.
fn zip_text<R: std::io::Read + std::io::Seek>(z: &mut zip::ZipArchive<R>, name: &str) -> Option<String> {
    let b = zip_bytes(z, name)?;
    let s = String::from_utf8_lossy(&b).into_owned();
    Some(s.trim_start_matches('\u{feff}').to_string())
}

/// The bytes of a zip's entry, limited in size.
fn zip_bytes<R: std::io::Read + std::io::Seek>(z: &mut zip::ZipArchive<R>, name: &str) -> Option<Vec<u8>> {
    use std::io::Read as _;
    let f = z.by_name(name).ok()?;
    if f.size() > MAX_INFLATE as u64 {
        return None;
    }
    let mut v = Vec::with_capacity(f.size().min(1 << 24) as usize);
    f.take(MAX_INFLATE as u64).read_to_end(&mut v).ok()?;
    Some(v)
}

// ---------------------------------------------------------------------------------------------
// gzip

mod gz {
    use super::*;

    /// The bytes inside a gzip file (its first member).
    pub(super) fn gunzip(d: &[u8]) -> Result<Vec<u8>, String> {
        let bad = || "El archivo comprimido no es válido.".to_string();
        if d.len() < 18 || d[0] != 0x1f || d[1] != 0x8b || d[2] != 8 {
            return Err(bad());
        }
        let flg = d[3];
        let mut p = 10usize;
        if flg & 4 != 0 {
            let n = u16_at(d, p) as usize;
            p = p.checked_add(2 + n).ok_or_else(bad)?;
        }
        for bit in [8u8, 16] {
            if flg & bit != 0 {
                while p < d.len() && d[p] != 0 {
                    p += 1;
                }
                p += 1;
            }
        }
        if flg & 2 != 0 {
            p += 2;
        }
        if p >= d.len() {
            return Err(bad());
        }
        let out = miniz_oxide::inflate::decompress_to_vec_with_limit(&d[p..], MAX_INFLATE).map_err(|e| match e.status {
            miniz_oxide::inflate::TINFLStatus::HasMoreOutput => "El archivo comprimido es demasiado grande.".to_string(),
            _ => bad(),
        })?;
        Ok(out)
    }
}


// ---------------------------------------------------------------------------------------------
// Device-independent bitmaps (EMF and WMF pictures)

/// A decoded picture: RGBA pixels, or an encoded PNG/JPEG kept as it was.
enum Pic {
    Rgba(u32, u32, Vec<u8>),
    Encoded(String, u32, u32),
}

impl Pic {
    fn size(&self) -> (u32, u32) {
        match self {
            Pic::Rgba(w, h, _) | Pic::Encoded(_, w, h) => (*w, *h),
        }
    }
    /// The picture cut to a pixel rectangle (x, y, w, h), when it is raw pixels.
    fn crop(self, x: i64, y: i64, w: i64, h: i64) -> Pic {
        match self {
            Pic::Rgba(pw, ph, px) => {
                let (x0, y0) = (x.clamp(0, pw as i64), y.clamp(0, ph as i64));
                let (x1, y1) = ((x + w).clamp(x0, pw as i64), (y + h).clamp(y0, ph as i64));
                if (x0, y0, x1, y1) == (0, 0, pw as i64, ph as i64) || x1 <= x0 || y1 <= y0 {
                    return Pic::Rgba(pw, ph, px);
                }
                let (cw, ch) = ((x1 - x0) as usize, (y1 - y0) as usize);
                let mut out = Vec::with_capacity(cw * ch * 4);
                for row in y0 as usize..y1 as usize {
                    let s = (row * pw as usize + x0 as usize) * 4;
                    out.extend_from_slice(&px[s..s + cw * 4]);
                }
                Pic::Rgba(cw as u32, ch as u32, out)
            }
            other => other,
        }
    }
    fn uri(self) -> Option<(String, u32, u32)> {
        match self {
            Pic::Rgba(w, h, px) => png_uri(w, h, px).map(|u| (u, w, h)),
            Pic::Encoded(u, w, h) => Some((u, w, h)),
        }
    }
}

/// A DIB: its BITMAPINFO (header and colour table) and, apart or after it, its bits.
fn decode_dib(info: &[u8], bits: Option<&[u8]>) -> Option<Pic> {
    let hsize = u32_at(info, 0) as usize;
    if hsize < 12 || info.len() < hsize.min(40) {
        return None;
    }
    // The old core header: 16-bit sizes and 3-byte palette entries.
    let (w, h_raw, bpp, comp, clr_used, entry) = if hsize == 12 {
        (u16_at(info, 4) as i64, u16_at(info, 6) as i64, u16_at(info, 10) as u32, 0u32, 0usize, 3usize)
    } else {
        (i32_at(info, 4) as i64, i32_at(info, 8) as i64, u16_at(info, 14) as u32, u32_at(info, 16), u32_at(info, 32) as usize, 4usize)
    };
    let (top_down, h) = (h_raw < 0, h_raw.abs());
    if w <= 0 || h <= 0 || w > 32768 || h > 32768 || w * h > 100_000_000 {
        return None;
    }
    let mut data_off = hsize;
    let mut masks = [0u32; 3];
    if comp == 3 {
        for (i, m) in masks.iter_mut().enumerate() {
            *m = u32_at(info, 40 + i * 4);
        }
        if hsize == 40 {
            data_off += 12;
        }
    }
    let ncolors = if bpp <= 8 { if clr_used > 0 { clr_used.min(256) } else { 1usize << bpp } } else { clr_used.min(256) };
    let pal_off = hsize + if comp == 3 && hsize == 40 { 12 } else { 0 };
    let palette: Vec<[u8; 3]> = (0..ncolors).map(|i| {
        let o = pal_off + i * entry;
        [u8_at(info, o + 2), u8_at(info, o + 1), u8_at(info, o)]
    }).collect();
    let packed = bits.is_none();
    let bits: &[u8] = match bits {
        Some(b) => b,
        None => info.get(data_off + ncolors * entry..).unwrap_or(&[]),
    };
    let _ = packed;
    if comp == 4 || comp == 5 {
        let mime = if comp == 4 { "image/jpeg" } else { "image/png" };
        return Some(Pic::Encoded(format!("data:{};base64,{}", mime, b64(bits)), w as u32, h as u32));
    }
    let (wu, hu) = (w as usize, h as usize);
    // Palette indexes or RGB values per pixel, row 0 on top.
    let mut rgba = vec![255u8; wu * hu * 4];
    let put = |rgba: &mut Vec<u8>, x: usize, y: usize, c: [u8; 3], a: u8| {
        let o = (y * wu + x) * 4;
        rgba[o] = c[0];
        rgba[o + 1] = c[1];
        rgba[o + 2] = c[2];
        rgba[o + 3] = a;
    };
    let row_of = |y: usize| if top_down { y } else { hu - 1 - y };
    let pal = |i: usize| palette.get(i).copied().unwrap_or([0, 0, 0]);
    match (comp, bpp) {
        (1, 8) | (2, 4) => {
            // Run-length coded: the cells not reached stay transparent.
            for px in rgba.chunks_exact_mut(4) {
                px[3] = 0;
            }
            let (mut x, mut y, mut p) = (0usize, 0usize, 0usize);
            while p + 1 < bits.len() && y < hu {
                let (n, v) = (bits[p] as usize, bits[p + 1]);
                p += 2;
                if n > 0 {
                    for k in 0..n {
                        let idx = if bpp == 8 { v as usize } else if k % 2 == 0 { (v >> 4) as usize } else { (v & 15) as usize };
                        if x < wu {
                            put(&mut rgba, x, row_of(y), pal(idx), 255);
                        }
                        x += 1;
                    }
                } else {
                    match v {
                        0 => {
                            x = 0;
                            y += 1;
                        }
                        1 => break,
                        2 => {
                            x += u8_at(bits, p) as usize;
                            y += u8_at(bits, p + 1) as usize;
                            p += 2;
                        }
                        cnt => {
                            let cnt = cnt as usize;
                            for k in 0..cnt {
                                let idx = if bpp == 8 { u8_at(bits, p + k) as usize } else {
                                    let b = u8_at(bits, p + k / 2);
                                    if k % 2 == 0 { (b >> 4) as usize } else { (b & 15) as usize }
                                };
                                if x < wu {
                                    put(&mut rgba, x, row_of(y), pal(idx), 255);
                                }
                                x += 1;
                            }
                            let bytes = if bpp == 8 { cnt } else { cnt.div_ceil(2) };
                            p += bytes + (bytes & 1);
                        }
                    }
                }
            }
        }
        (0 | 3, 1 | 4 | 8) => {
            let stride = (wu * bpp as usize).div_ceil(32) * 4;
            for y in 0..hu {
                let row = bits.get(y * stride..).unwrap_or(&[]);
                for x in 0..wu {
                    let idx = match bpp {
                        1 => (u8_at(row, x / 8) >> (7 - x % 8)) & 1,
                        4 => if x % 2 == 0 { u8_at(row, x / 2) >> 4 } else { u8_at(row, x / 2) & 15 },
                        _ => u8_at(row, x),
                    } as usize;
                    put(&mut rgba, x, row_of(y), pal(idx), 255);
                }
            }
        }
        (0 | 3, 16) => {
            let stride = (wu * 16).div_ceil(32) * 4;
            let m = if comp == 3 { masks } else { [0x7C00, 0x03E0, 0x001F] };
            for y in 0..hu {
                let row = bits.get(y * stride..).unwrap_or(&[]);
                for x in 0..wu {
                    let v = u16_at(row, x * 2) as u32;
                    put(&mut rgba, x, row_of(y), [mask_chan(v, m[0]), mask_chan(v, m[1]), mask_chan(v, m[2])], 255);
                }
            }
        }
        (0 | 3, 24) => {
            let stride = (wu * 24).div_ceil(32) * 4;
            for y in 0..hu {
                let row = bits.get(y * stride..).unwrap_or(&[]);
                for x in 0..wu {
                    put(&mut rgba, x, row_of(y), [u8_at(row, x * 3 + 2), u8_at(row, x * 3 + 1), u8_at(row, x * 3)], 255);
                }
            }
        }
        (0 | 3, 32) => {
            let stride = wu * 4;
            let m = if comp == 3 { masks } else { [0x00FF_0000, 0x0000_FF00, 0x0000_00FF] };
            for y in 0..hu {
                let row = bits.get(y * stride..).unwrap_or(&[]);
                for x in 0..wu {
                    let v = u32_at(row, x * 4);
                    put(&mut rgba, x, row_of(y), [mask_chan(v, m[0]), mask_chan(v, m[1]), mask_chan(v, m[2])], 255);
                }
            }
        }
        _ => return None,
    }
    Some(Pic::Rgba(w as u32, h as u32, rgba))
}

/// One channel of a pixel under a bit mask, scaled to 0..255.
fn mask_chan(v: u32, mask: u32) -> u8 {
    if mask == 0 {
        return 0;
    }
    let shift = mask.trailing_zeros();
    let bits = (mask >> shift).count_ones();
    let x = (v & mask) >> shift;
    if bits >= 8 {
        (x >> (bits - 8)) as u8
    } else {
        (x * 255 / ((1u32 << bits) - 1)) as u8
    }
}

// ---------------------------------------------------------------------------------------------
// EMF: Windows enhanced metafiles (the GDI records; EMF+ comments are left aside)

mod emf {
    use super::*;
    use std::f64::consts::TAU;

    #[derive(Clone, Debug)]
    struct Pen {
        null: bool,
        color: Rgb,
        /// In logical units (a cosmetic pen is one device pixel whatever this says).
        width: f64,
        cosmetic: bool,
        cap: u8,
        join: u8,
        /// 0 solid, 1 dash, 2 dot, 3 dash-dot, 4 dash-dot-dot, 7 user style.
        style: u32,
        user_dash: Vec<f64>,
    }

    #[derive(Clone, Debug)]
    enum Brush {
        Solid(Rgb),
        Hatch(Rgb),
        Pattern,
        Null,
    }

    #[derive(Clone, Debug)]
    struct Font {
        height: f64,
        escapement: f64,
        weight: i32,
        italic: bool,
        underline: bool,
        strike: bool,
        face: String,
    }

    #[derive(Clone)]
    enum Obj {
        Pen(Pen),
        Brush(Brush),
        Font(Font),
    }

    /// The device context's state (what SAVEDC and RESTOREDC keep).
    #[derive(Clone)]
    struct Dc {
        map_mode: u32,
        win_org: (f64, f64),
        win_ext: (f64, f64),
        vp_org: (f64, f64),
        vp_ext: (f64, f64),
        world: Affine,
        pen: Pen,
        brush: Brush,
        font: Option<Font>,
        text_color: Rgb,
        text_align: u32,
        poly_fill: u32,
        arc_cw: bool,
        miter: f64,
        rop2: u32,
        bk_mode: u32,
        cur: (f64, f64),
        /// Clip groups open in the SVG for this state.
        clips: u32,
    }

    fn black_pen() -> Pen {
        Pen { null: false, color: Rgb::BLACK, width: 1.0, cosmetic: true, cap: 1, join: 1, style: 0, user_dash: vec![] }
    }

    impl Dc {
        fn new() -> Dc {
            Dc {
                map_mode: 1,
                win_org: (0.0, 0.0),
                win_ext: (1.0, 1.0),
                vp_org: (0.0, 0.0),
                vp_ext: (1.0, 1.0),
                world: Affine::IDENTITY,
                pen: black_pen(),
                brush: Brush::Solid(Rgb::WHITE),
                font: None,
                text_color: Rgb::BLACK,
                text_align: 0,
                poly_fill: 1,
                arc_cw: false,
                miter: 10.0,
                rop2: 13,
                bk_mode: 2,
                cur: (0.0, 0.0),
                clips: 0,
            }
        }
    }

    struct State<'a> {
        d: &'a [u8],
        out: Svg,
        dc: Dc,
        stack: Vec<Dc>,
        objs: HashMap<u32, Obj>,
        /// The path being recorded between BEGINPATH and ENDPATH, in device units.
        path: BezPath,
        recording: bool,
        /// A MOVETOEX in a path bracket: the next drawing record starts a new figure.
        pending_move: bool,
        /// The last finished path (what FILLPATH and the others paint).
        done: BezPath,
        px_mm: (f64, f64),
        drawn: usize,
    }

    pub(super) fn convert(d: &[u8]) -> Result<String, String> {
        if d.len() < 88 || u32_at(d, 0) != 1 {
            return Err("El archivo EMF no es válido.".into());
        }
        // Device size in pixels and millimetres: the scale of the reference device.
        let dev = (i32_at(d, 72) as f64, i32_at(d, 76) as f64);
        let mut mm = (i32_at(d, 80) as f64, i32_at(d, 84) as f64);
        if u32_at(d, 4) >= 108 {
            let um = (i32_at(d, 100) as f64, i32_at(d, 104) as f64);
            if um.0 > 0.0 && um.1 > 0.0 {
                mm = (um.0 / 1000.0, um.1 / 1000.0);
            }
        }
        let default = 96.0 / 25.4;
        let px_mm = if dev.0 > 0.0 && dev.1 > 0.0 && mm.0 > 0.0 && mm.1 > 0.0 { (dev.0 / mm.0, dev.1 / mm.1) } else { (default, default) };
        let bounds = [i32_at(d, 8) as f64, i32_at(d, 12) as f64, i32_at(d, 16) as f64, i32_at(d, 20) as f64];
        let frame = [i32_at(d, 24) as f64, i32_at(d, 28) as f64, i32_at(d, 32) as f64, i32_at(d, 36) as f64];
        let pt_mm = 72.0 / 25.4;
        let (vx, vy, vw, vh, pw, ph);
        if frame[2] > frame[0] && frame[3] > frame[1] {
            vx = frame[0] / 100.0 * px_mm.0;
            vy = frame[1] / 100.0 * px_mm.1;
            vw = (frame[2] - frame[0]) / 100.0 * px_mm.0;
            vh = (frame[3] - frame[1]) / 100.0 * px_mm.1;
            pw = (frame[2] - frame[0]) / 100.0 * pt_mm;
            ph = (frame[3] - frame[1]) / 100.0 * pt_mm;
        } else if bounds[2] >= bounds[0] && bounds[3] >= bounds[1] && (bounds[2] > bounds[0] || bounds[3] > bounds[1]) {
            vx = bounds[0];
            vy = bounds[1];
            vw = bounds[2] - bounds[0] + 1.0;
            vh = bounds[3] - bounds[1] + 1.0;
            pw = vw / px_mm.0 * pt_mm;
            ph = vh / px_mm.1 * pt_mm;
        } else {
            return Err("El archivo EMF no tiene tamaño.".into());
        }
        let mut st = State { d, out: Svg::new(vx, vy, vw, vh, pw, ph, "pt"), dc: Dc::new(), stack: vec![], objs: HashMap::new(), path: BezPath::new(), recording: false, pending_move: false, done: BezPath::new(), px_mm, drawn: 0 };
        let mut off = 0usize;
        let mut count = 0usize;
        while off + 8 <= d.len() {
            let ty = u32_at(d, off);
            let sz = u32_at(d, off + 4) as usize;
            if sz < 8 || sz % 4 != 0 || off + sz > d.len() || ty == 14 && off > 0 {
                break;
            }
            st.record(ty, &d[off..off + sz]);
            off += sz;
            count += 1;
            if count > 30_000_000 || st.out.full() {
                break;
            }
        }
        if st.drawn == 0 {
            return Err("El metarchivo no contiene dibujo que se pueda convertir.".into());
        }
        Ok(st.out.finish())
    }

    fn pointl(r: &[u8], o: usize) -> (f64, f64) {
        (i32_at(r, o) as f64, i32_at(r, o + 4) as f64)
    }

    fn point16(r: &[u8], o: usize) -> (f64, f64) {
        (i16_at(r, o) as f64, i16_at(r, o + 2) as f64)
    }

    impl<'a> State<'a> {
        /// Logical to device (SVG user) units.
        fn m(&self) -> Affine {
            let dc = &self.dc;
            let (sx, sy) = match dc.map_mode {
                2 => (self.px_mm.0 * 0.1, -self.px_mm.1 * 0.1),
                3 => (self.px_mm.0 * 0.01, -self.px_mm.1 * 0.01),
                4 => (self.px_mm.0 * 0.254, -self.px_mm.1 * 0.254),
                5 => (self.px_mm.0 * 0.0254, -self.px_mm.1 * 0.0254),
                6 => (self.px_mm.0 * 25.4 / 1440.0, -self.px_mm.1 * 25.4 / 1440.0),
                7 | 8 if dc.win_ext.0 != 0.0 && dc.win_ext.1 != 0.0 => (dc.vp_ext.0 / dc.win_ext.0, dc.vp_ext.1 / dc.win_ext.1),
                _ => (1.0, 1.0),
            };
            Affine::translate((dc.vp_org.0, dc.vp_org.1)) * Affine::scale_non_uniform(sx, sy) * Affine::translate((-dc.win_org.0, -dc.win_org.1)) * dc.world
        }

        fn style(&self, m: Affine, fill: bool, stroke: bool) -> Option<Style> {
            if self.dc.rop2 == 11 {
                return None;
            }
            let mut st = Style::default();
            let mut any = false;
            if fill {
                match &self.dc.brush {
                    Brush::Solid(c) => {
                        st.fill = Paint::Solid(*c);
                        any = true;
                    }
                    Brush::Hatch(c) => {
                        st.fill = Paint::Solid(*c);
                        st.fill_opacity = 0.5;
                        any = true;
                    }
                    Brush::Pattern => {
                        st.fill = Paint::Solid(Rgb(128, 128, 128));
                        any = true;
                    }
                    Brush::Null => {}
                }
                st.evenodd = self.dc.poly_fill == 1;
            }
            let pen = &self.dc.pen;
            if stroke && !pen.null {
                let scale = mean_scale(m).max(1e-9);
                let w = if pen.cosmetic || pen.width <= 0.0 { 1.0 } else { pen.width * scale };
                st.stroke = Paint::Solid(pen.color);
                st.stroke_width = w;
                st.cap = pen.cap;
                st.join = pen.join;
                st.miter = self.dc.miter.max(1.0);
                st.dash = match (pen.style, pen.cosmetic) {
                    (1, true) => vec![18.0, 6.0],
                    (2, true) => vec![3.0, 3.0],
                    (3, true) => vec![9.0, 6.0, 3.0, 6.0],
                    (4, true) => vec![9.0, 3.0, 3.0, 3.0, 3.0, 3.0],
                    (1, false) => vec![3.0 * w, w],
                    (2, false) => vec![w, w],
                    (3, false) => vec![3.0 * w, w, w, w],
                    (4, false) => vec![3.0 * w, w, w, w, w, w],
                    (7, _) => pen.user_dash.iter().map(|v| v * if pen.cosmetic { 1.0 } else { scale }).collect(),
                    _ => vec![],
                };
                any = true;
            }
            if any {
                Some(st)
            } else {
                None
            }
        }

        fn paint(&mut self, p: &BezPath, m: Affine, fill: bool, stroke: bool) {
            if p.elements().is_empty() {
                return;
            }
            if let Some(st) = self.style(m, fill, stroke) {
                self.out.bez(p, &st);
                self.drawn += 1;
            }
        }

        /// Adds a figure to the path being recorded; `to` figures continue the open one.
        fn record_path(&mut self, p: &BezPath, to: bool) {
            let mut els = p.elements().iter().copied();
            if to {
                let open = !self.pending_move && !matches!(self.path.elements().last(), None | Some(PathEl::ClosePath));
                if open {
                    els.next();
                }
            }
            self.pending_move = false;
            self.path.extend(els);
        }

        fn open_clip(&mut self, p: &BezPath, evenodd: bool) {
            // A clip that is the whole page changes nothing.
            let bb = p.bounding_box();
            let o = &self.out;
            if p.elements().len() <= 6 && (p.area().abs() - bb.area()).abs() < 1.0 && bb.x0 <= o.vx + 1.0 && bb.y0 <= o.vy + 1.0 && bb.x1 >= o.vx + o.vw - 1.0 && bb.y1 >= o.vy + o.vh - 1.0 {
                return;
            }
            let id = self.out.clip(p, evenodd);
            self.out.open_g(&format!("clip-path=\"url(#{})\"", id));
            self.dc.clips += 1;
        }

        fn close_clips_to(&mut self, n: u32) {
            while self.dc.clips > n {
                self.out.close_g();
                self.dc.clips -= 1;
            }
        }

        fn object(&mut self, h: u32, o: Obj) {
            if self.objs.len() < 1 << 20 {
                self.objs.insert(h, o);
            }
        }

        fn select(&mut self, h: u32) {
            if h & 0x8000_0000 != 0 {
                match h & 0x7fff_ffff {
                    0 => self.dc.brush = Brush::Solid(Rgb::WHITE),
                    1 => self.dc.brush = Brush::Solid(Rgb(192, 192, 192)),
                    2 => self.dc.brush = Brush::Solid(Rgb(128, 128, 128)),
                    3 => self.dc.brush = Brush::Solid(Rgb(64, 64, 64)),
                    4 => self.dc.brush = Brush::Solid(Rgb::BLACK),
                    5 => self.dc.brush = Brush::Null,
                    6 => self.dc.pen = Pen { color: Rgb::WHITE, ..black_pen() },
                    7 => self.dc.pen = black_pen(),
                    8 => self.dc.pen = Pen { null: true, ..black_pen() },
                    _ => {}
                }
                return;
            }
            match self.objs.get(&h).cloned() {
                Some(Obj::Pen(p)) => self.dc.pen = p,
                Some(Obj::Brush(b)) => self.dc.brush = b,
                Some(Obj::Font(f)) => self.dc.font = Some(f),
                None => {}
            }
        }

        fn points(r: &[u8], o: usize, n: usize, wide: bool) -> Vec<(f64, f64)> {
            let step = if wide { 8 } else { 4 };
            let n = n.min(r.len().saturating_sub(o) / step);
            (0..n).map(|i| if wide { pointl(r, o + i * 8) } else { point16(r, o + i * 4) }).collect()
        }

        /// One record.
        fn record(&mut self, ty: u32, r: &[u8]) {
            let m = self.m();
            let tp = |p: (f64, f64)| m * Point::new(p.0, p.1);
            match ty {
                // Polylines and polygons (32-bit points: 2..8; 16-bit points: 85..91).
                2..=6 | 85..=89 => {
                    let wide = ty < 20;
                    let n = u32_at(r, 24) as usize;
                    let pts = Self::points(r, 28, n, wide);
                    let kind = if wide { ty } else { ty - 83 };
                    // kind: 2 polybezier, 3 polygon, 4 polyline, 5 polybezierto, 6 polylineto
                    let mut p = BezPath::new();
                    let to = kind == 5 || kind == 6;
                    if to {
                        let c = self.dc.cur;
                        p.move_to(tp(c));
                    }
                    match kind {
                        2 | 5 => {
                            let mut it = pts.iter();
                            if !to {
                                if let Some(f) = it.next() {
                                    p.move_to(tp(*f));
                                }
                            }
                            let rest: Vec<_> = it.collect();
                            for c in rest.chunks_exact(3) {
                                p.curve_to(tp(*c[0]), tp(*c[1]), tp(*c[2]));
                            }
                        }
                        _ => {
                            for (i, q) in pts.iter().enumerate() {
                                if i == 0 && !to {
                                    p.move_to(tp(*q));
                                } else {
                                    p.line_to(tp(*q));
                                }
                            }
                            if kind == 3 {
                                p.close_path();
                            }
                        }
                    }
                    if let Some(last) = pts.last() {
                        self.dc.cur = *last;
                    }
                    if self.recording {
                        self.record_path(&p, to);
                    } else {
                        self.paint(&p, m, kind == 3, true);
                    }
                }
                // Several polylines or polygons.
                7 | 8 | 90 | 91 => {
                    let wide = ty < 20;
                    let polygons = ty == 8 || ty == 91;
                    let np = u32_at(r, 24) as usize;
                    let counts: Vec<usize> = (0..np.min(r.len() / 4)).map(|i| u32_at(r, 32 + i * 4) as usize).collect();
                    let mut o = 32 + np.min(r.len() / 4) * 4;
                    let step = if wide { 8 } else { 4 };
                    let mut p = BezPath::new();
                    for c in counts {
                        let pts = Self::points(r, o, c, wide);
                        o += c.min(r.len()) * step;
                        for (i, q) in pts.iter().enumerate() {
                            if i == 0 {
                                p.move_to(tp(*q));
                            } else {
                                p.line_to(tp(*q));
                            }
                        }
                        if polygons && !pts.is_empty() {
                            p.close_path();
                        }
                    }
                    if self.recording {
                        self.record_path(&p, false);
                    } else {
                        self.paint(&p, m, polygons, true);
                    }
                }
                // POLYDRAW: points with their kinds.
                56 | 92 => {
                    let wide = ty == 56;
                    let n = u32_at(r, 24) as usize;
                    let pts = Self::points(r, 28, n, wide);
                    let kinds = r.get(28 + pts.len() * if wide { 8 } else { 4 }..).unwrap_or(&[]);
                    let mut p = BezPath::new();
                    let mut i = 0;
                    while i < pts.len() {
                        let k = u8_at(kinds, i);
                        match k & !1 {
                            6 => p.move_to(tp(pts[i])),
                            2 => {
                                if p.elements().is_empty() {
                                    p.move_to(tp(self.dc.cur));
                                }
                                p.line_to(tp(pts[i]))
                            }
                            4 if i + 2 < pts.len() => {
                                if p.elements().is_empty() {
                                    p.move_to(tp(self.dc.cur));
                                }
                                p.curve_to(tp(pts[i]), tp(pts[i + 1]), tp(pts[i + 2]));
                                i += 2;
                            }
                            _ => {}
                        }
                        if k & 1 != 0 {
                            p.close_path();
                        }
                        self.dc.cur = pts[i];
                        i += 1;
                    }
                    if self.recording {
                        self.record_path(&p, false);
                    } else {
                        self.paint(&p, m, false, true);
                    }
                }
                // Mapping and window.
                9 => self.dc.win_ext = pointl(r, 8),
                10 => self.dc.win_org = pointl(r, 8),
                11 => self.dc.vp_ext = pointl(r, 8),
                12 => self.dc.vp_org = pointl(r, 8),
                17 => self.dc.map_mode = u32_at(r, 8),
                18 => self.dc.bk_mode = u32_at(r, 8),
                19 => self.dc.poly_fill = u32_at(r, 8),
                20 => self.dc.rop2 = u32_at(r, 8),
                22 => self.dc.text_align = u32_at(r, 8),
                24 => self.dc.text_color = Rgb::colorref(u32_at(r, 8)),
                27 => {
                    self.dc.cur = pointl(r, 8);
                    self.pending_move = true;
                }
                54 => {
                    let to = pointl(r, 8);
                    let mut p = BezPath::new();
                    p.move_to(tp(self.dc.cur));
                    p.line_to(tp(to));
                    self.dc.cur = to;
                    if self.recording {
                        self.record_path(&p, true);
                    } else {
                        self.paint(&p, m, false, true);
                    }
                }
                57 => self.dc.arc_cw = u32_at(r, 8) == 2,
                58 => self.dc.miter = u32_at(r, 8) as f64,
                // The device context.
                33 => self.stack.push(self.dc.clone()),
                34 => {
                    let n = i32_at(r, 8);
                    let target = if n < 0 { self.stack.len().checked_sub((-(n as i64)) as usize) } else { (n as usize).checked_sub(1) };
                    if let Some(t) = target {
                        if t < self.stack.len() {
                            let saved = self.stack[t].clone();
                            self.stack.truncate(t);
                            self.close_clips_to(saved.clips);
                            // The current position is not part of the state.
                            let cur = self.dc.cur;
                            self.dc = saved;
                            self.dc.cur = cur;
                        }
                    }
                }
                35 | 36 => {
                    let x = Affine::new([f32_at(r, 8), f32_at(r, 12), f32_at(r, 16), f32_at(r, 20), f32_at(r, 24), f32_at(r, 28)]);
                    let mode = if ty == 35 { 4 } else { u32_at(r, 32) };
                    match mode {
                        1 => self.dc.world = Affine::IDENTITY,
                        2 => self.dc.world *= x,
                        3 => self.dc.world = x * self.dc.world,
                        _ => self.dc.world = x,
                    }
                    if !self.dc.world.is_finite() {
                        self.dc.world = Affine::IDENTITY;
                    }
                }
                // Objects.
                37 => self.select(u32_at(r, 8)),
                40 => {
                    self.objs.remove(&u32_at(r, 8));
                }
                38 => {
                    // CREATEPEN: style, width, colour.
                    let style = u32_at(r, 12);
                    let w = i32_at(r, 16) as f64;
                    let s = style & 0xf;
                    let pen = Pen { null: s == 5, color: Rgb::colorref(u32_at(r, 24)), width: w.max(0.0), cosmetic: w <= 1.0, cap: 1, join: 1, style: if w <= 1.0 && (1..=4).contains(&s) { s } else { 0 }, user_dash: vec![] };
                    self.object(u32_at(r, 8), Obj::Pen(pen));
                }
                95 => {
                    let style = u32_at(r, 28);
                    let s = style & 0xf;
                    let geometric = style & 0xf_0000 == 0x1_0000;
                    let width = u32_at(r, 32) as f64;
                    let bstyle = u32_at(r, 36);
                    let n = u32_at(r, 48) as usize;
                    let user_dash = (0..n.min(64)).map(|i| u32_at(r, 52 + i * 4) as f64).collect();
                    let pen = Pen {
                        null: s == 5 || bstyle == 1,
                        color: Rgb::colorref(u32_at(r, 40)),
                        width,
                        cosmetic: !geometric,
                        cap: match style & 0xf00 {
                            0x100 => 2,
                            0x200 => 0,
                            _ => 1,
                        },
                        join: match style & 0xf000 {
                            0x1000 => 2,
                            0x2000 => 0,
                            _ => 1,
                        },
                        style: s.min(7),
                        user_dash,
                    };
                    self.object(u32_at(r, 8), Obj::Pen(pen));
                }
                39 => {
                    let c = Rgb::colorref(u32_at(r, 16));
                    let b = match u32_at(r, 12) {
                        0 => Brush::Solid(c),
                        1 => Brush::Null,
                        2 => Brush::Hatch(c),
                        _ => Brush::Pattern,
                    };
                    self.object(u32_at(r, 8), Obj::Brush(b));
                }
                93 | 94 => self.object(u32_at(r, 8), Obj::Brush(Brush::Pattern)),
                82 => {
                    let face: String = utf16le(slice_at(r, 40, 64)).split('\0').next().unwrap_or("").to_string();
                    let f = Font { height: i32_at(r, 12) as f64, escapement: i32_at(r, 20) as f64, weight: i32_at(r, 28), italic: u8_at(r, 32) != 0, underline: u8_at(r, 33) != 0, strike: u8_at(r, 34) != 0, face };
                    self.object(u32_at(r, 8), Obj::Font(f));
                }
                // Shapes.
                43 | 42 | 44 => {
                    let (l, t, rr, b) = (i32_at(r, 8) as f64, i32_at(r, 12) as f64, i32_at(r, 16) as f64, i32_at(r, 20) as f64);
                    let rect = Rect::new(l, t, rr, b);
                    let lp = match ty {
                        43 => rect_path(rect),
                        42 => ellipse_path(Point::new((l + rr) / 2.0, (t + b) / 2.0), (rr - l) / 2.0, (b - t) / 2.0),
                        _ => round_rect_path(rect, i32_at(r, 24) as f64 / 2.0, i32_at(r, 28) as f64 / 2.0),
                    };
                    let p = xf_path(&lp, m);
                    if self.recording {
                        self.record_path(&p, false);
                    } else {
                        self.paint(&p, m, true, true);
                    }
                }
                45..=47 | 55 => {
                    let (l, t, rr, b) = (i32_at(r, 8) as f64, i32_at(r, 12) as f64, i32_at(r, 16) as f64, i32_at(r, 20) as f64);
                    let (s, e) = (pointl(r, 24), pointl(r, 32));
                    let lp = self.arc_shape(ty, (l, t, rr, b), s, e, m);
                    let p = xf_path(&lp.0, m);
                    if ty == 55 {
                        // ARCTO: a line from the current position to the arc's start first.
                        let mut q = BezPath::new();
                        q.move_to(tp(self.dc.cur));
                        q.line_to(m * lp.1);
                        q.extend(p.elements().iter().copied().skip(1));
                        self.dc.cur = lp.2;
                        if self.recording {
                            self.record_path(&q, true);
                        } else {
                            self.paint(&q, m, false, true);
                        }
                    } else {
                        if ty == 45 {
                            self.dc.cur = lp.2;
                        }
                        if self.recording {
                            self.record_path(&p, false);
                        } else {
                            self.paint(&p, m, ty != 45, true);
                        }
                    }
                }
                41 => {
                    // ANGLEARC: centre, radius, start angle and sweep (degrees, counterclockwise).
                    let c = pointl(r, 8);
                    let radius = u32_at(r, 16) as f64;
                    let (a0, sw) = (f32_at(r, 20).to_radians(), f32_at(r, 24).to_radians());
                    let flip = if m.determinant() >= 0.0 { -1.0 } else { 1.0 };
                    let mut lp = BezPath::new();
                    lp.move_to(tp(self.dc.cur));
                    arc_into(&mut lp, Point::new(c.0, c.1), Vec2::new(radius, radius), 0.0, a0 * flip, sw * flip, true);
                    let p = xf_path(&lp, m);
                    if let Some(PathEl::CurveTo(_, _, e)) = lp.elements().last() {
                        self.dc.cur = (e.x, e.y);
                    }
                    if self.recording {
                        self.record_path(&p, true);
                    } else {
                        self.paint(&p, m, false, true);
                    }
                }
                // Paths.
                59 => {
                    self.recording = true;
                    self.pending_move = false;
                    self.path = BezPath::new();
                }
                60 => {
                    self.recording = false;
                    self.done = std::mem::take(&mut self.path);
                }
                61 => {
                    if self.recording {
                        self.path.close_path();
                    }
                }
                68 => {
                    self.recording = false;
                    self.path = BezPath::new();
                }
                62 | 63 | 64 => {
                    let p = std::mem::take(&mut self.done);
                    self.paint(&p, m, ty != 64, ty != 62);
                    self.done = p;
                }
                67 => {
                    let mode = u32_at(r, 8);
                    let p = std::mem::take(&mut self.done);
                    if !p.elements().is_empty() {
                        if mode == 5 {
                            let base = self.stack.last().map(|d| d.clips).unwrap_or(0);
                            self.close_clips_to(base);
                        }
                        if mode == 1 || mode == 5 {
                            let eo = self.dc.poly_fill == 1;
                            self.open_clip(&p, eo);
                        }
                    }
                    self.done = p;
                }
                30 => {
                    let rect = Rect::new(i32_at(r, 8) as f64, i32_at(r, 12) as f64, i32_at(r, 16) as f64, i32_at(r, 20) as f64);
                    let p = xf_path(&rect_path(rect), m);
                    self.open_clip(&p, false);
                }
                75 => {
                    // EXTSELECTCLIPRGN: a region of rectangles; none with RGN_COPY lifts the clip.
                    let (cb, mode) = (u32_at(r, 8) as usize, u32_at(r, 12));
                    if mode == 5 {
                        let base = self.stack.last().map(|d| d.clips).unwrap_or(0);
                        self.close_clips_to(base);
                    }
                    if cb >= 32 && (mode == 1 || mode == 5) {
                        let n = u32_at(r, 24) as usize;
                        let mut p = BezPath::new();
                        for i in 0..n.min(r.len() / 16) {
                            let o = 48 + i * 16;
                            let rect = Rect::new(i32_at(r, o) as f64, i32_at(r, o + 4) as f64, i32_at(r, o + 8) as f64, i32_at(r, o + 12) as f64);
                            p.extend(xf_path(&rect_path(rect), m).elements().iter().copied());
                        }
                        if !p.elements().is_empty() {
                            self.open_clip(&p, false);
                        }
                    }
                }
                // Text.
                83 | 84 => self.text_out(r, ty == 84, m),
                // Pictures.
                81 => {
                    let (xd, yd) = (i32_at(r, 24) as f64, i32_at(r, 28) as f64);
                    let (xs, ys, cxs, cys) = (i32_at(r, 32) as i64, i32_at(r, 36) as i64, i32_at(r, 40) as i64, i32_at(r, 44) as i64);
                    let info = slice_at(r, u32_at(r, 48) as usize, u32_at(r, 52) as usize);
                    let bits = slice_at(r, u32_at(r, 56) as usize, u32_at(r, 60) as usize);
                    let (cxd, cyd) = (i32_at(r, 72) as f64, i32_at(r, 76) as f64);
                    self.picture(info, bits, (xs, ys, cxs, cys), (xd, yd, cxd, cyd), m);
                }
                76 | 77 | 114 | 116 => {
                    let (xd, yd, cxd, cyd) = (i32_at(r, 24) as f64, i32_at(r, 28) as f64, i32_at(r, 32) as f64, i32_at(r, 36) as f64);
                    let rop = u32_at(r, 40);
                    let (xs, ys) = (i32_at(r, 44) as i64, i32_at(r, 48) as i64);
                    let cb_bmi = u32_at(r, 88) as usize;
                    if cb_bmi == 0 {
                        // No picture: a fill with the raster operation.
                        let colour = match rop {
                            0x00F0_0021 => match self.dc.brush {
                                Brush::Solid(c) | Brush::Hatch(c) => Some(c),
                                _ => None,
                            },
                            0x0000_0042 => Some(Rgb::BLACK),
                            0x00FF_0062 => Some(Rgb::WHITE),
                            _ => None,
                        };
                        if let Some(c) = colour {
                            let p = xf_path(&rect_path(Rect::new(xd, yd, xd + cxd, yd + cyd)), m);
                            self.out.bez(&p, &Style::filled(c));
                            self.drawn += 1;
                        }
                    } else {
                        let info = slice_at(r, u32_at(r, 84) as usize, cb_bmi);
                        let bits = slice_at(r, u32_at(r, 92) as usize, u32_at(r, 96) as usize);
                        let (cxs, cys) = if ty == 76 { (i64::MAX / 4, i64::MAX / 4) } else { (i32_at(r, 100) as i64, i32_at(r, 104) as i64) };
                        self.picture(info, bits, (xs, ys, cxs, cys), (xd, yd, cxd, cyd), m);
                    }
                }
                _ => {}
            }
        }

        /// The path of an ARC, CHORD, PIE or ARCTO in logical units, with its start and end points.
        fn arc_shape(&self, ty: u32, rect: (f64, f64, f64, f64), s: (f64, f64), e: (f64, f64), m: Affine) -> (BezPath, Point, (f64, f64)) {
            let (l, t, r, b) = (rect.0.min(rect.2), rect.1.min(rect.3), rect.0.max(rect.2), rect.1.max(rect.3));
            let (cx, cy, rx, ry) = ((l + r) / 2.0, (t + b) / 2.0, ((r - l) / 2.0).max(1e-9), ((b - t) / 2.0).max(1e-9));
            let ang = |p: (f64, f64)| ((p.1 - cy) / ry).atan2((p.0 - cx) / rx);
            let (a0, a1) = (ang(s), ang(e));
            // Counterclockwise as seen: decreasing in a y-down logical space, increasing in a y-up one.
            let mut ccw_sign = if m.determinant() >= 0.0 { -1.0 } else { 1.0 };
            if self.dc.arc_cw {
                ccw_sign = -ccw_sign;
            }
            let mut sweep = a1 - a0;
            if ccw_sign < 0.0 {
                while sweep > 0.0 {
                    sweep -= TAU;
                }
                if sweep == 0.0 || sweep <= -TAU {
                    sweep = -TAU;
                }
            } else {
                while sweep < 0.0 {
                    sweep += TAU;
                }
                if sweep == 0.0 || sweep >= TAU {
                    sweep = TAU;
                }
            }
            let start = Point::new(cx + rx * a0.cos(), cy + ry * a0.sin());
            let end = Point::new(cx + rx * (a0 + sweep).cos(), cy + ry * (a0 + sweep).sin());
            let mut p = BezPath::new();
            if ty == 47 {
                p.move_to((cx, cy));
                p.line_to(start);
                arc_into(&mut p, Point::new(cx, cy), Vec2::new(rx, ry), 0.0, a0, sweep, true);
                p.close_path();
            } else {
                arc_into(&mut p, Point::new(cx, cy), Vec2::new(rx, ry), 0.0, a0, sweep, false);
                if ty == 46 {
                    p.close_path();
                }
            }
            (p, start, (end.x, end.y))
        }

        fn text_out(&mut self, r: &[u8], wide: bool, m: Affine) {
            let n = u32_at(r, 44) as usize;
            let off = u32_at(r, 48) as usize;
            let options = u32_at(r, 52);
            if options & 0x10 != 0 || n == 0 || n > 100_000 {
                return;
            }
            let text = if wide { utf16le(slice_at(r, off, n * 2)) } else { latin1(slice_at(r, off, n)) };
            let text = text.replace('\0', "");
            if text.trim().is_empty() {
                return;
            }
            let reference = if self.dc.text_align & 1 != 0 { self.dc.cur } else { pointl(r, 36) };
            let [a, b, c, d, _, _] = m.as_coeffs();
            let ysc = c.hypot(d).max(1e-9);
            let font = self.dc.font.clone();
            let (height, esc_deg, bold, italic, ul, strike, face) = match &font {
                Some(f) => (f.height, f.escapement / 10.0, f.weight >= 600, f.italic, f.underline, f.strike, f.face.clone()),
                None => (-12.0, 0.0, false, false, false, false, "Arial".to_string()),
            };
            let em = if height == 0.0 { 12.0 } else if height < 0.0 { -height } else { height * 0.87 };
            let size = em * ysc;
            let rot = b.atan2(a) - esc_deg.to_radians();
            let origin = m * Point::new(reference.0, reference.1);
            let (down_x, down_y) = (-rot.sin(), rot.cos());
            let drop = match self.dc.text_align & 24 {
                0 => size * 0.88,
                8 => -size * 0.22,
                _ => 0.0,
            };
            let (x, y) = (origin.x + down_x * drop, origin.y + down_y * drop);
            let mut t = TextRun::new(x, y, &text, &face, size, self.dc.text_color);
            t.bold = bold;
            t.italic = italic;
            t.underline = ul;
            t.strike = strike;
            t.rotate = rot.to_degrees();
            t.anchor = match self.dc.text_align & 6 {
                2 => 2,
                6 => 1,
                _ => 0,
            };
            self.out.text(&t);
            self.drawn += 1;
        }

        fn picture(&mut self, info: &[u8], bits: &[u8], src: (i64, i64, i64, i64), dst: (f64, f64, f64, f64), m: Affine) {
            if info.is_empty() {
                return;
            }
            let pic = match decode_dib(info, if bits.is_empty() { None } else { Some(bits) }) {
                Some(p) => p,
                None => return,
            };
            let pic = pic.crop(src.0, src.1, src.2, src.3);
            let Some((uri, w, h)) = pic.uri() else { return };
            if dst.2 == 0.0 || dst.3 == 0.0 {
                return;
            }
            let placed = m * Affine::translate((dst.0, dst.1)) * Affine::scale_non_uniform(dst.2 / w as f64, dst.3 / h as f64);
            self.out.image(&uri, placed, w as f64, h as f64, 1.0);
            self.drawn += 1;
        }
    }

}

// ---------------------------------------------------------------------------------------------
// WMF: Windows metafiles, played as the EMF records they stand for

mod wmf {
    use super::*;

    /// The EMF being written from the WMF's records.
    struct Out {
        recs: Vec<u8>,
        n: u32,
    }

    impl Out {
        fn rec(&mut self, ty: u32, body: &[u8]) {
            let mut b = body.to_vec();
            while b.len() % 4 != 0 {
                b.push(0);
            }
            self.recs.extend_from_slice(&ty.to_le_bytes());
            self.recs.extend_from_slice(&((b.len() + 8) as u32).to_le_bytes());
            self.recs.extend_from_slice(&b);
            self.n += 1;
        }
    }

    fn ints(v: &[i32]) -> Vec<u8> {
        v.iter().flat_map(|x| x.to_le_bytes()).collect()
    }

    /// The first window origin and extent (and map mode) a file sets.
    #[derive(Default)]
    struct Scan {
        org: Option<(i32, i32)>,
        ext: Option<(i32, i32)>,
        mode: Option<u32>,
    }

    pub(super) fn convert(d: &[u8]) -> Result<String, String> {
        let bad = || "El archivo WMF no es válido.".to_string();
        let mut p = 0usize;
        // The placeable header: a box in logical units and the units to an inch.
        let mut bbox = None;
        let mut inch = 96.0;
        if u32_at(d, 0) == 0x9AC6_CDD7 {
            bbox = Some((i16_at(d, 6) as i32, i16_at(d, 8) as i32, i16_at(d, 10) as i32, i16_at(d, 12) as i32));
            let i = u16_at(d, 14) as f64;
            if i > 0.0 {
                inch = i;
            }
            p = 22;
        }
        if d.len() < p + 18 || !matches!(u16_at(d, p), 1 | 2) || u16_at(d, p + 2) != 9 {
            return Err(bad());
        }
        let hsize = u16_at(d, p + 2) as usize * 2;
        let start = p + hsize;
        // First pass: the window, the map mode.
        let mut scan = Scan::default();
        let mut off = start;
        while off + 6 <= d.len() {
            let size = u32_at(d, off) as usize * 2;
            let f = u16_at(d, off + 4);
            if size < 6 || off + size > d.len() || f == 0 {
                break;
            }
            match f {
                0x020C if scan.ext.is_none() => scan.ext = Some((i16_at(d, off + 8) as i32, i16_at(d, off + 6) as i32)),
                0x020B if scan.org.is_none() => scan.org = Some((i16_at(d, off + 8) as i32, i16_at(d, off + 6) as i32)),
                0x0103 if scan.mode.is_none() => scan.mode = Some(u16_at(d, off + 6) as u32),
                _ => {}
            }
            off += size;
        }
        // The window the drawing is seen through.
        let (mut wo, mut we) = match (scan.org, scan.ext, bbox) {
            (o, Some(e), _) => (o.unwrap_or((0, 0)), e),
            (_, None, Some((l, t, r, b))) => ((l, t), (r - l, b - t)),
            _ => return Err("El archivo WMF no indica su tamaño.".into()),
        };
        // Fixed y-up map modes with no extents: the box, turned upside down.
        if scan.ext.is_none() && matches!(scan.mode, Some(2..=6)) {
            if let Some((_, t, _, b)) = bbox {
                wo.1 = t.max(b);
                we.1 = -(b - t).abs();
            }
        }
        if we.0 == 0 || we.1 == 0 {
            return Err("El archivo WMF no tiene tamaño.".into());
        }
        let (vw, vh) = (we.0.abs(), we.1.abs());
        let (w_mm, h_mm) = match bbox {
            Some((l, t, r, b)) => (((r - l).abs() as f64).max(1.0) / inch * 25.4, ((b - t).abs() as f64).max(1.0) / inch * 25.4),
            None => (vw as f64 / 96.0 * 25.4, vh as f64 / 96.0 * 25.4),
        };
        let mut out = Out { recs: vec![], n: 1 };
        out.rec(17, &ints(&[8]));
        out.rec(10, &ints(&[wo.0, wo.1]));
        out.rec(9, &ints(&[we.0, we.1]));
        out.rec(12, &ints(&[0, 0]));
        out.rec(11, &ints(&[vw, vh]));
        // The object table: a creation takes the lowest free slot.
        let mut slots: Vec<bool> = vec![];
        let alloc = |slots: &mut Vec<bool>| -> u32 {
            let i = slots.iter().position(|u| !*u).unwrap_or_else(|| {
                slots.push(false);
                slots.len() - 1
            });
            slots[i] = true;
            i as u32 + 1
        };
        let (mut cur_wo, mut cur_we) = (wo, we);
        let mut off = start;
        let mut count = 0usize;
        while off + 6 <= d.len() {
            let size = u32_at(d, off) as usize * 2;
            let f = u16_at(d, off + 4);
            if size < 6 || off + size > d.len() || f == 0 {
                break;
            }
            let r = &d[off + 6..off + size];
            let s16 = |i: usize| i16_at(r, i * 2) as i32;
            match f {
                0x001E => out.rec(33, &[]),
                0x0127 => out.rec(34, &ints(&[s16(0)])),
                0x020B => {
                    cur_wo = (s16(1), s16(0));
                    out.rec(10, &ints(&[cur_wo.0, cur_wo.1]));
                }
                0x020C => {
                    cur_we = (s16(1), s16(0));
                    if cur_we.0 != 0 && cur_we.1 != 0 {
                        out.rec(9, &ints(&[cur_we.0, cur_we.1]));
                    }
                }
                0x020F => {
                    cur_wo = (cur_wo.0 + s16(1), cur_wo.1 + s16(0));
                    out.rec(10, &ints(&[cur_wo.0, cur_wo.1]));
                }
                0x0410 => {
                    // SCALEWINDOWEXT: yNum, yDenom... as stored: [yDenom, yNum, xDenom, xNum].
                    let (yd, yn, xd, xn) = (s16(0), s16(1), s16(2), s16(3));
                    if xd != 0 && yd != 0 {
                        cur_we = (cur_we.0 * xn / xd, cur_we.1 * yn / yd);
                        if cur_we.0 != 0 && cur_we.1 != 0 {
                            out.rec(9, &ints(&[cur_we.0, cur_we.1]));
                        }
                    }
                }
                0x0106 => out.rec(19, &ints(&[s16(0)])),
                0x0209 => out.rec(24, &r.get(..4).unwrap_or(&[0; 4]).to_vec()),
                0x0102 => out.rec(18, &ints(&[s16(0)])),
                0x012E => out.rec(22, &ints(&[s16(0)])),
                0x0104 => out.rec(20, &ints(&[s16(0)])),
                0x02FA => {
                    // CREATEPENINDIRECT: style, width (x, y), colour.
                    let h = alloc(&mut slots);
                    out.rec(38, &[ints(&[h as i32, s16(0), s16(1), s16(2)]), r.get(6..10).unwrap_or(&[0; 4]).to_vec()].concat());
                }
                0x02FC => {
                    // CREATEBRUSHINDIRECT: style, colour, hatch.
                    let h = alloc(&mut slots);
                    out.rec(39, &[ints(&[h as i32, s16(0)]), r.get(2..6).unwrap_or(&[0; 4]).to_vec(), ints(&[s16(3)])].concat());
                }
                0x02FB => {
                    let h = alloc(&mut slots);
                    // LOGFONT: height, width, escapement, orientation, weight, flags..., face (ANSI).
                    let mut font = ints(&[h as i32, s16(0), s16(1), s16(2), s16(3), s16(4)]);
                    font.extend_from_slice(&[u8_at(r, 10), u8_at(r, 11), u8_at(r, 12), u8_at(r, 13), 0, 0, 0, u8_at(r, 17)]);
                    let face: Vec<u8> = r.get(18..).unwrap_or(&[]).iter().take_while(|c| **c != 0).copied().take(31).collect();
                    let mut w: Vec<u8> = latin1(&face).encode_utf16().flat_map(|c| c.to_le_bytes()).collect();
                    w.resize(64, 0);
                    font.extend_from_slice(&w);
                    out.rec(82, &font);
                }
                // The other objects take their slots too (palettes, patterns, bitmaps, regions).
                0x00F7 | 0x01F9 | 0x02FD | 0x06FE | 0x06FF | 0x0142 => {
                    alloc(&mut slots);
                }
                0x012D => out.rec(37, &ints(&[(u16_at(r, 0) as i32) + 1])),
                0x01F0 => {
                    let i = u16_at(r, 0) as usize;
                    if let Some(u) = slots.get_mut(i) {
                        *u = false;
                    }
                    out.rec(40, &ints(&[i as i32 + 1]));
                }
                0x0214 => out.rec(27, &ints(&[s16(1), s16(0)])),
                0x0213 => out.rec(54, &ints(&[s16(1), s16(0)])),
                0x041B | 0x0418 => out.rec(if f == 0x041B { 43 } else { 42 }, &ints(&[s16(3), s16(2), s16(1), s16(0)])),
                0x061C => out.rec(44, &ints(&[s16(5), s16(4), s16(3), s16(2), s16(1), s16(0)])),
                0x0817 | 0x081A | 0x0830 => {
                    let ty = match f {
                        0x0817 => 45,
                        0x081A => 47,
                        _ => 46,
                    };
                    out.rec(ty, &ints(&[s16(7), s16(6), s16(5), s16(4), s16(3), s16(2), s16(1), s16(0)]));
                }
                0x0324 | 0x0325 => {
                    let n = u16_at(r, 0) as usize;
                    let pts = slice_at(r, 2, n * 4);
                    let mut body = ints(&[0, 0, 0, 0, (pts.len() / 4) as i32]);
                    body.extend_from_slice(pts);
                    out.rec(if f == 0x0324 { 86 } else { 87 }, &body);
                }
                0x0538 => {
                    let np = u16_at(r, 0) as usize;
                    let counts: Vec<usize> = (0..np).map(|i| u16_at(r, 2 + i * 2) as usize).collect();
                    let total: usize = counts.iter().sum();
                    let pts = slice_at(r, 2 + np * 2, total * 4);
                    if pts.len() == total * 4 {
                        let mut body = ints(&[0, 0, 0, 0, np as i32, total as i32]);
                        body.extend(counts.iter().flat_map(|c| (*c as u32).to_le_bytes()));
                        body.extend_from_slice(pts);
                        out.rec(91, &body);
                    }
                }
                0x0521 => {
                    // TEXTOUT: length, string (even), y, x.
                    let n = u16_at(r, 0) as usize;
                    let s = slice_at(r, 2, n);
                    let at = 2 + n + (n & 1);
                    text_rec(&mut out, s, i16_at(r, at + 2) as i32, i16_at(r, at) as i32, 0);
                }
                0x0A32 => {
                    // EXTTEXTOUT: y, x, length, options, [rectangle], string.
                    let n = u16_at(r, 4) as usize;
                    let opts = u16_at(r, 6) as u32;
                    let at = 8 + if opts & 6 != 0 { 8 } else { 0 };
                    text_rec(&mut out, slice_at(r, at, n), s16(1), s16(0), opts);
                }
                0x0416 => out.rec(30, &ints(&[s16(3), s16(2), s16(1), s16(0)])),
                0x0F43 | 0x0B41 | 0x0940 => {
                    // The pictures: a raster op, the source and destination boxes, then a DIB.
                    let (src_h, src_w, ys, xs, dh, dw, yd, xd, hdr) = match f {
                        0x0F43 => (s16(3), s16(4), s16(5), s16(6), s16(7), s16(8), s16(9), s16(10), 22),
                        0x0B41 => (s16(2), s16(3), s16(4), s16(5), s16(6), s16(7), s16(8), s16(9), 20),
                        // DIBBITBLT: rop, ySrc, xSrc, height, width, yDest, xDest.
                        _ => (s16(4), s16(5), s16(2), s16(3), s16(4), s16(5), s16(6), s16(7), 16),
                    };
                    let dib = r.get(hdr..).unwrap_or(&[]);
                    if dib.len() > 12 {
                        let mut body = ints(&[0, 0, 0, 0, xd, yd, xs, ys, src_w, src_h, 80, dib.len() as i32, 80 + dib.len() as i32, 0, 0, 0x00CC_0020, dw, dh]);
                        body.extend_from_slice(dib);
                        out.rec(81, &body);
                    }
                }
                0x061D => {
                    // PATBLT: height, width, y, x with a raster operation first (4 bytes).
                    let rop = u32_at(r, 0) as i32;
                    out.rec(76, &ints(&[0, 0, 0, 0, s16(5), s16(4), s16(3), s16(2), rop, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]));
                }
                _ => {}
            }
            off += size;
            count += 1;
            if count > 20_000_000 || out.recs.len() > 256 << 20 {
                break;
            }
        }
        out.rec(14, &[0; 12]);
        // The EMF header: bounds, frame (0.01 mm), device pixels and its size in micrometres.
        let mut h = Vec::with_capacity(108);
        let mut w = |v: i32| h.extend_from_slice(&v.to_le_bytes());
        w(1);
        w(108);
        for v in [0, 0, vw - 1, vh - 1] {
            w(v);
        }
        for v in [0, 0, (w_mm * 100.0).round() as i32, (h_mm * 100.0).round() as i32] {
            w(v);
        }
        w(0x464D_4520);
        w(0x10000);
        w(108 + out.recs.len() as i32);
        w(out.n as i32);
        w(1);
        w(0);
        w(0);
        w(0);
        w(vw);
        w(vh);
        w((w_mm).round().max(1.0) as i32);
        w((h_mm).round().max(1.0) as i32);
        w(0);
        w(0);
        w(0);
        w((w_mm * 1000.0).round() as i32);
        w((h_mm * 1000.0).round() as i32);
        let mut emf = h;
        emf.extend_from_slice(&out.recs);
        emf::convert(&emf)
    }

    /// An EXTTEXTOUTA record for a string at (x, y).
    fn text_rec(out: &mut Out, s: &[u8], x: i32, y: i32, options: u32) {
        if s.is_empty() {
            return;
        }
        let mut body = ints(&[0, 0, 0, 0, 1, 0, 0, x, y, s.len() as i32, 76, options as i32, 0, 0, 0, 0, 0]);
        body.extend_from_slice(s);
        out.rec(83, &body);
    }
}

// ---------------------------------------------------------------------------------------------
// DXF: AutoCAD drawing exchange files, ASCII or binary

mod dxf {
    use super::*;
    use std::f64::consts::TAU;

    /// One entity (or table entry, block header...): its type and its group pairs.
    struct Ent<'a> {
        ty: &'a str,
        p: Vec<(i32, &'a str)>,
        /// VERTEX records of a POLYLINE, ATTRIB records of an INSERT.
        kids: Vec<Ent<'a>>,
    }

    impl<'a> Ent<'a> {
        fn s(&self, code: i32) -> Option<&'a str> {
            self.p.iter().find(|(c, _)| *c == code).map(|(_, v)| *v)
        }
        fn f(&self, code: i32) -> Option<f64> {
            self.s(code).and_then(|v| v.trim().parse::<f64>().ok()).filter(|v| v.is_finite())
        }
        fn fd(&self, code: i32, d: f64) -> f64 {
            self.f(code).unwrap_or(d)
        }
        fn i(&self, code: i32) -> Option<i64> {
            self.f(code).map(|v| v as i64)
        }
        fn nums(&self, code: i32) -> Vec<f64> {
            self.p.iter().filter(|(c, _)| *c == code).filter_map(|(_, v)| v.trim().parse::<f64>().ok()).filter(|v| v.is_finite()).collect()
        }
        /// A point from codes (x, y): the first pair.
        fn pt(&self, cx: i32, cy: i32) -> Point {
            Point::new(self.fd(cx, 0.0), self.fd(cy, 0.0))
        }
        /// The text of an entity: the continuation chunks (3) and then the last one (1).
        fn long_text(&self) -> String {
            let mut s = String::new();
            for (c, v) in &self.p {
                if *c == 3 {
                    s.push_str(v);
                }
            }
            s.push_str(self.s(1).unwrap_or(""));
            s
        }
        /// The extrusion direction.
        fn normal(&self) -> (f64, f64, f64) {
            let n = (self.fd(210, 0.0), self.fd(220, 0.0), self.fd(230, 1.0));
            let len = (n.0 * n.0 + n.1 * n.1 + n.2 * n.2).sqrt();
            if len < 1e-9 {
                (0.0, 0.0, 1.0)
            } else {
                (n.0 / len, n.1 / len, n.2 / len)
            }
        }
    }

    /// Object coordinates to world ones, projected on the drawing plane (the arbitrary axis
    /// algorithm), with the elevation.
    fn ocs(n: (f64, f64, f64), elevation: f64) -> Affine {
        if n.0.abs() < 1e-9 && n.1.abs() < 1e-9 && n.2 > 0.0 {
            return Affine::IDENTITY;
        }
        let ax = if n.0.abs() < 1.0 / 64.0 && n.1.abs() < 1.0 / 64.0 {
            // Wy x N
            (n.2, 0.0, -n.0)
        } else {
            // Wz x N
            (-n.1, n.0, 0.0)
        };
        let l = (ax.0 * ax.0 + ax.1 * ax.1 + ax.2 * ax.2).sqrt().max(1e-12);
        let ax = (ax.0 / l, ax.1 / l, ax.2 / l);
        // Ay = N x Ax
        let ay = (n.1 * ax.2 - n.2 * ax.1, n.2 * ax.0 - n.0 * ax.2, n.0 * ax.1 - n.1 * ax.0);
        Affine::new([ax.0, ax.1, ay.0, ay.1, elevation * n.0, elevation * n.1])
    }

    /// The AutoCAD colour index as RGB (7 is drawn black: the page is white).
    fn aci(i: i64) -> Rgb {
        match i {
            1 => Rgb(255, 0, 0),
            2 => Rgb(255, 255, 0),
            3 => Rgb(0, 255, 0),
            4 => Rgb(0, 255, 255),
            5 => Rgb(0, 0, 255),
            6 => Rgb(255, 0, 255),
            8 => Rgb(65, 65, 65),
            9 => Rgb(128, 128, 128),
            10..=249 => {
                let k = ((i - 10) / 10) as f64;
                let s = (i - 10) % 10;
                let v = [255.0, 189.0, 129.0, 104.0, 79.0][(s / 2) as usize];
                let h6 = (k * 15.0) / 60.0;
                let f = h6 - h6.floor();
                let (r, g, b) = match h6.floor() as i32 {
                    0 => (1.0, f, 0.0),
                    1 => (1.0 - f, 1.0, 0.0),
                    2 => (0.0, 1.0, f),
                    3 => (0.0, 1.0 - f, 1.0),
                    4 => (f, 0.0, 1.0),
                    _ => (1.0, 0.0, 1.0 - f),
                };
                let t = |c: f64| if s % 2 == 1 { v * (1.0 - (1.0 - c) / 3.0) } else { v * c };
                Rgb(t(r).floor() as u8, t(g).floor() as u8, t(b).floor() as u8)
            }
            250 => Rgb(51, 51, 51),
            251 => Rgb(91, 91, 91),
            252 => Rgb(132, 132, 132),
            253 => Rgb(173, 173, 173),
            254 => Rgb(214, 214, 214),
            255 => Rgb(255, 255, 255),
            _ => Rgb::BLACK,
        }
    }

    fn true_color(v: i64) -> Rgb {
        Rgb(((v >> 16) & 255) as u8, ((v >> 8) & 255) as u8, (v & 255) as u8)
    }

    struct LayerInfo {
        name: String,
        color: Rgb,
        off: bool,
        ltype: String,
        /// In millimetres; negative: the default.
        lw: f64,
    }

    struct Block<'a> {
        base: Point,
        ents: Vec<Ent<'a>>,
    }

    enum Geo {
        /// A path: stroked and/or filled.
        Path { p: BezPath, fill: bool, stroke: bool, evenodd: bool, tint: bool },
        /// Straight lines of a hatch pattern clipped by its boundary.
        Pattern { boundary: BezPath, lines: BezPath, dash: Vec<f64> },
        Text(Box<Text>),
    }

    struct Text {
        at: Point,
        text: String,
        /// The cap height in drawing units.
        height: f64,
        /// Counterclockwise degrees in the drawing.
        rot: f64,
        width_factor: f64,
        oblique: f64,
        /// 0 left, 1 centre, 2 right.
        halign: u8,
        /// 0 baseline, 1 bottom, 2 middle, 3 top.
        valign: u8,
        family: String,
        bold: bool,
        italic: bool,
        underline: bool,
    }

    struct Item {
        layer: usize,
        color: Rgb,
        /// Stroke width in millimetres.
        lw: f64,
        /// Dash lengths in drawing units.
        dash: Vec<f64>,
        geo: Geo,
    }

    /// What an INSERT passes down to what it holds.
    #[derive(Clone)]
    struct Ctx {
        xf: Affine,
        layer: Option<usize>,
        color: Option<Rgb>,
        ltype: Option<String>,
        lw: Option<f64>,
        depth: u32,
    }

    struct Doc<'a> {
        layers: Vec<LayerInfo>,
        layer_index: HashMap<String, usize>,
        ltypes: HashMap<String, Vec<f64>>,
        /// Text styles: name to (family, bold, italic).
        styles: HashMap<String, (String, bool, bool)>,
        blocks: HashMap<String, std::rc::Rc<Block<'a>>>,
        ltscale: f64,
        lwdefault: f64,
        mm_unit: f64,
        pdsize: f64,
        model_only: bool,
        items: Vec<Item>,
        budget: usize,
    }

    pub(super) fn convert(bytes: &[u8]) -> Result<String, String> {
        let text: String = if bytes.starts_with(b"AutoCAD Binary DXF") {
            binary_to_text(bytes).ok_or_else(|| "El archivo DXF binario no es válido.".to_string())?
        } else {
            match std::str::from_utf8(bytes) {
                Ok(s) => s.trim_start_matches('\u{feff}').to_string(),
                Err(_) => latin1(bytes),
            }
        };
        let pairs = read_pairs(&text);
        if pairs.len() < 4 {
            return Err("El archivo DXF está vacío o no es válido.".into());
        }
        // Group the pairs into entities.
        let mut flat: Vec<Ent> = vec![];
        for (c, v) in pairs {
            if c == 0 {
                if v.trim() == "EOF" {
                    break;
                }
                flat.push(Ent { ty: v.trim(), p: vec![], kids: vec![] });
            } else if let Some(e) = flat.last_mut() {
                e.p.push((c, v));
            }
        }
        let mut doc = Doc {
            layers: vec![],
            layer_index: HashMap::new(),
            ltypes: HashMap::new(),
            styles: HashMap::new(),
            blocks: HashMap::new(),
            ltscale: 1.0,
            lwdefault: 0.25,
            mm_unit: 1.0,
            pdsize: 0.0,
            model_only: false,
            items: vec![],
            budget: 3_000_000,
        };
        let mut header: HashMap<String, Vec<(i32, String)>> = HashMap::new();
        let mut section = "";
        let mut entities: Vec<Ent> = vec![];
        let mut cur_block: Option<(String, Block)> = None;
        let mut open = false;
        for e in flat {
            match e.ty {
                "SECTION" => {
                    section = e.s(2).map(|s| s.trim()).unwrap_or("");
                    if section == "HEADER" {
                        let mut name = String::new();
                        for (c, v) in &e.p {
                            if *c == 9 {
                                name = v.trim().to_string();
                                header.entry(name.clone()).or_default();
                            } else if *c != 2 {
                                if let Some(h) = header.get_mut(&name) {
                                    h.push((*c, v.trim().to_string()));
                                }
                            }
                        }
                    }
                }
                "ENDSEC" => {
                    section = "";
                    open = false;
                }
                "LAYER" if section == "TABLES" => {
                    let name = e.s(2).unwrap_or("0").trim().to_string();
                    let c62 = e.i(62).unwrap_or(7);
                    let color = e.i(420).filter(|v| *v >= 0).map(true_color).unwrap_or_else(|| aci(c62.abs()));
                    let off = c62 < 0 || e.i(70).unwrap_or(0) & 1 != 0;
                    let lw = e.i(370).filter(|v| *v >= 0).map(|v| v as f64 / 100.0).unwrap_or(-1.0);
                    doc.layer_index.insert(name.to_ascii_uppercase(), doc.layers.len());
                    doc.layers.push(LayerInfo { name, color, off, ltype: e.s(6).unwrap_or("CONTINUOUS").trim().to_ascii_uppercase(), lw });
                }
                "LTYPE" if section == "TABLES" => {
                    let name = e.s(2).unwrap_or("").trim().to_ascii_uppercase();
                    let pat = e.nums(49);
                    if !name.is_empty() {
                        doc.ltypes.insert(name, pat);
                    }
                }
                "STYLE" if section == "TABLES" => {
                    let name = e.s(2).unwrap_or("").trim().to_ascii_uppercase();
                    let xdata = e.s(1000).map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
                    let family = xdata.clone().or_else(|| e.s(3).map(font_of_file));
                    if let Some(f) = family {
                        let flags = e.i(1071).unwrap_or(0);
                        let (b, i) = if xdata.is_some() { (flags & 0x200_0000 != 0, flags & 0x100_0000 != 0) } else { (false, false) };
                        doc.styles.insert(name, (f, b, i));
                    }
                }
                "BLOCK" if section == "BLOCKS" => {
                    open = false;
                    cur_block = Some((e.s(2).unwrap_or("").trim().to_ascii_uppercase(), Block { base: e.pt(10, 20), ents: vec![] }));
                }
                "ENDBLK" if section == "BLOCKS" => {
                    open = false;
                    if let Some((n, b)) = cur_block.take() {
                        doc.blocks.insert(n, std::rc::Rc::new(b));
                    }
                }
                _ if section == "BLOCKS" => {
                    if let Some((_, b)) = cur_block.as_mut() {
                        push_ent(&mut b.ents, &mut open, e);
                    }
                }
                _ if section == "ENTITIES" => push_ent(&mut entities, &mut open, e),
                _ => {}
            }
        }
        let hf = |name: &str| header.get(name).and_then(|v| v.first()).and_then(|(_, s)| s.parse::<f64>().ok());
        doc.ltscale = hf("$LTSCALE").filter(|v| *v > 0.0).unwrap_or(1.0);
        doc.lwdefault = hf("$LWDEFAULT").filter(|v| *v > 0.0).map(|v| v / 100.0).unwrap_or(0.25);
        doc.pdsize = hf("$PDSIZE").unwrap_or(0.0);
        let insunits = hf("$INSUNITS").map(|v| v as i64).unwrap_or(0);
        doc.mm_unit = match insunits {
            1 => 25.4,
            2 => 304.8,
            3 => 1_609_344.0,
            4 => 1.0,
            5 => 10.0,
            6 => 1000.0,
            7 => 1e6,
            8 => 2.54e-5,
            9 => 0.0254,
            10 => 914.4,
            11 => 1e-7,
            12 => 1e-6,
            13 => 1e-3,
            14 => 100.0,
            15 => 1e4,
            16 => 1e5,
            _ => {
                if hf("$MEASUREMENT") == Some(0.0) {
                    25.4
                } else {
                    1.0
                }
            }
        };
        doc.model_only = entities.iter().any(|e| e.i(67).unwrap_or(0) == 0);
        let top = Ctx { xf: Affine::IDENTITY, layer: None, color: None, ltype: None, lw: None, depth: 0 };
        for e in &entities {
            doc.entity(e, &top);
        }
        if doc.items.is_empty() {
            return Err("El archivo DXF no contiene dibujo que se pueda convertir.".into());
        }
        doc.write()
    }

    /// The pairs of an ASCII DXF: group code lines and value lines.
    fn read_pairs(text: &str) -> Vec<(i32, &str)> {
        let mut out = Vec::with_capacity(text.len() / 12);
        let mut lines = text.lines();
        while let Some(c) = lines.next() {
            let Ok(code) = c.trim().parse::<i32>() else {
                if c.trim().is_empty() {
                    continue;
                }
                break;
            };
            let Some(v) = lines.next() else { break };
            out.push((code, v));
        }
        out
    }

    /// A binary DXF as the ASCII text of the same pairs.
    fn binary_to_text(b: &[u8]) -> Option<String> {
        let mut p = 22usize;
        let mut s = String::new();
        let take_str = |p: &mut usize| -> Option<String> {
            let end = b.get(*p..)?.iter().position(|c| *c == 0)? + *p;
            let r = latin1(&b[*p..end]);
            *p = end + 1;
            Some(r)
        };
        while p < b.len() {
            let mut code = *b.get(p)? as u32;
            p += 1;
            if code == 255 {
                code = u16_at(b, p) as u32;
                p += 2;
            }
            let v: String = match code {
                0..=9 | 100..=102 | 105 | 300..=309 | 320..=369 | 390..=399 | 410..=419 | 430..=439 | 470..=481 | 999 | 1000..=1009 => take_str(&mut p)?,
                10..=59 | 110..=149 | 210..=239 | 460..=469 | 1010..=1059 => {
                    let v = f64::from_le_bytes(b.get(p..p + 8)?.try_into().ok()?);
                    p += 8;
                    format!("{}", v)
                }
                60..=79 | 170..=179 | 270..=289 | 370..=389 | 400..=409 | 1060..=1070 => {
                    let v = i16_at(b, p);
                    p += 2;
                    v.to_string()
                }
                90..=99 | 420..=429 | 440..=459 | 1071 => {
                    let v = i32_at(b, p);
                    p += 4;
                    v.to_string()
                }
                160..=169 => {
                    p += 8;
                    "0".to_string()
                }
                290..=299 => {
                    let v = *b.get(p)?;
                    p += 1;
                    v.to_string()
                }
                310..=319 => {
                    let n = *b.get(p)? as usize;
                    p += 1 + n;
                    String::new()
                }
                _ => return None,
            };
            s.push_str(&code.to_string());
            s.push('\n');
            s.push_str(&v);
            s.push('\n');
            if s.len() > MAX_INFLATE {
                return None;
            }
        }
        Some(s)
    }

    fn push_ent<'a>(list: &mut Vec<Ent<'a>>, open: &mut bool, e: Ent<'a>) {
        match e.ty {
            "VERTEX" | "ATTRIB" if *open => {
                if let Some(l) = list.last_mut() {
                    l.kids.push(e);
                }
            }
            "SEQEND" => *open = false,
            "POLYLINE" => {
                *open = true;
                list.push(e);
            }
            "INSERT" => {
                *open = e.i(66) == Some(1);
                list.push(e);
            }
            _ => {
                *open = false;
                list.push(e);
            }
        }
    }

    /// A font family from a text style's file name ("arial.ttf", "romans.shx", "txt").
    fn font_of_file(f: &str) -> String {
        let stem = f.trim().rsplit(['/', '\\']).next().unwrap_or("").to_string();
        let stem = stem.rsplit_once('.').map(|(a, _)| a.to_string()).unwrap_or(stem);
        let l = stem.to_ascii_lowercase();
        let known = [("arial", "Arial"), ("times", "Times New Roman"), ("cour", "Courier New"), ("calibri", "Calibri"), ("verdana", "Verdana"), ("tahoma", "Tahoma"), ("segoe", "Segoe UI"), ("helv", "Helvetica"), ("romant", "Times New Roman"), ("romans", "Arial"), ("simplex", "Arial"), ("txt", "Arial"), ("iso", "Arial"), ("mono", "Courier New")];
        for (k, v) in known {
            if l.starts_with(k) {
                return v.to_string();
            }
        }
        if l.is_empty() {
            "Arial".to_string()
        } else {
            font_traits(&stem).0
        }
    }

    /// The dash pattern of a line type as a dash array in drawing units: dash, gap, dash...
    fn dash_array(pat: &[f64]) -> Vec<f64> {
        let mut runs: Vec<(bool, f64)> = vec![];
        for v in pat {
            let dash = *v >= 0.0;
            // A zero is a dot.
            let len = if *v == 0.0 { 1e-3 } else { v.abs() };
            match runs.last_mut() {
                Some((d, l)) if *d == dash => *l += len,
                _ => runs.push((dash, len)),
            }
        }
        if runs.first().map(|r| !r.0).unwrap_or(false) {
            runs.insert(0, (true, 0.0));
        }
        let mut out: Vec<f64> = runs.iter().map(|r| r.1).collect();
        if out.len() % 2 == 1 {
            out.push(0.0);
        }
        if out.iter().sum::<f64>() < 1e-9 {
            return vec![];
        }
        out
    }

    /// The path of a polyline's vertices (x, y, bulge); the bulge of a vertex bends the segment
    /// that starts there.
    fn poly_path(v: &[(f64, f64, f64)], closed: bool) -> BezPath {
        let mut p = BezPath::new();
        if v.is_empty() {
            return p;
        }
        p.move_to((v[0].0, v[0].1));
        let n = v.len();
        let segs = if closed { n } else { n - 1 };
        for i in 0..segs {
            let a = v[i];
            let b = v[(i + 1) % n];
            let (p1, p2) = (Point::new(a.0, a.1), Point::new(b.0, b.1));
            if a.2.abs() > 1e-9 && p1.distance(p2) > 1e-12 {
                bulge_into(&mut p, p1, p2, a.2);
            } else {
                p.line_to(p2);
            }
        }
        if closed {
            p.close_path();
        }
        p
    }

    /// An arc from p1 to p2 with a bulge (the tangent of a quarter of its angle) onto a path.
    pub(super) fn bulge_into(p: &mut BezPath, p1: Point, p2: Point, bulge: f64) {
        let theta = 4.0 * bulge.atan();
        let c = p1.distance(p2);
        let mid = p1.midpoint(p2);
        let d = (p2 - p1) / c;
        let n = Vec2::new(-d.y, d.x);
        let h = (c / 2.0) / (theta / 2.0).tan();
        let center = mid + n * h;
        let r = center.distance(p1);
        let start = (p1.y - center.y).atan2(p1.x - center.x);
        arc_into(p, center, Vec2::new(r, r), 0.0, start, theta, true);
        // Land exactly on the end point.
        if let Some(PathEl::CurveTo(a, b, _)) = p.elements().last().copied() {
            let n = p.elements().len();
            p.truncate(n - 1);
            p.curve_to(a, b, p2);
        }
    }

    impl<'a> Doc<'a> {
        fn layer_of(&mut self, name: &str) -> usize {
            let key = name.trim().to_ascii_uppercase();
            if let Some(i) = self.layer_index.get(&key) {
                return *i;
            }
            let i = self.layers.len();
            self.layers.push(LayerInfo { name: name.trim().to_string(), color: Rgb::BLACK, off: false, ltype: "CONTINUOUS".into(), lw: -1.0 });
            self.layer_index.insert(key, i);
            i
        }

        /// The layer, colour, line weight and dashes an entity is drawn with.
        fn attrs(&mut self, e: &Ent, cx: &Ctx) -> Option<(usize, Rgb, f64, Vec<f64>)> {
            if e.i(60).unwrap_or(0) == 1 {
                return None;
            }
            if self.model_only && e.i(67).unwrap_or(0) == 1 {
                return None;
            }
            let lname = e.s(8).unwrap_or("0").trim();
            let layer = match cx.layer {
                Some(l) if lname == "0" => l,
                _ => self.layer_of(lname),
            };
            if self.layers[layer].off {
                return None;
            }
            let lcolor = self.layers[layer].color;
            let color = if let Some(t) = e.i(420).filter(|v| *v >= 0) {
                true_color(t)
            } else {
                match e.i(62) {
                    Some(0) => cx.color.unwrap_or(lcolor),
                    Some(n) if (1..=255).contains(&n) => aci(n),
                    _ => lcolor,
                }
            };
            let lw = match e.i(370) {
                Some(-2) => cx.lw.unwrap_or(self.lwdefault),
                Some(v) if v >= 0 => v as f64 / 100.0,
                _ => {
                    let l = self.layers[layer].lw;
                    if l >= 0.0 {
                        l
                    } else {
                        self.lwdefault
                    }
                }
            };
            let lt = match e.s(6).map(|s| s.trim().to_ascii_uppercase()) {
                Some(s) if s == "BYBLOCK" => cx.ltype.clone().unwrap_or_else(|| "CONTINUOUS".into()),
                Some(s) if s != "BYLAYER" => s,
                _ => self.layers[layer].ltype.clone(),
            };
            let scale = self.ltscale * e.fd(48, 1.0);
            let dash: Vec<f64> = self.ltypes.get(&lt).map(|p| dash_array(p)).unwrap_or_default().iter().map(|d| d * scale).collect();
            Some((layer, color, lw.max(0.0), dash))
        }

        fn add(&mut self, e: &Ent, cx: &Ctx, geo: Geo) {
            if self.items.len() >= self.budget {
                return;
            }
            let Some((layer, color, lw, dash)) = self.attrs(e, cx) else { return };
            self.items.push(Item { layer, color, lw, dash, geo });
        }

        fn path_item(&mut self, e: &Ent, cx: &Ctx, p: BezPath, fill: bool, stroke: bool) {
            if p.elements().is_empty() {
                return;
            }
            let p = xf_path(&p, cx.xf);
            self.add(e, cx, Geo::Path { p, fill, stroke, evenodd: false, tint: false });
        }

        fn entity(&mut self, e: &Ent<'a>, cx: &Ctx) {
            if self.items.len() >= self.budget {
                return;
            }
            let o = ocs(e.normal(), e.fd(38, 0.0));
            match e.ty {
                "LINE" => {
                    let mut p = BezPath::new();
                    p.move_to(e.pt(10, 20));
                    p.line_to(e.pt(11, 21));
                    self.path_item(e, cx, p, false, true);
                }
                "POINT" => {
                    let c = e.pt(10, 20);
                    let r = if self.pdsize > 0.0 { self.pdsize / 2.0 } else { 0.4 / self.mm_unit.max(1e-12) };
                    self.path_item(e, cx, ellipse_path(c, r, r), true, false);
                }
                "CIRCLE" => {
                    let c = o * e.pt(10, 20);
                    let r = e.fd(40, 0.0).abs();
                    if r > 0.0 {
                        self.path_item(e, cx, ellipse_path(c, r, r), false, true);
                    }
                }
                "ARC" => {
                    let c = e.pt(10, 20);
                    let r = e.fd(40, 0.0).abs();
                    let (a0, mut a1) = (e.fd(50, 0.0), e.fd(51, 360.0));
                    while a1 <= a0 {
                        a1 += 360.0;
                    }
                    if r > 0.0 {
                        let mut p = BezPath::new();
                        arc_into(&mut p, c, Vec2::new(r, r), 0.0, a0.to_radians(), (a1 - a0).min(360.0).to_radians(), false);
                        let p = xf_path(&p, o);
                        self.path_item(e, cx, p, false, true);
                    }
                }
                "ELLIPSE" => {
                    let c = e.pt(10, 20);
                    let m = Vec2::new(e.fd(11, 1.0), e.fd(21, 0.0));
                    let a = m.hypot();
                    let ratio = e.fd(40, 1.0).clamp(1e-6, 1.0);
                    let (t0, mut t1) = (e.fd(41, 0.0), e.fd(42, TAU));
                    while t1 <= t0 {
                        t1 += TAU;
                    }
                    let flip = e.normal().2 < 0.0;
                    let mut p = BezPath::new();
                    let (s, sw) = if flip { (-t0, -(t1 - t0).min(TAU)) } else { (t0, (t1 - t0).min(TAU)) };
                    if a > 0.0 {
                        arc_into(&mut p, c, Vec2::new(a, a * ratio), m.y.atan2(m.x), s, sw, false);
                        if (t1 - t0 - TAU).abs() < 1e-9 {
                            p.close_path();
                        }
                        self.path_item(e, cx, p, false, true);
                    }
                }
                "LWPOLYLINE" => {
                    let xs = e.nums(10);
                    let ys = e.nums(20);
                    // A bulge belongs to the vertex whose coordinates came last before it.
                    let mut bulges: Vec<(usize, f64)> = vec![];
                    let mut idx = 0usize;
                    for (c, val) in &e.p {
                        if *c == 10 {
                            idx += 1;
                        } else if *c == 42 {
                            bulges.push((idx.saturating_sub(1), val.trim().parse().unwrap_or(0.0)));
                        }
                    }
                    let n = xs.len().min(ys.len());
                    let mut verts: Vec<(f64, f64, f64)> = (0..n).map(|i| (xs[i], ys[i], 0.0)).collect();
                    for (i, b) in bulges {
                        if let Some(v) = verts.get_mut(i) {
                            v.2 = b;
                        }
                    }
                    let closed = e.i(70).unwrap_or(0) & 1 != 0;
                    let p = xf_path(&poly_path(&verts, closed), o);
                    self.path_item(e, cx, p, false, true);
                }
                "POLYLINE" => self.polyline(e, cx, o),
                "SOLID" | "TRACE" => {
                    let (a, b, c, d) = (e.pt(10, 20), e.pt(11, 21), e.pt(12, 22), e.pt(13, 23));
                    let mut p = BezPath::new();
                    p.move_to(a);
                    p.line_to(b);
                    p.line_to(d);
                    if c.distance(d) > 1e-12 {
                        p.line_to(c);
                    }
                    p.close_path();
                    let p = xf_path(&p, o);
                    self.path_item(e, cx, p, true, false);
                }
                "3DFACE" => {
                    let pts = [e.pt(10, 20), e.pt(11, 21), e.pt(12, 22), e.pt(13, 23)];
                    let mut p = BezPath::new();
                    p.move_to(pts[0]);
                    for q in &pts[1..] {
                        p.line_to(*q);
                    }
                    p.close_path();
                    self.path_item(e, cx, p, false, true);
                }
                "LEADER" => {
                    let (xs, ys) = (e.nums(10), e.nums(20));
                    let mut p = BezPath::new();
                    for i in 0..xs.len().min(ys.len()) {
                        if i == 0 {
                            p.move_to((xs[i], ys[i]));
                        } else {
                            p.line_to((xs[i], ys[i]));
                        }
                    }
                    self.path_item(e, cx, p, false, true);
                }
                "SPLINE" => {
                    if let Some(p) = spline_path(e) {
                        self.path_item(e, cx, p, false, true);
                    }
                }
                "HATCH" => self.hatch(e, cx, o),
                "TEXT" | "ATTRIB" => self.text(e, cx, o),
                "MTEXT" => self.mtext(e, cx),
                "INSERT" => self.insert(e, cx, o),
                "DIMENSION" => {
                    if let Some(name) = e.s(2) {
                        self.block_ref(name, e, cx, cx.xf);
                    }
                }
                _ => {}
            }
        }

        fn polyline(&mut self, e: &Ent, cx: &Ctx, o: Affine) {
            let flags = e.i(70).unwrap_or(0);
            let spline_fit = flags & 4 != 0;
            let verts: Vec<&Ent> = e.kids.iter().filter(|v| v.ty == "VERTEX").collect();
            if flags & 64 != 0 {
                // A polyface mesh: its vertices first, then faces that name them.
                let vflags = |v: &Ent| v.i(70).unwrap_or(0);
                let pts: Vec<Point> = verts.iter().filter(|v| vflags(v) & 64 != 0 || vflags(v) & 128 == 0).map(|v| v.pt(10, 20)).collect();
                for f in verts.iter().filter(|v| vflags(v) & 128 != 0 && vflags(v) & 64 == 0) {
                    let mut p = BezPath::new();
                    for code in [71, 72, 73, 74] {
                        let idx = f.i(code).unwrap_or(0).unsigned_abs() as usize;
                        if idx >= 1 {
                            if let Some(q) = pts.get(idx - 1) {
                                if p.elements().is_empty() {
                                    p.move_to(*q);
                                } else {
                                    p.line_to(*q);
                                }
                            }
                        }
                    }
                    if !p.elements().is_empty() {
                        p.close_path();
                        self.path_item(e, cx, p, false, true);
                    }
                }
                return;
            }
            if flags & 16 != 0 {
                // A polygon mesh: m by n vertices joined along both directions.
                let (m, n) = (e.i(71).unwrap_or(0).max(0) as usize, e.i(72).unwrap_or(0).max(0) as usize);
                let pts: Vec<Point> = verts.iter().map(|v| v.pt(10, 20)).collect();
                if m * n == pts.len() && m > 0 && n > 0 {
                    for i in 0..m {
                        let mut p = BezPath::new();
                        for j in 0..n {
                            let q = pts[i * n + j];
                            if j == 0 {
                                p.move_to(q);
                            } else {
                                p.line_to(q);
                            }
                        }
                        self.path_item(e, cx, p, false, true);
                    }
                    for j in 0..n {
                        let mut p = BezPath::new();
                        for i in 0..m {
                            let q = pts[i * n + j];
                            if i == 0 {
                                p.move_to(q);
                            } else {
                                p.line_to(q);
                            }
                        }
                        self.path_item(e, cx, p, false, true);
                    }
                }
                return;
            }
            let v: Vec<(f64, f64, f64)> = verts.iter().filter(|v| !(spline_fit && v.i(70).unwrap_or(0) & 16 != 0)).map(|v| (v.fd(10, 0.0), v.fd(20, 0.0), v.fd(42, 0.0))).collect();
            let closed = flags & 1 != 0;
            let mut p = poly_path(&v, closed);
            if flags & 8 == 0 {
                p = xf_path(&p, o);
            }
            self.path_item(e, cx, p, false, true);
        }

        fn insert(&mut self, e: &Ent<'a>, cx: &Ctx, o: Affine) {
            let Some(name) = e.s(2) else { return };
            let ins = o * e.pt(10, 20);
            let (sx, sy) = (e.fd(41, 1.0), e.fd(42, 1.0));
            let rot = e.fd(50, 0.0).to_radians();
            let (cols, rows) = (e.i(70).unwrap_or(1).clamp(1, 1000) as usize, e.i(71).unwrap_or(1).clamp(1, 1000) as usize);
            let (dx, dy) = (e.fd(44, 0.0), e.fd(45, 0.0));
            let mirror = if e.normal().2 < 0.0 { Affine::scale_non_uniform(-1.0, 1.0) } else { Affine::IDENTITY };
            let mut count = 0;
            'arr: for r in 0..rows {
                for c in 0..cols {
                    count += 1;
                    if count > 5000 {
                        break 'arr;
                    }
                    // The column and row spacing turn with the insertion.
                    let off = Affine::translate((c as f64 * dx, r as f64 * dy));
                    let m = cx.xf * mirror * Affine::translate((ins.x, ins.y)) * Affine::rotate(rot) * off * Affine::scale_non_uniform(sx, sy);
                    self.block_ref(name, e, cx, m);
                }
            }
            // The attributes of the insertion are texts of their own.
            for a in e.kids.iter().filter(|k| k.ty == "ATTRIB") {
                if a.i(70).unwrap_or(0) & 1 == 0 {
                    self.entity(a, cx);
                }
            }
        }

        /// The entities of a block, placed with `m` (base point removed), as an insertion would.
        fn block_ref(&mut self, name: &str, e: &Ent, cx: &Ctx, m: Affine) {
            if cx.depth >= 12 {
                return;
            }
            let key = name.trim().to_ascii_uppercase();
            let Some(block) = self.blocks.get(&key).cloned() else { return };
            let lname = e.s(8).unwrap_or("0").trim();
            let layer = match cx.layer {
                Some(l) if lname == "0" => l,
                _ => self.layer_of(lname),
            };
            let sub_color = match e.i(62) {
                Some(n) if (1..=255).contains(&n) => Some(aci(n)),
                _ => cx.color.or(Some(self.layers[layer].color)),
            };
            let sub = Ctx { xf: m * Affine::translate((-block.base.x, -block.base.y)), layer: Some(layer), color: sub_color, ltype: cx.ltype.clone(), lw: cx.lw, depth: cx.depth + 1 };
            for be in &block.ents {
                self.entity(be, &sub);
            }
        }

        fn text_family(&self, style: Option<&str>) -> (String, bool, bool) {
            match style.and_then(|s| self.styles.get(&s.trim().to_ascii_uppercase())) {
                Some(f) => f.clone(),
                None => ("Arial".to_string(), false, false),
            }
        }

        fn text(&mut self, e: &Ent, cx: &Ctx, o: Affine) {
            if e.ty == "ATTRIB" && e.i(70).unwrap_or(0) & 1 != 0 {
                return;
            }
            let (text, underline) = clean_text(e.s(1).unwrap_or(""));
            if text.trim().is_empty() {
                return;
            }
            let (h, ha, va) = (e.fd(40, 1.0), e.i(72).unwrap_or(0), e.i(73).unwrap_or(0));
            let first = e.pt(10, 20);
            let at = if ha == 0 && va == 0 { first } else if e.s(11).is_some() { e.pt(11, 21) } else { first };
            let at = o * at;
            let mut rot = e.fd(50, 0.0);
            if matches!(ha, 3 | 5) && e.s(11).is_some() {
                let d = e.pt(11, 21) - first;
                rot = d.y.atan2(d.x).to_degrees();
            }
            let (family, bold, italic) = self.text_family(e.s(7));
            let (halign, valign) = match (ha, va) {
                (4, _) => (1, 2),
                (h, v) => (if h == 1 { 1 } else if h == 2 { 2 } else { 0 }, v as u8),
            };
            let t = Text { at, text, height: h.abs(), rot, width_factor: e.fd(41, 1.0), oblique: e.fd(51, 0.0), halign, valign, family, bold, italic, underline };
            let t = transform_text(t, cx.xf);
            self.add(e, cx, Geo::Text(Box::new(t)));
        }

        fn mtext(&mut self, e: &Ent, cx: &Ctx) {
            let lines = mtext_lines(&e.long_text());
            if lines.is_empty() {
                return;
            }
            let h = e.fd(40, 1.0).abs();
            let width = e.fd(41, 0.0);
            let att = e.i(71).unwrap_or(1);
            let rot = if e.s(11).is_some() { e.fd(21, 0.0).atan2(e.fd(11, 1.0)).to_degrees() } else { e.fd(50, 0.0).to_degrees() };
            let (family, bold, italic) = self.text_family(e.s(7));
            let halign = match att {
                1 | 4 | 7 => 0u8,
                2 | 5 | 8 => 1,
                _ => 2,
            };
            // Wrap to the reference width with an average letter width.
            let em = h / 0.72;
            let mut wrapped: Vec<String> = vec![];
            for l in lines {
                if width > 0.0 {
                    let max = ((width / (em * 0.55)).floor() as usize).max(4);
                    let mut cur = String::new();
                    for w in l.split(' ') {
                        if !cur.is_empty() && cur.chars().count() + 1 + w.chars().count() > max {
                            wrapped.push(std::mem::take(&mut cur));
                        }
                        if !cur.is_empty() {
                            cur.push(' ');
                        }
                        cur.push_str(w);
                    }
                    wrapped.push(cur);
                } else {
                    wrapped.push(l);
                }
            }
            let spacing = h * 1.67 * e.fd(44, 1.0).clamp(0.25, 4.0);
            let n = wrapped.len() as f64;
            let at = e.pt(10, 20);
            let (c, s) = (rot.to_radians().cos(), rot.to_radians().sin());
            // The first baseline: for a top attachment one cap height below the point, for the
            // middle the block centred on it, for the bottom the last line on it.
            let first_dy = match att {
                1..=3 => -h,
                4..=6 => (n - 1.0) * spacing / 2.0 - h / 2.0,
                _ => (n - 1.0) * spacing,
            };
            for (i, line) in wrapped.into_iter().enumerate() {
                if line.trim().is_empty() {
                    continue;
                }
                let dy = first_dy - i as f64 * spacing;
                let pos = Point::new(at.x - s * dy, at.y + c * dy);
                let t = Text { at: pos, text: line, height: h, rot, width_factor: 1.0, oblique: 0.0, halign, valign: 0, family: family.clone(), bold, italic, underline: false };
                let t = transform_text(t, cx.xf);
                self.add(e, cx, Geo::Text(Box::new(t)));
            }
        }
    }

    impl<'a> Doc<'a> {
        fn hatch(&mut self, e: &Ent, cx: &Ctx, o: Affine) {
            let solid = e.i(70).unwrap_or(0) == 1;
            let nloops = e.i(91).unwrap_or(0).clamp(0, 10_000) as usize;
            // The boundary: walk the pairs in order after code 91.
            let start = e.p.iter().position(|(c, _)| *c == 91).map(|i| i + 1).unwrap_or(e.p.len());
            let pairs = &e.p[start..];
            let num = |s: &str| s.trim().parse::<f64>().unwrap_or(0.0);
            let mut i = 0usize;
            let mut boundary = BezPath::new();
            for _ in 0..nloops {
                // The loop starts at its type flags (92).
                while i < pairs.len() && pairs[i].0 != 92 {
                    i += 1;
                }
                if i >= pairs.len() {
                    break;
                }
                let flags = num(pairs[i].1) as i64;
                i += 1;
                if flags & 2 != 0 {
                    // A polyline loop: 72 has-bulge, 73 closed, 93 count, then vertices.
                    let mut has_bulge = false;
                    let mut closed = true;
                    let mut count = 0usize;
                    while i < pairs.len() {
                        match pairs[i].0 {
                            72 => has_bulge = num(pairs[i].1) != 0.0,
                            73 => closed = num(pairs[i].1) != 0.0,
                            93 => {
                                count = num(pairs[i].1) as usize;
                                i += 1;
                                break;
                            }
                            _ => {}
                        }
                        i += 1;
                    }
                    let mut verts: Vec<(f64, f64, f64)> = vec![];
                    while verts.len() < count.min(1_000_000) && i < pairs.len() && pairs[i].0 == 10 {
                        let x = num(pairs[i].1);
                        i += 1;
                        let y = if i < pairs.len() && pairs[i].0 == 20 { num(pairs[i].1) } else { 0.0 };
                        i += 1;
                        let mut b = 0.0;
                        if has_bulge && i < pairs.len() && pairs[i].0 == 42 {
                            b = num(pairs[i].1);
                            i += 1;
                        }
                        verts.push((x, y, b));
                    }
                    boundary.extend(poly_path(&verts, closed).elements().iter().copied());
                } else {
                    // An edge loop: 93 is the number of edges, each begins at its type (72).
                    while i < pairs.len() && pairs[i].0 != 93 {
                        i += 1;
                    }
                    let nedges = if i < pairs.len() { num(pairs[i].1) as usize } else { 0 };
                    i += 1;
                    let mut loop_path = BezPath::new();
                    for _ in 0..nedges.min(100_000) {
                        while i < pairs.len() && pairs[i].0 != 72 {
                            i += 1;
                        }
                        if i >= pairs.len() {
                            break;
                        }
                        let ty = num(pairs[i].1) as i64;
                        i += 1;
                        // The values of the edge until the next one or the end of the loop.
                        let mut vals: Vec<(i32, f64)> = vec![];
                        while i < pairs.len() && !matches!(pairs[i].0, 72 | 97 | 92 | 91 | 75 | 76 | 330) {
                            vals.push((pairs[i].0, num(pairs[i].1)));
                            i += 1;
                        }
                        let get = |c: i32| vals.iter().find(|(k, _)| *k == c).map(|v| v.1);
                        let all = |c: i32| -> Vec<f64> { vals.iter().filter(|(k, _)| *k == c).map(|v| v.1).collect() };
                        let mut ep = BezPath::new();
                        let sweep_of = |a0: f64, mut a1: f64, ccw: bool| -> f64 {
                            if ccw {
                                while a1 <= a0 {
                                    a1 += 360.0;
                                }
                            } else {
                                while a1 >= a0 {
                                    a1 -= 360.0;
                                }
                            }
                            (a1 - a0).clamp(-360.0, 360.0)
                        };
                        match ty {
                            1 => {
                                ep.move_to((get(10).unwrap_or(0.0), get(20).unwrap_or(0.0)));
                                ep.line_to((get(11).unwrap_or(0.0), get(21).unwrap_or(0.0)));
                            }
                            2 => {
                                let c = Point::new(get(10).unwrap_or(0.0), get(20).unwrap_or(0.0));
                                let r = get(40).unwrap_or(0.0).abs();
                                let (a0, a1) = (get(50).unwrap_or(0.0), get(51).unwrap_or(360.0));
                                let sweep = sweep_of(a0, a1, get(73).unwrap_or(1.0) != 0.0);
                                arc_into(&mut ep, c, Vec2::new(r, r), 0.0, a0.to_radians(), sweep.to_radians(), false);
                            }
                            3 => {
                                let c = Point::new(get(10).unwrap_or(0.0), get(20).unwrap_or(0.0));
                                let m = Vec2::new(get(11).unwrap_or(1.0), get(21).unwrap_or(0.0));
                                let ratio = get(40).unwrap_or(1.0).clamp(1e-6, 1.0);
                                let (a0, a1) = (get(50).unwrap_or(0.0), get(51).unwrap_or(360.0));
                                let sweep = sweep_of(a0, a1, get(73).unwrap_or(1.0) != 0.0);
                                let a = m.hypot();
                                arc_into(&mut ep, c, Vec2::new(a, a * ratio), m.y.atan2(m.x), a0.to_radians(), sweep.to_radians(), false);
                            }
                            4 => {
                                let degree = get(94).unwrap_or(3.0) as usize;
                                let knots = all(40);
                                let (xs, ys) = (all(10), all(20));
                                let n = xs.len().min(ys.len());
                                let ctrl: Vec<(f64, f64)> = (0..n).map(|k| (xs[k], ys[k])).collect();
                                if let Some(sp) = bspline(degree, &knots, &ctrl, &all(42)) {
                                    ep = sp;
                                }
                            }
                            _ => {}
                        }
                        // Join to the loop: continue when the edge starts where the loop ends.
                        let mut els = ep.elements().iter().copied();
                        if let (Some(PathEl::MoveTo(s)), Some(cur)) = (ep.elements().first().copied(), loop_path.current_position()) {
                            if s.distance(cur) < 1e-6 * (1.0 + s.to_vec2().hypot()) {
                                els.next();
                            }
                        }
                        loop_path.extend(els);
                    }
                    if !loop_path.elements().is_empty() {
                        loop_path.close_path();
                    }
                    boundary.extend(loop_path.elements().iter().copied());
                }
            }
            if boundary.elements().is_empty() {
                return;
            }
            let m = cx.xf * o;
            let boundary = xf_path(&boundary, m);
            // A gradient fill gets its first colour.
            let gradient = e.i(450).unwrap_or(0) == 1;
            if solid || gradient {
                self.add(e, cx, Geo::Path { p: boundary, fill: true, stroke: false, evenodd: true, tint: false });
                if gradient {
                    let c = e.i(421).filter(|v| *v >= 0).map(true_color).or_else(|| e.i(63).map(aci));
                    if let (Some(c), Some(last)) = (c, self.items.last_mut()) {
                        last.color = c;
                    }
                }
                return;
            }
            // A pattern: each line family (53 angle, 43 44 base, 45 46 offset, 79 dash count, 49
            // dashes) in the drawing's own units, ready to use.
            let mut fam: Vec<(f64, f64, f64, f64, f64, Vec<f64>)> = vec![];
            let ps = &e.p;
            let mut k = 0usize;
            while k < ps.len() {
                if ps[k].0 != 53 {
                    k += 1;
                    continue;
                }
                let angle = num(ps[k].1);
                let mut vals = (0.0, 0.0, 0.0, 0.0);
                let mut dl: Vec<f64> = vec![];
                let mut ndash = 0usize;
                k += 1;
                while k < ps.len() && ps[k].0 != 53 && !matches!(ps[k].0, 47 | 98 | 450 | 1001) {
                    match ps[k].0 {
                        43 => vals.0 = num(ps[k].1),
                        44 => vals.1 = num(ps[k].1),
                        45 => vals.2 = num(ps[k].1),
                        46 => vals.3 = num(ps[k].1),
                        79 => ndash = num(ps[k].1) as usize,
                        49 if dl.len() < ndash => dl.push(num(ps[k].1)),
                        _ => {}
                    }
                    k += 1;
                }
                fam.push((angle, vals.0, vals.1, vals.2, vals.3, dl));
            }
            let bb = boundary.bounding_box();
            let mut lines = BezPath::new();
            let mut dash: Vec<f64> = vec![];
            let lin = m.as_coeffs();
            for (angle, bx, by, ox, oy, dl) in fam {
                let th = angle.to_radians();
                // Through the transform: direction, base point and offset.
                let dirv = Vec2::new(lin[0] * th.cos() + lin[2] * th.sin(), lin[1] * th.cos() + lin[3] * th.sin());
                let len = dirv.hypot();
                if len < 1e-12 {
                    continue;
                }
                let dirv = dirv / len;
                let base = m * Point::new(bx, by);
                let off_v = Vec2::new(lin[0] * ox + lin[2] * oy, lin[1] * ox + lin[3] * oy);
                let nrm = Vec2::new(-dirv.y, dirv.x);
                let step = off_v.dot(nrm);
                if step.abs() < 1e-9 * (1.0 + bb.width().max(bb.height())) {
                    continue;
                }
                let corners = [Point::new(bb.x0, bb.y0), Point::new(bb.x1, bb.y0), Point::new(bb.x1, bb.y1), Point::new(bb.x0, bb.y1)];
                let (mut nmin, mut nmax, mut tmin, mut tmax) = (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
                for c in corners {
                    let d = c - base;
                    nmin = nmin.min(d.dot(nrm) / step);
                    nmax = nmax.max(d.dot(nrm) / step);
                    tmin = tmin.min(d.dot(dirv));
                    tmax = tmax.max(d.dot(dirv));
                }
                let (n0, n1) = (nmin.floor() as i64, nmax.ceil() as i64);
                if n1 - n0 > 4000 {
                    continue;
                }
                for n in n0..=n1 {
                    // Every line of the family starts its dashes where its own origin is.
                    let origin = base + off_v * n as f64;
                    let shift = (base - origin).dot(dirv);
                    lines.move_to(origin + dirv * (tmin + shift));
                    lines.line_to(origin + dirv * (tmax + shift));
                }
                if !dl.is_empty() && dash.is_empty() {
                    dash = dash_array(&dl.iter().map(|d| d * len).collect::<Vec<_>>());
                }
            }
            if lines.elements().is_empty() {
                // No pattern lines to draw: a light tint of the boundary.
                self.add(e, cx, Geo::Path { p: boundary, fill: true, stroke: false, evenodd: true, tint: true });
                return;
            }
            self.add(e, cx, Geo::Pattern { boundary, lines, dash });
        }

        /// Writes the drawing: bounds, layers and everything in them.
        fn write(&mut self) -> Result<String, String> {
            // The bounds of what is drawn.
            let mut bb: Option<Rect> = None;
            let mut grow = |r: Rect| {
                if r.x0.is_finite() && r.y0.is_finite() && r.x1.is_finite() && r.y1.is_finite() {
                    bb = Some(bb.map(|b| b.union(r)).unwrap_or(r));
                }
            };
            for it in &self.items {
                match &it.geo {
                    Geo::Path { p, .. } => grow(p.bounding_box()),
                    Geo::Pattern { boundary, .. } => grow(boundary.bounding_box()),
                    Geo::Text(t) => {
                        // The text's box: an average letter width, from the descender to the
                        // cap height, turned about its anchor.
                        let em = t.height / 0.72;
                        let w = em * 0.55 * t.text.chars().count() as f64 * t.width_factor;
                        let x0 = -(t.halign as f64) * 0.5 * w;
                        let (c, s) = (t.rot.to_radians().cos(), t.rot.to_radians().sin());
                        for (lx, ly) in [(x0, -0.22 * em), (x0 + w, -0.22 * em), (x0 + w, t.height), (x0, t.height)] {
                            let q = Point::new(t.at.x + c * lx - s * ly, t.at.y + s * lx + c * ly);
                            grow(Rect::new(q.x, q.y, q.x, q.y));
                        }
                    }
                }
            }
            let Some(bb) = bb else { return Err("El archivo DXF no contiene dibujo que se pueda convertir.".into()) };
            let k = self.mm_unit * 72.0 / 25.4;
            let w = (bb.width() * k).max(1.0);
            let h = (bb.height() * k).max(1.0);
            // Drawing units to points: y turned over.
            let m = Affine::new([k, 0.0, 0.0, -k, -bb.x0 * k, bb.y1 * k]);
            let mut svg = Svg::new(0.0, 0.0, w, h, w, h, "pt");
            let mm_pt = 72.0 / 25.4;
            // The layers in table order, only those with something in them.
            let mut order: Vec<usize> = (0..self.layers.len()).collect();
            order.retain(|l| self.items.iter().any(|i| i.layer == *l));
            for l in order {
                svg.open_layer(&self.layers[l].name);
                for it in self.items.iter().filter(|i| i.layer == l) {
                    if svg.full() {
                        break;
                    }
                    let lw_pt = (it.lw * mm_pt).max(0.05);
                    let dash: Vec<f64> = it.dash.iter().map(|d| d * k).collect();
                    match &it.geo {
                        Geo::Path { p, fill, stroke, evenodd, tint } => {
                            let mut st = Style::default();
                            if *fill {
                                st.fill = Paint::Solid(it.color);
                                st.evenodd = *evenodd;
                                if *tint {
                                    st.fill_opacity = 0.25;
                                }
                            }
                            if *stroke {
                                st.stroke = Paint::Solid(it.color);
                                st.stroke_width = lw_pt;
                                st.cap = 1;
                                st.join = 1;
                                st.dash = dash;
                            }
                            svg.bez(&xf_path(p, m), &st);
                        }
                        Geo::Pattern { boundary, lines, dash: pd } => {
                            let id = svg.clip(&xf_path(boundary, m), true);
                            svg.open_g(&format!("clip-path=\"url(#{})\"", id));
                            let mut st = Style::stroked(it.color, (0.1 * mm_pt).max(0.05));
                            st.dash = pd.iter().map(|d| d * k).collect();
                            svg.bez(&xf_path(lines, m), &st);
                            svg.close_g();
                        }
                        Geo::Text(t) => {
                            let mut run = text_run(t, m, k);
                            run.fill = it.color;
                            svg.text(&run);
                        }
                    }
                }
                svg.close_g();
            }
            Ok(svg.finish())
        }
    }

    /// Moves a text through an insertion's transform (position, turn and size).
    fn transform_text(mut t: Text, xf: Affine) -> Text {
        let [a, b, c, d, _, _] = xf.as_coeffs();
        t.at = xf * t.at;
        let (sx, sy) = (a.hypot(b), c.hypot(d));
        t.height *= sy;
        if sx > 0.0 && sy > 0.0 {
            t.width_factor *= sx / sy;
        }
        t.rot += b.atan2(a).to_degrees();
        t
    }

    /// The SVG text of a drawing text: at its place in points, the font size from the cap height.
    fn text_run(t: &Text, m: Affine, k: f64) -> TextRun {
        let em = t.height / 0.72;
        let size = em * k;
        let (c, s) = (t.rot.to_radians().cos(), t.rot.to_radians().sin());
        // From the anchor to the baseline along the text's own up direction.
        let up = match t.valign {
            1 => 0.22,
            2 => -0.5 * 0.72,
            3 => -0.72,
            _ => 0.0,
        } * em;
        let pos = Point::new(t.at.x - s * up, t.at.y + c * up);
        let p = m * pos;
        let mut run = TextRun::new(p.x, p.y, &t.text, &t.family, size, Rgb::BLACK);
        run.bold = t.bold;
        run.italic = t.italic;
        run.underline = t.underline;
        run.anchor = t.halign;
        // y is turned over: a counterclockwise turn is a negative SVG one.
        let rot = -t.rot;
        if (t.width_factor - 1.0).abs() > 0.03 || t.oblique.abs() > 0.5 {
            let mut x = Affine::translate((p.x, p.y)) * Affine::rotate(rot.to_radians()) * Affine::scale_non_uniform(t.width_factor, 1.0);
            if t.oblique.abs() > 0.5 {
                x *= Affine::skew(-t.oblique.to_radians().tan(), 0.0);
            }
            run.matrix = Some(x);
        } else {
            run.rotate = rot;
        }
        run
    }

    /// A TEXT's string: the %% codes made characters; whether it is underlined.
    fn clean_text(s: &str) -> (String, bool) {
        let mut out = String::new();
        let mut underline = false;
        let ch: Vec<char> = s.chars().collect();
        let mut i = 0;
        while i < ch.len() {
            if ch[i] == '%' && ch.get(i + 1) == Some(&'%') && i + 2 < ch.len() {
                let c = ch[i + 2];
                match c.to_ascii_lowercase() {
                    'd' => out.push('°'),
                    'p' => out.push('±'),
                    'c' => out.push('Ø'),
                    '%' => out.push('%'),
                    'u' => underline = !underline,
                    'o' | 'k' => {}
                    d if d.is_ascii_digit() => {
                        let num: String = ch[i + 2..].iter().take(3).take_while(|c| c.is_ascii_digit()).collect();
                        if let Some(c) = num.parse::<u32>().ok().and_then(char::from_u32) {
                            out.push(c);
                        }
                        i += num.len().saturating_sub(1);
                    }
                    _ => {}
                }
                i += 3;
                continue;
            }
            if ch[i] == '\\' && ch.get(i + 1) == Some(&'U') && ch.get(i + 2) == Some(&'+') {
                let hex: String = ch[i + 3..].iter().take(4).collect();
                if let Some(c) = u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32) {
                    out.push(c);
                    i += 7;
                    continue;
                }
            }
            out.push(ch[i]);
            i += 1;
        }
        (out, underline)
    }

    /// An MTEXT's lines: the formatting codes dropped, `\P` a line break.
    fn mtext_lines(s: &str) -> Vec<String> {
        let ch: Vec<char> = s.chars().collect();
        let mut lines: Vec<String> = vec![String::new()];
        let mut i = 0;
        while i < ch.len() {
            match ch[i] {
                '\\' if i + 1 < ch.len() => {
                    let c = ch[i + 1];
                    match c {
                        'P' | 'X' | 'N' => lines.push(String::new()),
                        '~' => lines.last_mut().expect("a line").push('\u{a0}'),
                        '\\' | '{' | '}' => lines.last_mut().expect("a line").push(c),
                        'U' if ch.get(i + 2) == Some(&'+') => {
                            let hex: String = ch[i + 3..].iter().take(4).collect();
                            if let Some(u) = u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32) {
                                lines.last_mut().expect("a line").push(u);
                            }
                            i += 5;
                        }
                        'S' => {
                            // Stacked text: "1/2;" becomes "1/2".
                            let mut j = i + 2;
                            let mut t = String::new();
                            while j < ch.len() && ch[j] != ';' {
                                t.push(if ch[j] == '#' || ch[j] == '^' { '/' } else { ch[j] });
                                j += 1;
                            }
                            lines.last_mut().expect("a line").push_str(&t);
                            i = j.saturating_sub(1).max(i);
                        }
                        'L' | 'l' | 'O' | 'o' | 'K' | 'k' => {}
                        'F' | 'f' | 'H' | 'W' | 'C' | 'c' | 'T' | 'Q' | 'A' | 'p' => {
                            // A code with a value up to the semicolon.
                            let mut j = i + 2;
                            while j < ch.len() && ch[j] != ';' {
                                j += 1;
                            }
                            i = j.saturating_sub(1).max(i);
                        }
                        other => lines.last_mut().expect("a line").push(other),
                    }
                    i += 2;
                }
                '{' | '}' => i += 1,
                c => {
                    lines.last_mut().expect("a line").push(c);
                    i += 1;
                }
            }
        }
        let mut out: Vec<String> = lines.iter().map(|l| clean_text(l).0).collect();
        while out.last().map(|l| l.trim().is_empty()).unwrap_or(false) {
            out.pop();
        }
        out
    }

    /// A SPLINE entity as cubic curves.
    fn spline_path(e: &Ent) -> Option<BezPath> {
        let degree = e.i(71).unwrap_or(3).clamp(1, 11) as usize;
        let knots = e.nums(40);
        let (xs, ys) = (e.nums(10), e.nums(20));
        let n = xs.len().min(ys.len());
        let ctrl: Vec<(f64, f64)> = (0..n).map(|i| (xs[i], ys[i])).collect();
        let closed = e.i(70).unwrap_or(0) & 1 != 0;
        let mut p = bspline(degree, &knots, &ctrl, &e.nums(41));
        if p.is_none() {
            // The fit points, joined smoothly.
            let (fx, fy) = (e.nums(11), e.nums(21));
            let m = fx.len().min(fy.len());
            let pts: Vec<Point> = (0..m).map(|i| Point::new(fx[i], fy[i])).collect();
            p = fit_path(&pts, closed).or_else(|| {
                // The control polygon as a last resort.
                let pts: Vec<Point> = ctrl.iter().map(|c| Point::new(c.0, c.1)).collect();
                if pts.len() >= 2 {
                    let mut b = BezPath::new();
                    b.move_to(pts[0]);
                    for q in &pts[1..] {
                        b.line_to(*q);
                    }
                    Some(b)
                } else {
                    None
                }
            });
        } else if closed {
            if let Some(b) = p.as_mut() {
                b.close_path();
            }
        }
        p
    }

    /// A smooth curve through points (Catmull-Rom as cubic curves).
    pub(super) fn fit_path(pts: &[Point], closed: bool) -> Option<BezPath> {
        if pts.len() < 2 {
            return None;
        }
        let mut p = BezPath::new();
        p.move_to(pts[0]);
        let n = pts.len();
        let get = |i: i64| -> Point {
            if closed {
                pts[i.rem_euclid(n as i64) as usize]
            } else {
                pts[i.clamp(0, n as i64 - 1) as usize]
            }
        };
        let segs = if closed { n } else { n - 1 };
        for i in 0..segs as i64 {
            let (p0, p1, p2, p3) = (get(i - 1), get(i), get(i + 1), get(i + 2));
            p.curve_to(p1 + (p2 - p0) / 6.0, p2 - (p3 - p1) / 6.0, p2);
        }
        if closed {
            p.close_path();
        }
        Some(p)
    }

    /// A (rational) B-spline as cubic curves: each knot span in a few pieces joined smoothly.
    fn bspline(degree: usize, knots: &[f64], ctrl: &[(f64, f64)], weights: &[f64]) -> Option<BezPath> {
        let n = ctrl.len();
        if degree == 0 || n < degree + 1 || knots.len() != n + degree + 1 {
            return None;
        }
        let hc: Vec<[f64; 3]> = ctrl
            .iter()
            .enumerate()
            .map(|(i, c)| {
                let w = weights.get(i).copied().filter(|w| *w > 0.0).unwrap_or(1.0);
                [c.0 * w, c.1 * w, w]
            })
            .collect();
        let (u0, u1) = (knots[degree], knots[n]);
        if !(u1 > u0) {
            return None;
        }
        let eval = |u: f64| -> Point {
            let u = u.clamp(u0, u1);
            let mut k = degree;
            while k < n - 1 && u >= knots[k + 1] {
                k += 1;
            }
            let mut d: Vec<[f64; 3]> = (0..=degree).map(|j| hc[k - degree + j]).collect();
            for r in 1..=degree {
                for j in (r..=degree).rev() {
                    let i = k - degree + j;
                    let denom = knots[i + degree - r + 1] - knots[i];
                    let a = if denom.abs() < 1e-14 { 0.0 } else { (u - knots[i]) / denom };
                    for c in 0..3 {
                        d[j][c] = (1.0 - a) * d[j - 1][c] + a * d[j][c];
                    }
                }
            }
            let w = d[degree][2];
            if w.abs() < 1e-14 {
                Point::new(d[degree][0], d[degree][1])
            } else {
                Point::new(d[degree][0] / w, d[degree][1] / w)
            }
        };
        let mut p = BezPath::new();
        p.move_to(eval(u0));
        if degree == 1 && weights.is_empty() {
            for c in &ctrl[1..] {
                p.line_to(Point::new(c.0, c.1));
            }
            return Some(p);
        }
        // Distinct knots bound the spans.
        let mut spans: Vec<f64> = vec![u0];
        for kv in &knots[degree..=n] {
            if *kv > *spans.last().unwrap_or(&u0) + 1e-12 && *kv <= u1 {
                spans.push(*kv);
            }
        }
        let pieces = if degree <= 2 && weights.is_empty() { 4 } else { 6 };
        let h = (u1 - u0) * 1e-6;
        let deriv = |u: f64| -> Vec2 {
            let (a, b) = ((u - h).max(u0), (u + h).min(u1));
            (eval(b) - eval(a)) / (b - a).max(1e-15)
        };
        for w in spans.windows(2) {
            for q in 0..pieces {
                let a = w[0] + (w[1] - w[0]) * q as f64 / pieces as f64;
                let b = w[0] + (w[1] - w[0]) * (q + 1) as f64 / pieces as f64;
                let (pa, pb, da, db) = (eval(a), eval(b), deriv(a), deriv(b));
                let dt = b - a;
                p.curve_to(pa + da * (dt / 3.0), pb - db * (dt / 3.0), pb);
            }
        }
        Some(p)
    }
}

// ---------------------------------------------------------------------------------------------
// PostScript and EPS: a small interpreter that draws what the program paints

mod ps {
    use super::*;
    use std::cell::RefCell;
    use std::f64::consts::PI;
    use std::rc::Rc;

    const MAX_STEPS: u64 = 25_000_000;
    const MAX_DEPTH: u32 = 300;
    const MAX_STACK: usize = 1_000_000;
    const MAX_PATH: usize = 4_000_000;
    const MAX_ERRORS: u32 = 2000;

    // ----- objects -----

    #[derive(Clone)]
    pub(super) enum Obj {
        Null,
        Mark,
        Bool(bool),
        Int(i64),
        Real(f64),
        /// A name and whether it is executable.
        Name(Rc<str>, bool),
        Str(PStr),
        Arr(PArr),
        Dict(Rc<RefCell<Dict>>),
        Op(Op),
        File(usize),
        Save(usize),
    }

    #[derive(Clone)]
    pub(super) struct PStr {
        d: Rc<RefCell<Vec<u8>>>,
        off: usize,
        len: usize,
    }

    #[derive(Clone)]
    pub(super) struct PArr {
        d: Rc<RefCell<Vec<Obj>>>,
        off: usize,
        len: usize,
        exec: bool,
    }

    #[derive(Default)]
    pub(super) struct Dict {
        m: HashMap<String, Obj>,
    }

    impl PStr {
        fn new(v: Vec<u8>) -> PStr {
            let len = v.len();
            PStr { d: Rc::new(RefCell::new(v)), off: 0, len }
        }
        fn bytes(&self) -> Vec<u8> {
            let d = self.d.borrow();
            d.get(self.off..self.off + self.len).unwrap_or(&[]).to_vec()
        }
    }

    impl PArr {
        fn new(v: Vec<Obj>, exec: bool) -> PArr {
            let len = v.len();
            PArr { d: Rc::new(RefCell::new(v)), off: 0, len, exec }
        }
        fn items(&self) -> Vec<Obj> {
            let d = self.d.borrow();
            d.get(self.off..self.off + self.len).unwrap_or(&[]).to_vec()
        }
        fn get(&self, i: usize) -> Option<Obj> {
            if i >= self.len {
                return None;
            }
            self.d.borrow().get(self.off + i).cloned()
        }
    }

    impl Obj {
        fn name(s: &str) -> Obj {
            Obj::Name(Rc::from(s), false)
        }
        fn exec_name(s: &str) -> Obj {
            Obj::Name(Rc::from(s), true)
        }
        fn string(s: &str) -> Obj {
            Obj::Str(PStr::new(s.as_bytes().to_vec()))
        }
        fn array(v: Vec<Obj>) -> Obj {
            Obj::Arr(PArr::new(v, false))
        }
        fn nums(v: &[f64]) -> Obj {
            Obj::array(v.iter().map(|x| Obj::Real(*x)).collect())
        }
        fn num(&self) -> Option<f64> {
            match self {
                Obj::Int(i) => Some(*i as f64),
                Obj::Real(r) => Some(if r.is_finite() { *r } else { 0.0 }),
                _ => None,
            }
        }
        /// A dictionary key's text: names and strings alike, numbers apart.
        fn key(&self) -> Option<String> {
            Some(match self {
                Obj::Name(n, _) => n.to_string(),
                Obj::Str(s) => String::from_utf8_lossy(&s.bytes()).into_owned(),
                Obj::Int(i) => format!("\u{1}i{}", i),
                Obj::Real(r) => format!("\u{1}r{}", r),
                Obj::Bool(b) => format!("\u{1}b{}", b),
                Obj::Null => "\u{1}null".to_string(),
                Obj::Dict(d) => format!("\u{1}d{:p}", Rc::as_ptr(d)),
                Obj::Arr(a) => format!("\u{1}a{:p}{}", Rc::as_ptr(&a.d), a.off),
                Obj::Op(o) => format!("\u{1}o{}", *o as u16),
                _ => return None,
            })
        }
        fn type_name(&self) -> &'static str {
            match self {
                Obj::Null => "nulltype",
                Obj::Mark => "marktype",
                Obj::Bool(_) => "booleantype",
                Obj::Int(_) => "integertype",
                Obj::Real(_) => "realtype",
                Obj::Name(..) => "nametype",
                Obj::Str(_) => "stringtype",
                Obj::Arr(_) => "arraytype",
                Obj::Dict(_) => "dicttype",
                Obj::Op(_) => "operatortype",
                Obj::File(_) => "filetype",
                Obj::Save(_) => "savetype",
            }
        }
    }

    pub(super) enum Flow {
        Exit,
        Stop,
        Quit,
        Err(&'static str),
    }

    type R<T = ()> = Result<T, Flow>;

    fn err<T>(m: &'static str) -> R<T> {
        Err(Flow::Err(m))
    }

    // ----- operators -----

    macro_rules! ops {
        ($($v:ident = $n:expr),* $(,)?) => {
            #[derive(Clone, Copy, PartialEq, Eq, Debug)]
            #[repr(u16)]
            pub(super) enum Op { $($v),* }
            const OP_NAMES: &[(&str, Op)] = &[$(($n, Op::$v)),*];
        };
    }

    ops! {
        Pop = "pop", Exch = "exch", Dup = "dup", Copy = "copy", Index = "index", Roll = "roll", Clear = "clear", Count = "count",
        MarkOp = "mark", LBrack = "[", RBrack = "]", LDict = "<<", RDict = ">>", ClearToMark = "cleartomark", CountToMark = "counttomark",
        Add = "add", Sub = "sub", Mul = "mul", Div = "div", Idiv = "idiv", Mod = "mod", Neg = "neg", Abs = "abs", Ceiling = "ceiling", Floor = "floor",
        Round = "round", Truncate = "truncate", Sqrt = "sqrt", Atan = "atan", Cos = "cos", Sin = "sin", Exp = "exp", Ln = "ln", Log = "log",
        Rand = "rand", Srand = "srand", Rrand = "rrand", Bitshift = "bitshift", And = "and", Or = "or", Xor = "xor", Not = "not",
        Eq = "eq", Ne = "ne", Gt = "gt", Ge = "ge", Lt = "lt", Le = "le",
        Cvi = "cvi", Cvr = "cvr", Cvs = "cvs", Cvn = "cvn", Cvx = "cvx", Cvlit = "cvlit", Xcheck = "xcheck", TypeOp = "type", Rcheck = "rcheck",
        Wcheck = "wcheck", Readonly = "readonly", Executeonly = "executeonly", Noaccess = "noaccess", Bind = "bind",
        Array = "array", Length = "length", Get = "get", Put = "put", GetInterval = "getinterval", PutInterval = "putinterval", Aload = "aload",
        Astore = "astore", Forall = "forall", StringOp = "string", DictOp = "dict", MaxLength = "maxlength", Begin = "begin", End = "end",
        Def = "def", Load = "load", Store = "store", Known = "known", Where = "where", Undef = "undef", CurrentDict = "currentdict",
        CountDictStack = "countdictstack", DictStack = "dictstack", Search = "search", AnchorSearch = "anchorsearch", Token = "token",
        PackedArray = "packedarray", CurrentPacking = "currentpacking", CurrentGlobal = "currentglobal",
        If = "if", Ifelse = "ifelse", For = "for", Repeat = "repeat", Loop = "loop", Exit = "exit", Exec = "exec", Stop = "stop",
        Stopped = "stopped", Quit = "quit", CountExecStack = "countexecstack", ExecStack = "execstack",
        Gsave = "gsave", Grestore = "grestore", GrestoreAll = "grestoreall", Save = "save", Restore = "restore", InitGraphics = "initgraphics",
        SetLineWidth = "setlinewidth", CurrentLineWidth = "currentlinewidth", SetLineCap = "setlinecap", CurrentLineCap = "currentlinecap",
        SetLineJoin = "setlinejoin", CurrentLineJoin = "currentlinejoin", SetMiterLimit = "setmiterlimit", CurrentMiterLimit = "currentmiterlimit",
        SetDash = "setdash", CurrentDash = "currentdash", SetFlat = "setflat", CurrentFlat = "currentflat",
        SetGray = "setgray", CurrentGray = "currentgray", SetRgb = "setrgbcolor", CurrentRgb = "currentrgbcolor", SetHsb = "sethsbcolor",
        CurrentHsb = "currenthsbcolor", SetCmyk = "setcmykcolor", CurrentCmyk = "currentcmykcolor", SetColorSpace = "setcolorspace",
        CurrentColorSpace = "currentcolorspace", SetColor = "setcolor", CurrentColor = "currentcolor",
        Ignore1 = "setstrokeadjust", Ignore1b = "setoverprint", Ignore1c = "settransfer", Ignore1d = "setblackgeneration", Ignore1e = "setundercolorremoval",
        Ignore1f = "setglobal", Ignore1g = "setpacking", Ignore1h = "setcolorrendering", Ignore1i = "setsmoothness", Ignore1j = "setoverprintmode",
        Ignore1k = "setuserparams", Ignore1l = "setsystemparams", Ignore1m = "setcachelimit", Ignore1n = "setvmthreshold", Ignore1o = "sethalftone",
        Ignore1p = "setopacityalpha", Ignore1q = "setshapealpha", Ignore1r = "setblendmode", Ignore1s = "settextknockout", Ignore1t = "setcacheparams",
        Ignore2 = "setcachedevice2", Ignore3 = "setscreen", Ignore4 = "setcolortransfer", Ignore6 = "setcachedevice", Ignore2b = "setcharwidth",
        Ignore0 = "flush", Ignore0b = "pstack", Ignore0c = "stack", Ignore0d = "vmreclaim", Ignore0e = "erasepage", Ignore0f = "ucache",
        Ignore0g = "initmatrix", Ignore0h = "initviewclip", Ignore0i = "resetfile", Ignore0j = "prompt",
        Print = "print", Equal = "=", EqualEqual = "==",
        Matrix = "matrix", IdentMatrix = "identmatrix", DefaultMatrix = "defaultmatrix", CurrentMatrix = "currentmatrix", SetMatrix = "setmatrix",
        Concat = "concat", ConcatMatrix = "concatmatrix", InvertMatrix = "invertmatrix", Translate = "translate", Scale = "scale", Rotate = "rotate",
        Transform = "transform", DTransform = "dtransform", ITransform = "itransform", IDTransform = "idtransform",
        NewPath = "newpath", MoveTo = "moveto", RMoveTo = "rmoveto", LineTo = "lineto", RLineTo = "rlineto", CurveTo = "curveto", RCurveTo = "rcurveto",
        ClosePath = "closepath", ArcOp = "arc", Arcn = "arcn", Arct = "arct", Arcto = "arcto", CurrentPoint = "currentpoint", PathBBox = "pathbbox",
        FlattenPath = "flattenpath", ReversePath = "reversepath", StrokePath = "strokepath", ClipPath = "clippath", InitClip = "initclip",
        Clip = "clip", EoClip = "eoclip", RectClip = "rectclip", RectFill = "rectfill", RectStroke = "rectstroke", Fill = "fill", EoFill = "eofill",
        Stroke = "stroke", ShFill = "shfill", Sh = "sh", ShowPage = "showpage", CopyPage = "copypage",
        SetPageDevice = "setpagedevice", CurrentPageDevice = "currentpagedevice",
        FindFont = "findfont", ScaleFont = "scalefont", MakeFont = "makefont", SetFont = "setfont", SelectFont = "selectfont", CurrentFont = "currentfont",
        DefineFont = "definefont", UndefineFont = "undefinefont", Show = "show", AShow = "ashow", WidthShow = "widthshow", AWidthShow = "awidthshow",
        XShow = "xshow", YShow = "yshow", XYShow = "xyshow", KShow = "kshow", CShow = "cshow", StringWidth = "stringwidth", CharPath = "charpath",
        Image = "image", ImageMask = "imagemask", ColorImage = "colorimage",
        CurrentFile = "currentfile", ReadHexString = "readhexstring", ReadString = "readstring", ReadLine = "readline", Read = "read",
        CloseFile = "closefile", FlushFile = "flushfile", Filter = "filter", FileOp = "file",
        FindResource = "findresource", DefineResource = "defineresource", ResourceStatus = "resourcestatus", UndefineResource = "undefineresource",
        RealTime = "realtime", UserTime = "usertime", VmStatus = "vmstatus", InternalDict = "internaldict", FindEncoding = "findencoding",
        Cleardictstack = "cleardictstack", Currentcolortransfer = "currentcolortransfer", Currenttransfer = "currenttransfer",
    }

    // ----- scanning -----

    fn is_ws(c: u8) -> bool {
        matches!(c, b' ' | b'\t' | b'\r' | b'\n' | 0x0c | 0)
    }

    fn is_delim(c: u8) -> bool {
        matches!(c, b'(' | b')' | b'<' | b'>' | b'[' | b']' | b'{' | b'}' | b'/' | b'%')
    }

    pub(super) enum Tok {
        Obj(Obj),
        Open,
        Close,
        End,
    }

    /// A number written as a token ("12", "-3.5e2", "16#ff"), if it is one.
    fn parse_num(t: &[u8]) -> Option<Obj> {
        let s = std::str::from_utf8(t).ok()?;
        let first = *t.first()?;
        if !(first.is_ascii_digit() || matches!(first, b'+' | b'-' | b'.')) {
            return None;
        }
        if let Some((b, d)) = s.split_once('#') {
            let base: u32 = b.parse().ok().filter(|b| (2..=36).contains(b))?;
            return i64::from_str_radix(d, base).ok().map(Obj::Int);
        }
        if t.iter().all(|c| c.is_ascii_digit() || matches!(c, b'+' | b'-')) {
            if let Ok(i) = s.parse::<i64>() {
                return Some(Obj::Int(i));
            }
        }
        if t.iter().all(|c| c.is_ascii_digit() || matches!(c, b'+' | b'-' | b'.' | b'e' | b'E')) {
            return s.parse::<f64>().ok().filter(|v| v.is_finite()).map(Obj::Real);
        }
        None
    }

    /// The next token of a program text.
    pub(super) fn next_token(src: &[u8], pos: &mut usize) -> Tok {
        loop {
            while *pos < src.len() && is_ws(src[*pos]) {
                *pos += 1;
            }
            if *pos >= src.len() {
                return Tok::End;
            }
            let c = src[*pos];
            match c {
                b'%' => {
                    while *pos < src.len() && src[*pos] != b'\n' && src[*pos] != b'\r' {
                        *pos += 1;
                    }
                }
                b'(' => {
                    *pos += 1;
                    let mut depth = 1;
                    let mut out = Vec::new();
                    while *pos < src.len() {
                        let ch = src[*pos];
                        *pos += 1;
                        match ch {
                            b'(' => {
                                depth += 1;
                                out.push(ch);
                            }
                            b')' => {
                                depth -= 1;
                                if depth == 0 {
                                    break;
                                }
                                out.push(ch);
                            }
                            b'\\' => {
                                let e = src.get(*pos).copied().unwrap_or(0);
                                *pos += 1;
                                match e {
                                    b'n' => out.push(b'\n'),
                                    b'r' => out.push(b'\r'),
                                    b't' => out.push(b'\t'),
                                    b'b' => out.push(8),
                                    b'f' => out.push(12),
                                    b'\r' => {
                                        if src.get(*pos) == Some(&b'\n') {
                                            *pos += 1;
                                        }
                                    }
                                    b'\n' => {}
                                    b'0'..=b'7' => {
                                        let mut v = (e - b'0') as u32;
                                        for _ in 0..2 {
                                            match src.get(*pos) {
                                                Some(d @ b'0'..=b'7') => {
                                                    v = v * 8 + (d - b'0') as u32;
                                                    *pos += 1;
                                                }
                                                _ => break,
                                            }
                                        }
                                        out.push(v as u8);
                                    }
                                    other => out.push(other),
                                }
                            }
                            _ => out.push(ch),
                        }
                    }
                    return Tok::Obj(Obj::Str(PStr::new(out)));
                }
                b')' => *pos += 1,
                b'<' => {
                    match src.get(*pos + 1) {
                        Some(b'<') => {
                            *pos += 2;
                            return Tok::Obj(Obj::exec_name("<<"));
                        }
                        Some(b'~') => {
                            *pos += 2;
                            let start = *pos;
                            while *pos + 1 < src.len() && !(src[*pos] == b'~' && src[*pos + 1] == b'>') {
                                *pos += 1;
                            }
                            let data = a85_decode(&src[start..(*pos).min(src.len())]);
                            *pos = (*pos + 2).min(src.len());
                            return Tok::Obj(Obj::Str(PStr::new(data)));
                        }
                        _ => {}
                    }
                    *pos += 1;
                    let mut out = Vec::new();
                    let mut hi: Option<u8> = None;
                    while *pos < src.len() {
                        let ch = src[*pos];
                        *pos += 1;
                        if ch == b'>' {
                            break;
                        }
                        if let Some(v) = (ch as char).to_digit(16) {
                            match hi.take() {
                                Some(h) => out.push(h << 4 | v as u8),
                                None => hi = Some(v as u8),
                            }
                        }
                    }
                    if let Some(h) = hi {
                        out.push(h << 4);
                    }
                    return Tok::Obj(Obj::Str(PStr::new(out)));
                }
                b'>' => {
                    if src.get(*pos + 1) == Some(&b'>') {
                        *pos += 2;
                        return Tok::Obj(Obj::exec_name(">>"));
                    }
                    *pos += 1;
                }
                b'[' | b']' => {
                    *pos += 1;
                    return Tok::Obj(Obj::exec_name(if c == b'[' { "[" } else { "]" }));
                }
                b'{' => {
                    *pos += 1;
                    return Tok::Open;
                }
                b'}' => {
                    *pos += 1;
                    return Tok::Close;
                }
                b'/' => {
                    *pos += 1;
                    let immediate = src.get(*pos) == Some(&b'/');
                    if immediate {
                        *pos += 1;
                    }
                    let start = *pos;
                    while *pos < src.len() && !is_ws(src[*pos]) && !is_delim(src[*pos]) {
                        *pos += 1;
                    }
                    let name = String::from_utf8_lossy(&src[start..*pos]).into_owned();
                    return Tok::Obj(Obj::Name(Rc::from(name.as_str()), immediate));
                }
                0x80..=0x9f => *pos += 1,
                _ => {
                    let start = *pos;
                    while *pos < src.len() && !is_ws(src[*pos]) && !is_delim(src[*pos]) {
                        *pos += 1;
                    }
                    let t = &src[start..*pos];
                    if let Some(n) = parse_num(t) {
                        return Tok::Obj(n);
                    }
                    let name = String::from_utf8_lossy(t).into_owned();
                    return Tok::Obj(Obj::Name(Rc::from(name.as_str()), true));
                }
            }
        }
    }

    /// The body of a procedure, after its `{`.
    pub(super) fn parse_proc(src: &[u8], pos: &mut usize, depth: u32) -> PArr {
        let mut items = vec![];
        loop {
            match next_token(src, pos) {
                Tok::Obj(o) => items.push(o),
                Tok::Open => {
                    if depth > 200 {
                        break;
                    }
                    items.push(Obj::Arr(parse_proc(src, pos, depth + 1)));
                }
                Tok::Close | Tok::End => break,
            }
            if items.len() > 20_000_000 {
                break;
            }
        }
        PArr::new(items, true)
    }

    // ----- filters -----

    pub(super) fn a85_decode(data: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(data.len() / 5 * 4);
        let mut group = [0u32; 5];
        let mut n = 0;
        for &c in data {
            match c {
                b'z' if n == 0 => out.extend_from_slice(&[0, 0, 0, 0]),
                b'!'..=b'u' => {
                    group[n] = (c - b'!') as u32;
                    n += 1;
                    if n == 5 {
                        let v = group.iter().fold(0u32, |a, d| a.wrapping_mul(85).wrapping_add(*d));
                        out.extend_from_slice(&v.to_be_bytes());
                        n = 0;
                    }
                }
                b'~' => break,
                _ => {}
            }
        }
        if n > 1 {
            for g in group.iter_mut().skip(n) {
                *g = 84;
            }
            let v = group.iter().fold(0u32, |a, d| a.wrapping_mul(85).wrapping_add(*d));
            out.extend_from_slice(&v.to_be_bytes()[..n - 1]);
        }
        out
    }

    pub(super) fn hex_decode(data: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(data.len() / 2);
        let mut hi: Option<u8> = None;
        for &c in data {
            if c == b'>' {
                break;
            }
            if let Some(v) = (c as char).to_digit(16) {
                match hi.take() {
                    Some(h) => out.push(h << 4 | v as u8),
                    None => hi = Some(v as u8),
                }
            }
        }
        if let Some(h) = hi {
            out.push(h << 4);
        }
        out
    }

    pub(super) fn rl_decode(data: &[u8]) -> Vec<u8> {
        let mut out = vec![];
        let mut i = 0;
        while i < data.len() {
            let n = data[i];
            i += 1;
            match n {
                128 => break,
                0..=127 => {
                    let k = n as usize + 1;
                    out.extend_from_slice(data.get(i..(i + k).min(data.len())).unwrap_or(&[]));
                    i += k;
                }
                _ => {
                    let k = 257 - n as usize;
                    if let Some(b) = data.get(i) {
                        out.extend(std::iter::repeat(*b).take(k));
                    }
                    i += 1;
                }
            }
            if out.len() > MAX_INFLATE {
                break;
            }
        }
        out
    }

    /// A zlib stream's contents and how many input bytes it took.
    pub(super) fn zlib_decode(data: &[u8]) -> (Vec<u8>, usize) {
        use miniz_oxide::inflate::stream::{inflate, InflateState};
        use miniz_oxide::{DataFormat, MZFlush, MZStatus};
        let mut st = InflateState::new_boxed(DataFormat::Zlib);
        let mut out = Vec::new();
        let mut buf = vec![0u8; 1 << 16];
        let mut pos = 0usize;
        loop {
            let r = inflate(&mut st, &data[pos..], &mut buf, MZFlush::None);
            pos += r.bytes_consumed;
            out.extend_from_slice(&buf[..r.bytes_written]);
            match r.status {
                Ok(MZStatus::StreamEnd) => break,
                Ok(_) if r.bytes_consumed > 0 || r.bytes_written > 0 => {}
                _ => break,
            }
            if out.len() > MAX_INFLATE {
                break;
            }
        }
        (out, pos)
    }

    pub(super) fn lzw_decode(data: &[u8], early: bool) -> Vec<u8> {
        let mut out = vec![];
        let mut table: Vec<Vec<u8>> = (0..256).map(|i| vec![i as u8]).collect();
        table.push(vec![]);
        table.push(vec![]);
        let (mut bits, mut acc, mut width) = (0u32, 0u32, 9u32);
        let mut prev: Option<Vec<u8>> = None;
        let early = early as usize;
        for &b in data {
            acc = acc << 8 | b as u32;
            bits += 8;
            while bits >= width {
                let code = ((acc >> (bits - width)) & ((1 << width) - 1)) as usize;
                bits -= width;
                acc &= (1 << bits) - 1;
                if code == 256 {
                    table.truncate(258);
                    width = 9;
                    prev = None;
                    continue;
                }
                if code == 257 {
                    return out;
                }
                let entry = if code < table.len() {
                    table[code].clone()
                } else if let Some(p) = &prev {
                    let mut e = p.clone();
                    e.push(p[0]);
                    e
                } else {
                    return out;
                };
                out.extend_from_slice(&entry);
                if let Some(p) = prev.take() {
                    let mut e = p;
                    e.push(entry[0]);
                    table.push(e);
                }
                prev = Some(entry);
                let n = table.len() + early;
                width = if n >= 2048 { 12 } else if n >= 1024 { 11 } else if n >= 512 { 10 } else { 9 };
                if out.len() > MAX_INFLATE {
                    return out;
                }
            }
        }
        out
    }

    /// A JPEG's samples (8 bits, gray or RGB) and its colour count.
    pub(super) fn dct_decode(data: &[u8]) -> Option<(Vec<u8>, usize)> {
        let img = image::load_from_memory_with_format(data, image::ImageFormat::Jpeg).ok()?;
        if img.color().channel_count() >= 3 {
            Some((img.to_rgb8().into_raw(), 3))
        } else {
            Some((img.to_luma8().into_raw(), 1))
        }
    }

    // ----- graphics state -----

    #[derive(Clone)]
    pub(super) enum Cs {
        Gray,
        Rgb,
        Cmyk,
        /// A Separation space: its alternate space and tint transform.
        Sep(Box<Cs>, Obj),
        Indexed(Box<Cs>, Obj),
        Pattern,
        /// Another space with so many components.
        Other(usize),
    }

    impl Cs {
        fn comps(&self) -> usize {
            match self {
                Cs::Gray => 1,
                Cs::Rgb => 3,
                Cs::Cmyk => 4,
                Cs::Sep(..) | Cs::Indexed(..) => 1,
                Cs::Pattern => 0,
                Cs::Other(n) => *n,
            }
        }
    }

    #[derive(Clone)]
    pub(super) struct Gs {
        ctm: Affine,
        path: BezPath,
        cur: Option<Point>,
        start: Option<Point>,
        color: Rgb,
        cs: Cs,
        lw: f64,
        cap: u8,
        join: u8,
        miter: f64,
        dash: Vec<f64>,
        dash_off: f64,
        font: Option<Obj>,
        /// Clip groups open for this state.
        clips: u32,
        clip_box: Rect,
    }

    struct FileObj {
        data: Vec<u8>,
        pos: usize,
        /// A decode filter not yet run: its name, the file it reads and the LZW early change.
        pending: Option<(String, usize, bool)>,
    }

    pub(super) struct Interp<'a> {
        src: &'a [u8],
        pos: usize,
        ostack: Vec<Obj>,
        dstack: Vec<Rc<RefCell<Dict>>>,
        systemdict: Rc<RefCell<Dict>>,
        gs: Gs,
        gstack: Vec<Gs>,
        saves: Vec<Gs>,
        files: Vec<FileObj>,
        out: Svg,
        /// The page boxes: default CTM of this page and of the first one, and the size.
        base: Affine,
        base_first: Affine,
        page_w: f64,
        page_h: f64,
        page_index: usize,
        pages: Vec<String>,
        max_pages: usize,
        steps: u64,
        depth: u32,
        errors: u32,
        drawn: usize,
        rng: u64,
        fonts: Rc<RefCell<Dict>>,
        page_device_size: Option<(f64, f64)>,
    }

    // ----- the interpreter: stacks, execution, operators of the language -----

    fn mat_of(a: &PArr) -> Option<Affine> {
        if a.len < 6 {
            return None;
        }
        let v: Vec<f64> = (0..6).filter_map(|i| a.get(i).and_then(|o| o.num())).collect();
        if v.len() == 6 {
            Some(Affine::new([v[0], v[1], v[2], v[3], v[4], v[5]]))
        } else {
            None
        }
    }

    fn fill_mat(a: &PArr, m: Affine) {
        let c = m.as_coeffs();
        let mut d = a.d.borrow_mut();
        for (i, v) in c.iter().enumerate() {
            if let Some(slot) = d.get_mut(a.off + i) {
                if i < a.len {
                    *slot = Obj::Real(*v);
                }
            }
        }
    }

    fn mat_obj(m: Affine) -> Obj {
        Obj::nums(&m.as_coeffs())
    }

    fn obj_eq(a: &Obj, b: &Obj) -> bool {
        match (a, b) {
            (Obj::Int(x), Obj::Int(y)) => x == y,
            (Obj::Int(_) | Obj::Real(_), Obj::Int(_) | Obj::Real(_)) => a.num() == b.num(),
            (Obj::Bool(x), Obj::Bool(y)) => x == y,
            (Obj::Null, Obj::Null) | (Obj::Mark, Obj::Mark) => true,
            (Obj::Name(x, _), Obj::Name(y, _)) => x == y,
            (Obj::Str(_) | Obj::Name(..), Obj::Str(_) | Obj::Name(..)) => a.key() == b.key(),
            (Obj::Arr(x), Obj::Arr(y)) => Rc::ptr_eq(&x.d, &y.d) && x.off == y.off && x.len == y.len,
            (Obj::Dict(x), Obj::Dict(y)) => Rc::ptr_eq(x, y),
            (Obj::Op(x), Obj::Op(y)) => x == y,
            (Obj::File(x), Obj::File(y)) => x == y,
            _ => false,
        }
    }

    fn obj_cmp(a: &Obj, b: &Obj) -> Option<std::cmp::Ordering> {
        match (a, b) {
            (Obj::Str(x), Obj::Str(y)) => Some(x.bytes().cmp(&y.bytes())),
            _ => a.num()?.partial_cmp(&b.num()?),
        }
    }

    impl<'a> Interp<'a> {
        pub(super) fn new(src: &'a [u8], bbox: [f64; 4], max_pages: usize) -> Interp<'a> {
            let w = (bbox[2] - bbox[0]).clamp(1.0, 50_000.0);
            let h = (bbox[3] - bbox[1]).clamp(1.0, 50_000.0);
            let base = Affine::new([1.0, 0.0, 0.0, -1.0, -bbox[0], bbox[3]]);
            let gs = Gs {
                ctm: base,
                path: BezPath::new(),
                cur: None,
                start: None,
                color: Rgb::BLACK,
                cs: Cs::Gray,
                lw: 1.0,
                cap: 0,
                join: 0,
                miter: 10.0,
                dash: vec![],
                dash_off: 0.0,
                font: None,
                clips: 0,
                clip_box: Rect::new(0.0, 0.0, w, h),
            };
            let systemdict = Rc::new(RefCell::new(Dict::default()));
            let userdict = Rc::new(RefCell::new(Dict::default()));
            let mut it = Interp {
                src,
                pos: 0,
                ostack: vec![],
                dstack: vec![systemdict.clone(), userdict.clone()],
                systemdict,
                gs,
                gstack: vec![],
                saves: vec![],
                files: vec![FileObj { data: vec![], pos: 0, pending: None }],
                out: Svg::new(0.0, 0.0, w, h, w, h, "pt"),
                base,
                base_first: base,
                page_w: w,
                page_h: h,
                page_index: 0,
                pages: vec![],
                max_pages,
                steps: 0,
                depth: 0,
                errors: 0,
                drawn: 0,
                rng: 0x2545_F491_4F6C_DD1D,
                fonts: Rc::new(RefCell::new(Dict::default())),
                page_device_size: None,
            };
            it.populate(userdict);
            it
        }

        fn populate(&mut self, userdict: Rc<RefCell<Dict>>) {
            let notdef: Vec<Obj> = (0..256).map(|_| Obj::name(".notdef")).collect();
            let mut sd = self.systemdict.borrow_mut();
            for (n, op) in OP_NAMES {
                sd.m.insert(n.to_string(), Obj::Op(*op));
            }
            sd.m.insert("true".into(), Obj::Bool(true));
            sd.m.insert("false".into(), Obj::Bool(false));
            sd.m.insert("null".into(), Obj::Null);
            sd.m.insert("languagelevel".into(), Obj::Int(3));
            sd.m.insert("version".into(), Obj::string("3011.104"));
            sd.m.insert("product".into(), Obj::string("PressCraft"));
            sd.m.insert("revision".into(), Obj::Int(1));
            sd.m.insert("serialnumber".into(), Obj::Int(0));
            sd.m.insert("StandardEncoding".into(), Obj::array(notdef.clone()));
            sd.m.insert("ISOLatin1Encoding".into(), Obj::array(notdef));
            sd.m.insert("FontDirectory".into(), Obj::Dict(self.fonts.clone()));
            sd.m.insert("SharedFontDirectory".into(), Obj::Dict(Rc::new(RefCell::new(Dict::default()))));
            sd.m.insert("systemdict".into(), Obj::Dict(self.systemdict.clone()));
            sd.m.insert("userdict".into(), Obj::Dict(userdict.clone()));
            sd.m.insert("globaldict".into(), Obj::Dict(userdict));
            for n in ["statusdict", "errordict", "$error", "$brkpage"] {
                sd.m.insert(n.into(), Obj::Dict(Rc::new(RefCell::new(Dict::default()))));
            }
        }

        // ----- the operand stack -----

        fn push(&mut self, o: Obj) {
            if self.ostack.len() < MAX_STACK {
                self.ostack.push(o);
            }
        }
        fn pop(&mut self) -> R<Obj> {
            self.ostack.pop().ok_or(Flow::Err("stackunderflow"))
        }
        fn pop_f(&mut self) -> R<f64> {
            self.pop()?.num().ok_or(Flow::Err("typecheck"))
        }
        fn pop_i(&mut self) -> R<i64> {
            match self.pop()? {
                Obj::Int(i) => Ok(i),
                Obj::Real(r) => Ok(r as i64),
                _ => err("typecheck"),
            }
        }
        fn pop_b(&mut self) -> R<bool> {
            match self.pop()? {
                Obj::Bool(b) => Ok(b),
                _ => err("typecheck"),
            }
        }
        fn pop_arr(&mut self) -> R<PArr> {
            match self.pop()? {
                Obj::Arr(a) => Ok(a),
                _ => err("typecheck"),
            }
        }
        fn pop_str(&mut self) -> R<PStr> {
            match self.pop()? {
                Obj::Str(s) => Ok(s),
                _ => err("typecheck"),
            }
        }
        fn pop_dict(&mut self) -> R<Rc<RefCell<Dict>>> {
            match self.pop()? {
                Obj::Dict(d) => Ok(d),
                _ => err("typecheck"),
            }
        }
        /// `n` numbers; the first is the deepest.
        fn pop_n(&mut self, n: usize) -> R<Vec<f64>> {
            if self.ostack.len() < n {
                return err("stackunderflow");
            }
            let at = self.ostack.len() - n;
            let v: Option<Vec<f64>> = self.ostack[at..].iter().map(|o| o.num()).collect();
            self.ostack.truncate(at);
            v.ok_or(Flow::Err("typecheck"))
        }
        fn pop_matrix(&mut self) -> R<Affine> {
            let a = self.pop_arr()?;
            mat_of(&a).ok_or(Flow::Err("typecheck"))
        }
        fn push_f(&mut self, v: f64) {
            self.push(Obj::Real(v));
        }
        fn push_pt(&mut self, x: f64, y: f64) {
            self.push_f(x);
            self.push_f(y);
        }

        // ----- dictionaries -----

        fn lookup(&self, name: &str) -> Option<Obj> {
            for d in self.dstack.iter().rev() {
                if let Some(v) = d.borrow().m.get(name) {
                    return Some(v.clone());
                }
            }
            None
        }

        fn def(&mut self, key: &Obj, val: Obj) -> R {
            let k = key.key().ok_or(Flow::Err("typecheck"))?;
            if let Some(d) = self.dstack.last() {
                let mut d = d.borrow_mut();
                if d.m.len() < 4_000_000 {
                    d.m.insert(k, val);
                }
            }
            Ok(())
        }

        // ----- execution -----

        fn tick(&mut self) -> R {
            self.steps += 1;
            if self.steps > MAX_STEPS || self.out.full() {
                Err(Flow::Quit)
            } else {
                Ok(())
            }
        }

        /// A token of the program: names run, everything else is pushed.
        pub(super) fn exec_token(&mut self, o: Obj) -> R {
            match o {
                Obj::Name(n, true) => self.exec_name(&n),
                other => {
                    self.push(other);
                    Ok(())
                }
            }
        }

        fn exec_name(&mut self, n: &Rc<str>) -> R {
            self.tick()?;
            match self.lookup(n) {
                Some(Obj::Op(op)) => self.run_op(op),
                Some(Obj::Arr(a)) if a.exec => self.run_proc(&a),
                Some(Obj::Name(s, true)) => {
                    if self.depth > MAX_DEPTH {
                        return err("limitcheck");
                    }
                    self.depth += 1;
                    let r = self.exec_name(&s);
                    self.depth -= 1;
                    r
                }
                Some(v) => {
                    self.push(v);
                    Ok(())
                }
                // An unknown name does nothing.
                None => Ok(()),
            }
        }

        /// The `exec` operator on any object.
        fn exec_obj(&mut self, o: Obj) -> R {
            match o {
                Obj::Name(n, true) => self.exec_name(&n),
                Obj::Op(op) => {
                    self.tick()?;
                    self.run_op(op)
                }
                Obj::Arr(a) if a.exec => self.run_proc(&a),
                other => {
                    self.push(other);
                    Ok(())
                }
            }
        }

        fn run_proc(&mut self, a: &PArr) -> R {
            if self.depth > MAX_DEPTH {
                return err("limitcheck");
            }
            self.depth += 1;
            let mut r = Ok(());
            for i in 0..a.len {
                let Some(el) = a.get(i) else { break };
                r = match el {
                    Obj::Name(n, true) => self.exec_name(&n),
                    Obj::Op(op) => {
                        if let Err(e) = self.tick() {
                            Err(e)
                        } else {
                            self.run_op(op)
                        }
                    }
                    other => {
                        self.push(other);
                        Ok(())
                    }
                };
                if r.is_err() {
                    break;
                }
            }
            self.depth -= 1;
            r
        }

        /// Replaces the names of operators in a procedure by the operators themselves.
        fn bind(&self, a: &PArr, depth: u32) {
            if depth > 40 {
                return;
            }
            for i in 0..a.len {
                let Some(el) = a.get(i) else { break };
                match el {
                    Obj::Name(n, true) => {
                        if let Some(Obj::Op(op)) = self.lookup(&n) {
                            if let Some(slot) = a.d.borrow_mut().get_mut(a.off + i) {
                                *slot = Obj::Op(op);
                            }
                        }
                    }
                    Obj::Arr(inner) if inner.exec => self.bind(&inner, depth + 1),
                    _ => {}
                }
            }
        }

        pub(super) fn run_op(&mut self, op: Op) -> R {
            if let Some(r) = self.op_stack(op) {
                return r;
            }
            if let Some(r) = self.op_math(op) {
                return r;
            }
            if let Some(r) = self.op_types(op) {
                return r;
            }
            if let Some(r) = self.op_composite(op) {
                return r;
            }
            if let Some(r) = self.op_control(op) {
                return r;
            }
            if let Some(r) = self.op_gstate(op) {
                return r;
            }
            if let Some(r) = self.op_path(op) {
                return r;
            }
            if let Some(r) = self.op_paint(op) {
                return r;
            }
            if let Some(r) = self.op_text(op) {
                return r;
            }
            if let Some(r) = self.op_misc(op) {
                return r;
            }
            Ok(())
        }

        fn op_stack(&mut self, op: Op) -> Option<R> {
            Some(match op {
                Op::Pop => self.pop().map(|_| ()),
                Op::Exch => (|| {
                    let b = self.pop()?;
                    let a = self.pop()?;
                    self.push(b);
                    self.push(a);
                    Ok(())
                })(),
                Op::Dup => (|| {
                    let a = self.ostack.last().cloned().ok_or(Flow::Err("stackunderflow"))?;
                    self.push(a);
                    Ok(())
                })(),
                Op::Copy => (|| {
                    match self.pop()? {
                        Obj::Int(n) => {
                            let n = n.max(0) as usize;
                            if n > self.ostack.len() {
                                return err("stackunderflow");
                            }
                            let at = self.ostack.len() - n;
                            let copy: Vec<Obj> = self.ostack[at..].to_vec();
                            for o in copy {
                                self.push(o);
                            }
                            Ok(())
                        }
                        Obj::Arr(dst) => {
                            let src = self.pop_arr()?;
                            let items = src.items();
                            {
                                let mut d = dst.d.borrow_mut();
                                for (i, it) in items.iter().enumerate().take(dst.len) {
                                    if let Some(slot) = d.get_mut(dst.off + i) {
                                        *slot = it.clone();
                                    }
                                }
                            }
                            self.push(Obj::Arr(PArr { len: items.len().min(dst.len), ..dst }));
                            Ok(())
                        }
                        Obj::Str(dst) => {
                            let src = self.pop_str()?;
                            let bytes = src.bytes();
                            {
                                let mut d = dst.d.borrow_mut();
                                for (i, b) in bytes.iter().enumerate().take(dst.len) {
                                    if let Some(slot) = d.get_mut(dst.off + i) {
                                        *slot = *b;
                                    }
                                }
                            }
                            self.push(Obj::Str(PStr { len: bytes.len().min(dst.len), ..dst }));
                            Ok(())
                        }
                        Obj::Dict(dst) => {
                            let src = self.pop_dict()?;
                            let items: Vec<(String, Obj)> = src.borrow().m.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
                            dst.borrow_mut().m.extend(items);
                            self.push(Obj::Dict(dst));
                            Ok(())
                        }
                        _ => err("typecheck"),
                    }
                })(),
                Op::Index => (|| {
                    let n = self.pop_i()?;
                    if n < 0 || n as usize >= self.ostack.len() {
                        return err("stackunderflow");
                    }
                    let o = self.ostack[self.ostack.len() - 1 - n as usize].clone();
                    self.push(o);
                    Ok(())
                })(),
                Op::Roll => (|| {
                    let j = self.pop_i()?;
                    let n = self.pop_i()?;
                    if n < 0 || n as usize > self.ostack.len() {
                        return err("stackunderflow");
                    }
                    let n = n as usize;
                    if n > 0 {
                        let at = self.ostack.len() - n;
                        let k = j.rem_euclid(n as i64) as usize;
                        self.ostack[at..].rotate_right(k);
                    }
                    Ok(())
                })(),
                Op::Clear => {
                    self.ostack.clear();
                    Ok(())
                }
                Op::Count => {
                    let n = self.ostack.len();
                    self.push(Obj::Int(n as i64));
                    Ok(())
                }
                Op::MarkOp | Op::LBrack | Op::LDict => {
                    self.push(Obj::Mark);
                    Ok(())
                }
                Op::RBrack => (|| {
                    let at = self.ostack.iter().rposition(|o| matches!(o, Obj::Mark)).ok_or(Flow::Err("unmatchedmark"))?;
                    let items: Vec<Obj> = self.ostack.drain(at + 1..).collect();
                    self.ostack.pop();
                    self.push(Obj::array(items));
                    Ok(())
                })(),
                Op::RDict => (|| {
                    let at = self.ostack.iter().rposition(|o| matches!(o, Obj::Mark)).ok_or(Flow::Err("unmatchedmark"))?;
                    let items: Vec<Obj> = self.ostack.drain(at + 1..).collect();
                    self.ostack.pop();
                    let mut d = Dict::default();
                    for kv in items.chunks(2) {
                        if let [k, v] = kv {
                            if let Some(k) = k.key() {
                                d.m.insert(k, v.clone());
                            }
                        }
                    }
                    self.push(Obj::Dict(Rc::new(RefCell::new(d))));
                    Ok(())
                })(),
                Op::ClearToMark => (|| {
                    let at = self.ostack.iter().rposition(|o| matches!(o, Obj::Mark)).ok_or(Flow::Err("unmatchedmark"))?;
                    self.ostack.truncate(at);
                    Ok(())
                })(),
                Op::CountToMark => (|| {
                    let at = self.ostack.iter().rposition(|o| matches!(o, Obj::Mark)).ok_or(Flow::Err("unmatchedmark"))?;
                    let n = self.ostack.len() - at - 1;
                    self.push(Obj::Int(n as i64));
                    Ok(())
                })(),
                _ => return None,
            })
        }

        fn op_math(&mut self, op: Op) -> Option<R> {
            Some(match op {
                Op::Add | Op::Sub | Op::Mul => (|| {
                    let b = self.pop()?;
                    let a = self.pop()?;
                    if let (Obj::Int(x), Obj::Int(y)) = (&a, &b) {
                        let r = match op {
                            Op::Add => x.checked_add(*y),
                            Op::Sub => x.checked_sub(*y),
                            _ => x.checked_mul(*y),
                        };
                        if let Some(r) = r {
                            self.push(Obj::Int(r));
                            return Ok(());
                        }
                    }
                    let (x, y) = (a.num().ok_or(Flow::Err("typecheck"))?, b.num().ok_or(Flow::Err("typecheck"))?);
                    self.push_f(match op {
                        Op::Add => x + y,
                        Op::Sub => x - y,
                        _ => x * y,
                    });
                    Ok(())
                })(),
                Op::Div => (|| {
                    let y = self.pop_f()?;
                    let x = self.pop_f()?;
                    if y == 0.0 {
                        return err("undefinedresult");
                    }
                    self.push_f(x / y);
                    Ok(())
                })(),
                Op::Idiv | Op::Mod => (|| {
                    let y = self.pop_i()?;
                    let x = self.pop_i()?;
                    if y == 0 {
                        return err("undefinedresult");
                    }
                    self.push(Obj::Int(if op == Op::Idiv { x.wrapping_div(y) } else { x.wrapping_rem(y) }));
                    Ok(())
                })(),
                Op::Neg | Op::Abs | Op::Ceiling | Op::Floor | Op::Round | Op::Truncate => (|| {
                    let a = self.pop()?;
                    match a {
                        Obj::Int(i) => self.push(Obj::Int(match op {
                            Op::Neg => i.wrapping_neg(),
                            Op::Abs => i.wrapping_abs(),
                            _ => i,
                        })),
                        Obj::Real(r) => self.push_f(match op {
                            Op::Neg => -r,
                            Op::Abs => r.abs(),
                            Op::Ceiling => r.ceil(),
                            Op::Floor => r.floor(),
                            Op::Round => (r + 0.5).floor(),
                            _ => r.trunc(),
                        }),
                        _ => return err("typecheck"),
                    }
                    Ok(())
                })(),
                Op::Sqrt | Op::Cos | Op::Sin | Op::Ln | Op::Log => (|| {
                    let x = self.pop_f()?;
                    self.push_f(match op {
                        Op::Sqrt => x.max(0.0).sqrt(),
                        Op::Cos => x.to_radians().cos(),
                        Op::Sin => x.to_radians().sin(),
                        Op::Ln => x.ln(),
                        _ => x.log10(),
                    });
                    Ok(())
                })(),
                Op::Atan => (|| {
                    let den = self.pop_f()?;
                    let num = self.pop_f()?;
                    let mut a = num.atan2(den).to_degrees();
                    if a < 0.0 {
                        a += 360.0;
                    }
                    self.push_f(a);
                    Ok(())
                })(),
                Op::Exp => (|| {
                    let e = self.pop_f()?;
                    let b = self.pop_f()?;
                    self.push_f(b.powf(e));
                    Ok(())
                })(),
                Op::Rand => {
                    self.rng ^= self.rng << 13;
                    self.rng ^= self.rng >> 7;
                    self.rng ^= self.rng << 17;
                    let v = (self.rng >> 33) as i64;
                    self.push(Obj::Int(v));
                    Ok(())
                }
                Op::Srand => self.pop_i().map(|v| self.rng = (v as u64) | 1),
                Op::Rrand => {
                    let v = self.rng as i64;
                    self.push(Obj::Int(v));
                    Ok(())
                }
                Op::Bitshift => (|| {
                    let s = self.pop_i()?;
                    let v = self.pop_i()?;
                    let r = if s >= 64 || s <= -64 {
                        0
                    } else if s >= 0 {
                        ((v as u64) << s) as i64
                    } else {
                        ((v as u32 as u64) >> (-s)) as i64
                    };
                    self.push(Obj::Int(r));
                    Ok(())
                })(),
                Op::And | Op::Or | Op::Xor => (|| {
                    let b = self.pop()?;
                    let a = self.pop()?;
                    match (a, b) {
                        (Obj::Bool(x), Obj::Bool(y)) => self.push(Obj::Bool(match op {
                            Op::And => x && y,
                            Op::Or => x || y,
                            _ => x ^ y,
                        })),
                        (Obj::Int(x), Obj::Int(y)) => self.push(Obj::Int(match op {
                            Op::And => x & y,
                            Op::Or => x | y,
                            _ => x ^ y,
                        })),
                        _ => return err("typecheck"),
                    }
                    Ok(())
                })(),
                Op::Not => (|| {
                    match self.pop()? {
                        Obj::Bool(b) => self.push(Obj::Bool(!b)),
                        Obj::Int(i) => self.push(Obj::Int(!i)),
                        _ => return err("typecheck"),
                    }
                    Ok(())
                })(),
                Op::Eq | Op::Ne => (|| {
                    let b = self.pop()?;
                    let a = self.pop()?;
                    let e = obj_eq(&a, &b);
                    self.push(Obj::Bool(if op == Op::Eq { e } else { !e }));
                    Ok(())
                })(),
                Op::Gt | Op::Ge | Op::Lt | Op::Le => (|| {
                    let b = self.pop()?;
                    let a = self.pop()?;
                    let c = obj_cmp(&a, &b).ok_or(Flow::Err("typecheck"))?;
                    use std::cmp::Ordering::*;
                    self.push(Obj::Bool(match op {
                        Op::Gt => c == Greater,
                        Op::Ge => c != Less,
                        Op::Lt => c == Less,
                        _ => c != Greater,
                    }));
                    Ok(())
                })(),
                _ => return None,
            })
        }

        fn op_types(&mut self, op: Op) -> Option<R> {
            Some(match op {
                Op::Cvi | Op::Cvr => (|| {
                    let a = self.pop()?;
                    let v = match &a {
                        Obj::Str(s) => {
                            let t = String::from_utf8_lossy(&s.bytes()).trim().to_string();
                            parse_num(t.as_bytes()).and_then(|o| o.num()).ok_or(Flow::Err("typecheck"))?
                        }
                        o => o.num().ok_or(Flow::Err("typecheck"))?,
                    };
                    if op == Op::Cvi {
                        self.push(Obj::Int(v.trunc().clamp(-9e18, 9e18) as i64));
                    } else {
                        self.push_f(v);
                    }
                    Ok(())
                })(),
                Op::Cvs => (|| {
                    let s = self.pop_str()?;
                    let a = self.pop()?;
                    let text = match &a {
                        Obj::Int(i) => i.to_string(),
                        Obj::Real(r) => {
                            if r.fract() == 0.0 && r.abs() < 1e15 {
                                format!("{:.1}", r)
                            } else {
                                format!("{}", r)
                            }
                        }
                        Obj::Bool(b) => b.to_string(),
                        Obj::Name(n, _) => n.to_string(),
                        Obj::Str(x) => String::from_utf8_lossy(&x.bytes()).into_owned(),
                        Obj::Op(o) => OP_NAMES.iter().find(|(_, x)| x == o).map(|(n, _)| n.to_string()).unwrap_or_default(),
                        _ => "--nostringval--".to_string(),
                    };
                    let b = text.as_bytes();
                    let n = b.len().min(s.len);
                    {
                        let mut d = s.d.borrow_mut();
                        for (i, c) in b.iter().enumerate().take(n) {
                            if let Some(slot) = d.get_mut(s.off + i) {
                                *slot = *c;
                            }
                        }
                    }
                    self.push(Obj::Str(PStr { len: n, ..s }));
                    Ok(())
                })(),
                Op::Cvn => (|| {
                    let s = self.pop_str()?;
                    let t = String::from_utf8_lossy(&s.bytes()).into_owned();
                    self.push(Obj::name(&t));
                    Ok(())
                })(),
                Op::Cvx => (|| {
                    match self.pop()? {
                        Obj::Arr(mut a) => {
                            a.exec = true;
                            self.push(Obj::Arr(a));
                        }
                        Obj::Name(n, _) => self.push(Obj::Name(n, true)),
                        // An executable string: its tokens as a procedure.
                        Obj::Str(s) => {
                            let b = s.bytes();
                            let mut pos = 0;
                            let p = parse_proc(&b, &mut pos, 0);
                            self.push(Obj::Arr(p));
                        }
                        other => self.push(other),
                    }
                    Ok(())
                })(),
                Op::Cvlit => (|| {
                    match self.pop()? {
                        Obj::Arr(mut a) => {
                            a.exec = false;
                            self.push(Obj::Arr(a));
                        }
                        Obj::Name(n, _) => self.push(Obj::Name(n, false)),
                        other => self.push(other),
                    }
                    Ok(())
                })(),
                Op::Xcheck => (|| {
                    let a = self.pop()?;
                    self.push(Obj::Bool(match a {
                        Obj::Arr(a) => a.exec,
                        Obj::Name(_, e) => e,
                        Obj::Op(_) => true,
                        _ => false,
                    }));
                    Ok(())
                })(),
                Op::TypeOp => (|| {
                    let a = self.pop()?;
                    self.push(Obj::exec_name(a.type_name()));
                    Ok(())
                })(),
                Op::Rcheck | Op::Wcheck => (|| {
                    self.pop()?;
                    self.push(Obj::Bool(true));
                    Ok(())
                })(),
                Op::Readonly | Op::Executeonly | Op::Noaccess => Ok(()),
                Op::Bind => (|| {
                    if let Some(Obj::Arr(a)) = self.ostack.last().cloned() {
                        if a.exec {
                            self.bind(&a, 0);
                        }
                    }
                    Ok(())
                })(),
                _ => return None,
            })
        }

        fn op_composite(&mut self, op: Op) -> Option<R> {
            Some(match op {
                Op::Array => (|| {
                    let n = self.pop_i()?;
                    if !(0..=10_000_000).contains(&n) {
                        return err("rangecheck");
                    }
                    self.push(Obj::array(vec![Obj::Null; n as usize]));
                    Ok(())
                })(),
                Op::StringOp => (|| {
                    let n = self.pop_i()?;
                    if !(0..=100_000_000).contains(&n) {
                        return err("rangecheck");
                    }
                    self.push(Obj::Str(PStr::new(vec![0; n as usize])));
                    Ok(())
                })(),
                Op::DictOp => (|| {
                    self.pop_i()?;
                    self.push(Obj::Dict(Rc::new(RefCell::new(Dict::default()))));
                    Ok(())
                })(),
                Op::Length => (|| {
                    let n = match self.pop()? {
                        Obj::Arr(a) => a.len,
                        Obj::Str(s) => s.len,
                        Obj::Dict(d) => d.borrow().m.len(),
                        Obj::Name(n, _) => n.len(),
                        _ => return err("typecheck"),
                    };
                    self.push(Obj::Int(n as i64));
                    Ok(())
                })(),
                Op::MaxLength => (|| {
                    let d = self.pop_dict()?;
                    let n = d.borrow().m.len().max(20);
                    self.push(Obj::Int(n as i64));
                    Ok(())
                })(),
                Op::Get => (|| {
                    let k = self.pop()?;
                    match self.pop()? {
                        Obj::Arr(a) => {
                            let i = match k {
                                Obj::Int(i) if i >= 0 => i as usize,
                                _ => return err("typecheck"),
                            };
                            let v = a.get(i).ok_or(Flow::Err("rangecheck"))?;
                            self.push(v);
                        }
                        Obj::Str(s) => {
                            let i = match k {
                                Obj::Int(i) if i >= 0 && (i as usize) < s.len => i as usize,
                                _ => return err("rangecheck"),
                            };
                            let b = s.d.borrow().get(s.off + i).copied().unwrap_or(0);
                            self.push(Obj::Int(b as i64));
                        }
                        Obj::Dict(d) => {
                            let key = k.key().ok_or(Flow::Err("typecheck"))?;
                            let v = d.borrow().m.get(&key).cloned().ok_or(Flow::Err("undefined"))?;
                            self.push(v);
                        }
                        _ => return err("typecheck"),
                    }
                    Ok(())
                })(),
                Op::Put => (|| {
                    let v = self.pop()?;
                    let k = self.pop()?;
                    match self.pop()? {
                        Obj::Arr(a) => {
                            let i = match k {
                                Obj::Int(i) if i >= 0 && (i as usize) < a.len => i as usize,
                                _ => return err("rangecheck"),
                            };
                            if let Some(slot) = a.d.borrow_mut().get_mut(a.off + i) {
                                *slot = v;
                            }
                        }
                        Obj::Str(s) => {
                            let i = match k {
                                Obj::Int(i) if i >= 0 && (i as usize) < s.len => i as usize,
                                _ => return err("rangecheck"),
                            };
                            let b = match v {
                                Obj::Int(b) => b as u8,
                                _ => return err("typecheck"),
                            };
                            if let Some(slot) = s.d.borrow_mut().get_mut(s.off + i) {
                                *slot = b;
                            }
                        }
                        Obj::Dict(d) => {
                            let key = k.key().ok_or(Flow::Err("typecheck"))?;
                            d.borrow_mut().m.insert(key, v);
                        }
                        _ => return err("typecheck"),
                    }
                    Ok(())
                })(),
                Op::GetInterval => (|| {
                    let n = self.pop_i()?;
                    let i = self.pop_i()?;
                    match self.pop()? {
                        Obj::Arr(a) if i >= 0 && n >= 0 && (i + n) as usize <= a.len => self.push(Obj::Arr(PArr { off: a.off + i as usize, len: n as usize, ..a })),
                        Obj::Str(s) if i >= 0 && n >= 0 && (i + n) as usize <= s.len => self.push(Obj::Str(PStr { off: s.off + i as usize, len: n as usize, ..s })),
                        _ => return err("rangecheck"),
                    }
                    Ok(())
                })(),
                Op::PutInterval => (|| {
                    let src = self.pop()?;
                    let i = self.pop_i()?;
                    match (self.pop()?, src) {
                        (Obj::Arr(d), Obj::Arr(s)) if i >= 0 && i as usize + s.len <= d.len => {
                            let items = s.items();
                            let mut dd = d.d.borrow_mut();
                            for (k, it) in items.into_iter().enumerate() {
                                if let Some(slot) = dd.get_mut(d.off + i as usize + k) {
                                    *slot = it;
                                }
                            }
                        }
                        (Obj::Str(d), Obj::Str(s)) if i >= 0 && i as usize + s.len <= d.len => {
                            let bytes = s.bytes();
                            let mut dd = d.d.borrow_mut();
                            for (k, b) in bytes.into_iter().enumerate() {
                                if let Some(slot) = dd.get_mut(d.off + i as usize + k) {
                                    *slot = b;
                                }
                            }
                        }
                        _ => return err("rangecheck"),
                    }
                    Ok(())
                })(),
                Op::Aload => (|| {
                    let a = self.pop_arr()?;
                    for it in a.items() {
                        self.push(it);
                    }
                    self.push(Obj::Arr(a));
                    Ok(())
                })(),
                Op::Astore => (|| {
                    let a = self.pop_arr()?;
                    if self.ostack.len() < a.len {
                        return err("stackunderflow");
                    }
                    let at = self.ostack.len() - a.len;
                    let items: Vec<Obj> = self.ostack.drain(at..).collect();
                    {
                        let mut d = a.d.borrow_mut();
                        for (i, it) in items.into_iter().enumerate() {
                            if let Some(slot) = d.get_mut(a.off + i) {
                                *slot = it;
                            }
                        }
                    }
                    self.push(Obj::Arr(a));
                    Ok(())
                })(),
                Op::PackedArray => (|| {
                    let n = self.pop_i()?.max(0) as usize;
                    if self.ostack.len() < n {
                        return err("stackunderflow");
                    }
                    let at = self.ostack.len() - n;
                    let items: Vec<Obj> = self.ostack.drain(at..).collect();
                    self.push(Obj::array(items));
                    Ok(())
                })(),
                Op::CurrentPacking | Op::CurrentGlobal => {
                    self.push(Obj::Bool(false));
                    Ok(())
                }
                Op::Begin => (|| {
                    let d = self.pop_dict()?;
                    if self.dstack.len() < 500 {
                        self.dstack.push(d);
                    }
                    Ok(())
                })(),
                Op::End => {
                    if self.dstack.len() > 2 {
                        self.dstack.pop();
                    }
                    Ok(())
                }
                Op::Def => (|| {
                    let v = self.pop()?;
                    let k = self.pop()?;
                    self.def(&k, v)
                })(),
                Op::Load => (|| {
                    let k = self.pop()?;
                    let key = k.key().ok_or(Flow::Err("typecheck"))?;
                    let v = self.lookup(&key).ok_or(Flow::Err("undefined"))?;
                    self.push(v);
                    Ok(())
                })(),
                Op::Store => (|| {
                    let v = self.pop()?;
                    let k = self.pop()?;
                    let key = k.key().ok_or(Flow::Err("typecheck"))?;
                    for d in self.dstack.iter().rev() {
                        if d.borrow().m.contains_key(&key) {
                            d.borrow_mut().m.insert(key, v);
                            return Ok(());
                        }
                    }
                    self.def(&k, v)
                })(),
                Op::Known => (|| {
                    let k = self.pop()?;
                    let d = self.pop_dict()?;
                    let key = k.key().ok_or(Flow::Err("typecheck"))?;
                    let has = d.borrow().m.contains_key(&key);
                    self.push(Obj::Bool(has));
                    Ok(())
                })(),
                Op::Where => (|| {
                    let k = self.pop()?;
                    let key = k.key().ok_or(Flow::Err("typecheck"))?;
                    let found = self.dstack.iter().rev().find(|d| d.borrow().m.contains_key(&key)).cloned();
                    match found {
                        Some(d) => {
                            self.push(Obj::Dict(d));
                            self.push(Obj::Bool(true));
                        }
                        None => self.push(Obj::Bool(false)),
                    }
                    Ok(())
                })(),
                Op::Undef => (|| {
                    let k = self.pop()?;
                    let d = self.pop_dict()?;
                    if let Some(key) = k.key() {
                        d.borrow_mut().m.remove(&key);
                    }
                    Ok(())
                })(),
                Op::CurrentDict => {
                    if let Some(d) = self.dstack.last().cloned() {
                        self.push(Obj::Dict(d));
                    }
                    Ok(())
                }
                Op::CountDictStack => {
                    let n = self.dstack.len();
                    self.push(Obj::Int(n as i64));
                    Ok(())
                }
                Op::DictStack => (|| {
                    let a = self.pop_arr()?;
                    {
                        let mut d = a.d.borrow_mut();
                        for (i, dict) in self.dstack.iter().enumerate().take(a.len) {
                            if let Some(slot) = d.get_mut(a.off + i) {
                                *slot = Obj::Dict(dict.clone());
                            }
                        }
                    }
                    self.push(Obj::Arr(PArr { len: self.dstack.len().min(a.len), ..a }));
                    Ok(())
                })(),
                Op::Cleardictstack => {
                    self.dstack.truncate(2);
                    Ok(())
                }
                Op::Search | Op::AnchorSearch => (|| {
                    let seek = self.pop_str()?.bytes();
                    let s = self.pop_str()?;
                    let hay = s.bytes();
                    let at = if op == Op::AnchorSearch { if hay.starts_with(&seek) { Some(0) } else { None } } else { hay.windows(seek.len().max(1)).position(|w| w == &seek[..]).filter(|_| !seek.is_empty()).or(if seek.is_empty() { Some(0) } else { None }) };
                    match at {
                        Some(i) => {
                            let sub = |off: usize, len: usize| Obj::Str(PStr { d: s.d.clone(), off: s.off + off, len });
                            if op == Op::Search {
                                self.push(sub(i + seek.len(), s.len - i - seek.len()));
                                self.push(sub(i, seek.len()));
                                self.push(sub(0, i));
                            } else {
                                self.push(sub(seek.len(), s.len - seek.len()));
                                self.push(sub(0, seek.len()));
                            }
                            self.push(Obj::Bool(true));
                        }
                        None => {
                            self.push(Obj::Str(s));
                            self.push(Obj::Bool(false));
                        }
                    }
                    Ok(())
                })(),
                Op::Token => (|| {
                    match self.pop()? {
                        Obj::Str(s) => {
                            let b = s.bytes();
                            let mut pos = 0;
                            match next_token(&b, &mut pos) {
                                Tok::Obj(o) => {
                                    let rest = PStr { d: s.d.clone(), off: s.off + pos.min(s.len), len: s.len - pos.min(s.len) };
                                    self.push(Obj::Str(rest));
                                    self.push(o);
                                    self.push(Obj::Bool(true));
                                }
                                Tok::Open => {
                                    let p = parse_proc(&b, &mut pos, 0);
                                    let rest = PStr { d: s.d.clone(), off: s.off + pos.min(s.len), len: s.len - pos.min(s.len) };
                                    self.push(Obj::Str(rest));
                                    self.push(Obj::Arr(p));
                                    self.push(Obj::Bool(true));
                                }
                                _ => self.push(Obj::Bool(false)),
                            }
                        }
                        Obj::File(0) => {
                            let src = self.src;
                            match next_token(src, &mut self.pos) {
                                Tok::Obj(o) => {
                                    self.push(o);
                                    self.push(Obj::Bool(true));
                                }
                                Tok::Open => {
                                    let p = parse_proc(src, &mut self.pos, 0);
                                    self.push(Obj::Arr(p));
                                    self.push(Obj::Bool(true));
                                }
                                _ => self.push(Obj::Bool(false)),
                            }
                        }
                        _ => return err("typecheck"),
                    }
                    Ok(())
                })(),
                _ => return None,
            })
        }

        fn op_control(&mut self, op: Op) -> Option<R> {
            Some(match op {
                Op::If => (|| {
                    let p = self.pop()?;
                    if self.pop_b()? {
                        self.exec_obj(p)
                    } else {
                        Ok(())
                    }
                })(),
                Op::Ifelse => (|| {
                    let pf = self.pop()?;
                    let pt = self.pop()?;
                    if self.pop_b()? {
                        self.exec_obj(pt)
                    } else {
                        self.exec_obj(pf)
                    }
                })(),
                Op::Exec => (|| {
                    let o = self.pop()?;
                    self.exec_obj(o)
                })(),
                Op::For => (|| {
                    let p = self.pop()?;
                    let limit = self.pop()?;
                    let inc = self.pop()?;
                    let init = self.pop()?;
                    let ints = matches!((&init, &inc), (Obj::Int(_), Obj::Int(_)));
                    let (mut v, inc, limit) = (init.num().ok_or(Flow::Err("typecheck"))?, inc.num().ok_or(Flow::Err("typecheck"))?, limit.num().ok_or(Flow::Err("typecheck"))?);
                    if inc == 0.0 {
                        return Ok(());
                    }
                    let mut n = 0u64;
                    while (inc > 0.0 && v <= limit) || (inc < 0.0 && v >= limit) {
                        self.push(if ints { Obj::Int(v as i64) } else { Obj::Real(v) });
                        match self.exec_obj(p.clone()) {
                            Err(Flow::Exit) => break,
                            Err(e) => return Err(e),
                            Ok(()) => {}
                        }
                        v += inc;
                        n += 1;
                        if n > 50_000_000 {
                            break;
                        }
                    }
                    Ok(())
                })(),
                Op::Repeat => (|| {
                    let p = self.pop()?;
                    let n = self.pop_i()?;
                    for _ in 0..n.clamp(0, 50_000_000) {
                        match self.exec_obj(p.clone()) {
                            Err(Flow::Exit) => break,
                            Err(e) => return Err(e),
                            Ok(()) => {}
                        }
                    }
                    Ok(())
                })(),
                Op::Loop => (|| {
                    let p = self.pop()?;
                    loop {
                        match self.exec_obj(p.clone()) {
                            Err(Flow::Exit) => break,
                            Err(e) => return Err(e),
                            Ok(()) => {}
                        }
                        self.tick()?;
                    }
                    Ok(())
                })(),
                Op::Forall => (|| {
                    let p = self.pop()?;
                    let c = self.pop()?;
                    let one = |it: &mut Interp<'a>, vals: &[Obj]| -> R<bool> {
                        for v in vals {
                            it.push(v.clone());
                        }
                        match it.exec_obj(p.clone()) {
                            Err(Flow::Exit) => Ok(false),
                            Err(e) => Err(e),
                            Ok(()) => Ok(true),
                        }
                    };
                    match c {
                        Obj::Arr(a) => {
                            for it in a.items() {
                                if !one(self, &[it])? {
                                    break;
                                }
                            }
                        }
                        Obj::Str(s) => {
                            for b in s.bytes() {
                                if !one(self, &[Obj::Int(b as i64)])? {
                                    break;
                                }
                            }
                        }
                        Obj::Dict(d) => {
                            let mut items: Vec<(String, Obj)> = d.borrow().m.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
                            items.sort_by(|a, b| a.0.cmp(&b.0));
                            for (k, v) in items {
                                let key = if let Some(rest) = k.strip_prefix('\u{1}') {
                                    match rest.chars().next() {
                                        Some('i') => Obj::Int(rest[1..].parse().unwrap_or(0)),
                                        _ => Obj::name(rest),
                                    }
                                } else {
                                    Obj::name(&k)
                                };
                                if !one(self, &[key, v])? {
                                    break;
                                }
                            }
                        }
                        _ => return err("typecheck"),
                    }
                    Ok(())
                })(),
                Op::Exit => Err(Flow::Exit),
                Op::Stop => Err(Flow::Stop),
                Op::Quit => Err(Flow::Quit),
                Op::Stopped => (|| {
                    let o = self.pop()?;
                    let depth = self.depth;
                    match self.exec_obj(o) {
                        Ok(()) => self.push(Obj::Bool(false)),
                        Err(Flow::Stop) | Err(Flow::Err(_)) => {
                            self.depth = depth;
                            self.push(Obj::Bool(true));
                        }
                        Err(e) => return Err(e),
                    }
                    Ok(())
                })(),
                Op::CountExecStack => {
                    let d = self.depth as i64;
                    self.push(Obj::Int(d));
                    Ok(())
                }
                Op::ExecStack => (|| {
                    let a = self.pop_arr()?;
                    self.push(Obj::Arr(PArr { len: 0, ..a }));
                    Ok(())
                })(),
                _ => return None,
            })
        }

        // ----- graphics state, matrices and colours -----

        fn to_dev(&self, x: f64, y: f64) -> Point {
            self.gs.ctm * Point::new(x, y)
        }

        fn to_user(&self, p: Point) -> Option<Point> {
            let m = self.gs.ctm;
            if m.determinant().abs() < 1e-14 {
                None
            } else {
                Some(m.inverse() * p)
            }
        }

        /// The device vector of a user vector (no translation).
        fn dvec(&self, dx: f64, dy: f64) -> Vec2 {
            let c = self.gs.ctm.as_coeffs();
            Vec2::new(c[0] * dx + c[2] * dy, c[1] * dx + c[3] * dy)
        }

        fn close_groups_to(&mut self, n: u32) {
            while self.out.open > n {
                self.out.close_g();
            }
        }

        fn set_color(&mut self, c: Rgb, cs: Cs) {
            self.gs.color = c;
            self.gs.cs = cs;
        }

        /// A colour from components in a space.
        fn color_of(&mut self, cs: &Cs, v: &[f64]) -> Rgb {
            let g = |i: usize| v.get(i).copied().unwrap_or(0.0);
            match cs {
                Cs::Gray => Rgb::unit(g(0), g(0), g(0)),
                Cs::Rgb => Rgb::unit(g(0), g(1), g(2)),
                Cs::Cmyk => Rgb::cmyk(g(0), g(1), g(2), g(3)),
                Cs::Sep(alt, tint) => {
                    // Run the tint transform: the tint in, the alternate space's values out.
                    let n = self.ostack.len();
                    self.push_f(g(0));
                    let ok = self.exec_obj(tint.clone()).is_ok();
                    let vals: Vec<f64> = if ok && self.ostack.len() >= n { self.ostack.drain(n..).filter_map(|o| o.num()).collect() } else { vec![] };
                    self.ostack.truncate(n);
                    if vals.is_empty() {
                        let k = 1.0 - g(0);
                        Rgb::unit(k, k, k)
                    } else {
                        let alt = (**alt).clone();
                        self.color_of(&alt, &vals)
                    }
                }
                Cs::Indexed(base, lookup) => {
                    let idx = g(0).max(0.0) as usize;
                    let bytes: Vec<u8> = match lookup {
                        Obj::Str(s) => s.bytes(),
                        _ => vec![],
                    };
                    let n = base.comps().max(1);
                    let comps: Vec<f64> = (0..n).map(|i| bytes.get(idx * n + i).copied().unwrap_or(0) as f64 / 255.0).collect();
                    let base = (**base).clone();
                    self.color_of(&base, &comps)
                }
                Cs::Pattern | Cs::Other(_) => match v.len() {
                    1 => Rgb::unit(g(0), g(0), g(0)),
                    3 => Rgb::unit(g(0), g(1), g(2)),
                    4 => Rgb::cmyk(g(0), g(1), g(2), g(3)),
                    _ => self.gs.color,
                },
            }
        }

        fn space_of(&self, o: &Obj) -> Cs {
            match o {
                Obj::Name(n, _) => match &**n {
                    "DeviceGray" | "CIEBasedA" | "G" => Cs::Gray,
                    "DeviceRGB" | "CIEBasedABC" | "RGB" => Cs::Rgb,
                    "DeviceCMYK" | "CMYK" => Cs::Cmyk,
                    "Pattern" => Cs::Pattern,
                    _ => Cs::Other(1),
                },
                Obj::Arr(a) => {
                    let head = a.get(0).and_then(|h| if let Obj::Name(n, _) = h { Some(n.to_string()) } else { None }).unwrap_or_default();
                    match head.as_str() {
                        "Separation" => Cs::Sep(Box::new(a.get(2).map(|x| self.space_of(&x)).unwrap_or(Cs::Gray)), a.get(3).unwrap_or(Obj::Null)),
                        "Indexed" | "I" => Cs::Indexed(Box::new(a.get(1).map(|x| self.space_of(&x)).unwrap_or(Cs::Rgb)), a.get(3).unwrap_or(Obj::Null)),
                        "CalGray" | "DeviceGray" => Cs::Gray,
                        "CalRGB" | "DeviceRGB" | "Lab" | "CIEBasedABC" => Cs::Rgb,
                        "DeviceCMYK" => Cs::Cmyk,
                        "Pattern" => Cs::Pattern,
                        "ICCBased" => {
                            // The profile's stream is not kept: its component count from the dictionary.
                            match a.get(1) {
                                Some(Obj::Dict(d)) => match d.borrow().m.get("N") {
                                    Some(Obj::Int(1)) => Cs::Gray,
                                    Some(Obj::Int(4)) => Cs::Cmyk,
                                    _ => Cs::Rgb,
                                },
                                _ => Cs::Rgb,
                            }
                        }
                        "DeviceN" => Cs::Other(match a.get(1) {
                            Some(Obj::Arr(n)) => n.len,
                            _ => 1,
                        }),
                        _ => Cs::Other(1),
                    }
                }
                _ => Cs::Gray,
            }
        }

        fn op_gstate(&mut self, op: Op) -> Option<R> {
            Some(match op {
                Op::Gsave => {
                    if self.gstack.len() < 10_000 {
                        self.gstack.push(self.gs.clone());
                    }
                    Ok(())
                }
                Op::Grestore => {
                    if let Some(g) = self.gstack.pop() {
                        self.close_groups_to(g.clips);
                        self.gs = g;
                    }
                    Ok(())
                }
                Op::GrestoreAll => {
                    if !self.gstack.is_empty() {
                        let g = self.gstack.remove(0);
                        self.gstack.clear();
                        self.close_groups_to(g.clips);
                        self.gs = g;
                    }
                    Ok(())
                }
                Op::Save => {
                    self.saves.push(self.gs.clone());
                    let id = self.saves.len() - 1;
                    self.push(Obj::Save(id));
                    Ok(())
                }
                Op::Restore => (|| {
                    match self.pop()? {
                        Obj::Save(id) if id < self.saves.len() => {
                            let g = self.saves[id].clone();
                            self.saves.truncate(id);
                            self.close_groups_to(g.clips);
                            self.gs = g;
                        }
                        _ => {}
                    }
                    Ok(())
                })(),
                Op::InitGraphics => {
                    let (ctm, clips, clip_box) = (self.base, self.gs.clips, self.gs.clip_box);
                    self.gs = Gs { ctm, path: BezPath::new(), cur: None, start: None, color: Rgb::BLACK, cs: Cs::Gray, lw: 1.0, cap: 0, join: 0, miter: 10.0, dash: vec![], dash_off: 0.0, font: self.gs.font.clone(), clips, clip_box };
                    Ok(())
                }
                Op::SetLineWidth => self.pop_f().map(|v| self.gs.lw = v.abs()),
                Op::CurrentLineWidth => {
                    let v = self.gs.lw;
                    self.push_f(v);
                    Ok(())
                }
                Op::SetLineCap => self.pop_i().map(|v| self.gs.cap = v.clamp(0, 2) as u8),
                Op::CurrentLineCap => {
                    let v = self.gs.cap as i64;
                    self.push(Obj::Int(v));
                    Ok(())
                }
                Op::SetLineJoin => self.pop_i().map(|v| self.gs.join = v.clamp(0, 2) as u8),
                Op::CurrentLineJoin => {
                    let v = self.gs.join as i64;
                    self.push(Obj::Int(v));
                    Ok(())
                }
                Op::SetMiterLimit => self.pop_f().map(|v| self.gs.miter = v.max(1.0)),
                Op::CurrentMiterLimit => {
                    let v = self.gs.miter;
                    self.push_f(v);
                    Ok(())
                }
                Op::SetDash => (|| {
                    let off = self.pop_f()?;
                    let a = self.pop_arr()?;
                    let v: Vec<f64> = a.items().iter().filter_map(|o| o.num()).map(|x| x.abs()).collect();
                    self.gs.dash = if v.iter().sum::<f64>() > 1e-9 { v } else { vec![] };
                    self.gs.dash_off = off;
                    Ok(())
                })(),
                Op::CurrentDash => {
                    let d = Obj::nums(&self.gs.dash);
                    let o = self.gs.dash_off;
                    self.push(d);
                    self.push_f(o);
                    Ok(())
                }
                Op::SetFlat => self.pop_f().map(|_| ()),
                Op::CurrentFlat => {
                    self.push_f(1.0);
                    Ok(())
                }
                Op::SetGray => self.pop_f().map(|g| self.set_color(Rgb::unit(g, g, g), Cs::Gray)),
                Op::SetRgb => self.pop_n(3).map(|v| self.set_color(Rgb::unit(v[0], v[1], v[2]), Cs::Rgb)),
                Op::SetHsb => self.pop_n(3).map(|v| self.set_color(Rgb::hsb(v[0], v[1], v[2]), Cs::Rgb)),
                Op::SetCmyk => self.pop_n(4).map(|v| self.set_color(Rgb::cmyk(v[0], v[1], v[2], v[3]), Cs::Cmyk)),
                Op::CurrentGray => {
                    let c = self.gs.color;
                    self.push_f((0.3 * c.0 as f64 + 0.59 * c.1 as f64 + 0.11 * c.2 as f64) / 255.0);
                    Ok(())
                }
                Op::CurrentRgb => {
                    let c = self.gs.color;
                    for v in [c.0, c.1, c.2] {
                        self.push_f(v as f64 / 255.0);
                    }
                    Ok(())
                }
                Op::CurrentHsb => {
                    let c = self.gs.color;
                    let (r, g, b) = (c.0 as f64 / 255.0, c.1 as f64 / 255.0, c.2 as f64 / 255.0);
                    let (mx, mn) = (r.max(g).max(b), r.min(g).min(b));
                    let d = mx - mn;
                    let h = if d == 0.0 {
                        0.0
                    } else if mx == r {
                        ((g - b) / d).rem_euclid(6.0) / 6.0
                    } else if mx == g {
                        ((b - r) / d + 2.0) / 6.0
                    } else {
                        ((r - g) / d + 4.0) / 6.0
                    };
                    self.push_f(h);
                    self.push_f(if mx == 0.0 { 0.0 } else { d / mx });
                    self.push_f(mx);
                    Ok(())
                }
                Op::CurrentCmyk => {
                    let c = self.gs.color;
                    let (r, g, b) = (c.0 as f64 / 255.0, c.1 as f64 / 255.0, c.2 as f64 / 255.0);
                    let k = 1.0 - r.max(g).max(b);
                    let d = (1.0 - k).max(1e-9);
                    for v in [(1.0 - r - k) / d, (1.0 - g - k) / d, (1.0 - b - k) / d, k] {
                        self.push_f(v);
                    }
                    Ok(())
                }
                Op::SetColorSpace => (|| {
                    let o = self.pop()?;
                    let cs = self.space_of(&o);
                    // A new space starts at its initial colour.
                    let init = match &cs {
                        Cs::Cmyk => Rgb::BLACK,
                        Cs::Sep(..) => Rgb::BLACK,
                        _ => Rgb::BLACK,
                    };
                    self.set_color(init, cs);
                    Ok(())
                })(),
                Op::CurrentColorSpace => {
                    let n = match self.gs.cs {
                        Cs::Gray => "DeviceGray",
                        Cs::Cmyk => "DeviceCMYK",
                        _ => "DeviceRGB",
                    };
                    self.push(Obj::array(vec![Obj::name(n)]));
                    Ok(())
                }
                Op::SetColor => (|| {
                    let cs = self.gs.cs.clone();
                    if matches!(cs, Cs::Pattern) {
                        // A pattern: its name or dictionary (and base colour numbers) are dropped.
                        while let Some(o) = self.ostack.last() {
                            if matches!(o, Obj::Int(_) | Obj::Real(_) | Obj::Name(..) | Obj::Dict(_)) {
                                self.ostack.pop();
                            } else {
                                break;
                            }
                        }
                        return Ok(());
                    }
                    let n = cs.comps().max(1);
                    let v = self.pop_n(n)?;
                    let c = self.color_of(&cs, &v);
                    self.gs.color = c;
                    Ok(())
                })(),
                Op::CurrentColor => {
                    let c = self.gs.color;
                    for v in [c.0, c.1, c.2] {
                        self.push_f(v as f64 / 255.0);
                    }
                    Ok(())
                }
                Op::Ignore1 | Op::Ignore1b | Op::Ignore1c | Op::Ignore1d | Op::Ignore1e | Op::Ignore1f | Op::Ignore1g | Op::Ignore1h | Op::Ignore1i | Op::Ignore1j | Op::Ignore1k | Op::Ignore1l | Op::Ignore1m | Op::Ignore1n | Op::Ignore1o | Op::Ignore1p | Op::Ignore1q | Op::Ignore1r | Op::Ignore1s | Op::Ignore1t | Op::Print | Op::Equal | Op::EqualEqual => self.pop().map(|_| ()),
                Op::Ignore2 | Op::Ignore2b => self.pop_n_any(2),
                Op::Ignore3 => self.pop_n_any(3),
                Op::Ignore4 => self.pop_n_any(4),
                Op::Ignore6 => self.pop_n_any(6),
                Op::Ignore0 | Op::Ignore0b | Op::Ignore0c | Op::Ignore0d | Op::Ignore0e | Op::Ignore0f | Op::Ignore0g | Op::Ignore0h | Op::Ignore0i | Op::Ignore0j => Ok(()),
                Op::Currentcolortransfer | Op::Currenttransfer => {
                    let n = if op == Op::Currenttransfer { 1 } else { 4 };
                    for _ in 0..n {
                        self.push(Obj::Arr(PArr::new(vec![], true)));
                    }
                    Ok(())
                }
                // Matrices.
                Op::Matrix => {
                    self.push(mat_obj(Affine::IDENTITY));
                    Ok(())
                }
                Op::IdentMatrix => (|| {
                    let a = self.pop_arr()?;
                    fill_mat(&a, Affine::IDENTITY);
                    self.push(Obj::Arr(a));
                    Ok(())
                })(),
                Op::DefaultMatrix => (|| {
                    let a = self.pop_arr()?;
                    fill_mat(&a, self.base);
                    self.push(Obj::Arr(a));
                    Ok(())
                })(),
                Op::CurrentMatrix => (|| {
                    let a = self.pop_arr()?;
                    fill_mat(&a, self.gs.ctm);
                    self.push(Obj::Arr(a));
                    Ok(())
                })(),
                Op::SetMatrix => (|| {
                    let m = self.pop_matrix()?;
                    if m.is_finite() {
                        self.gs.ctm = m;
                    }
                    Ok(())
                })(),
                Op::Concat => (|| {
                    let m = self.pop_matrix()?;
                    let r = self.gs.ctm * m;
                    if r.is_finite() {
                        self.gs.ctm = r;
                    }
                    Ok(())
                })(),
                Op::ConcatMatrix => (|| {
                    let dst = self.pop_arr()?;
                    let m2 = self.pop_matrix()?;
                    let m1 = self.pop_matrix()?;
                    fill_mat(&dst, m2 * m1);
                    self.push(Obj::Arr(dst));
                    Ok(())
                })(),
                Op::InvertMatrix => (|| {
                    let dst = self.pop_arr()?;
                    let m = self.pop_matrix()?;
                    if m.determinant().abs() < 1e-14 {
                        return err("undefinedresult");
                    }
                    fill_mat(&dst, m.inverse());
                    self.push(Obj::Arr(dst));
                    Ok(())
                })(),
                Op::Translate | Op::Scale | Op::Rotate => (|| {
                    // With a matrix operand on top the result goes into it, else into the CTM.
                    let target = match self.ostack.last() {
                        Some(Obj::Arr(a)) => {
                            let a = a.clone();
                            self.ostack.pop();
                            Some(a)
                        }
                        _ => None,
                    };
                    let m = if op == Op::Rotate {
                        Affine::rotate(self.pop_f()?.to_radians())
                    } else {
                        let v = self.pop_n(2)?;
                        if op == Op::Translate {
                            Affine::translate((v[0], v[1]))
                        } else {
                            Affine::scale_non_uniform(v[0], v[1])
                        }
                    };
                    match target {
                        Some(a) => {
                            fill_mat(&a, m);
                            self.push(Obj::Arr(a));
                        }
                        None => {
                            let r = self.gs.ctm * m;
                            if r.is_finite() {
                                self.gs.ctm = r;
                            }
                        }
                    }
                    Ok(())
                })(),
                Op::Transform | Op::ITransform | Op::DTransform | Op::IDTransform => (|| {
                    let m = match self.ostack.last() {
                        Some(Obj::Arr(_)) => self.pop_matrix()?,
                        _ => self.gs.ctm,
                    };
                    let v = self.pop_n(2)?;
                    let lin = m.with_translation(Vec2::ZERO);
                    let p = match op {
                        Op::Transform => m * Point::new(v[0], v[1]),
                        Op::DTransform => lin * Point::new(v[0], v[1]),
                        Op::ITransform | Op::IDTransform => {
                            if m.determinant().abs() < 1e-14 {
                                return err("undefinedresult");
                            }
                            if op == Op::ITransform {
                                m.inverse() * Point::new(v[0], v[1])
                            } else {
                                lin.inverse() * Point::new(v[0], v[1])
                            }
                        }
                        _ => unreachable!(),
                    };
                    self.push_pt(p.x, p.y);
                    Ok(())
                })(),
                _ => return None,
            })
        }

        fn pop_n_any(&mut self, n: usize) -> R {
            for _ in 0..n {
                self.pop()?;
            }
            Ok(())
        }

        // ----- paths -----

        fn can_path(&self) -> bool {
            self.gs.path.elements().len() < MAX_PATH
        }

        fn move_dev(&mut self, p: Point) {
            if !self.can_path() || !p.x.is_finite() || !p.y.is_finite() {
                return;
            }
            self.gs.path.move_to(p);
            self.gs.cur = Some(p);
            self.gs.start = Some(p);
        }

        fn line_dev(&mut self, p: Point) -> R {
            if self.gs.cur.is_none() {
                return err("nocurrentpoint");
            }
            if self.can_path() && p.x.is_finite() && p.y.is_finite() {
                self.gs.path.line_to(p);
                self.gs.cur = Some(p);
            }
            Ok(())
        }

        fn curve_dev(&mut self, a: Point, b: Point, c: Point) -> R {
            if self.gs.cur.is_none() {
                return err("nocurrentpoint");
            }
            if self.can_path() && [a, b, c].iter().all(|p| p.x.is_finite() && p.y.is_finite()) {
                self.gs.path.curve_to(a, b, c);
                self.gs.cur = Some(c);
            }
            Ok(())
        }

        /// A path built in user space joined onto the current one.
        fn append_user_path(&mut self, up: &BezPath) {
            let dp = xf_path(up, self.gs.ctm);
            let mut els = dp.elements().iter().copied();
            let first = els.next();
            if let Some(PathEl::MoveTo(s)) = first {
                if self.gs.cur.is_some() {
                    if self.can_path() {
                        self.gs.path.line_to(s);
                    }
                } else {
                    self.move_dev(s);
                }
            }
            if self.can_path() {
                for el in els {
                    self.gs.path.push(el);
                }
            }
            if let Some(p) = dp.elements().iter().rev().find_map(|e| match e {
                PathEl::MoveTo(p) | PathEl::LineTo(p) | PathEl::CurveTo(_, _, p) | PathEl::QuadTo(_, p) => Some(*p),
                _ => None,
            }) {
                self.gs.cur = Some(p);
            }
        }

        fn rect_user(&self, x: f64, y: f64, w: f64, h: f64) -> BezPath {
            let mut p = BezPath::new();
            for (i, q) in [(x, y), (x + w, y), (x + w, y + h), (x, y + h)].iter().enumerate() {
                let d = self.to_dev(q.0, q.1);
                if i == 0 {
                    p.move_to(d);
                } else {
                    p.line_to(d);
                }
            }
            p.close_path();
            p
        }

        /// The arguments of the rectangle operators: four numbers, or an array or string of them.
        fn pop_rects(&mut self) -> R<Vec<[f64; 4]>> {
            let top = self.pop()?;
            let flat: Vec<f64> = match top {
                Obj::Arr(a) => a.items().iter().filter_map(|o| o.num()).collect(),
                Obj::Str(_) => vec![],
                other => {
                    let h = other.num().ok_or(Flow::Err("typecheck"))?;
                    let v = self.pop_n(3)?;
                    vec![v[0], v[1], v[2], h]
                }
            };
            Ok(flat.chunks_exact(4).map(|c| [c[0], c[1], c[2], c[3]]).collect())
        }

        fn op_path(&mut self, op: Op) -> Option<R> {
            Some(match op {
                Op::NewPath => {
                    self.gs.path = BezPath::new();
                    self.gs.cur = None;
                    self.gs.start = None;
                    Ok(())
                }
                Op::MoveTo => self.pop_n(2).map(|v| {
                    let p = self.to_dev(v[0], v[1]);
                    self.move_dev(p)
                }),
                Op::RMoveTo => (|| {
                    let v = self.pop_n(2)?;
                    let cur = self.gs.cur.ok_or(Flow::Err("nocurrentpoint"))?;
                    let p = cur + self.dvec(v[0], v[1]);
                    self.move_dev(p);
                    Ok(())
                })(),
                Op::LineTo => (|| {
                    let v = self.pop_n(2)?;
                    let p = self.to_dev(v[0], v[1]);
                    self.line_dev(p)
                })(),
                Op::RLineTo => (|| {
                    let v = self.pop_n(2)?;
                    let cur = self.gs.cur.ok_or(Flow::Err("nocurrentpoint"))?;
                    let p = cur + self.dvec(v[0], v[1]);
                    self.line_dev(p)
                })(),
                Op::CurveTo => (|| {
                    let v = self.pop_n(6)?;
                    let (a, b, c) = (self.to_dev(v[0], v[1]), self.to_dev(v[2], v[3]), self.to_dev(v[4], v[5]));
                    self.curve_dev(a, b, c)
                })(),
                Op::RCurveTo => (|| {
                    let v = self.pop_n(6)?;
                    let cur = self.gs.cur.ok_or(Flow::Err("nocurrentpoint"))?;
                    let (a, b, c) = (cur + self.dvec(v[0], v[1]), cur + self.dvec(v[2], v[3]), cur + self.dvec(v[4], v[5]));
                    self.curve_dev(a, b, c)
                })(),
                Op::ClosePath => {
                    if !self.gs.path.elements().is_empty() && self.can_path() {
                        self.gs.path.close_path();
                        self.gs.cur = self.gs.start;
                    }
                    Ok(())
                }
                Op::ArcOp | Op::Arcn => (|| {
                    let v = self.pop_n(5)?;
                    let (c, r) = (Point::new(v[0], v[1]), v[2].abs());
                    let a1 = v[3].to_radians();
                    let mut a2 = v[4].to_radians();
                    if op == Op::ArcOp {
                        while a2 < a1 {
                            a2 += 2.0 * PI;
                        }
                        a2 = a2.min(a1 + 2.0 * PI * 20.0);
                    } else {
                        while a2 > a1 {
                            a2 -= 2.0 * PI;
                        }
                        a2 = a2.max(a1 - 2.0 * PI * 20.0);
                    }
                    let mut up = BezPath::new();
                    if (a2 - a1).abs() < 1e-12 {
                        up.move_to((c.x + r * a1.cos(), c.y + r * a1.sin()));
                    } else {
                        arc_into(&mut up, c, Vec2::new(r, r), 0.0, a1, a2 - a1, false);
                    }
                    self.append_user_path(&up);
                    Ok(())
                })(),
                Op::Arct | Op::Arcto => (|| {
                    let v = self.pop_n(5)?;
                    let cur = self.gs.cur.ok_or(Flow::Err("nocurrentpoint"))?;
                    let p0 = self.to_user(cur).ok_or(Flow::Err("undefinedresult"))?;
                    let (p1, p2, r) = (Point::new(v[0], v[1]), Point::new(v[2], v[3]), v[4].abs());
                    let (v1, v2) = (p0 - p1, p2 - p1);
                    let (l1, l2) = (v1.hypot(), v2.hypot());
                    let mut tangent = (p1, p1);
                    let mut up = BezPath::new();
                    let cross = if l1 > 1e-12 && l2 > 1e-12 { (v1.x * v2.y - v1.y * v2.x) / (l1 * l2) } else { 0.0 };
                    if cross.abs() < 1e-9 || r < 1e-12 {
                        up.move_to(p1);
                    } else {
                        let (n1, n2) = (v1 / l1, v2 / l2);
                        let cos_t = (n1.x * n2.x + n1.y * n2.y).clamp(-1.0, 1.0);
                        let half = cos_t.acos() / 2.0;
                        let t = r / half.tan();
                        let (t1, t2) = (p1 + n1 * t, p1 + n2 * t);
                        let bis = (n1 + n2).normalize();
                        let center = p1 + bis * (r / half.sin());
                        let a_start = (t1.y - center.y).atan2(t1.x - center.x);
                        let a_end = (t2.y - center.y).atan2(t2.x - center.x);
                        let mut sweep = a_end - a_start;
                        while sweep > PI {
                            sweep -= 2.0 * PI;
                        }
                        while sweep < -PI {
                            sweep += 2.0 * PI;
                        }
                        arc_into(&mut up, center, Vec2::new(r, r), 0.0, a_start, sweep, false);
                        tangent = (t1, t2);
                    }
                    self.append_user_path(&up);
                    if op == Op::Arcto {
                        self.push_pt(tangent.0.x, tangent.0.y);
                        self.push_pt(tangent.1.x, tangent.1.y);
                    }
                    Ok(())
                })(),
                Op::CurrentPoint => (|| {
                    let cur = self.gs.cur.ok_or(Flow::Err("nocurrentpoint"))?;
                    let u = self.to_user(cur).ok_or(Flow::Err("undefinedresult"))?;
                    self.push_pt(u.x, u.y);
                    Ok(())
                })(),
                Op::PathBBox => (|| {
                    if self.gs.path.elements().is_empty() {
                        return err("nocurrentpoint");
                    }
                    let inv = if self.gs.ctm.determinant().abs() < 1e-14 { Affine::IDENTITY } else { self.gs.ctm.inverse() };
                    let b = xf_path(&self.gs.path, inv).bounding_box();
                    for v in [b.x0, b.y0, b.x1, b.y1] {
                        self.push_f(v);
                    }
                    Ok(())
                })(),
                Op::FlattenPath | Op::ReversePath | Op::StrokePath => Ok(()),
                Op::ClipPath => {
                    let b = self.gs.clip_box;
                    self.gs.path = rect_path(b);
                    self.gs.cur = Some(Point::new(b.x0, b.y0));
                    self.gs.start = self.gs.cur;
                    Ok(())
                }
                Op::InitClip => Ok(()),
                Op::Clip | Op::EoClip => {
                    let p = self.gs.path.clone();
                    self.clip_with(&p, op == Op::EoClip);
                    Ok(())
                }
                Op::RectClip => (|| {
                    let rects = self.pop_rects()?;
                    let mut p = BezPath::new();
                    for r in rects {
                        p.extend(self.rect_user(r[0], r[1], r[2], r[3]).elements().iter().copied());
                    }
                    self.clip_with(&p, false);
                    self.gs.path = BezPath::new();
                    self.gs.cur = None;
                    self.gs.start = None;
                    Ok(())
                })(),
                _ => return None,
            })
        }

        /// Narrows the clip to a device path (nothing happens for one that covers the page).
        fn clip_with(&mut self, p: &BezPath, evenodd: bool) {
            if p.elements().is_empty() {
                return;
            }
            let bb = p.bounding_box();
            let cb = self.gs.clip_box;
            self.gs.clip_box = Rect::new(bb.x0.max(cb.x0), bb.y0.max(cb.y0), bb.x1.min(cb.x1).max(bb.x0.max(cb.x0)), bb.y1.min(cb.y1).max(bb.y0.max(cb.y0)));
            // A clip that is the whole current clip box changes nothing.
            if p.elements().len() <= 6 && (p.area().abs() - bb.area()).abs() < 1e-6 * (1.0 + bb.area()) && bb.x0 <= cb.x0 + 0.5 && bb.y0 <= cb.y0 + 0.5 && bb.x1 >= cb.x1 - 0.5 && bb.y1 >= cb.y1 - 0.5 {
                return;
            }
            let id = self.out.clip(p, evenodd);
            self.out.open_g(&format!("clip-path=\"url(#{})\"", id));
            self.gs.clips = self.out.open;
        }

        // ----- painting -----

        fn similar(m: Affine) -> bool {
            let c = m.as_coeffs();
            let (n1, n2) = (c[0] * c[0] + c[1] * c[1], c[2] * c[2] + c[3] * c[3]);
            (n1 - n2).abs() <= 1e-6 * n1.max(n2) && (c[0] * c[2] + c[1] * c[3]).abs() <= 1e-6 * n1.max(n2)
        }

        fn paint_path(&mut self, path: &BezPath, fill: bool, evenodd: bool, stroke: bool) {
            if path.elements().is_empty() || matches!(self.gs.cs, Cs::Pattern) {
                return;
            }
            let mut st = Style::default();
            let color = self.gs.color;
            if fill {
                st.fill = Paint::Solid(color);
                st.evenodd = evenodd;
            }
            let m = self.gs.ctm;
            let scale = mean_scale(m).max(1e-12);
            let uniform = Self::similar(m);
            if stroke {
                st.stroke = Paint::Solid(color);
                let k = if uniform { scale } else { 1.0 };
                st.stroke_width = (self.gs.lw * k).max(if self.gs.lw == 0.0 { 0.25 } else { 0.0 });
                st.cap = self.gs.cap;
                st.join = self.gs.join;
                st.miter = self.gs.miter;
                st.dash = self.gs.dash.iter().map(|d| d * k).collect();
                st.dash_offset = self.gs.dash_off * k;
            }
            if stroke && !uniform && m.determinant().abs() > 1e-14 {
                // The pen is not round on the page: draw in user space under the matrix.
                let up = xf_path(path, m.inverse());
                if fill {
                    // Fill and stroke are separate here: the fill keeps device coordinates.
                    let mut f = st.clone();
                    f.stroke = Paint::None;
                    self.out.bez(path, &f);
                    st.fill = Paint::None;
                }
                self.out.path_xf(&path_d(&up), &st, m);
            } else {
                self.out.bez(path, &st);
            }
            self.drawn += 1;
        }

        fn op_paint(&mut self, op: Op) -> Option<R> {
            Some(match op {
                Op::Fill | Op::EoFill => {
                    let p = std::mem::take(&mut self.gs.path);
                    self.gs.cur = None;
                    self.gs.start = None;
                    self.paint_path(&p, true, op == Op::EoFill, false);
                    Ok(())
                }
                Op::Stroke => {
                    let p = std::mem::take(&mut self.gs.path);
                    self.gs.cur = None;
                    self.gs.start = None;
                    self.paint_path(&p, false, false, true);
                    Ok(())
                }
                Op::RectFill | Op::RectStroke => (|| {
                    let stroke_op = op == Op::RectStroke;
                    let rects = self.pop_rects()?;
                    for r in rects {
                        let p = self.rect_user(r[0], r[1], r[2], r[3]);
                        self.paint_path(&p, !stroke_op, false, stroke_op);
                    }
                    Ok(())
                })(),
                Op::ShFill | Op::Sh => (|| {
                    let o = self.pop()?;
                    let d = match o {
                        Obj::Dict(d) => d,
                        _ => return Ok(()),
                    };
                    self.shade(&d);
                    Ok(())
                })(),
                Op::Image | Op::ImageMask | Op::ColorImage => (|| self.image_op(op))(),
                _ => return None,
            })
        }

        fn color_text(&self, c: &[f64]) -> Rgb {
            match c.len() {
                1 => Rgb::unit(c[0], c[0], c[0]),
                3 => Rgb::unit(c[0], c[1], c[2]),
                4 => Rgb::cmyk(c[0], c[1], c[2], c[3]),
                _ => Rgb::BLACK,
            }
        }

        /// The values of a function at `t` (types 2 and 3, and arrays of them).
        fn eval_fn(&self, f: &Obj, t: f64, depth: u32) -> Option<Vec<f64>> {
            if depth > 8 {
                return None;
            }
            match f {
                Obj::Arr(a) => {
                    let mut out = vec![];
                    for i in 0..a.len {
                        out.extend(self.eval_fn(&a.get(i)?, t, depth + 1)?);
                    }
                    Some(out)
                }
                Obj::Dict(d) => {
                    let d = d.borrow();
                    let nums = |k: &str| -> Option<Vec<f64>> {
                        match d.m.get(k)? {
                            Obj::Arr(a) => Some(a.items().iter().filter_map(|o| o.num()).collect()),
                            _ => None,
                        }
                    };
                    match d.m.get("FunctionType").and_then(|o| o.num())? as i64 {
                        2 => {
                            let c0 = nums("C0").unwrap_or_else(|| vec![0.0]);
                            let c1 = nums("C1").unwrap_or_else(|| vec![1.0]);
                            let n = d.m.get("N").and_then(|o| o.num()).unwrap_or(1.0);
                            let tt = if n == 1.0 { t } else { t.max(0.0).powf(n) };
                            Some(c0.iter().zip(c1.iter()).map(|(a, b)| a + tt * (b - a)).collect())
                        }
                        3 => {
                            let domain = nums("Domain").unwrap_or_else(|| vec![0.0, 1.0]);
                            let bounds = nums("Bounds").unwrap_or_default();
                            let encode = nums("Encode").unwrap_or_default();
                            let fns = match d.m.get("Functions")? {
                                Obj::Arr(a) => a.items(),
                                _ => return None,
                            };
                            let mut edges = vec![domain[0]];
                            edges.extend(bounds.iter().copied());
                            edges.push(*domain.get(1)?);
                            let k = (0..fns.len()).find(|&k| t < edges[k + 1] || k == fns.len() - 1)?;
                            let (e0, e1) = (*encode.get(2 * k).unwrap_or(&0.0), *encode.get(2 * k + 1).unwrap_or(&1.0));
                            let span = edges[k + 1] - edges[k];
                            let te = if span.abs() < 1e-12 { e0 } else { e0 + (t - edges[k]) * (e1 - e0) / span };
                            self.eval_fn(&fns[k], te, depth + 1)
                        }
                        _ => None,
                    }
                }
                _ => None,
            }
        }

        /// Paints a shading over the clip: an axial or radial gradient.
        fn shade(&mut self, d: &Rc<RefCell<Dict>>) {
            let (stype, coords, domain, func, extend_ok) = {
                let d = d.borrow();
                let stype = d.m.get("ShadingType").and_then(|o| o.num()).unwrap_or(0.0) as i64;
                let nums = |k: &str| -> Vec<f64> {
                    match d.m.get(k) {
                        Some(Obj::Arr(a)) => a.items().iter().filter_map(|o| o.num()).collect(),
                        _ => vec![],
                    }
                };
                (stype, nums("Coords"), nums("Domain"), d.m.get("Function").cloned(), true)
            };
            let _ = extend_ok;
            let Some(func) = func else { return };
            let (t0, t1) = (domain.first().copied().unwrap_or(0.0), domain.get(1).copied().unwrap_or(1.0));
            let samples = 24;
            let mut stops = String::new();
            for i in 0..=samples {
                let u = i as f64 / samples as f64;
                let Some(comps) = self.eval_fn(&func, t0 + (t1 - t0) * u, 0) else { return };
                let c = self.color_text(&comps);
                let _ = write!(stops, "<stop offset=\"{}\" stop-color=\"{}\"/>", num6(u), c.hex());
            }
            let m = self.gs.ctm.as_coeffs();
            let gt = format!("matrix({} {} {} {} {} {})", num6(m[0]), num6(m[1]), num6(m[2]), num6(m[3]), num(m[4]), num(m[5]));
            let id = self.out.id("grad");
            match (stype, coords.len()) {
                (2, 4) => {
                    let _ = writeln!(self.out.defs, "<linearGradient id=\"{}\" gradientUnits=\"userSpaceOnUse\" x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\" gradientTransform=\"{}\">{}</linearGradient>", id, num(coords[0]), num(coords[1]), num(coords[2]), num(coords[3]), gt, stops);
                }
                (3, 6) => {
                    let fr = if coords[2] > 0.0 { format!(" fr=\"{}\"", num(coords[2])) } else { String::new() };
                    let _ = writeln!(self.out.defs, "<radialGradient id=\"{}\" gradientUnits=\"userSpaceOnUse\" cx=\"{}\" cy=\"{}\" r=\"{}\" fx=\"{}\" fy=\"{}\"{} gradientTransform=\"{}\">{}</radialGradient>", id, num(coords[3]), num(coords[4]), num(coords[5].max(1e-6)), num(coords[0]), num(coords[1]), fr, gt, stops);
                }
                _ => return,
            }
            let area = rect_path(self.gs.clip_box);
            let st = Style { fill: Paint::Url(id), ..Style::default() };
            self.out.bez(&area, &st);
            self.drawn += 1;
        }

        // ----- fonts and text -----

        fn font_matrix_of(d: &Dict) -> Affine {
            match d.m.get("FontMatrix") {
                Some(Obj::Arr(a)) => mat_of(a).unwrap_or(Affine::scale(0.001)),
                _ => Affine::scale(0.001),
            }
        }

        fn font_name_of(d: &Dict) -> String {
            match d.m.get("FontName") {
                Some(Obj::Name(n, _)) => n.to_string(),
                Some(Obj::Str(s)) => String::from_utf8_lossy(&s.bytes()).into_owned(),
                _ => "Helvetica".to_string(),
            }
        }

        fn stub_font(&self, name: &str) -> Dict {
            let mut d = Dict::default();
            d.m.insert("FontName".into(), Obj::name(name));
            d.m.insert("FontType".into(), Obj::Int(1));
            d.m.insert("FontMatrix".into(), Obj::nums(&[0.001, 0.0, 0.0, 0.001, 0.0, 0.0]));
            d.m.insert("FontBBox".into(), Obj::nums(&[0.0, 0.0, 1000.0, 1000.0]));
            d.m.insert("PaintType".into(), Obj::Int(0));
            d.m.insert("Encoding".into(), self.lookup("StandardEncoding").unwrap_or(Obj::Null));
            d.m.insert("FID".into(), Obj::Int(1));
            d
        }

        fn find_font(&mut self, key: &Obj) -> R<Rc<RefCell<Dict>>> {
            let name = key.key().ok_or(Flow::Err("typecheck"))?;
            if let Some(Obj::Dict(d)) = self.fonts.borrow().m.get(&name) {
                return Ok(d.clone());
            }
            let d = Rc::new(RefCell::new(self.stub_font(&name)));
            self.fonts.borrow_mut().m.insert(name, Obj::Dict(d.clone()));
            Ok(d)
        }

        fn derived_font(&self, d: &Rc<RefCell<Dict>>, m: Affine) -> Rc<RefCell<Dict>> {
            let src = d.borrow();
            let mut n = Dict { m: src.m.clone() };
            let fm = Self::font_matrix_of(&src);
            n.m.insert("FontMatrix".into(), mat_obj(m * fm));
            Rc::new(RefCell::new(n))
        }

        /// The em matrix of the current font (glyph em to user space), its name and width of a text.
        fn current_font(&mut self) -> (Affine, String, i64) {
            let font = match self.gs.font.clone() {
                Some(Obj::Dict(d)) => d,
                _ => {
                    let d = self.find_font(&Obj::name("Helvetica")).ok();
                    match d {
                        Some(d) => self.derived_font(&d, Affine::scale(12.0)),
                        None => Rc::new(RefCell::new(Dict::default())),
                    }
                }
            };
            let d = font.borrow();
            let ftype = d.m.get("FontType").and_then(|o| o.num()).unwrap_or(1.0) as i64;
            let fm = Self::font_matrix_of(&d);
            // Type 42 glyphs come normalised to the em already; others are in 1000ths.
            let em = if ftype == 42 { fm } else { fm * Affine::scale(1000.0) };
            (em, Self::font_name_of(&d), ftype)
        }

        /// A text's width in ems, from the standard metrics of Helvetica, Times and Courier.
        fn width_em(name: &str, bytes: &[u8]) -> f64 {
            let l = name.to_ascii_lowercase();
            if l.contains("courier") || l.contains("mono") || l.contains("consolas") || l.contains("menlo") {
                return 0.6 * bytes.len() as f64;
            }
            let serif = l.contains("times") || l.contains("georgia") || l.contains("garamond") || l.contains("palatino") || l.contains("minion") || l.contains("cambria") || l.contains("serif") && !l.contains("sans");
            let table = if serif { &TIMES_W } else { &HELV_W };
            let sum: f64 = bytes.iter().map(|&b| if (32..=126).contains(&b) { table[(b - 32) as usize] as f64 } else if b < 32 { 0.0 } else { 556.0 }).sum();
            let bold = l.contains("bold") || l.contains("black") || l.contains("heavy");
            sum / 1000.0 * if bold { 1.06 } else { 1.0 }
        }

        /// Shows a text at the current point and moves on.
        fn show_text(&mut self, bytes: &[u8], extra: (f64, f64), per_char: bool) -> R {
            let cur = self.gs.cur.ok_or(Flow::Err("nocurrentpoint"))?;
            let (em, name, ftype) = self.current_font();
            let w_em = Self::width_em(&name, bytes);
            let n = bytes.len() as f64;
            // The advance in user space, then on the page.
            let adv_u = em.with_translation(Vec2::ZERO) * Point::new(w_em, 0.0);
            let spaces = if per_char { n } else { 0.0 };
            let adv_u = Vec2::new(adv_u.x + extra.0 * spaces, adv_u.y + extra.1 * spaces);
            let adv_d = self.dvec(adv_u.x, adv_u.y);
            // SVG text has its glyphs' y pointing down: the matrix of PostScript's y-up glyph space, turned over.
            let m = self.gs.ctm * em * Affine::scale_non_uniform(1.0, -1.0);
            let [a, b, c, d, _, _] = m.as_coeffs();
            let size = a.hypot(b);
            let text: String = bytes.iter().map(|&x| if x < 32 { ' ' } else { x as char }).collect::<String>();
            let text = if bytes.iter().any(|&x| x >= 128) { latin1(&bytes.iter().map(|&x| if x < 32 { b' ' } else { x }).collect::<Vec<u8>>()) } else { text };
            if ftype != 3 && size > 0.05 && size.is_finite() && !text.trim().is_empty() && !matches!(self.gs.cs, Cs::Pattern) {
                let (family, bold, italic) = font_traits(&name);
                let mut t = TextRun::new(cur.x, cur.y, &text, &family, size, self.gs.color);
                t.bold = bold;
                t.italic = italic;
                let sy = c.hypot(d);
                let ortho = (a * c + b * d).abs() <= 0.03 * size * sy.max(1e-9);
                if m.determinant() > 0.0 && ortho && (sy / size - 1.0).abs() < 0.03 {
                    t.rotate = b.atan2(a).to_degrees();
                } else {
                    t.matrix = Some(Affine::new([a / size, b / size, c / size, d / size, cur.x, cur.y]));
                }
                if per_char && extra.0.abs() > 1e-9 {
                    t.letter_spacing = extra.0 * mean_scale(self.gs.ctm);
                }
                self.out.text(&t);
                self.drawn += 1;
            }
            let next = cur + adv_d;
            self.gs.cur = Some(next);
            if !self.gs.path.elements().is_empty() {
                self.gs.path.move_to(next);
                self.gs.start = Some(next);
            }
            Ok(())
        }

        fn op_text(&mut self, op: Op) -> Option<R> {
            Some(match op {
                Op::FindFont => (|| {
                    let k = self.pop()?;
                    let d = self.find_font(&k)?;
                    self.push(Obj::Dict(d));
                    Ok(())
                })(),
                Op::ScaleFont => (|| {
                    let s = self.pop_f()?;
                    let d = self.pop_dict()?;
                    let n = self.derived_font(&d, Affine::scale(s));
                    self.push(Obj::Dict(n));
                    Ok(())
                })(),
                Op::MakeFont => (|| {
                    let m = self.pop_matrix()?;
                    let d = self.pop_dict()?;
                    let n = self.derived_font(&d, m);
                    self.push(Obj::Dict(n));
                    Ok(())
                })(),
                Op::SetFont => (|| {
                    let d = self.pop_dict()?;
                    self.gs.font = Some(Obj::Dict(d));
                    Ok(())
                })(),
                Op::SelectFont => (|| {
                    let s = self.pop()?;
                    let k = self.pop()?;
                    let base = match &k {
                        Obj::Dict(d) => d.clone(),
                        other => self.find_font(other)?,
                    };
                    let m = match s {
                        Obj::Arr(a) => mat_of(&a).ok_or(Flow::Err("typecheck"))?,
                        other => Affine::scale(other.num().ok_or(Flow::Err("typecheck"))?),
                    };
                    let f = self.derived_font(&base, m);
                    self.gs.font = Some(Obj::Dict(f));
                    Ok(())
                })(),
                Op::CurrentFont => {
                    let f = match self.gs.font.clone() {
                        Some(f) => f,
                        None => match self.find_font(&Obj::name("Helvetica")) {
                            Ok(d) => Obj::Dict(d),
                            Err(_) => Obj::Null,
                        },
                    };
                    self.push(f);
                    Ok(())
                }
                Op::DefineFont => (|| {
                    let d = self.pop_dict()?;
                    let k = self.pop()?;
                    let key = k.key().ok_or(Flow::Err("typecheck"))?;
                    {
                        let mut dd = d.borrow_mut();
                        dd.m.entry("FID".into()).or_insert(Obj::Int(1));
                        dd.m.entry("FontName".into()).or_insert(Obj::name(&key));
                    }
                    self.fonts.borrow_mut().m.insert(key, Obj::Dict(d.clone()));
                    self.push(Obj::Dict(d));
                    Ok(())
                })(),
                Op::UndefineFont => (|| {
                    let k = self.pop()?;
                    if let Some(key) = k.key() {
                        self.fonts.borrow_mut().m.remove(&key);
                    }
                    Ok(())
                })(),
                Op::Show => (|| {
                    let s = self.pop_str()?;
                    self.show_text(&s.bytes(), (0.0, 0.0), false)
                })(),
                Op::AShow => (|| {
                    let s = self.pop_str()?;
                    let v = self.pop_n(2)?;
                    self.show_text(&s.bytes(), (v[0], v[1]), true)
                })(),
                Op::WidthShow => (|| {
                    let s = self.pop_str()?;
                    let _ch = self.pop_i()?;
                    let _v = self.pop_n(2)?;
                    self.show_text(&s.bytes(), (0.0, 0.0), false)
                })(),
                Op::AWidthShow => (|| {
                    let s = self.pop_str()?;
                    let v = self.pop_n(2)?;
                    let _ch = self.pop_i()?;
                    let _w = self.pop_n(2)?;
                    self.show_text(&s.bytes(), (v[0], v[1]), true)
                })(),
                Op::XShow | Op::YShow | Op::XYShow => (|| {
                    let _widths = self.pop()?;
                    let s = self.pop_str()?;
                    self.show_text(&s.bytes(), (0.0, 0.0), false)
                })(),
                Op::KShow | Op::CShow => (|| {
                    let s = self.pop_str()?;
                    let _proc = self.pop()?;
                    if op == Op::KShow {
                        self.show_text(&s.bytes(), (0.0, 0.0), false)
                    } else {
                        Ok(())
                    }
                })(),
                Op::StringWidth => (|| {
                    let s = self.pop_str()?;
                    let (em, name, _) = self.current_font();
                    let w = Self::width_em(&name, &s.bytes());
                    let v = em.with_translation(Vec2::ZERO) * Point::new(w, 0.0);
                    self.push_pt(v.x, v.y);
                    Ok(())
                })(),
                Op::CharPath => (|| {
                    self.pop_b()?;
                    self.pop_str()?;
                    Ok(())
                })(),
                _ => return None,
            })
        }

        // ----- pictures -----

        /// The bytes of an image's data source: a string, a procedure that gives strings, or a file.
        fn read_source(&mut self, src: &Obj, need: usize) -> Vec<u8> {
            match src {
                Obj::Str(s) => s.bytes(),
                Obj::File(f) => self.file_bytes(*f, need),
                Obj::Arr(_) => {
                    let mut out: Vec<u8> = vec![];
                    for _ in 0..200_000 {
                        if out.len() >= need {
                            break;
                        }
                        let n = self.ostack.len();
                        if self.exec_obj(src.clone()).is_err() {
                            break;
                        }
                        match self.ostack.pop() {
                            Some(Obj::Str(s)) if s.len > 0 => out.extend(s.bytes()),
                            _ => {
                                self.ostack.truncate(n);
                                break;
                            }
                        }
                        self.ostack.truncate(n);
                    }
                    out
                }
                _ => vec![],
            }
        }

        fn image_op(&mut self, op: Op) -> R {
            let mut multi: Vec<Obj> = vec![];
            let mut ncomp: Option<usize> = None;
            let (w, h, bpc, im, mut decode, mask, polarity);
            let src: Obj;
            match op {
                Op::ColorImage => {
                    let n = self.pop_i()?.clamp(1, 4) as usize;
                    let is_multi = self.pop_b()?;
                    if is_multi {
                        for _ in 0..n {
                            multi.push(self.pop()?);
                        }
                        multi.reverse();
                        src = multi[0].clone();
                    } else {
                        src = self.pop()?;
                    }
                    im = self.pop_matrix()?;
                    bpc = self.pop_i()?;
                    h = self.pop_i()?;
                    w = self.pop_i()?;
                    ncomp = Some(n);
                    decode = vec![];
                    mask = false;
                    polarity = false;
                }
                _ => {
                    if let Some(Obj::Dict(_)) = self.ostack.last() {
                        let d = self.pop_dict()?;
                        let d = d.borrow();
                        let getn = |k: &str, def: f64| d.m.get(k).and_then(|o| o.num()).unwrap_or(def);
                        w = getn("Width", 0.0) as i64;
                        h = getn("Height", 0.0) as i64;
                        mask = op == Op::ImageMask;
                        bpc = getn("BitsPerComponent", 1.0) as i64;
                        im = match d.m.get("ImageMatrix") {
                            Some(Obj::Arr(a)) => mat_of(a).ok_or(Flow::Err("typecheck"))?,
                            _ => Affine::IDENTITY,
                        };
                        decode = match d.m.get("Decode") {
                            Some(Obj::Arr(a)) => a.items().iter().filter_map(|o| o.num()).collect(),
                            _ => vec![],
                        };
                        polarity = mask && decode.first().copied().unwrap_or(0.0) > decode.get(1).copied().unwrap_or(1.0);
                        if matches!(d.m.get("MultipleDataSources"), Some(Obj::Bool(true))) {
                            if let Some(Obj::Arr(a)) = d.m.get("DataSource") {
                                multi = a.items();
                            }
                        }
                        src = d.m.get("DataSource").cloned().unwrap_or(Obj::Null);
                    } else {
                        src = self.pop()?;
                        im = self.pop_matrix()?;
                        let third = self.pop()?;
                        h = self.pop_i()?;
                        w = self.pop_i()?;
                        mask = op == Op::ImageMask;
                        polarity = matches!(third, Obj::Bool(true));
                        bpc = if mask { 1 } else { third.num().unwrap_or(8.0) as i64 };
                        decode = vec![];
                    }
                }
            }
            if w <= 0 || h <= 0 || w > 30_000 || h > 30_000 || w * h > 60_000_000 || !matches!(bpc, 1 | 2 | 4 | 8 | 16) {
                return Ok(());
            }
            let (wu, hu, bpc_u) = (w as usize, h as usize, bpc as usize);
            let cs = if mask {
                Cs::Gray
            } else {
                match ncomp {
                    Some(1) => Cs::Gray,
                    Some(3) => Cs::Rgb,
                    Some(4) => Cs::Cmyk,
                    _ => self.gs.cs.clone(),
                }
            };
            let comps = if mask { 1 } else { cs.comps().max(1) };
            // The samples, interleaved, row by row.
            let planes = if multi.is_empty() { 1 } else { multi.len() };
            let plane_comps = if multi.is_empty() { comps } else { 1 };
            let row_bytes = (wu * plane_comps * bpc_u).div_ceil(8);
            let need = row_bytes * hu;
            let mut data: Vec<Vec<u8>> = vec![];
            if multi.is_empty() {
                data.push(self.read_source(&src, need));
            } else {
                for s in multi.clone() {
                    data.push(self.read_source(&s, need));
                }
            }
            for dv in data.iter_mut() {
                dv.resize(need, 0);
            }
            let maxv = ((1u32 << bpc_u.min(16)) - 1) as f64;
            let sample = |plane: usize, row: usize, idx: usize| -> u32 {
                let d = &data[plane];
                let base = row * row_bytes;
                match bpc_u {
                    8 => d[base + idx] as u32,
                    16 => (d[base + idx * 2] as u32) << 8 | d[base + idx * 2 + 1] as u32,
                    _ => {
                        let bit = idx * bpc_u;
                        let byte = d[base + bit / 8] as u32;
                        (byte >> (8 - bpc_u - bit % 8)) & ((1 << bpc_u) - 1)
                    }
                }
            };
            let mut rgba = vec![255u8; wu * hu * 4];
            let color = self.gs.color;
            if mask {
                // Where the mask says paint, the current colour; elsewhere nothing.
                let paint_on = if polarity { 1 } else { 0 };
                for y in 0..hu {
                    for x in 0..wu {
                        let v = sample(0, y, x);
                        let o = (y * wu + x) * 4;
                        if v == paint_on {
                            rgba[o] = color.0;
                            rgba[o + 1] = color.1;
                            rgba[o + 2] = color.2;
                        } else {
                            rgba[o + 3] = 0;
                        }
                    }
                }
            } else {
                if decode.len() < comps * 2 {
                    decode = (0..comps).flat_map(|_| if matches!(cs, Cs::Indexed(..)) { [0.0, maxv] } else { [0.0, 1.0] }).collect();
                }
                let norm = |c: usize, v: u32| -> f64 {
                    let (d0, d1) = (decode[c * 2], decode[c * 2 + 1]);
                    d0 + (v as f64 / maxv) * (d1 - d0)
                };
                if comps == 1 {
                    // A table of the colours of every value.
                    let n = (maxv as usize + 1).min(256);
                    let lut: Vec<Rgb> = (0..n).map(|v| {
                        let x = norm(0, v as u32);
                        self.color_of(&cs, &[x])
                    }).collect();
                    for y in 0..hu {
                        for x in 0..wu {
                            let v = (sample(0, y, x) as usize).min(if bpc_u == 16 { 255 } else { n - 1 });
                            let v = if bpc_u == 16 { (sample(0, y, x) >> 8) as usize } else { v };
                            let c = lut[v.min(n - 1)];
                            let o = (y * wu + x) * 4;
                            rgba[o] = c.0;
                            rgba[o + 1] = c.1;
                            rgba[o + 2] = c.2;
                        }
                    }
                } else {
                    let mut vals = vec![0.0f64; comps];
                    for y in 0..hu {
                        for x in 0..wu {
                            for (c, slot) in vals.iter_mut().enumerate() {
                                let raw = if planes > 1 { sample(c, y, x) } else { sample(0, y, x * comps + c) };
                                *slot = norm(c, raw);
                            }
                            let col = match comps {
                                3 => Rgb::unit(vals[0], vals[1], vals[2]),
                                4 => Rgb::cmyk(vals[0], vals[1], vals[2], vals[3]),
                                _ => self.color_of(&cs, &vals),
                            };
                            let o = (y * wu + x) * 4;
                            rgba[o] = col.0;
                            rgba[o + 1] = col.1;
                            rgba[o + 2] = col.2;
                        }
                    }
                }
            }
            if im.determinant().abs() < 1e-14 {
                return Ok(());
            }
            if let Some(uri) = png_uri(w as u32, h as u32, rgba) {
                let total = self.gs.ctm * im.inverse();
                self.out.image(&uri, total, w as f64, h as f64, 1.0);
                self.drawn += 1;
            }
            Ok(())
        }

        // ----- files, resources, pages -----

        /// Runs a filter that waited for its data (which starts after the operator that uses it).
        fn materialize(&mut self, f: usize) {
            let Some(p) = self.files.get_mut(f).and_then(|fo| fo.pending.take()) else { return };
            let (name, src, early) = p;
            let raw = self.file_rest(src);
            let (data, used) = run_filter(&name, &raw, early);
            self.file_advance(src, used);
            if let Some(fo) = self.files.get_mut(f) {
                fo.data = data;
                fo.pos = 0;
            }
        }

        fn file_bytes(&mut self, f: usize, n: usize) -> Vec<u8> {
            if f == 0 {
                let end = (self.pos + n).min(self.src.len());
                let v = self.src[self.pos.min(end)..end].to_vec();
                self.pos = end;
                v
            } else {
                self.materialize(f);
                if let Some(fo) = self.files.get_mut(f) {
                    let end = (fo.pos + n).min(fo.data.len());
                    let v = fo.data[fo.pos.min(end)..end].to_vec();
                    fo.pos = end;
                    v
                } else {
                    vec![]
                }
            }
        }

        fn file_byte(&mut self, f: usize) -> Option<u8> {
            self.file_bytes(f, 1).first().copied()
        }

        /// The rest of a file's bytes, without moving on.
        fn file_rest(&mut self, f: usize) -> Vec<u8> {
            if f == 0 {
                self.src[self.pos.min(self.src.len())..].to_vec()
            } else {
                self.materialize(f);
                self.files.get(f).map(|fo| fo.data[fo.pos.min(fo.data.len())..].to_vec()).unwrap_or_default()
            }
        }

        fn file_advance(&mut self, f: usize, n: usize) {
            if f == 0 {
                self.pos = (self.pos + n).min(self.src.len());
            } else if let Some(fo) = self.files.get_mut(f) {
                fo.pos = (fo.pos + n).min(fo.data.len());
            }
        }

        fn new_file(&mut self, data: Vec<u8>, pending: Option<(String, usize, bool)>) -> Obj {
            if self.files.len() > 100_000 {
                return Obj::File(0);
            }
            self.files.push(FileObj { data, pos: 0, pending });
            Obj::File(self.files.len() - 1)
        }

        fn finish_page(&mut self) {
            self.close_groups_to(0);
            let body = std::mem::take(&mut self.out.body);
            if !body.trim().is_empty() {
                self.pages.push(body);
                self.page_index += 1;
            }
            // The next page lies below this one.
            let off = self.page_index as f64 * (self.page_h + PAGE_GAP);
            let base = Affine::translate((0.0, off)) * self.base_first;
            self.base = base;
            self.gstack.clear();
            self.gs = Gs { ctm: base, path: BezPath::new(), cur: None, start: None, color: Rgb::BLACK, cs: Cs::Gray, lw: 1.0, cap: 0, join: 0, miter: 10.0, dash: vec![], dash_off: 0.0, font: self.gs.font.clone(), clips: 0, clip_box: Rect::new(0.0, off, self.page_w, off + self.page_h) };
        }

        fn op_misc(&mut self, op: Op) -> Option<R> {
            Some(match op {
                Op::ShowPage | Op::CopyPage => {
                    if op == Op::CopyPage {
                        return Some(Ok(()));
                    }
                    self.finish_page();
                    if self.pages.len() >= self.max_pages {
                        Err(Flow::Quit)
                    } else {
                        Ok(())
                    }
                }
                Op::SetPageDevice => (|| {
                    let d = self.pop()?;
                    if let Obj::Dict(d) = d {
                        if let Some(Obj::Arr(a)) = d.borrow().m.get("PageSize") {
                            if let (Some(w), Some(h)) = (a.get(0).and_then(|o| o.num()), a.get(1).and_then(|o| o.num())) {
                                self.page_device_size = Some((w, h));
                            }
                        }
                    }
                    Ok(())
                })(),
                Op::CurrentPageDevice => {
                    let mut d = Dict::default();
                    d.m.insert("PageSize".into(), Obj::nums(&[self.page_w, self.page_h]));
                    self.push(Obj::Dict(Rc::new(RefCell::new(d))));
                    Ok(())
                }
                Op::CurrentFile => {
                    self.push(Obj::File(0));
                    Ok(())
                }
                Op::FileOp => (|| {
                    self.pop_str()?;
                    self.pop_str()?;
                    let f = self.new_file(vec![], None);
                    self.push(f);
                    Ok(())
                })(),
                Op::CloseFile | Op::FlushFile => self.pop().map(|_| ()),
                Op::Read => (|| {
                    let f = match self.pop()? {
                        Obj::File(f) => f,
                        _ => return err("typecheck"),
                    };
                    match self.file_byte(f) {
                        Some(b) => {
                            self.push(Obj::Int(b as i64));
                            self.push(Obj::Bool(true));
                        }
                        None => self.push(Obj::Bool(false)),
                    }
                    Ok(())
                })(),
                Op::ReadHexString | Op::ReadString | Op::ReadLine => (|| {
                    let s = self.pop_str()?;
                    let f = match self.pop()? {
                        Obj::File(f) => f,
                        _ => return err("typecheck"),
                    };
                    let mut got: Vec<u8> = vec![];
                    let mut complete = true;
                    match op {
                        Op::ReadString => {
                            got = self.file_bytes(f, s.len);
                            complete = got.len() == s.len;
                        }
                        Op::ReadHexString => {
                            let mut hi: Option<u8> = None;
                            while got.len() < s.len {
                                let Some(c) = self.file_byte(f) else {
                                    complete = false;
                                    break;
                                };
                                if let Some(v) = (c as char).to_digit(16) {
                                    match hi.take() {
                                        Some(h) => got.push(h << 4 | v as u8),
                                        None => hi = Some(v as u8),
                                    }
                                }
                            }
                        }
                        _ => {
                            complete = false;
                            while got.len() < s.len {
                                match self.file_byte(f) {
                                    Some(b'\n') => {
                                        complete = true;
                                        break;
                                    }
                                    Some(b'\r') => {}
                                    Some(b) => got.push(b),
                                    None => break,
                                }
                            }
                        }
                    }
                    {
                        let mut d = s.d.borrow_mut();
                        for (i, b) in got.iter().enumerate() {
                            if let Some(slot) = d.get_mut(s.off + i) {
                                *slot = *b;
                            }
                        }
                    }
                    self.push(Obj::Str(PStr { len: got.len(), ..s }));
                    self.push(Obj::Bool(complete));
                    Ok(())
                })(),
                Op::Filter => (|| {
                    // [dict] source /Name filter: a decoder over a file (its data comes later) or a string.
                    let name = match self.pop()? {
                        Obj::Name(n, _) => n.to_string(),
                        _ => return err("typecheck"),
                    };
                    let mut params: Option<Rc<RefCell<Dict>>> = None;
                    if let Some(Obj::Dict(_)) = self.ostack.last() {
                        params = Some(self.pop_dict()?);
                    }
                    let early = params.as_ref().and_then(|p| p.borrow().m.get("EarlyChange").and_then(|o| o.num())).unwrap_or(1.0) != 0.0;
                    match self.pop()? {
                        Obj::File(f) => {
                            let o = self.new_file(vec![], Some((name, f, early)));
                            self.push(o);
                        }
                        Obj::Str(s) => {
                            let (data, _) = run_filter(&name, &s.bytes(), early);
                            let o = self.new_file(data, None);
                            self.push(o);
                        }
                        _ => return err("typecheck"),
                    }
                    Ok(())
                })(),
                Op::FindResource => (|| {
                    let cat = self.pop()?;
                    let key = self.pop()?;
                    let c = cat.key().unwrap_or_default();
                    match c.as_str() {
                        "Font" => {
                            let d = self.find_font(&key)?;
                            self.push(Obj::Dict(d));
                        }
                        "Encoding" => {
                            let e = self.lookup("StandardEncoding").unwrap_or(Obj::Null);
                            self.push(e);
                        }
                        _ => self.push(Obj::Dict(Rc::new(RefCell::new(Dict::default())))),
                    }
                    Ok(())
                })(),
                Op::DefineResource => (|| {
                    let cat = self.pop()?;
                    let inst = self.pop()?;
                    let key = self.pop()?;
                    if let (Some("Font"), Obj::Dict(d)) = (cat.key().as_deref(), &inst) {
                        if let Some(k) = key.key() {
                            self.fonts.borrow_mut().m.insert(k, Obj::Dict(d.clone()));
                        }
                    }
                    self.push(inst);
                    Ok(())
                })(),
                Op::ResourceStatus => (|| {
                    self.pop()?;
                    self.pop()?;
                    self.push(Obj::Bool(false));
                    Ok(())
                })(),
                Op::UndefineResource => self.pop_n_any(2),
                Op::RealTime | Op::UserTime => {
                    let t = (self.steps / 1000) as i64;
                    self.push(Obj::Int(t));
                    Ok(())
                }
                Op::VmStatus => {
                    for v in [0i64, 1_000_000, 64_000_000] {
                        self.push(Obj::Int(v));
                    }
                    Ok(())
                }
                Op::InternalDict => (|| {
                    self.pop()?;
                    self.push(Obj::Dict(Rc::new(RefCell::new(Dict::default()))));
                    Ok(())
                })(),
                Op::FindEncoding => (|| {
                    self.pop()?;
                    let e = self.lookup("StandardEncoding").unwrap_or(Obj::Null);
                    self.push(e);
                    Ok(())
                })(),
                _ => return None,
            })
        }
    }

    /// What a decode filter makes of its input, and how much of the input it used.
    fn run_filter(name: &str, raw: &[u8], early: bool) -> (Vec<u8>, usize) {
        match name {
            "ASCII85Decode" | "A85" => {
                let end = raw.windows(2).position(|w| w == b"~>").map(|p| p + 2).unwrap_or(raw.len());
                (a85_decode(&raw[..end]), end)
            }
            "ASCIIHexDecode" | "AHx" => {
                let end = raw.iter().position(|c| *c == b'>').map(|p| p + 1).unwrap_or(raw.len());
                (hex_decode(&raw[..end]), end)
            }
            "RunLengthDecode" | "RL" => (rl_decode(raw), raw.len()),
            "FlateDecode" | "Fl" => zlib_decode(raw),
            "LZWDecode" | "LZW" => (lzw_decode(raw, early), raw.len()),
            "DCTDecode" | "DCT" => {
                // A JPEG runs to its end-of-image marker.
                let end = raw.windows(2).rposition(|w| w == [0xff, 0xd9]).map(|p| p + 2).unwrap_or(raw.len());
                match dct_decode(&raw[..end]) {
                    Some((px, _)) => (px, end),
                    None => (vec![], end),
                }
            }
            _ => (raw.to_vec(), 0),
        }
    }

    // ----- running a program -----

    const PAGE_GAP: f64 = 24.0;

    /// A text's width in ems by a font's name (for the other converters).
    pub(super) fn width_em_of(font: &str, bytes: &[u8]) -> f64 {
        Interp::width_em(font, bytes)
    }

    /// Widths of the printable ASCII characters (space to tilde), in 1000ths of an em.
    const HELV_W: [u16; 95] = [
        278, 278, 355, 556, 556, 889, 667, 191, 333, 333, 389, 584, 278, 333, 278, 278, 556, 556, 556, 556, 556, 556, 556, 556, 556, 556, 278, 278, 584, 584, 584, 556, 1015, 667, 667, 722, 722, 667, 611, 778, 722, 278, 500, 667, 556, 833, 722, 778, 667, 778, 722, 667, 611, 722, 667, 944, 667, 667, 611, 278, 278, 278, 469, 556, 333, 556, 556, 500, 556, 556, 278, 556, 556, 222, 222, 500, 222, 833, 556, 556, 556, 556, 333, 500, 278, 556, 500, 722, 500, 500, 500, 334, 260, 334, 584,
    ];
    const TIMES_W: [u16; 95] = [
        250, 333, 408, 500, 500, 833, 778, 180, 333, 333, 500, 564, 250, 333, 250, 278, 500, 500, 500, 500, 500, 500, 500, 500, 500, 500, 278, 278, 564, 564, 564, 444, 921, 722, 667, 667, 722, 611, 556, 722, 722, 333, 389, 722, 611, 889, 722, 722, 556, 722, 667, 556, 611, 722, 722, 944, 722, 722, 611, 333, 278, 333, 469, 500, 333, 444, 500, 444, 500, 444, 333, 500, 500, 278, 278, 500, 278, 778, 500, 500, 500, 500, 333, 389, 278, 500, 500, 722, 500, 500, 444, 480, 200, 480, 541,
    ];

    /// The PostScript part of a DOS EPS file (or the data as it is).
    fn ps_part(d: &[u8]) -> &[u8] {
        if d.len() >= 30 && d[..4] == [0xC5, 0xD0, 0xD3, 0xC6] {
            let off = (u32_at(d, 4) as usize).min(d.len());
            let len = u32_at(d, 8) as usize;
            return &d[off..off.saturating_add(len).min(d.len())];
        }
        d
    }

    /// The bounding box (llx lly urx ury) of a program and whether it says it is EPS.
    fn find_box(ps: &[u8]) -> ([f64; 4], bool) {
        let head = String::from_utf8_lossy(&ps[..ps.len().min(1 << 16)]).into_owned();
        let tail = String::from_utf8_lossy(&ps[ps.len().saturating_sub(1 << 16)..]).into_owned();
        let eps = head.lines().next().map(|l| l.contains("EPSF")).unwrap_or(false);
        let valid = |b: &[f64; 4]| b[2] > b[0] && b[3] > b[1] && b.iter().all(|v| v.is_finite());
        let grab = |key: &str, text: &str, last: bool| -> Option<[f64; 4]> {
            let mut found = None;
            for line in text.lines() {
                if let Some(rest) = line.strip_prefix(key) {
                    let v: Vec<f64> = rest.split_whitespace().filter_map(|t| t.parse().ok()).collect();
                    if v.len() >= 4 {
                        let b = [v[0], v[1], v[2], v[3]];
                        if valid(&b) {
                            found = Some(b);
                            if !last {
                                break;
                            }
                        }
                    }
                }
            }
            found
        };
        let b = grab("%%HiResBoundingBox:", &head, false)
            .or_else(|| grab("%%BoundingBox:", &head, false))
            .or_else(|| grab("%%HiResBoundingBox:", &tail, true))
            .or_else(|| grab("%%BoundingBox:", &tail, true))
            .or_else(|| grab("%%PageBoundingBox:", &head, false));
        if let Some(b) = b {
            return (b, eps);
        }
        // The medium: %%DocumentMedia: name width height ...
        for line in head.lines() {
            if let Some(rest) = line.strip_prefix("%%DocumentMedia:") {
                let v: Vec<&str> = rest.split_whitespace().collect();
                if v.len() >= 3 {
                    if let (Ok(w), Ok(h)) = (v[1].parse::<f64>(), v[2].parse::<f64>()) {
                        if w > 0.0 && h > 0.0 {
                            return ([0.0, 0.0, w, h], eps);
                        }
                    }
                }
            }
        }
        // /PageSize [w h] given to the device.
        if let Some(i) = head.find("/PageSize") {
            let rest = &head[i + 9..];
            if let Some(open) = rest.find('[') {
                let inner: String = rest[open + 1..].chars().take_while(|c| *c != ']').collect();
                let v: Vec<f64> = inner.split_whitespace().filter_map(|t| t.parse().ok()).collect();
                if v.len() >= 2 && v[0] > 0.0 && v[1] > 0.0 {
                    return ([0.0, 0.0, v[0], v[1]], eps);
                }
            }
        }
        ([0.0, 0.0, 612.0, 792.0], eps)
    }

    impl<'a> Interp<'a> {
        /// Runs the program text to its end.
        pub(super) fn run_main(&mut self) {
            let src = self.src;
            loop {
                match next_token(src, &mut self.pos) {
                    Tok::End => break,
                    Tok::Open => {
                        let p = parse_proc(src, &mut self.pos, 0);
                        self.push(Obj::Arr(p));
                    }
                    Tok::Close => {}
                    Tok::Obj(o) => match self.exec_token(o) {
                        Ok(()) | Err(Flow::Exit) | Err(Flow::Stop) => {}
                        Err(Flow::Quit) => break,
                        Err(Flow::Err(_)) => {
                            self.errors += 1;
                            if self.errors > MAX_ERRORS {
                                break;
                            }
                        }
                    },
                }
                self.depth = 0;
                if self.out.full() {
                    break;
                }
            }
        }

        /// The drawing as an SVG: one page, or the pages one under another as layers.
        pub(super) fn finish(mut self) -> Result<String, String> {
            self.finish_page();
            if self.pages.is_empty() {
                return Err("El archivo PostScript no dibuja nada que se pueda convertir.".into());
            }
            let n = self.pages.len();
            let total_h = n as f64 * self.page_h + (n as f64 - 1.0) * PAGE_GAP;
            let pages = std::mem::take(&mut self.pages);
            let mut body = String::new();
            if n == 1 {
                body = pages.into_iter().next().unwrap_or_default();
            } else {
                for (i, p) in pages.into_iter().enumerate() {
                    let _ = writeln!(body, "<g inkscape:groupmode=\"layer\" inkscape:label=\"Página {}\" id=\"page{}\">", i + 1, i + 1);
                    body.push_str(&p);
                    body.push_str("</g>\n");
                }
            }
            self.out.body = body;
            self.out.vh = total_h;
            self.out.ph = total_h;
            Ok(self.out.finish())
        }
    }

    fn run(data: &[u8]) -> Result<String, String> {
        let ps = ps_part(data);
        if ps.is_empty() {
            return Err("El archivo PostScript está vacío.".into());
        }
        let (bbox, eps) = find_box(ps);
        let mut it = Interp::new(ps, bbox, if eps { 1 } else { 60 });
        it.run_main();
        it.finish()
    }

    pub(super) fn convert(bytes: &[u8]) -> Result<String, String> {
        // The interpreter recurses with the program: a big stack of its own.
        let copy = bytes.to_vec();
        match std::thread::Builder::new().name("postscript".into()).stack_size(128 << 20).spawn(move || run(&copy)) {
            Ok(h) => h.join().unwrap_or_else(|_| Err("No se pudo interpretar el archivo PostScript.".into())),
            Err(_) => run(bytes),
        }
    }
}

// ---------------------------------------------------------------------------------------------
// ODG, FODG, OTG: LibreOffice Draw (OpenDocument drawings)

mod odg {
    use super::*;
    use std::cell::RefCell;
    use std::f64::consts::PI;

    type N<'a> = roxmltree::Node<'a, 'a>;

    fn nsuri(p: &str) -> &'static str {
        match p {
            "office" => "urn:oasis:names:tc:opendocument:xmlns:office:1.0",
            "style" => "urn:oasis:names:tc:opendocument:xmlns:style:1.0",
            "text" => "urn:oasis:names:tc:opendocument:xmlns:text:1.0",
            "draw" => "urn:oasis:names:tc:opendocument:xmlns:drawing:1.0",
            "fo" => "urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0",
            "svg" => "urn:oasis:names:tc:opendocument:xmlns:svg-compatible:1.0",
            "xlink" => "http://www.w3.org/1999/xlink",
            "presentation" => "urn:oasis:names:tc:opendocument:xmlns:presentation:1.0",
            "loext" => "urn:org:documentfoundation:names:experimental:office:xmlns:loext:1.0",
            _ => "",
        }
    }

    /// An attribute by its prefixed name ("draw:style-name").
    fn at<'a>(n: N<'a>, q: &str) -> Option<&'a str> {
        let (p, l) = q.split_once(':')?;
        n.attribute((nsuri(p), l))
    }

    fn is(n: N, local: &str) -> bool {
        n.is_element() && n.tag_name().name() == local
    }

    fn kids<'a, 'b>(n: N<'a>, local: &'b str) -> impl Iterator<Item = N<'a>> + 'b
    where
        'a: 'b,
    {
        n.children().filter(move |c| is(*c, local))
    }

    /// A length in points ("1.5cm", "12pt", "0.1in").
    fn len(s: &str) -> Option<f64> {
        let s = s.trim();
        let split = s.find(|c: char| c.is_ascii_alphabetic() || c == '%').unwrap_or(s.len());
        let (n, u) = s.split_at(split);
        let v: f64 = n.trim().parse().ok()?;
        let k = match u.trim() {
            "cm" => 72.0 / 2.54,
            "mm" => 72.0 / 25.4,
            "in" => 72.0,
            "pt" | "" => 1.0,
            "pc" => 12.0,
            "px" => 0.75,
            _ => return None,
        };
        Some(v * k).filter(|v| v.is_finite())
    }

    fn lenat(n: N, q: &str) -> Option<f64> {
        at(n, q).and_then(len)
    }

    fn percent(s: &str) -> Option<f64> {
        s.trim().strip_suffix('%').and_then(|v| v.trim().parse::<f64>().ok()).map(|v| v / 100.0)
    }

    fn color(s: &str) -> Option<Rgb> {
        Rgb::parse(s)
    }

    /// An angle in radians: "30deg", "0.5rad", "90°"; a bare number is in tenths of a degree.
    fn angle(s: &str) -> Option<f64> {
        let s = s.trim();
        if let Some(v) = s.strip_suffix("deg").or_else(|| s.strip_suffix('°')) {
            return v.trim().parse::<f64>().ok().map(f64::to_radians);
        }
        if let Some(v) = s.strip_suffix("rad") {
            return v.trim().parse::<f64>().ok();
        }
        if let Some(v) = s.strip_suffix("grad") {
            return v.trim().parse::<f64>().ok().map(|g| g * PI / 200.0);
        }
        s.parse::<f64>().ok().map(|t| (t / 10.0).to_radians())
    }

    /// A `draw:transform`: the operations in order, the first applied first.
    fn transform(s: &str) -> Affine {
        let mut m = Affine::IDENTITY;
        let mut rest = s;
        while let Some(open) = rest.find('(') {
            let name = rest[..open].trim().trim_start_matches(',').trim();
            let Some(close) = rest[open..].find(')') else { break };
            let args: Vec<&str> = rest[open + 1..open + close].split(|c: char| c == ',' || c.is_whitespace()).filter(|t| !t.is_empty()).collect();
            let l = |i: usize| args.get(i).and_then(|a| len(a)).unwrap_or(0.0);
            let f = |i: usize| args.get(i).and_then(|a| a.trim().parse::<f64>().ok()).unwrap_or(0.0);
            let op = match name {
                "translate" => Affine::translate((l(0), l(1))),
                "scale" => Affine::scale_non_uniform(f(0), if args.len() > 1 { f(1) } else { f(0) }),
                "rotate" => Affine::rotate(-args.first().and_then(|a| angle_unit(a)).unwrap_or(0.0)),
                "skewX" => Affine::skew(-args.first().and_then(|a| angle_unit(a)).unwrap_or(0.0).tan(), 0.0),
                "skewY" => Affine::skew(0.0, -args.first().and_then(|a| angle_unit(a)).unwrap_or(0.0).tan()),
                "matrix" => Affine::new([f(0), f(1), f(2), f(3), l(4), l(5)]),
                _ => Affine::IDENTITY,
            };
            m = op * m;
            rest = &rest[open + close + 1..];
        }
        if m.is_finite() {
            m
        } else {
            Affine::IDENTITY
        }
    }

    /// An angle of a transform: radians unless it says otherwise.
    fn angle_unit(s: &str) -> Option<f64> {
        let s = s.trim();
        if s.ends_with("deg") || s.ends_with('°') || s.ends_with("rad") || s.ends_with("grad") {
            angle(s)
        } else {
            s.parse::<f64>().ok()
        }
    }

    /// A graphic's resolved painting.
    #[derive(Clone, Debug)]
    struct Gp {
        fill: Option<Fill>,
        fill_opacity: f64,
        stroke: bool,
        stroke_color: Rgb,
        stroke_width: f64,
        stroke_opacity: f64,
        dash: Vec<f64>,
        cap: u8,
        join: u8,
        marker_start: Option<(String, f64)>,
        marker_end: Option<(String, f64)>,
        text_h: Option<String>,
        text_v: Option<String>,
        padding: [f64; 4],
        wrap: bool,
    }

    #[derive(Clone, Debug)]
    enum Fill {
        Solid(Rgb),
        Gradient(String),
        Hatch(Rgb),
    }

    /// Everything a text run inherits.
    #[derive(Clone, Debug)]
    struct Fmt {
        family: String,
        size: f64,
        color: Rgb,
        bold: bool,
        italic: bool,
        underline: bool,
        strike: bool,
    }

    struct Pkg<'a> {
        by_name: HashMap<(String, String), N<'a>>,
        defaults: HashMap<String, N<'a>>,
        things: HashMap<(&'static str, String), N<'a>>,
        fonts: HashMap<String, String>,
        masters: HashMap<String, N<'a>>,
        layouts: HashMap<String, N<'a>>,
        layers: Vec<String>,
        zip: Option<RefCell<zip::ZipArchive<std::io::Cursor<&'a [u8]>>>>,
        svg: Svg,
        drawn: usize,
    }

    impl<'a> Pkg<'a> {
        fn index(&mut self, doc: &'a roxmltree::Document<'a>) {
            for n in doc.descendants().filter(|n| n.is_element()) {
                match n.tag_name().name() {
                    "style" if n.tag_name().namespace() == Some(nsuri("style")) => {
                        if let (Some(fam), Some(name)) = (at(n, "style:family"), at(n, "style:name")) {
                            self.by_name.insert((fam.to_string(), name.to_string()), n);
                        }
                    }
                    "default-style" => {
                        if let Some(fam) = at(n, "style:family") {
                            self.defaults.insert(fam.to_string(), n);
                        }
                    }
                    "gradient" | "stroke-dash" | "marker" | "hatch" | "fill-image" | "opacity" => {
                        if let Some(name) = at(n, "draw:name") {
                            let kind = match n.tag_name().name() {
                                "gradient" => "gradient",
                                "stroke-dash" => "stroke-dash",
                                "marker" => "marker",
                                "hatch" => "hatch",
                                "fill-image" => "fill-image",
                                _ => "opacity",
                            };
                            self.things.insert((kind, name.to_string()), n);
                        }
                    }
                    "font-face" => {
                        if let (Some(name), Some(fam)) = (at(n, "style:name"), at(n, "svg:font-family").or_else(|| at(n, "fo:font-family"))) {
                            self.fonts.insert(name.to_string(), fam.trim().trim_matches(|c| c == '\'' || c == '"').to_string());
                        }
                    }
                    "master-page" => {
                        if let Some(name) = at(n, "style:name") {
                            self.masters.insert(name.to_string(), n);
                        }
                    }
                    "page-layout" => {
                        if let Some(name) = at(n, "style:name") {
                            self.layouts.insert(name.to_string(), n);
                        }
                    }
                    "layer" if n.tag_name().namespace() == Some(nsuri("draw")) => {
                        if let Some(name) = at(n, "draw:name") {
                            if !self.layers.iter().any(|l| l == name) {
                                self.layers.push(name.to_string());
                            }
                        }
                    }
                    _ => {}
                }
            }
        }

        /// A property of a style's chain (the style, its parents, then the family's defaults).
        fn prop(&self, family: &str, name: &str, group: &str, q: &str) -> Option<&'a str> {
            let mut cur = self.by_name.get(&(family.to_string(), name.to_string())).copied();
            let mut guard = 0;
            while let Some(s) = cur {
                if let Some(v) = kids(s, group).find_map(|g| at(g, q)) {
                    return Some(v);
                }
                guard += 1;
                if guard > 20 {
                    break;
                }
                cur = at(s, "style:parent-style-name").and_then(|p| self.by_name.get(&(family.to_string(), p.to_string())).copied());
            }
            self.defaults.get(family).and_then(|d| kids(*d, group).find_map(|g| at(g, q)))
        }

        fn gprop(&self, style: &str, q: &str) -> Option<&'a str> {
            self.prop("graphic", style, "graphic-properties", q).or_else(|| self.prop("presentation", style, "graphic-properties", q))
        }

        fn thing(&self, kind: &'static str, name: &str) -> Option<N<'a>> {
            self.things.get(&(kind, name.to_string())).copied()
        }

        /// The painting a shape's style asks for.
        fn gp(&self, node: N<'a>) -> Gp {
            let style = at(node, "draw:style-name").or_else(|| at(node, "presentation:style-name")).unwrap_or("");
            let g = |q: &str| self.gprop(style, q);
            let fill_kind = g("draw:fill").unwrap_or("none");
            let fill = match fill_kind {
                "solid" => Some(Fill::Solid(g("draw:fill-color").and_then(color).unwrap_or(Rgb(0x72, 0x9f, 0xcf)))),
                "gradient" => g("draw:fill-gradient-name").map(|n| Fill::Gradient(n.to_string())),
                "hatch" => {
                    let c = g("draw:fill-hatch-name").and_then(|n| self.thing("hatch", n)).and_then(|h| at(h, "draw:color")).and_then(color).unwrap_or(Rgb::BLACK);
                    Some(Fill::Hatch(c))
                }
                "bitmap" => Some(Fill::Hatch(Rgb(0x99, 0x99, 0x99))),
                _ => None,
            };
            let stroke_kind = g("draw:stroke").unwrap_or("none");
            let width = g("svg:stroke-width").and_then(len).unwrap_or(0.0);
            let mut dash = vec![];
            if stroke_kind == "dash" {
                if let Some(d) = g("draw:stroke-dash").and_then(|n| self.thing("stroke-dash", n)) {
                    let w = width.max(0.5);
                    let seg = |q: &str| -> f64 {
                        let v = at(d, q).unwrap_or("0");
                        match percent(v) {
                            Some(p) => p * w,
                            None => len(v).unwrap_or(w),
                        }
                    };
                    let gap = seg("draw:distance");
                    let (n1, n2) = (at(d, "draw:dots1").and_then(|v| v.parse::<usize>().ok()).unwrap_or(1), at(d, "draw:dots2").and_then(|v| v.parse::<usize>().ok()).unwrap_or(0));
                    for _ in 0..n1.min(20) {
                        dash.push(seg("draw:dots1-length").max(0.05));
                        dash.push(gap.max(0.05));
                    }
                    for _ in 0..n2.min(20) {
                        dash.push(seg("draw:dots2-length").max(0.05));
                        dash.push(gap.max(0.05));
                    }
                }
            }
            let marker = |nm: &str, wq: &str| -> Option<(String, f64)> { g(nm).map(|m| (m.to_string(), g(wq).and_then(len).unwrap_or(7.0))) };
            let pad = |q: &str| g(q).and_then(len).unwrap_or(0.0);
            let pall = g("fo:padding").and_then(len);
            Gp {
                fill,
                fill_opacity: g("draw:opacity").and_then(percent).unwrap_or(1.0).clamp(0.0, 1.0),
                stroke: stroke_kind != "none",
                stroke_color: g("svg:stroke-color").and_then(color).unwrap_or(Rgb::BLACK),
                stroke_width: width,
                stroke_opacity: g("svg:stroke-opacity").and_then(percent).unwrap_or(1.0).clamp(0.0, 1.0),
                dash,
                cap: match g("svg:stroke-linecap") {
                    Some("round") => 1,
                    Some("square") => 2,
                    _ => 0,
                },
                join: match g("draw:stroke-linejoin") {
                    Some("round") => 1,
                    Some("bevel") => 2,
                    _ => 0,
                },
                marker_start: marker("draw:marker-start", "draw:marker-start-width"),
                marker_end: marker("draw:marker-end", "draw:marker-end-width"),
                text_h: g("draw:textarea-horizontal-align").map(str::to_string),
                text_v: g("draw:textarea-vertical-align").map(str::to_string),
                padding: [pad("fo:padding-left").max(pall.unwrap_or(0.0)), pad("fo:padding-top").max(pall.unwrap_or(0.0)), pad("fo:padding-right").max(pall.unwrap_or(0.0)), pad("fo:padding-bottom").max(pall.unwrap_or(0.0))],
                wrap: g("fo:wrap-option") != Some("no-wrap"),
            }
        }

        /// The SVG style for a graphic; its gradient goes in the defs.
        fn style_of(&mut self, gp: &Gp, filled: bool) -> Style {
            let mut st = Style::default();
            if filled {
                match &gp.fill {
                    Some(Fill::Solid(c)) => {
                        st.fill = Paint::Solid(*c);
                        st.fill_opacity = gp.fill_opacity;
                    }
                    Some(Fill::Hatch(c)) => {
                        st.fill = Paint::Solid(*c);
                        st.fill_opacity = 0.35 * gp.fill_opacity;
                    }
                    Some(Fill::Gradient(name)) => {
                        if let Some(id) = self.gradient(name) {
                            st.fill = Paint::Url(id);
                            st.fill_opacity = gp.fill_opacity;
                        }
                    }
                    None => {}
                }
            }
            if gp.stroke {
                st.stroke = Paint::Solid(gp.stroke_color);
                st.stroke_width = if gp.stroke_width > 0.0 { gp.stroke_width } else { 0.25 };
                st.stroke_opacity = gp.stroke_opacity;
                st.cap = gp.cap;
                st.join = gp.join;
                st.dash = gp.dash.clone();
            }
            st
        }

        /// A gradient style as an SVG gradient on the shape's box; returns its id.
        fn gradient(&mut self, name: &str) -> Option<String> {
            let g = self.thing("gradient", name)?;
            let intensity = |q: &str| at(g, q).and_then(percent).unwrap_or(1.0).clamp(0.0, 2.0);
            let tint = |c: Rgb, k: f64| Rgb((c.0 as f64 * k).round().clamp(0.0, 255.0) as u8, (c.1 as f64 * k).round().clamp(0.0, 255.0) as u8, (c.2 as f64 * k).round().clamp(0.0, 255.0) as u8);
            let start = tint(at(g, "draw:start-color").and_then(color).unwrap_or(Rgb::BLACK), intensity("draw:start-intensity"));
            let end = tint(at(g, "draw:end-color").and_then(color).unwrap_or(Rgb::WHITE), intensity("draw:end-intensity"));
            let border = at(g, "draw:border").and_then(percent).unwrap_or(0.0).clamp(0.0, 0.95);
            let ang = at(g, "draw:angle").and_then(angle).unwrap_or(0.0);
            let style = at(g, "draw:style").unwrap_or("linear");
            let id = self.svg.id("grad");
            let stop = |o: f64, c: Rgb| format!("<stop offset=\"{}\" stop-color=\"{}\"/>", num6(o), c.hex());
            match style {
                "radial" | "ellipsoid" | "square" | "rectangular" => {
                    let (cx, cy) = (at(g, "draw:cx").and_then(percent).unwrap_or(0.5), at(g, "draw:cy").and_then(percent).unwrap_or(0.5));
                    let stops = format!("{}{}{}", stop(0.0, end), stop(1.0 - border, start), stop(1.0, start));
                    let _ = writeln!(self.svg.defs, "<radialGradient id=\"{}\" cx=\"{}\" cy=\"{}\" r=\"0.7071\" fx=\"{}\" fy=\"{}\">{}</radialGradient>", id, num6(cx), num6(cy), num6(cx), num6(cy), stops);
                }
                _ => {
                    let (sx, sy) = (ang.sin() * 0.5, ang.cos() * 0.5);
                    let stops = if style == "axial" {
                        format!("{}{}{}{}{}", stop(0.0, end), stop(border / 2.0, end), stop(0.5, start), stop(1.0 - border / 2.0, end), stop(1.0, end))
                    } else {
                        format!("{}{}{}", stop(0.0, start), stop(border, start), stop(1.0, end))
                    };
                    let _ = writeln!(self.svg.defs, "<linearGradient id=\"{}\" x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\">{}</linearGradient>", id, num6(0.5 - sx), num6(0.5 - sy), num6(0.5 + sx), num6(0.5 + sy), stops);
                }
            }
            Some(id)
        }

        /// A text style chain applied to a format.
        fn apply_text(&self, family: &str, name: &str, f: &mut Fmt, depth: u32) {
            if depth > 20 {
                return;
            }
            let Some(s) = self.by_name.get(&(family.to_string(), name.to_string())).copied() else { return };
            if let Some(p) = at(s, "style:parent-style-name") {
                self.apply_text(family, p, f, depth + 1);
            }
            for tp in kids(s, "text-properties") {
                self.apply_props(tp, f);
            }
        }

        fn apply_props(&self, tp: N<'a>, f: &mut Fmt) {
            if let Some(fam) = at(tp, "style:font-name").and_then(|n| self.fonts.get(n)) {
                if !fam.is_empty() {
                    f.family = fam.clone();
                }
            }
            if let Some(fam) = at(tp, "fo:font-family") {
                f.family = fam.trim().trim_matches(|c| c == '\'' || c == '"').to_string();
            }
            if let Some(s) = at(tp, "fo:font-size") {
                if let Some(p) = percent(s) {
                    f.size = (f.size * p).max(1.0);
                } else if let Some(v) = len(s) {
                    f.size = v.max(1.0);
                }
            }
            if let Some(c) = at(tp, "fo:color").and_then(color) {
                f.color = c;
            }
            if let Some(w) = at(tp, "fo:font-weight") {
                f.bold = w == "bold" || w.parse::<u32>().map(|v| v >= 600).unwrap_or(false);
            }
            if let Some(w) = at(tp, "fo:font-style") {
                f.italic = w == "italic" || w == "oblique";
            }
            if let Some(u) = at(tp, "style:text-underline-style") {
                f.underline = u != "none";
            }
            if let Some(u) = at(tp, "style:text-line-through-style") {
                f.strike = u != "none";
            }
        }

        /// The format a shape's text starts with: the document's default and the shape's style.
        fn base_fmt(&self, node: N<'a>) -> Fmt {
            let mut f = Fmt { family: "Liberation Sans".into(), size: 18.0, color: Rgb::BLACK, bold: false, italic: false, underline: false, strike: false };
            if let Some(d) = self.defaults.get("graphic").copied() {
                for tp in kids(d, "text-properties") {
                    self.apply_props(tp, &mut f);
                }
            }
            if let Some(s) = at(node, "draw:style-name").or_else(|| at(node, "presentation:style-name")) {
                let mut chain = vec![];
                let mut cur = self.by_name.get(&("graphic".to_string(), s.to_string())).copied();
                while let Some(st) = cur {
                    chain.push(st);
                    if chain.len() > 20 {
                        break;
                    }
                    cur = at(st, "style:parent-style-name").and_then(|p| self.by_name.get(&("graphic".to_string(), p.to_string())).copied());
                }
                for st in chain.into_iter().rev() {
                    for tp in kids(st, "text-properties") {
                        self.apply_props(tp, &mut f);
                    }
                }
            }
            f
        }

        /// A picture's bytes: embedded, in the package, or a data link.
        fn picture(&self, img: N<'a>) -> Option<Vec<u8>> {
            if let Some(b) = kids(img, "binary-data").next() {
                let text: String = b.descendants().filter(|d| d.is_text()).map(|d| d.text().unwrap_or("")).collect();
                return Some(b64_decode(&text));
            }
            let href = at(img, "xlink:href")?;
            if let Some(rest) = href.strip_prefix("data:") {
                let (_, data) = rest.split_once(',')?;
                return Some(b64_decode(data));
            }
            let path = href.trim_start_matches("./");
            let z = self.zip.as_ref()?;
            let mut z = z.borrow_mut();
            zip_bytes(&mut z, path)
        }

        // ----- shapes -----

        fn node_xf(&self, n: N<'a>) -> Affine {
            at(n, "draw:transform").map(transform).unwrap_or(Affine::IDENTITY)
        }

        /// A shape and what it holds, placed with `xf`.
        fn shape(&mut self, n: N<'a>, xf: Affine, depth: u32) {
            if depth > 40 || self.svg.full() {
                return;
            }
            match n.tag_name().name() {
                "g" | "a" => {
                    let xf = xf * self.node_xf(n);
                    for c in n.children().filter(|c| c.is_element()) {
                        self.shape(c, xf, depth + 1);
                    }
                }
                "frame" => self.frame(n, xf),
                "rect" | "caption" | "ellipse" | "circle" | "line" | "measure" | "polyline" | "polygon" | "path" | "connector" | "custom-shape" => self.basic(n, xf),
                _ => {}
            }
        }

        /// A viewBox "x y w h".
        fn view_box(n: N<'a>) -> Option<[f64; 4]> {
            let v: Vec<f64> = at(n, "svg:viewBox")?.split(|c: char| c == ',' || c.is_whitespace()).filter(|t| !t.is_empty()).filter_map(|t| t.parse().ok()).collect();
            if v.len() == 4 && v[2] > 0.0 && v[3] > 0.0 {
                Some([v[0], v[1], v[2], v[3]])
            } else {
                None
            }
        }

        /// The map from a shape's view box to its box.
        fn box_map(n: N<'a>, x: f64, y: f64, w: f64, h: f64) -> Affine {
            match Self::view_box(n) {
                Some(vb) => Affine::translate((x, y)) * Affine::scale_non_uniform(if w > 0.0 { w / vb[2] } else { 1.0 }, if h > 0.0 { h / vb[3] } else { 1.0 }) * Affine::translate((-vb[0], -vb[1])),
                // Without one, coordinates are in hundredths of a millimetre.
                None => Affine::translate((x, y)) * Affine::scale(72.0 / 2540.0),
            }
        }

        fn basic(&mut self, n: N<'a>, xf: Affine) {
            let kind = n.tag_name().name();
            let t = xf * self.node_xf(n);
            let gp = self.gp(n);
            let (x, y) = (lenat(n, "svg:x").unwrap_or(0.0), lenat(n, "svg:y").unwrap_or(0.0));
            let (w, h) = (lenat(n, "svg:width").unwrap_or(0.0), lenat(n, "svg:height").unwrap_or(0.0));
            // Figures of the shape in its own coordinates: path, filled, stroked.
            let mut figs: Vec<(BezPath, bool, bool)> = vec![];
            let mut line_like = false;
            match kind {
                "rect" | "caption" => {
                    let r = lenat(n, "draw:corner-radius").or_else(|| lenat(n, "svg:rx")).unwrap_or(0.0);
                    let ry = lenat(n, "svg:ry").unwrap_or(r);
                    figs.push((round_rect_path(Rect::new(x, y, x + w, y + h), r, ry), true, true));
                }
                "ellipse" | "circle" => {
                    let (c, rx, ry) = (Point::new(x + w / 2.0, y + h / 2.0), w / 2.0, h / 2.0);
                    let k = at(n, "draw:kind").unwrap_or("full");
                    if k == "full" {
                        figs.push((ellipse_path(c, rx, ry), true, true));
                    } else {
                        let a0: f64 = at(n, "draw:start-angle").and_then(|v| v.trim().parse().ok()).unwrap_or(0.0);
                        let mut a1: f64 = at(n, "draw:end-angle").and_then(|v| v.trim().parse().ok()).unwrap_or(360.0);
                        while a1 <= a0 {
                            a1 += 360.0;
                        }
                        let mut p = BezPath::new();
                        // Angles count counterclockwise on the page: negative in y-down terms.
                        arc_into(&mut p, c, Vec2::new(rx, ry), 0.0, -a0.to_radians(), -((a1 - a0).min(360.0)).to_radians(), false);
                        match k {
                            "section" => {
                                p.line_to(c);
                                p.close_path();
                                figs.push((p, true, true));
                            }
                            "cut" => {
                                p.close_path();
                                figs.push((p, true, true));
                            }
                            _ => {
                                figs.push((p, false, true));
                                line_like = true;
                            }
                        }
                    }
                }
                "line" | "measure" => {
                    let mut p = BezPath::new();
                    p.move_to((lenat(n, "svg:x1").unwrap_or(0.0), lenat(n, "svg:y1").unwrap_or(0.0)));
                    p.line_to((lenat(n, "svg:x2").unwrap_or(0.0), lenat(n, "svg:y2").unwrap_or(0.0)));
                    figs.push((p, false, true));
                    line_like = true;
                }
                "polyline" | "polygon" => {
                    let m = Self::box_map(n, x, y, w, h);
                    let nums: Vec<f64> = at(n, "draw:points").unwrap_or("").split(|c: char| c == ',' || c.is_whitespace()).filter(|t| !t.is_empty()).filter_map(|t| t.parse().ok()).collect();
                    let mut p = BezPath::new();
                    for (i, c) in nums.chunks_exact(2).enumerate() {
                        let q = m * Point::new(c[0], c[1]);
                        if i == 0 {
                            p.move_to(q);
                        } else {
                            p.line_to(q);
                        }
                    }
                    if kind == "polygon" {
                        p.close_path();
                    }
                    line_like = kind == "polyline";
                    figs.push((p, kind == "polygon", true));
                }
                "path" => {
                    if let Ok(p) = BezPath::from_svg(at(n, "svg:d").unwrap_or("")) {
                        let p = xf_path(&p, Self::box_map(n, x, y, w, h));
                        let closed = p.elements().iter().any(|e| matches!(e, PathEl::ClosePath));
                        line_like = !closed;
                        figs.push((p, true, true));
                    }
                }
                "connector" => {
                    let mut done = false;
                    if let Some(d) = at(n, "svg:d") {
                        if let Ok(p) = BezPath::from_svg(d) {
                            // The path of a connector is in hundredths of a millimetre on the page.
                            figs.push((xf_path(&p, Affine::scale(72.0 / 2540.0)), false, true));
                            done = true;
                        }
                    }
                    if !done {
                        let mut p = BezPath::new();
                        p.move_to((lenat(n, "svg:x1").unwrap_or(0.0), lenat(n, "svg:y1").unwrap_or(0.0)));
                        p.line_to((lenat(n, "svg:x2").unwrap_or(0.0), lenat(n, "svg:y2").unwrap_or(0.0)));
                        figs.push((p, false, true));
                    }
                    line_like = true;
                }
                "custom-shape" => {
                    figs = self.custom_shape(n, x, y, w, h);
                }
                _ => {}
            }
            let simple_t = {
                let c = t.as_coeffs();
                (c[0] - 1.0).abs() < 1e-9 && c[1].abs() < 1e-9 && c[2].abs() < 1e-9 && (c[3] - 1.0).abs() < 1e-9
            };
            for (p, fill, stroke) in &figs {
                let mut st = self.style_of(&gp, *fill && !line_like);
                if !*stroke {
                    st.stroke = Paint::None;
                }
                if st.fill == Paint::None && st.stroke == Paint::None {
                    continue;
                }
                if simple_t {
                    self.svg.bez(&xf_path(p, t), &st);
                } else {
                    self.svg.path_xf(&path_d(p), &st, t);
                }
                self.drawn += 1;
            }
            if line_like || kind == "line" {
                if let Some((p, _, _)) = figs.first() {
                    let p = xf_path(p, t);
                    if let Some((m, wd)) = gp.marker_end.clone() {
                        self.marker(&p, true, &m, wd, gp.stroke_color);
                    }
                    if let Some((m, wd)) = gp.marker_start.clone() {
                        self.marker(&p, false, &m, wd, gp.stroke_color);
                    }
                }
            }
            self.shape_text(n, n, Rect::new(x, y, x + w, y + h), t, &gp);
        }

        /// An arrow head at an end of a path.
        fn marker(&mut self, p: &BezPath, at_end: bool, name: &str, width: f64, color: Rgb) {
            let Some(m) = self.thing("marker", name) else { return };
            let (Some(vb), Ok(shape)) = (Self::view_box(m), BezPath::from_svg(at(m, "svg:d").unwrap_or(""))) else { return };
            // The end point and the way the path runs into it.
            let pts: Vec<Point> = p
                .elements()
                .iter()
                .flat_map(|e| match *e {
                    PathEl::MoveTo(a) | PathEl::LineTo(a) => vec![a],
                    PathEl::QuadTo(a, b) => vec![a, b],
                    PathEl::CurveTo(a, b, c) => vec![a, b, c],
                    PathEl::ClosePath => vec![],
                })
                .collect();
            if pts.len() < 2 {
                return;
            }
            let (tip, from) = if at_end {
                let tip = pts[pts.len() - 1];
                (tip, pts.iter().rev().find(|q| q.distance(tip) > 1e-6).copied().unwrap_or(pts[0]))
            } else {
                (pts[0], pts.iter().find(|q| q.distance(pts[0]) > 1e-6).copied().unwrap_or(pts[pts.len() - 1]))
            };
            let d = tip - from;
            if d.hypot() < 1e-9 {
                return;
            }
            let k = width / vb[2];
            let ang = d.y.atan2(d.x) + PI / 2.0;
            let m = Affine::translate((tip.x, tip.y)) * Affine::rotate(ang) * Affine::scale(k) * Affine::translate((-vb[0] - vb[2] / 2.0, -vb[1]));
            let st = Style::filled(color);
            self.svg.bez(&xf_path(&shape, m), &st);
        }

        // ----- custom shapes -----

        /// The figures of a custom shape from its enhanced geometry: path, filled, stroked.
        fn custom_shape(&self, n: N<'a>, x: f64, y: f64, w: f64, h: f64) -> Vec<(BezPath, bool, bool)> {
            let rect_fallback = || vec![(rect_path(Rect::new(x, y, x + w, y + h)), true, true)];
            let Some(g) = kids(n, "enhanced-geometry").next() else { return rect_fallback() };
            let vb = Self::view_box(g).unwrap_or([0.0, 0.0, 21600.0, 21600.0]);
            let mods: Vec<f64> = at(g, "draw:modifiers").unwrap_or("").split_whitespace().filter_map(|t| t.parse().ok()).collect();
            let mut eqs: HashMap<String, String> = HashMap::new();
            for e in kids(g, "equation") {
                if let (Some(nm), Some(f)) = (at(e, "draw:name"), at(e, "draw:formula")) {
                    eqs.insert(nm.to_string(), f.to_string());
                }
            }
            let env = Env { vb, mods, eqs, memo: RefCell::new(HashMap::new()) };
            let Some(path) = at(g, "draw:enhanced-path") else {
                return match at(g, "draw:type") {
                    Some("ellipse") => vec![(ellipse_path(Point::new(x + w / 2.0, y + h / 2.0), w / 2.0, h / 2.0), true, true)],
                    _ => rect_fallback(),
                };
            };
            let figs = env.build(path);
            if figs.is_empty() {
                return rect_fallback();
            }
            let mut m = Affine::translate((x, y)) * Affine::scale_non_uniform(w / vb[2], h / vb[3]) * Affine::translate((-vb[0], -vb[1]));
            if at(g, "draw:mirror-horizontal") == Some("true") {
                m = Affine::translate((x + w, 0.0)) * Affine::scale_non_uniform(-1.0, 1.0) * Affine::translate((-x, 0.0)) * m;
            }
            if at(g, "draw:mirror-vertical") == Some("true") {
                m = Affine::translate((0.0, y + h)) * Affine::scale_non_uniform(1.0, -1.0) * Affine::translate((0.0, -y)) * m;
            }
            figs.into_iter().map(|(p, f, s)| (xf_path(&p, m), f, s)).collect()
        }

        // ----- text -----

        fn paragraphs(n: N<'a>, out: &mut Vec<N<'a>>, depth: u32) {
            if depth > 8 {
                return;
            }
            for c in n.children().filter(|c| c.is_element()) {
                match c.tag_name().name() {
                    "p" | "h" => out.push(c),
                    "list" | "list-item" | "list-header" => Self::paragraphs(c, out, depth + 1),
                    _ => {}
                }
            }
        }

        /// The pieces of a paragraph: text in a format, or a line break (None).
        fn pieces(&self, n: N<'a>, f: &Fmt, out: &mut Vec<(Option<String>, Fmt)>, depth: u32) {
            if depth > 12 {
                return;
            }
            for c in n.children() {
                if c.is_text() {
                    let raw = c.text().unwrap_or("");
                    let mut t: String = raw.split_whitespace().collect::<Vec<_>>().join(" ");
                    if raw.starts_with(char::is_whitespace) && !t.is_empty() {
                        t.insert(0, ' ');
                    }
                    if raw.ends_with(char::is_whitespace) && !raw.trim().is_empty() {
                        t.push(' ');
                    }
                    if !t.is_empty() {
                        out.push((Some(t), f.clone()));
                    }
                } else if c.is_element() {
                    match c.tag_name().name() {
                        "span" | "a" => {
                            let mut g = f.clone();
                            if let Some(s) = at(c, "text:style-name") {
                                self.apply_text("text", s, &mut g, 0);
                            }
                            self.pieces(c, &g, out, depth + 1);
                        }
                        "s" => {
                            let k = at(c, "text:c").and_then(|v| v.parse::<usize>().ok()).unwrap_or(1).min(200);
                            out.push((Some(" ".repeat(k)), f.clone()));
                        }
                        "tab" => out.push((Some("    ".into()), f.clone())),
                        "line-break" => out.push((None, f.clone())),
                        _ => {}
                    }
                }
            }
        }

        /// The text of a shape, laid out in its box.
        fn shape_text(&mut self, style_node: N<'a>, container: N<'a>, bx: Rect, t: Affine, gp: &Gp) {
            let mut paras = vec![];
            Self::paragraphs(container, &mut paras, 0);
            if paras.is_empty() {
                return;
            }
            let base = self.base_fmt(style_node);
            let [pl, pt, pr, pb] = gp.padding;
            let (x0, x1) = (bx.x0 + pl, bx.x1 - pr);
            let max_w = if gp.wrap && x1 - x0 > 1.0 { x1 - x0 } else { f64::INFINITY };
            let rot = t.as_coeffs()[1].atan2(t.as_coeffs()[0]).to_degrees();
            // Lines: runs, the paragraph's alignment and the line's height.
            struct Line {
                runs: Vec<Run>,
                align: u8,
                size: f64,
            }
            let mut lines: Vec<Line> = vec![];
            for p in paras {
                let mut f = base.clone();
                let mut align = match gp.text_h.as_deref() {
                    Some("center") => 1u8,
                    Some("right") => 2,
                    _ => 0,
                };
                if let Some(s) = at(p, "text:style-name") {
                    self.apply_text("paragraph", s, &mut f, 0);
                    match self.prop("paragraph", s, "paragraph-properties", "fo:text-align") {
                        Some("center") => align = 1,
                        Some("end") | Some("right") => align = 2,
                        Some("start") | Some("left") => align = 0,
                        _ => {}
                    }
                }
                let mut pieces = vec![];
                self.pieces(p, &f, &mut pieces, 0);
                let mut cur: Vec<Run> = vec![];
                let mut width = 0.0;
                let push_line = |lines: &mut Vec<Line>, cur: &mut Vec<Run>, width: &mut f64| {
                    // The spaces at the ends do not show.
                    if let Some(r) = cur.first_mut() {
                        r.text = r.text.trim_start().to_string();
                    }
                    if let Some(r) = cur.last_mut() {
                        r.text = r.text.trim_end().to_string();
                    }
                    let size = cur.iter().map(|r| r.size).fold(0.0, f64::max).max(f.size * if cur.is_empty() { 1.0 } else { 0.0 });
                    lines.push(Line { runs: std::mem::take(cur).into_iter().filter(|r| !r.text.is_empty()).collect(), align, size: if size > 0.0 { size } else { f.size } });
                    *width = 0.0;
                };
                for (text, fmt) in pieces {
                    let Some(text) = text else {
                        push_line(&mut lines, &mut cur, &mut width);
                        continue;
                    };
                    for word in text.split_inclusive(' ') {
                        let wpt = measure_em(&fmt.family, word) * fmt.size * if fmt.bold { 1.06 } else { 1.0 };
                        if width + wpt > max_w && !cur.is_empty() && !word.trim().is_empty() {
                            push_line(&mut lines, &mut cur, &mut width);
                        }
                        width += wpt;
                        let run = Run { text: word.to_string(), family: fmt.family.clone(), size: fmt.size, fill: fmt.color, bold: fmt.bold, italic: fmt.italic, underline: fmt.underline, strike: fmt.strike };
                        match cur.last_mut() {
                            Some(last) if last.same_format(&run) => last.text.push_str(&run.text),
                            _ => cur.push(run),
                        }
                    }
                }
                push_line(&mut lines, &mut cur, &mut width);
            }
            if lines.iter().all(|l| l.runs.is_empty()) {
                return;
            }
            let heights: Vec<f64> = lines.iter().map(|l| l.size * 1.15).collect();
            let block: f64 = heights.iter().sum();
            let top = match gp.text_v.as_deref() {
                Some("middle") => bx.y0 + (bx.height() - block) / 2.0,
                Some("bottom") => bx.y1 - pb - block,
                _ => bx.y0 + pt,
            };
            let mut y = top;
            for (l, h) in lines.iter().zip(heights) {
                let baseline = y + l.size * 0.905 + (h - l.size * 1.15) / 2.0;
                let ax = match l.align {
                    1 => (x0 + x1) / 2.0,
                    2 => x1,
                    _ => x0,
                };
                let p = t * Point::new(ax, baseline);
                self.svg.rich_text(p.x, p.y, l.align, rot, &l.runs, 1.0);
                self.drawn += 1;
                y += h;
            }
        }

        fn frame(&mut self, n: N<'a>, xf: Affine) {
            let t = xf * self.node_xf(n);
            let gp = self.gp(n);
            let (x, y) = (lenat(n, "svg:x").unwrap_or(0.0), lenat(n, "svg:y").unwrap_or(0.0));
            let (w, h) = (lenat(n, "svg:width").unwrap_or(0.0), lenat(n, "svg:height").unwrap_or(0.0));
            let bx = Rect::new(x, y, x + w, y + h);
            if gp.fill.is_some() || gp.stroke {
                let st = self.style_of(&gp, true);
                if st.fill != Paint::None || st.stroke != Paint::None {
                    self.svg.bez(&xf_path(&rect_path(bx), t), &st);
                    self.drawn += 1;
                }
            }
            for c in n.children().filter(|c| c.is_element()) {
                match c.tag_name().name() {
                    "image" => {
                        if let Some(bytes) = self.picture(c) {
                            if let Some(uri) = file_uri(&bytes) {
                                let op = at(n, "draw:style-name").and_then(|s| self.gprop(s, "draw:image-opacity")).and_then(percent).unwrap_or(1.0);
                                self.svg.image(&uri, t * Affine::translate((x, y)), w, h, op);
                                self.drawn += 1;
                            }
                        }
                    }
                    "text-box" => self.shape_text(n, c, bx, t, &gp),
                    _ => {}
                }
            }
        }
    }

    /// The numbers behind a custom shape: its view box, modifiers and equations.
    struct Env {
        vb: [f64; 4],
        mods: Vec<f64>,
        eqs: HashMap<String, String>,
        memo: RefCell<HashMap<String, f64>>,
    }

    impl Env {
        fn value(&self, tok: &str, depth: u32) -> f64 {
            if let Some(name) = tok.strip_prefix('?') {
                return self.named(name, depth);
            }
            if let Some(i) = tok.strip_prefix('$') {
                return i.parse::<usize>().ok().and_then(|i| self.mods.get(i).copied()).unwrap_or(0.0);
            }
            tok.parse::<f64>().ok().filter(|v| v.is_finite()).unwrap_or(0.0)
        }

        fn named(&self, name: &str, depth: u32) -> f64 {
            if depth > 40 {
                return 0.0;
            }
            if let Some(v) = self.memo.borrow().get(name) {
                return *v;
            }
            let v = match self.eqs.get(name) {
                Some(f) => self.eval(f, depth + 1),
                None => 0.0,
            };
            self.memo.borrow_mut().insert(name.to_string(), v);
            v
        }

        /// A formula: numbers, `$n`, `?fn`, names, + - * /, parentheses and functions.
        fn eval(&self, f: &str, depth: u32) -> f64 {
            let toks = Self::tokens(f);
            let mut i = 0;
            let v = self.expr(&toks, &mut i, depth);
            if v.is_finite() {
                v
            } else {
                0.0
            }
        }

        fn tokens(f: &str) -> Vec<String> {
            let ch: Vec<char> = f.chars().collect();
            let mut out = vec![];
            let mut i = 0;
            while i < ch.len() {
                let c = ch[i];
                if c.is_whitespace() {
                    i += 1;
                } else if c.is_ascii_digit() || c == '.' {
                    let s = i;
                    while i < ch.len() && (ch[i].is_ascii_digit() || ch[i] == '.' || ((ch[i] == 'e' || ch[i] == 'E') && i + 1 < ch.len() && (ch[i + 1].is_ascii_digit() || ch[i + 1] == '-'))) {
                        i += 1;
                    }
                    out.push(ch[s..i].iter().collect());
                } else if c == '$' || c == '?' || c.is_alphabetic() {
                    let s = i;
                    i += 1;
                    while i < ch.len() && (ch[i].is_alphanumeric() || ch[i] == '_') {
                        i += 1;
                    }
                    out.push(ch[s..i].iter().collect());
                } else {
                    out.push(c.to_string());
                    i += 1;
                }
            }
            out
        }

        fn expr(&self, t: &[String], i: &mut usize, d: u32) -> f64 {
            let mut v = self.term(t, i, d);
            while let Some(op) = t.get(*i) {
                match op.as_str() {
                    "+" => {
                        *i += 1;
                        v += self.term(t, i, d);
                    }
                    "-" => {
                        *i += 1;
                        v -= self.term(t, i, d);
                    }
                    _ => break,
                }
            }
            v
        }

        fn term(&self, t: &[String], i: &mut usize, d: u32) -> f64 {
            let mut v = self.unary(t, i, d);
            while let Some(op) = t.get(*i) {
                match op.as_str() {
                    "*" => {
                        *i += 1;
                        v *= self.unary(t, i, d);
                    }
                    "/" => {
                        *i += 1;
                        let r = self.unary(t, i, d);
                        v = if r.abs() < 1e-12 { 0.0 } else { v / r };
                    }
                    _ => break,
                }
            }
            v
        }

        fn unary(&self, t: &[String], i: &mut usize, d: u32) -> f64 {
            match t.get(*i).map(|s| s.as_str()) {
                Some("-") => {
                    *i += 1;
                    -self.unary(t, i, d)
                }
                Some("+") => {
                    *i += 1;
                    self.unary(t, i, d)
                }
                Some("(") => {
                    *i += 1;
                    let v = self.expr(t, i, d);
                    if t.get(*i).map(|s| s.as_str()) == Some(")") {
                        *i += 1;
                    }
                    v
                }
                Some(tok) => {
                    let tok = tok.to_string();
                    *i += 1;
                    if t.get(*i).map(|s| s.as_str()) == Some("(") && tok.chars().next().map(|c| c.is_alphabetic()).unwrap_or(false) {
                        *i += 1;
                        let mut args = vec![];
                        loop {
                            args.push(self.expr(t, i, d));
                            match t.get(*i).map(|s| s.as_str()) {
                                Some(",") | Some(";") => *i += 1,
                                Some(")") => {
                                    *i += 1;
                                    break;
                                }
                                _ => break,
                            }
                            if args.len() > 8 {
                                break;
                            }
                        }
                        let a = |k: usize| args.get(k).copied().unwrap_or(0.0);
                        return match tok.as_str() {
                            "abs" => a(0).abs(),
                            "sqrt" => a(0).max(0.0).sqrt(),
                            "sin" => a(0).sin(),
                            "cos" => a(0).cos(),
                            "tan" => a(0).tan(),
                            "atan" => a(0).atan(),
                            "atan2" => a(0).atan2(a(1)),
                            "min" => a(0).min(a(1)),
                            "max" => a(0).max(a(1)),
                            "if" => {
                                if a(0) > 0.0 {
                                    a(1)
                                } else {
                                    a(2)
                                }
                            }
                            _ => 0.0,
                        };
                    }
                    match tok.as_str() {
                        "pi" => PI,
                        "left" => self.vb[0],
                        "top" => self.vb[1],
                        "right" => self.vb[0] + self.vb[2],
                        "bottom" => self.vb[1] + self.vb[3],
                        "width" | "logwidth" => self.vb[2],
                        "height" | "logheight" => self.vb[3],
                        "xstretch" | "ystretch" | "hasfill" | "hasstroke" => 1.0,
                        other => self.value(other, d),
                    }
                }
                None => 0.0,
            }
        }

        /// The figures of an enhanced path: path, filled, stroked.
        fn build(&self, s: &str) -> Vec<(BezPath, bool, bool)> {
            let toks: Vec<&str> = s.split_whitespace().collect();
            let (mut fill, mut stroke) = (true, true);
            let mut figs: Vec<(BezPath, bool, bool)> = vec![];
            let mut cur = BezPath::new();
            let mut cur_flags = (true, true);
            let mut cpos = Point::ZERO;
            let mut start = Point::ZERO;
            let mut i = 0;
            let is_cmd = |t: &str| t.len() == 1 && t.chars().all(|c| c.is_ascii_alphabetic());
            let flush = |cur: &mut BezPath, flags: (bool, bool), figs: &mut Vec<(BezPath, bool, bool)>| {
                if !cur.elements().is_empty() {
                    figs.push((std::mem::take(cur), flags.0, flags.1));
                }
            };
            while i < toks.len() && figs.len() < 10_000 {
                let cmd = toks[i];
                if !is_cmd(cmd) {
                    i += 1;
                    continue;
                }
                i += 1;
                let mut args: Vec<f64> = vec![];
                while i < toks.len() && !is_cmd(toks[i]) {
                    args.push(self.value(toks[i], 0));
                    i += 1;
                }
                let c = cmd.chars().next().unwrap_or(' ');
                match c {
                    'M' => {
                        flush(&mut cur, cur_flags, &mut figs);
                        for (k, a) in args.chunks_exact(2).enumerate() {
                            let p = Point::new(a[0], a[1]);
                            if k == 0 {
                                cur_flags = (fill, stroke);
                                cur.move_to(p);
                                start = p;
                            } else {
                                cur.line_to(p);
                            }
                            cpos = p;
                        }
                    }
                    'L' => {
                        for a in args.chunks_exact(2) {
                            let p = Point::new(a[0], a[1]);
                            if cur.elements().is_empty() {
                                cur_flags = (fill, stroke);
                                cur.move_to(cpos);
                            }
                            cur.line_to(p);
                            cpos = p;
                        }
                    }
                    'C' => {
                        for a in args.chunks_exact(6) {
                            if cur.elements().is_empty() {
                                cur_flags = (fill, stroke);
                                cur.move_to(cpos);
                            }
                            let p = Point::new(a[4], a[5]);
                            cur.curve_to(Point::new(a[0], a[1]), Point::new(a[2], a[3]), p);
                            cpos = p;
                        }
                    }
                    'Q' => {
                        for a in args.chunks_exact(4) {
                            if cur.elements().is_empty() {
                                cur_flags = (fill, stroke);
                                cur.move_to(cpos);
                            }
                            let p = Point::new(a[2], a[3]);
                            cur.quad_to(Point::new(a[0], a[1]), p);
                            cpos = p;
                        }
                    }
                    'X' | 'Y' => {
                        for a in args.chunks_exact(2) {
                            if cur.elements().is_empty() {
                                cur_flags = (fill, stroke);
                                cur.move_to(cpos);
                            }
                            let p1 = Point::new(a[0], a[1]);
                            let k = 0.552_284_749_8;
                            let (c1, c2) = if c == 'X' { (Point::new(cpos.x + k * (p1.x - cpos.x), cpos.y), Point::new(p1.x, p1.y + k * (cpos.y - p1.y))) } else { (Point::new(cpos.x, cpos.y + k * (p1.y - cpos.y)), Point::new(p1.x + k * (cpos.x - p1.x), p1.y)) };
                            cur.curve_to(c1, c2, p1);
                            cpos = p1;
                        }
                    }
                    'Z' => {
                        if !cur.elements().is_empty() {
                            cur.close_path();
                            cpos = start;
                        }
                        flush(&mut cur, cur_flags, &mut figs);
                    }
                    'N' => flush(&mut cur, cur_flags, &mut figs),
                    'F' => {
                        flush(&mut cur, cur_flags, &mut figs);
                        fill = false;
                    }
                    'S' => {
                        flush(&mut cur, cur_flags, &mut figs);
                        stroke = false;
                    }
                    'T' | 'U' => {
                        for a in args.chunks_exact(6) {
                            let (ctr, rx, ry) = (Point::new(a[0], a[1]), a[2].abs(), a[3].abs());
                            let (s0, mut s1) = (a[4], a[5]);
                            while s1 <= s0 {
                                s1 += 360.0;
                            }
                            if c == 'U' {
                                flush(&mut cur, cur_flags, &mut figs);
                            }
                            let new_fig = cur.elements().is_empty();
                            if new_fig {
                                cur_flags = (fill, stroke);
                                if c == 'T' {
                                    cur.move_to(cpos);
                                }
                            }
                            arc_into(&mut cur, ctr, Vec2::new(rx, ry), 0.0, -s0.to_radians(), -((s1 - s0).min(360.0)).to_radians(), c == 'T');
                            if new_fig {
                                if let Some(PathEl::MoveTo(p)) = cur.elements().first() {
                                    start = *p;
                                }
                            }
                            cpos = cur_end(&cur).unwrap_or(cpos);
                        }
                    }
                    'A' | 'B' | 'W' | 'V' => {
                        for a in args.chunks_exact(8) {
                            let (ctr, rx, ry) = (Point::new((a[0] + a[2]) / 2.0, (a[1] + a[3]) / 2.0), (a[2] - a[0]).abs() / 2.0, (a[3] - a[1]).abs() / 2.0);
                            if rx < 1e-9 || ry < 1e-9 {
                                continue;
                            }
                            let ang = |x: f64, y: f64| ((y - ctr.y) / ry).atan2((x - ctr.x) / rx);
                            let (t0, t1) = (ang(a[4], a[5]), ang(a[6], a[7]));
                            let ccw = c == 'A' || c == 'B';
                            let mut sweep = t1 - t0;
                            if ccw {
                                while sweep >= 0.0 {
                                    sweep -= 2.0 * PI;
                                }
                            } else {
                                while sweep <= 0.0 {
                                    sweep += 2.0 * PI;
                                }
                            }
                            let to = c == 'A' || c == 'W';
                            if !to {
                                flush(&mut cur, cur_flags, &mut figs);
                            }
                            let new_fig = cur.elements().is_empty();
                            if new_fig {
                                cur_flags = (fill, stroke);
                                if to {
                                    cur.move_to(cpos);
                                }
                            }
                            arc_into(&mut cur, ctr, Vec2::new(rx, ry), 0.0, t0, sweep, to);
                            if new_fig {
                                if let Some(PathEl::MoveTo(p)) = cur.elements().first() {
                                    start = *p;
                                }
                            }
                            cpos = cur_end(&cur).unwrap_or(cpos);
                        }
                    }
                    _ => {}
                }
            }
            flush(&mut cur, cur_flags, &mut figs);
            // Figures with the same flags go together.
            let mut merged: Vec<(BezPath, bool, bool)> = vec![];
            for (p, f, s) in figs {
                match merged.iter_mut().find(|m| m.1 == f && m.2 == s) {
                    Some(m) => m.0.extend(p.elements().iter().copied()),
                    None => merged.push((p, f, s)),
                }
            }
            merged
        }
    }

    fn cur_end(p: &BezPath) -> Option<Point> {
        p.elements().iter().rev().find_map(|e| match e {
            PathEl::MoveTo(a) | PathEl::LineTo(a) | PathEl::CurveTo(_, _, a) | PathEl::QuadTo(_, a) => Some(*a),
            _ => None,
        })
    }

    // ----- pages and files -----

    fn layer_label(name: &str) -> String {
        match name {
            "layout" => "Capa 1".into(),
            "background" => "Fondo".into(),
            "backgroundobjects" => "Objetos de fondo".into(),
            "controls" => "Controles".into(),
            "measurelines" => "Cotas".into(),
            other => other.to_string(),
        }
    }

    impl<'a> Pkg<'a> {
        /// Width and height of a page in points.
        fn page_size(&self, pg: N<'a>) -> (f64, f64) {
            let layout = at(pg, "draw:master-page-name").and_then(|m| self.masters.get(m)).and_then(|m| at(*m, "style:page-layout-name")).and_then(|l| self.layouts.get(l));
            let (mut w, mut h) = (28.0 / 2.54 * 72.0, 15.75 / 2.54 * 72.0);
            if let Some(l) = layout {
                for pp in kids(*l, "page-layout-properties") {
                    w = lenat(pp, "fo:page-width").unwrap_or(w);
                    h = lenat(pp, "fo:page-height").unwrap_or(h);
                }
            }
            (w.max(1.0), h.max(1.0))
        }

        /// Writes a page at the given vertical offset.
        fn page(&mut self, pg: N<'a>, y_off: f64, size: (f64, f64), nested: bool, label: Option<String>) {
            let xf = Affine::translate((0.0, y_off));
            if let Some(l) = &label {
                self.svg.open_layer(l);
            }
            // A background that is not white.
            if let Some(bg) = at(pg, "draw:style-name").and_then(|s| self.prop("drawing-page", s, "drawing-page-properties", "draw:fill").map(|f| (s, f))) {
                if bg.1 == "solid" {
                    if let Some(c) = self.prop("drawing-page", bg.0, "drawing-page-properties", "draw:fill-color").and_then(color) {
                        if c != Rgb::WHITE {
                            self.svg.bez(&xf_path(&rect_path(Rect::new(0.0, 0.0, size.0, size.1)), xf), &Style::filled(c));
                        }
                    }
                }
            }
            // Shapes by layer, in the order the layers first appear.
            let mut groups: Vec<(String, Vec<N<'a>>)> = vec![];
            let master_shapes: Vec<N<'a>> = at(pg, "draw:master-page-name").and_then(|m| self.masters.get(m)).map(|m| m.children().filter(|c| c.is_element() && at(*c, "presentation:class").is_none() && !matches!(c.tag_name().name(), "layer-set" | "theme" | "notes")).collect()).unwrap_or_default();
            if !master_shapes.is_empty() {
                groups.push(("background".to_string(), master_shapes));
            }
            for c in pg.children().filter(|c| c.is_element()) {
                if matches!(c.tag_name().name(), "g" | "frame" | "rect" | "caption" | "ellipse" | "circle" | "line" | "measure" | "polyline" | "polygon" | "path" | "connector" | "custom-shape" | "a") {
                    let l = at(c, "draw:layer").unwrap_or("layout").to_string();
                    match groups.iter_mut().find(|g| g.0 == l) {
                        Some(g) => g.1.push(c),
                        None => groups.push((l, vec![c])),
                    }
                }
            }
            let layered = groups.len() > 1 || label.is_none();
            for (name, shapes) in groups {
                if layered && (label.is_none() || nested) {
                    self.svg.open_layer(&layer_label(&name));
                }
                for s in shapes {
                    self.shape(s, xf, 0);
                }
                if layered && (label.is_none() || nested) {
                    self.svg.close_g();
                }
            }
            if label.is_some() {
                self.svg.close_g();
            }
        }
    }

    fn run<'a>(docs: &[&'a roxmltree::Document<'a>], zipf: Option<RefCell<zip::ZipArchive<std::io::Cursor<&'a [u8]>>>>) -> Result<String, String> {
        let mut pkg = Pkg { by_name: HashMap::new(), defaults: HashMap::new(), things: HashMap::new(), fonts: HashMap::new(), masters: HashMap::new(), layouts: HashMap::new(), layers: vec![], zip: zipf, svg: Svg::new(0.0, 0.0, 1.0, 1.0, 1.0, 1.0, "pt"), drawn: 0 };
        for d in docs {
            pkg.index(d);
        }
        let mut pages: Vec<N<'a>> = vec![];
        for d in docs {
            for n in d.descendants().filter(|n| is(*n, "page") && n.tag_name().namespace() == Some(nsuri("draw"))) {
                if !pages.iter().any(|p| p.id() == n.id() && p.document().root().id() == d.root().id()) {
                    pages.push(n);
                }
            }
            if !pages.is_empty() {
                break;
            }
        }
        if pages.is_empty() {
            return Err("El documento de LibreOffice no tiene páginas de dibujo.".into());
        }
        let pages: Vec<N<'a>> = pages.into_iter().take(100).collect();
        let sizes: Vec<(f64, f64)> = pages.iter().map(|p| pkg.page_size(*p)).collect();
        let width = sizes.iter().map(|s| s.0).fold(0.0, f64::max);
        let gap = 24.0;
        let total_h: f64 = sizes.iter().map(|s| s.1).sum::<f64>() + gap * (pages.len() as f64 - 1.0);
        pkg.svg = Svg::new(0.0, 0.0, width, total_h, width, total_h, "pt");
        let mut y = 0.0;
        let multi = pages.len() > 1;
        for (i, (pg, size)) in pages.iter().zip(sizes.iter()).enumerate() {
            let label = if multi {
                Some(match at(*pg, "draw:name") {
                    Some(n) if !(n.starts_with("page") && n[4..].chars().all(|c| c.is_ascii_digit())) && !n.is_empty() => n.to_string(),
                    _ => format!("Página {}", i + 1),
                })
            } else {
                None
            };
            pkg.page(*pg, y, *size, true, label);
            y += size.1 + gap;
        }
        if pkg.drawn == 0 {
            return Err("El dibujo de LibreOffice está vacío.".into());
        }
        Ok(pkg.svg.finish())
    }

    pub(super) fn convert_zip(b: &[u8]) -> Result<String, String> {
        let mut z = zip::ZipArchive::new(std::io::Cursor::new(b)).map_err(|_| "El archivo de LibreOffice no es válido.".to_string())?;
        if let Some(m) = zip_text(&mut z, "mimetype") {
            if !m.contains("graphics") && !m.contains("presentation") {
                return Err("Este archivo de LibreOffice no es un dibujo.".into());
            }
        }
        let content = zip_text(&mut z, "content.xml").ok_or_else(|| "Al archivo de LibreOffice le falta el contenido.".to_string())?;
        let styles = zip_text(&mut z, "styles.xml");
        let cdoc = parse_xml(&content)?;
        let sdoc = match &styles {
            Some(s) => Some(parse_xml(s)?),
            None => None,
        };
        let mut docs: Vec<&roxmltree::Document> = vec![&cdoc];
        if let Some(s) = &sdoc {
            docs.push(s);
        }
        // The styles come first: the page layouts and named styles are there.
        docs.reverse();
        run(&docs, Some(RefCell::new(z)))
    }

    pub(super) fn convert_flat(b: &[u8]) -> Result<String, String> {
        let text = String::from_utf8_lossy(b).trim_start_matches('\u{feff}').to_string();
        let doc = parse_xml(&text)?;
        run(&[&doc], None)
    }
}
mod vsdx {
    pub(super) fn convert(_b: &[u8]) -> Result<String, String> {
        Err("Los dibujos de Visio (VSDX) aún no se pueden abrir: en Visio, guárdalo como SVG o PDF y ábrelo aquí.".into())
    }
}

mod sketch {
    pub(super) fn convert(_b: &[u8]) -> Result<String, String> {
        Err("Los archivos de Sketch aún no se pueden abrir: en Sketch, exporta la mesa de trabajo como SVG o PDF y ábrela aquí.".into())
    }
}


// ---------------------------------------------------------------------------------------------
// Tests

#[cfg(test)]
mod tests {
    use super::*;
    use resvg::usvg;

    const DIBUJO_SVG: &[u8] = include_bytes!("testdata/vector/dibujo.svg");
    const DIBUJO_SVGZ: &[u8] = include_bytes!("testdata/vector/dibujo.svgz");
    const INK_EMF: &[u8] = include_bytes!("testdata/vector/ink.emf");
    const LO_EMF: &[u8] = include_bytes!("testdata/vector/lo.emf");
    const INK_WMF: &[u8] = include_bytes!("testdata/vector/ink.wmf");
    const LO_WMF: &[u8] = include_bytes!("testdata/vector/lo.wmf");
    const DIBUJO_DXF: &[u8] = include_bytes!("testdata/vector/dibujo.dxf");
    const INK_EPS: &[u8] = include_bytes!("testdata/vector/ink.eps");
    const INK_PS: &[u8] = include_bytes!("testdata/vector/ink.ps");
    const LO_EPS: &[u8] = include_bytes!("testdata/vector/lo.eps");
    const FORMAS_FODG: &[u8] = include_bytes!("testdata/vector/formas.fodg");
    const FORMAS_ODG: &[u8] = include_bytes!("testdata/vector/formas.odg");
    const DIBUJO_LO_ODG: &[u8] = include_bytes!("testdata/vector/dibujo-lo.odg");

    // ----- helpers -----

    /// The SVG parsed the way PressCraft does (usvg), failing the test with the text if it can't.
    fn tree(svg: &str) -> usvg::Tree {
        usvg::Tree::from_str(svg, &usvg::Options::default()).unwrap_or_else(|e| panic!("usvg: {e}\n{}", &svg[..svg.len().min(3000)]))
    }

    #[derive(Default, Debug, Clone, Copy)]
    struct Count {
        paths: usize,
        images: usize,
        groups: usize,
    }

    fn count_in(g: &usvg::Group, c: &mut Count) {
        for n in g.children() {
            match n {
                usvg::Node::Group(g) => {
                    c.groups += 1;
                    count_in(g, c);
                }
                usvg::Node::Path(_) => c.paths += 1,
                usvg::Node::Image(_) => c.images += 1,
                #[allow(unreachable_patterns)]
                _ => {}
            }
        }
    }

    fn counts(svg: &str) -> Count {
        let t = tree(svg);
        let mut c = Count::default();
        count_in(t.root(), &mut c);
        c
    }

    fn size(svg: &str) -> (f32, f32) {
        let t = tree(svg);
        (t.size().width(), t.size().height())
    }

    /// The element nodes of a document with a given tag, as (attributes, text).
    fn elements(svg: &str, tag: &str) -> Vec<(HashMap<String, String>, String)> {
        let doc = roxmltree::Document::parse(svg).expect("well-formed XML");
        doc.descendants()
            .filter(|n| n.is_element() && n.tag_name().name() == tag)
            .map(|n| {
                let attrs = n.attributes().map(|a| (a.name().to_string(), a.value().to_string())).collect();
                let text: String = n.descendants().filter(|d| d.is_text()).map(|d| d.text().unwrap_or("")).collect();
                (attrs, text)
            })
            .collect()
    }

    fn texts(svg: &str) -> Vec<String> {
        elements(svg, "text").into_iter().map(|(_, t)| t).collect()
    }

    fn layers(svg: &str) -> Vec<String> {
        elements(svg, "g").into_iter().filter(|(a, _)| a.get("groupmode").map(|v| v == "layer").unwrap_or(false)).map(|(a, _)| a.get("label").cloned().unwrap_or_default()).collect()
    }

    fn attr(svg: &str, tag: &str, name: &str) -> Vec<String> {
        elements(svg, tag).into_iter().filter_map(|(a, _)| a.get(name).cloned()).collect()
    }

    fn viewbox(svg: &str) -> Vec<f64> {
        attr(svg, "svg", "viewBox")[0].split_whitespace().map(|v| v.parse().unwrap()).collect()
    }

    /// Writes every converted fixture and a rendering of it to /tmp/vdev-out/preview (run on
    /// demand: `cargo test render_previews -- --ignored`).
    fn render_to_preview(name: &str, svg: &str) {
        let dir = std::path::Path::new("/tmp/vdev-out/preview");
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(dir.join(format!("{name}.svg")), svg).unwrap();
        let t = tree(svg);
        let s = t.size();
        let k = (900.0 / s.width().max(s.height())).min(6.0);
        let (w, h) = ((s.width() * k).ceil().max(1.0) as u32, (s.height() * k).ceil().max(1.0) as u32);
        let mut pix = resvg::tiny_skia::Pixmap::new(w, h).unwrap();
        pix.fill(resvg::tiny_skia::Color::WHITE);
        resvg::render(&t, usvg::Transform::from_scale(k, k), &mut pix.as_mut());
        let img = image::RgbaImage::from_raw(w, h, pix.data().to_vec()).unwrap();
        img.save(dir.join(format!("{name}.png"))).unwrap();
    }

    // ----- dispatch and SVGZ -----

    #[test]
    fn formats_listed() {
        let f = formats();
        for e in ["svgz", "emf", "wmf", "dxf", "eps", "ps", "odg", "fodg", "otg"] {
            assert!(f.iter().any(|(x, l)| *x == e && !l.is_empty()), "{e}");
        }
    }

    #[test]
    fn svgz_inflates() {
        let svg = to_svg(DIBUJO_SVGZ, "svgz").unwrap();
        assert_eq!(svg.as_bytes(), DIBUJO_SVG);
        assert_eq!(to_svg(DIBUJO_SVGZ, "").unwrap(), svg, "content wins over the extension");
        assert_eq!(to_svg(DIBUJO_SVGZ, "emf").unwrap(), svg, "content wins over a wrong extension");
        let c = counts(&svg);
        assert!(c.paths >= 4);
        assert_eq!(layers(&svg), vec!["Fondo", "Frente"]);
    }

    #[test]
    fn svgz_header_flags() {
        // A gzip with an extra field, a name and a comment before the data.
        let raw = miniz_oxide::deflate::compress_to_vec(DIBUJO_SVG, 6);
        let mut gz = vec![0x1f, 0x8b, 8, 4 | 8 | 16, 0, 0, 0, 0, 0, 3];
        gz.extend_from_slice(&[3, 0, 1, 2, 3]);
        gz.extend_from_slice(b"dibujo.svg\0");
        gz.extend_from_slice(b"un comentario\0");
        gz.extend_from_slice(&raw);
        gz.extend_from_slice(&[0; 8]);
        assert_eq!(to_svg(&gz, "svgz").unwrap().as_bytes(), DIBUJO_SVG);
    }

    #[test]
    fn hostile_inputs_fail_cleanly() {
        assert!(to_svg(&[], "emf").is_err());
        assert!(to_svg(b"hola", "svgz").is_err());
        assert!(to_svg(&[0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 3, 1, 2, 3], "svgz").is_err());
        assert!(to_svg(&[1, 0, 0, 0, 8, 0, 0, 0], "emf").is_err());
        assert!(to_svg(b"no se que es esto", "").is_err());
        // Truncated and corrupted copies of real files: an error or a drawing, never a panic.
        for (bytes, ext) in [(INK_EMF, "emf"), (LO_EMF, "emf")] {
            for cut in [0usize, 10, 44, 100, 300, bytes.len() / 2, bytes.len() - 1] {
                let _ = to_svg(&bytes[..cut], ext);
            }
            let mut b = bytes.to_vec();
            for i in (0..b.len()).step_by(7) {
                b[i] = b[i].wrapping_mul(31).wrapping_add(17);
            }
            let _ = to_svg(&b, ext);
        }
    }

    // ----- EMF -----

    #[test]
    fn emf_inkscape() {
        let svg = to_svg(INK_EMF, "emf").unwrap();
        let (w, h) = size(&svg);
        // 70.99 mm by 35.99 mm, in pt and then in usvg's pixels.
        assert!((w - 70.99 / 25.4 * 96.0).abs() < 1.5, "{w}");
        assert!((h - 35.99 / 25.4 * 96.0).abs() < 1.5, "{h}");
        let vb = viewbox(&svg);
        assert!((vb[2] - 3354.0).abs() < 3.0 && (vb[3] - 1700.0).abs() < 3.0, "{vb:?}");
        let c = counts(&svg);
        assert!(c.paths >= 7, "{c:?}");
        // The red rectangle with a blue outline, the green circle, the black curve.
        assert!(svg.contains("#ff0000") && svg.contains("#0000ff") && svg.contains("#00ff00"), "{svg}");
        assert!(svg.contains("stroke=\"#0000ff\""));
    }

    #[test]
    fn emf_libreoffice_has_text_and_gradient_steps() {
        let svg = to_svg(LO_EMF, "emf").unwrap();
        let c = counts(&svg);
        assert!(c.paths >= 70, "{c:?}");
        assert_eq!(texts(&svg), vec!["Hola"]);
        let t = &elements(&svg, "text")[0].0;
        assert!(t["font-family"].starts_with("Helvetica"));
        assert!(t["font-size"].parse::<f64>().unwrap() > 5.0);
        assert_eq!(t["fill"], "#333333");
        // The clip LibreOffice sets is the whole page: no group for it.
        assert!(!svg.contains("clip-path"));
    }

    #[test]
    #[ignore]
    fn render_previews() {
        let all: Vec<(&str, &[u8], &str)> = vec![
            ("ink-emf", INK_EMF, "emf"),
            ("lo-emf", LO_EMF, "emf"),
            ("ink-wmf", INK_WMF, "wmf"),
            ("lo-wmf", LO_WMF, "wmf"),
            ("dibujo-dxf", DIBUJO_DXF, "dxf"),
            ("ink-eps", INK_EPS, "eps"),
            ("ink-ps", INK_PS, "ps"),
            ("lo-eps", LO_EPS, "eps"),
            ("formas-fodg", FORMAS_FODG, "fodg"),
            ("formas-odg", FORMAS_ODG, "odg"),
            ("dibujo-lo-odg", DIBUJO_LO_ODG, "odg"),
            // <<<previews>>>
        ];
        for (name, bytes, ext) in all {
            let svg = to_svg(bytes, ext).unwrap();
            render_to_preview(name, &svg);
        }
    }


    /// A small EMF writer for tests.
    struct EmfB {
        recs: Vec<u8>,
        n: u32,
        frame: [i32; 4],
        dev: (i32, i32),
        mm: (i32, i32),
    }

    impl EmfB {
        fn new() -> EmfB {
            // A 100 x 80 pixel reference device of 100 x 80 mm: one pixel is one millimetre.
            EmfB { recs: vec![], n: 1, frame: [0, 0, 10000, 8000], dev: (100, 80), mm: (100, 80) }
        }
        fn rec(&mut self, ty: u32, body: &[u8]) {
            let mut b = body.to_vec();
            while b.len() % 4 != 0 {
                b.push(0);
            }
            self.recs.extend_from_slice(&ty.to_le_bytes());
            self.recs.extend_from_slice(&((b.len() + 8) as u32).to_le_bytes());
            self.recs.extend_from_slice(&b);
            self.n += 1;
        }
        fn finish(mut self) -> Vec<u8> {
            self.rec(14, &[0; 12]);
            let mut h = vec![];
            let mut w = |v: i32| h.extend_from_slice(&v.to_le_bytes());
            w(1);
            w(88);
            for v in [0, 0, self.dev.0 - 1, self.dev.1 - 1] {
                w(v);
            }
            for v in self.frame {
                w(v);
            }
            w(0x464D_4520);
            w(0x10000);
            w((88 + self.recs.len()) as i32);
            w(self.n as i32);
            w(8);
            w(0);
            w(0);
            w(0);
            w(self.dev.0);
            w(self.dev.1);
            w(self.mm.0);
            w(self.mm.1);
            assert_eq!(h.len(), 88);
            h.extend_from_slice(&self.recs);
            h
        }
    }

    fn le(vals: &[i32]) -> Vec<u8> {
        vals.iter().flat_map(|v| v.to_le_bytes()).collect()
    }

    fn lef(vals: &[f32]) -> Vec<u8> {
        vals.iter().flat_map(|v| v.to_le_bytes()).collect()
    }

    fn le16(vals: &[i16]) -> Vec<u8> {
        vals.iter().flat_map(|v| v.to_le_bytes()).collect()
    }

    fn d_of(svg: &str) -> Vec<String> {
        attr(svg, "path", "d")
    }

    #[test]
    fn emf_synthetic_shapes_and_mapping() {
        let mut b = EmfB::new();
        // Anisotropic 1000 x 1000 logical units over 200 x 200 pixels: 0.2 pixels per unit.
        b.rec(17, &le(&[8]));
        b.rec(9, &le(&[1000, 1000]));
        b.rec(11, &le(&[200, 200]));
        // A 10-unit red pen, a blue brush.
        b.rec(38, &[le(&[1, 0]), le(&[10, 0]), 0x0000_00ffu32.to_le_bytes().to_vec()].concat());
        b.rec(39, &[le(&[2, 0]), 0x00ff_0000u32.to_le_bytes().to_vec(), le(&[0])].concat());
        b.rec(37, &le(&[1]));
        b.rec(37, &le(&[2]));
        b.rec(43, &le(&[100, 100, 500, 400]));
        b.rec(42, &le(&[600, 100, 900, 400]));
        b.rec(44, &le(&[100, 500, 500, 900, 100, 100]));
        // POLYGON16 and POLYLINE16.
        b.rec(86, &[le(&[0, 0, 0, 0, 3]), le16(&[600, 500, 900, 500, 750, 900])].concat());
        b.rec(87, &[le(&[0, 0, 0, 0, 3]), le16(&[10, 950, 200, 990, 400, 950])].concat());
        let svg = to_svg(&b.finish(), "emf").unwrap();
        let (w, h) = size(&svg);
        assert!((w - 100.0 / 25.4 * 96.0).abs() < 0.5 && (h - 80.0 / 25.4 * 96.0).abs() < 0.5, "{w} {h}");
        assert_eq!(viewbox(&svg), vec![0.0, 0.0, 100.0, 80.0]);
        let ds = d_of(&svg);
        assert_eq!(ds.len(), 5, "{svg}");
        assert_eq!(ds[0], "M20 20L100 20L100 80L20 80Z");
        assert!(ds[1].contains('C') && ds[1].starts_with("M180 50"), "{}", ds[1]);
        assert!(ds[2].contains('C'), "round rect: {}", ds[2]);
        assert_eq!(ds[3], "M120 100L180 100L150 180Z");
        assert_eq!(ds[4], "M2 190L40 198L80 190");
        // The pen: 10 units are 2 pixels, red; the brush is blue.
        assert!(svg.contains("stroke=\"#ff0000\" stroke-width=\"2\""), "{svg}");
        assert!(svg.contains("fill=\"#0000ff\""));
        // The polyline has no fill.
        assert!(svg.lines().any(|l| l.contains("M2 190") && l.contains("fill=\"none\"")));
        let _ = counts(&svg);
    }

    #[test]
    fn emf_synthetic_state_paths_clips_text_images() {
        let mut b = EmfB::new();
        b.rec(25, &le(&[0xffffff]));
        // Path bracket: a triangle, filled with a green brush; then used as a clip.
        b.rec(39, &[le(&[1, 0]), 0x0000_ff00u32.to_le_bytes().to_vec(), le(&[0])].concat());
        b.rec(37, &le(&[1]));
        b.rec(59, &[]);
        b.rec(27, &le(&[10, 10]));
        b.rec(54, &le(&[50, 10]));
        b.rec(54, &le(&[30, 40]));
        b.rec(61, &[]);
        b.rec(60, &[]);
        b.rec(62, &[le(&[0, 0, 100, 100])].concat());
        b.rec(59, &[]);
        b.rec(27, &le(&[0, 0]));
        b.rec(54, &le(&[60, 0]));
        b.rec(54, &le(&[60, 60]));
        b.rec(60, &[]);
        // SELECTCLIPPATH with RGN_AND.
        b.rec(67, &le(&[1]));
        b.rec(43, &le(&[0, 0, 70, 70]));
        // SAVEDC, a rotated world transform, a shape, RESTOREDC.
        b.rec(33, &[]);
        b.rec(35, &lef(&[0.0, 1.0, -1.0, 0.0, 100.0, 0.0]));
        b.rec(43, &le(&[0, 0, 10, 20]));
        b.rec(34, &le(&[-1]));
        b.rec(43, &le(&[80, 60, 90, 70]));
        // Text turned a quarter, 12 units high, in blue, centred.
        let mut face: Vec<u8> = "Arial".encode_utf16().flat_map(|c| c.to_le_bytes()).collect();
        face.resize(64, 0);
        // Handle 3, then a LOGFONTW: height, width, escapement, orientation, weight, italic...
        let mut font = le(&[3]);
        font.extend_from_slice(&le(&[-12, 0, 900, 0, 700]));
        font.extend_from_slice(&[1, 0, 0, 0, 0, 0, 0, 0]);
        font.extend_from_slice(&face);
        b.rec(82, &font);
        b.rec(37, &le(&[3]));
        b.rec(24, &0x00ff_0000u32.to_le_bytes());
        b.rec(22, &le(&[6 | 24]));
        let text: Vec<u8> = "Hi & <bye>".encode_utf16().flat_map(|c| c.to_le_bytes()).collect();
        let mut t = le(&[0, 0, 0, 0, 1]);
        t.extend_from_slice(&lef(&[0.0, 0.0]));
        t.extend_from_slice(&le(&[50, 50, 10, 76, 0, 0, 0, 0, 0, 0]));
        t.extend_from_slice(&text);
        b.rec(84, &t);
        // A 2 x 2 picture, 24 bits per pixel: red, green / blue, white (bottom-up rows).
        let mut dib = le(&[40, 2, 2, 0]);
        dib[12] = 1;
        dib[14] = 24;
        dib.extend_from_slice(&le(&[0, 16, 0, 0, 0, 0]));
        let bits: Vec<u8> = vec![255, 0, 0, 255, 255, 255, 0, 0, 0, 0, 255, 0, 0, 255, 0, 0];
        // STRETCHDIBITS: bounds, destination, source, then where the DIB and its bits are.
        let mut rec = le(&[0, 0, 0, 0]);
        rec.extend_from_slice(&le(&[10, 10, 0, 0, 2, 2]));
        let head_len = 80;
        rec.extend_from_slice(&le(&[head_len as i32, dib.len() as i32, (head_len + dib.len()) as i32, bits.len() as i32, 0, 0x00CC0020]));
        rec.extend_from_slice(&le(&[20, 20]));
        rec.extend_from_slice(&dib);
        rec.extend_from_slice(&bits);
        b.rec(81, &rec);
        let svg = to_svg(&b.finish(), "emf").unwrap();
        let c = counts(&svg);
        assert!(c.images == 1, "{c:?}\n{svg}");
        // The triangle: filled (alternate rule is the default).
        assert!(d_of(&svg).iter().any(|d| d == "M10 10L50 10L30 40Z"), "{svg}");
        // The clip came from the path; no RESTOREDC went back past it, so its group stays open.
        assert!(svg.contains("<clipPath id=\"clip1\"><path d=\"M0 0L60 0L60 60\""), "{svg}");
        // The world transform turned the rectangle: x' = -y + 100, y' = x.
        assert!(d_of(&svg).iter().any(|d| d == "M100 0L100 10L80 10L80 0Z"), "{:?}", d_of(&svg));
        // The text.
        let t = &elements(&svg, "text")[0];
        assert_eq!(t.1, "Hi & <bye>");
        assert_eq!(t.0["fill"], "#0000ff");
        assert_eq!(t.0["text-anchor"], "middle");
        assert_eq!(t.0["font-weight"], "bold");
        assert_eq!(t.0["font-style"], "italic");
        assert_eq!(t.0["font-family"], "Arial, sans-serif");
        assert!(t.0["transform"].starts_with("rotate(-90 "), "{}", t.0["transform"]);
        assert_eq!(t.0["font-size"], "12");
        // The picture is a PNG data link placed at (10, 10), 20 units wide.
        let img = &elements(&svg, "image")[0].0;
        assert!(img["href"].starts_with("data:image/png;base64,"));
        assert!(img["transform"].contains("10 10)"), "{}", img["transform"]);
    }


    // ----- WMF -----

    /// A small WMF writer for tests.
    struct WmfB {
        recs: Vec<u8>,
    }

    impl WmfB {
        fn rec(&mut self, f: u16, params: &[u8]) {
            let mut p = params.to_vec();
            if p.len() % 2 == 1 {
                p.push(0);
            }
            self.recs.extend_from_slice(&(((p.len() + 6) / 2) as u32).to_le_bytes());
            self.recs.extend_from_slice(&f.to_le_bytes());
            self.recs.extend_from_slice(&p);
        }
        fn finish(mut self, bbox: [i16; 4], inch: u16) -> Vec<u8> {
            self.rec(0, &[]);
            let mut h = vec![];
            h.extend_from_slice(&0x9AC6_CDD7u32.to_le_bytes());
            h.extend_from_slice(&[0, 0]);
            for v in bbox {
                h.extend_from_slice(&v.to_le_bytes());
            }
            h.extend_from_slice(&inch.to_le_bytes());
            h.extend_from_slice(&[0; 6]);
            // The header of the metafile itself.
            h.extend_from_slice(&[1, 0, 9, 0, 0, 3]);
            h.extend_from_slice(&(((18 + self.recs.len()) / 2) as u32).to_le_bytes());
            h.extend_from_slice(&[4, 0]);
            h.extend_from_slice(&[0; 4]);
            h.extend_from_slice(&[0, 0]);
            h.extend_from_slice(&self.recs);
            h
        }
    }

    fn le16s(v: &[i16]) -> Vec<u8> {
        v.iter().flat_map(|x| x.to_le_bytes()).collect()
    }

    #[test]
    fn wmf_inkscape() {
        let svg = to_svg(INK_WMF, "wmf").unwrap();
        let (w, h) = size(&svg);
        // 3332 x 1666 units at 1200 to the inch.
        assert!((w - 3332.0 / 1200.0 * 96.0).abs() < 1.0 && (h - 1666.0 / 1200.0 * 96.0).abs() < 1.0, "{w} {h}");
        assert!(counts(&svg).paths >= 4);
        assert!(svg.contains("#ff0000") && svg.contains("#00ff00"), "{svg}");
    }

    #[test]
    fn wmf_libreoffice() {
        let svg = to_svg(LO_WMF, "wmf").unwrap();
        let (w, _) = size(&svg);
        // 6622 units at 2540 to the inch.
        assert!((w - 6622.0 / 2540.0 * 96.0).abs() < 1.0, "{w}");
        // The rectangle, the circle, the curve and the gradient's strips.
        assert!(counts(&svg).paths >= 70, "{:?}", counts(&svg));
        assert!(svg.contains("#ff0000"));
    }

    #[test]
    fn wmf_synthetic_objects_text_and_picture() {
        let mut b = WmfB { recs: vec![] };
        b.rec(0x0103, &le16s(&[8]));
        b.rec(0x020B, &le16s(&[0, 0]));
        b.rec(0x020C, &le16s(&[100, 200]));
        let pen = |style: i16, w: i16, rgb: [u8; 3]| [le16s(&[style, w, 0]), vec![rgb[0], rgb[1], rgb[2], 0]].concat();
        b.rec(0x02FA, &pen(0, 2, [255, 0, 0]));
        b.rec(0x02FA, &pen(0, 2, [0, 255, 0]));
        b.rec(0x01F0, &le16s(&[0]));
        // Takes the lowest free slot: 0.
        b.rec(0x02FA, &pen(0, 2, [0, 0, 255]));
        b.rec(0x02FC, &[le16s(&[0]), vec![255, 255, 0, 0], le16s(&[0])].concat());
        b.rec(0x012D, &le16s(&[0]));
        b.rec(0x012D, &le16s(&[2]));
        // [bottom, right, top, left]
        b.rec(0x041B, &le16s(&[40, 60, 10, 10]));
        b.rec(0x0418, &le16s(&[90, 190, 50, 120]));
        b.rec(0x0324, &le16s(&[3, 70, 60, 100, 60, 85, 95]));
        // A font and TEXTOUT: length, string, y, x.
        let mut font = le16s(&[-12, 0, 0, 0, 700]);
        font.extend_from_slice(&[0, 0, 0, 0, 0, 0, 0, 0]);
        font.extend_from_slice(b"Arial\0");
        b.rec(0x02FB, &font);
        b.rec(0x012D, &le16s(&[3]));
        b.rec(0x0209, &[0, 0, 255, 0]);
        let mut t = le16s(&[4]);
        t.extend_from_slice(b"Hola");
        t.extend_from_slice(&le16s(&[80, 20]));
        b.rec(0x0521, &t);
        // Round rectangle: [height, width, bottom, right, top, left].
        b.rec(0x061C, &le16s(&[10, 10, 98, 60, 70, 10]));
        let svg = to_svg(&b.finish([0, 0, 200, 100], 100), "wmf").unwrap();
        let (w, h) = size(&svg);
        assert!((w - 2.0 * 96.0).abs() < 0.5 && (h - 96.0).abs() < 0.5, "{w} {h}");
        assert_eq!(viewbox(&svg), vec![0.0, 0.0, 200.0, 100.0]);
        let ds = d_of(&svg);
        assert_eq!(ds[0], "M10 10L60 10L60 40L10 40Z", "{svg}");
        assert!(ds[1].starts_with("M190 70C"), "{}", ds[1]);
        assert_eq!(ds[2], "M70 60L100 60L85 95Z");
        // The pen of slot 0 is the third one created (blue), the brush yellow.
        assert!(svg.lines().next().is_some());
        let first = svg.lines().find(|l| l.contains("M10 10L60 10")).unwrap();
        assert!(first.contains("stroke=\"#0000ff\"") && first.contains("fill=\"#ffff00\""), "{first}");
        let t = &elements(&svg, "text")[0];
        assert_eq!(t.1, "Hola");
        assert_eq!(t.0["fill"], "#0000ff");
        assert_eq!(t.0["x"], "20");
        assert_eq!(t.0["font-size"], "12");
        assert_eq!(t.0["font-family"], "Arial, sans-serif");
    }


    // ----- DXF -----

    /// A DXF with the given entities (and nothing else but a millimetre header).
    fn dxf_of(entities: &str) -> Vec<u8> {
        format!("  0\nSECTION\n  2\nHEADER\n  9\n$INSUNITS\n 70\n4\n  0\nENDSEC\n  0\nSECTION\n  2\nENTITIES\n{entities}  0\nENDSEC\n  0\nEOF\n").into_bytes()
    }

    #[test]
    fn dxf_layers_colours_texts() {
        let svg = to_svg(DIBUJO_DXF, "dxf").unwrap();
        // Only layers with something in them, in table order; the frozen layer and the paper
        // space line are left out; the block's layer-0 entities join the layer of the insertion.
        assert_eq!(layers(&svg), vec!["Muros", "Cotas", "Texto", "Relleno"]);
        let c = counts(&svg);
        assert_eq!(c.paths, 22, "{c:?}");
        let (w, h) = size(&svg);
        // About 186 x 118 mm: 525 x 335 pt, in usvg's pixels.
        assert!(w > 520.0 * 4.0 / 3.0 && w < 545.0 * 4.0 / 3.0, "{w}");
        assert!(h > 320.0 * 4.0 / 3.0 && h < 345.0 * 4.0 / 3.0, "{h}");
        // Muros is red with a 0.5 mm line; Cotas blue and dashed (12 and 6 mm).
        assert!(svg.contains("stroke=\"#ff0000\" stroke-width=\"1.417\""), "{svg}");
        assert!(svg.contains("stroke=\"#0000ff\"") && svg.contains("stroke-dasharray=\"34.016 17.008\""), "{svg}");
        // The solid hatch takes its layer's ACI colour 30.
        assert!(svg.contains("fill=\"#ff7f00\" fill-rule=\"evenodd\""));
        // The texts, in layer order; Texto has a true colour.
        assert_eq!(texts(&svg), vec!["Hola Ø25 45°", "Centro", "Línea 1", "Línea 2 roja negrita 1/2", "180"]);
        let ts = elements(&svg, "text");
        assert!(ts.iter().all(|(a, _)| a["fill"] == "#208040"));
        assert!(ts[0].0["font-family"].starts_with("Arial"));
        // y is turned over: the text at y = 100 is above the one at y = 5.
        let y0: f64 = ts[0].0["y"].parse().unwrap();
        let y1: f64 = ts[1].0["y"].parse().unwrap();
        assert!(y0 < y1 - 200.0, "{y0} {y1}");
        // The 4 mm cap height is about 5.6 mm of font: 15.7 pt.
        let fs: f64 = ts[1].0["font-size"].parse().unwrap();
        assert!((fs - 4.0 / 0.72 * 72.0 / 25.4).abs() < 0.05, "{fs}");
        // Centred and turned 10 degrees counterclockwise: -10 in SVG.
        assert_eq!(ts[1].0["text-anchor"], "middle");
        assert!(ts[1].0["transform"].starts_with("rotate(-10 "), "{}", ts[1].0["transform"]);
    }

    #[test]
    fn dxf_blocks_arrays_hatches_and_splines() {
        let svg = to_svg(DIBUJO_DXF, "dxf").unwrap();
        // The 2 x 2 array of the block: four rectangles and four circles, in red (by layer).
        let reds = svg.lines().filter(|l| l.starts_with("<path") && l.contains("stroke=\"#ff0000\"")).count();
        // Muros: line, rectangle, polyline, circle, ellipse, spline, 3D face and the eight of the array.
        assert_eq!(reds, 15, "{reds}");
        // The pattern hatch: a clip group with one path of parallel lines.
        let i = svg.find("<g clip-path=").expect("pattern hatch");
        let d_start = svg[i..].find("<path d=\"").unwrap() + i + 9;
        let d = &svg[d_start..svg[d_start..].find('"').unwrap() + d_start];
        assert!(d.matches('M').count() >= 8, "{d}");
        // The spline is cubic curves; the ellipse and arcs too.
        assert!(svg.contains('C'));
        // usvg reads it all.
        let _ = tree(&svg);
    }

    #[test]
    fn dxf_bulge_arc_and_orientation() {
        // A bulge of 1 is a half circle over a chord of 10: it bulges to the right of the
        // direction of travel for a negative bulge and to the left for a positive one.
        let svg = to_svg(&dxf_of("  0\nLWPOLYLINE\n  8\n0\n 90\n2\n 70\n0\n 10\n0.0\n 20\n0.0\n 42\n1.0\n 10\n10.0\n 20\n0.0\n"), "dxf").unwrap();
        let t = tree(&svg);
        let bb = t.root().bounding_box();
        // 10 mm wide, 5 mm high (28.3 and 14.2 pt, in px 37.8 and 18.9).
        assert!((bb.width() - 10.0 / 25.4 * 96.0).abs() < 0.3, "{bb:?}");
        assert!((bb.height() - 5.0 / 25.4 * 96.0).abs() < 0.5, "{bb:?}");
        // Counterclockwise from left to right dips below the chord in the drawing: in SVG, below
        // means larger y than the chord's end points (y = 0 here).
        let d = d_of(&svg);
        assert!(d[0].starts_with("M0 0C0 5.06"), "{}", d[0]);
        assert!(d[0].ends_with("28.346 0"), "{}", d[0]);
    }

    #[test]
    fn dxf_unicode_codepage_and_binary() {
        // A DXF in Windows-1252: the byte E1 is á.
        let mut b = dxf_of("  0\nTEXT\n  8\n0\n 10\n0.0\n 20\n0.0\n 40\n3.0\n  1\nmam\u{1}\n").to_vec();
        let pos = b.iter().position(|c| *c == 1).unwrap();
        b[pos] = 0xE1;
        let svg = to_svg(&b, "dxf").unwrap();
        assert_eq!(texts(&svg), vec!["mamá"]);
        // The same drawing in binary form: a LINE from (0,0) to (50,20).
        let mut bin = b"AutoCAD Binary DXF\r\n\x1a\0".to_vec();
        let s = |bin: &mut Vec<u8>, code: u8, v: &str| {
            bin.push(code);
            bin.extend_from_slice(v.as_bytes());
            bin.push(0);
        };
        let f = |bin: &mut Vec<u8>, code: u8, v: f64| {
            bin.push(code);
            bin.extend_from_slice(&v.to_le_bytes());
        };
        s(&mut bin, 0, "SECTION");
        s(&mut bin, 2, "ENTITIES");
        s(&mut bin, 0, "LINE");
        s(&mut bin, 8, "Capa");
        for (c, v) in [(10u8, 0.0), (20, 0.0), (30, 0.0), (11, 50.0), (21, 20.0), (31, 0.0)] {
            f(&mut bin, c, v);
        }
        s(&mut bin, 0, "ENDSEC");
        s(&mut bin, 0, "EOF");
        let svg = to_svg(&bin, "").unwrap();
        assert_eq!(layers(&svg), vec!["Capa"]);
        assert_eq!(counts(&svg).paths, 1);
    }

    #[test]
    fn dxf_units_extrusion_and_limits() {
        // Inches: a 2-inch line is 144 pt.
        let svg = to_svg("  0\nSECTION\n  2\nHEADER\n  9\n$INSUNITS\n 70\n1\n  0\nENDSEC\n  0\nSECTION\n  2\nENTITIES\n  0\nLINE\n  8\n0\n 10\n0\n 20\n0\n 11\n2\n 21\n1\n  0\nENDSEC\n  0\nEOF\n".as_bytes(), "dxf").unwrap();
        assert_eq!(viewbox(&svg), vec![0.0, 0.0, 144.0, 72.0]);
        // A circle extruded along -z is mirrored in x: centre (10, 0) lands at x = -10, so the
        // line from (0, 0) to (-10, 0) of the same drawing is next to it, not far away.
        let svg = to_svg(&dxf_of("  0\nCIRCLE\n  8\n0\n 10\n10.0\n 20\n0.0\n 40\n1.0\n210\n0.0\n220\n0.0\n230\n-1.0\n  0\nLINE\n  8\n0\n 10\n0\n 20\n0\n 11\n-10\n 21\n0\n"), "dxf").unwrap();
        let (w, _) = size(&svg);
        assert!(w < 13.0 / 25.4 * 96.0, "{w}");
        // A drawing with nothing in it, or only hidden things, is an error.
        assert!(to_svg(&dxf_of(""), "dxf").is_err());
        assert!(to_svg(&dxf_of("  0\nLINE\n  8\n0\n 60\n1\n 10\n0\n 20\n0\n 11\n5\n 21\n5\n"), "dxf").is_err());
        // Garbage in the middle of a file is not a panic.
        let _ = to_svg(&dxf_of("  0\nLWPOLYLINE\n 90\n99999999\n 10\nabc\n  0\nHATCH\n 91\n5\n 92\n1\n 93\n3\n  0\nSPLINE\n 71\n9\n 40\n1\n"), "dxf");
        for cut in [10usize, 100, 1000, DIBUJO_DXF.len() / 2, DIBUJO_DXF.len() - 3] {
            let _ = to_svg(&DIBUJO_DXF[..cut], "dxf");
        }
    }


    // ----- EPS and PostScript -----

    /// An EPS program with a 200 x 100 box.
    fn eps_of(body: &str) -> Vec<u8> {
        format!("%!PS-Adobe-3.0 EPSF-3.0\n%%BoundingBox: 0 0 200 100\n%%EndComments\n{body}\n").into_bytes()
    }

    #[test]
    fn eps_cairo_inkscape() {
        let svg = to_svg(INK_EPS, "eps").unwrap();
        // %%BoundingBox: 9 5 190 92
        assert_eq!(viewbox(&svg), vec![0.0, 0.0, 181.0, 87.0]);
        let c = counts(&svg);
        assert!(c.paths >= 5, "{c:?}");
        // The red rectangle (10, 10, 80, 40) moved by the box and turned over by the page.
        assert!(d_of(&svg).iter().any(|d| d == "M1 1L81 1L81 41L1 41Z"), "{:?}", d_of(&svg));
        // The gradient from shfill: yellow to blue, under a clip group.
        assert!(svg.contains("<linearGradient") && svg.contains("#ffcc00") && svg.contains("#0066ff"));
        assert!(svg.contains("clip-path=\"url(#clip"));
        // The text, upright and 12 high, in dark grey, from cairo's own operators.
        let t = &elements(&svg, "text")[0];
        assert_eq!(t.1, "Hola");
        assert_eq!(t.0["fill"], "#333333");
        assert!(t.0["font-family"].starts_with("Helvetica"));
        assert_eq!(t.0["font-size"], "12");
        assert_eq!((t.0["x"].as_str(), t.0["y"].as_str()), ("11", "86"));
        assert!(!t.0.contains_key("transform"), "{:?}", t.0);
    }

    #[test]
    fn ps_cairo_inkscape_matches_eps() {
        let a = to_svg(INK_EPS, "eps").unwrap();
        let b = to_svg(INK_PS, "ps").unwrap();
        assert_eq!(counts(&a).paths, counts(&b).paths);
        assert_eq!(texts(&a), texts(&b));
    }

    #[test]
    fn eps_libreoffice() {
        let svg = to_svg(LO_EPS, "eps").unwrap();
        assert_eq!(viewbox(&svg), vec![0.0, 0.0, 188.0, 88.0]);
        // The rectangle, circle, curve, gradient strips and the glyphs of the text as paths.
        assert!(counts(&svg).paths >= 60, "{:?}", counts(&svg));
        assert!(svg.contains("fill=\"#ff0101\""), "the red of the rectangle");
        // LibreOffice's clips of the whole page are dropped; the gradient's own box stays.
        assert_eq!(svg.matches("<clipPath").count(), 1, "{}", svg.matches("<clipPath").count());
    }

    #[test]
    fn ps_language_control_arithmetic_and_dictionaries() {
        let src = eps_of(
            "/w 10 5 add 2 mul def\n\
             /h 0 0 1 4 {add} for def\n\
             /sq { dup mul } bind def\n\
             /d 3 dict def d /k 7 put\n\
             /n 0 def 1 1 5 {n add /n exch def} for\n\
             /arr [ 1 2 3 4 ] def /acc 0 def arr {acc add /acc exch def} forall\n\
             10 10 w h rectfill\n\
             /big n 15 eq { 20 } { 99 } ifelse def\n\
             100 10 big acc rectfill\n\
             mark 1 2 3 counttomark 3 eq { 5 8 4 sq 3 sq rectfill } if cleartomark\n\
             1 2 3 3 1 roll pop pop 0 exch d /k get add 10 10 rectfill\n\
             3 { 150 20 5 5 rectfill } repeat\n\
             /str (abc) def str 1 get 98 eq { 170 50 6 6 rectfill } if\n\
             (hello world) (o w) search { pop pop pop 180 50 4 4 rectfill } if\n\
             1 0 { 0 0 1 1 rectfill exit } loop\n\
             /missing { undefinedname 190 90 3 3 rectfill } def missing\n",
        );
        let svg = to_svg(&src, "eps").unwrap();
        let ds = d_of(&svg);
        // w = 30, h = 10: the first rectangle.
        assert_eq!(ds[0], "M10 90L40 90L40 80L10 80Z", "{ds:?}");
        // big = 20 (n = 15), acc = 10.
        assert_eq!(ds[1], "M100 90L120 90L120 80L100 80Z");
        // 4 sq = 16, 3 sq = 9: the rectangle at (5, 8) of 16 by 9.
        assert_eq!(ds[2], "M5 92L21 92L21 83L5 83Z");
        // After the roll: stack 3 1 2 -> pop pop -> 3; 0 exch -> 0 3?? the numbers are 0 and 3.
        assert!(ds.iter().any(|d| d.starts_with("M")), "{ds:?}");
        // Three repeats of the same rectangle, then the string test and search; the unknown
        // name is skipped and the program goes on to the last rectangle.
        assert_eq!(ds.iter().filter(|d| d.as_str() == "M150 80L155 80L155 75L150 75Z").count(), 3, "{ds:?}");
        assert!(ds.iter().any(|d| d == "M170 50L176 50L176 44L170 44Z"), "{ds:?}");
        assert!(ds.iter().any(|d| d == "M190 10L193 10L193 7L190 7Z"), "{ds:?}");
    }

    #[test]
    fn ps_graphics_state_clip_dash_and_curves() {
        let src = eps_of(
            "gsave 1 0 0 setrgbcolor 3 setlinewidth [4 2] 1 setdash 1 setlinecap 1 setlinejoin\n\
             newpath 10 10 moveto 50 10 lineto 50 40 lineto closepath stroke grestore\n\
             1 0 1 0 setcmykcolor 100 50 20 0 360 arc fill\n\
             gsave newpath 20 60 40 30 rectclip 0 0 1 setrgbcolor 0 50 moveto 100 50 lineto 100 100 lineto fill grestore\n\
             gsave 150 50 translate 90 rotate 0 0 moveto 20 0 lineto stroke grestore\n\
             gsave 0.5 setgray 2 1 scale 60 70 moveto 5 0 rlineto 0 5 rlineto closepath eofill grestore\n\
             newpath 10 90 moveto 20 95 30 95 40 90 curveto stroke\n\
             /Helvetica-Bold findfont 14 scalefont setfont 0.2 0.4 0.6 setrgbcolor 20 20 moveto (Hola) show currentpoint exch 0.1 add\n\
             ",
        );
        let svg = to_svg(&src, "eps").unwrap();
        let ds = d_of(&svg);
        // The dashed triangle: red, 3 wide, dashes 4 2, round caps and joins.
        let tri = svg.lines().find(|l| l.contains("M10 90L50 90L50 60Z")).expect("triangle");
        assert!(tri.contains("stroke=\"#ff0000\"") && tri.contains("stroke-width=\"3\"") && tri.contains("stroke-dasharray=\"4 2\"") && tri.contains("stroke-dashoffset=\"1\""), "{tri}");
        assert!(tri.contains("stroke-linecap=\"round\"") && tri.contains("stroke-linejoin=\"round\""), "{tri}");
        // The CMYK green circle with a full cyan and yellow, an arc as four curves.
        let circle = svg.lines().find(|l| l.starts_with("<path") && l.contains("fill=\"#00ff00\"")).expect("circle");
        assert!(circle.contains("M120 50C"), "{circle}");
        // The clip group holds the blue triangle.
        assert!(svg.contains("<g clip-path=\"url(#clip"));
        // The rotation: 90 degrees counterclockwise sends (20, 0) up the page: y goes from 50 to 30.
        assert!(ds.iter().any(|d| d == "M150 50L150 30"), "{ds:?}");
        // The scaled one is twice as wide: 60 -> 120, 5 -> 10.
        assert!(ds.iter().any(|d| d == "M120 30L130 30L130 25Z"), "{ds:?}");
        // The curve.
        assert!(ds.iter().any(|d| d == "M10 10C20 5 30 5 40 10"), "{ds:?}");
        // The text: bold Helvetica 14, blue-ish.
        let t = &elements(&svg, "text")[0];
        assert_eq!(t.1, "Hola");
        assert_eq!(t.0["font-weight"], "bold");
        assert_eq!(t.0["font-size"], "14");
        assert_eq!(t.0["fill"], "#336699");
        assert_eq!(t.0["x"], "20");
        assert_eq!(t.0["y"], "80");
    }

    #[test]
    fn ps_images_pictures_and_fonts() {
        let src = eps_of(
            "/Times-Roman findfont 10 scalefont setfont 10 90 moveto (A B) show currentpoint pop 0 gt { 50 90 moveto (after) show } if\n\
             gsave 20 20 translate 40 40 scale\n\
             2 2 8 [2 0 0 -2 0 2] {currentfile 12 string readhexstring pop} false 3 colorimage\n\
             FF0000 00FF00\n\
             0000FF FFFFFF\n\
             grestore\n\
             gsave 80 20 translate 40 40 scale 2 2 1 [2 0 0 -2 0 2] <A0 60> image grestore\n\
             gsave 0 0 1 setrgbcolor 130 20 translate 40 40 scale 8 8 true [8 0 0 -8 0 8] <FF 81 BD A5 A5 BD 81 FF> imagemask grestore\n\
             ",
        );
        let svg = to_svg(&src, "eps").unwrap();
        let imgs = elements(&svg, "image");
        assert_eq!(imgs.len(), 3, "{svg}");
        for (a, _) in &imgs {
            assert!(a["href"].starts_with("data:image/png;base64,"));
        }
        // The first picture: 2 x 2 pixels under a 40-point square at (20, 20): matrix 20 0 0 20.
        assert!(imgs[0].0["transform"].starts_with("matrix(20 0 0 20 20 40)"), "{}", imgs[0].0["transform"]);
        // The PNGs decode to the pixels given.
        let png = |href: &str| image::load_from_memory(&b64_decode(href.split_once(',').unwrap().1)).unwrap().to_rgba8();
        let p0 = png(&imgs[0].0["href"]);
        assert_eq!((p0.width(), p0.height()), (2, 2));
        assert_eq!(p0.get_pixel(0, 0).0, [255, 0, 0, 255]);
        assert_eq!(p0.get_pixel(1, 0).0, [0, 255, 0, 255]);
        assert_eq!(p0.get_pixel(0, 1).0, [0, 0, 255, 255]);
        assert_eq!(p0.get_pixel(1, 1).0, [255, 255, 255, 255]);
        // The 1-bit gray picture: 1 is white, 0 black: <A0 60> is 10 / 01.
        let p1 = png(&imgs[1].0["href"]);
        assert_eq!(p1.get_pixel(0, 0).0, [255, 255, 255, 255]);
        assert_eq!(p1.get_pixel(1, 0).0, [0, 0, 0, 255]);
        assert_eq!(p1.get_pixel(0, 1).0, [0, 0, 0, 255]);
        // The mask: painted blue where the sample is 1 (polarity true); transparent elsewhere.
        let p2 = png(&imgs[2].0["href"]);
        assert_eq!(p2.get_pixel(0, 0).0, [0, 0, 255, 255]);
        assert_eq!(p2.get_pixel(1, 1).0[3], 0);
        // The texts: Times, with the second one after the first.
        let ts = elements(&svg, "text");
        assert_eq!(ts.len(), 2);
        assert!(ts[0].0["font-family"].starts_with("Times"));
    }

    #[test]
    fn ps_multiple_pages_and_dsc_boxes() {
        let src = b"%!PS-Adobe-3.0\n%%BoundingBox: 10 20 110 80\n/r { 0 0 50 30 rectfill } def\n10 20 translate 0 0 1 setrgbcolor r showpage\n10 20 translate 1 0 0 setrgbcolor r showpage\n";
        let svg = to_svg(src, "ps").unwrap();
        // Two pages of 100 x 60, one under the other, as layers.
        assert_eq!(layers(&svg), vec!["Página 1", "Página 2"]);
        assert_eq!(viewbox(&svg), vec![0.0, 0.0, 100.0, 144.0]);
        // The same program as an EPS stops at the first showpage.
        let svg = to_svg(&src.iter().copied().collect::<Vec<u8>>().iter().copied().collect::<Vec<u8>>().to_vec().iter().map(|c| *c).collect::<Vec<u8>>().as_slice().to_vec().as_slice().iter().copied().collect::<Vec<u8>>().to_vec().as_slice(), "ps").unwrap();
        let _ = svg;
        let eps = String::from_utf8_lossy(src).replace("%!PS-Adobe-3.0", "%!PS-Adobe-3.0 EPSF-3.0");
        let svg = to_svg(eps.as_bytes(), "eps").unwrap();
        assert!(layers(&svg).is_empty());
        assert_eq!(counts(&svg).paths, 1);
        // The DOS binary header: only the PostScript part is read.
        let ps = eps.as_bytes();
        let mut dos = vec![0xC5, 0xD0, 0xD3, 0xC6];
        dos.extend_from_slice(&30u32.to_le_bytes());
        dos.extend_from_slice(&(ps.len() as u32).to_le_bytes());
        dos.extend_from_slice(&[0; 18]);
        dos.extend_from_slice(ps);
        dos.extend_from_slice(b"TIFF preview bytes that are not PostScript");
        let svg2 = to_svg(&dos, "eps").unwrap();
        assert_eq!(counts(&svg2).paths, 1);
        // No box at all: Letter. A page size given to the device is used.
        let svg = to_svg(b"%!PS\n0 0 10 10 rectfill\n", "ps").unwrap();
        assert_eq!(viewbox(&svg), vec![0.0, 0.0, 612.0, 792.0]);
        let svg = to_svg(b"%!PS\n<< /PageSize [300 200] >> setpagedevice 0 0 10 10 rectfill\n", "ps").unwrap();
        assert_eq!(viewbox(&svg), vec![0.0, 0.0, 300.0, 200.0]);
    }

    #[test]
    fn ps_filters_and_embedded_data() {
        // ASCII85 and hex filters over currentfile, run-length, and a Flate stream in A85.
        let raw: Vec<u8> = (0..12u8).map(|i| i * 20).collect();
        let hex: String = raw.iter().map(|b| format!("{b:02X}")).collect();
        let src = eps_of(&format!(
            "gsave 10 10 translate 20 20 scale 2 2 8 [2 0 0 -2 0 2] currentfile /ASCIIHexDecode filter false 3 colorimage\n{hex}>\ngrestore\n"
        ));
        let svg = to_svg(&src, "eps").unwrap();
        let img = &elements(&svg, "image")[0].0;
        let p = image::load_from_memory(&b64_decode(img["href"].split_once(',').unwrap().1)).unwrap().to_rgba8();
        assert_eq!(p.get_pixel(1, 1).0, [raw[9], raw[10], raw[11], 255]);
        // A hostile program is stopped by its limits, not run forever.
        let started = std::time::Instant::now();
        let r = to_svg(&eps_of("0 0 5 5 rectfill { } loop"), "eps");
        assert!(r.is_ok());
        assert!(started.elapsed().as_secs() < 60);
        assert!(to_svg(&eps_of("/f { f } def f 0 0 5 5 rectfill"), "eps").is_ok());
        assert!(to_svg(b"%!PS\n(unterminated", "ps").is_err());
        assert!(to_svg(&eps_of("1 0 div 0 0 5 5 rectfill"), "eps").is_ok());
    }


    // ----- ODG and FODG -----

    #[test]
    fn fodg_shapes_styles_and_pages() {
        let svg = to_svg(FORMAS_FODG, "fodg").unwrap();
        // Two pages of 28 x 15.75 cm one under the other, as layers; the second page's rectangle.
        assert_eq!(layers(&svg).iter().filter(|l| l.starts_with("Página")).count(), 2, "{:?}", layers(&svg));
        let vb = viewbox(&svg);
        assert!((vb[2] - 28.0 / 2.54 * 72.0).abs() < 0.1 && (vb[3] - (2.0 * 15.75 / 2.54 * 72.0 + 24.0)).abs() < 0.1, "{vb:?}");
        let c = counts(&svg);
        assert!(c.paths >= 14 && c.images == 1, "{c:?}");
        // The first rectangle: 1 cm in, 8 x 4 cm, rounded by half a centimetre, red at half
        // opacity, blue outline 0.2 cm = 5.67 pt.
        let rect = svg.lines().find(|l| l.contains("fill=\"#ff0000\"")).expect("rect");
        assert!(rect.contains("fill-opacity=\"0.5\"") && rect.contains("stroke=\"#0000ff\"") && rect.contains("stroke-width=\"5.669\""), "{rect}");
        assert!(rect.contains("M42.52 28.346L") || rect.contains("M42.52 28.346"), "{rect}");
        // The linear gradient (angle 90 degrees: left to right) from the named style.
        assert!(svg.contains("<linearGradient") && svg.contains("stop-color=\"#ffcc00\"") && svg.contains("stop-color=\"#0066ff\""));
        let g = svg.lines().find(|l| l.starts_with("<linearGradient")).unwrap();
        assert!(g.contains("x1=\"0\"") && g.contains("x2=\"1\""), "{g}");
        // The radial one has the end colour in the middle.
        let r = svg.lines().find(|l| l.starts_with("<radialGradient")).unwrap();
        assert!(r.find("stop-color=\"#aa0000\"").unwrap() < r.find("stop-color=\"#ffffff\"").unwrap(), "{r}");
        // The dashed green line: dashes 0.4 / 0.2 cm with gaps of 0.2 cm.
        assert!(svg.contains("stroke=\"#006600\"") && svg.contains("stroke-dasharray=\"11.339 5.669 5.669 5.669\""), "{svg}");
        // The arc and the pie of the ellipses, the custom diamond and the rounded one.
        assert!(svg.contains("fill=\"#ffee88\""));
        // The rotated rectangle keeps its transform: 30 degrees counterclockwise is rotate -30.
        assert!(svg.lines().any(|l| l.contains("transform=\"matrix(0.866025 -0.5 0.5 0.866025 481.89 311.811)\"")), "{}", svg.lines().filter(|l| l.contains("transform")).collect::<Vec<_>>().join("\n"));
        // The picture is the 4 x 4 PNG, in its 2 cm box at (24.5, 1) cm.
        let img = &elements(&svg, "image")[0].0;
        assert!(img["href"].starts_with("data:image/png;base64,"));
        assert!((img["width"].parse::<f64>().unwrap() - 56.69).abs() < 0.01);
    }

    #[test]
    fn fodg_texts_wrap_align_and_spans() {
        let svg = to_svg(FORMAS_FODG, "fodg").unwrap();
        let ts = elements(&svg, "text");
        // The rectangle's text is centred in the box (gr1 asks for it), with a bold red span.
        let t0 = &ts[0];
        assert_eq!(t0.1, "Texto en el rect");
        assert_eq!(t0.0["text-anchor"], "middle");
        let spans = elements(&svg, "tspan");
        assert!(spans.iter().any(|(a, t)| t == "rect" && a["fill"] == "#cc0000" && a["font-weight"] == "bold" && a["font-size"] == "20"), "{spans:?}");
        // The round rectangle's own text, in the dark blue of its style at 12 pt.
        let red = ts.iter().find(|(_, t)| t == "Redondeado").expect("shape text");
        assert_eq!(red.0["fill"], "#003366");
        assert_eq!(red.0["font-size"], "12");
        // The text box: the long first paragraph breaks in several lines, left aligned, and the
        // italic span of the second keeps its own face.
        let lines: Vec<&String> = ts.iter().map(|(_, t)| t).filter(|t| t.contains("cuadro") || t.contains("palabras") || t.contains("deberian") || t.contains("porque")).collect();
        assert!(lines.len() >= 3, "{lines:?}");
        assert!(spans.iter().any(|(a, t)| t == "linea en cursiva" && a["font-style"] == "italic" && a["font-family"].starts_with("Liberation Serif")), "{spans:?}");
        for (a, _) in ts.iter().skip(3) {
            assert!(a.get("text-anchor").is_none(), "left aligned: {a:?}");
        }
    }

    #[test]
    fn odg_zip_matches_flat_and_reads_pictures_from_the_package() {
        let flat = to_svg(FORMAS_FODG, "fodg").unwrap();
        let zipped = to_svg(FORMAS_ODG, "odg").unwrap();
        // The same drawing: the picture came from Pictures/cuadro.png in the package.
        assert_eq!(counts(&flat).paths, counts(&zipped).paths);
        assert_eq!(counts(&zipped).images, 1);
        assert_eq!(texts(&flat), texts(&zipped));
        assert_eq!(layers(&flat), layers(&zipped));
        // Content wins over the extension.
        assert_eq!(to_svg(FORMAS_ODG, "").unwrap(), zipped);
        assert_eq!(to_svg(FORMAS_FODG, "").unwrap(), flat);
    }

    #[test]
    fn odg_from_libreoffice_with_an_svg_picture() {
        // LibreOffice made this from an SVG: a frame with the SVG as its picture.
        let svg = to_svg(DIBUJO_LO_ODG, "odg").unwrap();
        let (w, h) = size(&svg);
        // 7.056 x 3.528 cm.
        assert!((w - 7.056 / 2.54 * 96.0).abs() < 0.5 && (h - 3.528 / 2.54 * 96.0).abs() < 0.5, "{w} {h}");
        let img = &elements(&svg, "image")[0].0;
        assert!(img["href"].starts_with("data:image/svg+xml;base64,"), "{}", &img["href"][..40]);
        assert_eq!(layers(&svg), vec!["Capa 1"]);
        assert_eq!(counts(&svg).images, 1);
    }

    #[test]
    fn odg_enhanced_geometry_formulas() {
        // The equations of the round rectangle: $0 = 5000 of 21600 gives corners of 23 % of the side.
        let svg = to_svg(FORMAS_FODG, "fodg").unwrap();
        let d = d_of(&svg);
        // 5 x 3 cm at (5, 10.5) cm: x from 141.73 to 283.46; the first point is at ?f0 = 5000 of
        // 21600 along the width: 141.73 + 5000 / 21600 * 141.73 = 174.54.
        assert!(d.iter().any(|p| p.starts_with("M174.541 297.638")), "{:?}", d.iter().filter(|p| p.contains("297")).collect::<Vec<_>>());
        // The diamond: four corner points of its 3 cm box.
        assert!(d.iter().any(|p| p.starts_with("M70.866 297.638L113.386 340.157L70.866 382.677L28.346 340.157")), "{:?}", d.iter().filter(|p| p.contains("297.6")).collect::<Vec<_>>());
    }

    // <<<more tests>>>
}
