//! A self-contained PDF reader for importing PDF and Adobe Illustrator (`.ai`) artwork as
//! editable vector objects.
//!
//! [`parse`] reads the file structure (classic cross-reference tables and cross-reference
//! streams, incremental updates, object streams, and a whole-file scan when the table is broken),
//! decodes streams (Flate and LZW with predictors, ASCIIHex, ASCII85, RunLength, and DCT through
//! the `image` crate) and interprets each page's content into [`Item`]s: paths with fills,
//! strokes and gradients, images with their transparency, and text runs carrying Unicode text,
//! font, size and placement.
//!
//! Every coordinate it returns is in page space: points, origin at the top-left corner of the
//! page's crop box after `/Rotate` is applied, y pointing down.
//!
//! The reader prefers carrying on to being exact: whatever it cannot handle is skipped, never
//! failing the page. Its approximations:
//! - Clipping keeps one path per item. A clip set inside another is intersected exactly when both
//!   are axis-aligned rectangles; otherwise the most recent clip wins (unless it is a rectangle
//!   that contains the previous clip, which is then kept).
//! - Colours are converted naively to sRGB: CMYK as `(1-c)(1-k)`, ICC-based spaces by their
//!   component count, Lab through XYZ, spot colours through their tint transform (sampled,
//!   exponential, stitching and PostScript calculator functions are evaluated).
//! - Tiling patterns become a flat colour (the first one the tile paints); function-based and
//!   mesh shadings become their average colour; radial gradients under a non-uniform scale keep
//!   circular rings (radii scaled by the mean scale). Gradient `/Extend` flags are not reported.
//! - ExtGState soft masks are not applied (items say `soft_mask: true`). Transparency groups pass
//!   their opacity and blend mode down to their contents.
//! - Text runs carry no glyph outlines; vertical writing is laid out horizontally; Type 3 fonts
//!   are reported with the font name "Type3"; text clipping modes are ignored.
//! - A zero line width (the PDF hairline) is reported as 0.25 pt.
//! - CMYK JPEGs are assumed to follow Adobe's inverted-CMYK convention. JPEG 2000, CCITT fax and
//!   JBIG2 images are skipped. Annotations are not drawn.
//! - Encrypted files are refused with the error "cifrado" unless they open with an empty user
//!   password (standard security handler, RC4 or AES).
//!
//! Untrusted input: nesting depth, reference chains, stream sizes (256 MB), image sizes and the
//! number of operators and items per page are bounded, and nothing is indexed without a check.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::OnceLock;

use kurbo::{Affine, BezPath, PathEl, Point, Rect, Shape, Vec2};

// ============================================================================================
// Public API
// ============================================================================================

/// A parsed document.
#[derive(Clone, Debug, Default)]
pub struct PdfDoc {
    /// The pages, in document order.
    pub pages: Vec<PdfPage>,
}

/// One page, ready to be turned into editable objects.
#[derive(Clone, Debug, Default)]
pub struct PdfPage {
    /// Width in points: the crop box (else the media box), swapped by `/Rotate 90` and `270`.
    pub width: f64,
    /// Height in points.
    pub height: f64,
    /// Layer (optional content) names used on this page, in order of first use.
    pub layers: Vec<String>,
    /// Whether each entry of `layers` is visible when the document opens.
    pub layer_visible: Vec<bool>,
    /// Everything painted on the page, in painting order.
    pub items: Vec<Item>,
    /// True when the page hit the item or operator limit and the rest was dropped.
    pub truncated: bool,
}

/// One painted object.
#[derive(Clone, Debug)]
pub enum Item {
    Path(PathItem),
    Image(ImageItem),
    Text(TextItem),
}

/// A fill or stroke paint. Colours are sRGB with alpha, components 0..1. Gradient geometry is in
/// page coordinates; stops are `(offset 0..1, colour)`.
#[derive(Clone, Debug, PartialEq)]
pub enum Paint {
    Color([f32; 4]),
    Axial { from: Point, to: Point, stops: Vec<(f32, [f32; 4])> },
    Radial { c0: Point, r0: f64, c1: Point, r1: f64, stops: Vec<(f32, [f32; 4])> },
}

/// How a path is stroked. Lengths are in page points (already scaled by the transform).
#[derive(Clone, Debug, PartialEq)]
pub struct StrokeInfo {
    pub paint: Paint,
    pub width: f64,
    /// 0 butt, 1 round, 2 square.
    pub cap: u8,
    /// 0 miter, 1 round, 2 bevel.
    pub join: u8,
    pub miter: f64,
    /// Dash lengths; empty for a solid line.
    pub dash: Vec<f64>,
    pub dash_phase: f64,
}

/// A filled and/or stroked path.
#[derive(Clone, Debug)]
pub struct PathItem {
    /// Page coordinates: points, origin top-left, y down.
    pub path: BezPath,
    pub fill: Option<Paint>,
    pub even_odd: bool,
    pub stroke: Option<StrokeInfo>,
    /// ExtGState `/ca`, times the opacity of enclosing transparency groups.
    pub fill_alpha: f32,
    /// ExtGState `/CA`, times the opacity of enclosing transparency groups.
    pub stroke_alpha: f32,
    /// Blend mode name: "Normal", "Multiply", "Screen", ...
    pub blend: String,
    /// Index into [`PdfPage::layers`].
    pub layer: Option<usize>,
    /// The active clipping path in page coordinates (see the module notes on clipping).
    pub clip: Option<BezPath>,
    /// True when an ExtGState soft mask was active; it is not applied.
    pub soft_mask: bool,
}

/// A raster image.
#[derive(Clone, Debug)]
pub struct ImageItem {
    /// Straight (not premultiplied) RGBA, 8 bits per channel, rows top to bottom.
    pub rgba: Vec<u8>,
    pub w: u32,
    pub h: u32,
    /// Maps the unit square, (0,0) being the top-left pixel, to page coordinates.
    pub xf: Affine,
    pub alpha: f32,
    pub blend: String,
    pub layer: Option<usize>,
    pub clip: Option<BezPath>,
    pub soft_mask: bool,
}

/// A run of text on one baseline in one font, size and colour.
#[derive(Clone, Debug)]
pub struct TextItem {
    pub text: String,
    /// `/BaseFont` without the subset prefix ("ABCDEF+"), or "Type3".
    pub font: String,
    /// Effective size in points (font size times the text and graphics transforms' vertical
    /// scale).
    pub size: f64,
    /// Maps run space to page coordinates. Run space has the baseline origin at (0,0), x along
    /// the baseline and y down, and one unit is one point at `size` (glyphs drawn at `size` with
    /// this transform land where the PDF put them, including horizontal scaling and skew).
    pub xf: Affine,
    pub fill: Paint,
    pub alpha: f32,
    pub layer: Option<usize>,
    /// Width of the run along the baseline, in page points, from the font's glyph widths.
    pub advance: f64,
    /// `/BaseFont` as written, subset prefix included.
    pub font_raw: String,
    /// Family name: the descriptor's `/FontFamily`, else the base name without its style part,
    /// "MT"/"PS" suffixes dropped and spaces between words ("TimesNewRomanPS-BoldMT" gives
    /// "Times New Roman").
    pub family: String,
    pub bold: bool,
    pub italic: bool,
    pub blend: String,
    pub clip: Option<BezPath>,
    pub soft_mask: bool,
}

/// Parses a PDF (or a PDF-compatible Illustrator file) into pages of items.
///
/// Errors: "no es un PDF" when no PDF structure is found, "cifrado" for encrypted files that
/// need a password, "PDF dañado: ..." when there is no usable page tree.
pub fn parse(bytes: &[u8]) -> Result<PdfDoc, String> {
    guarded(|| parse_unguarded(bytes))
}

fn parse_unguarded(bytes: &[u8]) -> Result<PdfDoc, String> {
    let doc = Doc::open(bytes)?;
    let pages = doc.pages();
    if pages.is_empty() {
        return Err("PDF dañado: no tiene páginas".into());
    }
    let off = Rc::new(doc.off_ocgs());
    Ok(PdfDoc { pages: pages.iter().map(|p| render_page(&doc, p, &off)).collect() })
}

/// Last line of defence: a bug must not take the whole application down.
fn guarded<T>(f: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f))
        .unwrap_or_else(|_| Err("error interno al leer el PDF".into()))
}

// ============================================================================================
// Limits
// ============================================================================================

const MAX_STREAM: usize = 256 << 20;
const MAX_NEST: usize = 40;
const MAX_FORM_DEPTH: usize = 32;
const MAX_ITEMS: usize = 400_000;
const MAX_OPS: usize = 10_000_000;
const MAX_PIXELS: u64 = 64 << 20;
const MAX_PAGES: usize = 100_000;
const MAX_CACHE: usize = 512 << 20;
const HAIRLINE: f64 = 0.25;

// ============================================================================================
// Objects and the lexer
// ============================================================================================

#[derive(Clone, Debug)]
enum Obj {
    Null,
    Bool(bool),
    Int(i64),
    Real(f64),
    Str(Rc<[u8]>),
    Name(Rc<str>),
    Array(Rc<[Obj]>),
    Dict(Rc<Dict>),
    Stream(Rc<Stream>),
    Ref(u32, u16),
}

#[derive(Clone, Debug, Default)]
struct Dict(Vec<(Rc<str>, Obj)>);

#[derive(Debug)]
struct Stream {
    dict: Dict,
    raw: Vec<u8>,
    /// Object number, for caching decoded data.
    id: Option<u32>,
}

impl Dict {
    fn get(&self, key: &str) -> Option<&Obj> {
        self.0.iter().find(|(k, _)| &**k == key).map(|(_, v)| v)
    }
}

impl Obj {
    fn num(&self) -> Option<f64> {
        match *self {
            Obj::Int(i) => Some(i as f64),
            Obj::Real(r) if r.is_finite() => Some(r),
            _ => None,
        }
    }
    fn int(&self) -> Option<i64> {
        match *self {
            Obj::Int(i) => Some(i),
            Obj::Real(r) if r.is_finite() => Some(r.round() as i64),
            _ => None,
        }
    }
    fn name(&self) -> Option<&str> {
        match self {
            Obj::Name(n) => Some(n),
            _ => None,
        }
    }
    fn bytes(&self) -> Option<&[u8]> {
        match self {
            Obj::Str(s) => Some(s),
            _ => None,
        }
    }
    fn arr(&self) -> Option<&[Obj]> {
        match self {
            Obj::Array(a) => Some(a),
            _ => None,
        }
    }
    fn dict(&self) -> Option<&Dict> {
        match self {
            Obj::Dict(d) => Some(d),
            Obj::Stream(s) => Some(&s.dict),
            _ => None,
        }
    }
    fn boolean(&self) -> Option<bool> {
        match *self {
            Obj::Bool(b) => Some(b),
            _ => None,
        }
    }
}

fn is_ws(c: u8) -> bool {
    matches!(c, 0 | 9 | 10 | 12 | 13 | 32)
}

fn is_delim(c: u8) -> bool {
    matches!(c, b'(' | b')' | b'<' | b'>' | b'[' | b']' | b'{' | b'}' | b'/' | b'%')
}

fn hex_val(c: u8) -> Option<u8> {
    match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        b'A'..=b'F' => Some(c - b'A' + 10),
        _ => None,
    }
}

enum Tok<'a> {
    Int(i64),
    Real(f64),
    Name(Rc<str>),
    Str(Vec<u8>),
    ArrOpen,
    ArrClose,
    DictOpen,
    DictClose,
    BraceOpen,
    BraceClose,
    Kw(&'a [u8]),
    Eof,
}

/// Keywords that end an object; meeting one inside an array or dictionary means the file is
/// damaged, so the container ends there.
fn ends_object(k: &[u8]) -> bool {
    matches!(k, b"endobj" | b"stream" | b"endstream" | b"obj" | b"trailer" | b"xref" | b"startxref")
}

struct Lexer<'a> {
    s: &'a [u8],
    pos: usize,
}

impl<'a> Lexer<'a> {
    fn new(s: &'a [u8], pos: usize) -> Self {
        Lexer { s, pos }
    }

    fn skip_ws(&mut self) {
        while let Some(&c) = self.s.get(self.pos) {
            if is_ws(c) {
                self.pos += 1;
            } else if c == b'%' {
                while let Some(&c) = self.s.get(self.pos) {
                    if c == b'\n' || c == b'\r' {
                        break;
                    }
                    self.pos += 1;
                }
            } else {
                break;
            }
        }
    }

    fn next(&mut self) -> Tok<'a> {
        self.skip_ws();
        let s = self.s;
        let Some(&c) = s.get(self.pos) else { return Tok::Eof };
        match c {
            b'[' => {
                self.pos += 1;
                Tok::ArrOpen
            }
            b']' => {
                self.pos += 1;
                Tok::ArrClose
            }
            b'{' => {
                self.pos += 1;
                Tok::BraceOpen
            }
            b'}' => {
                self.pos += 1;
                Tok::BraceClose
            }
            b'<' if s.get(self.pos + 1) == Some(&b'<') => {
                self.pos += 2;
                Tok::DictOpen
            }
            b'<' => Tok::Str(self.hex_string()),
            b'>' if s.get(self.pos + 1) == Some(&b'>') => {
                self.pos += 2;
                Tok::DictClose
            }
            b'(' => Tok::Str(self.literal_string()),
            b'/' => Tok::Name(self.name()),
            b'0'..=b'9' | b'+' | b'-' | b'.' => self.number(),
            b'>' | b')' => {
                self.pos += 1;
                Tok::Kw(s.get(self.pos - 1..self.pos).unwrap_or(&[]))
            }
            _ => {
                let start = self.pos;
                while let Some(&c) = s.get(self.pos) {
                    if is_ws(c) || is_delim(c) {
                        break;
                    }
                    self.pos += 1;
                }
                Tok::Kw(s.get(start..self.pos).unwrap_or(&[]))
            }
        }
    }

    fn number(&mut self) -> Tok<'a> {
        let s = self.s;
        let start = self.pos;
        let mut i = self.pos;
        let mut neg = false;
        while let Some(&c) = s.get(i) {
            match c {
                b'-' => neg = true,
                b'+' => {}
                _ => break,
            }
            i += 1;
        }
        let (mut int, mut val, mut digits, mut overflow) = (0i64, 0f64, 0usize, false);
        while let Some(&c) = s.get(i) {
            if !c.is_ascii_digit() {
                break;
            }
            let d = (c - b'0') as i64;
            val = val * 10.0 + d as f64;
            match int.checked_mul(10).and_then(|v| v.checked_add(d)) {
                Some(v) => int = v,
                None => overflow = true,
            }
            digits += 1;
            i += 1;
        }
        let mut real = false;
        if s.get(i) == Some(&b'.') {
            real = true;
            i += 1;
            let mut scale = 0.1;
            while let Some(&c) = s.get(i) {
                if !c.is_ascii_digit() {
                    break;
                }
                val += (c - b'0') as f64 * scale;
                scale *= 0.1;
                digits += 1;
                i += 1;
            }
        }
        // Exponents are not PDF syntax, but some writers emit them.
        if digits > 0 && matches!(s.get(i), Some(b'e' | b'E')) {
            let mut j = i + 1;
            let mut eneg = false;
            if let Some(&c @ (b'+' | b'-')) = s.get(j) {
                eneg = c == b'-';
                j += 1;
            }
            if s.get(j).is_some_and(|c| c.is_ascii_digit()) {
                let mut e = 0i32;
                while let Some(&c) = s.get(j) {
                    if !c.is_ascii_digit() {
                        break;
                    }
                    e = (e * 10 + (c - b'0') as i32).min(400);
                    j += 1;
                }
                val *= 10f64.powi(if eneg { -e } else { e });
                real = true;
                i = j;
            }
        }
        self.pos = i.max(start + 1);
        if digits == 0 {
            return Tok::Int(0);
        }
        if real || overflow {
            let v = if neg { -val } else { val };
            Tok::Real(if v.is_finite() { v } else { 0.0 })
        } else {
            Tok::Int(if neg { -int } else { int })
        }
    }

    fn literal_string(&mut self) -> Vec<u8> {
        self.pos += 1;
        let s = self.s;
        let mut out = Vec::new();
        let mut depth = 1usize;
        while let Some(&c) = s.get(self.pos) {
            self.pos += 1;
            match c {
                b'(' => {
                    depth += 1;
                    out.push(c);
                }
                b')' => {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                    out.push(c);
                }
                b'\\' => {
                    let Some(&e) = s.get(self.pos) else { break };
                    self.pos += 1;
                    match e {
                        b'n' => out.push(b'\n'),
                        b'r' => out.push(b'\r'),
                        b't' => out.push(b'\t'),
                        b'b' => out.push(8),
                        b'f' => out.push(12),
                        b'\r' => {
                            if s.get(self.pos) == Some(&b'\n') {
                                self.pos += 1;
                            }
                        }
                        b'\n' => {}
                        b'0'..=b'7' => {
                            let mut v = (e - b'0') as u32;
                            for _ in 0..2 {
                                match s.get(self.pos) {
                                    Some(&d @ b'0'..=b'7') => {
                                        v = v * 8 + (d - b'0') as u32;
                                        self.pos += 1;
                                    }
                                    _ => break,
                                }
                            }
                            out.push(v as u8);
                        }
                        _ => out.push(e),
                    }
                }
                b'\r' => {
                    out.push(b'\n');
                    if s.get(self.pos) == Some(&b'\n') {
                        self.pos += 1;
                    }
                }
                _ => out.push(c),
            }
        }
        out
    }

    fn hex_string(&mut self) -> Vec<u8> {
        self.pos += 1;
        let mut out = Vec::new();
        let mut hi: Option<u8> = None;
        while let Some(&c) = self.s.get(self.pos) {
            self.pos += 1;
            if c == b'>' {
                break;
            }
            if let Some(v) = hex_val(c) {
                match hi.take() {
                    None => hi = Some(v),
                    Some(h) => out.push(h << 4 | v),
                }
            }
        }
        if let Some(h) = hi {
            out.push(h << 4);
        }
        out
    }

    fn name(&mut self) -> Rc<str> {
        self.pos += 1;
        let mut out = Vec::new();
        while let Some(&c) = self.s.get(self.pos) {
            if is_ws(c) || is_delim(c) {
                break;
            }
            self.pos += 1;
            if c == b'#' {
                let h = self.s.get(self.pos).copied().and_then(hex_val);
                let l = self.s.get(self.pos + 1).copied().and_then(hex_val);
                if let (Some(h), Some(l)) = (h, l) {
                    out.push(h << 4 | l);
                    self.pos += 2;
                    continue;
                }
            }
            out.push(c);
        }
        match String::from_utf8(out) {
            Ok(s) => Rc::from(s),
            Err(e) => Rc::from(e.into_bytes().iter().map(|&b| b as char).collect::<String>()),
        }
    }

    /// Parses one object; `refs` allows `n g R` references (not used in content streams).
    fn object(&mut self, refs: bool) -> Obj {
        let t = self.next();
        self.value(t, refs, 0)
    }

    fn value(&mut self, t: Tok<'a>, refs: bool, depth: usize) -> Obj {
        match t {
            Tok::Int(i) => {
                if refs && (0..=u32::MAX as i64).contains(&i) {
                    let save = self.pos;
                    if let Tok::Int(g) = self.next() {
                        if (0..=65535).contains(&g) && matches!(self.next(), Tok::Kw(b"R")) {
                            return Obj::Ref(i as u32, g as u16);
                        }
                    }
                    self.pos = save;
                }
                Obj::Int(i)
            }
            Tok::Real(r) => Obj::Real(r),
            Tok::Name(n) => Obj::Name(n),
            Tok::Str(s) => Obj::Str(s.into()),
            Tok::ArrOpen if depth < MAX_NEST => {
                let mut v = Vec::new();
                loop {
                    match self.next() {
                        Tok::ArrClose | Tok::Eof => break,
                        Tok::Kw(k) if ends_object(k) => {
                            self.pos -= k.len();
                            break;
                        }
                        t => v.push(self.value(t, refs, depth + 1)),
                    }
                }
                Obj::Array(v.into())
            }
            Tok::DictOpen if depth < MAX_NEST => {
                let mut d = Vec::new();
                loop {
                    match self.next() {
                        Tok::DictClose | Tok::Eof => break,
                        Tok::Name(k) => match self.next() {
                            Tok::DictClose => {
                                d.push((k, Obj::Null));
                                break;
                            }
                            Tok::Kw(kw) if ends_object(kw) => {
                                self.pos -= kw.len();
                                break;
                            }
                            vt => {
                                let v = self.value(vt, refs, depth + 1);
                                d.push((k, v));
                            }
                        },
                        Tok::Kw(kw) if ends_object(kw) => {
                            self.pos -= kw.len();
                            break;
                        }
                        _ => {}
                    }
                }
                Obj::Dict(Rc::new(Dict(d)))
            }
            Tok::Kw(b"true") => Obj::Bool(true),
            Tok::Kw(b"false") => Obj::Bool(false),
            _ => Obj::Null,
        }
    }
}

// ============================================================================================
// Byte search helpers
// ============================================================================================

fn find(h: &[u8], n: &[u8], from: usize) -> Option<usize> {
    let first = *n.first()?;
    let hay = h.get(from..)?;
    let mut i = 0;
    while i + n.len() <= hay.len() {
        let p = hay.get(i..)?.iter().position(|&c| c == first)?;
        i += p;
        if hay.get(i..i + n.len()) == Some(n) {
            return Some(from + i);
        }
        i += 1;
    }
    None
}

fn rfind(h: &[u8], n: &[u8]) -> Option<usize> {
    if n.is_empty() || n.len() > h.len() {
        return None;
    }
    (0..=h.len() - n.len()).rev().find(|&i| h.get(i..i + n.len()) == Some(n))
}

/// Finds every `N G obj` in the file (the last definition of a number wins).
fn scan_objects(d: &[u8]) -> HashMap<u32, usize> {
    let mut out = HashMap::new();
    let mut from = 0;
    while let Some(p) = find(d, b"obj", from) {
        from = p + 3;
        if d.get(p + 3).is_some_and(|&c| !is_ws(c) && !is_delim(c)) {
            continue;
        }
        let back = |mut j: usize, digit: bool| {
            while j > 0 && d.get(j - 1).is_some_and(|&c| if digit { c.is_ascii_digit() } else { is_ws(c) }) {
                j -= 1;
            }
            j
        };
        let gen_end = back(p, false);
        let gen_start = back(gen_end, true);
        let num_end = back(gen_start, false);
        let num_start = back(num_end, true);
        if gen_start == gen_end || num_end == gen_start || num_start == num_end {
            continue;
        }
        if num_start > 0 && d.get(num_start - 1).is_some_and(|&c| !is_ws(c) && !is_delim(c)) {
            continue;
        }
        let num = d.get(num_start..num_end).and_then(|b| std::str::from_utf8(b).ok()).and_then(|s| s.parse::<u32>().ok());
        if let Some(n) = num {
            out.insert(n, num_start);
            if out.len() > 10_000_000 {
                break;
            }
        }
    }
    out
}

// ============================================================================================
// The document: cross-reference table, object loading
// ============================================================================================

#[derive(Clone, Copy, Debug)]
enum XEntry {
    Off(usize),
    InStm(u32, u32),
    Free,
}

struct ObjStm {
    data: Vec<u8>,
    index: Vec<(u32, usize)>,
}

struct Doc<'a> {
    data: &'a [u8],
    /// Offset of `%PDF-`; offsets are retried relative to it when junk precedes the header.
    base: usize,
    xref: HashMap<u32, XEntry>,
    trailer: Rc<Dict>,
    cache: RefCell<HashMap<u32, Obj>>,
    objstms: RefCell<HashMap<u32, Option<Rc<ObjStm>>>>,
    scanned: RefCell<Option<Rc<HashMap<u32, usize>>>>,
    loading: RefCell<HashSet<u32>>,
    depth: Cell<usize>,
    decoded: RefCell<HashMap<u32, Rc<Vec<u8>>>>,
    decoded_bytes: Cell<usize>,
    crypt: Option<Crypt>,
}

struct PageInfo {
    dict: Rc<Dict>,
    res: Rc<Dict>,
    media: Rect,
    crop: Option<Rect>,
    rotate: i64,
}

#[derive(Clone, Default)]
struct Inherited {
    res: Option<Obj>,
    media: Option<Obj>,
    crop: Option<Obj>,
    rotate: Option<Obj>,
}

impl<'a> Doc<'a> {
    fn open(data: &'a [u8]) -> Result<Doc<'a>, String> {
        let header = find(data, b"%PDF-", 0);
        let mut doc = Doc {
            data,
            base: header.unwrap_or(0),
            xref: HashMap::new(),
            trailer: Rc::new(Dict::default()),
            cache: RefCell::default(),
            objstms: RefCell::default(),
            scanned: RefCell::default(),
            loading: RefCell::default(),
            depth: Cell::new(0),
            decoded: RefCell::default(),
            decoded_bytes: Cell::new(0),
            crypt: None,
        };
        let mut ok = false;
        if let Some(p) = rfind(data, b"startxref") {
            if let Tok::Int(off) = Lexer::new(data, p + 9).next() {
                if off >= 0 {
                    ok = doc.read_xref_chain(off as usize);
                }
            }
        }
        if !ok || !doc.root_ok(&doc.trailer.clone()) {
            doc.rebuild();
        }
        if !doc.root_ok(&doc.trailer.clone()) {
            return Err(if header.is_some() { "PDF dañado: no se encontró el catálogo".into() } else { "no es un PDF".into() });
        }
        if let Some(enc) = doc.trailer.get("Encrypt").cloned() {
            let enc_id = if let Obj::Ref(n, _) = enc { Some(n) } else { None };
            let enc = doc.resolve(&enc);
            let crypt = Crypt::new(&doc, &enc, enc_id).ok_or_else(|| "cifrado".to_string())?;
            doc.crypt = Some(crypt);
            doc.cache.borrow_mut().clear();
            doc.objstms.borrow_mut().clear();
            doc.decoded.borrow_mut().clear();
            doc.decoded_bytes.set(0);
        }
        Ok(doc)
    }

    fn root_ok(&self, trailer: &Dict) -> bool {
        let root = self.resolve(trailer.get("Root").unwrap_or(&Obj::Null));
        root.dict().is_some_and(|d| d.get("Pages").is_some())
    }

    fn read_xref_chain(&mut self, start: usize) -> bool {
        let mut next = Some(start);
        let mut seen = HashSet::new();
        let mut trailer: Vec<(Rc<str>, Obj)> = Vec::new();
        let mut any = false;
        while let Some(off) = next.take() {
            if seen.len() >= 1024 || !seen.insert(off) {
                break;
            }
            let section = self.read_xref_section(off).or_else(|| {
                if self.base > 0 {
                    self.read_xref_section(off.saturating_add(self.base))
                } else {
                    None
                }
            });
            let Some(t) = section else { break };
            any = true;
            for (k, v) in &t.0 {
                if !trailer.iter().any(|(k2, _)| k2 == k) {
                    trailer.push((k.clone(), v.clone()));
                }
            }
            if let Some(x) = t.get("XRefStm").and_then(Obj::int).filter(|&x| x > 0) {
                let _ = self.read_xref_section(x as usize);
            }
            next = t.get("Prev").and_then(Obj::int).filter(|&p| p >= 0).map(|p| p as usize);
        }
        self.trailer = Rc::new(Dict(trailer));
        any
    }

    fn read_xref_section(&mut self, off: usize) -> Option<Dict> {
        let mut lx = Lexer::new(self.data, off);
        match lx.next() {
            Tok::Kw(b"xref") => self.read_xref_table(&mut lx),
            Tok::Int(_) => {
                let (_, obj) = self.parse_indirect(off, None)?;
                let Obj::Stream(s) = obj else { return None };
                s.dict.get("W")?;
                self.read_xref_stream(&s);
                Some(s.dict.clone())
            }
            _ => None,
        }
    }

    fn read_xref_table(&mut self, lx: &mut Lexer) -> Option<Dict> {
        loop {
            match lx.next() {
                Tok::Int(start) => {
                    let Tok::Int(count) = lx.next() else { return None };
                    if start < 0 || !(0..=50_000_000).contains(&count) {
                        return None;
                    }
                    for i in 0..count {
                        let (a, b, c) = (lx.next(), lx.next(), lx.next());
                        let (Tok::Int(o), Tok::Int(_), Tok::Kw(k)) = (a, b, c) else { break };
                        let Some(num) = start.checked_add(i).and_then(|n| u32::try_from(n).ok()) else { break };
                        let e = if k == b"n" && o > 0 { XEntry::Off(o as usize) } else { XEntry::Free };
                        self.xref.entry(num).or_insert(e);
                    }
                }
                Tok::Kw(b"trailer") => return lx.object(true).dict().cloned(),
                _ => return None,
            }
        }
    }

    fn read_xref_stream(&mut self, s: &Stream) {
        let Some((data, _)) = decode_stream(self, s) else { return };
        let w: Vec<usize> = match s.dict.get("W").and_then(Obj::arr) {
            Some(a) => a.iter().map(|o| o.int().unwrap_or(0).clamp(0, 8) as usize).collect(),
            None => return,
        };
        let [w0, w1, w2] = match w.as_slice() {
            [a, b, c, ..] => [*a, *b, *c],
            _ => return,
        };
        let esize = w0 + w1 + w2;
        if esize == 0 {
            return;
        }
        let size = s.dict.get("Size").and_then(Obj::int).unwrap_or(0).max(0);
        let index: Vec<i64> = match s.dict.get("Index").and_then(Obj::arr) {
            Some(a) => a.iter().filter_map(Obj::int).collect(),
            None => vec![0, size],
        };
        let mut p = 0usize;
        for pair in index.chunks(2) {
            let &[start, count] = pair else { break };
            if start < 0 || count < 0 {
                break;
            }
            for i in 0..count {
                let Some(rec) = data.get(p..p + esize) else { return };
                p += esize;
                let field = |from: usize, len: usize| {
                    rec.get(from..from + len).map_or(0u64, |b| b.iter().fold(0u64, |acc, &x| acc << 8 | x as u64))
                };
                let kind = if w0 == 0 { 1 } else { field(0, w0) };
                let (a, b) = (field(w0, w1), field(w0 + w1, w2));
                let Some(num) = start.checked_add(i).and_then(|n| u32::try_from(n).ok()) else { return };
                let e = match kind {
                    0 => XEntry::Free,
                    1 => XEntry::Off(a as usize),
                    2 => XEntry::InStm(a as u32, b as u32),
                    _ => continue,
                };
                self.xref.entry(num).or_insert(e);
            }
        }
    }

    /// Rebuilds the table from a scan of the whole file, for damaged files.
    fn rebuild(&mut self) {
        let table = scan_objects(self.data);
        self.xref.clear();
        self.cache.borrow_mut().clear();
        self.objstms.borrow_mut().clear();
        for (&n, &off) in &table {
            self.xref.insert(n, XEntry::Off(off));
        }
        let mut candidates: Vec<Dict> = Vec::new();
        let mut catalogs: Vec<(usize, u32)> = Vec::new();
        let mut ids: Vec<(usize, u32)> = table.iter().map(|(&n, &off)| (off, n)).collect();
        ids.sort_unstable();
        for &(off, n) in &ids {
            let peek = self.data.get(off..off.saturating_add(2048).min(self.data.len())).unwrap_or(&[]);
            let end = find(peek, b"endobj", 0).unwrap_or(peek.len());
            let peek = peek.get(..end).unwrap_or(peek);
            if find(peek, b"/Catalog", 0).is_some() {
                catalogs.push((off, n));
            }
            if find(peek, b"/ObjStm", 0).is_none() && find(peek, b"/XRef", 0).is_none() {
                continue;
            }
            if let Obj::Stream(s) = self.get_obj(n) {
                match s.dict.get("Type").and_then(Obj::name) {
                    Some("ObjStm") => {
                        if let Some(os) = self.objstm(n) {
                            for (i, &(num, _)) in os.index.iter().enumerate() {
                                self.xref.entry(num).or_insert(XEntry::InStm(n, i as u32));
                            }
                        }
                    }
                    Some("XRef") => candidates.push(s.dict.clone()),
                    _ => {}
                }
            }
        }
        self.cache.borrow_mut().clear();
        let mut from = 0;
        let mut trailers: Vec<Dict> = Vec::new();
        while let Some(p) = find(self.data, b"trailer", from) {
            from = p + 7;
            if let Obj::Dict(d) = Lexer::new(self.data, from).object(true) {
                trailers.push((*d).clone());
            }
        }
        trailers.extend(candidates);
        let mut chosen = trailers.iter().rev().find(|t| self.root_ok(t)).cloned();
        if chosen.is_none() {
            for &(_, n) in catalogs.iter().rev() {
                let o = self.get_obj(n);
                if o.dict().is_some_and(|d| d.get("Type").and_then(Obj::name) == Some("Catalog") && d.get("Pages").is_some()) {
                    let mut t = trailers.last().cloned().unwrap_or_default();
                    t.0.retain(|(k, _)| &**k != "Root");
                    t.0.push((Rc::from("Root"), Obj::Ref(n, 0)));
                    chosen = Some(t);
                    break;
                }
            }
        }
        self.trailer = Rc::new(chosen.unwrap_or_default());
        *self.scanned.borrow_mut() = Some(Rc::new(table));
    }

    fn parse_indirect(&self, off: usize, want: Option<u32>) -> Option<(u32, Obj)> {
        let mut lx = Lexer::new(self.data, off);
        let Tok::Int(n) = lx.next() else { return None };
        let Tok::Int(g) = lx.next() else { return None };
        if !matches!(lx.next(), Tok::Kw(b"obj")) {
            return None;
        }
        let n = u32::try_from(n).ok()?;
        let g = g.clamp(0, 65535) as u16;
        if want.is_some_and(|w| w != n) {
            return None;
        }
        let t = lx.next();
        let mut obj = lx.value(t, true, 0);
        if let Obj::Dict(d) = &obj {
            let save = lx.pos;
            if matches!(lx.next(), Tok::Kw(b"stream")) {
                let mut p = lx.pos;
                let mut q = p;
                while self.data.get(q) == Some(&b' ') {
                    q += 1;
                }
                if matches!(self.data.get(q), Some(b'\r' | b'\n')) {
                    p = q;
                }
                match (self.data.get(p), self.data.get(p + 1)) {
                    (Some(b'\r'), Some(b'\n')) => p += 2,
                    (Some(b'\n' | b'\r'), _) => p += 1,
                    _ => {}
                }
                let mut raw = self.stream_bytes(d, p).to_vec();
                if let Some(c) = &self.crypt {
                    if d.get("Type").and_then(Obj::name) != Some("XRef") {
                        c.decrypt_bytes(n, g, &mut raw);
                    }
                }
                obj = Obj::Stream(Rc::new(Stream { dict: (**d).clone(), raw, id: Some(n) }));
            } else {
                lx.pos = save;
            }
        }
        if let Some(c) = &self.crypt {
            if c.encrypt_id != Some(n) {
                obj = c.decrypt_strings(n, g, obj, 0);
            }
        }
        Some((n, obj))
    }

    /// The raw bytes of a stream starting at `start`, trusting `/Length` only when `endstream`
    /// follows it.
    fn stream_bytes(&self, d: &Dict, start: usize) -> &'a [u8] {
        let data = self.data;
        let len = d.get("Length").map(|o| self.resolve(o)).and_then(|o| o.int()).filter(|&l| l >= 0).map(|l| l as usize);
        let ends_at = |end: usize| {
            let mut q = end;
            while q < end + 4 && data.get(q).is_some_and(|&c| is_ws(c)) {
                q += 1;
            }
            data.get(q..).is_some_and(|r| r.starts_with(b"endstream"))
        };
        if let Some(l) = len.filter(|&l| l <= MAX_STREAM) {
            if let Some(slice) = data.get(start..start.saturating_add(l)) {
                if ends_at(start + l) {
                    return slice;
                }
            }
        }
        let region = data.get(start..start.saturating_add(MAX_STREAM).min(data.len())).unwrap_or(&[]);
        if let Some(p) = find(region, b"endstream", 0) {
            let mut end = p;
            if end > 0 && region.get(end - 1) == Some(&b'\n') {
                end -= 1;
            }
            if end > 0 && region.get(end - 1) == Some(&b'\r') {
                end -= 1;
            }
            return region.get(..end).unwrap_or(region);
        }
        match len {
            Some(l) => region.get(..l.min(region.len())).unwrap_or(region),
            None => region,
        }
    }

    fn resolve(&self, o: &Obj) -> Obj {
        let mut cur = o.clone();
        for _ in 0..32 {
            match cur {
                Obj::Ref(n, _) => cur = self.get_obj(n),
                _ => return cur,
            }
        }
        Obj::Null
    }

    fn get_obj(&self, num: u32) -> Obj {
        if let Some(o) = self.cache.borrow().get(&num) {
            return o.clone();
        }
        if self.depth.get() > 48 || !self.loading.borrow_mut().insert(num) {
            return Obj::Null;
        }
        self.depth.set(self.depth.get() + 1);
        let o = self.load(num).unwrap_or(Obj::Null);
        self.depth.set(self.depth.get() - 1);
        self.loading.borrow_mut().remove(&num);
        self.cache.borrow_mut().insert(num, o.clone());
        o
    }

    fn load(&self, num: u32) -> Option<Obj> {
        match self.xref.get(&num).copied() {
            Some(XEntry::Off(off)) => self
                .parse_indirect(off, Some(num))
                .or_else(|| if self.base > 0 { self.parse_indirect(off.saturating_add(self.base), Some(num)) } else { None })
                .map(|(_, o)| o)
                .or_else(|| self.load_scanned(num)),
            Some(XEntry::InStm(stm, idx)) => self.load_from_stm(stm, idx, num).or_else(|| self.load_scanned(num)),
            Some(XEntry::Free) => None,
            None => self.load_scanned(num),
        }
    }

    fn load_scanned(&self, num: u32) -> Option<Obj> {
        let cached = self.scanned.borrow().clone();
        let table = match cached {
            Some(t) => t,
            None => {
                let t = Rc::new(scan_objects(self.data));
                *self.scanned.borrow_mut() = Some(t.clone());
                t
            }
        };
        let off = *table.get(&num)?;
        self.parse_indirect(off, Some(num)).map(|(_, o)| o)
    }

    fn load_from_stm(&self, stm: u32, idx: u32, num: u32) -> Option<Obj> {
        let os = self.objstm(stm)?;
        let off = os.index.get(idx as usize).filter(|e| e.0 == num).or_else(|| os.index.iter().find(|e| e.0 == num))?.1;
        Some(Lexer::new(&os.data, off).object(true))
    }

    fn objstm(&self, stm: u32) -> Option<Rc<ObjStm>> {
        if let Some(e) = self.objstms.borrow().get(&stm) {
            return e.clone();
        }
        let built = self.build_objstm(stm);
        self.objstms.borrow_mut().insert(stm, built.clone());
        built
    }

    fn build_objstm(&self, stm: u32) -> Option<Rc<ObjStm>> {
        let Obj::Stream(s) = self.get_obj(stm) else { return None };
        let n = s.dict.get("N").and_then(Obj::int)?.clamp(0, 1_000_000) as usize;
        let first = s.dict.get("First").and_then(Obj::int)?.max(0) as usize;
        let (data, _) = decode_stream(self, &s)?;
        let mut index = Vec::with_capacity(n.min(65536));
        {
            let mut lx = Lexer::new(&data, 0);
            for _ in 0..n {
                let (Tok::Int(a), Tok::Int(b)) = (lx.next(), lx.next()) else { break };
                let (Ok(a), true) = (u32::try_from(a), b >= 0) else { break };
                index.push((a, first.saturating_add(b as usize)));
            }
        }
        Some(Rc::new(ObjStm { data, index }))
    }

    /// Decoded stream data, cached by object number (not for image codecs).
    fn decoded(&self, s: &Stream) -> Option<Rc<Vec<u8>>> {
        if let Some(id) = s.id {
            if let Some(d) = self.decoded.borrow().get(&id) {
                return Some(d.clone());
            }
        }
        let (data, codec) = decode_stream(self, s)?;
        if codec.is_some() {
            return None;
        }
        let rc = Rc::new(data);
        if let Some(id) = s.id {
            let total = self.decoded_bytes.get() + rc.len();
            if total < MAX_CACHE {
                self.decoded_bytes.set(total);
                self.decoded.borrow_mut().insert(id, rc.clone());
            }
        }
        Some(rc)
    }

    fn pages(&self) -> Vec<PageInfo> {
        let mut out = Vec::new();
        let root = self.resolve(self.trailer.get("Root").unwrap_or(&Obj::Null));
        if let Some(pages) = root.dict().and_then(|d| d.get("Pages")) {
            let mut seen = HashSet::new();
            self.walk_pages(pages, Inherited::default(), &mut seen, &mut out, 0);
        }
        out
    }

    fn walk_pages(&self, node: &Obj, mut inh: Inherited, seen: &mut HashSet<u32>, out: &mut Vec<PageInfo>, depth: usize) {
        if depth > 64 || out.len() >= MAX_PAGES {
            return;
        }
        if let Obj::Ref(n, _) = node {
            if !seen.insert(*n) {
                return;
            }
        }
        let Obj::Dict(d) = self.resolve(node) else { return };
        for (key, slot) in [("Resources", &mut inh.res), ("MediaBox", &mut inh.media), ("CropBox", &mut inh.crop), ("Rotate", &mut inh.rotate)] {
            if let Some(v) = d.get(key) {
                *slot = Some(v.clone());
            }
        }
        let kids = d.get("Kids").map(|k| self.resolve(k));
        let ty = d.get("Type").and_then(Obj::name);
        match kids.as_ref().and_then(Obj::arr) {
            Some(arr) if ty != Some("Page") => {
                for k in arr.iter() {
                    self.walk_pages(k, inh.clone(), seen, out, depth + 1);
                }
            }
            _ => {
                let res = match inh.res.as_ref().map(|r| self.resolve(r)) {
                    Some(Obj::Dict(r)) => r,
                    _ => Rc::new(Dict::default()),
                };
                let media = inh.media.as_ref().and_then(|m| rect_of(self, m)).unwrap_or(Rect::new(0.0, 0.0, 612.0, 792.0));
                let crop = inh.crop.as_ref().and_then(|c| rect_of(self, c));
                let rotate = inh.rotate.as_ref().map(|r| self.resolve(r)).and_then(|r| r.int()).unwrap_or(0);
                out.push(PageInfo { dict: d, res, media, crop, rotate });
            }
        }
    }

    fn page_content(&self, page: &Dict) -> Vec<u8> {
        let mut out = Vec::new();
        let parts: Vec<Obj> = match page.get("Contents").map(|o| self.resolve(o)).unwrap_or(Obj::Null) {
            Obj::Array(a) => a.iter().take(10_000).map(|o| self.resolve(o)).collect(),
            o => vec![o],
        };
        for p in parts {
            if let Obj::Stream(s) = p {
                if let Some(d) = self.decoded(&s) {
                    out.extend_from_slice(&d);
                    out.push(b'\n');
                }
            }
            if out.len() > MAX_STREAM {
                break;
            }
        }
        out
    }

    /// Optional-content groups that are off when the document opens.
    fn off_ocgs(&self) -> HashSet<u32> {
        let root = self.resolve(self.trailer.get("Root").unwrap_or(&Obj::Null));
        let get = |o: Option<&Obj>, k: &str| o.map(|o| self.resolve(o)).and_then(|o| o.dict().and_then(|d| d.get(k).cloned()));
        let ocp = get(Some(&root), "OCProperties");
        let d = get(ocp.as_ref(), "D");
        let off = get(d.as_ref(), "OFF").map(|o| self.resolve(&o));
        off.as_ref()
            .and_then(Obj::arr)
            .map(|a| a.iter().filter_map(|o| if let Obj::Ref(n, _) = o { Some(*n) } else { None }).collect())
            .unwrap_or_default()
    }
}

fn floats(doc: &Doc, o: Option<&Obj>) -> Vec<f64> {
    match o.map(|o| doc.resolve(o)) {
        Some(Obj::Array(a)) => a.iter().filter_map(|x| doc.resolve(x).num()).collect(),
        Some(x) => x.num().into_iter().collect(),
        None => Vec::new(),
    }
}

fn rect_of(doc: &Doc, o: &Obj) -> Option<Rect> {
    let v = floats(doc, Some(o));
    let &[a, b, c, d] = v.get(..4)? else { return None };
    let r = Rect::new(a.min(c), b.min(d), a.max(c), b.max(d));
    (r.is_finite() && r.width() > 0.0 && r.height() > 0.0).then_some(r)
}

fn matrix_of(doc: &Doc, o: Option<&Obj>) -> Option<Affine> {
    let v = floats(doc, o);
    let m = Affine::new(v.get(..6)?.try_into().ok()?);
    m.is_finite().then_some(m)
}

// ============================================================================================
// Encryption (standard security handler, empty user password)
// ============================================================================================

#[derive(Clone, Copy, PartialEq, Debug)]
enum CryptMethod {
    Rc4,
    Aes,
    Identity,
}

struct Crypt {
    key: Vec<u8>,
    strings: CryptMethod,
    streams: CryptMethod,
    /// AES-256 (revisions 5 and 6) uses the file key directly, without per-object keys.
    aes256: bool,
    /// The encryption dictionary's own object, whose strings are not encrypted.
    encrypt_id: Option<u32>,
}

impl Crypt {
    /// Sets up decryption when the file opens with an empty user password.
    fn new(doc: &Doc, enc: &Obj, encrypt_id: Option<u32>) -> Option<Crypt> {
        let d = enc.dict()?;
        if d.get("Filter").and_then(Obj::name) != Some("Standard") {
            return None;
        }
        let v = d.get("V").and_then(Obj::int).unwrap_or(0);
        let r = d.get("R").and_then(Obj::int).unwrap_or(0);
        let o = d.get("O").and_then(Obj::bytes)?.to_vec();
        let u = d.get("U").and_then(Obj::bytes)?.to_vec();
        let p = d.get("P").and_then(Obj::int).unwrap_or(0) as i32;
        let method_of = |name: Option<&str>| -> CryptMethod {
            let Some(name) = name else { return CryptMethod::Identity };
            if name == "Identity" {
                return CryptMethod::Identity;
            }
            let cf = d.get("CF").map(|o| doc.resolve(o));
            let filter = cf.as_ref().and_then(Obj::dict).and_then(|c| c.get(name)).map(|o| doc.resolve(o));
            match filter.as_ref().and_then(Obj::dict).and_then(|c| c.get("CFM")).and_then(Obj::name) {
                Some("AESV2") | Some("AESV3") => CryptMethod::Aes,
                Some("None") => CryptMethod::Identity,
                _ => CryptMethod::Rc4,
            }
        };
        let (strings, streams) = if v >= 4 {
            (method_of(d.get("StrF").and_then(Obj::name)), method_of(d.get("StmF").and_then(Obj::name)))
        } else {
            (CryptMethod::Rc4, CryptMethod::Rc4)
        };
        if r >= 5 {
            // AES-256: the file key is unwrapped from /UE with a hash of the (empty) password.
            let ue = d.get("UE").and_then(Obj::bytes)?;
            let (hash, val_salt, key_salt) = (u.get(..32)?, u.get(32..40)?, u.get(40..48)?);
            if hash2b(b"", val_salt, r) != hash {
                return None;
            }
            let key = aes_cbc_decrypt(&hash2b(b"", key_salt, r), &[0u8; 16], ue.get(..32)?);
            return (key.len() == 32).then_some(Crypt { key, strings, streams, aes256: true, encrypt_id });
        }
        let len = match v {
            4 | 5 => 16,
            2 | 3 => (d.get("Length").and_then(Obj::int).unwrap_or(40) / 8).clamp(5, 16) as usize,
            _ => 5,
        };
        let id = doc.trailer.get("ID").map(|o| doc.resolve(o));
        let id0 = id.as_ref().and_then(Obj::arr).and_then(|a| a.first()).map(|o| doc.resolve(o));
        let id0 = id0.as_ref().and_then(Obj::bytes).unwrap_or(&[]).to_vec();
        let mut m = Md5::new();
        m.update(&PAD);
        m.update(o.get(..32)?);
        m.update(&p.to_le_bytes());
        m.update(&id0);
        if r >= 4 && d.get("EncryptMetadata").and_then(Obj::boolean) == Some(false) {
            m.update(&[0xff; 4]);
        }
        let mut h = m.finish();
        if r >= 3 {
            for _ in 0..50 {
                h = md5(h.get(..len)?);
            }
        }
        let key = h.get(..len)?.to_vec();
        let ok = if r == 2 {
            rc4(&key, &PAD).get(..32) == u.get(..32)
        } else {
            let mut m = Md5::new();
            m.update(&PAD);
            m.update(&id0);
            let mut x = rc4(&key, &m.finish());
            for i in 1..=19u8 {
                let k: Vec<u8> = key.iter().map(|b| b ^ i).collect();
                x = rc4(&k, &x);
            }
            x.get(..16) == u.get(..16)
        };
        ok.then_some(Crypt { key, strings, streams, aes256: false, encrypt_id })
    }

    fn object_key(&self, num: u32, gen: u16, aes: bool) -> Vec<u8> {
        if self.aes256 {
            return self.key.clone();
        }
        let mut m = Md5::new();
        m.update(&self.key);
        m.update(&num.to_le_bytes()[..3]);
        m.update(&gen.to_le_bytes());
        if aes {
            m.update(b"sAlT");
        }
        let mut h = m.finish();
        h.truncate((self.key.len() + 5).min(16));
        h
    }

    fn apply(&self, method: CryptMethod, num: u32, gen: u16, data: &[u8]) -> Option<Vec<u8>> {
        match method {
            CryptMethod::Identity => None,
            CryptMethod::Rc4 => Some(rc4(&self.object_key(num, gen, false), data)),
            CryptMethod::Aes => {
                let (iv, body) = (data.get(..16)?, data.get(16..)?);
                let mut out = aes_cbc_decrypt(&self.object_key(num, gen, true), iv, body);
                let pad = *out.last()? as usize;
                if (1..=16).contains(&pad) && pad <= out.len() {
                    out.truncate(out.len() - pad);
                }
                Some(out)
            }
        }
    }

    fn decrypt_bytes(&self, num: u32, gen: u16, data: &mut Vec<u8>) {
        if let Some(out) = self.apply(self.streams, num, gen, data) {
            *data = out;
        }
    }

    fn decrypt_strings(&self, num: u32, gen: u16, o: Obj, depth: usize) -> Obj {
        if depth > MAX_NEST {
            return o;
        }
        let dict = |d: &Dict| Dict(d.0.iter().map(|(k, v)| (k.clone(), self.decrypt_strings(num, gen, v.clone(), depth + 1))).collect());
        match o {
            Obj::Str(s) => match self.apply(self.strings, num, gen, &s) {
                Some(out) => Obj::Str(out.into()),
                None => Obj::Str(s),
            },
            Obj::Array(a) => Obj::Array(a.iter().map(|x| self.decrypt_strings(num, gen, x.clone(), depth + 1)).collect::<Vec<_>>().into()),
            Obj::Dict(d) => Obj::Dict(Rc::new(dict(&d))),
            Obj::Stream(s) => Obj::Stream(Rc::new(Stream { dict: dict(&s.dict), raw: s.raw.clone(), id: s.id })),
            other => other,
        }
    }
}

const PAD: [u8; 32] = [
    0x28, 0xBF, 0x4E, 0x5E, 0x4E, 0x75, 0x8A, 0x41, 0x64, 0x00, 0x4E, 0x56, 0xFF, 0xFA, 0x01, 0x08, 0x2E, 0x2E, 0x00, 0xB6, 0xD0, 0x68, 0x3E, 0x80,
    0x2F, 0x0C, 0xA9, 0xFE, 0x64, 0x53, 0x69, 0x7A,
];

fn rc4(key: &[u8], data: &[u8]) -> Vec<u8> {
    if key.is_empty() {
        return data.to_vec();
    }
    let mut s: Vec<u8> = (0..=255).collect();
    let mut j = 0u8;
    for i in 0..256 {
        j = j.wrapping_add(s[i]).wrapping_add(key[i % key.len()]);
        s.swap(i, j as usize);
    }
    let (mut i, mut j) = (0u8, 0u8);
    data.iter()
        .map(|&b| {
            i = i.wrapping_add(1);
            j = j.wrapping_add(s[i as usize]);
            s.swap(i as usize, j as usize);
            b ^ s[s[i as usize].wrapping_add(s[j as usize]) as usize]
        })
        .collect()
}

/// MD5 (RFC 1321), for the RC4 and AES-128 key derivation.
struct Md5 {
    state: [u32; 4],
    buf: Vec<u8>,
    len: u64,
}

impl Md5 {
    fn new() -> Self {
        Md5 { state: [0x67452301, 0xefcdab89, 0x98badcfe, 0x10325476], buf: Vec::new(), len: 0 }
    }

    fn update(&mut self, data: &[u8]) {
        self.len = self.len.wrapping_add(data.len() as u64);
        self.buf.extend_from_slice(data);
        let full = self.buf.len() / 64 * 64;
        let blocks: Vec<u8> = self.buf.drain(..full).collect();
        for b in blocks.chunks_exact(64) {
            self.block(b);
        }
    }

    fn block(&mut self, b: &[u8]) {
        const S: [u32; 16] = [7, 12, 17, 22, 5, 9, 14, 20, 4, 11, 16, 23, 6, 10, 15, 21];
        let m: Vec<u32> = b.chunks_exact(4).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
        let [mut a, mut bb, mut c, mut d] = self.state;
        for i in 0..64 {
            let (f, g) = match i / 16 {
                0 => ((bb & c) | (!bb & d), i),
                1 => ((d & bb) | (!d & c), (5 * i + 1) % 16),
                2 => (bb ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (bb | !d), (7 * i) % 16),
            };
            let k = ((i as f64 + 1.0).sin().abs() * 4294967296.0) as u32;
            let sum = a.wrapping_add(f).wrapping_add(k).wrapping_add(m[g]);
            a = d;
            d = c;
            c = bb;
            bb = bb.wrapping_add(sum.rotate_left(S[(i / 16) * 4 + i % 4]));
        }
        for (s, v) in self.state.iter_mut().zip([a, bb, c, d]) {
            *s = s.wrapping_add(v);
        }
    }

    fn finish(mut self) -> Vec<u8> {
        let bits = self.len.wrapping_mul(8);
        let mut pad = vec![0x80u8];
        while (self.buf.len() + pad.len()) % 64 != 56 {
            pad.push(0);
        }
        pad.extend_from_slice(&bits.to_le_bytes());
        self.update(&pad);
        self.state.iter().flat_map(|s| s.to_le_bytes()).collect()
    }
}

fn md5(data: &[u8]) -> Vec<u8> {
    let mut m = Md5::new();
    m.update(data);
    m.finish()
}

const SHA256_K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3,
    0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13,
    0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3, 0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208,
    0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

const SHA512_K: [u64; 80] = [
    0x428a2f98d728ae22, 0x7137449123ef65cd, 0xb5c0fbcfec4d3b2f, 0xe9b5dba58189dbbc, 0x3956c25bf348b538, 0x59f111f1b605d019, 0x923f82a4af194f9b,
    0xab1c5ed5da6d8118, 0xd807aa98a3030242, 0x12835b0145706fbe, 0x243185be4ee4b28c, 0x550c7dc3d5ffb4e2, 0x72be5d74f27b896f, 0x80deb1fe3b1696b1,
    0x9bdc06a725c71235, 0xc19bf174cf692694, 0xe49b69c19ef14ad2, 0xefbe4786384f25e3, 0x0fc19dc68b8cd5b5, 0x240ca1cc77ac9c65, 0x2de92c6f592b0275,
    0x4a7484aa6ea6e483, 0x5cb0a9dcbd41fbd4, 0x76f988da831153b5, 0x983e5152ee66dfab, 0xa831c66d2db43210, 0xb00327c898fb213f, 0xbf597fc7beef0ee4,
    0xc6e00bf33da88fc2, 0xd5a79147930aa725, 0x06ca6351e003826f, 0x142929670a0e6e70, 0x27b70a8546d22ffc, 0x2e1b21385c26c926, 0x4d2c6dfc5ac42aed,
    0x53380d139d95b3df, 0x650a73548baf63de, 0x766a0abb3c77b2a8, 0x81c2c92e47edaee6, 0x92722c851482353b, 0xa2bfe8a14cf10364, 0xa81a664bbc423001,
    0xc24b8b70d0f89791, 0xc76c51a30654be30, 0xd192e819d6ef5218, 0xd69906245565a910, 0xf40e35855771202a, 0x106aa07032bbd1b8, 0x19a4c116b8d2d0c8,
    0x1e376c085141ab53, 0x2748774cdf8eeb99, 0x34b0bcb5e19b48a8, 0x391c0cb3c5c95a63, 0x4ed8aa4ae3418acb, 0x5b9cca4f7763e373, 0x682e6ff3d6b2b8a3,
    0x748f82ee5defb2fc, 0x78a5636f43172f60, 0x84c87814a1f0ab72, 0x8cc702081a6439ec, 0x90befffa23631e28, 0xa4506cebde82bde9, 0xbef9a3f7b2c67915,
    0xc67178f2e372532b, 0xca273eceea26619c, 0xd186b8c721c0c207, 0xeada7dd6cde0eb1e, 0xf57d4f7fee6ed178, 0x06f067aa72176fba, 0x0a637dc5a2c898a6,
    0x113f9804bef90dae, 0x1b710b35131c471b, 0x28db77f523047d84, 0x32caab7b40c72493, 0x3c9ebe0a15c9bebc, 0x431d67c49c100d4c, 0x4cc5d4becb3e42b6,
    0x597f299cfc657e2a, 0x5fcb6fab3ad6faec, 0x6c44198c4a475817,
];

/// SHA-256, SHA-384 or SHA-512 (`bits`), for the AES-256 password check.
fn sha2(data: &[u8], bits: u32) -> Vec<u8> {
    if bits == 256 {
        let mut h: [u32; 8] = [0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19];
        let mut msg = data.to_vec();
        msg.push(0x80);
        while msg.len() % 64 != 56 {
            msg.push(0);
        }
        msg.extend_from_slice(&(data.len() as u64).wrapping_mul(8).to_be_bytes());
        for chunk in msg.chunks_exact(64) {
            let mut w = [0u32; 64];
            for (i, c) in chunk.chunks_exact(4).enumerate() {
                w[i] = u32::from_be_bytes([c[0], c[1], c[2], c[3]]);
            }
            for i in 16..64 {
                let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
                let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
                w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
            }
            let mut v = h;
            for i in 0..64 {
                let s1 = v[4].rotate_right(6) ^ v[4].rotate_right(11) ^ v[4].rotate_right(25);
                let ch = (v[4] & v[5]) ^ (!v[4] & v[6]);
                let t1 = v[7].wrapping_add(s1).wrapping_add(ch).wrapping_add(SHA256_K[i]).wrapping_add(w[i]);
                let s0 = v[0].rotate_right(2) ^ v[0].rotate_right(13) ^ v[0].rotate_right(22);
                let maj = (v[0] & v[1]) ^ (v[0] & v[2]) ^ (v[1] & v[2]);
                v = [t1.wrapping_add(s0.wrapping_add(maj)), v[0], v[1], v[2], v[3].wrapping_add(t1), v[4], v[5], v[6]];
            }
            for (a, b) in h.iter_mut().zip(v) {
                *a = a.wrapping_add(b);
            }
        }
        return h.iter().flat_map(|x| x.to_be_bytes()).collect();
    }
    let mut h: [u64; 8] = if bits == 384 {
        [
            0xcbbb9d5dc1059ed8, 0x629a292a367cd507, 0x9159015a3070dd17, 0x152fecd8f70e5939, 0x67332667ffc00b31, 0x8eb44a8768581511,
            0xdb0c2e0d64f98fa7, 0x47b5481dbefa4fa4,
        ]
    } else {
        [
            0x6a09e667f3bcc908, 0xbb67ae8584caa73b, 0x3c6ef372fe94f82b, 0xa54ff53a5f1d36f1, 0x510e527fade682d1, 0x9b05688c2b3e6c1f,
            0x1f83d9abfb41bd6b, 0x5be0cd19137e2179,
        ]
    };
    let mut msg = data.to_vec();
    msg.push(0x80);
    while msg.len() % 128 != 112 {
        msg.push(0);
    }
    msg.extend_from_slice(&(data.len() as u128).wrapping_mul(8).to_be_bytes());
    for chunk in msg.chunks_exact(128) {
        let mut w = [0u64; 80];
        for (i, c) in chunk.chunks_exact(8).enumerate() {
            w[i] = u64::from_be_bytes([c[0], c[1], c[2], c[3], c[4], c[5], c[6], c[7]]);
        }
        for i in 16..80 {
            let s0 = w[i - 15].rotate_right(1) ^ w[i - 15].rotate_right(8) ^ (w[i - 15] >> 7);
            let s1 = w[i - 2].rotate_right(19) ^ w[i - 2].rotate_right(61) ^ (w[i - 2] >> 6);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let mut v = h;
        for i in 0..80 {
            let s1 = v[4].rotate_right(14) ^ v[4].rotate_right(18) ^ v[4].rotate_right(41);
            let ch = (v[4] & v[5]) ^ (!v[4] & v[6]);
            let t1 = v[7].wrapping_add(s1).wrapping_add(ch).wrapping_add(SHA512_K[i]).wrapping_add(w[i]);
            let s0 = v[0].rotate_right(28) ^ v[0].rotate_right(34) ^ v[0].rotate_right(39);
            let maj = (v[0] & v[1]) ^ (v[0] & v[2]) ^ (v[1] & v[2]);
            v = [t1.wrapping_add(s0.wrapping_add(maj)), v[0], v[1], v[2], v[3].wrapping_add(t1), v[4], v[5], v[6]];
        }
        for (a, b) in h.iter_mut().zip(v) {
            *a = a.wrapping_add(b);
        }
    }
    let mut out: Vec<u8> = h.iter().flat_map(|x| x.to_be_bytes()).collect();
    out.truncate(if bits == 384 { 48 } else { 64 });
    out
}

/// Password hash of revision 5 (plain SHA-256) and revision 6 (ISO 32000-2 algorithm 2.B), for
/// the user password with no extra key data.
fn hash2b(password: &[u8], salt: &[u8], r: i64) -> Vec<u8> {
    let mut k = sha2(&[password, salt].concat(), 256);
    if r < 6 {
        return k;
    }
    let mut round = 0usize;
    loop {
        let unit = [password, &k].concat();
        let k1: Vec<u8> = unit.iter().copied().cycle().take(unit.len() * 64).collect();
        let (Some(key), Some(iv)) = (k.get(..16), k.get(16..32)) else { break };
        let e = aes128_cbc_encrypt(key, iv, &k1);
        let sum: u32 = e.iter().take(16).map(|&b| b as u32).sum();
        k = sha2(&e, [256, 384, 512][(sum % 3) as usize]);
        round += 1;
        if (round >= 64 && e.last().is_some_and(|&l| l as usize <= round - 32)) || round > 2000 {
            break;
        }
    }
    k.truncate(32);
    k
}

struct AesTables {
    sbox: [u8; 256],
    inv: [u8; 256],
    /// Products by 2, 3, 9, 11, 13 and 14 in GF(2^8).
    mul: [[u8; 256]; 6],
}

fn aes_tables() -> &'static AesTables {
    static T: OnceLock<AesTables> = OnceLock::new();
    T.get_or_init(|| {
        let gmul = |mut a: u8, mut b: u8| {
            let mut p = 0u8;
            for _ in 0..8 {
                if b & 1 != 0 {
                    p ^= a;
                }
                let hi = a & 0x80;
                a <<= 1;
                if hi != 0 {
                    a ^= 0x1b;
                }
                b >>= 1;
            }
            p
        };
        let mut t = AesTables { sbox: [0; 256], inv: [0; 256], mul: [[0; 256]; 6] };
        for i in 0..256usize {
            let x = (1..=255u8).find(|&y| gmul(i as u8, y) == 1).unwrap_or(0);
            let s = x ^ x.rotate_left(1) ^ x.rotate_left(2) ^ x.rotate_left(3) ^ x.rotate_left(4) ^ 0x63;
            t.sbox[i] = s;
            t.inv[s as usize] = i as u8;
            for (j, f) in [2u8, 3, 9, 11, 13, 14].into_iter().enumerate() {
                t.mul[j][i] = gmul(i as u8, f);
            }
        }
        t
    })
}

fn aes_expand(key: &[u8]) -> Vec<[u8; 16]> {
    let t = aes_tables();
    let nk = key.len() / 4;
    let rounds = nk + 6;
    let mut w: Vec<[u8; 4]> = key.chunks_exact(4).map(|c| [c[0], c[1], c[2], c[3]]).collect();
    let mut rcon = 1u8;
    for i in nk..4 * (rounds + 1) {
        let mut x = w[i - 1];
        if i % nk == 0 {
            x = [t.sbox[x[1] as usize] ^ rcon, t.sbox[x[2] as usize], t.sbox[x[3] as usize], t.sbox[x[0] as usize]];
            rcon = t.mul[0][rcon as usize];
        } else if nk > 6 && i % nk == 4 {
            x = x.map(|b| t.sbox[b as usize]);
        }
        let p = w[i - nk];
        w.push([p[0] ^ x[0], p[1] ^ x[1], p[2] ^ x[2], p[3] ^ x[3]]);
    }
    w.chunks_exact(4).map(|c| [c[0], c[1], c[2], c[3]].concat().try_into().unwrap_or([0; 16])).collect()
}

fn aes_encrypt_block(rk: &[[u8; 16]], b: &mut [u8; 16]) {
    let t = aes_tables();
    let n = rk.len() - 1;
    for (x, k) in b.iter_mut().zip(&rk[0]) {
        *x ^= k;
    }
    for r in 1..=n {
        let s = *b;
        for c in 0..4 {
            for row in 0..4 {
                b[4 * c + row] = t.sbox[s[4 * ((c + row) % 4) + row] as usize];
            }
        }
        if r != n {
            for c in 0..4 {
                let a = [b[4 * c] as usize, b[4 * c + 1] as usize, b[4 * c + 2] as usize, b[4 * c + 3] as usize];
                let (m2, m3) = (&t.mul[0], &t.mul[1]);
                b[4 * c] = m2[a[0]] ^ m3[a[1]] ^ a[2] as u8 ^ a[3] as u8;
                b[4 * c + 1] = a[0] as u8 ^ m2[a[1]] ^ m3[a[2]] ^ a[3] as u8;
                b[4 * c + 2] = a[0] as u8 ^ a[1] as u8 ^ m2[a[2]] ^ m3[a[3]];
                b[4 * c + 3] = m3[a[0]] ^ a[1] as u8 ^ a[2] as u8 ^ m2[a[3]];
            }
        }
        for (x, k) in b.iter_mut().zip(&rk[r]) {
            *x ^= k;
        }
    }
}

fn aes_decrypt_block(rk: &[[u8; 16]], b: &mut [u8; 16]) {
    let t = aes_tables();
    let n = rk.len() - 1;
    for (x, k) in b.iter_mut().zip(&rk[n]) {
        *x ^= k;
    }
    for r in (0..n).rev() {
        let s = *b;
        for c in 0..4 {
            for row in 0..4 {
                b[4 * ((c + row) % 4) + row] = t.inv[s[4 * c + row] as usize];
            }
        }
        for (x, k) in b.iter_mut().zip(&rk[r]) {
            *x ^= k;
        }
        if r != 0 {
            let [_, _, m9, m11, m13, m14] = &t.mul;
            for c in 0..4 {
                let a = [b[4 * c] as usize, b[4 * c + 1] as usize, b[4 * c + 2] as usize, b[4 * c + 3] as usize];
                b[4 * c] = m14[a[0]] ^ m11[a[1]] ^ m13[a[2]] ^ m9[a[3]];
                b[4 * c + 1] = m9[a[0]] ^ m14[a[1]] ^ m11[a[2]] ^ m13[a[3]];
                b[4 * c + 2] = m13[a[0]] ^ m9[a[1]] ^ m14[a[2]] ^ m11[a[3]];
                b[4 * c + 3] = m11[a[0]] ^ m13[a[1]] ^ m9[a[2]] ^ m14[a[3]];
            }
        }
    }
}

/// AES-128/256 CBC decryption without removing padding (whole blocks only).
fn aes_cbc_decrypt(key: &[u8], iv: &[u8], data: &[u8]) -> Vec<u8> {
    let (true, Ok(mut prev)) = (matches!(key.len(), 16 | 32), <[u8; 16]>::try_from(iv)) else { return Vec::new() };
    let rk = aes_expand(key);
    let mut out = Vec::with_capacity(data.len());
    for c in data.chunks_exact(16) {
        let cipher: [u8; 16] = c.try_into().unwrap_or([0; 16]);
        let mut b = cipher;
        aes_decrypt_block(&rk, &mut b);
        for (x, p) in b.iter_mut().zip(prev) {
            *x ^= p;
        }
        out.extend_from_slice(&b);
        prev = cipher;
    }
    out
}

fn aes128_cbc_encrypt(key: &[u8], iv: &[u8], data: &[u8]) -> Vec<u8> {
    let (true, Ok(mut prev)) = (key.len() == 16, <[u8; 16]>::try_from(iv)) else { return Vec::new() };
    let rk = aes_expand(key);
    let mut out = Vec::with_capacity(data.len());
    for c in data.chunks_exact(16) {
        let mut b = [0u8; 16];
        for (i, x) in b.iter_mut().enumerate() {
            *x = c[i] ^ prev[i];
        }
        aes_encrypt_block(&rk, &mut b);
        out.extend_from_slice(&b);
        prev = b;
    }
    out
}

// ============================================================================================
// Stream filters
// ============================================================================================

/// An image codec `decode_stream` leaves to the image reader (its data still coded).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Codec {
    Dct,
    Other,
}

/// A stream's data with its filters undone.
fn decode_stream(doc: &Doc, s: &Stream) -> Option<(Vec<u8>, Option<Codec>)> {
    decode_data(doc, &s.dict, &s.raw, false)
}

/// Data with the filters of `d` undone (`inline`: an inline image's abbreviated keys).
fn decode_data(doc: &Doc, d: &Dict, raw: &[u8], inline: bool) -> Option<(Vec<u8>, Option<Codec>)> {
    let fkey = d.get("Filter").or_else(|| if inline { d.get("F") } else { None });
    let pkey = d.get("DecodeParms").or_else(|| d.get("DP"));
    let filters: Vec<String> = match fkey.map(|f| doc.resolve(f)) {
        Some(Obj::Name(n)) => vec![n.to_string()],
        Some(Obj::Array(a)) => a.iter().filter_map(|f| doc.resolve(f).name().map(str::to_string)).collect(),
        _ => vec![],
    };
    let parms: Vec<Option<Rc<Dict>>> = match pkey.map(|p| doc.resolve(p)) {
        Some(Obj::Dict(p)) => vec![Some(p)],
        Some(Obj::Array(a)) => a
            .iter()
            .map(|p| match doc.resolve(p) {
                Obj::Dict(p) => Some(p),
                _ => None,
            })
            .collect(),
        _ => vec![],
    };
    let mut data = raw.to_vec();
    for (i, f) in filters.iter().enumerate().take(16) {
        let p = parms.get(i).cloned().flatten();
        let p = p.as_deref();
        data = match f.as_str() {
            "FlateDecode" | "Fl" => unpredict(doc, inflate(&data), p),
            "LZWDecode" | "LZW" => {
                let early = p.and_then(|p| p.get("EarlyChange")).and_then(|o| doc.resolve(o).int()).unwrap_or(1) != 0;
                unpredict(doc, lzw(&data, early), p)
            }
            "ASCIIHexDecode" | "AHx" => ahx(&data),
            "ASCII85Decode" | "A85" => a85(&data),
            "RunLengthDecode" | "RL" => rle(&data),
            "DCTDecode" | "DCT" => return Some((data, Some(Codec::Dct))),
            "JPXDecode" | "CCITTFaxDecode" | "CCF" | "JBIG2Decode" => return Some((data, Some(Codec::Other))),
            "Crypt" => data,
            _ => return None,
        };
        data.truncate(MAX_STREAM);
    }
    Some((data, None))
}

/// Deflate (zlib, else raw); a damaged stream gives what came out before the damage.
fn inflate(d: &[u8]) -> Vec<u8> {
    use miniz_oxide::inflate::{decompress_to_vec_with_limit, decompress_to_vec_zlib_with_limit};
    match decompress_to_vec_zlib_with_limit(d, MAX_STREAM) {
        Ok(v) => v,
        Err(e) if !e.output.is_empty() => e.output,
        Err(_) => match decompress_to_vec_with_limit(d, MAX_STREAM) {
            Ok(v) => v,
            Err(e) => e.output,
        },
    }
}

/// Undoes a PNG or TIFF predictor.
fn unpredict(doc: &Doc, data: Vec<u8>, p: Option<&Dict>) -> Vec<u8> {
    let Some(p) = p else { return data };
    let get = |k: &str, d: i64| p.get(k).map(|o| doc.resolve(o)).and_then(|o| o.int()).unwrap_or(d);
    let pred = get("Predictor", 1);
    if pred < 2 {
        return data;
    }
    let colors = get("Colors", 1).clamp(1, 32) as usize;
    let bpc = get("BitsPerComponent", 8).clamp(1, 16) as usize;
    let cols = get("Columns", 1).clamp(1, 1 << 20) as usize;
    let bpp = (colors * bpc).div_ceil(8).max(1);
    let row = (colors * bpc * cols).div_ceil(8).max(1);
    if pred == 2 {
        let mut out = data;
        if bpc == 8 {
            for r in out.chunks_mut(row) {
                for i in bpp..r.len() {
                    r[i] = r[i].wrapping_add(r[i - bpp]);
                }
            }
        }
        return out;
    }
    let mut out = Vec::with_capacity(data.len());
    let mut prev = vec![0u8; row];
    for chunk in data.chunks(row + 1) {
        let Some((&ft, rest)) = chunk.split_first() else { break };
        let mut cur = rest.to_vec();
        cur.resize(row, 0);
        for i in 0..row {
            let a = if i >= bpp { cur[i - bpp] } else { 0 };
            let b = prev[i];
            let c = if i >= bpp { prev[i - bpp] } else { 0 };
            cur[i] = match ft {
                1 => cur[i].wrapping_add(a),
                2 => cur[i].wrapping_add(b),
                3 => cur[i].wrapping_add(((a as u16 + b as u16) / 2) as u8),
                4 => {
                    let (pa, pb, pc) = ((b as i16 - c as i16).abs(), (a as i16 - c as i16).abs(), (a as i16 + b as i16 - 2 * c as i16).abs());
                    cur[i].wrapping_add(if pa <= pb && pa <= pc {
                        a
                    } else if pb <= pc {
                        b
                    } else {
                        c
                    })
                }
                _ => cur[i],
            };
        }
        out.extend_from_slice(&cur);
        prev = cur;
        if out.len() > MAX_STREAM {
            break;
        }
    }
    out
}

fn lzw(d: &[u8], early: bool) -> Vec<u8> {
    let mut out = Vec::new();
    let mut dict: Vec<Vec<u8>> = (0..=255u8).map(|i| vec![i]).collect();
    dict.push(vec![]);
    dict.push(vec![]);
    let mut width = 9u32;
    let (mut buf, mut bits) = (0u64, 0u32);
    let mut prev: Option<Vec<u8>> = None;
    for &byte in d {
        buf = (buf << 8) | byte as u64;
        bits += 8;
        while bits >= width {
            let code = ((buf >> (bits - width)) & ((1u64 << width) - 1)) as usize;
            bits -= width;
            buf &= (1u64 << bits) - 1;
            if code == 256 {
                dict.truncate(258);
                width = 9;
                prev = None;
                continue;
            }
            if code == 257 {
                return out;
            }
            let entry = if code < dict.len() {
                dict[code].clone()
            } else if code == dict.len() {
                match &prev {
                    Some(p) if !p.is_empty() => {
                        let mut e = p.clone();
                        e.push(p[0]);
                        e
                    }
                    _ => return out,
                }
            } else {
                return out;
            };
            out.extend_from_slice(&entry);
            if out.len() > MAX_STREAM {
                return out;
            }
            if let Some(mut p) = prev.take() {
                if dict.len() < 4096 && !entry.is_empty() {
                    p.push(entry[0]);
                    dict.push(p);
                }
            }
            prev = Some(entry);
            let next = dict.len() + early as usize;
            width = if next >= 2048 {
                12
            } else if next >= 1024 {
                11
            } else if next >= 512 {
                10
            } else {
                9
            };
        }
    }
    out
}

fn ahx(d: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(d.len() / 2);
    let mut hi: Option<u8> = None;
    for &c in d {
        if c == b'>' {
            break;
        }
        let Some(v) = hex_val(c) else { continue };
        match hi.take() {
            Some(h) => out.push(h << 4 | v),
            None => hi = Some(v),
        }
    }
    if let Some(h) = hi {
        out.push(h << 4);
    }
    out
}

fn a85(d: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(d.len() * 4 / 5);
    let mut group = [0u32; 5];
    let mut n = 0;
    let start = if d.starts_with(b"<~") { 2 } else { 0 };
    for &c in &d[start..] {
        match c {
            b'~' => break,
            b'z' if n == 0 => out.extend_from_slice(&[0, 0, 0, 0]),
            b'!'..=b'u' => {
                group[n] = (c - b'!') as u32;
                n += 1;
                if n == 5 {
                    let v = group.iter().fold(0u32, |a, g| a.wrapping_mul(85).wrapping_add(*g));
                    out.extend_from_slice(&v.to_be_bytes());
                    n = 0;
                }
            }
            _ => {}
        }
    }
    if n > 1 {
        for g in group.iter_mut().skip(n) {
            *g = 84;
        }
        let v = group.iter().fold(0u32, |a, g| a.wrapping_mul(85).wrapping_add(*g));
        out.extend_from_slice(&v.to_be_bytes()[..n - 1]);
    }
    out
}

fn rle(d: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < d.len() {
        let l = d[i] as usize;
        i += 1;
        match l {
            0..=127 => {
                let end = (i + l + 1).min(d.len());
                out.extend_from_slice(&d[i..end]);
                i = end;
            }
            128 => break,
            _ => {
                if let Some(&b) = d.get(i) {
                    out.extend(std::iter::repeat_n(b, 257 - l));
                }
                i += 1;
            }
        }
        if out.len() > MAX_STREAM {
            break;
        }
    }
    out
}

// ============================================================================================
// Functions (tint transforms and shadings)
// ============================================================================================

#[derive(Debug, Clone)]
enum Ps {
    Num(f64),
    Op(Rc<str>),
    Block(Vec<Ps>, Option<Vec<Ps>>),
}

#[derive(Debug)]
enum Func {
    Sampled { domain: Vec<f64>, size: Vec<usize>, encode: Vec<f64>, decode: Vec<f64>, nout: usize, samples: Vec<f64> },
    Exp { d0: f64, d1: f64, c0: Vec<f64>, c1: Vec<f64>, n: f64 },
    Stitch { d0: f64, d1: f64, funcs: Vec<Func>, bounds: Vec<f64>, encode: Vec<f64> },
    Calc { domain: Vec<f64>, range: Vec<f64>, code: Vec<Ps> },
    Many(Vec<Func>),
}

fn load_func(doc: &Doc, o: &Obj, depth: usize) -> Option<Func> {
    if depth > 8 {
        return None;
    }
    let o = doc.resolve(o);
    if let Obj::Array(a) = &o {
        let fs: Vec<Func> = a.iter().filter_map(|f| load_func(doc, f, depth + 1)).collect();
        return (!fs.is_empty()).then_some(Func::Many(fs));
    }
    let d = o.dict()?;
    let fl = |k: &str| floats(doc, d.get(k));
    let domain = fl("Domain");
    match d.get("FunctionType").map(|t| doc.resolve(t)).and_then(|t| t.int())? {
        0 => {
            let Obj::Stream(s) = &o else { return None };
            let size: Vec<usize> = fl("Size").iter().map(|v| v.clamp(1.0, 4096.0) as usize).collect();
            let bps = d.get("BitsPerSample").map(|t| doc.resolve(t)).and_then(|t| t.int()).unwrap_or(8).clamp(1, 32) as u32;
            let range = fl("Range");
            let nout = range.len() / 2;
            if size.is_empty() || nout == 0 || size.len() * 2 > domain.len() {
                return None;
            }
            let total: usize = size.iter().product::<usize>().checked_mul(nout)?;
            if total > 1 << 22 {
                return None;
            }
            let data = doc.decoded(s)?;
            let mut samples = Vec::with_capacity(total);
            let maxv = ((1u64 << bps) - 1) as f64;
            let mut bit = 0usize;
            for _ in 0..total {
                let mut v = 0u64;
                for _ in 0..bps {
                    let byte = data.get(bit / 8).copied().unwrap_or(0);
                    v = (v << 1) | ((byte >> (7 - bit % 8)) & 1) as u64;
                    bit += 1;
                }
                samples.push(v as f64 / maxv);
            }
            let mut encode = fl("Encode");
            if encode.len() < size.len() * 2 {
                encode = size.iter().flat_map(|s| [0.0, (*s as f64 - 1.0).max(0.0)]).collect();
            }
            let mut decode = fl("Decode");
            if decode.len() < nout * 2 {
                decode = range.clone();
            }
            Some(Func::Sampled { domain, size, encode, decode, nout, samples })
        }
        2 => {
            let c0 = if d.get("C0").is_some() { fl("C0") } else { vec![0.0] };
            let c1 = if d.get("C1").is_some() { fl("C1") } else { vec![1.0] };
            let n = d.get("N").map(|t| doc.resolve(t)).and_then(|t| t.num()).unwrap_or(1.0);
            Some(Func::Exp { d0: domain.first().copied().unwrap_or(0.0), d1: domain.get(1).copied().unwrap_or(1.0), c0, c1, n })
        }
        3 => {
            let funcs: Vec<Func> = match d.get("Functions").map(|f| doc.resolve(f)) {
                Some(Obj::Array(a)) => a.iter().filter_map(|f| load_func(doc, f, depth + 1)).collect(),
                _ => vec![],
            };
            if funcs.is_empty() {
                return None;
            }
            Some(Func::Stitch { d0: domain.first().copied().unwrap_or(0.0), d1: domain.get(1).copied().unwrap_or(1.0), funcs, bounds: fl("Bounds"), encode: fl("Encode") })
        }
        4 => {
            let Obj::Stream(s) = &o else { return None };
            let data = doc.decoded(s)?;
            let mut lx = Lexer::new(&data, 0);
            if !matches!(lx.next(), Tok::BraceOpen) {
                return None;
            }
            let code = ps_block(&mut lx, 0)?;
            Some(Func::Calc { domain, range: fl("Range"), code })
        }
        _ => None,
    }
}

fn ps_block(lx: &mut Lexer, depth: usize) -> Option<Vec<Ps>> {
    if depth > 16 {
        return None;
    }
    let mut out = Vec::new();
    loop {
        match lx.next() {
            Tok::BraceClose | Tok::Eof => return Some(out),
            Tok::Int(i) => out.push(Ps::Num(i as f64)),
            Tok::Real(r) => out.push(Ps::Num(r)),
            Tok::BraceOpen => {
                let b = ps_block(lx, depth + 1)?;
                out.push(Ps::Block(b, None));
            }
            Tok::Kw(k) => {
                let k = String::from_utf8_lossy(k).to_string();
                // `{a} {b} ifelse`: the second block joins the first.
                if k == "ifelse" {
                    if let (Some(Ps::Block(b, None)), Some(Ps::Block(a, None))) = (out.pop(), out.pop()) {
                        out.push(Ps::Block(a, Some(b)));
                    }
                }
                out.push(Ps::Op(Rc::from(k.as_str())));
            }
            _ => {}
        }
        if out.len() > 100_000 {
            return None;
        }
    }
}

/// One calculator operator on the stack.
fn ps_op(o: &str, st: &mut Vec<f64>) {
    let pop = |st: &mut Vec<f64>| st.pop().unwrap_or(0.0);
    let b2 = |st: &mut Vec<f64>| {
        let b = st.pop().unwrap_or(0.0);
        let a = st.pop().unwrap_or(0.0);
        (a, b)
    };
    let truth = |v: bool| v as u8 as f64;
    match o {
        "add" => {
            let (a, b) = b2(st);
            st.push(a + b)
        }
        "sub" => {
            let (a, b) = b2(st);
            st.push(a - b)
        }
        "mul" => {
            let (a, b) = b2(st);
            st.push(a * b)
        }
        "div" => {
            let (a, b) = b2(st);
            st.push(if b == 0.0 { 0.0 } else { a / b })
        }
        "idiv" => {
            let (a, b) = b2(st);
            st.push(if b == 0.0 { 0.0 } else { (a / b).trunc() })
        }
        "mod" => {
            let (a, b) = b2(st);
            st.push(if b == 0.0 { 0.0 } else { a % b })
        }
        "exp" => {
            let (a, b) = b2(st);
            st.push(a.powf(b))
        }
        "atan" => {
            let (a, b) = b2(st);
            st.push(a.atan2(b).to_degrees().rem_euclid(360.0))
        }
        "eq" => {
            let (a, b) = b2(st);
            st.push(truth(a == b))
        }
        "ne" => {
            let (a, b) = b2(st);
            st.push(truth(a != b))
        }
        "gt" => {
            let (a, b) = b2(st);
            st.push(truth(a > b))
        }
        "ge" => {
            let (a, b) = b2(st);
            st.push(truth(a >= b))
        }
        "lt" => {
            let (a, b) = b2(st);
            st.push(truth(a < b))
        }
        "le" => {
            let (a, b) = b2(st);
            st.push(truth(a <= b))
        }
        "and" => {
            let (a, b) = b2(st);
            st.push(((a as i64) & (b as i64)) as f64)
        }
        "or" => {
            let (a, b) = b2(st);
            st.push(((a as i64) | (b as i64)) as f64)
        }
        "xor" => {
            let (a, b) = b2(st);
            st.push(((a as i64) ^ (b as i64)) as f64)
        }
        "bitshift" => {
            let (a, b) = b2(st);
            let s = b as i64;
            st.push(if s >= 0 { ((a as i64) << s.min(62)) as f64 } else { ((a as i64) >> (-s).min(62)) as f64 })
        }
        "neg" => {
            let a = pop(st);
            st.push(-a)
        }
        "abs" => {
            let a = pop(st);
            st.push(a.abs())
        }
        "ceiling" => {
            let a = pop(st);
            st.push(a.ceil())
        }
        "floor" => {
            let a = pop(st);
            st.push(a.floor())
        }
        "round" => {
            let a = pop(st);
            st.push(a.round())
        }
        "truncate" | "cvi" => {
            let a = pop(st);
            st.push(a.trunc())
        }
        "cvr" => {}
        "sqrt" => {
            let a = pop(st);
            st.push(a.max(0.0).sqrt())
        }
        "sin" => {
            let a = pop(st);
            st.push(a.to_radians().sin())
        }
        "cos" => {
            let a = pop(st);
            st.push(a.to_radians().cos())
        }
        "ln" => {
            let a = pop(st);
            st.push(a.max(1e-300).ln())
        }
        "log" => {
            let a = pop(st);
            st.push(a.max(1e-300).log10())
        }
        "not" => {
            let a = pop(st);
            st.push(truth(a == 0.0))
        }
        "true" => st.push(1.0),
        "false" => st.push(0.0),
        "dup" => {
            let a = st.last().copied().unwrap_or(0.0);
            st.push(a)
        }
        "pop" => {
            st.pop();
        }
        "exch" => {
            let n = st.len();
            if n >= 2 {
                st.swap(n - 1, n - 2);
            }
        }
        "copy" => {
            let n = pop(st).max(0.0) as usize;
            let l = st.len();
            if n <= l {
                let v: Vec<f64> = st[l - n..].to_vec();
                st.extend(v);
            }
        }
        "index" => {
            let n = pop(st).max(0.0) as usize;
            let l = st.len();
            st.push(if n < l { st[l - 1 - n] } else { 0.0 })
        }
        "roll" => {
            let j = pop(st) as i64;
            let n = pop(st).max(0.0) as usize;
            let l = st.len();
            if n > 0 && n <= l {
                let k = j.rem_euclid(n as i64) as usize;
                st[l - n..].rotate_right(k);
            }
        }
        _ => {}
    }
}

/// Runs calculator code (a block before `if` or `ifelse` runs by the condition).
fn ps_exec(code: &[Ps], st: &mut Vec<f64>, steps: &mut usize, depth: usize) {
    if depth > 16 {
        return;
    }
    let mut i = 0;
    while i < code.len() {
        *steps += 1;
        if *steps > 100_000 || st.len() > 1000 {
            return;
        }
        match (&code[i], code.get(i + 1)) {
            (Ps::Block(a, b), Some(Ps::Op(o))) if &**o == "if" || &**o == "ifelse" => {
                if st.pop().unwrap_or(0.0) != 0.0 {
                    ps_exec(a, st, steps, depth + 1);
                } else if let Some(b) = b {
                    ps_exec(b, st, steps, depth + 1);
                }
                i += 2;
                continue;
            }
            (Ps::Num(v), _) => st.push(*v),
            (Ps::Op(o), _) => ps_op(o, st),
            (Ps::Block(..), _) => {}
        }
        i += 1;
    }
}

impl Func {
    fn eval(&self, x: &[f64]) -> Vec<f64> {
        match self {
            Func::Many(fs) => fs.iter().flat_map(|f| f.eval(x).into_iter().take(1)).collect(),
            Func::Exp { d0, d1, c0, c1, n } => {
                let t = x.first().copied().unwrap_or(0.0).clamp(d0.min(*d1), d0.max(*d1));
                let tn = if *n == 1.0 { t } else { t.max(0.0).powf(*n) };
                c0.iter().zip(c1.iter().chain(std::iter::repeat(&1.0))).map(|(a, b)| a + tn * (b - a)).collect()
            }
            Func::Stitch { d0, d1, funcs, bounds, encode } => {
                let t = x.first().copied().unwrap_or(0.0).clamp(d0.min(*d1), d0.max(*d1));
                let k = bounds.iter().take_while(|b| t >= **b).count().min(funcs.len() - 1);
                let lo = if k == 0 { *d0 } else { bounds.get(k - 1).copied().unwrap_or(*d0) };
                let hi = bounds.get(k).copied().unwrap_or(*d1);
                let (e0, e1) = (encode.get(2 * k).copied().unwrap_or(0.0), encode.get(2 * k + 1).copied().unwrap_or(1.0));
                let u = if (hi - lo).abs() < 1e-12 { e0 } else { e0 + (t - lo) / (hi - lo) * (e1 - e0) };
                funcs[k].eval(&[u])
            }
            Func::Sampled { domain, size, encode, decode, nout, samples } => {
                // Linear between samples along the first input, nearest along the others.
                let m = size.len();
                let mut idx = vec![0.0; m];
                for i in 0..m {
                    let (d0, d1) = (domain.get(2 * i).copied().unwrap_or(0.0), domain.get(2 * i + 1).copied().unwrap_or(1.0));
                    let xi = x.get(i).copied().unwrap_or(d0).clamp(d0.min(d1), d0.max(d1));
                    let (e0, e1) = (encode[2 * i], encode[2 * i + 1]);
                    let e = if (d1 - d0).abs() < 1e-12 { e0 } else { e0 + (xi - d0) / (d1 - d0) * (e1 - e0) };
                    idx[i] = e.clamp(0.0, (size[i] - 1) as f64);
                }
                let at = |first: usize, j: usize| {
                    let mut off = first;
                    let mut stride = size[0];
                    for i in 1..m {
                        off += (idx[i].round() as usize).min(size[i] - 1) * stride;
                        stride *= size[i];
                    }
                    samples.get(off * nout + j).copied().unwrap_or(0.0)
                };
                let i0 = idx[0].floor() as usize;
                let i1 = (i0 + 1).min(size[0] - 1);
                let f = idx[0] - i0 as f64;
                (0..*nout)
                    .map(|j| {
                        let v = at(i0, j) * (1.0 - f) + at(i1, j) * f;
                        let (r0, r1) = (decode.get(2 * j).copied().unwrap_or(0.0), decode.get(2 * j + 1).copied().unwrap_or(1.0));
                        r0 + v * (r1 - r0)
                    })
                    .collect()
            }
            Func::Calc { domain, range, code } => {
                let mut st: Vec<f64> = x.iter().enumerate().map(|(i, v)| v.clamp(domain.get(2 * i).copied().unwrap_or(f64::MIN), domain.get(2 * i + 1).copied().unwrap_or(f64::MAX))).collect();
                let mut steps = 0;
                ps_exec(code, &mut st, &mut steps, 0);
                let n = range.len() / 2;
                let start = st.len().saturating_sub(n);
                st[start..].iter().enumerate().map(|(i, v)| v.clamp(range[2 * i], range[2 * i + 1])).collect()
            }
        }
    }
}

// ============================================================================================
// Colour spaces
// ============================================================================================

#[derive(Debug, Clone)]
enum Cs {
    Gray,
    Rgb,
    Cmyk,
    Lab([f64; 3], [f64; 4]),
    Indexed(Rc<Cs>, usize, Rc<Vec<u8>>),
    Sep(Rc<Cs>, Option<Rc<Func>>, usize),
    Pattern(Option<Rc<Cs>>),
}

impl Cs {
    fn n(&self) -> usize {
        match self {
            Cs::Gray | Cs::Indexed(..) | Cs::Pattern(_) => 1,
            Cs::Rgb | Cs::Lab(..) => 3,
            Cs::Cmyk => 4,
            Cs::Sep(_, _, n) => *n,
        }
    }
    fn initial(&self) -> Vec<f64> {
        match self {
            Cs::Cmyk => vec![0.0, 0.0, 0.0, 1.0],
            Cs::Sep(_, _, n) => vec![1.0; *n],
            Cs::Pattern(_) => vec![],
            c => vec![0.0; c.n()],
        }
    }
    fn rgb(&self, c: &[f64]) -> [f32; 3] {
        let g = |i: usize| c.get(i).copied().unwrap_or(0.0).clamp(0.0, 1.0) as f32;
        match self {
            Cs::Gray => [g(0); 3],
            Cs::Rgb => [g(0), g(1), g(2)],
            Cs::Cmyk => {
                let k = 1.0 - g(3);
                [(1.0 - g(0)) * k, (1.0 - g(1)) * k, (1.0 - g(2)) * k]
            }
            Cs::Lab(wp, range) => {
                let l = c.first().copied().unwrap_or(0.0).clamp(0.0, 100.0);
                let a = c.get(1).copied().unwrap_or(0.0).clamp(range[0], range[1]);
                let b = c.get(2).copied().unwrap_or(0.0).clamp(range[2], range[3]);
                let fy = (l + 16.0) / 116.0;
                let (fx, fz) = (fy + a / 500.0, fy - b / 200.0);
                let inv = |t: f64| if t > 6.0 / 29.0 { t * t * t } else { 3.0 * (6.0f64 / 29.0).powi(2) * (t - 4.0 / 29.0) };
                let (x, y, z) = (wp[0] * inv(fx), wp[1] * inv(fy), wp[2] * inv(fz));
                let lin = [3.2406 * x - 1.5372 * y - 0.4986 * z, -0.9689 * x + 1.8758 * y + 0.0415 * z, 0.0557 * x - 0.2040 * y + 1.0570 * z];
                let enc = |v: f64| {
                    let v = v.clamp(0.0, 1.0);
                    (if v <= 0.003_130_8 { 12.92 * v } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 }) as f32
                };
                [enc(lin[0]), enc(lin[1]), enc(lin[2])]
            }
            Cs::Indexed(base, hival, lut) => {
                let i = (c.first().copied().unwrap_or(0.0).round().max(0.0) as usize).min(*hival);
                let n = base.n();
                let v: Vec<f64> = (0..n).map(|k| lut.get(i * n + k).copied().unwrap_or(0) as f64 / 255.0).collect();
                match &**base {
                    Cs::Lab(_, r) => base.rgb(&[v[0] * 100.0, r[0] + v.get(1).copied().unwrap_or(0.5) * (r[1] - r[0]), r[2] + v.get(2).copied().unwrap_or(0.5) * (r[3] - r[2])]),
                    b => b.rgb(&v),
                }
            }
            Cs::Sep(alt, f, n) => match f {
                Some(f) => alt.rgb(&f.eval(&c[..(*n).min(c.len())])),
                // No tint transform: darker as the tint grows.
                None => [1.0 - g(0); 3],
            },
            Cs::Pattern(_) => [0.5; 3],
        }
    }
}

fn load_cs(doc: &Doc, o: &Obj, res: &Dict, depth: usize) -> Option<Cs> {
    if depth > 8 {
        return None;
    }
    let o = doc.resolve(o);
    match &o {
        Obj::Name(n) => match &**n {
            "DeviceGray" | "G" | "CalGray" => Some(Cs::Gray),
            "DeviceRGB" | "RGB" | "CalRGB" => Some(Cs::Rgb),
            "DeviceCMYK" | "CMYK" => Some(Cs::Cmyk),
            "Pattern" => Some(Cs::Pattern(None)),
            _ => {
                let named = res.get("ColorSpace").map(|c| doc.resolve(c)).and_then(|c| c.dict().and_then(|d| d.get(n).cloned()))?;
                load_cs(doc, &named, res, depth + 1)
            }
        },
        Obj::Array(a) => {
            let kind = a.first().map(|k| doc.resolve(k)).and_then(|k| k.name().map(str::to_string))?;
            let arg = |i: usize| a.get(i).map(|x| doc.resolve(x)).unwrap_or(Obj::Null);
            match kind.as_str() {
                "DeviceGray" | "CalGray" | "G" => Some(Cs::Gray),
                "DeviceRGB" | "CalRGB" | "RGB" => Some(Cs::Rgb),
                "DeviceCMYK" | "CMYK" => Some(Cs::Cmyk),
                "ICCBased" => {
                    let d = arg(1);
                    let n = d.dict().and_then(|d| d.get("N")).map(|n| doc.resolve(n)).and_then(|n| n.int()).unwrap_or(3);
                    Some(match n {
                        1 => Cs::Gray,
                        4 => Cs::Cmyk,
                        _ => Cs::Rgb,
                    })
                }
                "Lab" => {
                    let d = arg(1);
                    let wp = floats(doc, d.dict().and_then(|d| d.get("WhitePoint")));
                    let r = floats(doc, d.dict().and_then(|d| d.get("Range")));
                    let wp = [wp.first().copied().unwrap_or(0.9505), wp.get(1).copied().unwrap_or(1.0), wp.get(2).copied().unwrap_or(1.089)];
                    let r = if r.len() == 4 { [r[0], r[1], r[2], r[3]] } else { [-100.0, 100.0, -100.0, 100.0] };
                    Some(Cs::Lab(wp, r))
                }
                "Indexed" | "I" => {
                    let base = load_cs(doc, a.get(1)?, res, depth + 1)?;
                    let hival = arg(2).int().unwrap_or(0).clamp(0, 4095) as usize;
                    let lut = match arg(3) {
                        Obj::Str(s) => s.to_vec(),
                        Obj::Stream(s) => doc.decoded(&s).map(|d| d.to_vec()).unwrap_or_default(),
                        _ => vec![],
                    };
                    Some(Cs::Indexed(Rc::new(base), hival, Rc::new(lut)))
                }
                "Separation" | "DeviceN" => {
                    let n = if kind == "Separation" { 1 } else { arg(1).arr().map(|x| x.len()).unwrap_or(1).clamp(1, 32) };
                    let alt = a.get(2).and_then(|x| load_cs(doc, x, res, depth + 1)).unwrap_or(Cs::Gray);
                    let f = a.get(3).and_then(|f| load_func(doc, f, 0)).map(Rc::new);
                    Some(Cs::Sep(Rc::new(alt), f, n))
                }
                "Pattern" => Some(Cs::Pattern(a.get(1).and_then(|b| load_cs(doc, b, res, depth + 1)).map(Rc::new))),
                _ => None,
            }
        }
        _ => None,
    }
}

// ============================================================================================
// Fonts and text
// ============================================================================================

const WIN_ANSI_80: [u16; 32] = [
    0x20AC, 0, 0x201A, 0x0192, 0x201E, 0x2026, 0x2020, 0x2021, 0x02C6, 0x2030, 0x0160, 0x2039, 0x0152, 0, 0x017D, 0, 0, 0x2018, 0x2019, 0x201C, 0x201D, 0x2022, 0x2013, 0x2014, 0x02DC, 0x2122, 0x0161, 0x203A, 0x0153, 0, 0x017E, 0x0178,
];

const MAC_ROMAN_80: &str = "ÄÅÇÉÑÖÜáàâäãåçéèêëíìîïñóòôöõúùûü†°¢£§•¶ß®©™´¨≠ÆØ∞±≤≥¥µ∂∑∏π∫ªºΩæø¿¡¬√ƒ≈∆«»…\u{a0}ÀÃÕŒœ–—“”‘’÷◊ÿŸ⁄€‹›ﬁﬂ‡·‚„‰ÂÊÁËÈÍÎÏÌÓÔÒÚÛÙıˆ˜¯˘˙˚¸˝˛ˇ";

/// Glyph names to Unicode (the Adobe Glyph List's Latin part; single letters, `uniXXXX`,
/// `uXXXX` and ligature names are worked out).
const GLYPH_NAMES: &str = "space 20 exclam 21 quotedbl 22 numbersign 23 dollar 24 percent 25 ampersand 26 quotesingle 27 quoteright 2019 parenleft 28 parenright 29 asterisk 2a plus 2b comma 2c hyphen 2d minus 2212 period 2e slash 2f zero 30 one 31 two 32 three 33 four 34 five 35 six 36 seven 37 eight 38 nine 39 colon 3a semicolon 3b less 3c equal 3d greater 3e question 3f at 40 bracketleft 5b backslash 5c bracketright 5d asciicircum 5e underscore 5f grave 60 quoteleft 2018 braceleft 7b bar 7c braceright 7d asciitilde 7e exclamdown a1 cent a2 sterling a3 currency a4 yen a5 brokenbar a6 section a7 dieresis a8 copyright a9 ordfeminine aa guillemotleft ab guillemetleft ab logicalnot ac softhyphen ad registered ae macron af degree b0 plusminus b1 twosuperior b2 threesuperior b3 acute b4 mu b5 paragraph b6 periodcentered b7 cedilla b8 onesuperior b9 ordmasculine ba guillemotright bb guillemetright bb onequarter bc onehalf bd threequarters be questiondown bf Agrave c0 Aacute c1 Acircumflex c2 Atilde c3 Adieresis c4 Aring c5 AE c6 Ccedilla c7 Egrave c8 Eacute c9 Ecircumflex ca Edieresis cb Igrave cc Iacute cd Icircumflex ce Idieresis cf Eth d0 Ntilde d1 Ograve d2 Oacute d3 Ocircumflex d4 Otilde d5 Odieresis d6 multiply d7 Oslash d8 Ugrave d9 Uacute da Ucircumflex db Udieresis dc Yacute dd Thorn de germandbls df agrave e0 aacute e1 acircumflex e2 atilde e3 adieresis e4 aring e5 ae e6 ccedilla e7 egrave e8 eacute e9 ecircumflex ea edieresis eb igrave ec iacute ed icircumflex ee idieresis ef eth f0 ntilde f1 ograve f2 oacute f3 ocircumflex f4 otilde f5 odieresis f6 divide f7 oslash f8 ugrave f9 uacute fa ucircumflex fb udieresis fc yacute fd thorn fe ydieresis ff Amacron 100 amacron 101 Abreve 102 abreve 103 Aogonek 104 aogonek 105 Cacute 106 cacute 107 Ccaron 10c ccaron 10d Dcaron 10e dcaron 10f Dcroat 110 dcroat 111 Emacron 112 emacron 113 Edotaccent 116 edotaccent 117 Eogonek 118 eogonek 119 Ecaron 11a ecaron 11b Gbreve 11e gbreve 11f Idotaccent 130 dotlessi 131 Lacute 139 lacute 13a Lcaron 13d lcaron 13e Lslash 141 lslash 142 Nacute 143 nacute 144 Ncaron 147 ncaron 148 Omacron 14c omacron 14d Ohungarumlaut 150 ohungarumlaut 151 OE 152 oe 153 Racute 154 racute 155 Rcaron 158 rcaron 159 Sacute 15a sacute 15b Scedilla 15e scedilla 15f Scaron 160 scaron 161 Tcaron 164 tcaron 165 Umacron 16a umacron 16b Uring 16e uring 16f Uhungarumlaut 170 uhungarumlaut 171 Ydieresis 178 Zacute 179 zacute 17a Zdotaccent 17b zdotaccent 17c Zcaron 17d zcaron 17e florin 192 circumflex 2c6 caron 2c7 breve 2d8 dotaccent 2d9 ring 2da ogonek 2db tilde 2dc hungarumlaut 2dd Omega 3a9 pi 3c0 endash 2013 emdash 2014 quotesinglbase 201a quotedblleft 201c quotedblright 201d quotedblbase 201e dagger 2020 daggerdbl 2021 bullet 2022 ellipsis 2026 perthousand 2030 guilsinglleft 2039 guilsinglright 203a fraction 2044 Euro 20ac trademark 2122 arrowleft 2190 arrowup 2191 arrowright 2192 arrowdown 2193 partialdiff 2202 Delta 2206 product 220f summation 2211 radical 221a infinity 221e integral 222b approxequal 2248 notequal 2260 lessequal 2264 greaterequal 2265 lozenge 25ca ff fb00 fi fb01 fl fb02 ffi fb03 ffl fb04 nbspace a0 nonbreakingspace a0 figuredash 2012 minute 2032 second 2033 checkmark 2713 heart 2665";

fn glyph_names() -> &'static HashMap<&'static str, char> {
    static MAP: OnceLock<HashMap<&'static str, char>> = OnceLock::new();
    MAP.get_or_init(|| {
        let mut m = HashMap::new();
        let mut it = GLYPH_NAMES.split_whitespace();
        while let (Some(n), Some(h)) = (it.next(), it.next()) {
            if let Some(c) = u32::from_str_radix(h, 16).ok().and_then(char::from_u32) {
                m.insert(n, c);
            }
        }
        m
    })
}

/// The text a glyph name stands for.
fn glyph_text(name: &str) -> Option<String> {
    let base = name.split('.').next().unwrap_or(name);
    if base.is_empty() {
        return None;
    }
    if let Some(c) = glyph_names().get(base) {
        return Some(c.to_string());
    }
    if base.len() == 1 && base.chars().all(|c| c.is_ascii_alphabetic()) {
        return Some(base.to_string());
    }
    if let Some(h) = base.strip_prefix("uni") {
        if h.len() >= 4 && h.len() % 4 == 0 && h.chars().all(|c| c.is_ascii_hexdigit()) {
            return Some(h.as_bytes().chunks(4).filter_map(|c| std::str::from_utf8(c).ok().and_then(|s| u32::from_str_radix(s, 16).ok()).and_then(char::from_u32)).collect());
        }
    }
    if let Some(h) = base.strip_prefix('u') {
        if (4..=6).contains(&h.len()) && h.chars().all(|c| c.is_ascii_hexdigit()) {
            return u32::from_str_radix(h, 16).ok().and_then(char::from_u32).map(|c| c.to_string());
        }
    }
    // Ligatures named by their parts: «f_f_i».
    if base.contains('_') {
        return base.split('_').map(glyph_text).collect();
    }
    None
}

fn win_ansi(b: u8) -> Option<char> {
    match b {
        0x20..=0x7E => Some(b as char),
        0x80..=0x9F => char::from_u32(WIN_ANSI_80[(b - 0x80) as usize] as u32).filter(|c| *c != '\0'),
        0xA0..=0xFF => char::from_u32(b as u32),
        b'\t' | b'\n' | b'\r' => Some(' '),
        _ => None,
    }
}

fn mac_roman(b: u8) -> Option<char> {
    match b {
        0x20..=0x7E => Some(b as char),
        0x80..=0xFF => MAC_ROMAN_80.chars().nth((b - 0x80) as usize),
        _ => None,
    }
}

#[derive(Debug, Default)]
struct Font {
    raw: String,
    base: String,
    family: String,
    bold: bool,
    italic: bool,
    /// Type 0 (composite): codes of one to four bytes, by the code space ranges.
    composite: bool,
    ranges: Vec<(u32, u32, usize)>,
    identity: bool,
    uni: HashMap<u32, String>,
    /// Simple fonts: each byte's text.
    enc: Vec<Option<String>>,
    /// Widths per code, in thousandths of the size.
    widths: HashMap<u32, f64>,
    dw: f64,
}

impl Font {
    /// The codes of a string with their byte lengths.
    fn codes(&self, s: &[u8]) -> Vec<(u32, usize)> {
        if !self.composite {
            return s.iter().map(|b| (*b as u32, 1)).collect();
        }
        let mut out = Vec::with_capacity(s.len() / 2);
        let mut i = 0;
        while i < s.len() {
            let mut done = false;
            for n in 1..=4usize {
                if i + n > s.len() {
                    break;
                }
                let code = s[i..i + n].iter().fold(0u32, |a, b| a << 8 | *b as u32);
                if self.ranges.iter().any(|(lo, hi, len)| *len == n && code >= *lo && code <= *hi) {
                    out.push((code, n));
                    i += n;
                    done = true;
                    break;
                }
            }
            if !done {
                // No range: two bytes (Identity), or one at the end.
                let n = if i + 2 <= s.len() { 2 } else { 1 };
                let code = s[i..i + n].iter().fold(0u32, |a, b| a << 8 | *b as u32);
                out.push((code, n));
                i += n;
            }
        }
        out
    }
    fn text(&self, code: u32) -> String {
        if let Some(t) = self.uni.get(&code) {
            return t.clone();
        }
        if !self.composite {
            return self.enc.get(code as usize).cloned().flatten().unwrap_or_else(|| char::from_u32(code).filter(|c| !c.is_control()).map(|c| c.to_string()).unwrap_or_default());
        }
        char::from_u32(code).filter(|c| !c.is_control() && *c != '\u{fffd}').map(|c| c.to_string()).unwrap_or_default()
    }
    fn width(&self, code: u32) -> f64 {
        self.widths.get(&code).copied().unwrap_or(self.dw)
    }
}

/// A font's family, bold and italic from its name: «TimesNewRomanPS-BoldItalicMT» gives
/// «Times New Roman», bold, italic.
fn font_style(base: &str, family_hint: Option<String>) -> (String, bool, bool) {
    let lower = base.to_lowercase();
    let bold = ["bold", "black", "heavy", "semibold", "demi"].iter().any(|k| lower.contains(k));
    let italic = ["italic", "oblique"].iter().any(|k| lower.contains(k));
    if let Some(f) = family_hint.filter(|f| !f.trim().is_empty()) {
        return (f, bold, italic);
    }
    let mut fam = base.split(['-', ',']).next().unwrap_or(base).to_string();
    for suffix in ["PSMT", "MT", "PS", "Std", "Pro", "LT"] {
        if fam.len() > suffix.len() + 2 && fam.ends_with(suffix) {
            fam.truncate(fam.len() - suffix.len());
        }
    }
    // Spaces between words written together: «TimesNewRoman».
    let mut out = String::new();
    let chars: Vec<char> = fam.chars().collect();
    for (i, c) in chars.iter().enumerate() {
        if i > 0 && c.is_uppercase() && chars[i - 1].is_lowercase() {
            out.push(' ');
        }
        out.push(*c);
    }
    (out.trim().to_string(), bold, italic)
}

fn be_code(s: &[u8]) -> u32 {
    s.iter().take(4).fold(0u32, |a, b| a << 8 | *b as u32)
}

fn utf16_text(s: &[u8]) -> String {
    let u: Vec<u16> = s.chunks(2).map(|c| (c[0] as u16) << 8 | *c.get(1).unwrap_or(&0) as u16).collect();
    String::from_utf16_lossy(&u)
}

/// A CMap's code space ranges and (ToUnicode) its mappings to text.
fn read_cmap(data: &[u8], ranges: &mut Vec<(u32, u32, usize)>, uni: &mut HashMap<u32, String>) {
    #[derive(Clone)]
    enum T {
        S(Vec<u8>),
        Open,
        Close,
    }
    let mut lx = Lexer::new(data, 0);
    let mut stack: Vec<T> = Vec::new();
    let mut guard = 0;
    loop {
        guard += 1;
        if guard > 4_000_000 || uni.len() > 1_000_000 {
            return;
        }
        match lx.next() {
            Tok::Eof => return,
            Tok::Str(s) => {
                if stack.len() < 400_000 {
                    stack.push(T::S(s));
                }
            }
            Tok::ArrOpen => stack.push(T::Open),
            Tok::ArrClose => stack.push(T::Close),
            Tok::Kw(b"endcodespacerange") => {
                let strs: Vec<Vec<u8>> = stack.drain(..).filter_map(|t| if let T::S(s) = t { Some(s) } else { None }).collect();
                for p in strs.chunks(2) {
                    if p.len() == 2 && !p[0].is_empty() {
                        ranges.push((be_code(&p[0]), be_code(&p[1]), p[0].len().min(4)));
                    }
                }
            }
            Tok::Kw(b"endbfchar") => {
                let strs: Vec<Vec<u8>> = stack.drain(..).filter_map(|t| if let T::S(s) = t { Some(s) } else { None }).collect();
                for p in strs.chunks(2) {
                    if p.len() == 2 {
                        uni.insert(be_code(&p[0]), utf16_text(&p[1]));
                    }
                }
            }
            Tok::Kw(b"endbfrange") => {
                let items: Vec<T> = stack.drain(..).collect();
                let mut i = 0;
                while i + 2 < items.len() {
                    let (T::S(lo), T::S(hi)) = (&items[i], &items[i + 1]) else {
                        i += 1;
                        continue;
                    };
                    let (lo, hi) = (be_code(lo), be_code(hi));
                    let hi = hi.min(lo.saturating_add(65535));
                    match &items[i + 2] {
                        T::S(dst) => {
                            let mut u: Vec<u16> = dst.chunks(2).map(|c| (c[0] as u16) << 8 | *c.get(1).unwrap_or(&0) as u16).collect();
                            let mut c = lo;
                            while c <= hi {
                                uni.insert(c, String::from_utf16_lossy(&u));
                                if let Some(last) = u.last_mut() {
                                    *last = last.wrapping_add(1);
                                }
                                if c == u32::MAX {
                                    break;
                                }
                                c += 1;
                            }
                            i += 3;
                        }
                        T::Open => {
                            let mut k = i + 3;
                            let mut c = lo;
                            while k < items.len() {
                                match &items[k] {
                                    T::Close => break,
                                    T::S(dst) => {
                                        if c <= hi {
                                            uni.insert(c, utf16_text(dst));
                                        }
                                        c = c.saturating_add(1);
                                    }
                                    T::Open => {}
                                }
                                k += 1;
                            }
                            i = k + 1;
                        }
                        T::Close => i += 3,
                    }
                }
            }
            Tok::Kw(k) if k.starts_with(b"begin") => stack.clear(),
            _ => {}
        }
    }
}

fn load_font(doc: &Doc, o: &Obj) -> Font {
    let fd = doc.resolve(o);
    let Some(d) = fd.dict() else { return Font { dw: 500.0, ..Default::default() } };
    let name = |o: Option<&Obj>| o.map(|o| doc.resolve(o)).and_then(|o| o.name().map(str::to_string));
    let raw = name(d.get("BaseFont")).unwrap_or_default();
    let subtype = name(d.get("Subtype")).unwrap_or_default();
    let base = match raw.find('+') {
        Some(6) => raw[7..].to_string(),
        _ => raw.clone(),
    };
    let mut f = Font { raw: raw.clone(), base: if subtype == "Type3" { "Type3".into() } else { base.clone() }, dw: 1000.0, ..Default::default() };
    let family_of = |o: Option<Obj>| -> Option<String> {
        let o = o?;
        let dd = o.dict()?;
        dd.get("FontFamily").map(|x| doc.resolve(x)).and_then(|x| x.bytes().map(pdf_text))
    };
    let mut family_hint = None;
    if subtype == "Type0" {
        f.composite = true;
        match d.get("Encoding").map(|e| doc.resolve(e)) {
            Some(Obj::Name(n)) => {
                f.identity = n.starts_with("Identity");
                f.ranges.push((0, 0xFFFF, 2));
            }
            Some(Obj::Stream(s)) => {
                if let Some(data) = doc.decoded(&s) {
                    let mut ignore = HashMap::new();
                    read_cmap(&data, &mut f.ranges, &mut ignore);
                }
            }
            _ => f.ranges.push((0, 0xFFFF, 2)),
        }
        let cid = d.get("DescendantFonts").map(|x| doc.resolve(x)).and_then(|a| a.arr().and_then(|a| a.first().cloned())).map(|x| doc.resolve(&x));
        if let Some(cd) = cid.as_ref().and_then(|c| c.dict()) {
            f.dw = cd.get("DW").map(|x| doc.resolve(x)).and_then(|x| x.num()).unwrap_or(1000.0);
            if let Some(Obj::Array(a)) = cd.get("W").map(|x| doc.resolve(x)) {
                let mut i = 0;
                while i + 1 < a.len() && f.widths.len() < 200_000 {
                    let first = doc.resolve(&a[i]).int().unwrap_or(0).max(0) as u32;
                    match doc.resolve(&a[i + 1]) {
                        Obj::Array(ws) => {
                            for (k, w) in ws.iter().enumerate().take(65536) {
                                if let Some(w) = doc.resolve(w).num() {
                                    f.widths.insert(first + k as u32, w);
                                }
                            }
                            i += 2;
                        }
                        o => {
                            let last = o.int().unwrap_or(0).max(0) as u32;
                            let w = a.get(i + 2).map(|x| doc.resolve(x)).and_then(|x| x.num()).unwrap_or(f.dw);
                            for c in first..=last.min(first + 65535) {
                                f.widths.insert(c, w);
                            }
                            i += 3;
                        }
                    }
                }
            }
            family_hint = family_of(cd.get("FontDescriptor").map(|x| doc.resolve(x)));
        }
    } else {
        // Simple fonts: their encoding (with differences), then their widths.
        let mut enc: Vec<Option<String>> = (0..=255u8).map(|b| win_ansi(b).map(|c| c.to_string())).collect();
        let base_enc = |n: &str, enc: &mut Vec<Option<String>>| {
            let table: fn(u8) -> Option<char> = if n == "MacRomanEncoding" { mac_roman } else { win_ansi };
            for b in 0..=255u8 {
                enc[b as usize] = table(b).map(|c| c.to_string());
            }
            if n == "StandardEncoding" {
                enc[0x27] = Some("’".into());
                enc[0x60] = Some("‘".into());
            }
        };
        match d.get("Encoding").map(|e| doc.resolve(e)) {
            Some(Obj::Name(n)) => base_enc(&n, &mut enc),
            Some(Obj::Dict(ed)) => {
                if let Some(n) = name(ed.get("BaseEncoding")) {
                    base_enc(&n, &mut enc);
                }
                if let Some(Obj::Array(diff)) = ed.get("Differences").map(|x| doc.resolve(x)) {
                    let mut code = 0usize;
                    for x in diff.iter() {
                        match doc.resolve(x) {
                            Obj::Int(i) => code = i.clamp(0, 255) as usize,
                            Obj::Name(n) => {
                                if code < 256 {
                                    if let Some(t) = glyph_text(&n) {
                                        enc[code] = Some(t);
                                    }
                                }
                                code += 1;
                            }
                            _ => {}
                        }
                    }
                }
            }
            _ => {}
        }
        f.enc = enc;
        let first = d.get("FirstChar").map(|x| doc.resolve(x)).and_then(|x| x.int()).unwrap_or(0).max(0) as u32;
        // Type 3 widths are in glyph space: its matrix makes them text space.
        let scale = if subtype == "Type3" { floats(doc, d.get("FontMatrix")).first().copied().unwrap_or(0.001) * 1000.0 } else { 1.0 };
        for (k, w) in floats(doc, d.get("Widths")).iter().enumerate().take(256) {
            f.widths.insert(first + k as u32, w * scale);
        }
        let desc = d.get("FontDescriptor").map(|x| doc.resolve(x));
        let missing = desc.as_ref().and_then(|x| x.dict()).and_then(|dd| dd.get("MissingWidth")).map(|x| doc.resolve(x)).and_then(|x| x.num());
        family_hint = family_of(desc);
        let mono = base.to_lowercase().contains("courier");
        f.dw = missing.unwrap_or(if mono { 600.0 } else { 520.0 });
        if f.widths.is_empty() && !mono {
            // A standard font without widths: a reasonable average, a narrower space.
            f.widths.insert(32, 278.0);
        }
    }
    if let Some(Obj::Stream(s)) = d.get("ToUnicode").map(|x| doc.resolve(x)) {
        if let Some(data) = doc.decoded(&s) {
            let mut ranges = Vec::new();
            read_cmap(&data, &mut ranges, &mut f.uni);
            if f.composite && !ranges.is_empty() && !matches!(d.get("Encoding").map(|e| doc.resolve(e)), Some(Obj::Stream(_))) {
                f.ranges = ranges;
            }
        }
    }
    let (family, bold, italic) = font_style(&f.base, family_hint);
    f.family = family;
    f.bold = bold;
    f.italic = italic;
    f
}

/// A PDF text string (UTF-16 with its mark, UTF-8 with its mark, else PDFDocEncoding read as
/// Windows Latin).
fn pdf_text(b: &[u8]) -> String {
    if b.len() >= 2 && b[0] == 0xFE && b[1] == 0xFF {
        return utf16_text(&b[2..]);
    }
    if b.starts_with(&[0xEF, 0xBB, 0xBF]) {
        return String::from_utf8_lossy(&b[3..]).to_string();
    }
    b.iter().map(|c| win_ansi(*c).unwrap_or(*c as char)).collect()
}

// ============================================================================================
// Painting a page
// ============================================================================================

/// What paints a fill or a stroke now.
#[derive(Clone, Debug)]
enum Ink {
    Color([f32; 3]),
    Pattern(Paint),
}

#[derive(Clone)]
struct GState {
    /// User space → page (top-left origin, y down).
    ctm: Affine,
    fill_cs: Rc<Cs>,
    stroke_cs: Rc<Cs>,
    fill: Ink,
    stroke: Ink,
    lw: f64,
    cap: u8,
    join: u8,
    miter: f64,
    dash: Vec<f64>,
    phase: f64,
    ca: f32,
    sca: f32,
    blend: Rc<str>,
    smask: bool,
    clip: Option<Rc<BezPath>>,
    font: Option<Rc<Font>>,
    tfs: f64,
    tc: f64,
    tw: f64,
    th: f64,
    tl: f64,
    rise: f64,
    tr: i64,
    /// The opacity of the transparency groups it's inside.
    group: f32,
}

impl GState {
    fn new(ctm: Affine) -> GState {
        GState {
            ctm,
            fill_cs: Rc::new(Cs::Gray),
            stroke_cs: Rc::new(Cs::Gray),
            fill: Ink::Color([0.0; 3]),
            stroke: Ink::Color([0.0; 3]),
            lw: 1.0,
            cap: 0,
            join: 0,
            miter: 10.0,
            dash: vec![],
            phase: 0.0,
            ca: 1.0,
            sca: 1.0,
            blend: Rc::from("Normal"),
            smask: false,
            clip: None,
            font: None,
            tfs: 12.0,
            tc: 0.0,
            tw: 0.0,
            th: 1.0,
            tl: 0.0,
            rise: 0.0,
            tr: 0,
            group: 1.0,
        }
    }
    fn scale(&self) -> f64 {
        self.ctm.determinant().abs().sqrt()
    }
}

/// An axis-aligned rectangle path's rectangle.
fn as_rect(p: &BezPath) -> Option<Rect> {
    let mut pts = Vec::new();
    for el in p.elements() {
        match el {
            PathEl::MoveTo(q) | PathEl::LineTo(q) => pts.push(*q),
            PathEl::ClosePath => {}
            _ => return None,
        }
    }
    if pts.len() == 5 && pts[0].distance(pts[4]) < 1e-6 {
        pts.pop();
    }
    if pts.len() != 4 {
        return None;
    }
    let axis = |a: Point, b: Point| (a.x - b.x).abs() < 1e-6 || (a.y - b.y).abs() < 1e-6;
    (0..4).all(|i| axis(pts[i], pts[(i + 1) % 4])).then(|| pts.iter().fold(Rect::from_points(pts[0], pts[0]), |r, p| r.union_pt(*p)))
}

/// A new clip inside the one there was (see the module notes).
fn combine_clip(old: Option<&BezPath>, new: BezPath) -> BezPath {
    let Some(old) = old else { return new };
    match (as_rect(old), as_rect(&new)) {
        (Some(a), Some(b)) => {
            let r = a.intersect(b);
            let r = if r.width() > 0.0 && r.height() > 0.0 { r } else { Rect::new(r.x0, r.y0, r.x0, r.y0) };
            r.to_path(0.1)
        }
        (_, Some(b)) => {
            let ob = old.bounding_box();
            if b.contains(Point::new(ob.x0, ob.y0)) && b.contains(Point::new(ob.x1, ob.y1)) {
                old.clone()
            } else {
                new
            }
        }
        _ => new,
    }
}

struct Run<'d, 'a> {
    doc: &'d Doc<'a>,
    page: PdfPage,
    off: Rc<HashSet<u32>>,
    ops: usize,
    /// A text run that may go on: the run, its start and its end (page).
    pending: Option<(TextItem, Point, Point)>,
    fonts: HashMap<u32, Rc<Font>>,
    area: BezPath,
}

impl<'d, 'a> Run<'d, 'a> {
    fn full(&mut self) -> bool {
        if self.page.items.len() >= MAX_ITEMS {
            self.page.truncated = true;
            return true;
        }
        false
    }

    fn push(&mut self, it: Item) {
        if !matches!(it, Item::Text(_)) {
            self.flush_text();
        }
        if self.full() {
            return;
        }
        self.page.items.push(it);
    }

    fn flush_text(&mut self) {
        if let Some((t, _, _)) = self.pending.take() {
            if !t.text.trim().is_empty() && !self.full() {
                self.page.items.push(Item::Text(t));
            }
        }
    }

    fn layer_index(&mut self, name: String, visible: bool) -> usize {
        match self.page.layers.iter().position(|l| *l == name) {
            Some(i) => i,
            None => {
                self.page.layers.push(name);
                self.page.layer_visible.push(visible);
                self.page.layers.len() - 1
            }
        }
    }

    /// The layer an optional-content entry names (an OCG, a membership dictionary's first
    /// group, or Illustrator's layer properties with their title).
    fn oc_layer(&mut self, o: &Obj, depth: usize) -> Option<usize> {
        if depth > 4 {
            return None;
        }
        let num = if let Obj::Ref(n, _) = o { Some(*n) } else { None };
        let (name, title, shown, first) = {
            let r = self.doc.resolve(o);
            let d = r.dict()?;
            let text = |k: &str| d.get(k).map(|o| self.doc.resolve(o)).and_then(|o| o.bytes().map(pdf_text));
            let shown = d.get("Visible").map(|v| self.doc.resolve(v)).and_then(|v| v.boolean()).unwrap_or(true);
            let first = d.get("OCGs").map(|g| match self.doc.resolve(g) {
                Obj::Array(a) => a.first().cloned().unwrap_or(Obj::Null),
                _ => g.clone(),
            });
            (text("Name"), text("Title"), shown, first)
        };
        if let Some(name) = name {
            let on = num.is_none_or(|n| !self.off.contains(&n));
            return Some(self.layer_index(name, on));
        }
        if let Some(t) = title {
            return Some(self.layer_index(t, shown));
        }
        match first {
            Some(Obj::Null) | None => None,
            Some(f) => self.oc_layer(&f, depth + 1),
        }
    }

    fn font(&mut self, res: &Dict, name: &str) -> Option<Rc<Font>> {
        let fonts = self.doc.resolve(res.get("Font")?);
        let o = fonts.dict()?.get(name)?.clone();
        if let Obj::Ref(n, _) = o {
            if let Some(f) = self.fonts.get(&n) {
                return Some(f.clone());
            }
            let f = Rc::new(load_font(self.doc, &o));
            if self.fonts.len() < 4096 {
                self.fonts.insert(n, f.clone());
            }
            return Some(f);
        }
        Some(Rc::new(load_font(self.doc, &o)))
    }

    fn ink_color(ink: &Ink) -> [f32; 4] {
        match ink {
            Ink::Color(c) => [c[0], c[1], c[2], 1.0],
            Ink::Pattern(Paint::Color(c)) => *c,
            Ink::Pattern(Paint::Axial { stops, .. } | Paint::Radial { stops, .. }) => stops.first().map(|s| s.1).unwrap_or([0.5, 0.5, 0.5, 1.0]),
        }
    }
    fn paint_of(ink: &Ink) -> Paint {
        match ink {
            Ink::Color(c) => Paint::Color([c[0], c[1], c[2], 1.0]),
            Ink::Pattern(p) => p.clone(),
        }
    }

    /// A shading's paint (`m`: shading space → page).
    fn shading(&self, o: &Obj, m: Affine) -> Option<Paint> {
        let sh = self.doc.resolve(o);
        let d = sh.dict()?;
        let kind = d.get("ShadingType").map(|t| self.doc.resolve(t)).and_then(|t| t.int())?;
        let cs = d.get("ColorSpace").and_then(|c| load_cs(self.doc, c, &Dict::default(), 0)).unwrap_or(Cs::Rgb);
        let func = d.get("Function").and_then(|f| load_func(self.doc, f, 0));
        let dom = floats(self.doc, d.get("Domain"));
        let (t0, t1) = (dom.first().copied().unwrap_or(0.0), dom.get(1).copied().unwrap_or(1.0));
        let colour = |t: f64| -> [f32; 4] {
            let c = match &func {
                Some(f) => f.eval(&[t]),
                None => vec![t],
            };
            let [r, g, b] = cs.rgb(&c);
            [r, g, b, 1.0]
        };
        let stops = || -> Vec<(f32, [f32; 4])> {
            let n = 16;
            let mut v: Vec<(f32, [f32; 4])> = (0..=n).map(|i| (i as f32 / n as f32, colour(t0 + (t1 - t0) * i as f64 / n as f64))).collect();
            // Stops between two of the same colour say nothing.
            let mut k = 1;
            while k + 1 < v.len() {
                if v[k - 1].1 == v[k].1 && v[k].1 == v[k + 1].1 {
                    v.remove(k);
                } else {
                    k += 1;
                }
            }
            v
        };
        let c = floats(self.doc, d.get("Coords"));
        match kind {
            2 if c.len() >= 4 => Some(Paint::Axial { from: m * Point::new(c[0], c[1]), to: m * Point::new(c[2], c[3]), stops: stops() }),
            3 if c.len() >= 6 => {
                let s = m.determinant().abs().sqrt();
                Some(Paint::Radial { c0: m * Point::new(c[0], c[1]), r0: c[2] * s, c1: m * Point::new(c[3], c[4]), r1: c[5] * s, stops: stops() })
            }
            _ => {
                // Function-based and mesh shadings: their middle colour (or their background).
                let bg = floats(self.doc, d.get("Background"));
                let col = if func.is_some() {
                    colour((t0 + t1) / 2.0)
                } else if !bg.is_empty() {
                    let [r, g, b] = cs.rgb(&bg);
                    [r, g, b, 1.0]
                } else {
                    [0.5, 0.5, 0.5, 1.0]
                };
                Some(Paint::Color(col))
            }
        }
    }

    /// A pattern colour: a shading pattern's gradient, a tiling pattern's flat colour.
    fn pattern(&self, res: &Dict, name: &str, comps: &[f64], under: Option<&Cs>, base: Affine) -> Ink {
        let pats = res.get("Pattern").map(|p| self.doc.resolve(p));
        let Some(p) = pats.as_ref().and_then(|p| p.dict()).and_then(|p| p.get(name)).map(|p| self.doc.resolve(p)) else { return Ink::Color([0.5; 3]) };
        let Some(pd) = p.dict() else { return Ink::Color([0.5; 3]) };
        let m = base * matrix_of(self.doc, pd.get("Matrix")).unwrap_or(Affine::IDENTITY);
        match pd.get("PatternType").map(|t| self.doc.resolve(t)).and_then(|t| t.int()) {
            Some(2) => match pd.get("Shading").and_then(|s| self.shading(s, m)) {
                Some(paint) => Ink::Pattern(paint),
                None => Ink::Color([0.5; 3]),
            },
            _ => {
                // Uncoloured tiles take the colour given with the pattern.
                let uncoloured = pd.get("PaintType").map(|t| self.doc.resolve(t)).and_then(|t| t.int()) == Some(2);
                match (uncoloured, under) {
                    (true, Some(cs)) => Ink::Color(cs.rgb(comps)),
                    _ => Ink::Color([0.6; 3]),
                }
            }
        }
    }

    fn path_item(&mut self, gs: &GState, path: &BezPath, fill: bool, stroke: bool, eo: bool, layer: Option<usize>) {
        if path.elements().len() < 2 {
            return;
        }
        let s = gs.scale();
        let lw = if gs.lw <= 0.0 { HAIRLINE } else { gs.lw * s };
        let st = stroke.then(|| StrokeInfo { paint: Self::paint_of(&gs.stroke), width: lw, cap: gs.cap, join: gs.join, miter: gs.miter, dash: gs.dash.iter().map(|d| d * s).collect(), dash_phase: gs.phase * s });
        let it = PathItem {
            path: path.clone(),
            fill: fill.then(|| Self::paint_of(&gs.fill)),
            even_odd: eo,
            stroke: st,
            fill_alpha: gs.ca * gs.group,
            stroke_alpha: gs.sca * gs.group,
            blend: gs.blend.to_string(),
            layer,
            clip: gs.clip.as_ref().map(|c| (**c).clone()),
            soft_mask: gs.smask,
        };
        self.push(Item::Path(it));
    }

    fn ext_gstate(&mut self, gs: &mut GState, d: &Dict) {
        let r = |k: &str| d.get(k).map(|o| self.doc.resolve(o));
        if let Some(v) = r("LW").and_then(|v| v.num()) {
            gs.lw = v.abs();
        }
        if let Some(v) = r("LC").and_then(|v| v.int()) {
            gs.cap = v.clamp(0, 2) as u8;
        }
        if let Some(v) = r("LJ").and_then(|v| v.int()) {
            gs.join = v.clamp(0, 2) as u8;
        }
        if let Some(v) = r("ML").and_then(|v| v.num()) {
            gs.miter = v;
        }
        if let Some(Obj::Array(a)) = r("D") {
            gs.dash = a.first().map(|x| floats(self.doc, Some(x))).unwrap_or_default();
            gs.phase = a.get(1).map(|x| self.doc.resolve(x)).and_then(|x| x.num()).unwrap_or(0.0);
        }
        if let Some(v) = r("ca").and_then(|v| v.num()) {
            gs.ca = v.clamp(0.0, 1.0) as f32;
        }
        if let Some(v) = r("CA").and_then(|v| v.num()) {
            gs.sca = v.clamp(0.0, 1.0) as f32;
        }
        match r("BM") {
            Some(Obj::Name(n)) => gs.blend = n.clone(),
            Some(Obj::Array(a)) => {
                if let Some(n) = a.first().map(|x| self.doc.resolve(x)).and_then(|x| x.name().map(Rc::<str>::from)) {
                    gs.blend = n;
                }
            }
            _ => {}
        }
        if let Some(sm) = r("SMask") {
            gs.smask = !matches!(&sm, Obj::Name(n) if &**n == "None");
        }
        let font = r("Font");
        if let Some(Obj::Array(a)) = font {
            if let (Some(f), Some(size)) = (a.first().cloned(), a.get(1).map(|x| self.doc.resolve(x)).and_then(|x| x.num())) {
                let ft = match &f {
                    Obj::Ref(n, _) => match self.fonts.get(n) {
                        Some(x) => x.clone(),
                        None => {
                            let x = Rc::new(load_font(self.doc, &f));
                            self.fonts.insert(*n, x.clone());
                            x
                        }
                    },
                    _ => Rc::new(load_font(self.doc, &f)),
                };
                gs.font = Some(ft);
                gs.tfs = size;
            }
        }
    }

    /// A string shown with the current font: a text run (joined to the one before when it goes
    /// on along the same line).
    fn show(&mut self, gs: &GState, tm: &mut Affine, s: &[u8], layer: Option<usize>) {
        let Some(font) = gs.font.clone() else { return };
        let codes = font.codes(s);
        let start_m = gs.ctm * *tm * Affine::translate((0.0, gs.rise));
        let origin = start_m * Point::ZERO;
        let mut text = String::new();
        let mut tx_total = 0.0;
        for (code, len) in &codes {
            let w = font.width(*code) / 1000.0;
            let space = if *len == 1 && *code == 32 { gs.tw } else { 0.0 };
            tx_total += (w * gs.tfs + gs.tc + space) * gs.th;
            text.push_str(&font.text(*code));
        }
        *tm = *tm * Affine::translate((tx_total, 0.0));
        let end = gs.ctm * *tm * Affine::translate((0.0, gs.rise)) * Point::ZERO;
        if gs.tr == 3 || gs.tr == 7 || text.is_empty() || !origin.is_finite() || !end.is_finite() {
            return;
        }
        // Run space: the baseline from the origin, y down, one unit a point at `size`.
        let up = lin(start_m, Vec2::new(0.0, 1.0));
        let size = (gs.tfs.abs() * up.hypot()).max(1e-6);
        let xf = start_m * Affine::new([gs.tfs * gs.th / size, 0.0, 0.0, -gs.tfs / size, 0.0, 0.0]);
        let stroked = gs.tr == 1 || gs.tr == 5;
        let fill = Self::paint_of(if stroked { &gs.stroke } else { &gs.fill });
        let alpha = if stroked { gs.sca } else { gs.ca } * gs.group;
        let adv = origin.distance(end);
        if let Some((prev, start, prev_end)) = self.pending.as_mut() {
            let dir = lin(prev.xf, Vec2::new(1.0, 0.0));
            let len = dir.hypot();
            if len > 1e-9 && prev.font_raw == font.raw && (prev.size - size).abs() < size * 0.02 && prev.fill == fill && prev.alpha == alpha && prev.layer == layer {
                let u = dir / len;
                let n = Vec2::new(-u.y, u.x);
                let d = origin - *prev_end;
                let (along, across) = (d.dot(u), d.dot(n));
                if across.abs() <= size * 0.15 && along > -size * 0.5 && along < size * 0.35 {
                    if along > size * 0.15 && !prev.text.ends_with(' ') && !text.starts_with(' ') {
                        prev.text.push(' ');
                    }
                    prev.text.push_str(&text);
                    *prev_end = end;
                    prev.advance = (end - *start).dot(u).max(prev.advance);
                    return;
                }
            }
        }
        self.flush_text();
        let item = TextItem {
            text,
            font: font.base.clone(),
            size,
            xf,
            fill,
            alpha,
            layer,
            advance: adv,
            font_raw: font.raw.clone(),
            family: font.family.clone(),
            bold: font.bold,
            italic: font.italic,
            blend: gs.blend.to_string(),
            clip: gs.clip.as_ref().map(|c| (**c).clone()),
            soft_mask: gs.smask,
        };
        self.pending = Some((item, origin, end));
    }

    /// A mask image's coverage (a soft mask's grey values, or a stencil's: 255 where it paints).
    fn mask_of(&self, o: &Obj, stencil: bool) -> Option<(Vec<u8>, usize, usize)> {
        let Obj::Stream(s) = self.doc.resolve(o) else { return None };
        let sd = &s.dict;
        let mw = sd.get("Width").map(|v| self.doc.resolve(v)).and_then(|v| v.int())?.max(0) as usize;
        let mh = sd.get("Height").map(|v| self.doc.resolve(v)).and_then(|v| v.int())?.max(0) as usize;
        if mw == 0 || mh == 0 || (mw as u64) * (mh as u64) > MAX_PIXELS {
            return None;
        }
        let (md, codec) = decode_data(self.doc, sd, &s.raw, false)?;
        let mut out = vec![0u8; mw * mh];
        match codec {
            Some(Codec::Dct) => {
                let img = image::load_from_memory_with_format(&md, image::ImageFormat::Jpeg).ok()?.to_luma8();
                for (i, p) in img.pixels().enumerate().take(out.len()) {
                    out[i] = p.0[0];
                }
            }
            Some(Codec::Other) => return None,
            None => {
                let mbpc = if stencil { 1 } else { sd.get("BitsPerComponent").map(|v| self.doc.resolve(v)).and_then(|v| v.int()).unwrap_or(8).clamp(1, 16) as usize };
                let row = (mw * mbpc).div_ceil(8);
                let inv = floats(self.doc, sd.get("Decode")).first().copied().unwrap_or(0.0) > 0.5;
                for y in 0..mh {
                    for x in 0..mw {
                        let v = if mbpc >= 8 {
                            md.get(y * row + x * mbpc / 8).copied().unwrap_or(0) as u32
                        } else {
                            let bit = x * mbpc;
                            let byte = md.get(y * row + bit / 8).copied().unwrap_or(0) as u32;
                            ((byte >> (8 - mbpc - bit % 8)) & ((1 << mbpc) - 1)) * 255 / ((1 << mbpc) - 1)
                        };
                        let v = v.min(255) as u8;
                        out[y * mw + x] = if stencil {
                            // A stencil: 0 paints (1 with an inverted decode).
                            if (v == 0) != inv {
                                255
                            } else {
                                0
                            }
                        } else if inv {
                            255 - v
                        } else {
                            v
                        };
                    }
                }
            }
        }
        Some((out, mw, mh))
    }

    /// An image (an XObject or inline) painted with the current transform.
    #[allow(clippy::too_many_arguments)]
    fn image(&mut self, gs: &GState, d: &Dict, raw: &[u8], inline: bool, res: &Dict, layer: Option<usize>) {
        let get = |a: &str, b: &str| d.get(a).or_else(|| if inline { d.get(b) } else { None }).map(|o| self.doc.resolve(o));
        let w = get("Width", "W").and_then(|v| v.int()).unwrap_or(0);
        let h = get("Height", "H").and_then(|v| v.int()).unwrap_or(0);
        if w <= 0 || h <= 0 || (w as u64) * (h as u64) > MAX_PIXELS {
            return;
        }
        let (w, h) = (w as usize, h as usize);
        let mask = get("ImageMask", "IM").and_then(|v| v.boolean()).unwrap_or(false);
        let bpc = if mask { 1 } else { get("BitsPerComponent", "BPC").and_then(|v| v.int()).unwrap_or(8).clamp(1, 16) as usize };
        let Some((data, codec)) = decode_data(self.doc, d, raw, inline) else { return };
        let decode = get("Decode", "D").map(|v| floats(self.doc, Some(&v))).unwrap_or_default();
        let cs_obj = get("ColorSpace", "CS");
        let key = get("Mask", "Mask");
        let mut rgba = vec![0u8; w * h * 4];
        match codec {
            Some(Codec::Dct) => {
                let Ok(img) = image::load_from_memory_with_format(&data, image::ImageFormat::Jpeg) else { return };
                let img = img.to_rgba8();
                let (iw, ih) = (img.width() as usize, img.height() as usize);
                if iw == 0 || ih == 0 {
                    return;
                }
                if iw == w && ih == h {
                    rgba = img.into_raw();
                } else {
                    for y in 0..h {
                        for x in 0..w {
                            let p = img.get_pixel((x * iw / w) as u32, (y * ih / h) as u32).0;
                            rgba[(y * w + x) * 4..(y * w + x) * 4 + 4].copy_from_slice(&p);
                        }
                    }
                }
                // An inverted decode (Adobe's CMYK JPEGs are read already).
                if decode.len() >= 2 && decode[0] > decode[1] {
                    for px in rgba.chunks_mut(4) {
                        for c in &mut px[..3] {
                            *c = 255 - *c;
                        }
                    }
                }
            }
            Some(Codec::Other) => return,
            None => {
                let cs = if mask { Cs::Gray } else { cs_obj.as_ref().and_then(|c| load_cs(self.doc, c, res, 0)).unwrap_or(Cs::Gray) };
                let n = if mask { 1 } else { cs.n() };
                let row = (w * n * bpc).div_ceil(8);
                if data.len() < row {
                    return;
                }
                let maxv = ((1u32 << bpc.min(16)) - 1).max(1) as f64;
                let indexed = matches!(cs, Cs::Indexed(..));
                let dec = |k: usize, v: u32| -> f64 {
                    let (d0, d1) = match (decode.get(2 * k), decode.get(2 * k + 1)) {
                        (Some(a), Some(b)) => (*a, *b),
                        _ if indexed => (0.0, maxv),
                        _ => (0.0, 1.0),
                    };
                    d0 + v as f64 * (d1 - d0) / maxv
                };
                let fill = Self::ink_color(&gs.fill);
                // Single-channel pictures: each value's colour worked out once.
                let lut: Option<Vec<[f32; 3]>> = (n == 1 && bpc <= 8 && !mask).then(|| (0..=maxv as u32).map(|v| cs.rgb(&[dec(0, v)])).collect());
                let plain_rgb = bpc == 8 && decode.is_empty() && matches!(cs, Cs::Rgb);
                let mut comps = vec![0.0f64; n];
                for y in 0..h {
                    let line = &data[(y * row).min(data.len())..((y + 1) * row).min(data.len())];
                    let sample = |i: usize| -> u32 {
                        match bpc {
                            8 => line.get(i).copied().unwrap_or(0) as u32,
                            16 => line.get(2 * i).copied().unwrap_or(0) as u32,
                            _ => {
                                let bit = i * bpc;
                                let byte = line.get(bit / 8).copied().unwrap_or(0) as u32;
                                (byte >> (8 - bpc - bit % 8)) & ((1 << bpc) - 1)
                            }
                        }
                    };
                    let sv = |i: usize| if bpc == 16 { sample(i) * 257 } else { sample(i) };
                    for x in 0..w {
                        let o = (y * w + x) * 4;
                        if mask {
                            let v = sample(x);
                            let paint = if decode.first().copied().unwrap_or(0.0) > 0.5 { v == 1 } else { v == 0 };
                            rgba[o..o + 4].copy_from_slice(&[(fill[0] * 255.0) as u8, (fill[1] * 255.0) as u8, (fill[2] * 255.0) as u8, if paint { 255 } else { 0 }]);
                            continue;
                        }
                        let rgb = if let Some(l) = &lut {
                            l[(sample(x) as usize).min(l.len() - 1)]
                        } else if plain_rgb {
                            [line.get(3 * x).copied().unwrap_or(0) as f32 / 255.0, line.get(3 * x + 1).copied().unwrap_or(0) as f32 / 255.0, line.get(3 * x + 2).copied().unwrap_or(0) as f32 / 255.0]
                        } else {
                            for (k, c) in comps.iter_mut().enumerate() {
                                *c = if bpc == 16 { dec(k, sv(x * n + k)) * maxv / 65535.0 } else { dec(k, sample(x * n + k)) };
                            }
                            cs.rgb(&comps)
                        };
                        rgba[o..o + 4].copy_from_slice(&[(rgb[0] * 255.0).round() as u8, (rgb[1] * 255.0).round() as u8, (rgb[2] * 255.0).round() as u8, 255]);
                    }
                }
                // Colour-key masking: samples in the ranges aren't painted.
                if let Some(Obj::Array(ranges)) = &key {
                    let r: Vec<i64> = ranges.iter().filter_map(|x| self.doc.resolve(x).int()).collect();
                    if r.len() >= 2 * n && bpc <= 8 {
                        for y in 0..h {
                            let line = &data[(y * row).min(data.len())..((y + 1) * row).min(data.len())];
                            for x in 0..w {
                                let inside = (0..n).all(|k| {
                                    let i = x * n + k;
                                    let v = if bpc == 8 {
                                        line.get(i).copied().unwrap_or(0) as i64
                                    } else {
                                        let bit = i * bpc;
                                        let byte = line.get(bit / 8).copied().unwrap_or(0) as i64;
                                        (byte >> (8 - bpc - bit % 8)) & ((1 << bpc) - 1)
                                    };
                                    v >= r[2 * k] && v <= r[2 * k + 1]
                                });
                                if inside {
                                    rgba[(y * w + x) * 4 + 3] = 0;
                                }
                            }
                        }
                    }
                }
            }
        }
        // Soft masks and stencil masks: the picture's transparency.
        let smask = if inline { None } else { d.get("SMask").and_then(|o| self.mask_of(o, false)) };
        let stencil = match &key {
            Some(Obj::Stream(_)) if !inline => d.get("Mask").and_then(|o| self.mask_of(o, true)),
            _ => None,
        };
        for (a, mw, mh) in [smask, stencil].into_iter().flatten() {
            for y in 0..h {
                for x in 0..w {
                    let v = a[(y * mh / h).min(mh - 1) * mw + (x * mw / w).min(mw - 1)];
                    let o = (y * w + x) * 4 + 3;
                    rgba[o] = ((rgba[o] as u32 * v as u32) / 255) as u8;
                }
            }
        }
        let xf = gs.ctm * Affine::new([1.0, 0.0, 0.0, -1.0, 0.0, 1.0]);
        let it = ImageItem { rgba, w: w as u32, h: h as u32, xf, alpha: gs.ca * gs.group, blend: gs.blend.to_string(), layer, clip: gs.clip.as_ref().map(|c| (**c).clone()), soft_mask: gs.smask };
        self.push(Item::Image(it));
    }

    /// Interprets a content stream (`base`: the transform pattern space is relative to).
    fn run(&mut self, data: &[u8], res: &Dict, gs: &mut GState, depth: usize, base: Affine, layer_base: Option<usize>) {
        if depth > MAX_FORM_DEPTH {
            return;
        }
        let mut lx = Lexer::new(data, 0);
        let mut args: Vec<Obj> = Vec::new();
        let mut stack: Vec<GState> = Vec::new();
        let mut marked: Vec<Option<usize>> = Vec::new();
        let mut path = BezPath::new();
        let mut cur = Point::ZERO;
        let mut start = Point::ZERO;
        let mut pending_clip = false;
        let mut tm = Affine::IDENTITY;
        let mut tlm = Affine::IDENTITY;
        let num = |args: &[Obj], i: usize| args.get(i).and_then(|o| o.num()).unwrap_or(0.0);
        loop {
            self.ops += 1;
            if self.ops > MAX_OPS || self.full() {
                self.page.truncated = true;
                return;
            }
            let t = lx.next();
            let op: &[u8] = match t {
                Tok::Eof => break,
                Tok::Kw(k) => k,
                t => {
                    let v = lx.value(t, false, 0);
                    if args.len() < 64 {
                        args.push(v);
                    }
                    continue;
                }
            };
            let layer = marked.iter().rev().flatten().next().copied().or(layer_base);
            let m = gs.ctm;
            let n = |i: usize| num(&args, i);
            match op {
                b"q" => {
                    if stack.len() < 256 {
                        stack.push(gs.clone());
                    }
                }
                b"Q" => {
                    if let Some(g) = stack.pop() {
                        *gs = g;
                    }
                }
                b"cm" => {
                    let a = Affine::new([n(0), n(1), n(2), n(3), n(4), n(5)]);
                    if args.len() >= 6 && a.is_finite() {
                        gs.ctm = gs.ctm * a;
                    }
                }
                b"m" => {
                    cur = m * Point::new(n(0), n(1));
                    start = cur;
                    path.move_to(cur);
                }
                b"l" => {
                    cur = m * Point::new(n(0), n(1));
                    if path.elements().is_empty() {
                        path.move_to(cur);
                        start = cur;
                    } else {
                        path.line_to(cur);
                    }
                }
                b"c" => {
                    let (a, b, c) = (m * Point::new(n(0), n(1)), m * Point::new(n(2), n(3)), m * Point::new(n(4), n(5)));
                    if !path.elements().is_empty() {
                        path.curve_to(a, b, c);
                    }
                    cur = c;
                }
                b"v" => {
                    let (b, c) = (m * Point::new(n(0), n(1)), m * Point::new(n(2), n(3)));
                    if !path.elements().is_empty() {
                        path.curve_to(cur, b, c);
                    }
                    cur = c;
                }
                b"y" => {
                    let (a, c) = (m * Point::new(n(0), n(1)), m * Point::new(n(2), n(3)));
                    if !path.elements().is_empty() {
                        path.curve_to(a, c, c);
                    }
                    cur = c;
                }
                b"h" => {
                    if !path.elements().is_empty() {
                        path.close_path();
                        cur = start;
                    }
                }
                b"re" => {
                    let (x, y, w, h) = (n(0), n(1), n(2), n(3));
                    let p0 = m * Point::new(x, y);
                    path.move_to(p0);
                    path.line_to(m * Point::new(x + w, y));
                    path.line_to(m * Point::new(x + w, y + h));
                    path.line_to(m * Point::new(x, y + h));
                    path.close_path();
                    cur = p0;
                    start = p0;
                }
                b"S" | b"s" | b"f" | b"F" | b"f*" | b"B" | b"B*" | b"b" | b"b*" | b"n" => {
                    if matches!(op, b"s" | b"b" | b"b*") && !path.elements().is_empty() {
                        path.close_path();
                    }
                    let fill = matches!(op, b"f" | b"F" | b"f*" | b"B" | b"B*" | b"b" | b"b*");
                    let stroke = matches!(op, b"S" | b"s" | b"B" | b"B*" | b"b" | b"b*");
                    let eo = matches!(op, b"f*" | b"B*" | b"b*");
                    if fill || stroke {
                        self.path_item(gs, &path, fill, stroke, eo, layer);
                    }
                    if pending_clip && !path.elements().is_empty() {
                        gs.clip = Some(Rc::new(combine_clip(gs.clip.as_deref(), path.clone())));
                    }
                    pending_clip = false;
                    path = BezPath::new();
                }
                b"W" | b"W*" => pending_clip = true,
                b"w" => gs.lw = n(0).abs(),
                b"J" => gs.cap = n(0).clamp(0.0, 2.0) as u8,
                b"j" => gs.join = n(0).clamp(0.0, 2.0) as u8,
                b"M" => gs.miter = n(0),
                b"d" => {
                    gs.dash = args.first().map(|a| floats(self.doc, Some(a))).unwrap_or_default();
                    gs.phase = n(1);
                }
                b"gs" => {
                    if let Some(name) = args.first().and_then(|a| a.name()) {
                        let ext = res.get("ExtGState").map(|e| self.doc.resolve(e)).and_then(|e| e.dict().and_then(|d| d.get(name).cloned())).map(|e| self.doc.resolve(&e));
                        if let Some(d) = ext.as_ref().and_then(|e| e.dict()) {
                            let d = d.clone();
                            self.ext_gstate(gs, &d);
                        }
                    }
                }
                b"g" | b"G" | b"rg" | b"RG" | b"k" | b"K" => {
                    let (cs, k) = match op {
                        b"g" | b"G" => (Cs::Gray, 1),
                        b"rg" | b"RG" => (Cs::Rgb, 3),
                        _ => (Cs::Cmyk, 4),
                    };
                    let comps: Vec<f64> = (0..k).map(n).collect();
                    let ink = Ink::Color(cs.rgb(&comps));
                    if op[0].is_ascii_lowercase() {
                        gs.fill_cs = Rc::new(cs);
                        gs.fill = ink;
                    } else {
                        gs.stroke_cs = Rc::new(cs);
                        gs.stroke = ink;
                    }
                }
                b"cs" | b"CS" => {
                    let cs = args.first().and_then(|a| load_cs(self.doc, a, res, 0)).unwrap_or(Cs::Gray);
                    let ink = if matches!(cs, Cs::Pattern(_)) { Ink::Color([0.5; 3]) } else { Ink::Color(cs.rgb(&cs.initial())) };
                    if op == b"cs" {
                        gs.fill_cs = Rc::new(cs);
                        gs.fill = ink;
                    } else {
                        gs.stroke_cs = Rc::new(cs);
                        gs.stroke = ink;
                    }
                }
                b"sc" | b"scn" | b"SC" | b"SCN" => {
                    let fill = op[0] == b's';
                    let cs = if fill { gs.fill_cs.clone() } else { gs.stroke_cs.clone() };
                    let comps: Vec<f64> = args.iter().filter_map(|a| a.num()).collect();
                    let ink = match (&*cs, args.last().and_then(|a| a.name())) {
                        (Cs::Pattern(under), Some(name)) => self.pattern(res, name, &comps, under.as_deref(), base),
                        (Cs::Pattern(_), None) => Ink::Color([0.5; 3]),
                        (cs, _) => Ink::Color(cs.rgb(&comps)),
                    };
                    if fill {
                        gs.fill = ink;
                    } else {
                        gs.stroke = ink;
                    }
                }
                b"sh" => {
                    if let Some(name) = args.first().and_then(|a| a.name()) {
                        let sh = res.get("Shading").map(|s| self.doc.resolve(s)).and_then(|s| s.dict().and_then(|d| d.get(name).cloned()));
                        if let Some(paint) = sh.and_then(|s| self.shading(&s, gs.ctm)) {
                            let area = gs.clip.as_ref().map(|c| (**c).clone()).unwrap_or_else(|| self.area.clone());
                            let mut g = gs.clone();
                            g.fill = Ink::Pattern(paint);
                            self.path_item(&g, &area, true, false, false, layer);
                        }
                    }
                }
                b"Do" => {
                    let name = args.first().and_then(|a| a.name()).map(str::to_string);
                    let xo = name.and_then(|name| res.get("XObject").map(|x| self.doc.resolve(x)).and_then(|x| x.dict().and_then(|d| d.get(&name).cloned())));
                    if let Some(Obj::Stream(s)) = xo.as_ref().map(|x| self.doc.resolve(x)) {
                        match s.dict.get("Subtype").and_then(|t| t.name()) {
                            Some("Image") => self.image(gs, &s.dict, &s.raw, false, res, layer),
                            Some("Form") => {
                                if let Some(content) = self.doc.decoded(&s) {
                                    let fres = match s.dict.get("Resources").map(|r| self.doc.resolve(r)) {
                                        Some(Obj::Dict(d)) => d,
                                        _ => Rc::new(res.clone()),
                                    };
                                    let mut g = gs.clone();
                                    if let Some(fm) = matrix_of(self.doc, s.dict.get("Matrix")) {
                                        g.ctm = g.ctm * fm;
                                    }
                                    if let Some(bb) = s.dict.get("BBox").and_then(|b| rect_of(self.doc, b)) {
                                        let mut p = bb.to_path(0.1);
                                        p.apply_affine(g.ctm);
                                        g.clip = Some(Rc::new(combine_clip(g.clip.as_deref(), p)));
                                    }
                                    // A transparency group: its opacity passes to what's inside.
                                    if s.dict.get("Group").is_some() {
                                        g.group *= g.ca;
                                        g.ca = 1.0;
                                        g.sca = 1.0;
                                    }
                                    let oc = s.dict.get("OC").cloned();
                                    let fl = oc.and_then(|o| self.oc_layer(&o, 0)).or(layer);
                                    let fbase = g.ctm;
                                    self.run(&content, &fres, &mut g, depth + 1, fbase, fl);
                                }
                            }
                            _ => {}
                        }
                    }
                }
                b"BI" => {
                    // An inline image: its dictionary, then its data up to «EI».
                    let mut d = Dict::default();
                    loop {
                        match lx.next() {
                            Tok::Name(k) => {
                                let v = lx.object(false);
                                if d.0.len() < 64 {
                                    d.0.push((k, v));
                                }
                            }
                            Tok::Kw(b"ID") | Tok::Eof => break,
                            _ => {}
                        }
                    }
                    let s0 = (lx.pos + 1).min(data.len());
                    let filtered = d.get("Filter").or_else(|| d.get("F")).is_some();
                    let mut end = None;
                    if !filtered {
                        let w = d.get("Width").or_else(|| d.get("W")).and_then(|v| v.int()).unwrap_or(0).max(0) as usize;
                        let h = d.get("Height").or_else(|| d.get("H")).and_then(|v| v.int()).unwrap_or(0).max(0) as usize;
                        let bpc = d.get("BitsPerComponent").or_else(|| d.get("BPC")).and_then(|v| v.int()).unwrap_or(1).max(1) as usize;
                        let mask = d.get("ImageMask").or_else(|| d.get("IM")).and_then(|v| v.boolean()).unwrap_or(false);
                        let ncomp = if mask { 1 } else { d.get("ColorSpace").or_else(|| d.get("CS")).and_then(|c| load_cs(self.doc, c, res, 0)).map(|c| c.n()).unwrap_or(1) };
                        let len = (w * ncomp * bpc).div_ceil(8).saturating_mul(h);
                        if s0.saturating_add(len) <= data.len() {
                            end = Some(s0 + len);
                        }
                    }
                    let e = end.unwrap_or_else(|| {
                        let mut i = s0;
                        loop {
                            match find(data, b"EI", i) {
                                Some(p) => {
                                    let before = p == 0 || is_ws(data[p - 1]);
                                    let after = data.get(p + 2).is_none_or(|c| is_ws(*c));
                                    if before && after {
                                        break p.saturating_sub(1).max(s0);
                                    }
                                    i = p + 2;
                                }
                                None => break data.len(),
                            }
                        }
                    });
                    let img = data[s0.min(e)..e].to_vec();
                    self.image(gs, &d, &img, true, res, layer);
                    // On past «EI».
                    lx.pos = find(data, b"EI", e).map(|p| p + 2).unwrap_or(data.len());
                }
                b"BT" => {
                    tm = Affine::IDENTITY;
                    tlm = Affine::IDENTITY;
                }
                b"Tf" => {
                    if let Some(name) = args.first().and_then(|a| a.name()).map(str::to_string) {
                        gs.font = self.font(res, &name);
                    }
                    gs.tfs = n(1);
                }
                b"Tc" => gs.tc = n(0),
                b"Tw" => gs.tw = n(0),
                b"Tz" => gs.th = n(0) / 100.0,
                b"TL" => gs.tl = n(0),
                b"Ts" => gs.rise = n(0),
                b"Tr" => gs.tr = n(0) as i64,
                b"Td" | b"TD" => {
                    if op == b"TD" {
                        gs.tl = -n(1);
                    }
                    tlm = tlm * Affine::translate((n(0), n(1)));
                    tm = tlm;
                }
                b"Tm" => {
                    let a = Affine::new([n(0), n(1), n(2), n(3), n(4), n(5)]);
                    if a.is_finite() {
                        tlm = a;
                        tm = a;
                    }
                }
                b"T*" => {
                    tlm = tlm * Affine::translate((0.0, -gs.tl));
                    tm = tlm;
                }
                b"Tj" | b"'" | b"\"" => {
                    if op == b"\"" {
                        gs.tw = n(0);
                        gs.tc = n(1);
                    }
                    if op != b"Tj" {
                        tlm = tlm * Affine::translate((0.0, -gs.tl));
                        tm = tlm;
                    }
                    if let Some(s) = args.last().and_then(|a| a.bytes()).map(|s| s.to_vec()) {
                        self.show(gs, &mut tm, &s, layer);
                    }
                }
                b"TJ" => {
                    if let Some(a) = args.first().and_then(|a| a.arr()).map(|a| a.to_vec()) {
                        for x in a.iter() {
                            match x {
                                Obj::Str(s) => self.show(gs, &mut tm, s, layer),
                                o => {
                                    if let Some(v) = o.num() {
                                        tm = tm * Affine::translate((-v / 1000.0 * gs.tfs * gs.th, 0.0));
                                    }
                                }
                            }
                        }
                    }
                }
                b"BDC" | b"BMC" => {
                    let mut l = None;
                    if op == b"BDC" {
                        let tag = args.first().and_then(|a| a.name()).unwrap_or("").to_string();
                        if tag == "OC" || tag == "Layer" {
                            let prop = match args.get(1) {
                                Some(Obj::Name(p)) => res.get("Properties").map(|x| self.doc.resolve(x)).and_then(|x| x.dict().and_then(|d| d.get(p).cloned())),
                                Some(o) => Some(o.clone()),
                                None => None,
                            };
                            l = prop.and_then(|p| self.oc_layer(&p, 0));
                        }
                    }
                    if marked.len() < 256 {
                        marked.push(l);
                    }
                }
                b"EMC" => {
                    marked.pop();
                }
                _ => {}
            }
            args.clear();
        }
    }
}

/// A transform's linear part applied to a vector.
fn lin(a: Affine, v: Vec2) -> Vec2 {
    let c = a.as_coeffs();
    Vec2::new(c[0] * v.x + c[2] * v.y, c[1] * v.x + c[3] * v.y)
}

/// One page interpreted into items.
fn render_page(doc: &Doc, p: &PageInfo, off: &Rc<HashSet<u32>>) -> PdfPage {
    let b = p.crop.map(|c| c.intersect(p.media)).filter(|c| c.width() > 0.0 && c.height() > 0.0).unwrap_or(p.media);
    let rot = p.rotate.rem_euclid(360);
    let (w, h) = if rot == 90 || rot == 270 { (b.height(), b.width()) } else { (b.width(), b.height()) };
    let base = match rot {
        90 => Affine::new([0.0, 1.0, 1.0, 0.0, -b.y0, -b.x0]),
        180 => Affine::new([-1.0, 0.0, 0.0, 1.0, b.x1, -b.y0]),
        270 => Affine::new([0.0, -1.0, -1.0, 0.0, b.y1, b.x1]),
        _ => Affine::new([1.0, 0.0, 0.0, -1.0, -b.x0, b.y1]),
    };
    let data = doc.page_content(&p.dict);
    let mut run = Run { doc, page: PdfPage { width: w, height: h, ..Default::default() }, off: off.clone(), ops: 0, pending: None, fonts: HashMap::new(), area: Rect::new(0.0, 0.0, w, h).to_path(0.1) };
    let mut gs = GState::new(base);
    run.run(&data, &p.res, &mut gs, 0, base, None);
    run.flush_text();
    run.page
}

