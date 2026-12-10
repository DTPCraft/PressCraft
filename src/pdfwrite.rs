//! A vector PDF of a document's pages, the way design apps exchange artwork: shapes as paths with
//! their fills (solid colours, and linear and radial gradients as shadings) and strokes (width,
//! caps, joins, dashes, arrowheads), text as the outlines of its letters, pictures as images with
//! their transparency, groups with their opacity and blend mode, content clipped to its frame,
//! diagrams, charts, tables and packages as the paths and letters they're drawn with, and each
//! layer as a PDF layer (an optional content group) that Illustrator, Affinity, Inkscape and
//! Acrobat show as such. What PDF can't draw by itself goes in as a picture of that object (or of
//! that fill) alone, at high resolution, never left out: layer effects (the shadows, glows and
//! outlines under an object go in as a picture under its own vectors), layer masks, fading
//! transparency, adjustment layers, and the fills that are pictures (conical, square and shaped
//! gradients, meshes, patterns, textures, dots, procedural fills).
//!
//! PressCraft's own files carry the whole editable document as an attachment, written first in
//! the file with the same entries the picture PDF had (`fileio::pdf_document_bytes` reads it
//! back), and the document's colour profile as their output intent.
//!
//! The content of every page (and of every group drawn on its own) starts by turning PDF's
//! bottom-up space into PressCraft's top-down one, so coordinates are the page's own; groups and
//! masks are drawn with a matrix that undoes that turn, so each starts in the page's default
//! space and its gradients line up wherever it is drawn.

use crate::app::DocTab;
use crate::model::*;
use crate::text::{FontData, FontDb};
use kurbo::{Affine, BezPath, PathEl, Point, Rect, Shape as _, Vec2};
use std::collections::HashMap;
use std::fmt::Write as _;
use std::io::Write as _;

/// Pictures made for what PDF can't draw (effects, adjustment layers, picture fills): pixels per
/// inch on the page.
const RASTER_PPI: f64 = 200.0;
/// The largest such picture: pixels on its longer side, and in all.
const MAX_SIDE: f64 = 4000.0;
const MAX_PIXELS: f64 = 16.0e6;
/// The ink diagrams write their lines' labels in (graph.rs's own).
const DIAGRAM_INK: u32 = 0x1D1D1F;

// ---------------------------------------------------------------------------------------------
// Numbers, strings and paths as PDF writes them

/// A number with at most `places` decimals, without trailing zeros or "-0".
fn dec(v: f64, places: i32) -> String {
    if !v.is_finite() {
        return "0".into();
    }
    let k = 10f64.powi(places);
    let r = (v.clamp(-1.0e7, 1.0e7) * k).round() / k;
    if r == 0.0 {
        return "0".into();
    }
    let mut s = format!("{:.*}", places as usize, r);
    if s.contains('.') {
        while s.ends_with('0') {
            s.pop();
        }
        if s.ends_with('.') {
            s.pop();
        }
    }
    s
}

/// A coordinate or size: three decimals (a thousandth of a point).
fn num(v: f64) -> String {
    dec(v, 3)
}

/// A transform's six numbers: its turning and scaling part with six decimals (three would bend
/// long objects visibly), its move with three.
fn mat(a: Affine) -> String {
    let c = a.as_coeffs();
    format!("{} {} {} {} {} {}", dec(c[0], 6), dec(c[1], 6), dec(c[2], 6), dec(c[3], 6), num(c[4]), num(c[5]))
}

/// A PDF text string: plain ASCII as it is (brackets and backslashes escaped), anything else in
/// UTF-16 (layer names and titles with accents keep them).
fn text_string(s: &str) -> String {
    if s.chars().all(|c| c.is_ascii() && !c.is_ascii_control()) {
        let mut out = String::from("(");
        for c in s.chars() {
            if matches!(c, '(' | ')' | '\\') {
                out.push('\\');
            }
            out.push(c);
        }
        out.push(')');
        out
    } else {
        let mut out = String::from("<FEFF");
        for u in s.encode_utf16() {
            let _ = write!(out, "{u:04X}");
        }
        out.push('>');
        out
    }
}

/// Object references, as a PDF array's contents.
fn refs(ids: impl IntoIterator<Item = usize>) -> String {
    ids.into_iter().map(|id| format!("{id} 0 R")).collect::<Vec<_>>().join(" ")
}

/// A path's box, None when it has nothing in it.
fn bbox_of(b: &BezPath) -> Option<Rect> {
    if b.elements().iter().all(|e| matches!(e, PathEl::ClosePath)) {
        None
    } else {
        Some(b.bounding_box())
    }
}

fn is_closed(b: &BezPath) -> bool {
    matches!(b.elements().last(), Some(PathEl::ClosePath))
}

/// How much a transform enlarges, on average.
fn avg_scale(a: Affine) -> f64 {
    a.determinant().abs().sqrt().max(1e-9)
}

/// The scale of a transform that keeps shapes (a move, a turn, a mirror and one scale for both
/// directions): a line stroked after it is the same line. None when it stretches or slants.
fn similarity(a: Affine) -> Option<f64> {
    let c = a.as_coeffs();
    let (s1, s2) = (c[0].hypot(c[1]), c[2].hypot(c[3]));
    let dot = c[0] * c[2] + c[1] * c[3];
    let big = s1.max(s2).max(1e-12);
    ((s1 - s2).abs() <= 1e-6 * big && dot.abs() <= 1e-6 * big * big).then_some(s1)
}

#[derive(Clone, Copy, PartialEq)]
enum Rule {
    NonZero,
    EvenOdd,
}

impl Rule {
    fn fill(self) -> &'static str {
        match self {
            Rule::NonZero => "f",
            Rule::EvenOdd => "f*",
        }
    }
    fn clip(self) -> &'static str {
        match self {
            Rule::NonZero => "W n",
            Rule::EvenOdd => "W* n",
        }
    }
}

/// PDF's name for a blend mode. PDF has no Add: Screen is the nearest.
fn blend_name(b: Blend) -> &'static str {
    match b {
        Blend::Normal => "Normal",
        Blend::Multiply => "Multiply",
        Blend::Screen | Blend::Add => "Screen",
        Blend::Overlay => "Overlay",
        Blend::Darken => "Darken",
        Blend::Lighten => "Lighten",
        Blend::ColorDodge => "ColorDodge",
        Blend::ColorBurn => "ColorBurn",
        Blend::HardLight => "HardLight",
        Blend::SoftLight => "SoftLight",
        Blend::Difference => "Difference",
        Blend::Exclusion => "Exclusion",
        Blend::Hue => "Hue",
        Blend::Saturation => "Saturation",
        Blend::Color => "Color",
        Blend::Luminosity => "Luminosity",
    }
}

/// A content stream being written, and the box (page units, top-left origin) of what it paints:
/// a group drawn on its own is as large as that box.
#[derive(Default)]
struct Ops {
    s: String,
    bounds: Option<Rect>,
}

impl Ops {
    fn op(&mut self, s: &str) {
        self.s.push_str(s);
    }
    fn track(&mut self, r: Rect) {
        if [r.x0, r.y0, r.x1, r.y1].iter().all(|v| v.is_finite()) {
            self.bounds = Some(self.bounds.map(|b| b.union(r)).unwrap_or(r));
        }
    }
    /// A path in page units, counted as painted out to `reach` past it (half a stroke, say).
    fn path(&mut self, b: &BezPath, reach: f64) {
        if let Some(r) = bbox_of(b) {
            self.track(r.inflate(reach, reach));
        }
        self.path_only(b);
    }
    /// A path not counted as painted (a clipping path, or one drawn through a transform).
    fn path_only(&mut self, b: &BezPath) {
        let mut cur: Option<Point> = None;
        let mut start = Point::ZERO;
        for el in b.elements() {
            match *el {
                PathEl::MoveTo(p) => {
                    let _ = writeln!(self.s, "{} {} m", num(p.x), num(p.y));
                    cur = Some(p);
                    start = p;
                }
                PathEl::LineTo(p) => {
                    if cur.is_none() {
                        let _ = writeln!(self.s, "{} {} m", num(p.x), num(p.y));
                        start = p;
                    } else {
                        let _ = writeln!(self.s, "{} {} l", num(p.x), num(p.y));
                    }
                    cur = Some(p);
                }
                PathEl::QuadTo(c, p) => {
                    let from = cur.unwrap_or(c);
                    if cur.is_none() {
                        let _ = writeln!(self.s, "{} {} m", num(from.x), num(from.y));
                        start = from;
                    }
                    // A quadratic curve as the cubic one PDF draws.
                    let c1 = from + (c - from) * (2.0 / 3.0);
                    let c2 = p + (c - p) * (2.0 / 3.0);
                    let _ = writeln!(self.s, "{} {} {} {} {} {} c", num(c1.x), num(c1.y), num(c2.x), num(c2.y), num(p.x), num(p.y));
                    cur = Some(p);
                }
                PathEl::CurveTo(c1, c2, p) => {
                    if cur.is_none() {
                        let _ = writeln!(self.s, "{} {} m", num(c1.x), num(c1.y));
                        start = c1;
                    }
                    let _ = writeln!(self.s, "{} {} {} {} {} {} c", num(c1.x), num(c1.y), num(c2.x), num(c2.y), num(p.x), num(p.y));
                    cur = Some(p);
                }
                PathEl::ClosePath => {
                    if cur.is_some() {
                        self.s.push_str("h\n");
                        cur = Some(start);
                    }
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------
// The file's objects

/// The PDF's objects as they're made (object n is `objs[n - 1]`), and what its pages share.
struct Writer {
    objs: Vec<Vec<u8>>,
    /// Pictures already written, by the pixels they hold (a picture used twice goes in once):
    /// its object and whether it has transparency.
    images: HashMap<usize, (usize, bool)>,
    /// A CMYK document: the colours defined in CMYK (and its CMYK swatches) go in as CMYK.
    cmyk: bool,
    defs: HashMap<[u32; 3], [f32; 4]>,
    swatches: Vec<[u32; 3]>,
    /// Resolution of the pictures made for what PDF can't draw.
    ppi: f64,
    /// The version in the file's header.
    version: &'static str,
    /// For print (PDF/X): every page's bleed round its trim box.
    bleed: Option<f64>,
    /// Entries for the first page's dictionary (PDF/X keeps the editable document there).
    first_page_extra: Option<String>,
    /// Hyperlinks as link annotations (not in PDF/X).
    links: bool,
}

fn color_key(c: Rgba) -> [u32; 3] {
    [c.r.to_bits(), c.g.to_bits(), c.b.to_bits()]
}

impl Writer {
    fn new(doc: &Document) -> Writer {
        Writer {
            objs: vec![],
            images: HashMap::new(),
            cmyk: doc.color_mode == ColorMode::Cmyk,
            defs: doc.color_defs.iter().map(|d| (color_key(d.rgba), d.cmyk)).collect(),
            swatches: doc.swatches.iter().filter(|s| s.cmyk || s.spot).map(|s| color_key(s.color)).collect(),
            // A Pixel document's pictures keep its own resolution.
            ppi: if doc.kind == DocKind::Pixel { doc.dpi.clamp(72.0, 600.0) } else { RASTER_PPI },
            version: "1.7",
            bleed: None,
            first_page_extra: None,
            links: true,
        }
    }

    fn reserve(&mut self) -> usize {
        self.objs.push(vec![]);
        self.objs.len()
    }
    fn set(&mut self, id: usize, body: impl Into<Vec<u8>>) {
        self.objs[id - 1] = body.into();
    }
    fn add(&mut self, body: impl Into<Vec<u8>>) -> usize {
        self.objs.push(body.into());
        self.objs.len()
    }
    /// A stream object: `dict` holds its entries but the filter and length.
    fn add_stream(&mut self, dict: &str, data: &[u8], deflate: bool) -> usize {
        let id = self.reserve();
        let packed;
        let (data, filter) = if deflate {
            packed = miniz_oxide::deflate::compress_to_vec_zlib(data, 6);
            (&packed[..], " /Filter /FlateDecode")
        } else {
            (data, "")
        };
        let sep = if dict.is_empty() { "" } else { " " };
        let mut body = format!("<<{sep}{dict}{filter} /Length {} >>\nstream\n", data.len()).into_bytes();
        body.extend_from_slice(data);
        body.extend_from_slice(b"\nendstream");
        self.set(id, body);
        id
    }

    /// The CMYK values a colour goes in with: those it was defined with in a CMYK document (or
    /// its CMYK swatch's, through the document's profile); None goes in as RGB.
    fn cmyk_of(&self, c: Rgba) -> Option<[f32; 4]> {
        if !self.cmyk {
            return None;
        }
        let key = color_key(c);
        if let Some(v) = self.defs.get(&key) {
            return Some(*v);
        }
        if self.swatches.contains(&key) {
            // Black and white are plain black ink and no ink, as print apps keep them.
            if c.r <= 0.0 && c.g <= 0.0 && c.b <= 0.0 {
                return Some([0.0, 0.0, 0.0, 1.0]);
            }
            if c.r >= 1.0 && c.g >= 1.0 && c.b >= 1.0 {
                return Some([0.0; 4]);
            }
            return Some(crate::colormgmt::rgb_to_cmyk(c));
        }
        None
    }

    /// The operator that picks a colour to fill (or stroke) with.
    fn color(&self, c: Rgba, stroke: bool) -> String {
        let v = |x: f32| num(x.clamp(0.0, 1.0) as f64);
        match self.cmyk_of(c) {
            Some([cc, m, y, k]) => format!("{} {} {} {} {}", v(cc), v(m), v(y), v(k), if stroke { "K" } else { "k" }),
            None => format!("{} {} {} {}", v(c.r), v(c.g), v(c.b), if stroke { "RG" } else { "rg" }),
        }
    }

    /// A picture as an image XObject (8 bits, RGB, compressed with PNG's row filters) with its
    /// transparency as a soft mask; returns its object and whether it has transparency.
    fn image_object(&mut self, pm: &tiny_skia::Pixmap) -> (usize, bool) {
        let (w, h) = (pm.width() as usize, pm.height() as usize);
        let mut rgb = Vec::with_capacity(w * h * 3);
        let mut alpha = Vec::with_capacity(w * h);
        let mut opaque = true;
        for p in pm.pixels() {
            let a = p.alpha();
            // The pixels are premultiplied: their own colour comes back by dividing by alpha.
            let un = |v: u8| match a {
                255 => v,
                0 => 0,
                _ => ((v as u32 * 255 + a as u32 / 2) / a as u32).min(255) as u8,
            };
            rgb.extend_from_slice(&[un(p.red()), un(p.green()), un(p.blue())]);
            alpha.push(a);
            opaque &= a == 255;
        }
        let smask = if opaque {
            String::new()
        } else {
            let id = self.add_stream(&format!("/Type /XObject /Subtype /Image /Width {w} /Height {h} /ColorSpace /DeviceGray /BitsPerComponent 8 /DecodeParms << /Predictor 15 /Colors 1 /BitsPerComponent 8 /Columns {w} >>"), &predict(&alpha, w, 1), true);
            format!(" /SMask {id} 0 R")
        };
        let id = self.add_stream(&format!("/Type /XObject /Subtype /Image /Width {w} /Height {h} /ColorSpace /DeviceRGB /BitsPerComponent 8{smask} /DecodeParms << /Predictor 15 /Colors 3 /BitsPerComponent 8 /Columns {w} >>"), &predict(&rgb, w, 3), true);
        (id, !opaque)
    }

    /// The whole file: its objects, their table and the trailer.
    fn finish(self, root: usize, info: usize) -> Vec<u8> {
        let mut out: Vec<u8> = format!("%PDF-{}\n", self.version).into_bytes();
        out.extend_from_slice(b"%\xE2\xE3\xCF\xD3\n");
        let mut offsets = Vec::with_capacity(self.objs.len());
        for (i, body) in self.objs.iter().enumerate() {
            offsets.push(out.len());
            out.extend_from_slice(format!("{} 0 obj\n", i + 1).as_bytes());
            if body.is_empty() {
                out.extend_from_slice(b"null");
            } else {
                out.extend_from_slice(body);
            }
            out.extend_from_slice(b"\nendobj\n");
        }
        let xref = out.len();
        let total = offsets.len() + 1;
        let _ = write!(out, "xref\n0 {total}\n0000000000 65535 f \n");
        for o in &offsets {
            let _ = write!(out, "{o:010} 00000 n \n");
        }
        // The file's identifier (PDF/X and PDF/A ask for it): a digest of what it holds.
        let id = file_id(&out);
        let _ = write!(out, "trailer\n<< /Size {total} /Root {root} 0 R /Info {info} 0 R /ID [<{id}> <{id}>] >>\nstartxref\n{xref}\n%%EOF\n");
        out
    }
}

/// Image rows filtered as PNG does them (each row with whichever filter leaves the smallest
/// numbers), for PDF's predictor 15: pictures compress much better.
fn predict(data: &[u8], w: usize, bpp: usize) -> Vec<u8> {
    let row = (w * bpp).max(1);
    let rows = data.len() / row;
    let mut out = Vec::with_capacity(data.len() + rows);
    let zero = vec![0u8; row];
    let mut cand: [Vec<u8>; 5] = std::array::from_fn(|_| vec![0u8; row]);
    let paeth = |a: u8, b: u8, c: u8| {
        let p = a as i16 + b as i16 - c as i16;
        let (pa, pb, pc) = ((p - a as i16).abs(), (p - b as i16).abs(), (p - c as i16).abs());
        if pa <= pb && pa <= pc {
            a
        } else if pb <= pc {
            b
        } else {
            c
        }
    };
    for y in 0..rows {
        let cur = &data[y * row..(y + 1) * row];
        let prev = if y > 0 { &data[(y - 1) * row..y * row] } else { &zero[..] };
        for i in 0..row {
            let a = if i >= bpp { cur[i - bpp] } else { 0 };
            let b = prev[i];
            let c = if i >= bpp { prev[i - bpp] } else { 0 };
            cand[0][i] = cur[i];
            cand[1][i] = cur[i].wrapping_sub(a);
            cand[2][i] = cur[i].wrapping_sub(b);
            cand[3][i] = cur[i].wrapping_sub(((a as u16 + b as u16) / 2) as u8);
            cand[4][i] = cur[i].wrapping_sub(paeth(a, b, c));
        }
        let cost = |v: &[u8]| v.iter().map(|&x| (x as i8).unsigned_abs() as u32).sum::<u32>();
        let best = (0..5).min_by_key(|&k| cost(&cand[k])).unwrap_or(0);
        out.push(best as u8);
        out.extend_from_slice(&cand[best]);
    }
    out
}

/// A PDF function from stops (place 0..1 and the values there): one straight run from each
/// stop to the next (exponential functions joined by a stitching one), the first and last values
/// kept before and after them.
fn function(stops: &[(f64, Vec<f64>)]) -> String {
    let vals = |v: &[f64]| v.iter().map(|x| dec(x.clamp(0.0, 1.0), 4)).collect::<Vec<_>>().join(" ");
    let mut pts: Vec<(f64, &[f64])> = stops.iter().map(|(t, v)| ((t.clamp(0.0, 1.0) * 1.0e4).round() / 1.0e4, &v[..])).collect();
    pts.sort_by(|a, b| a.0.total_cmp(&b.0));
    let (Some(first), Some(last)) = (pts.first().copied(), pts.last().copied()) else { return "<< /FunctionType 2 /Domain [0 1] /C0 [0] /C1 [0] /N 1 >>".into() };
    if first.0 > 0.0 {
        pts.insert(0, (0.0, first.1));
    }
    if last.0 < 1.0 {
        pts.push((1.0, last.1));
    }
    // Stops at the same place make a sharp change: the run between them has no length.
    let runs: Vec<(f64, &[f64], &[f64])> = pts.windows(2).filter(|w| w[1].0 - w[0].0 > 1e-6).map(|w| (w[0].0, w[0].1, w[1].1)).collect();
    let one = |c0: &[f64], c1: &[f64]| format!("<< /FunctionType 2 /Domain [0 1] /C0 [{}] /C1 [{}] /N 1 >>", vals(c0), vals(c1));
    // One colour all along: a single function.
    if runs.iter().all(|r| r.1 == r.2 && r.1 == runs[0].1) && !runs.is_empty() {
        return one(runs[0].1, runs[0].1);
    }
    match runs.len() {
        0 => one(last.1, last.1),
        1 => one(runs[0].1, runs[0].2),
        n => {
            let fs: Vec<String> = runs.iter().map(|r| one(r.1, r.2)).collect();
            let bounds: Vec<String> = runs[1..].iter().map(|r| dec(r.0, 4)).collect();
            let encode = vec!["0 1"; n].join(" ");
            format!("<< /FunctionType 3 /Domain [0 1] /Functions [{}] /Bounds [{}] /Encode [{encode}] >>", fs.join(" "), bounds.join(" "))
        }
    }
}

// ---------------------------------------------------------------------------------------------
// One page's resources

/// What one page's content uses: one resource dictionary, shared by the page and every group,
/// mask and picture fill drawn on it.
struct Res {
    id: usize,
    gs: Vec<(String, usize)>,
    gs_keys: HashMap<String, String>,
    patterns: Vec<(String, usize)>,
    shadings: Vec<(String, usize)>,
    xobjects: Vec<(String, usize)>,
    xobject_keys: HashMap<usize, String>,
    props: Vec<(String, usize)>,
    /// Whether anything on the page is transparent or blended (the page then says how it
    /// composites).
    transparency: bool,
}

impl Res {
    fn new(id: usize) -> Res {
        Res { id, gs: vec![], gs_keys: HashMap::new(), patterns: vec![], shadings: vec![], xobjects: vec![], xobject_keys: HashMap::new(), props: vec![], transparency: false }
    }
    fn xobject(&mut self, id: usize) -> String {
        if let Some(n) = self.xobject_keys.get(&id) {
            return n.clone();
        }
        let n = format!("X{}", self.xobjects.len() + 1);
        self.xobjects.push((n.clone(), id));
        self.xobject_keys.insert(id, n.clone());
        n
    }
    fn pattern(&mut self, id: usize) -> String {
        let n = format!("P{}", self.patterns.len() + 1);
        self.patterns.push((n.clone(), id));
        n
    }
    fn shading(&mut self, id: usize) -> String {
        let n = format!("Sh{}", self.shadings.len() + 1);
        self.shadings.push((n.clone(), id));
        n
    }
    fn dict(&self) -> String {
        let list = |name: &str, v: &[(String, usize)]| {
            if v.is_empty() {
                String::new()
            } else {
                format!(" /{name} << {} >>", v.iter().map(|(n, id)| format!("/{n} {id} 0 R")).collect::<Vec<_>>().join(" "))
            }
        };
        format!("<< /ProcSet [/PDF /ImageB /ImageC]{}{}{}{}{} >>", list("ExtGState", &self.gs), list("Pattern", &self.patterns), list("Shading", &self.shadings), list("XObject", &self.xobjects), list("Properties", &self.props))
    }
}

// ---------------------------------------------------------------------------------------------
// Where an adjustment layer's change reaches

/// The isolated objects an adjustment layer changes only the inside of (the renderer draws them
/// on a layer of their own).
#[derive(Clone, Copy)]
enum Container {
    /// A group with its own opacity, blend mode or effects: its members.
    Group,
    /// A frame's content, clipped to it.
    Frame,
    /// A pixel layer and the objects over it.
    Pixel,
}

enum Root<'s> {
    /// The page itself: its master's items (`master`) or its own layers.
    Page { master: bool },
    Node(&'s Node, Container),
}

/// Where an adjustment layer's change reaches, and the way down to the object being written
/// from there (indices into each list of members).
struct Scope<'s> {
    root: Root<'s>,
    path: Vec<usize>,
    /// Where the scope's units are on the page.
    m: Affine,
}

/// Everything drawn up to the object at `path` (it included), and nothing after it.
fn prune(nodes: &[Node], path: &[usize]) -> Vec<Node> {
    let Some((&i, rest)) = path.split_first() else { return nodes.to_vec() };
    let mut out: Vec<Node> = nodes.iter().take(i).cloned().collect();
    if let Some(n) = nodes.get(i) {
        let mut c = n.clone();
        if !rest.is_empty() {
            c.children = prune(&n.children, rest);
        }
        out.push(c);
    }
    out
}

// ---------------------------------------------------------------------------------------------
// Small helpers the renderer keeps to itself

/// How far past an object its effects reach (render.rs's `fx_extent`), in points.
fn fx_reach(e: &Effects) -> f64 {
    let mut x: f64 = 2.0;
    if e.drop_shadow.on {
        x = x.max(e.drop_shadow.blur * 2.5 + e.drop_shadow.dx.abs().max(e.drop_shadow.dy.abs()));
    }
    if e.outer_glow.on {
        x = x.max(e.outer_glow.blur * 2.5);
    }
    if let Some((_, w)) = e.outline {
        x = x.max(w + 2.0);
    }
    if e.gaussian_blur > 0.0 {
        x = x.max(e.gaussian_blur * 2.5);
    }
    if let Some((d, _)) = e.motion_blur {
        x = x.max(d + 2.0);
    }
    if e.bevel.on && e.bevel.emboss {
        x = x.max(e.bevel.size * 1.5 + 2.0);
    }
    x
}

/// Effects that only add something under the object (a drop shadow, an outer glow, an outline),
/// leaving the object itself as it is: it stays vectors, the effects go in as a picture under it.
fn under_only(e: &Effects) -> bool {
    !(e.gaussian_blur > 0.0 || e.motion_blur.is_some() || e.color_overlay.is_some() || e.gradient_overlay.is_some() || e.bevel.on || e.inner_glow.on || e.grain > 0.0 || e.inner_shadow.on)
}

/// Whether an object paints once (one fill or one line): its opacity and blend mode can go into
/// that paint. Otherwise its parts overlap and it's drawn as a group of its own first.
fn single_paint(n: &Node) -> bool {
    match &n.kind {
        Kind::Pixel(_) => n.children.is_empty(),
        Kind::Shape(s) => {
            if !n.children.is_empty() || !n.appearance.is_empty() || n.vfx.extrude.is_some() {
                return false;
            }
            if !matches!(s.geom, Geom::Rect { .. } | Geom::Ellipse { .. } | Geom::Polygon { .. } | Geom::Preset { .. } | Geom::Path(_)) {
                return false;
            }
            let st = &s.stroke;
            let line = st.visible();
            let busy = line && (!st.lines.is_empty() || st.motif.is_some() || st.start_arrow != ArrowHead::None || st.end_arrow != ArrowHead::None || st.start_marker.is_some() || st.end_marker.is_some() || st.mid_marker.is_some());
            !busy && (!s.fill.is_none() as u8 + line as u8) <= 1
        }
        _ => false,
    }
}

/// A story with "#" replaced by a page number (render.rs's own, for master items).
fn numbered_story(s: &Story, n: u32) -> Story {
    let mut s = s.clone();
    let num = n.to_string();
    for p in &mut s.paras {
        while let Some(ci) = p.text.chars().position(|c| c == '#' || c == crate::model::FIELD_PAGE) {
            let f = p.fmt_at(ci).clone();
            p.delete(ci, ci + 1);
            p.insert(ci, &num, f);
        }
    }
    s
}

/// A line of text set in `face` at `size` as the outlines of its letters, its baseline starting
/// at (0, 0) of `at` (charts, diagrams, tables and packages set their text this way).
fn shaped(face: &FontData, s: &str, size: f64, at: Affine) -> BezPath {
    let mut out = BezPath::new();
    let mut x = 0.0;
    for g in face.shape(s).iter() {
        if let Some(gp) = face.glyph_path(g.gid) {
            let mut b = crate::strokes::skia_to_bez(&gp);
            b.apply_affine(at * Affine::translate((x + g.dx * size, -g.dy * size)) * Affine::scale(size));
            out.extend(b);
        }
        x += g.adv * size;
    }
    out
}

/// A diagram line's baseline below its top (graph.rs's own).
fn diagram_baseline(l: &crate::graph::TextLine, face: &FontData) -> f64 {
    let asc = face.ascent.max(0.6);
    let body = (face.ascent - face.descent).max(0.9);
    l.size * asc + (crate::graph::line_h(l) - l.size * body) / 2.0
}

/// A path flattened into points with their distance along it (strokes.rs's own, for motifs).
struct Track {
    pts: Vec<Point>,
    at: Vec<f64>,
}

impl Track {
    fn of(path: &BezPath, tol: f64) -> Vec<Track> {
        let mut out: Vec<Track> = vec![];
        kurbo::flatten(path.elements().iter().copied(), tol, |el| match el {
            PathEl::MoveTo(p) => out.push(Track { pts: vec![p], at: vec![0.0] }),
            PathEl::LineTo(p) => {
                if let Some(t) = out.last_mut() {
                    let last = *t.pts.last().unwrap();
                    let d = last.distance(p);
                    if d > 1e-9 {
                        let s = t.at.last().unwrap() + d;
                        t.pts.push(p);
                        t.at.push(s);
                    }
                }
            }
            PathEl::ClosePath => {
                if let Some(t) = out.last_mut() {
                    let (first, last) = (t.pts[0], *t.pts.last().unwrap());
                    let d = last.distance(first);
                    if d > 1e-9 {
                        let s = t.at.last().unwrap() + d;
                        t.pts.push(first);
                        t.at.push(s);
                    }
                }
            }
            _ => {}
        });
        out.retain(|t| t.pts.len() >= 2);
        out
    }
    fn len(&self) -> f64 {
        *self.at.last().unwrap_or(&0.0)
    }
    fn point(&self, s: f64) -> (Point, Vec2) {
        let s = s.clamp(0.0, self.len());
        let i = match self.at.binary_search_by(|v| v.total_cmp(&s)) {
            Ok(i) => i.min(self.pts.len() - 2),
            Err(i) => i.saturating_sub(1).min(self.pts.len() - 2),
        };
        let (a, b) = (self.pts[i], self.pts[i + 1]);
        let span = (self.at[i + 1] - self.at[i]).max(1e-12);
        let t = (s - self.at[i]) / span;
        let d = b - a;
        (a + d * t, if d.hypot() > 1e-12 { d.normalize() } else { Vec2::new(1.0, 0.0) })
    }
}

/// One motif along a line: a copy placed by a transform (motif units → the line's), or a shape
/// of it bent along the line.
enum Piece {
    Copy(Affine),
    Bent(BezPath, usize),
}

// ---------------------------------------------------------------------------------------------
// Writing a page

/// Writes one page's content and resources.
struct Em<'a> {
    w: &'a mut Writer,
    tab: &'a DocTab,
    doc: &'a Document,
    fonts: &'a FontDb,
    res: Res,
    index: usize,
    /// The page's height, and the map between its top-down units and PDF's bottom-up ones.
    h: f64,
    flip: Affine,
    /// Opacity and blend mode an object that paints once takes into its own paint.
    alpha: f32,
    blend: Blend,
    /// The number master items show where their text has "#" (None for the page's own items).
    number: Option<u32>,
    /// How far past the page pictures of effects may reach.
    keep: Rect,
}

impl<'a> Em<'a> {
    /// The renderer, for the pictures of what PDF can't draw.
    fn ctx(&self) -> crate::render::Ctx<'a> {
        let (doc, fonts, tab) = (self.doc, self.fonts, self.tab);
        crate::render::Ctx { doc, fonts, layouts: &tab.layouts, outline: false, draft: false, page_number: std::cell::Cell::new(self.number), grid: None, stitches: false }
    }

    /// A graphics state with fill and stroke opacity, a blend mode and a soft mask (shared when
    /// the same); None when it would change nothing.
    fn gs(&mut self, fill_a: f32, stroke_a: f32, blend: Blend, smask: Option<usize>) -> Option<String> {
        let (fa, sa) = (fill_a.clamp(0.0, 1.0), stroke_a.clamp(0.0, 1.0));
        if fa >= 0.999 && sa >= 0.999 && blend == Blend::Normal && smask.is_none() {
            return None;
        }
        self.res.transparency = true;
        let mut d = String::from("<< /Type /ExtGState");
        if fa < 0.999 {
            let _ = write!(d, " /ca {}", num(fa as f64));
        }
        if sa < 0.999 {
            let _ = write!(d, " /CA {}", num(sa as f64));
        }
        if blend != Blend::Normal {
            let _ = write!(d, " /BM /{}", blend_name(blend));
        }
        if let Some(f) = smask {
            let _ = write!(d, " /SMask << /Type /Mask /S /Luminosity /G {f} 0 R >>");
        }
        d.push_str(" >>");
        if let Some(n) = self.res.gs_keys.get(&d) {
            return Some(n.clone());
        }
        let id = self.w.add(d.clone());
        let n = format!("G{}", self.res.gs.len() + 1);
        self.res.gs.push((n.clone(), id));
        self.res.gs_keys.insert(d, n.clone());
        Some(n)
    }

    /// `x0 y0 x1 y1` of a box of the page in PDF's bottom-up units.
    fn pdf_box(&self, b: Rect) -> String {
        format!("{} {} {} {}", num(b.x0), num(self.h - b.y1), num(b.x1), num(self.h - b.y0))
    }

    /// What `inner` paints as a transparency group of its own (isolated, as PressCraft draws a
    /// layer on its own before laying it on what's under it); None when it paints nothing.
    fn form(&mut self, inner: Ops) -> Option<(String, Rect)> {
        let b = inner.bounds?.inflate(1.0, 1.0);
        let content = format!("1 0 0 -1 0 {} cm\n{}", num(self.h), inner.s);
        let dict = format!("/Type /XObject /Subtype /Form /BBox [{}] /Matrix [1 0 0 -1 0 {}] /Group << /S /Transparency /I true /K false >> /Resources {} 0 R", self.pdf_box(b), num(self.h), self.res.id);
        let id = self.w.add_stream(&dict, content.as_bytes(), true);
        self.res.transparency = true;
        Some((self.res.xobject(id), b))
    }

    /// Draws a form with a graphics state.
    fn invoke(&mut self, out: &mut Ops, name: &str, gs: Option<String>, b: Rect) {
        out.op("q ");
        if let Some(g) = gs {
            let _ = write!(out.s, "/{g} gs ");
        }
        let _ = writeln!(out.s, "/{name} Do Q");
        out.track(b);
    }

    /// A picture in this page's resources: written once per picture (`key`: what identifies its
    /// pixels), or every time for pictures made here.
    fn image(&mut self, pm: &tiny_skia::Pixmap, key: Option<usize>) -> (String, u32, u32) {
        let (id, alpha) = match key.and_then(|k| self.w.images.get(&k).copied()) {
            Some(x) => x,
            None => {
                let x = self.w.image_object(pm);
                if let Some(k) = key {
                    self.w.images.insert(k, x);
                }
                x
            }
        };
        if alpha {
            self.res.transparency = true;
        }
        (self.res.xobject(id), pm.width(), pm.height())
    }

    /// Places a picture `w` × `h` pixels with `to` mapping its pixel grid (top row first) onto
    /// the page.
    fn place(&mut self, out: &mut Ops, name: &str, w: u32, h: u32, to: Affine, gs: Option<String>) {
        let u = to * Affine::new([w as f64, 0.0, 0.0, -(h as f64), 0.0, h as f64]);
        out.op("q ");
        if let Some(g) = gs {
            let _ = write!(out.s, "/{g} gs ");
        }
        let _ = writeln!(out.s, "{} cm /{name} Do Q", mat(u));
        out.track(u.transform_rect_bbox(Rect::new(0.0, 0.0, 1.0, 1.0)));
    }

    /// A pixel layer's picture (or a motif's, or a table cell's) placed by `to`.
    fn picture(&mut self, out: &mut Ops, r: &Raster, to: Affine) {
        let key = std::sync::Arc::as_ptr(&r.0) as usize;
        let (name, w, h) = self.image(&r.0, Some(key));
        let gs = self.gs(self.alpha, self.alpha, self.blend, None);
        self.place(out, &name, w, h, to, gs);
    }

    // -----------------------------------------------------------------------------------------
    // Fills

    /// Fills a path already in page units with a plain colour.
    fn solid(&mut self, out: &mut Ops, path: &BezPath, c: Rgba, rule: Rule) {
        if bbox_of(path).is_none() || c.a * self.alpha <= 0.001 {
            return;
        }
        let gs = self.gs(c.a * self.alpha, 1.0, self.blend, None);
        if let Some(g) = &gs {
            let _ = write!(out.s, "q /{g} gs ");
        }
        out.op(&self.w.color(c, false));
        out.op("\n");
        out.path(path, 0.0);
        out.op(rule.fill());
        out.op(if gs.is_some() { "\nQ\n" } else { "\n" });
    }

    /// Fills and outlines a path in page units with one colour, a hairline hiding the seams
    /// between pieces that touch (an extrusion's faces).
    fn sealed(&mut self, out: &mut Ops, path: &BezPath, c: Rgba) {
        if bbox_of(path).is_none() || c.a * self.alpha <= 0.001 {
            return;
        }
        let gs = self.gs(c.a * self.alpha, c.a * self.alpha, self.blend, None);
        out.op("q ");
        if let Some(g) = &gs {
            let _ = write!(out.s, "/{g} gs ");
        }
        let _ = writeln!(out.s, "{} {} 0.25 w 1 j", self.w.color(c, false), self.w.color(c, true));
        out.path(path, 0.25);
        out.op("B\nQ\n");
    }

    /// Fills `local` (the object's own units, which `a` maps onto the page) with any paint, its
    /// gradient or picture spread over `bbox`.
    fn fill(&mut self, out: &mut Ops, local: &BezPath, p: &Paint, bbox: Rect, a: Affine, rule: Rule) {
        let Some(lb) = bbox_of(local) else { return };
        match p {
            Paint::None => {}
            Paint::Solid(c) => {
                let mut path = local.clone();
                path.apply_affine(a);
                self.solid(out, &path, *c, rule);
            }
            Paint::Linear(g) | Paint::Radial(g) => {
                let mut path = local.clone();
                path.apply_affine(a);
                let area = a.transform_rect_bbox(lb);
                let Some((pick, gs)) = self.gradient(g, matches!(p, Paint::Radial(_)), bbox, a, area, false) else { return };
                out.op("q ");
                if let Some(g) = &gs {
                    let _ = write!(out.s, "/{g} gs ");
                }
                out.op(&pick);
                out.op("\n");
                out.path(&path, 0.0);
                out.op(rule.fill());
                out.op("\nQ\n");
            }
            // Conical, square and shaped gradients, meshes, patterns, textures, dots and
            // procedural fills: a picture of the fill over the object's box, clipped to it.
            other => self.picture_fill(out, local, other, bbox, a, rule),
        }
    }

    /// A fill PDF has no paint for, as a picture over `bbox` clipped to the path.
    fn picture_fill(&mut self, out: &mut Ops, local: &BezPath, p: &Paint, bbox: Rect, a: Affine, rule: Rule) {
        if bbox.width() <= 1e-6 || bbox.height() <= 1e-6 {
            return;
        }
        let k0 = self.w.ppi / 72.0 * avg_scale(a);
        let k = k0.min(MAX_SIDE / bbox.width().max(bbox.height())).min((MAX_PIXELS / (bbox.width() * bbox.height())).sqrt());
        let (pw, ph) = ((bbox.width() * k).ceil().clamp(1.0, MAX_SIDE) as u32, (bbox.height() * k).ceil().clamp(1.0, MAX_SIDE) as u32);
        let Some(mut pm) = tiny_skia::Pixmap::new(pw, ph) else { return };
        let to = Affine::scale_non_uniform(pw as f64 / bbox.width(), ph as f64 / bbox.height()) * Affine::translate((-bbox.x0, -bbox.y0));
        let Some(rect) = crate::render::to_skia_path(&bbox.to_path(0.1)) else { return };
        crate::paints::fill_path(&mut pm, &rect, local, p, bbox, to, None);
        let (name, w, h) = self.image(&pm, None);
        let mut clip = local.clone();
        clip.apply_affine(a);
        out.op("q\n");
        out.path_only(&clip);
        out.op(rule.clip());
        out.op("\n");
        let gs = self.gs(self.alpha, self.alpha, self.blend, None);
        self.place(out, &name, w, h, a * to.inverse(), gs);
        out.op("Q\n");
    }

    /// A linear or radial gradient as a shading pattern: the operators that pick it as the fill
    /// (or stroke) colour, and the graphics state that goes with it (the transparency of its
    /// colours as a soft mask, the object's opacity and blend mode). `bbox` is the object's box
    /// its ends are placed in, `a` its units → the page, `area` what it paints (page units).
    fn gradient(&mut self, g: &Gradient, radial: bool, bbox: Rect, a: Affine, area: Rect, stroke: bool) -> Option<(String, Option<String>)> {
        let stops = g.render_stops();
        let last = stops.last()?.1;
        let map = |q: [f64; 2]| Point::new(bbox.x0 + q[0] * bbox.width(), bbox.y0 + q[1] * bbox.height());
        let (s, e) = (map(g.start), map(g.end));
        let geometry = if radial {
            let r = (e - s).hypot().max(0.5);
            format!("/ShadingType 3 /Coords [{} {} 0 {} {} {}]", num(s.x), num(s.y), num(s.x), num(s.y), num(r))
        } else if (e - s).hypot() < 1e-6 {
            // Both ends in one place: the last colour all over (as the renderer draws it).
            let gs = if stroke { self.gs(1.0, last.a * self.alpha, self.blend, None) } else { self.gs(last.a * self.alpha, 1.0, self.blend, None) };
            return Some((self.w.color(last, stroke), gs));
        } else {
            format!("/ShadingType 2 /Coords [{} {} {} {}]", num(s.x), num(s.y), num(e.x), num(e.y))
        };
        // In CMYK when every colour of it is defined in CMYK.
        let cmyk: Option<Vec<[f32; 4]>> = stops.iter().map(|(_, c)| self.w.cmyk_of(*c)).collect();
        let (space, comps): (&str, Vec<(f64, Vec<f64>)>) = match cmyk {
            Some(v) => ("DeviceCMYK", stops.iter().zip(v).map(|((t, _), k)| (*t as f64, k.iter().map(|x| *x as f64).collect())).collect()),
            None => ("DeviceRGB", stops.iter().map(|(t, c)| (*t as f64, vec![c.r as f64, c.g as f64, c.b as f64])).collect()),
        };
        let shading = format!("<< {geometry} /ColorSpace /{space} /Function {} /Extend [true true] >>", function(&comps));
        let pat = self.w.add(format!("<< /Type /Pattern /PatternType 2 /Shading {shading} /Matrix [{}] >>", mat(self.flip * a)));
        let name = self.res.pattern(pat);
        let pick = if stroke { format!("/Pattern CS /{name} SCN") } else { format!("/Pattern cs /{name} scn") };
        // The colours' own transparency: one opacity when they share it, otherwise a soft mask
        // with the same gradient in greys.
        let alphas: Vec<f64> = stops.iter().map(|(_, c)| c.a.clamp(0.0, 1.0) as f64).collect();
        let (lo, hi) = alphas.iter().fold((1.0f64, 0.0f64), |(l, h), v| (l.min(*v), h.max(*v)));
        let (uniform, smask) = if hi - lo > 0.002 {
            let ramp: Vec<(f64, Vec<f64>)> = stops.iter().zip(&alphas).map(|((t, _), al)| (*t as f64, vec![*al])).collect();
            let sh = self.w.add(format!("<< {geometry} /ColorSpace /DeviceGray /Function {} /Extend [true true] >>", function(&ramp)));
            let sh_name = self.res.shading(sh);
            let b = area.inflate(2.0, 2.0);
            let content = format!("1 0 0 -1 0 {} cm\nq {} cm /{sh_name} sh Q\n", num(self.h), mat(a));
            let dict = format!("/Type /XObject /Subtype /Form /BBox [{}] /Matrix [1 0 0 -1 0 {}] /Group << /S /Transparency /CS /DeviceGray >> /Resources {} 0 R", self.pdf_box(b), num(self.h), self.res.id);
            (1.0, Some(self.w.add_stream(&dict, content.as_bytes(), true)))
        } else {
            (lo as f32, None)
        };
        let gs = if stroke { self.gs(1.0, uniform * self.alpha, self.blend, smask) } else { self.gs(uniform * self.alpha, 1.0, self.blend, smask) };
        Some((pick, gs))
    }

    // -----------------------------------------------------------------------------------------
    // Lines

    /// A line along `local` as a native PDF stroke: `width` and dashes in the object's units,
    /// `pick` choosing its colour, `gs` its graphics state.
    #[allow(clippy::too_many_arguments)]
    fn stroke_ops(&mut self, out: &mut Ops, local: &BezPath, a: Affine, width: f64, cap: Cap, join: Join, miter: f64, dash: &[f64], pick: &str, gs: Option<String>) {
        let Some(lb) = bbox_of(local) else { return };
        // A shape-keeping transform is applied to the path (its width and dashes scaled); any
        // other goes in as the line's own transform, so the line stretches as the object does.
        let sim = similarity(a);
        let k = sim.unwrap_or(1.0);
        out.op("q ");
        if sim.is_none() {
            let _ = write!(out.s, "{} cm ", mat(a));
        }
        if let Some(g) = gs {
            let _ = write!(out.s, "/{g} gs ");
        }
        let _ = write!(
            out.s,
            "{} w {} J {} j {} M ",
            num(width * k),
            match cap {
                Cap::Butt => 0,
                Cap::Round => 1,
                Cap::Square => 2,
            },
            match join {
                Join::Miter => 0,
                Join::Round => 1,
                Join::Bevel => 2,
            },
            num(miter.max(1.0))
        );
        if dash.len() >= 2 && dash.len() % 2 == 0 && dash.iter().sum::<f64>() > 0.0 {
            let d: Vec<String> = dash.iter().map(|v| num(v.max(0.0) * k)).collect();
            let _ = write!(out.s, "[{}] 0 d ", d.join(" "));
        }
        out.op(pick);
        out.op("\n");
        let reach = width * miter.max(1.0) * avg_scale(a);
        if sim.is_some() {
            let mut p = local.clone();
            p.apply_affine(a);
            out.path(&p, reach);
        } else {
            out.path_only(local);
            out.track(a.transform_rect_bbox(lb).inflate(reach, reach));
        }
        out.op("S\nQ\n");
    }

    /// A plain line in one colour (diagrams, charts, tables, packages): width and dashes in the
    /// object's units.
    #[allow(clippy::too_many_arguments)]
    fn plain_line(&mut self, out: &mut Ops, local: &BezPath, c: Rgba, width: f64, cap: Cap, join: Join, dash: &[f64], a: Affine) {
        if c.a * self.alpha <= 0.001 {
            return;
        }
        let gs = self.gs(1.0, c.a * self.alpha, self.blend, None);
        let pick = self.w.color(c, true);
        self.stroke_ops(out, local, a, width.max(0.0), cap, join, 4.0, dash, &pick, gs);
    }

    /// An object's stroke along `local`, as the renderer draws it: the line itself (or its
    /// several lines, or its motifs), then its arrowheads and markers.
    fn stroke(&mut self, out: &mut Ops, local: &BezPath, st: &StrokeStyle, bbox: Rect, a: Affine, closed: bool) {
        if !st.visible() || bbox_of(local).is_none() {
            return;
        }
        if !st.lines.is_empty() && st.motif.is_none() {
            for (path, sub) in crate::strokes::multi_lines(local, st, closed) {
                self.line(out, &path, &sub, bbox, a, closed);
            }
        } else {
            match &st.motif {
                Some(m) => {
                    if m.keep_line {
                        self.line(out, local, st, bbox, a, closed);
                    }
                    self.motifs(out, local, st, m, a);
                }
                None => self.line(out, local, st, bbox, a, closed),
            }
        }
        for (head, _) in crate::strokes::marker_shapes(local, st, closed) {
            if let Some(hb) = bbox_of(&head) {
                self.fill(out, &head, &st.paint, hb, a, Rule::NonZero);
            }
        }
    }

    /// One line: a native PDF stroke when it is one (an even width centred on the path, in a
    /// colour or a gradient); otherwise the area it covers, filled (variable widths, pens, rough
    /// edges, inside or outside a closed shape, picture paints).
    fn line(&mut self, out: &mut Ops, local: &BezPath, st: &StrokeStyle, bbox: Rect, a: Affine, closed: bool) {
        let aligned = closed && st.align != StrokeAlign::Center;
        let plain = st.width_points().is_none() && st.nib.is_none() && st.rough <= 0.0 && st.pattern == LinePattern::None;
        let res = (avg_scale(a) * 4.0).clamp(0.01, 1.0e4) as f32;
        if plain && !aligned && matches!(st.paint, Paint::Solid(_) | Paint::Linear(_) | Paint::Radial(_)) {
            // Dashes as the renderer gives them: in widths, never shorter than a tenth of a point.
            let dash: Vec<f64> = if st.dash.len() >= 2 { st.dash_spaced().iter().map(|d| (d * st.width).max(0.1)).collect() } else { vec![] };
            let (pick, gs) = match &st.paint {
                Paint::Solid(c) => {
                    if c.a * self.alpha <= 0.001 {
                        return;
                    }
                    (self.w.color(*c, true), self.gs(1.0, c.a * self.alpha, self.blend, None))
                }
                Paint::Linear(g) | Paint::Radial(g) => {
                    // The gradient spreads over the line's area and the object's box together.
                    let area = crate::strokes::stroke_area(local, st, res, closed).and_then(|ar| bbox_of(&ar)).unwrap_or(bbox);
                    let paint_box = area.union(bbox);
                    let painted = a.transform_rect_bbox(paint_box);
                    match self.gradient(g, matches!(st.paint, Paint::Radial(_)), paint_box, a, painted, true) {
                        Some(x) => x,
                        None => return,
                    }
                }
                _ => return,
            };
            self.stroke_ops(out, local, a, st.width, st.cap, st.join, st.miter, &dash, &pick, gs);
            return;
        }
        let Some(area) = crate::strokes::stroke_area(local, st, res, closed) else { return };
        let Some(ab) = bbox_of(&area) else { return };
        let paint_box = ab.union(bbox);
        if aligned {
            // Inside keeps what falls in the shape; outside, what falls out of it (the shape cut
            // out of a box round everything).
            let mut clip = if st.align == StrokeAlign::Outside { paint_box.inflate(st.width + 2.0, st.width + 2.0).to_path(0.1) } else { BezPath::new() };
            clip.extend(local.iter());
            clip.apply_affine(a);
            out.op("q\n");
            out.path_only(&clip);
            out.op("W* n\n");
            self.fill(out, &area, &st.paint, paint_box, a, Rule::NonZero);
            out.op("Q\n");
        } else {
            self.fill(out, &area, &st.paint, paint_box, a, Rule::NonZero);
        }
    }

    /// Motifs along a line (strokes.rs's `draw_motifs`, as vectors): copies one after another,
    /// one copy bent along it, or scattered copies.
    fn motifs(&mut self, out: &mut Ops, local: &BezPath, st: &StrokeStyle, m: &Motif, a: Affine) {
        let w = st.width.max(0.05);
        let (mw0, mh0) = (m.w.max(1e-6), m.h.max(1e-6));
        let h = m.size.max(0.02) * w;
        let len_one = h * mw0 / mh0;
        let tint = if m.tint && !st.paint.is_none() { Some(st.paint.clone()) } else { None };
        let place = |p: Point, d: Vec2, scale: f64, turn: f64, across: f64| -> Affine {
            let ang = if m.rotate { d.y.atan2(d.x) } else { 0.0 } + turn;
            let nrm = Vec2::new(-d.y, d.x);
            Affine::translate((p + nrm * across).to_vec2()) * Affine::rotate(ang) * Affine::scale(scale) * Affine::scale_non_uniform(len_one / mw0, h / mh0) * Affine::translate((-mw0 / 2.0, -mh0 / 2.0))
        };
        let mut rng = m.seed.wrapping_mul(2654435761).max(1);
        let mut rand = move || {
            rng ^= rng << 13;
            rng ^= rng >> 17;
            rng ^= rng << 5;
            (rng % 10_000) as f64 / 10_000.0
        };
        let mut pieces: Vec<Piece> = vec![];
        for t in Track::of(local, (w * 0.05).clamp(0.02, 0.5)) {
            let l = t.len();
            match m.mode {
                MotifMode::Stretch if m.image.is_none() => {
                    let step = mw0 / 320.0;
                    let k = h / mh0;
                    let along = |x: f64| -> f64 {
                        match m.keep_ends {
                            Some([g0, g1]) if g1 > g0 && (g0 + (mw0 - g1)) * k < l * 0.9 => {
                                let (head, tail) = (g0 * k, (mw0 - g1) * k);
                                if x <= g0 {
                                    x * k
                                } else if x >= g1 {
                                    l - (mw0 - x) * k
                                } else {
                                    head + (x - g0) / (g1 - g0) * (l - head - tail)
                                }
                            }
                            _ => x / mw0 * l,
                        }
                    };
                    for (si, s) in m.shapes.iter().enumerate() {
                        let mut b = BezPath::new();
                        for tr in Track::of(&s.path.to_bez(), mw0 / 600.0) {
                            let mut started = false;
                            for (k, q1) in tr.pts.iter().enumerate() {
                                let n = if k == 0 { 1 } else { ((q1.x - tr.pts[k - 1].x).abs().max((q1.y - tr.pts[k - 1].y).abs() * 0.25) / step).ceil().clamp(1.0, 4000.0) as usize };
                                for j in 1..=n {
                                    let q = if k == 0 { *q1 } else { tr.pts[k - 1].lerp(*q1, j as f64 / n as f64) };
                                    let (p, d) = t.point(along(q.x));
                                    let nrm = Vec2::new(-d.y, d.x);
                                    let r = p + nrm * ((q.y - mh0 / 2.0) * h / mh0);
                                    if started {
                                        b.line_to(r);
                                    } else {
                                        b.move_to(r);
                                        started = true;
                                    }
                                }
                            }
                            b.close_path();
                        }
                        pieces.push(Piece::Bent(b, si));
                    }
                }
                MotifMode::Scatter => {
                    let step = (len_one * (1.0 + m.spacing)).max(len_one * 0.05).max(0.2);
                    let mut s = step / 2.0;
                    let mut guard = 0;
                    while s < l && guard < 50_000 {
                        guard += 1;
                        let (p, d) = t.point(s);
                        let scale = (1.0 + (rand() - 0.5) * m.jitter.clamp(0.0, 1.0) * 1.2).max(0.1);
                        let turn = (rand() - 0.5) * m.jitter.clamp(0.0, 1.0) * std::f64::consts::PI;
                        let across = (rand() - 0.5) * 2.0 * m.scatter * h;
                        pieces.push(Piece::Copy(place(p, d, scale, turn, across)));
                        s += step * (0.6 + rand() * 0.8);
                    }
                }
                _ => {
                    let step = (len_one * (1.0 + m.spacing)).max(len_one * 0.05).max(0.2);
                    let n = (((l - len_one) / step).floor() as i64 + 1).max(1) as usize;
                    let n = n.min(50_000);
                    let fit = if n > 1 { (l - len_one) / (n - 1) as f64 } else { 0.0 };
                    for i in 0..n {
                        let c = if n > 1 { len_one / 2.0 + fit * i as f64 } else { l / 2.0 };
                        let (p, d) = t.point(c);
                        pieces.push(Piece::Copy(place(p, d, 1.0, 0.0, 0.0)));
                    }
                }
            }
        }
        for piece in pieces {
            match piece {
                Piece::Copy(xf) => {
                    let at = a * xf;
                    if let Some(img) = &m.image {
                        self.picture(out, img, at * Affine::scale_non_uniform(mw0 / img.w().max(1) as f64, mh0 / img.h().max(1) as f64));
                    }
                    for s in &m.shapes {
                        let shape = s.path.to_bez();
                        let Some(sb) = bbox_of(&shape) else { continue };
                        self.fill(out, &shape, tint.as_ref().unwrap_or(&s.fill), sb, at, Rule::EvenOdd);
                        if let Some((p, sw)) = &s.stroke {
                            let line = StrokeStyle { paint: tint.clone().unwrap_or_else(|| p.clone()), width: *sw, ..Default::default() };
                            self.stroke(out, &shape, &line, sb, at, is_closed(&shape));
                        }
                    }
                }
                Piece::Bent(b, si) => {
                    let Some(bb) = bbox_of(&b) else { continue };
                    let paint = tint.clone().unwrap_or_else(|| m.shapes[si].fill.clone());
                    self.fill(out, &b, &paint, bb, a, Rule::EvenOdd);
                }
            }
        }
    }

    /// An object's other fills and strokes (Appearance), in order, over its own.
    fn appearance(&mut self, out: &mut Ops, list: &[Appearance], local: &BezPath, bbox: Rect, a: Affine) {
        let closed = is_closed(local);
        for l in list {
            match l {
                Appearance::Fill(p) => self.fill(out, local, p, bbox, a, Rule::EvenOdd),
                Appearance::Stroke(s) if s.visible() => self.stroke(out, local, s, bbox, a, closed),
                _ => {}
            }
        }
    }

    // -----------------------------------------------------------------------------------------
    // Objects

    /// An object and what it holds, with every copy of its advanced repeat; `m` maps its page
    /// units to the page being written (a repeat's copy, a table cell's graphic), `force` writes a
    /// hidden layer anyway (it's in the file, its PDF layer off).
    fn node(&mut self, n: &Node, m: Affine, out: &mut Ops, scope: &mut Scope<'_>, force: bool) {
        if !n.visible && !force {
            return;
        }
        if let Some(copies) = n.repeat_instances() {
            for (t, op) in copies {
                if op <= 0.001 {
                    continue;
                }
                let mut c = n.clone();
                c.repeat = None;
                c.visible = true;
                if op < 0.999 {
                    c.opacity = (c.opacity * op).clamp(0.0, 1.0);
                }
                self.node_once(&c, m * t, out, scope);
            }
            return;
        }
        self.node_once(n, m, out, scope);
    }

    fn node_once(&mut self, n: &Node, m: Affine, out: &mut Ops, scope: &mut Scope<'_>) {
        if let Kind::Adjust(_) = n.kind {
            self.adjustment(n, out, scope);
            return;
        }
        // Layer masks, fading transparency and effects that change the object itself: a picture
        // of it alone.
        let masked = n.mask.as_ref().is_some_and(|md| md.enabled);
        if masked || n.vfx.fade.is_some() || (n.effects.any() && !under_only(&n.effects)) {
            self.raster(n, m, out);
            return;
        }
        let shadow = n.effects.any();
        let iso = n.opacity < 0.999 || n.blend != Blend::Normal;
        if iso && (shadow || !single_paint(n)) {
            // Its parts first as a group of their own, then laid on the page with its opacity and
            // blend mode, as the renderer composites it.
            let mut inner = Ops::default();
            let (a0, b0) = (self.alpha, self.blend);
            self.alpha = 1.0;
            self.blend = Blend::Normal;
            self.content(n, m, &mut inner, scope, shadow);
            self.alpha = a0;
            self.blend = b0;
            if let Some((name, b)) = self.form(inner) {
                let gs = self.gs(n.opacity * a0, n.opacity * a0, n.blend, None);
                self.invoke(out, &name, gs, b);
            }
        } else if iso {
            let (a0, b0) = (self.alpha, self.blend);
            self.alpha = a0 * n.opacity;
            self.blend = n.blend;
            self.content(n, m, out, scope, false);
            self.alpha = a0;
            self.blend = b0;
        } else {
            self.content(n, m, out, scope, shadow);
        }
    }

    /// What an object draws (its effects under it when `shadow`).
    fn content(&mut self, n: &Node, m: Affine, out: &mut Ops, scope: &mut Scope<'_>, shadow: bool) {
        if shadow {
            self.effects_under(n, m, out);
        }
        match &n.kind {
            Kind::Group => {
                // A group drawn on its own (its opacity, blend mode or effects): adjustment layers
                // in it change only it.
                if n.opacity < 0.999 || n.blend != Blend::Normal || n.effects.any() {
                    let mut sc = Scope { root: Root::Node(n, Container::Group), path: vec![], m };
                    self.children(&n.children, m, out, &mut sc);
                } else {
                    self.children(&n.children, m, out, scope);
                }
            }
            Kind::Shape(s) => self.shape(n, s, m, out),
            Kind::Text(t) => self.text(n, t, m, out),
            Kind::Pixel(p) => {
                self.picture(out, &p.raster, m * p.xf.a());
                if !n.children.is_empty() {
                    let mut sc = Scope { root: Root::Node(n, Container::Pixel), path: vec![], m };
                    self.children(&n.children, m, out, &mut sc);
                }
            }
            Kind::Adjust(_) => {}
        }
    }

    fn children(&mut self, list: &[Node], m: Affine, out: &mut Ops, scope: &mut Scope<'_>) {
        for (i, c) in list.iter().enumerate() {
            scope.path.push(i);
            self.node(c, m, out, scope, false);
            scope.path.pop();
        }
    }

    /// A shape (and the composite kinds drawn from one: tables, charts, packages, diagrams).
    fn shape(&mut self, n: &Node, s: &ShapeData, m: Affine, out: &mut Ops) {
        let raw = s.geom.to_bez();
        let lb = s.local_bounds();
        // Envelope and perspective bend the outline; the box the fill spreads over follows.
        let local = if n.vfx.warps() { n.vfx.warp_path(&raw, lb) } else { raw };
        let bbox = if n.vfx.warps() { n.vfx.warped_box(lb) } else { lb };
        let a = m * s.xf.a();
        let contour_steps = n.vfx.contour.as_ref().map(|c| crate::contour::page_steps(&local, s, c, a));
        let contour_out = n.vfx.contour.as_ref().is_some_and(|c| c.dir == 0);
        let contour_w = s.stroke.width.max(0.1) * avg_scale(a);
        if contour_out {
            for (p, f, o) in contour_steps.iter().flatten() {
                if let Some(f) = f {
                    self.solid(out, p, *f, Rule::EvenOdd);
                }
                if let Some(o) = o {
                    self.plain_line(out, p, *o, contour_w, Cap::Butt, Join::Round, &[], Affine::IDENTITY);
                }
            }
        }
        if let Some(e) = n.vfx.extrude.as_ref().filter(|e| !e.front) {
            self.extrusion(out, &local, Some(&s.stroke), s.fill.main_color(), crate::vfx::paint_opaque(&s.fill) && n.fill_opacity >= 0.999, e, a);
        }
        if let Geom::Code(c) = &s.geom {
            if c.bg.a > 0.0 {
                let mut r = kurbo::Shape::to_path(&lb, 0.1);
                r.apply_affine(a);
                self.solid(out, &r, c.bg, Rule::NonZero);
            }
        }
        match &s.geom {
            Geom::Table(t) => {
                self.table(out, &t.shown(), a);
                return;
            }
            Geom::Chart(c) => {
                self.fill(out, &local, &s.fill, bbox, a, Rule::EvenOdd);
                if s.stroke.visible() {
                    self.stroke(out, &local, &s.stroke, bbox, a, true);
                }
                let fonts = self.fonts;
                let built = match c.built_now() {
                    Some(b) => b.clone(),
                    None => std::sync::Arc::new(c.build(fonts)),
                };
                let faces = crate::chart::Faces::new(fonts, &c.font);
                self.prims(out, &built.prims, a, &faces, Rule::EvenOdd, 0.0);
                self.appearance(out, &n.appearance, &local, bbox, a);
                return;
            }
            Geom::Pack(p) => {
                self.fill(out, &local, &s.fill, bbox, a, Rule::EvenOdd);
                let fonts = self.fonts;
                let net = p.net(fonts);
                let faces = crate::chart::Faces::new(fonts, crate::text::DEFAULT_FAMILY);
                // Hairlines stay visible: a quarter of a point at least.
                self.prims(out, &net.prims, a, &faces, Rule::NonZero, 0.25 / avg_scale(a));
                return;
            }
            Geom::Diagram(d) => {
                self.fill(out, &local, &s.fill, bbox, a, Rule::EvenOdd);
                self.diagram(out, d, a);
                return;
            }
            _ => {}
        }
        // The fill's and the stroke's own blend modes (the object's when Normal).
        let b0 = self.blend;
        if n.fill_blend != Blend::Normal {
            self.blend = n.fill_blend;
        }
        self.fill(out, &local, &s.fill, bbox, a, Rule::EvenOdd);
        self.blend = b0;
        if !n.children.is_empty() {
            // Content placed in the frame, clipped to its shape.
            let mut clip = local.clone();
            clip.apply_affine(a);
            if bbox_of(&clip).is_some() {
                out.op("q\n");
                out.path_only(&clip);
                out.op("W* n\n");
                let mut sc = Scope { root: Root::Node(n, Container::Frame), path: vec![], m };
                self.children(&n.children, m, out, &mut sc);
                out.op("Q\n");
            }
        }
        if s.stroke.visible() {
            let closed = is_closed(&local);
            if n.stroke_blend != Blend::Normal {
                self.blend = n.stroke_blend;
            }
            self.stroke(out, &local, &s.stroke, bbox, a, closed);
            self.blend = b0;
        }
        self.appearance(out, &n.appearance, &local, bbox, a);
        // A contour's inside steps, over the object.
        if !contour_out {
            for (p, f, o) in contour_steps.iter().flatten() {
                if let Some(f) = f {
                    self.solid(out, p, *f, Rule::EvenOdd);
                }
                if let Some(o) = o {
                    self.plain_line(out, p, *o, contour_w, Cap::Butt, Join::Round, &[], Affine::IDENTITY);
                }
            }
        }
        // An extrusion in front of the object covers it; its near face is the object itself.
        if let Some(e) = n.vfx.extrude.as_ref().filter(|e| e.front) {
            self.extrusion(out, &local, Some(&s.stroke), s.fill.main_color(), crate::vfx::paint_opaque(&s.fill) && n.fill_opacity >= 0.999, e, a);
            if let Some(f) = crate::vfx::extrusion_far(&local, Some(&s.stroke), e, (0.1 / avg_scale(a)).max(0.01)) {
                self.fill(out, &local, &s.fill, bbox, a * f, Rule::EvenOdd);
                if s.stroke.visible() {
                    self.stroke(out, &local, &s.stroke, bbox, a * f, is_closed(&local));
                }
            }
        }
    }

    /// An extrusion's faces as the screen draws them (vfx.rs's `extrusion_faces`): each side
    /// sealed with a hairline of its own colour so no seam shows between faces, the shaded ones
    /// as gradients.
    fn extrusion(&mut self, out: &mut Ops, local: &BezPath, stroke: Option<&StrokeStyle>, fill: Option<Rgba>, opaque: bool, e: &Extrude, a: Affine) {
        let faces = crate::vfx::extrusion_faces(local, stroke, fill, opaque, e, (0.1 / avg_scale(a)).max(0.01));
        for f in faces {
            let mut b = f.path.clone();
            b.apply_affine(a);
            if f.cap {
                self.solid(out, &b, f.color, Rule::EvenOdd);
                continue;
            }
            let Some((p0, p1, c1)) = f.shaded else {
                self.sealed(out, &b, f.color);
                continue;
            };
            // Shaded from the object's end to the far one: the same gradient fills and seals it.
            let Some(bx) = bbox_of(&f.path) else { continue };
            let (w, h) = (bx.width().max(1e-9), bx.height().max(1e-9));
            let uv = |q: Point| [(q.x - bx.x0) / w, (q.y - bx.y0) / h];
            let g = Gradient { stops: vec![(0.0, f.color), (1.0, c1)], start: uv(p0), end: uv(p1), ..Gradient::linear(f.color, c1) };
            let area = a.transform_rect_bbox(bx);
            let (Some((fill_pick, fill_gs)), Some((stroke_pick, stroke_gs))) = (self.gradient(&g, false, bx, a, area, false), self.gradient(&g, false, bx, a, area, true)) else {
                self.sealed(out, &b, f.color.lerp(c1, 0.5));
                continue;
            };
            out.op("q ");
            for gs in [fill_gs, stroke_gs].into_iter().flatten() {
                out.op(&format!("/{gs} gs "));
            }
            out.op(&format!("{fill_pick} {stroke_pick} 0.25 w 1 j\n"));
            out.path(&b, 0.25);
            out.op("B\nQ\n");
        }
    }

    /// A chart's (or a package's) pieces: filled shapes, lines and single lines of text.
    fn prims(&mut self, out: &mut Ops, prims: &[crate::chart::Prim], a: Affine, faces: &crate::chart::Faces, rule: Rule, min_w: f64) {
        for p in prims {
            match p {
                crate::chart::Prim::Fill { path, color } => {
                    let mut q = path.clone();
                    q.apply_affine(a);
                    self.solid(out, &q, *color, rule);
                }
                crate::chart::Prim::Line { path, color, width, dash } => {
                    let d: Vec<f64> = dash.map(|(on, off)| vec![on, off]).unwrap_or_default();
                    self.plain_line(out, path, *color, width.max(min_w), Cap::Butt, Join::Round, &d, a);
                }
                crate::chart::Prim::Text(t) => {
                    let Some(face) = faces.get(t.bold) else { continue };
                    let at = a * Affine::translate(t.at.to_vec2()) * Affine::rotate(t.angle) * Affine::translate((-t.align * t.width, 0.0));
                    let path = shaped(face, &t.text, t.size, at);
                    self.solid(out, &path, t.color, Rule::NonZero);
                }
            }
        }
    }

    /// A diagram as graph.rs draws it: its lines (dashed, with arrowheads), its nodes' shapes
    /// and text, folded nodes' badges and the lines' labels.
    fn diagram(&mut self, out: &mut Ops, d: &crate::graph::Diagram, a: Affine) {
        use crate::graph::{edge_body, edge_heads, fold_badge, line_places, node_band, node_outline, node_rules, NodeShape};
        let fonts = self.fonts;
        let laid = match d.laid_now() {
            Some(l) => l.clone(),
            None => std::sync::Arc::new(crate::graph::layout(d, fonts)),
        };
        let regular = fonts.face(&d.font, "Regular");
        let bold = fonts.face(&d.font, "Bold").or_else(|| regular.clone());
        // What it draws besides (a Gantt's grid and bars, an Ishikawa's spine), under the lines.
        for dc in &laid.decor {
            if let Some(c) = dc.fill {
                let mut p = dc.path.clone();
                p.apply_affine(a);
                self.solid(out, &p, c, Rule::NonZero);
            }
            if let Some((c, w)) = dc.stroke {
                self.plain_line(out, &dc.path, c, w, Cap::Butt, Join::Miter, &dc.dash, a);
            }
        }
        for e in &laid.edges {
            let dash: Vec<f64> = if !e.pattern.is_empty() {
                e.pattern.iter().map(|v| (v * e.width).max(0.1)).collect()
            } else if e.dashed {
                vec![e.width * 4.0, e.width * 3.0]
            } else if e.dotted {
                vec![0.01, (e.width * 2.4).max(2.0)]
            } else {
                vec![]
            };
            self.plain_line(out, &edge_body(e), e.color, e.width, Cap::Round, Join::Round, &dash, a);
            for head in edge_heads(e) {
                let mut h = head;
                h.apply_affine(a);
                self.solid(out, &h, e.color, Rule::NonZero);
            }
        }
        for n in &laid.nodes {
            let outline = node_outline(n);
            // Turned round its middle as it says.
            let na = if n.rotate.abs() > 0.01 { a * Affine::rotate_about(n.rotate.to_radians(), n.rect.center()) } else { a };
            match n.shape {
                NodeShape::Underline if n.path.is_none() => self.plain_line(out, &outline, n.accent, n.accent_w, Cap::Round, Join::Miter, &[], na),
                NodeShape::Plain if n.path.is_none() => {}
                _ => {
                    match &n.paint {
                        Some(p) => self.fill(out, &outline, p, n.rect, na, Rule::NonZero),
                        None => {
                            let mut o = outline.clone();
                            o.apply_affine(na);
                            self.solid(out, &o, n.fill, Rule::NonZero);
                        }
                    }
                    // An entity's name band and the rules between compartments.
                    if let Some((band, c)) = node_band(n) {
                        let mut b = band;
                        b.apply_affine(na);
                        self.solid(out, &b, c, Rule::NonZero);
                    }
                    let line_c = n.outline.as_ref().and_then(|s| s.paint.main_color()).unwrap_or(n.stroke);
                    for rule in node_rules(n) {
                        self.plain_line(out, &rule, line_c, 1.0, Cap::Butt, Join::Miter, &[], na);
                    }
                    match &n.outline {
                        Some(st) => self.stroke(out, &outline, st, n.rect, na, true),
                        None => self.plain_line(out, &outline, n.stroke, 1.0, Cap::Butt, Join::Miter, &[], na),
                    }
                }
            }
            for (l, at) in n.lines.iter().zip(line_places(n)) {
                let style = match (l.bold, l.italic) {
                    (true, true) => "Bold Italic",
                    (true, false) => "Bold",
                    (false, true) => "Italic",
                    _ => "Regular",
                };
                let own = n.font.as_ref().and_then(|f| fonts.face(f, style).or_else(|| fonts.face(f, if l.bold { "Bold" } else { "Regular" })).or_else(|| fonts.face(f, "Regular")));
                let face = own.or_else(|| if l.bold { bold.clone() } else { regular.clone() });
                let Some(face) = face else { break };
                let base = at.y + diagram_baseline(l, &face);
                let path = shaped(&face, &l.text, l.size, na * Affine::translate((at.x, base)));
                self.solid(out, &path, l.ink.unwrap_or(n.ink), Rule::NonZero);
            }
            // Folded: a badge with how many ideas it hides.
            if n.hidden > 0 {
                let c = fold_badge(n);
                let circle = kurbo::Circle::new(c, 7.5).to_path(0.1);
                let mut cp = circle.clone();
                cp.apply_affine(a);
                self.solid(out, &cp, Rgba::WHITE, Rule::NonZero);
                self.plain_line(out, &circle, n.accent, 1.5, Cap::Butt, Join::Miter, &[], a);
                if let Some(face) = regular.as_ref() {
                    let label = if n.hidden > 99 { "99+".to_string() } else { n.hidden.to_string() };
                    let size = 8.5;
                    let w: f64 = face.shape(&label).iter().map(|g| g.adv).sum::<f64>() * size;
                    let path = shaped(face, &label, size, a * Affine::translate((c.x - w / 2.0, c.y + size * 0.36)));
                    self.solid(out, &path, n.accent, Rule::NonZero);
                }
            }
        }
        // The lines' labels, on a white pill.
        for e in &laid.edges {
            if e.label.is_empty() {
                continue;
            }
            let Some(face) = regular.as_ref() else { break };
            let size = d.size * 0.85;
            let w: f64 = face.shape(&e.label).iter().map(|g| g.adv).sum::<f64>() * size;
            let pill = kurbo::RoundedRect::from_rect(Rect::from_center_size(e.label_at, (w + 10.0, size * 1.5)), size * 0.75).to_path(0.1);
            let mut pp = pill.clone();
            pp.apply_affine(a);
            self.solid(out, &pp, Rgba::WHITE, Rule::NonZero);
            self.plain_line(out, &pill, e.color, 0.8, Cap::Butt, Join::Miter, &[], a);
            let path = shaped(face, &e.label, size, a * Affine::translate((e.label_at.x - w / 2.0, e.label_at.y + size * 0.35)));
            self.solid(out, &path, Rgba::hex(DIAGRAM_INK), Rule::NonZero);
        }
        // The diagram's own texts (a Gantt's weeks and days).
        for lb in &laid.labels {
            let face = if lb.bold { bold.as_ref() } else { regular.as_ref() };
            let Some(face) = face else { break };
            let w: f64 = face.shape(&lb.text).iter().map(|g| g.adv).sum::<f64>() * lb.size;
            let path = shaped(face, &lb.text, lb.size, a * Affine::translate((lb.at.x - w * lb.align, lb.at.y)));
            self.solid(out, &path, lb.color, Rule::NonZero);
        }
    }

    /// A table as tables.rs draws it (the same plan): its fills, the pictures and graphics in its
    /// cells, each cell's text in its own type clipped to the cell, and the lines along the
    /// cells in their styles.
    fn table(&mut self, out: &mut Ops, t: &TableData, a: Affine) {
        let fonts = self.fonts;
        let rect = |r: Rect| {
            let mut p = r.to_path(0.1);
            p.apply_affine(a);
            p
        };
        let plan = crate::tables::plan(t, fonts);
        for (r, c) in &plan.fills {
            self.solid(out, &rect(*r), *c, Rule::NonZero);
        }
        // Pictures and graphics, fitted into their cells.
        for o in &t.objects {
            if o.row >= t.rows || o.col >= t.cols || t.covered(o.row, o.col) {
                continue;
            }
            let cell = t.span_rect(o.row, o.col);
            let inner = t.cell_inner(o.row, o.col);
            if inner.width() <= 1.0 || inner.height() <= 1.0 {
                continue;
            }
            let (own, pixels) = match &o.content {
                CellContent::Image(r) => (Rect::new(0.0, 0.0, r.w() as f64, r.h() as f64), true),
                CellContent::Graphic(n) => match n.page_bounds() {
                    Some(b) if b.width() > 0.0 && b.height() > 0.0 => (b, false),
                    _ => continue,
                },
            };
            let (at, shown) = o.placement(own, inner, pixels);
            out.op("q\n");
            out.path_only(&rect(cell));
            out.op("W n\n");
            if o.crop.iter().any(|v| *v > 0.0) {
                let mut crop = shown.to_path(0.1);
                crop.apply_affine(a * at);
                out.path_only(&crop);
                out.op("W n\n");
            }
            match &o.content {
                CellContent::Image(r) => self.picture(out, r, a * at),
                CellContent::Graphic(n) => {
                    // The graphic on its own: an adjustment layer in it changes only it.
                    let mut holder = Node::new(0, "", Kind::Group);
                    holder.children = vec![(**n).clone()];
                    let mut sc = Scope { root: Root::Node(&holder, Container::Group), path: vec![], m: a * at };
                    self.children(&holder.children, a * at, out, &mut sc);
                }
            }
            out.op("Q\n");
        }
        // Each cell's text (what formulas compute), clipped to the cell.
        for ct in &plan.texts {
            let mut letters = BezPath::new();
            for (run, x, y) in &ct.runs {
                letters.extend(shaped(&ct.font, run, ct.size, a * Affine::translate((*x, *y))));
            }
            if bbox_of(&letters).is_some() {
                out.op("q\n");
                out.path_only(&rect(ct.clip));
                out.op("W n\n");
                self.solid(out, &letters, ct.color, Rule::NonZero);
                out.op("Q\n");
            }
        }
        // The lines along the cells, each in its style.
        for l in &plan.lines {
            self.plain_line(out, &l.path, l.color, l.width, if l.square { Cap::Square } else { Cap::Butt }, Join::Miter, &l.dashes, a);
        }
    }

    /// A text frame (or artistic text, or text on a path): its fill, its letters as outlines
    /// (paragraph shading behind them, underlines over them), Appearance on the letters, its
    /// stroke and its column rules.
    fn text(&mut self, n: &Node, t: &TextData, m: Affine, out: &mut Ops) {
        let (tab, doc, fonts) = (self.tab, self.doc, self.fonts);
        let fx = m * t.xf.a();
        let rect = Rect::new(0.0, 0.0, t.w, t.h);
        // Text on a path: the frame's fill and stroke draw the path itself.
        let (frame_path, frame_closed) = match &t.opts.path {
            Some(tp) => (tp.path.to_bez(), tp.path.subs.first().is_some_and(|s| s.closed)),
            None => (rect.to_path(0.1), true),
        };
        let frame_path = if n.vfx.warps() { n.vfx.warp_path(&frame_path, rect) } else { frame_path };
        self.fill(out, &frame_path, &t.fill, rect, fx, Rule::EvenOdd);
        if n.vfx.warps() {
            // Bent by an envelope or perspective: every letter's outline bent with the box.
            if let Some(fl) = tab.layouts.get(&t.story).and_then(|l| l.frame(n.id)) {
                for g in &fl.glyphs {
                    let Some(gp) = g.font.glyph_path(g.gid) else { continue };
                    let mut b = crate::strokes::skia_to_bez(&gp);
                    b.apply_affine(crate::text::glyph_affine(Affine::IDENTITY, g));
                    let mut warped = n.vfx.warp_path(&b, rect);
                    warped.apply_affine(fx);
                    self.solid(out, &warped, g.color, Rule::NonZero);
                }
                for d in &fl.decos {
                    let r = Rect::new(d.x0, d.y - d.thick / 2.0, d.x1, d.y + d.thick / 2.0);
                    let mut warped = n.vfx.warp_path(&r.to_path(0.1), rect);
                    warped.apply_affine(fx);
                    self.solid(out, &warped, d.color, Rule::NonZero);
                }
            }
            if t.stroke.visible() {
                self.stroke(out, &frame_path, &t.stroke, rect, fx, frame_closed);
            }
            return;
        }
        // Master items show this page's number where their text has "#".
        let numbered = self.number.and_then(|num| {
            let s = doc.story(t.story)?;
            s.paras.iter().any(|p| p.text.contains('#') || p.text.contains(crate::model::FIELD_PAGE)).then(|| crate::text::layout_story(doc, fonts, &numbered_story(s, num)))
        });
        let fl = match &numbered {
            Some(l) => l.frame(n.id),
            None => tab.layouts.get(&t.story).and_then(|l| l.frame(n.id)),
        };
        if let Some(fl) = fl {
            self.letters(out, fl, fx);
            if !n.appearance.is_empty() {
                let letters = crate::render::glyph_outline(fl);
                let lb = bbox_of(&letters).unwrap_or(rect);
                self.appearance(out, &n.appearance, &letters, lb, fx);
            }
        }
        if t.stroke.visible() {
            self.stroke(out, &frame_path, &t.stroke, rect, fx, frame_closed);
        }
        // Lines between the columns.
        if let Some((w, c)) = t.opts.col_rule.filter(|_| t.columns > 1) {
            let cols = crate::compose::frame_columns(t);
            for pair in cols.windows(2) {
                let x = (pair[0].1 + pair[1].0) / 2.0;
                let (y0, y1) = (pair[0].2, pair[0].3.min(t.h));
                let mut l = BezPath::new();
                l.move_to((x, y0));
                l.line_to((x, y1));
                self.plain_line(out, &l, c, w.max(0.1), Cap::Butt, Join::Miter, &[], fx);
            }
        }
    }

    /// A frame's letters as filled outlines (one path for each run of one colour), with the
    /// paragraph shading behind them and the underlines and strike-throughs over them.
    fn letters(&mut self, out: &mut Ops, fl: &crate::text::FrameLayout, fx: Affine) {
        for f in &fl.fills {
            let mut p = f.rect.to_path(0.1);
            p.apply_affine(fx);
            self.solid(out, &p, f.color, Rule::NonZero);
        }
        let mut run: Option<(Rgba, BezPath)> = None;
        for g in &fl.glyphs {
            let Some(gp) = g.font.glyph_path(g.gid) else { continue };
            let mut b = crate::strokes::skia_to_bez(&gp);
            b.apply_affine(crate::text::glyph_affine(fx, g));
            match &mut run {
                Some((c, path)) if *c == g.color => path.extend(b),
                _ => {
                    if let Some((c, path)) = run.take() {
                        self.solid(out, &path, c, Rule::NonZero);
                    }
                    run = Some((g.color, b));
                }
            }
        }
        if let Some((c, path)) = run {
            self.solid(out, &path, c, Rule::NonZero);
        }
        for d in &fl.decos {
            let mut p = Rect::new(d.x0, d.y - d.thick / 2.0, d.x1, d.y + d.thick / 2.0).to_path(0.1);
            p.apply_affine(fx);
            self.solid(out, &p, d.color, Rule::NonZero);
        }
    }

    // -----------------------------------------------------------------------------------------
    // Pictures of what PDF can't draw

    /// The page box a picture of `n` covers (with its effects' reach, within the page and its
    /// bleed), its pixels per point and its size in pixels.
    fn raster_frame(&self, n: &Node, m: Affine) -> Option<(Rect, f64, u32, u32)> {
        let b0 = n.page_bounds()?;
        let reach = fx_reach(&n.effects) + 2.0;
        self.box_pixels(m.transform_rect_bbox(b0.inflate(reach, reach)).intersect(self.keep))
    }

    /// The pixels per point and size in pixels of a picture of a page box.
    fn box_pixels(&self, b: Rect) -> Option<(Rect, f64, u32, u32)> {
        if !(b.width() >= 0.01 && b.height() >= 0.01) {
            return None;
        }
        let k = (self.w.ppi / 72.0).min(MAX_SIDE / b.width().max(b.height())).min((MAX_PIXELS / (b.width() * b.height())).sqrt());
        Some((b, k, (b.width() * k).ceil().max(1.0) as u32, (b.height() * k).ceil().max(1.0) as u32))
    }

    /// An object drawn by the renderer alone (with its effects, mask and fading), as a picture
    /// laid on the page with its opacity and blend mode.
    fn raster(&mut self, n: &Node, m: Affine, out: &mut Ops) {
        let mut c = n.clone();
        c.opacity = 1.0;
        c.blend = Blend::Normal;
        c.repeat = None;
        c.visible = true;
        let Some((b, k, pw, ph)) = self.raster_frame(&c, m) else { return };
        let Some(mut pm) = tiny_skia::Pixmap::new(pw, ph) else { return };
        let ctx = self.ctx();
        crate::render::render_node(&ctx, &c, &mut pm, Affine::scale(k) * Affine::translate((-b.x0, -b.y0)) * m, None);
        if pm.pixels().iter().all(|p| p.alpha() == 0) {
            return;
        }
        let (name, w, h) = self.image(&pm, None);
        let gs = self.gs(n.opacity * self.alpha, n.opacity * self.alpha, if n.blend != Blend::Normal { n.blend } else { self.blend }, None);
        self.place(out, &name, w, h, Affine::translate((b.x0, b.y0)) * Affine::scale(1.0 / k), gs);
    }

    /// A drop shadow, an outer glow or an outline round an object that stays vectors: a picture
    /// of what they add under it (the object drawn with them, less the object drawn without).
    fn effects_under(&mut self, n: &Node, m: Affine, out: &mut Ops) {
        let mut with = n.clone();
        with.opacity = 1.0;
        with.blend = Blend::Normal;
        with.repeat = None;
        with.visible = true;
        let mut without = with.clone();
        without.effects = Effects::default();
        let Some((b, k, pw, ph)) = self.raster_frame(&with, m) else { return };
        let (Some(mut full), Some(mut own)) = (tiny_skia::Pixmap::new(pw, ph), tiny_skia::Pixmap::new(pw, ph)) else { return };
        let ctx = self.ctx();
        let xf = Affine::scale(k) * Affine::translate((-b.x0, -b.y0)) * m;
        crate::render::render_node(&ctx, &with, &mut full, xf, None);
        crate::render::render_node(&ctx, &without, &mut own, xf, None);
        // With the object `own` laid over the picture `u`, it must give `full`: where the object
        // covers a part `ao`, u = (full − own) / (1 − ao).
        let Some(mut under) = tiny_skia::Pixmap::new(pw, ph) else { return };
        let mut any = false;
        for (u, (f, o)) in under.pixels_mut().iter_mut().zip(full.pixels().iter().zip(own.pixels())) {
            let ao = o.alpha() as f32 / 255.0;
            if ao >= 0.999 {
                continue;
            }
            let k = 1.0 / (1.0 - ao);
            let ch = |x: u8, y: u8| ((x as f32 - y as f32) * k).round().clamp(0.0, 255.0) as u8;
            let al = ch(f.alpha(), o.alpha());
            if al == 0 {
                continue;
            }
            any = true;
            *u = tiny_skia::PremultipliedColorU8::from_rgba(ch(f.red(), o.red()).min(al), ch(f.green(), o.green()).min(al), ch(f.blue(), o.blue()).min(al), al).unwrap_or(tiny_skia::PremultipliedColorU8::TRANSPARENT);
        }
        if !any {
            return;
        }
        let (name, w, h) = self.image(&under, None);
        self.place(out, &name, w, h, Affine::translate((b.x0, b.y0)) * Affine::scale(1.0 / k), None);
    }

    /// An adjustment layer: what it changes (everything drawn before it where it reaches: the
    /// page, or the isolated object it's in), drawn by the renderer with it applied, as a picture
    /// over those objects (which stay in the file, under it).
    fn adjustment(&mut self, n: &Node, out: &mut Ops, scope: &Scope<'_>) {
        let doc = self.doc;
        let page = &doc.pages[self.index];
        let ctx = self.ctx();
        // Where it reaches: within its mask's box when it has one.
        let mask_box = n.mask.as_ref().filter(|md| md.enabled).map(|md| md.xf.a().transform_rect_bbox(Rect::new(0.0, 0.0, md.raster.w() as f64, md.raster.h() as f64)));
        let clip = |r: Rect| mask_box.map(|mb| mb.intersect(r)).unwrap_or(r);
        match &scope.root {
            Root::Page { master } => {
                let Some((b, k, pw, ph)) = self.box_pixels(clip(page.rect()).intersect(self.keep)) else { return };
                let Some(mut pm) = tiny_skia::Pixmap::new(pw, ph) else { return };
                let xf = Affine::scale(k) * Affine::translate((-b.x0, -b.y0));
                // The paper, the master's items and the page's own, as far as the adjustment.
                if let Some(bg) = page.bg.filter(|c| c.a > 0.0) {
                    if let Some(sp) = crate::render::to_skia_path(&page.rect().to_path(0.1)) {
                        let mut paint = tiny_skia::Paint::default();
                        paint.set_color(crate::render::skia_color(bg));
                        pm.fill_path(&sp, &paint, tiny_skia::FillRule::Winding, crate::render::skia_xf(xf), None);
                    }
                }
                let master_page = page.master.and_then(|mi| doc.masters.get(mi));
                ctx.page_number.set(Some(doc.page_number(self.index)));
                let mut layers = match (master, master_page) {
                    (true, Some(mp)) => prune(&mp.layers, &scope.path),
                    (false, Some(mp)) => mp.layers.clone(),
                    _ => vec![],
                };
                if *master {
                    if let Some(l) = scope.path.first().and_then(|i| layers.get_mut(*i)) {
                        l.visible = true;
                    }
                }
                for l in &layers {
                    crate::render::render_node(&ctx, l, &mut pm, xf, None);
                }
                if !*master {
                    ctx.page_number.set(None);
                    layers = prune(&page.layers, &scope.path);
                    if let Some(l) = scope.path.first().and_then(|i| layers.get_mut(*i)) {
                        l.visible = true;
                    }
                    for l in &layers {
                        crate::render::render_node(&ctx, l, &mut pm, xf, None);
                    }
                }
                let (name, w, h) = self.image(&pm, None);
                self.place(out, &name, w, h, Affine::translate((b.x0, b.y0)) * Affine::scale(1.0 / k), None);
            }
            Root::Node(c, kind) => {
                let mut g = match kind {
                    Container::Group | Container::Pixel => {
                        let mut g = (*c).clone();
                        g.children = prune(&c.children, &scope.path);
                        g
                    }
                    Container::Frame => {
                        let mut g = Node::new(0, "", Kind::Group);
                        g.children = prune(&c.children, &scope.path);
                        g
                    }
                };
                g.opacity = 1.0;
                g.blend = Blend::Normal;
                g.visible = true;
                g.repeat = None;
                g.effects = Effects::default();
                g.mask = None;
                g.vfx.fade = None;
                let Some(own) = g.page_bounds() else { return };
                let Some((b, k, pw, ph)) = self.box_pixels(scope.m.transform_rect_bbox(clip(own)).intersect(self.keep)) else { return };
                let Some(mut pm) = tiny_skia::Pixmap::new(pw, ph) else { return };
                crate::render::render_node(&ctx, &g, &mut pm, Affine::scale(k) * Affine::translate((-b.x0, -b.y0)) * scope.m, None);
                let (name, w, h) = self.image(&pm, None);
                self.place(out, &name, w, h, Affine::translate((b.x0, b.y0)) * Affine::scale(1.0 / k), None);
            }
        }
    }

    /// A PDF layer (optional content group) in this page's resources; returns its name there
    /// and its object.
    fn ocg(&mut self, name: &str) -> (String, usize) {
        let id = self.w.add(format!("<< /Type /OCG /Name {} /Usage << /CreatorInfo << /Creator (PressCraft) /Subtype /Artwork >> >> >>", text_string(name)));
        let n = format!("oc{}", self.res.props.len() + 1);
        self.res.props.push((n.clone(), id));
        (n, id)
    }
}

/// Writes page `i`: its content (the paper when it isn't white, the master's items and the
/// page's own layers, each in its PDF layer), its resources and the page object. Returns the
/// page object and its PDF layers (object, shown) in the order they're drawn.
/// The linked text on page `i`: each address and the box (page units) of each piece of a line.
fn page_links(tab: &DocTab, i: usize) -> Vec<(String, Rect)> {
    let doc = &tab.doc;
    let mut out: Vec<(String, Rect)> = vec![];
    for s in &doc.stories {
        if !s.paras.iter().any(|p| p.runs.iter().any(|r| r.fmt.link.is_some())) {
            continue;
        }
        let Some(l) = tab.layouts.get(&s.id) else { continue };
        for f in &l.frames {
            if doc.find(f.node).is_none_or(|np| np.master || np.page != i) {
                continue;
            }
            let xf = match doc.get(f.node).map(|n| &n.kind) {
                Some(Kind::Text(t)) => t.xf.a(),
                _ => continue,
            };
            for line in &f.lines {
                let Some(p) = s.paras.get(line.para) else { continue };
                let mut k = line.start;
                while k < line.end {
                    let Some(url) = p.fmt_at(k).link.clone() else {
                        k += 1;
                        continue;
                    };
                    let a = k;
                    while k < line.end && p.fmt_at(k).link.as_deref() == Some(url.as_str()) {
                        k += 1;
                    }
                    let (x0, x1) = (line.carets.get(a - line.start).copied().unwrap_or(0.0), line.carets.get(k - line.start).copied().unwrap_or(0.0));
                    if x1 > x0 {
                        out.push((url, xf.transform_rect_bbox(Rect::new(x0, line.top, x1, line.bottom))));
                    }
                }
            }
        }
    }
    out
}

fn write_page(w: &mut Writer, tab: &DocTab, fonts: &FontDb, i: usize, parent: usize) -> (usize, Vec<(usize, bool)>) {
    let doc = &tab.doc;
    let page = &doc.pages[i];
    let size = |v: f64| if v.is_finite() { v.max(1.0) } else { 1.0 };
    let (pw, ph) = (size(page.w), size(page.h));
    let page_id = w.reserve();
    let res_id = w.reserve();
    let reach = doc.bleed.max(0.0) + 36.0;
    let mut em = Em {
        w: &mut *w,
        tab,
        doc,
        fonts,
        res: Res::new(res_id),
        index: i,
        h: ph,
        flip: Affine::new([1.0, 0.0, 0.0, -1.0, 0.0, ph]),
        alpha: 1.0,
        blend: Blend::Normal,
        number: None,
        keep: Rect::new(-reach, -reach, pw + reach, ph + reach),
    };
    let mut out = Ops::default();
    // From here on the page's own units: from its top-left corner, downwards.
    let _ = writeln!(out.s, "1 0 0 -1 0 {} cm", num(ph));
    // The paper: white is the PDF's own; another colour is painted.
    if let Some(bg) = page.bg {
        let white = bg.r >= 0.999 && bg.g >= 0.999 && bg.b >= 0.999 && bg.a >= 0.999;
        if bg.a > 0.0 && !white {
            em.solid(&mut out, &Rect::new(0.0, 0.0, pw, ph).to_path(0.1), bg, Rule::NonZero);
        }
    }
    let mut layers = vec![];
    // The master's items, with this page's number.
    em.number = Some(doc.page_number(i));
    if let Some(master) = page.master.and_then(|mi| doc.masters.get(mi)) {
        for (k, layer) in master.layers.iter().enumerate() {
            let (name, id) = em.ocg(&format!("{} · {}", master.name, layer.name));
            layers.push((id, layer.visible));
            let _ = writeln!(out.s, "/OC /{name} BDC");
            let mut sc = Scope { root: Root::Page { master: true }, path: vec![k], m: Affine::IDENTITY };
            em.node(layer, Affine::IDENTITY, &mut out, &mut sc, true);
            out.op("EMC\n");
        }
    }
    em.number = None;
    for (k, layer) in page.layers.iter().enumerate() {
        let (name, id) = em.ocg(&layer.name);
        layers.push((id, layer.visible));
        let _ = writeln!(out.s, "/OC /{name} BDC");
        let mut sc = Scope { root: Root::Page { master: false }, path: vec![k], m: Affine::IDENTITY };
        em.node(layer, Affine::IDENTITY, &mut out, &mut sc, true);
        out.op("EMC\n");
    }
    let res = std::mem::replace(&mut em.res, Res::new(0));
    let contents = w.add_stream("", out.s.as_bytes(), true);
    w.set(res_id, res.dict());
    // A page with transparency says how it composites (in the document's colour space).
    let group = if res.transparency { format!(" /Group << /S /Transparency /CS /{} >>", if doc.color_mode == ColorMode::Cmyk { "DeviceCMYK" } else { "DeviceRGB" }) } else { String::new() };
    // Hyperlinks: a link annotation over each piece of linked text on the page.
    let mut annots = vec![];
    for (url, r) in if w.links { page_links(tab, i) } else { vec![] } {
        let esc: String = url.chars().filter(|c| c.is_ascii() && !c.is_ascii_control()).map(|c| if c == '(' || c == ')' || c == '\\' { format!("\\{c}") } else { c.to_string() }).collect();
        annots.push(w.add(format!("<< /Type /Annot /Subtype /Link /Rect [{} {} {} {}] /Border [0 0 0] /A << /S /URI /URI ({esc}) >> >>", num(r.x0), num(ph - r.y1), num(r.x1), num(ph - r.y0))));
    }
    let annots = if annots.is_empty() { String::new() } else { format!(" /Annots [{}]", refs(annots.iter().copied())) };
    // For print: the trimmed page and its bleed round it (objects reaching into the bleed show).
    let boxes = match w.bleed {
        Some(b) => {
            let b = b.max(0.0);
            let bleed = format!("[{} {} {} {}]", num(-b), num(-b), num(pw + b), num(ph + b));
            format!(" /MediaBox {bleed} /BleedBox {bleed} /TrimBox [0 0 {} {}]", num(pw), num(ph))
        }
        None => format!(" /MediaBox [0 0 {} {}]", num(pw), num(ph)),
    };
    let extra = w.first_page_extra.take().unwrap_or_default();
    w.set(page_id, format!("<< /Type /Page /Parent {parent} 0 R{boxes} /Resources {res_id} 0 R /Contents {contents} 0 R{group}{annots}{extra} >>"));
    (page_id, layers)
}

/// A vector PDF 1.7 of `pages` (indices into the document's pages), optionally carrying
/// PressCraft's editable document as an embedded file (`data`) and the printing condition it's
/// made for (a colour profile's name, bytes and channels: the output intent).
pub(crate) fn vector_pdf(tab: &DocTab, fonts: &FontDb, pages: &[usize], data: Option<&[u8]>, intent: Option<(&str, &[u8], u8)>) -> Vec<u8> {
    vector_pdf_as(tab, fonts, pages, data, intent, PdfKind::Standard)
}

/// The same as a kind of PDF: PDF/X-4 (PDF 1.6, trim and bleed boxes, XMP marked PDF/X-4,
/// trapping stated, no hyperlinks, the editable document as the first page's private data),
/// PDF/A-3b (XMP marked PDF/A-3B, the editable document attached as its source) or PDF 1.7.
pub(crate) fn vector_pdf_as(tab: &DocTab, fonts: &FontDb, pages: &[usize], data: Option<&[u8]>, intent: Option<(&str, &[u8], u8)>, kind: PdfKind) -> Vec<u8> {
    let doc = &tab.doc;
    // CMYK values are worked out through this document's own profile while it's written.
    let view = crate::colormgmt::active();
    crate::colormgmt::set_active(crate::colormgmt::view_for(doc, 0.0));
    let mut w = Writer::new(doc);
    let (date, xdate) = pdf_dates();
    if kind == PdfKind::X4 {
        w.version = "1.6";
        w.bleed = Some(doc.bleed);
        w.links = false;
    }
    let (catalog, pages_id, info) = (w.reserve(), w.reserve(), w.reserve());
    // PDF/X: the editable document as the first page's private data (attachments aren't
    // allowed there), marked with `PDF_DATA_KEY` all the same.
    let data = match (kind, data) {
        (PdfKind::X4, Some(d)) => {
            let own = w.add_stream(&format!("/Type /PressCraftData {}", crate::export::PDF_DATA_KEY), d, false);
            w.first_page_extra = Some(format!(" /PieceInfo << /PressCraft << /LastModified ({date}) /Private {own} 0 R >> >> /LastModified ({date})"));
            None
        }
        (_, d) => d,
    };
    // The editable document goes first, so PressCraft finds it at once (fileio.rs reads it
    // back): an attachment any PDF reader lists, marked with `PDF_DATA_KEY`.
    let attached = data.map(|d| {
        let (spec, file) = (w.reserve(), w.reserve());
        w.set(spec, format!("<< /Type /Filespec /F (Documento PressCraft.presscraft) /UF (Documento PressCraft.presscraft) /Desc (Documento editable de PressCraft) /AFRelationship /Source /EF << /F {file} 0 R >> >>"));
        let mut body = format!("<< /Type /EmbeddedFile /Subtype /application#2Fx-presscraft {} /Params << /Size {} >> /Length {} >>\nstream\n", crate::export::PDF_DATA_KEY, d.len(), d.len()).into_bytes();
        body.extend_from_slice(d);
        body.extend_from_slice(b"\nendstream");
        w.set(file, body);
        (spec, file)
    });
    let mut kids = vec![];
    let mut layers: Vec<(String, Vec<(usize, bool)>)> = vec![];
    for &i in pages.iter().filter(|&&i| i < doc.pages.len()) {
        let (page_id, ocgs) = write_page(&mut w, tab, fonts, i, pages_id);
        kids.push(page_id);
        let name = doc.pages[i].name.trim();
        let label = if name.is_empty() || name.parse::<f64>().is_ok() { format!("Lienzo {}", doc.page_number(i)) } else { name.to_string() };
        layers.push((label, ocgs));
    }
    // A PDF needs a page: an empty one when there's nothing to write.
    if kids.is_empty() {
        let (w0, h0) = doc.pages.first().map(|p| (p.w, p.h)).unwrap_or((595.276, 841.89));
        let contents = w.add_stream("", b"", false);
        kids.push(w.add(format!("<< /Type /Page /Parent {pages_id} 0 R /MediaBox [0 0 {} {}] /Resources << >> /Contents {contents} 0 R >>", num(w0.max(1.0)), num(h0.max(1.0)))));
    }
    w.set(pages_id, format!("<< /Type /Pages /Kids [{}] /Count {} >>", refs(kids.iter().copied()), kids.len()));
    let marks = match kind {
        PdfKind::X4 => " /GTS_PDFXVersion (PDF/X-4) /Trapped /False",
        PdfKind::A3b => " /Trapped /False",
        PdfKind::Standard => "",
    };
    w.set(info, format!("<< /Producer (PressCraft) /Creator (PressCraft) /Title {} /CreationDate ({date}) /ModDate ({date}){marks} >>", text_string(&doc.title)));
    let mut extra = String::new();
    // The layers: listed top first (as the Layers panel shows them), page by page when there
    // are several; hidden ones are in the file, off.
    let all: Vec<(usize, bool)> = layers.iter().flat_map(|(_, v)| v.iter().copied()).collect();
    if !all.is_empty() {
        let top_first = |v: &[(usize, bool)]| refs(v.iter().rev().map(|x| x.0));
        let order = if layers.len() == 1 { top_first(&layers[0].1) } else { layers.iter().filter(|(_, v)| !v.is_empty()).map(|(label, v)| format!("[{} {}]", text_string(label), top_first(v))).collect::<Vec<_>>().join(" ") };
        let _ = write!(
            extra,
            " /OCProperties << /OCGs [{}] /D << /Name (PressCraft) /Order [{order}] /ON [{}] /OFF [{}] >> >>",
            refs(all.iter().map(|x| x.0)),
            refs(all.iter().filter(|x| x.1).map(|x| x.0)),
            refs(all.iter().filter(|x| !x.1).map(|x| x.0))
        );
    }
    if let Some((spec, file)) = attached {
        let _ = write!(extra, " /Names << /EmbeddedFiles << /Names [(Documento PressCraft.presscraft) {spec} 0 R] >> >> /AF [{spec} 0 R] /PressCraft << /Version 1 /Document {file} 0 R >>");
    }
    if let Some((name, profile, n)) = intent {
        let id = text_string(name);
        let alt = match n {
            1 => "DeviceGray",
            3 => "DeviceRGB",
            _ => "DeviceCMYK",
        };
        let icc = w.add_stream(&format!("/N {n} /Alternate /{alt}"), profile, true);
        let s = if kind == PdfKind::A3b { "GTS_PDFA1" } else { "GTS_PDFX" };
        let _ = write!(extra, " /OutputIntents [<< /Type /OutputIntent /S /{s} /OutputCondition {id} /OutputConditionIdentifier {id} /Info {id} /DestOutputProfile {icc} 0 R >>]");
    }
    // The document's description in XMP (PDF/X and PDF/A identify themselves there).
    let meta = w.add_stream("/Type /Metadata /Subtype /XML", xmp(&doc.title, kind, &xdate).as_bytes(), false);
    let _ = write!(extra, " /Metadata {meta} 0 R");
    w.set(catalog, format!("<< /Type /Catalog /Pages {pages_id} 0 R{extra} >>"));
    crate::colormgmt::set_active(view);
    w.finish(catalog, info)
}

/// Now as a PDF date (D:YYYYMMDDHHmmSSZ) and as an XMP one (YYYY-MM-DDTHH:mm:SSZ), in UTC.
fn pdf_dates() -> (String, String) {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let (hh, mm, ss) = (rem / 3600, (rem / 60) % 60, rem % 60);
    // Days since 1970 to a civil date (Howard Hinnant's method).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    (format!("D:{y:04}{m:02}{d:02}{hh:02}{mm:02}{ss:02}Z"), format!("{y:04}-{m:02}-{d:02}T{hh:02}:{mm:02}:{ss:02}Z"))
}

/// A file's identifier: 16 bytes of digest, as hex.
fn file_id(bytes: &[u8]) -> String {
    use std::hash::{Hash, Hasher};
    let mut a = std::collections::hash_map::DefaultHasher::new();
    bytes.hash(&mut a);
    let mut b = std::collections::hash_map::DefaultHasher::new();
    (bytes.len(), a.finish()).hash(&mut b);
    format!("{:016X}{:016X}", a.finish(), b.finish())
}

/// The XMP description of the file: title, dates, tool, trapping, ids, and its PDF/X or PDF/A
/// conformance.
fn xmp(title: &str, kind: PdfKind, date: &str) -> String {
    let esc = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;");
    let id = {
        let h = file_id(format!("{title}{date}").as_bytes());
        format!("{}-{}-{}-{}-{}", &h[0..8], &h[8..12], &h[12..16], &h[16..20], &h[20..32]).to_lowercase()
    };
    let conformance = match kind {
        PdfKind::X4 => "<pdfxid:GTS_PDFXVersion>PDF/X-4</pdfxid:GTS_PDFXVersion>",
        PdfKind::A3b => "<pdfaid:part>3</pdfaid:part><pdfaid:conformance>B</pdfaid:conformance>",
        PdfKind::Standard => "",
    };
    format!(
        "<?xpacket begin=\"\u{FEFF}\" id=\"W5M0MpCehiHzreSzNTczkc9d\"?>\n<x:xmpmeta xmlns:x=\"adobe:ns:meta/\">\n<rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">\n<rdf:Description rdf:about=\"\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\" xmlns:xmp=\"http://ns.adobe.com/xap/1.0/\" xmlns:pdf=\"http://ns.adobe.com/pdf/1.3/\" xmlns:xmpMM=\"http://ns.adobe.com/xap/1.0/mm/\" xmlns:pdfxid=\"http://www.npes.org/pdfx/ns/id/\" xmlns:pdfaid=\"http://www.aiim.org/pdfa/ns/id/\">\n<dc:format>application/pdf</dc:format>\n<dc:title><rdf:Alt><rdf:li xml:lang=\"x-default\">{}</rdf:li></rdf:Alt></dc:title>\n<xmp:CreateDate>{date}</xmp:CreateDate>\n<xmp:ModifyDate>{date}</xmp:ModifyDate>\n<xmp:MetadataDate>{date}</xmp:MetadataDate>\n<xmp:CreatorTool>PressCraft</xmp:CreatorTool>\n<pdf:Producer>PressCraft</pdf:Producer>\n<pdf:Trapped>False</pdf:Trapped>\n<xmpMM:DocumentID>uuid:{id}</xmpMM:DocumentID>\n<xmpMM:InstanceID>uuid:{id}</xmpMM:InstanceID>\n<xmpMM:VersionID>1</xmpMM:VersionID>\n<xmpMM:RenditionClass>default</xmpMM:RenditionClass>\n{conformance}\n</rdf:Description>\n</rdf:RDF>\n</x:xmpmeta>\n<?xpacket end=\"w\"?>",
        esc(title)
    )
}

// ---------------------------------------------------------------------------------------------
// Checks

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    /// Every stream of a PDF (deflated ones inflated), with the dictionary before it.
    fn streams(pdf: &[u8]) -> Vec<(String, Vec<u8>)> {
        let mut out = vec![];
        let mut from = 0;
        while let Some(at) = pdf[from..].windows(10).position(|w| w == b">>\nstream\n").map(|p| p + from + 3) {
            // The dictionary: back to its object's start.
            let head = pdf[..at].windows(4).rposition(|w| w == b"obj\n").map(|p| p + 4).unwrap_or(0);
            let dict = String::from_utf8_lossy(&pdf[head..at]).to_string();
            let len: usize = dict.rsplit("/Length ").next().and_then(|s| s.split_whitespace().next()).and_then(|s| s.parse().ok()).unwrap_or(0);
            let data = &pdf[at + 7..(at + 7 + len).min(pdf.len())];
            let body = if dict.contains("/FlateDecode") { miniz_oxide::inflate::decompress_to_vec_zlib(data).unwrap_or_default() } else { data.to_vec() };
            out.push((dict, body));
            from = at + 7 + len;
        }
        out
    }

    /// The page contents: the streams that start by turning the page upside down.
    fn page_content(all: &[(String, Vec<u8>)], h: &str) -> String {
        let head = format!("1 0 0 -1 0 {h} cm");
        all.iter().find(|(d, b)| !d.contains("/Subtype") && b.starts_with(head.as_bytes())).map(|(_, b)| String::from_utf8_lossy(b).to_string()).expect("the page's content")
    }

    /// The xref table points at every object.
    fn xref_ok(pdf: &[u8]) -> bool {
        // Offsets count bytes: the table is read from the bytes themselves (the streams aren't
        // text).
        let Some(sx) = pdf.windows(10).rposition(|w| w == b"startxref\n") else { return false };
        let tail = String::from_utf8_lossy(&pdf[sx + 10..]);
        let Some(at) = tail.split_whitespace().next().and_then(|s| s.parse::<usize>().ok()) else { return false };
        let Some(raw) = pdf.get(at..) else { return false };
        let table = String::from_utf8_lossy(raw);
        if !table.starts_with("xref\n0 ") {
            return false;
        }
        let mut lines = table.lines().skip(1);
        let n: usize = lines.next().and_then(|l| l.split_whitespace().nth(1)).and_then(|s| s.parse().ok()).unwrap_or(0);
        lines.next();
        n > 1
            && (1..n).all(|i| {
                let Some(off) = lines.next().and_then(|l| l.split_whitespace().next()).and_then(|s| s.parse::<usize>().ok()) else { return false };
                pdf.get(off..).is_some_and(|s| s.starts_with(format!("{i} 0 obj").as_bytes()))
            })
    }

    fn out_dir() -> std::path::PathBuf {
        let d = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target").join("pdfw-test");
        let _ = std::fs::create_dir_all(&d);
        d
    }

    fn plain_doc() -> Document {
        crate::sample::new_document(&crate::sample::NewDoc {
            title: "Prueba vectorial".into(),
            kind: DocKind::Vector,
            w: 400.0,
            h: 300.0,
            pages: 1,
            facing: false,
            margins: 20.0,
            columns: 1,
            gutter: 12.0,
            bleed: 0.0,
            dpi: 72.0,
            unit: Unit::Pt,
            color: ColorMode::Rgb,
            profile: None,
            transparent: false,
        })
    }

    fn rect_geom(w: f64, h: f64) -> Geom {
        Geom::Rect { w, h, r: 0.0, rc: None, ck: None }
    }

    /// A rectangle, an ellipse with a linear gradient, a dashed line, a text frame, a picture with
    /// transparency, and a second, hidden layer.
    fn test_tab(fonts: &FontDb) -> DocTab {
        let mut doc = plain_doc();
        let rect = crate::sample::shape_node(&mut doc, "Rectángulo", rect_geom(120.0, 80.0), 20.0, 20.0, Paint::Solid(Rgba::hex(0x123456)), StrokeStyle::default());
        let ellipse = crate::sample::shape_node(&mut doc, "Elipse", Geom::Ellipse { w: 100.0, h: 70.0 }, 160.0, 20.0, Paint::Linear(Gradient::linear(Rgba::hex(0xFF0000), Rgba::hex(0x0000FF))), StrokeStyle::default());
        let line = {
            let path = VPath { subs: vec![SubPath { nodes: vec![PNode::corner(0.0, 0.0), PNode::corner(150.0, 30.0)], closed: false }] };
            crate::sample::shape_node(&mut doc, "Línea", Geom::Path(path), 20.0, 130.0, Paint::None, StrokeStyle { dash: vec![4.0, 2.0], ..StrokeStyle::solid(Rgba::hex(0x00AA00), 3.0) })
        };
        let para = Para::new("Hola PDF", "[Párrafo básico]", CharFmt { color: Rgba::hex(0x336699), size: 24.0, ..doc.para_styles[0].char.clone() }, ParaFmt::default());
        let (text, _) = crate::sample::text_node(&mut doc, "Texto", 20.0, 200.0, 300.0, 60.0, vec![para], 1);
        let mut pm = tiny_skia::Pixmap::new(8, 6).unwrap();
        pm.fill(tiny_skia::Color::from_rgba8(200, 30, 30, 128));
        let pid = doc.new_id();
        let pic = Node::new(pid, "Imagen", Kind::Pixel(PixelData { raster: Raster(Arc::new(pm)), xf: Xf::from(Affine::translate((300.0, 150.0)) * Affine::scale(10.0)), source: None }));
        doc.pages[0].layers[0].children = vec![rect, ellipse, line, text, pic];
        let hid = doc.new_id();
        let mut hidden = Node::new(hid, "Oculta", Kind::Group);
        hidden.visible = false;
        let sq = crate::sample::shape_node(&mut doc, "Cuadrado oculto", rect_geom(30.0, 30.0), 350.0, 250.0, Paint::Solid(Rgba::hex(0xFFAA00)), StrokeStyle::default());
        hidden.children.push(sq);
        doc.pages[0].layers.push(hidden);
        let mut tab = DocTab::new(doc, None);
        tab.relayout(fonts);
        tab
    }

    #[test]
    fn numbers_strings_and_functions() {
        assert_eq!(num(1.23456), "1.235");
        assert_eq!(num(-0.0001), "0");
        assert_eq!(num(2.0), "2");
        assert_eq!(num(f64::NAN), "0");
        assert_eq!(text_string("Capa (1)"), "(Capa \\(1\\))");
        assert_eq!(text_string("Imágenes"), "<FEFF0049006D00E100670065006E00650073>");
        // A sharp change at the middle: two runs, the bound between them.
        let f = function(&[(0.0, vec![0.0]), (0.5, vec![1.0]), (0.5, vec![0.0]), (1.0, vec![1.0])]);
        assert!(f.contains("/FunctionType 3") && f.contains("/Bounds [0.5]") && f.contains("/Encode [0 1 0 1]"));
        // A stop after the start keeps its colour before it.
        assert_eq!(function(&[(0.25, vec![1.0, 0.0, 0.0])]), "<< /FunctionType 2 /Domain [0 1] /C0 [1 0 0] /C1 [1 0 0] /N 1 >>");
        assert_eq!(similarity(Affine::rotate(0.3) * Affine::scale(2.0)).map(|s| (s * 1e6).round() / 1e6), Some(2.0));
        assert!(similarity(Affine::scale_non_uniform(1.0, 2.0)).is_none());
    }

    #[test]
    fn vector_content_layers_and_round_trip() {
        let fonts = FontDb::quick();
        let tab = test_tab(&fonts);
        let data = crate::fileio::document_bytes(&tab.doc).unwrap();
        let pdf = vector_pdf(&tab, &fonts, &[0], Some(&data), None);
        let path = out_dir().join("prueba-vectorial.pdf");
        std::fs::write(&path, &pdf).unwrap();
        assert!(pdf.starts_with(b"%PDF-1.7") && pdf.ends_with(b"%%EOF\n"));
        assert!(xref_ok(&pdf), "the xref table points at every object");
        let all = streams(&pdf);
        let content = page_content(&all, "300");
        // Vector paths, filled and stroked; the gradient as a shading pattern; the dashes.
        assert!(content.contains(" m\n") && content.contains(" c\n") && content.contains("\nf"), "paths");
        assert!(content.contains("0.071 0.204 0.337 rg"), "the rectangle's colour");
        assert!(content.contains("/Pattern cs /P1 scn"), "the ellipse's gradient");
        assert!(content.contains("[12 6] 0 d") && content.contains("S\nQ"), "the dashed line");
        assert!(content.contains("0.2 0.4 0.6 rg"), "the text's letters, as outlines");
        assert!(content.contains("/OC /oc1 BDC") && content.contains("/OC /oc2 BDC") && content.contains("EMC"), "both layers");
        let text = String::from_utf8_lossy(&pdf);
        assert!(text.contains("/ShadingType 2"), "a linear shading");
        // No picture of the page: the one image is the 8 × 6 picture.
        let images: Vec<&(String, Vec<u8>)> = all.iter().filter(|(d, _)| d.contains("/Subtype /Image") && d.contains("/DeviceRGB")).collect();
        assert_eq!(images.len(), 1);
        assert!(images[0].0.contains("/Width 8 /Height 6") && images[0].0.contains("/SMask"), "the picture with its transparency");
        // The layers, the hidden one off but in the file.
        assert!(text.contains("/OCProperties") && text.contains("/Name (Capa 1)") && text.contains("/Name (Oculta)"));
        let off = text.split("/OFF [").nth(1).and_then(|s| s.split(']').next()).unwrap_or("").trim().to_string();
        let hidden_id = text.split(" 0 obj\n<< /Type /OCG /Name (Oculta)").next().and_then(|s| s.rsplit('\n').next()).unwrap_or("").to_string();
        assert_eq!(off, format!("{hidden_id} 0 R"), "the hidden layer is off");
        assert!(content.contains("1 0.667 0 rg"), "the hidden layer's content is in the file");
        // The editable document is carried exactly, and the app's own reader opens it again.
        assert_eq!(crate::fileio::pdf_document_bytes(&pdf).as_deref(), Some(&data[..]));
        let back = crate::fileio::load_pdf_document(&path).expect("PressCraft opens it again");
        let again = crate::fileio::document_from_bytes(&data).unwrap();
        assert_eq!(serde_json::to_value(&back).unwrap(), serde_json::to_value(&again).unwrap());
        assert_eq!(back.pages[0].layers.len(), 2);
        assert!(crate::fileio::open_any(&path).is_ok());
        // Without the document it isn't a PressCraft file.
        let plain = vector_pdf(&tab, &fonts, &[0], None, None);
        assert!(crate::fileio::pdf_document_bytes(&plain).is_none());
    }

    #[test]
    fn nothing_to_write_still_makes_a_pdf() {
        let fonts = FontDb::quick();
        let mut doc = plain_doc();
        doc.pages[0].layers.clear();
        let tab = DocTab::new(doc, None);
        for pages in [vec![], vec![0], vec![7]] {
            let pdf = vector_pdf(&tab, &fonts, &pages, None, None);
            assert!(pdf.starts_with(b"%PDF-1.7") && xref_ok(&pdf) && String::from_utf8_lossy(&pdf).contains("/Count 1"));
        }
    }

    #[test]
    fn effects_masks_and_adjustments_are_pictures_of_their_object() {
        let fonts = FontDb::quick();
        let mut doc = plain_doc();
        let mut shadowed = crate::sample::shape_node(&mut doc, "Con sombra", Geom::Rect { w: 80.0, h: 60.0, r: 8.0, rc: None, ck: None }, 40.0, 40.0, Paint::Solid(Rgba::hex(0x5A22B8)), StrokeStyle::default());
        shadowed.effects.drop_shadow.on = true;
        let mut blurred = crate::sample::shape_node(&mut doc, "Desenfocado", Geom::Ellipse { w: 60.0, h: 60.0 }, 200.0, 40.0, Paint::Solid(Rgba::hex(0x00A0E3)), StrokeStyle::default());
        blurred.effects.gaussian_blur = 4.0;
        let a = crate::sample::shape_node(&mut doc, "A", rect_geom(50.0, 50.0), 40.0, 180.0, Paint::Solid(Rgba::BLACK), StrokeStyle::solid(Rgba::WHITE, 4.0));
        let b = crate::sample::shape_node(&mut doc, "B", rect_geom(50.0, 50.0), 70.0, 200.0, Paint::Solid(Rgba::hex(0xE4007C)), StrokeStyle::default());
        let mut group = Node::new(doc.new_id(), "Grupo translúcido", Kind::Group);
        group.opacity = 0.5;
        group.children = vec![a, b];
        let adjust = Node::new(doc.new_id(), "Brillo", Kind::Adjust(Adj::BrightnessContrast { brightness: 0.3, contrast: 0.0 }));
        doc.pages[0].layers[0].children = vec![shadowed, blurred, group, adjust];
        let mut tab = DocTab::new(doc, None);
        tab.relayout(&fonts);
        let pdf = vector_pdf(&tab, &fonts, &[0], None, None);
        std::fs::write(out_dir().join("efectos.pdf"), &pdf).unwrap();
        assert!(xref_ok(&pdf));
        let all = streams(&pdf);
        let text = String::from_utf8_lossy(&pdf);
        // The shadowed rectangle stays a vector path (its colour as a fill), the shadow a picture.
        assert!(page_content(&all, "300").contains("0.353 0.133 0.722 rg"), "the shadowed object is vectors");
        // The translucent group is a transparency group drawn at half opacity.
        assert!(text.contains("/Group << /S /Transparency /I true /K false >>") && text.contains("/ca 0.5"));
        // Pictures: the shadow, the blurred ellipse and the adjusted page, nothing else.
        let images = all.iter().filter(|(d, _)| d.contains("/Subtype /Image") && d.contains("/DeviceRGB")).count();
        assert_eq!(images, 3);
    }

    /// The magazine the app opens with, and a page of Graph's, Chart's and Board's objects,
    /// written to target/pdfw-test to look at.
    #[test]
    fn sample_documents() {
        let fonts = FontDb::quick();
        let mut tab = DocTab::new(crate::sample::sample_document(), None);
        tab.relayout(&fonts);
        let data = crate::fileio::document_bytes(&tab.doc).unwrap();
        let intent = crate::export::doc_intent(&tab.doc);
        let pages: Vec<usize> = (0..tab.doc.pages.len()).collect();
        let pdf = vector_pdf(&tab, &fonts, &pages, Some(&data), crate::export::intent_ref(&intent));
        std::fs::write(out_dir().join("muestra.pdf"), &pdf).unwrap();
        assert!(xref_ok(&pdf));
        assert_eq!(crate::fileio::pdf_document_bytes(&pdf).as_deref(), Some(&data[..]));
        assert_eq!(String::from_utf8_lossy(&pdf).matches("/Type /Page ").count(), 2);

        // Graph, Chart and Board: a mind map, two charts and a table with a picture.
        let mut doc = plain_doc();
        doc.pages[0].w = 842.0;
        doc.pages[0].h = 595.0;
        let d = crate::graph::example(crate::graph::DiagramKind::MindMap);
        let b = crate::graph::layout(&d, &fonts).bounds;
        let k = (420.0 / b.width().max(1.0)).min(260.0 / b.height().max(1.0)).min(1.0);
        let xf = Affine::translate((230.0, 150.0)) * Affine::scale(k) * Affine::translate(-b.center().to_vec2());
        let diagram = Node::new(doc.new_id(), "Mapa", Kind::Shape(ShapeData { geom: Geom::Diagram(Box::new(d)), fill: Paint::None, stroke: StrokeStyle::default(), xf: Xf::from(xf), frame: false }));
        let mut nodes = vec![diagram];
        for (kind, x, y) in [(crate::chart::ChartKind::Column, 470.0, 20.0), (crate::chart::ChartKind::Donut, 470.0, 300.0)] {
            let mut c = crate::chart::Chart::new(kind);
            c.w = 340.0;
            c.h = 260.0;
            nodes.push(Node::new(doc.new_id(), kind.name(), Kind::Shape(ShapeData { geom: Geom::Chart(Box::new(c)), fill: Paint::None, stroke: StrokeStyle::default(), xf: Xf::translate(x, y), frame: false })));
        }
        let mut t = TableData::new(400.0, 6.0 * 24.0, 6, 4);
        let rows = [["Ventas", "", "", ""], ["Producto", "Unidades", "Precio", "Total"], ["Cuadernos", "120", "3,50", "=B3*C3"], ["Lápices", "300", "0,80", "=B4*C4"], ["Carpetas", "75", "4,20", "=B5*C5"], ["Total", "=SUMA(B3:B5)", "", "=SUMA(D3:D5)"]];
        for (r, row) in rows.iter().enumerate() {
            for (c, v) in row.iter().enumerate() {
                t.set_cell(r, c, v);
            }
        }
        t.heads = 2;
        t.merge(0, 0, 0, 3);
        t.objects.push(CellObject::new(0, 0, CellContent::Image(Raster(Arc::new(crate::raster::landscape(60, 40, false))))));
        nodes.push(Node::new(doc.new_id(), "Tabla", Kind::Shape(ShapeData { geom: Geom::Table(Box::new(t)), fill: Paint::None, stroke: StrokeStyle::default(), xf: Xf::translate(30.0, 420.0), frame: false })));
        doc.pages[0].layers[0].children = nodes;
        let mut tab = DocTab::new(doc, None);
        tab.relayout(&fonts);
        let pdf = vector_pdf(&tab, &fonts, &[0], None, None);
        std::fs::write(out_dir().join("graph-chart-board.pdf"), &pdf).unwrap();
        assert!(xref_ok(&pdf));
        // All vectors but the cell's picture.
        let all = streams(&pdf);
        assert_eq!(all.iter().filter(|(d, _)| d.contains("/Subtype /Image") && d.contains("/DeviceRGB")).count(), 1);
        assert!(page_content(&all, "595").matches("\nf").count() > 100, "the diagram, charts and table as filled paths");
    }

    #[test]
    fn hyperlinks_become_link_annotations() {
        let fonts = FontDb::quick();
        let mut doc = plain_doc();
        let (sid, fid) = (90_000, 90_001);
        let cf = CharFmt { family: "Georgia".into(), style: "Regular".into(), size: 12.0, ..Default::default() };
        let mut p = Para::new("Visita la web hoy", "[Párrafo básico]", cf.clone(), ParaFmt::default());
        p.format_range(8, 13, &|f| f.link = Some("https://example.com/(a)".into()));
        doc.stories.push(Story::new(sid, vec![p], vec![fid]));
        let t = TextData { kind: TextKind::Frame, w: 300.0, h: 100.0, xf: Xf::translate(20.0, 30.0), story: sid, columns: 1, gutter: 0.0, inset: 0.0, valign: VAlign::Top, fill: Paint::None, stroke: StrokeStyle::default(), opts: FrameOpts::default() };
        doc.pages[0].layers[0].children = vec![Node::new(fid, "Texto", Kind::Text(t))];
        let mut tab = DocTab::new(doc, None);
        tab.relayout(&fonts);
        let pdf = vector_pdf(&tab, &fonts, &[0], None, None);
        assert!(xref_ok(&pdf));
        let text = String::from_utf8_lossy(&pdf);
        assert_eq!(text.matches("/Subtype /Link").count(), 1);
        assert!(text.contains("/URI (https://example.com/\\(a\\))"));
        assert!(text.contains("/Annots ["));
    }
}
