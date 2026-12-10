//! Setting a story into its frames, with the best of InDesign's and Affinity's typesetting:
//! - characters: OpenType features (ligatures, small caps, figures, fractions, ordinals,
//!   stylistic sets, swashes...), kerning from the font or none, manual kerning, tracking,
//!   horizontal and vertical scale, a slant, superscript and subscript, and glyphs the font lacks
//!   drawn with a font that has them;
//! - paragraphs: nine alignments (justified with the last line left, centred, right or justified;
//!   towards and away from the spine), four indents, space before and after, drop caps, lists
//!   (bullets, and numbers in five styles), tab stops with leaders, hyphenation (TeX patterns per
//!   language), justification limits (word and letter spacing, glyph scaling), the Paragraph
//!   Composer (Knuth and Plass's way of choosing all a paragraph's line breaks at once), rules
//!   above and below, shading, hanging punctuation and keep options;
//! - frames: columns, insets per side, first baseline offset, vertical alignment and
//!   justification, wrap round other objects, threading and growing with their text.

use crate::model::*;
use crate::text::{FontData, FontDb};
use kurbo::{Affine, Point, Rect};
use std::sync::Arc;

#[derive(Clone)]
pub struct LGlyph {
    pub font: Arc<FontData>,
    pub gid: u16,
    pub x: f64,
    pub y: f64,
    pub size: f64,
    pub color: Rgba,
    /// Horizontal and vertical scale (1: as drawn) and slant (the tangent of its angle).
    pub sx: f64,
    pub sy: f64,
    pub skew: f64,
    /// The letter's own turn and lean on a path (a 2×2 matrix); `NO_TURN` in lines.
    pub turn: [f64; 4],
}

/// A letter that doesn't turn (set in a line).
pub const NO_TURN: [f64; 4] = [1.0, 0.0, 0.0, 1.0];

#[derive(Clone, Debug)]
pub struct LLine {
    pub para: usize,
    pub start: usize,
    pub end: usize,
    pub baseline: f64,
    pub top: f64,
    pub bottom: f64,
    /// x of every caret position start..=end.
    pub carets: Vec<f64>,
}

#[derive(Clone, Debug)]
pub struct Deco {
    pub x0: f64,
    pub x1: f64,
    pub y: f64,
    pub thick: f64,
    pub color: Rgba,
}

/// A colour behind text (paragraph shading).
#[derive(Clone, Debug)]
pub struct Fill {
    pub rect: Rect,
    pub color: Rgba,
}

#[derive(Clone, Default)]
pub struct FrameLayout {
    pub node: u64,
    pub glyphs: Vec<LGlyph>,
    pub lines: Vec<LLine>,
    pub decos: Vec<Deco>,
    /// Drawn behind the text.
    pub fills: Vec<Fill>,
    /// Size the text needs (artistic text sizes itself to it; frames that grow take its height).
    pub natural: (f64, f64),
    /// Text on a path: how its straight line maps onto the path (carets, selection, clicks).
    pub warp: Option<Arc<PathWarp>>,
    /// Objects anchored in the text (tables): where their top left goes in the frame, and the
    /// rows of it that go there (a table may go on in the next frame).
    pub anchors: Vec<(u64, Point, usize, usize)>,
}

/// A path that text follows: positions along the straight line of text (x along it, y down
/// from its baseline) mapped onto the path and back.
#[derive(Clone, Debug, Default)]
pub struct PathWarp {
    /// The path flattened, with the distance along it at each point.
    pts: Vec<(Point, f64)>,
    closed: bool,
    /// Distance along the path where the line's x = 0 sits.
    pub origin: f64,
    /// The line's baseline in its own coordinates (its y there sits on the path).
    pub base: f64,
    /// How far the baseline sits from the path, towards the letters' feet (points).
    pub lift: f64,
    /// Where the start and end brackets are along the path.
    pub from: f64,
    pub to: f64,
    /// The box round the path and its letters, in the text's coordinates.
    pub bounds: Rect,
}

impl PathWarp {
    pub fn new(path: &kurbo::BezPath) -> PathWarp {
        let mut pts: Vec<(Point, f64)> = vec![];
        let mut closed = false;
        let mut first: Option<Point> = None;
        // Only the first sub-path carries text: 0 before it, 1 in it, 2 after it.
        let mut state = 0;
        kurbo::flatten(path.iter(), 0.05, |el| match el {
            kurbo::PathEl::MoveTo(p) => {
                if state == 0 {
                    first = Some(p);
                    pts.push((p, 0.0));
                    state = 1;
                } else {
                    state = 2;
                }
            }
            kurbo::PathEl::LineTo(p) if state == 1 => {
                let (q, d) = *pts.last().unwrap();
                let step = (p - q).hypot();
                if step > 1e-9 {
                    pts.push((p, d + step));
                }
            }
            kurbo::PathEl::ClosePath if state == 1 => {
                if let (Some(f), Some(&(q, d))) = (first, pts.last()) {
                    let step = (f - q).hypot();
                    if step > 1e-9 {
                        pts.push((f, d + step));
                    }
                }
                closed = true;
                state = 2;
            }
            _ => {}
        });
        PathWarp { pts, closed, ..Default::default() }
    }
    pub fn len(&self) -> f64 {
        self.pts.last().map(|p| p.1).unwrap_or(0.0)
    }
    /// The point and unit direction at distance `s` along the path (wrapping round a closed one,
    /// carrying on straight past the ends of an open one).
    pub fn at(&self, s: f64) -> (Point, kurbo::Vec2) {
        let n = self.pts.len();
        if n < 2 {
            return (self.pts.first().map(|p| p.0).unwrap_or(Point::ZERO), kurbo::Vec2::new(1.0, 0.0));
        }
        let len = self.len();
        let s = if self.closed && len > 0.0 { s.rem_euclid(len) } else { s };
        let dir = |i: usize| {
            let d = self.pts[i + 1].0 - self.pts[i].0;
            let l = d.hypot();
            if l > 1e-12 { d / l } else { kurbo::Vec2::new(1.0, 0.0) }
        };
        if s <= 0.0 {
            let t = dir(0);
            return (self.pts[0].0 + t * s, t);
        }
        if s >= len {
            let t = dir(n - 2);
            return (self.pts[n - 1].0 + t * (s - len), t);
        }
        // Binary search for the segment holding s.
        let (mut lo, mut hi) = (0usize, n - 1);
        while hi - lo > 1 {
            let mid = (lo + hi) / 2;
            if self.pts[mid].1 <= s {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        let (a, da) = self.pts[lo];
        let (b, db) = self.pts[hi];
        let k = if db > da { (s - da) / (db - da) } else { 0.0 };
        // A direction smoothed across the corner between flattened segments.
        let t0 = dir(lo);
        let t = if k > 0.5 && hi + 1 < n {
            let t1 = dir(hi);
            let m = t0 * (1.5 - k) + t1 * (k - 0.5);
            let l = m.hypot();
            if l > 1e-9 { m / l } else { t0 }
        } else if k < 0.5 && lo > 0 {
            let tp = dir(lo - 1);
            let m = tp * (0.5 - k) + t0 * (0.5 + k);
            let l = m.hypot();
            if l > 1e-9 { m / l } else { t0 }
        } else {
            t0
        };
        (a.lerp(b, k), t)
    }
    /// The side of the path the letters' feet point to (the path's direction turned a right angle).
    fn normal(t: kurbo::Vec2) -> kurbo::Vec2 {
        kurbo::Vec2::new(-t.y, t.x)
    }
    /// A point of the straight line mapped onto the path.
    pub fn map(&self, p: Point) -> Point {
        let (q, t) = self.at(self.origin + p.x);
        q + PathWarp::normal(t) * (p.y - self.base + self.lift)
    }
    /// A point near the path mapped back onto the straight line.
    pub fn unmap(&self, p: Point) -> Point {
        let mut best = (f64::MAX, 0.0, 0.0);
        for w in self.pts.windows(2) {
            let (a, da) = w[0];
            let (b, db) = w[1];
            let ab = b - a;
            let l2 = ab.hypot2();
            let k = if l2 > 1e-12 { ((p - a).dot(ab) / l2).clamp(0.0, 1.0) } else { 0.0 };
            let q = a.lerp(b, k);
            let d = (p - q).hypot2();
            if d < best.0 {
                let t = if l2 > 1e-12 { ab / l2.sqrt() } else { kurbo::Vec2::new(1.0, 0.0) };
                best = (d, da + (db - da) * k, (p - q).dot(PathWarp::normal(t)));
            }
        }
        Point::new(best.1 - self.origin, best.2 + self.base - self.lift)
    }
}

#[derive(Clone, Default)]
pub struct StoryLayout {
    pub story: u64,
    pub frames: Vec<FrameLayout>,
    pub overset: bool,
}

impl StoryLayout {
    pub fn frame(&self, node: u64) -> Option<&FrameLayout> {
        self.frames.iter().find(|f| f.node == node)
    }
    /// Frame index and line of the caret at (para, ch).
    pub fn caret(&self, para: usize, ch: usize) -> Option<(u64, f64, f64, f64)> {
        let mut best: Option<(u64, f64, f64, f64)> = None;
        for f in &self.frames {
            for l in &f.lines {
                if l.para == para && ch >= l.start && ch <= l.end {
                    let x = l.carets.get(ch - l.start).copied().unwrap_or(0.0);
                    // At a line break the caret belongs to the start of the next line.
                    if ch == l.end && best.is_none() {
                        best = Some((f.node, x, l.top, l.bottom));
                        continue;
                    }
                    return Some((f.node, x, l.top, l.bottom));
                }
            }
        }
        best
    }
    /// The caret at (para, ch) as a line in its frame's own coordinates (across the path for
    /// text on a path).
    pub fn caret_line(&self, para: usize, ch: usize) -> Option<(u64, Point, Point)> {
        let (fid, x, top, bottom) = self.caret(para, ch)?;
        let (a, b) = (Point::new(x, top), Point::new(x, bottom));
        Some(match self.frame(fid).and_then(|f| f.warp.as_ref()) {
            Some(w) => (fid, w.map(a), w.map(b)),
            None => (fid, a, b),
        })
    }
    /// The selection as four-cornered pieces in each frame's own coordinates (many small ones
    /// along a path).
    pub fn selection_quads(&self, a: (usize, usize), b: (usize, usize)) -> Vec<(u64, [Point; 4])> {
        let mut out = vec![];
        for (fid, r) in self.selection_rects(a, b) {
            match self.frame(fid).and_then(|f| f.warp.as_ref()) {
                Some(w) => {
                    let steps = ((r.width() / 2.0).ceil() as usize).clamp(1, 400);
                    for i in 0..steps {
                        let x0 = r.x0 + r.width() * i as f64 / steps as f64;
                        let x1 = r.x0 + r.width() * (i + 1) as f64 / steps as f64;
                        out.push((fid, [w.map(Point::new(x0, r.y0)), w.map(Point::new(x1, r.y0)), w.map(Point::new(x1, r.y1)), w.map(Point::new(x0, r.y1))]));
                    }
                }
                None => out.push((fid, [Point::new(r.x0, r.y0), Point::new(r.x1, r.y0), Point::new(r.x1, r.y1), Point::new(r.x0, r.y1)])),
            }
        }
        out
    }
    /// The caret nearest to a point in frame `node`'s own coordinates.
    pub fn hit(&self, node: u64, p: Point) -> Option<(usize, usize)> {
        let f = self.frame(node)?;
        if let Some(w) = &f.warp {
            // On a path: back onto the straight row, then the line holding that point of it.
            let q = w.unmap(p);
            let span = |l: &LLine| (l.carets.iter().copied().fold(f64::MAX, f64::min), l.carets.iter().copied().fold(f64::MIN, f64::max));
            let line = f.lines.iter().min_by(|a, b| {
                let d = |l: &LLine| {
                    let (x0, x1) = span(l);
                    if q.x < x0 { x0 - q.x } else if q.x > x1 { q.x - x1 } else { 0.0 }
                };
                d(a).total_cmp(&d(b))
            })?;
            let mut best = (0usize, f64::MAX);
            for (i, &x) in line.carets.iter().enumerate() {
                let d = (x - q.x).abs();
                if d < best.1 {
                    best = (i, d);
                }
            }
            return Some((line.para, line.start + best.0));
        }
        let line = f.lines.iter().min_by(|a, b| {
            let da = if p.y < a.top { a.top - p.y } else if p.y > a.bottom { p.y - a.bottom } else { 0.0 };
            let db = if p.y < b.top { b.top - p.y } else if p.y > b.bottom { p.y - b.bottom } else { 0.0 };
            da.partial_cmp(&db).unwrap_or(std::cmp::Ordering::Equal).then((a.carets[0] - p.x).abs().partial_cmp(&(b.carets[0] - p.x).abs()).unwrap_or(std::cmp::Ordering::Equal))
        })?;
        let mut best = (0usize, f64::MAX);
        for (i, &x) in line.carets.iter().enumerate() {
            let d = (x - p.x).abs();
            if d < best.1 {
                best = (i, d);
            }
        }
        Some((line.para, line.start + best.0))
    }
    /// Rectangles (per frame) covering a selection.
    pub fn selection_rects(&self, a: (usize, usize), b: (usize, usize)) -> Vec<(u64, Rect)> {
        let (s, e) = if a <= b { (a, b) } else { (b, a) };
        let mut out = vec![];
        for f in &self.frames {
            for l in &f.lines {
                let ls = (l.para, l.start);
                let le = (l.para, l.end);
                if le < s || ls > e {
                    continue;
                }
                let from = if s > ls { s.1 - l.start } else { 0 };
                let to = if e < le { e.1 - l.start } else { l.end - l.start };
                let x0 = l.carets.get(from).copied().unwrap_or(0.0);
                let mut x1 = l.carets.get(to).copied().unwrap_or(x0);
                if e > le {
                    x1 += 4.0;
                }
                if x1 > x0 {
                    out.push((f.node, Rect::new(x0, l.top, x1, l.bottom)));
                }
            }
        }
        out
    }
}

/// Frame-local transform of a glyph: position, slant, scale, then the frame's transform.
pub fn glyph_affine(frame: Affine, g: &LGlyph) -> Affine {
    let turn = if g.turn == NO_TURN { Affine::IDENTITY } else { Affine::new([g.turn[0], g.turn[1], g.turn[2], g.turn[3], 0.0, 0.0]) };
    frame * Affine::translate((g.x, g.y)) * turn * Affine::new([1.0, 0.0, -g.skew, 1.0, 0.0, 0.0]) * Affine::scale_non_uniform(g.size * g.sx, g.size * g.sy)
}

// ---------------------------------------------------------------------------------------------
// Characters

#[derive(Clone)]
struct Proto {
    font: Arc<FontData>,
    gid: u16,
    dx: f64,
    dy: f64,
    size: f64,
    color: Rgba,
    sx: f64,
    sy: f64,
    skew: f64,
}

/// Per-character widths of a paragraph and the glyphs that draw it.
struct ShapedPara {
    /// Advance of each character (points), its glyphs.
    adv: Vec<f64>,
    glyphs: Vec<Vec<(Proto, f64)>>,
    size: Vec<f64>,
    ascent: Vec<f64>,
    descent: Vec<f64>,
    cap: Vec<f64>,
    xheight: Vec<f64>,
    chars: Vec<char>,
    fmt_idx: Vec<usize>,
    /// A word may break after this character (with a hyphen).
    hyph_after: Vec<bool>,
    /// The hyphen each run ends a line with: its glyphs and width (by run).
    hyphens: Vec<Option<(Vec<Proto>, f64)>>,
    /// Never broken after this character.
    nobreak: Vec<bool>,
}

impl ShapedPara {
    /// The hyphen that ends a line after character `ci` (its run's).
    fn hyphen_at(&self, ci: usize) -> Option<&(Vec<Proto>, f64)> {
        self.hyphens.get(*self.fmt_idx.get(ci)?)?.as_ref()
    }
}

fn effective_size(f: &CharFmt) -> f64 {
    if f.position != 0 {
        f.size * 0.62
    } else {
        f.size
    }
}

/// The OpenType features a format asks for (on or off).
fn features(f: &CharFmt, font: &FontData, small: bool) -> Vec<([u8; 4], u32)> {
    let o = &f.ot;
    let mut v: Vec<([u8; 4], u32)> = vec![];
    if f.kerning == Kerning::None {
        v.push((*b"kern", 0));
    }
    if !o.liga {
        v.push((*b"liga", 0));
        v.push((*b"clig", 0));
    }
    if o.dlig {
        v.push((*b"dlig", 1));
    }
    if !o.calt {
        v.push((*b"calt", 0));
    }
    for (on, tag) in [(o.swsh, b"swsh"), (o.frac, b"frac"), (o.ordn, b"ordn"), (o.zero, b"zero"), (o.salt, b"salt")] {
        if on {
            v.push((*tag, 1));
        }
    }
    for i in 0..20u32 {
        if o.ss & (1 << i) != 0 {
            let t = format!("ss{:02}", i + 1);
            let b = t.as_bytes();
            v.push(([b[0], b[1], b[2], b[3]], 1));
        }
    }
    match o.figures {
        Figures::Default => {}
        Figures::TabularLining => v.extend([(*b"tnum", 1), (*b"lnum", 1)]),
        Figures::ProportionalOldstyle => v.extend([(*b"pnum", 1), (*b"onum", 1)]),
        Figures::ProportionalLining => v.extend([(*b"pnum", 1), (*b"lnum", 1)]),
        Figures::TabularOldstyle => v.extend([(*b"tnum", 1), (*b"onum", 1)]),
    }
    if small {
        v.push((*b"smcp", 1));
        if f.caps == Caps::AllSmall && font.has_feature(b"c2sc") {
            v.push((*b"c2sc", 1));
        }
    }
    if f.position > 0 && font.has_feature(b"sups") {
        v.push((*b"sups", 1));
    } else if f.position < 0 && font.has_feature(b"subs") {
        v.push((*b"subs", 1));
    }
    v
}

fn hyphen_lang(lang: &str) -> hypher::Lang {
    match lang.get(..2).unwrap_or("").to_ascii_lowercase().as_str() {
        "en" => hypher::Lang::English,
        "pt" => hypher::Lang::Portuguese,
        "fr" => hypher::Lang::French,
        "de" => hypher::Lang::German,
        "it" => hypher::Lang::Italian,
        "ca" => hypher::Lang::Catalan,
        "gl" => hypher::Lang::Galician,
        "nl" => hypher::Lang::Dutch,
        _ => hypher::Lang::Spanish,
    }
}

fn shape_para(fonts: &FontDb, p: &Para, marks: &Marks) -> ShapedPara {
    let chars: Vec<char> = p.text.chars().collect();
    let n = chars.len();
    let mut sp = ShapedPara {
        adv: vec![0.0; n],
        glyphs: vec![vec![]; n],
        size: vec![12.0; n],
        ascent: vec![0.0; n],
        descent: vec![0.0; n],
        cap: vec![0.0; n],
        xheight: vec![0.0; n],
        chars: chars.clone(),
        fmt_idx: vec![0; n],
        hyph_after: vec![false; n],
        hyphens: vec![None; p.runs.len()],
        nobreak: vec![false; n],
    };
    let mut start = 0;
    for (ri, run) in p.runs.iter().enumerate() {
        let end = (start + run.len).min(n);
        if end <= start {
            start = end;
            continue;
        }
        let f = &run.fmt;
        let size = effective_size(f);
        let Some(font) = fonts.face(&f.family, &f.style) else {
            start = end;
            continue;
        };
        let (sx, sy, skew) = (f.hscale.clamp(1.0, 1000.0) / 100.0, f.vscale.clamp(1.0, 1000.0) / 100.0, f.skew.clamp(-60.0, 60.0).to_radians().tan());
        let track = f.tracking / 1000.0 * size + f.kern / 1000.0 * size;
        let shift = f.baseline + if f.position > 0 && !font.has_feature(b"sups") { f.size * 0.33 } else if f.position < 0 && !font.has_feature(b"subs") { -f.size * 0.12 } else { 0.0 };
        // Small capitals: the font's own (smcp) or lowercase letters set as capitals at 70 %.
        let small = matches!(f.caps, Caps::Small | Caps::AllSmall);
        let real_small = small && font.has_feature(b"smcp");
        let feats = features(f, &font, real_small);
        // The run in pieces of one size: fake small caps set lowercase letters smaller.
        let mut pieces: Vec<(usize, usize, bool)> = vec![];
        for ci in start..end {
            let c = chars[ci];
            let shrink = small && !real_small && (c.is_lowercase() || f.caps == Caps::AllSmall && c.is_alphabetic());
            match pieces.last_mut() {
                Some(last) if last.2 == shrink && last.1 == ci => last.1 = ci + 1,
                _ => pieces.push((ci, ci + 1, shrink)),
            }
        }
        for (a, b, shrink) in pieces {
            let k = if shrink { 0.7 } else { 1.0 };
            let size_k = size * k;
            let text: String = chars[a..b]
                .iter()
                .map(|c| {
                    if f.caps == Caps::All || shrink {
                        let mut u = c.to_uppercase();
                        let first = u.next().unwrap_or(*c);
                        if u.next().is_some() {
                            *c
                        } else {
                            first
                        }
                    } else {
                        *c
                    }
                })
                .collect();
            let shaped = font.shape_with(&text, &feats);
            for g in shaped.iter() {
                let ci = a + g.cluster.min(b - a - 1);
                let off: f64 = sp.glyphs[ci].iter().map(|(_, w)| *w).sum();
                sp.glyphs[ci].push((Proto { font: font.clone(), gid: g.gid, dx: g.dx * size_k * sx + off, dy: -g.dy * size_k - shift, size: size_k, color: f.color, sx, sy, skew }, g.adv * size_k * sx));
                sp.adv[ci] += g.adv * size_k * sx;
            }
        }
        // A character the font lacks is drawn with a font that has it, instead of an empty box;
        // notes' marks and fields show what they stand for.
        for ci in start..end {
            let c = chars[ci];
            if let Some((shown, raised)) = marks.text_for(c) {
                let k = if raised { 0.62 } else { 1.0 };
                let lift = if raised { f.size * 0.33 } else { 0.0 };
                sp.glyphs[ci].clear();
                sp.adv[ci] = 0.0;
                for g in font.shape(&shown).iter() {
                    let off: f64 = sp.glyphs[ci].iter().map(|(_, w)| *w).sum();
                    sp.glyphs[ci].push((Proto { font: font.clone(), gid: g.gid, dx: g.dx * size * k * sx + off, dy: -g.dy * size * k - shift - lift, size: size * k, color: f.color, sx, sy, skew }, g.adv * size * k * sx));
                    sp.adv[ci] += g.adv * size * k * sx;
                }
                continue;
            }
            if c.is_whitespace() || c.is_control() || !sp.glyphs[ci].iter().any(|(g, _)| g.gid == 0) {
                continue;
            }
            let shown = if f.caps != Caps::Normal { c.to_uppercase().next().unwrap_or(c) } else { c };
            let Some(fb) = fonts.fallback_for(shown) else { continue };
            let glyphs = fb.shape(&shown.to_string());
            sp.glyphs[ci].clear();
            sp.adv[ci] = 0.0;
            for g in glyphs.iter() {
                let off: f64 = sp.glyphs[ci].iter().map(|(_, w)| *w).sum();
                sp.glyphs[ci].push((Proto { font: fb.clone(), gid: g.gid, dx: g.dx * size * sx + off, dy: -g.dy * size - shift, size, color: f.color, sx, sy, skew }, g.adv * size * sx));
                sp.adv[ci] += g.adv * size * sx;
            }
        }
        // The hyphen this run would end a line with.
        let hy = font.shape("-");
        let hyphen_glyphs: Vec<Proto> = hy.iter().map(|g| Proto { font: font.clone(), gid: g.gid, dx: g.dx * size * sx, dy: -g.dy * size - shift, size, color: f.color, sx, sy, skew }).collect();
        let hyphen_w: f64 = hy.iter().map(|g| g.adv * size * sx).sum();
        for ci in start..end {
            sp.adv[ci] += track;
            sp.size[ci] = f.size;
            sp.ascent[ci] = font.ascent * size * sy;
            sp.descent[ci] = font.descent * size * sy;
            sp.cap[ci] = font.cap * size * sy;
            sp.xheight[ci] = font.xheight * size * sy;
            sp.fmt_idx[ci] = ri;
            sp.nobreak[ci] = f.nobreak;
        }
        if let Some(slot) = sp.hyphens.get_mut(ri) {
            *slot = Some((hyphen_glyphs, hyphen_w));
        }
        start = end;
    }
    // Where words may be hyphenated (TeX patterns of each word's language).
    if p.fmt.hyphenate {
        let h = &p.fmt.hyph;
        let mut i = 0;
        while i < n {
            if !chars[i].is_alphabetic() {
                i += 1;
                continue;
            }
            let ws = i;
            while i < n && (chars[i].is_alphabetic() || chars[i] == '\u{00AD}') {
                i += 1;
            }
            let word: String = chars[ws..i].iter().collect();
            let letters = word.chars().filter(|c| c.is_alphabetic()).count();
            let capitalized = chars[ws].is_uppercase();
            if letters < h.min_word.max(2) as usize || (capitalized && !h.caps) || (ws..i).any(|k| sp.nobreak[k]) {
                continue;
            }
            // A discretionary hyphen the person typed decides alone.
            if word.contains('\u{00AD}') {
                for k in ws..i {
                    if chars[k] == '\u{00AD}' {
                        sp.hyph_after[k] = true;
                    }
                }
                continue;
            }
            let lang = p.runs.get(sp.fmt_idx[ws]).map(|r| r.fmt.lang.clone()).unwrap_or_default();
            let lower = word.to_lowercase();
            if lower.chars().count() != word.chars().count() {
                continue;
            }
            let syl = hypher::hyphenate_bounded(&lower, hyphen_lang(&lang), h.before.max(1) as usize, h.after.max(1) as usize);
            let mut at = ws;
            let parts: Vec<String> = syl.map(|s| s.to_string()).collect();
            for part in parts.iter().take(parts.len().saturating_sub(1)) {
                at += part.chars().count();
                if at > ws && at < i {
                    sp.hyph_after[at - 1] = true;
                }
            }
        }
    }
    sp
}

/// What a story's special characters show: its notes' numbers (raised or not) and the text
/// variables (page number, page count, date, title).
#[derive(Clone, Default)]
pub struct Marks {
    pub notes: std::collections::HashMap<u32, String>,
    pub superscript: bool,
    pub page: String,
    pub pages: String,
    pub date: String,
    pub title: String,
}

impl Marks {
    /// The numbers of a story's notes in the order of their marks (footnotes and endnotes each
    /// counting on their own; footnotes again from the start on every Lienzo when `pages` says
    /// where each fell), and the fields' values.
    pub fn for_story(doc: &Document, story: &Story, pages: Option<&std::collections::HashMap<u32, usize>>) -> Marks {
        let o = &doc.note_opts;
        let mut m = Marks { superscript: o.superscript, ..Default::default() };
        let (mut foot, mut end) = (o.start.max(1), 1u32);
        let mut last_page: Option<usize> = None;
        for id in story.note_order() {
            let Some(n) = story.note(id) else { continue };
            let text = if n.end {
                end += 1;
                list_number(end - 1, o.end_numbers)
            } else {
                if let Some(pg) = pages.and_then(|p| p.get(&id)).copied() {
                    if last_page.is_some_and(|l| l != pg) {
                        foot = o.start.max(1);
                    }
                    last_page = Some(pg);
                }
                foot += 1;
                list_number(foot - 1, o.numbers)
            };
            m.notes.insert(id, text);
        }
        let page = story.frames.first().and_then(|f| doc.find(*f)).filter(|p| !p.master).map(|p| doc.page_number(p.page));
        m.page = page.map(|n| n.to_string()).unwrap_or_else(|| "#".into());
        m.pages = doc.pages.len().to_string();
        m.date = today();
        m.title = doc.title.clone();
        m
    }
    /// A note's number as its note starts with it.
    pub fn label(&self, id: u32, o: &NoteOpts) -> String {
        format!("{}{}{}", o.prefix, self.notes.get(&id).cloned().unwrap_or_default(), o.suffix)
    }
    fn text_for(&self, c: char) -> Option<(String, bool)> {
        // Index marks are in the text but show nothing.
        if index_of(c).is_some() {
            return Some((String::new(), false));
        }
        if let Some(id) = note_of(c) {
            return Some((self.notes.get(&id).cloned().unwrap_or_default(), self.superscript));
        }
        match c {
            FIELD_PAGE => Some((self.page.clone(), false)),
            FIELD_PAGES => Some((self.pages.clone(), false)),
            FIELD_DATE => Some((self.date.clone(), false)),
            FIELD_TITLE => Some((self.title.clone(), false)),
            _ => None,
        }
    }
}

/// Today's date, written out in Spanish ("9 de diciembre de 2026").
pub fn today() -> String {
    const MONTHS: [&str; 12] = ["enero", "febrero", "marzo", "abril", "mayo", "junio", "julio", "agosto", "septiembre", "octubre", "noviembre", "diciembre"];
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
    // Days since 1970 to a civil date (Howard Hinnant's method).
    let z = secs.div_euclid(86_400) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    format!("{d} de {} de {y}", MONTHS[(m as usize).saturating_sub(1).min(11)])
}

thread_local! {
    static GREP_CACHE: std::cell::RefCell<std::collections::HashMap<String, Option<regex::Regex>>> = Default::default();
}

/// A GREP style's pattern, compiled once (None when it isn't a valid pattern).
pub fn grep_regex(pat: &str) -> Option<regex::Regex> {
    GREP_CACHE.with(|c| {
        let mut c = c.borrow_mut();
        if !c.contains_key(pat) {
            let re = regex::RegexBuilder::new(pat).size_limit(1 << 20).build().ok();
            c.insert(pat.to_string(), re);
        }
        c.get(pat).cloned().flatten()
    })
}

/// Where a nested style that starts at `pos` ends.
fn nested_end(chars: &[char], pos: usize, ns: &NestedStyle) -> usize {
    let n = chars.len();
    let count = ns.count.max(1);
    let mut seen = 0u32;
    let mut i = pos;
    // Up to (or through) the count-th character that `hit` picks.
    let mut upto = |hit: &dyn Fn(char) -> bool| -> usize {
        while i < n {
            if hit(chars[i]) {
                seen += 1;
                if seen == count {
                    return if ns.through { i + 1 } else { i };
                }
            }
            i += 1;
        }
        n
    };
    match &ns.unit {
        NestUnit::Chars => (pos + count as usize).min(n),
        NestUnit::Letters | NestUnit::Digits => {
            let letters = matches!(ns.unit, NestUnit::Letters);
            let mut k = pos;
            let mut got = 0;
            while k < n {
                let ok = if letters { chars[k].is_alphabetic() } else { chars[k].is_ascii_digit() };
                k += 1;
                if ok {
                    got += 1;
                    if got == count {
                        return k;
                    }
                }
            }
            n
        }
        NestUnit::Words => {
            let mut k = pos;
            let mut got = 0;
            while k < n {
                while k < n && chars[k].is_whitespace() {
                    k += 1;
                }
                if k >= n {
                    break;
                }
                while k < n && !chars[k].is_whitespace() {
                    k += 1;
                }
                got += 1;
                if got == count {
                    return if ns.through { (k + 1).min(n) } else { k };
                }
            }
            n
        }
        NestUnit::Sentences => upto(&|c| matches!(c, '.' | '!' | '?' | '…')),
        NestUnit::Tabs => upto(&|c| c == '\t'),
        NestUnit::Char(set) => {
            let set: Vec<char> = set.chars().collect();
            upto(&|c| set.contains(&c))
        }
    }
}

/// A paragraph with its nested styles (on its start) and GREP styles (on what their patterns
/// match) applied; the paragraph itself when it has none.
pub fn styled_para<'a>(doc: &Document, p: &'a Para) -> std::borrow::Cow<'a, Para> {
    if p.fmt.nested.is_empty() && p.fmt.grep.is_empty() {
        return std::borrow::Cow::Borrowed(p);
    }
    let mut q = p.clone();
    let chars: Vec<char> = p.text.chars().collect();
    let mut pos = 0;
    for ns in &p.fmt.nested {
        if pos >= chars.len() {
            break;
        }
        let end = nested_end(&chars, pos, ns).max(pos);
        if end > pos {
            if let Some(cs) = doc.char_style(&ns.style) {
                q.format_range(pos, end, &|f| cs.apply(f));
            }
        }
        pos = end;
    }
    for gs in &p.fmt.grep {
        let (Some(cs), Some(re)) = (doc.char_style(&gs.style), grep_regex(&gs.pattern)) else { continue };
        for m in re.find_iter(&p.text) {
            let a = p.text[..m.start()].chars().count();
            let b = a + m.as_str().chars().count();
            if b > a {
                q.format_range(a, b, &|f| cs.apply(f));
            }
        }
    }
    std::borrow::Cow::Owned(q)
}

/// The paragraphs a story's endnotes are set as after its own: a title, then each note with its
/// number.
fn endnote_paras(doc: &Document, fonts: &FontDb, story: &Story, marks: &Marks) -> Vec<Para> {
    let ends: Vec<&Note> = story.note_order().into_iter().filter_map(|id| story.note(id)).filter(|n| n.end).collect();
    if ends.is_empty() {
        return vec![];
    }
    let o = &doc.note_opts;
    let base = story.paras.iter().find(|p| p.len() > 0).map(|p| p.fmt_at(0).clone()).unwrap_or_default();
    let mut out = vec![];
    if !o.end_title.trim().is_empty() {
        let mut tf = base.clone();
        tf.size = (base.size * 1.25).round();
        if fonts.face(&tf.family, "Bold").is_some() {
            tf.style = "Bold".into();
        }
        let tp = ParaFmt { space_before: base.size * 1.5, space_after: base.size * 0.5, keep_next: 2, ..ParaFmt::default() };
        out.push(Para::new(&o.end_title, "", tf, tp));
    }
    for n in ends {
        let label = marks.label(n.id, o);
        for (k, p) in n.paras.iter().enumerate() {
            let mut q = p.clone();
            q.anchor = None;
            if k == 0 {
                let f = q.runs.first().map(|r| r.fmt.clone()).unwrap_or_default();
                q.insert(0, &label, f);
            }
            out.push(q);
        }
    }
    out
}

/// A story's footnotes while it's set: those marked in the current column (they go at its foot),
/// the room they take there, each one set at a width (kept: it's measured, then placed), and
/// those placed so far with the frame each went to.
#[derive(Default)]
struct NoteState {
    col: Vec<u32>,
    h: f64,
    cache: std::collections::HashMap<(u32, i64), Arc<NoteBlock>>,
    placed: Vec<(u32, u64)>,
}

impl NoteState {
    fn block(&mut self, doc: &Document, fonts: &FontDb, story: &Story, marks: &Marks, id: u32, w: f64) -> Arc<NoteBlock> {
        let key = (id, (w * 10.0) as i64);
        self.cache.entry(key).or_insert_with(|| Arc::new(story.note(id).map(|n| layout_note(fonts, n, &marks.label(id, &doc.note_opts), w, marks)).unwrap_or_default())).clone()
    }

    /// Sets the column's footnotes at its foot, under a short rule.
    fn flush(&mut self, cur: &mut FrameLayout, col: (f64, f64, f64, f64), doc: &Document, fonts: &FontDb, story: &Story, marks: &Marks) {
        if self.col.is_empty() {
            return;
        }
        let o = &doc.note_opts;
        let (nx0, nx1, _, nb) = col;
        let width = (nx1 - nx0).max(10.0);
        let bottom = if nb > 1.0e5 { cur.lines.last().map(|l| l.bottom).unwrap_or(0.0) + self.h } else { nb };
        let mut ny = bottom - self.h;
        if o.rule && o.rule_weight > 0.0 {
            let rw = if o.rule_width > 0.0 { o.rule_width.min(width) } else { width };
            cur.decos.push(Deco { x0: nx0, x1: nx0 + rw, y: ny + o.space_above * 0.35, thick: o.rule_weight, color: o.rule_color });
        }
        ny += o.space_above;
        let ids = std::mem::take(&mut self.col);
        for (k, id) in ids.iter().enumerate() {
            if k > 0 {
                ny += o.between;
            }
            let b = self.block(doc, fonts, story, marks, *id, width);
            for g in &b.glyphs {
                let mut g = g.clone();
                g.x += nx0;
                g.y += ny;
                cur.glyphs.push(g);
            }
            for d in &b.decos {
                cur.decos.push(Deco { x0: d.x0 + nx0, x1: d.x1 + nx0, y: d.y + ny, thick: d.thick, color: d.color });
            }
            for f in &b.fills {
                cur.fills.push(Fill { rect: f.rect + kurbo::Vec2::new(nx0, ny), color: f.color });
            }
            ny += b.height;
            self.placed.push((*id, cur.node));
        }
        self.h = 0.0;
    }
}

/// A footnote set in lines `width` wide, from its top left corner.
#[derive(Clone, Default)]
struct NoteBlock {
    glyphs: Vec<LGlyph>,
    decos: Vec<Deco>,
    fills: Vec<Fill>,
    height: f64,
}

fn layout_note(fonts: &FontDb, note: &Note, label: &str, width: f64, marks: &Marks) -> NoteBlock {
    let mut out = NoteBlock::default();
    let mut y = 0.0;
    let count = note.paras.len();
    for (k, p0) in note.paras.iter().enumerate() {
        let mut p = p0.clone();
        p.anchor = None;
        if k == 0 && !label.is_empty() {
            let f = p.runs.first().map(|r| r.fmt.clone()).unwrap_or_default();
            p.insert(0, label, f);
        }
        let sp = shape_para(fonts, &p, marks);
        let n = sp.chars.len();
        let pf = &p.fmt;
        let lead = |sz: f64| match pf.leading {
            Leading::Auto(pct) => sz * pct / 100.0,
            Leading::Fixed(v) => v,
        };
        if k > 0 {
            y += pf.space_before;
        }
        let mut i = 0usize;
        let mut first = true;
        loop {
            let ind = pf.left_indent + if first { pf.first_indent } else { 0.0 };
            let avail = (width - ind - pf.right_indent).max(10.0);
            let mut w = 0.0;
            let mut j = i;
            let mut last_break: Option<usize> = None;
            let mut forced = false;
            while j < n {
                let c = sp.chars[j];
                if forces_break(c) {
                    j += 1;
                    forced = true;
                    break;
                }
                let cw = if c == '\t' { tab_advance(pf, ind + w, 0.0, 0.0).0 } else { sp.adv[j] };
                if w + cw > avail && !is_space(c) && j > i {
                    break;
                }
                w += cw;
                if is_break_after(c) {
                    last_break = Some(j + 1);
                }
                j += 1;
            }
            let end = if j >= n || forced { j.min(n) } else { last_break.filter(|&b| b > i).unwrap_or(j.max(i + 1)).min(n) };
            let size = if n == 0 { p.runs.first().map(|r| r.fmt.size).unwrap_or(9.0) } else { (i..end).map(|k| sp.size[k]).fold(0.0, f64::max).max(1.0) };
            let lh = lead(size).max(1.0);
            let asc = if n == 0 { size * 0.8 } else { (i..end).map(|k| sp.ascent[k]).fold(0.0, f64::max).max(size * 0.7) };
            let baseline = y + asc.min(lh);
            let mut trail = end;
            while trail > i && (is_space(sp.chars[trail - 1]) || forces_break(sp.chars[trail - 1])) {
                trail -= 1;
            }
            let line_w: f64 = (i..trail).map(|k| sp.adv[k]).sum();
            let mut pen = ind + match pf.align {
                Align::Center => (avail - line_w) / 2.0,
                Align::Right => avail - line_w,
                _ => 0.0,
            };
            for k in i..end {
                let c = sp.chars[k];
                let a = if c == '\t' { tab_advance(pf, pen, 0.0, 0.0).0 } else { sp.adv[k] };
                let f = &p.runs[sp.fmt_idx[k].min(p.runs.len().saturating_sub(1))].fmt;
                if let Some(hc) = f.highlight {
                    out.fills.push(Fill { rect: Rect::new(pen, baseline - asc, pen + a, baseline + size * 0.22), color: hc });
                }
                if !(is_space(c) || c == '\t' || forces_break(c) || c == '\u{00AD}' || c == '\u{200B}') {
                    for (g, _) in &sp.glyphs[k] {
                        out.glyphs.push(LGlyph { font: g.font.clone(), gid: g.gid, x: pen + g.dx, y: baseline + g.dy, size: g.size, color: g.color, sx: g.sx, sy: g.sy, skew: g.skew, turn: NO_TURN });
                    }
                    if f.underline {
                        if let Some((g, _)) = sp.glyphs[k].first() {
                            out.decos.push(Deco { x0: pen, x1: pen + a, y: baseline + g.font.underline_pos * f.size, thick: (g.font.underline_thick * f.size).max(0.4), color: f.color });
                        }
                    }
                }
                pen += a;
            }
            y += lh;
            first = false;
            if end >= n {
                break;
            }
            i = end;
        }
        if k + 1 < count {
            y += pf.space_after;
        }
    }
    out.height = y;
    out
}

/// A line's baseline moved down onto the document's baseline grid (the frame's top is where it
/// sits on its Lienzo).
fn grid_snap(doc: &Document, frame: &(u64, TextData), y: f64) -> f64 {
    let g = &doc.baseline_grid;
    if g.every < 1.0 {
        return y;
    }
    let ty = frame.1.xf.0[5];
    let top = if g.from_margin {
        doc.find(frame.0).and_then(|p| doc.page_list(p.master).get(p.page)).map(|pg| pg.margins[0]).unwrap_or(0.0)
    } else {
        0.0
    };
    let first = top + g.start;
    let k = ((y + ty - first) / g.every - 1e-6).ceil().max(0.0);
    first + k * g.every - ty
}

// ---------------------------------------------------------------------------------------------
// Frames

/// The insets of a frame: top, right, bottom, left.
fn insets(t: &TextData) -> [f64; 4] {
    if t.kind == TextKind::Artistic {
        return [0.0; 4];
    }
    t.opts.insets.unwrap_or([t.inset; 4])
}

/// The space text can use in a frame: columns of (x0, x1, top, bottom) in the frame's coordinates
/// (a frame that grows with its text has no bottom).
pub fn frame_columns(t: &TextData) -> Vec<(f64, f64, f64, f64)> {
    if t.kind == TextKind::Artistic {
        return vec![(0.0, 1.0e6, 0.0, 1.0e6)];
    }
    let [it, ir, ib, il] = insets(t);
    let (x0, y0, x1) = (il, it, (t.w - ir).max(il + 1.0));
    let y1 = if t.opts.autosize { 1.0e6 } else { (t.h - ib).max(it + 1.0) };
    let n = t.columns.max(1) as f64;
    let cw = ((x1 - x0) - t.gutter * (n - 1.0)) / n;
    (0..t.columns.max(1))
        .map(|i| {
            let cx = x0 + i as f64 * (cw + t.gutter);
            (cx, cx + cw.max(4.0), y0, y1)
        })
        .collect()
}

/// Rectangles other objects keep text away from, in frame `node`'s coordinates.
pub fn wrap_exclusions(doc: &Document, node: u64) -> Vec<Rect> {
    let Some(path) = doc.find(node) else { return vec![] };
    let page = &doc.page_list(path.master)[path.page];
    let Some(frame) = doc.node(&path) else { return vec![] };
    let Some(fx) = frame.xf() else { return vec![] };
    let inv = fx.inverse();
    let mut out = vec![];
    // Only objects above the frame in the layer stack push its text away (as Affinity does).
    let mut above = false;
    let mut visit = |n: &crate::model::Node| {
        if n.id == node {
            above = true;
            return;
        }
        if !above || !n.visible || n.wrap == WrapMode::None {
            return;
        }
        if let Some(b) = n.page_bounds() {
            let b = b.inflate(n.wrap_offset, n.wrap_offset);
            let mut r = inv.transform_rect_bbox(b);
            if n.wrap == WrapMode::Jump {
                r.x0 = -1.0e6;
                r.x1 = 1.0e6;
            }
            out.push(r);
        }
    };
    for l in &page.layers {
        l.walk(&mut visit);
    }
    out
}

/// Free spans of [x0,x1] on the band y0..y1 once the exclusions are taken out.
fn free_spans(x0: f64, x1: f64, y0: f64, y1: f64, ex: &[Rect]) -> Vec<(f64, f64)> {
    let mut spans = vec![(x0, x1)];
    for r in ex {
        if r.y1 <= y0 || r.y0 >= y1 || r.x1 <= x0 || r.x0 >= x1 {
            continue;
        }
        let mut next = vec![];
        for (a, b) in spans {
            if r.x1 <= a || r.x0 >= b {
                next.push((a, b));
                continue;
            }
            if r.x0 > a {
                next.push((a, r.x0));
            }
            if r.x1 < b {
                next.push((r.x1, b));
            }
        }
        spans = next;
    }
    spans
}

/// A column break and a frame break (InDesign's Insert Break Character): the text after it starts
/// in the next column, or the next frame.
pub const COLUMN_BREAK: &str = "\u{E000}";
pub const FRAME_BREAK: &str = "\u{E001}";
const COL_BREAK_C: char = '\u{E000}';
const FRAME_BREAK_C: char = '\u{E001}';

/// Whether a character ends its line (a line, column or frame break).
fn forces_break(c: char) -> bool {
    c == '\u{2028}' || c == COL_BREAK_C || c == FRAME_BREAK_C
}

fn is_space(c: char) -> bool {
    c == ' ' || c == '\u{2002}' || c == '\u{2003}' || c == '\u{2009}' || c == '\u{200A}' || c == '\u{2004}' || c == '\u{2005}' || c == '\u{2006}' || c == '\u{2008}'
}

fn is_break_after(c: char) -> bool {
    is_space(c) || c == '-' || c == '\u{2014}' || c == '\u{2013}' || c == '/' || c == '\t' || c == '\u{200B}'
}

/// A list number in its style.
pub fn list_number(n: u32, style: NumStyle) -> String {
    fn alpha(mut n: u32, upper: bool) -> String {
        let mut s = vec![];
        while n > 0 {
            n -= 1;
            s.push((b'a' + (n % 26) as u8) as char);
            n /= 26;
        }
        let s: String = s.into_iter().rev().collect();
        if upper {
            s.to_uppercase()
        } else {
            s
        }
    }
    fn roman(mut n: u32) -> String {
        let table = [(1000, "m"), (900, "cm"), (500, "d"), (400, "cd"), (100, "c"), (90, "xc"), (50, "l"), (40, "xl"), (10, "x"), (9, "ix"), (5, "v"), (4, "iv"), (1, "i")];
        let mut s = String::new();
        for (v, r) in table {
            while n >= v {
                s.push_str(r);
                n -= v;
            }
        }
        s
    }
    match style {
        NumStyle::Arabic => n.to_string(),
        NumStyle::LowerAlpha => alpha(n, false),
        NumStyle::UpperAlpha => alpha(n, true),
        NumStyle::LowerRoman => roman(n),
        NumStyle::UpperRoman => roman(n).to_uppercase(),
    }
}

/// How far punctuation hangs outside the column (optical margin alignment): its share of its width.
fn hang_share(c: char) -> f64 {
    match c {
        '"' | '\'' | '“' | '”' | '‘' | '’' | '«' | '»' | '‹' | '›' | '„' => 1.0,
        '.' | ',' | '-' | '‐' | '–' | '—' | ':' | ';' => 0.5,
        '(' | ')' | '¡' | '¿' | '!' | '?' => 0.3,
        _ => 0.0,
    }
}

// ---------------------------------------------------------------------------------------------
// The Paragraph Composer: Knuth and Plass's line breaking

/// The best line breaks of a justified paragraph (char indices where lines end, and whether each
/// ends with a hyphen), lines `widths(k)` wide; none when no set of breaks fits.
fn knuth_plass(sp: &ShapedPara, pf: &ParaFmt, widths: &dyn Fn(usize) -> f64, from: usize, drop_n: usize) -> Option<Vec<(usize, bool)>> {
    let n = sp.chars.len();
    if from >= n {
        return Some(vec![]);
    }
    let [wmin, wdes, wmax] = pf.justify.word;
    // Break candidates: after spaces (the space goes with the line), after hyphens and dashes, at
    // hyphenation points, and at the end.
    #[derive(Clone, Copy)]
    struct Node {
        at: usize,
        line: usize,
        total: f64,
        prev: usize,
        hyph: bool,
        fit: u8,
    }
    let width_of = |a: usize, b: usize, hyph: bool| -> (f64, f64, f64) {
        // Natural width, stretch and shrink of chars a..b (trailing spaces left out).
        let mut t = b;
        while t > a && is_space(sp.chars[t - 1]) {
            t -= 1;
        }
        let (mut w, mut st, mut sh) = (0.0, 0.0, 0.0);
        for k in a..t {
            if k < drop_n {
                continue;
            }
            let c = sp.chars[k];
            if is_space(c) {
                let base = sp.adv[k];
                w += base * wdes / 100.0;
                st += base * (wmax - wdes).max(0.0) / 100.0;
                sh += base * (wdes - wmin).max(0.0) / 100.0;
            } else {
                w += sp.adv[k];
            }
        }
        if hyph {
            w += sp.hyphen_at(t.saturating_sub(1)).map(|x| x.1).unwrap_or(0.0);
        }
        (w, st, sh)
    };
    let mut cands: Vec<(usize, bool, f64)> = vec![];
    for k in from..n {
        let c = sp.chars[k];
        if forces_break(c) || c == '\t' {
            // Forced breaks and tabs: the composer leaves these paragraphs to the line by line way.
            return None;
        }
        if sp.nobreak[k] {
            continue;
        }
        if is_break_after(c) && !(k + 1 < n && is_space(sp.chars[k + 1])) {
            cands.push((k + 1, false, 0.0));
        } else if sp.hyph_after[k] && k + 1 < n {
            cands.push((k + 1, true, 50.0));
        }
    }
    if cands.last().map(|c| c.0) != Some(n) {
        cands.push((n, false, 0.0));
    }
    let tolerance = [2.0f64, 4.0, 10.0];
    for tol in tolerance {
        let mut nodes: Vec<Node> = vec![Node { at: from, line: 0, total: 0.0, prev: usize::MAX, hyph: false, fit: 1 }];
        let mut active: Vec<usize> = vec![0];
        for (ci, &(at, hyph, pen)) in cands.iter().enumerate() {
            let last = ci + 1 == cands.len();
            let mut best: Option<(f64, usize, u8)> = None;
            let mut still: Vec<usize> = vec![];
            for &ai in &active {
                let a = nodes[ai];
                let (w, st, sh) = width_of(a.at, at, hyph);
                let avail = widths(a.line);
                let r = if last && w <= avail {
                    0.0
                } else if w < avail {
                    if st > 0.0 {
                        (avail - w) / st
                    } else {
                        1.0e3
                    }
                } else if w > avail {
                    if sh > 0.0 {
                        (avail - w) / sh
                    } else {
                        -1.0e3
                    }
                } else {
                    0.0
                };
                // Too tight: this start can't reach any later break either.
                if r < -1.0 {
                    continue;
                }
                still.push(ai);
                if r > tol {
                    continue;
                }
                let badness = 100.0 * r.abs().powi(3);
                let mut d = (1.0 + badness + pen).powi(2);
                if hyph && a.hyph {
                    d += 3000.0;
                }
                let fit = if r < -0.5 {
                    0
                } else if r <= 0.5 {
                    1
                } else if r <= 1.0 {
                    2
                } else {
                    3
                };
                if (fit as i32 - a.fit as i32).abs() > 1 {
                    d += 100.0;
                }
                let total = a.total + d;
                if best.is_none_or(|b| total < b.0) {
                    best = Some((total, ai, fit));
                }
            }
            active = still;
            if let Some((total, prev, fit)) = best {
                nodes.push(Node { at, line: nodes[prev].line + 1, total, prev, hyph, fit });
                active.push(nodes.len() - 1);
            }
            if active.is_empty() {
                break;
            }
        }
        // The node at the end with the fewest demerits.
        let end = nodes.iter().enumerate().filter(|(_, x)| x.at == n && x.prev != usize::MAX).min_by(|a, b| a.1.total.partial_cmp(&b.1.total).unwrap_or(std::cmp::Ordering::Equal)).map(|(i, _)| i);
        if let Some(mut i) = end {
            let mut breaks = vec![];
            while nodes[i].prev != usize::MAX {
                breaks.push((nodes[i].at, nodes[i].hyph));
                i = nodes[i].prev;
            }
            breaks.reverse();
            return Some(breaks);
        }
    }
    None
}

// ---------------------------------------------------------------------------------------------
// Setting a story

/// A tab's advance from `pen` (points from the column's left edge): to the next stop (set or
/// every `every` points), less the width of what follows it for right, centred and decimal stops.
fn tab_advance(pf: &ParaFmt, pen: f64, after: f64, before_decimal: f64) -> (f64, String) {
    let stop = pf.tabs.iter().filter(|t| t.pos > pen + 0.5).min_by(|a, b| a.pos.partial_cmp(&b.pos).unwrap_or(std::cmp::Ordering::Equal));
    match stop {
        Some(t) => {
            let target = match t.align {
                TabAlign::Left => t.pos,
                TabAlign::Right => t.pos - after,
                TabAlign::Center => t.pos - after / 2.0,
                TabAlign::Decimal => t.pos - before_decimal,
            };
            ((target - pen).max(0.0), t.leader.clone())
        }
        None => {
            let every = pf.tab_every.max(4.0);
            (((pen / every).floor() + 1.0) * every - pen, String::new())
        }
    }
}

/// Sets `story` into its frames.
pub fn layout_story(doc: &Document, fonts: &FontDb, story: &Story) -> StoryLayout {
    let mut out = compose_story(doc, fonts, story);
    // Artistic text: its lines aligned inside the widest one (left, centred, right; justified
    // lines as their last line goes), so the text always sits inside its own box.
    let artistic = story.frames.first().and_then(|id| doc.get(*id)).is_some_and(|n| matches!(&n.kind, Kind::Text(t) if t.kind == TextKind::Artistic));
    if artistic {
        for f in &mut out.frames {
            let ext: Vec<(f64, f64)> = f.lines.iter().map(|l| (l.carets.iter().copied().fold(f64::MAX, f64::min), l.carets.iter().copied().fold(f64::MIN, f64::max))).map(|(a, b)| if a <= b { (a, b) } else { (0.0, 0.0) }).collect();
            let wide = ext.iter().map(|(a, b)| b - a).fold(0.0, f64::max);
            let mut shifts: Vec<(f64, f64, f64)> = vec![];
            for (i, l) in f.lines.iter_mut().enumerate() {
                let (x0, x1) = ext[i];
                let lw = x1 - x0;
                let align = story.paras.get(l.para).map(|p| p.fmt.align).unwrap_or(Align::Left);
                let target = match align {
                    Align::Center | Align::JustifyCenter => (wide - lw) / 2.0,
                    Align::Right | Align::JustifyRight => wide - lw,
                    _ => 0.0,
                };
                let dx = target - x0;
                for c in l.carets.iter_mut() {
                    *c += dx;
                }
                shifts.push((l.top, l.bottom, dx));
            }
            let shift_at = |y: f64| shifts.iter().find(|(t, b, _)| y >= *t - 0.01 && y <= *b + 0.01).or_else(|| shifts.iter().min_by(|a, b| ((a.0 + a.1) / 2.0 - y).abs().total_cmp(&((b.0 + b.1) / 2.0 - y).abs()))).map(|s| s.2).unwrap_or(0.0);
            for g in f.glyphs.iter_mut() {
                g.x += shift_at(g.y);
            }
            for d in f.decos.iter_mut() {
                let dx = shift_at(d.y);
                d.x0 += dx;
                d.x1 += dx;
            }
            for fl in f.fills.iter_mut() {
                let dx = shift_at(fl.rect.center().y);
                fl.rect = fl.rect + kurbo::Vec2::new(dx, 0.0);
            }
            f.natural.0 = wide.max(f.natural.0.min(wide + 1.0));
        }
        // Text on a path: the line follows it.
        for f in &mut out.frames {
            let Some(Kind::Text(t)) = doc.get(f.node).map(|n| &n.kind) else { continue };
            let Some(tp) = &t.opts.path else { continue };
            let align = story.paras.first().map(|p| p.fmt.align).unwrap_or(Align::Left);
            set_on_path(f, tp, align);
        }
    }
    if !artistic && doc.line_numbers.on {
        number_lines(doc, fonts, story, &mut out);
    }
    out
}

/// Line numbers in the margin (Texto ▸ Revisión ▸ Numeración de renglones): every so many lines
/// of the story's frames, beside the column each line is in (left, right, inside or outside),
/// counted through the story or again on each Lienzo; drawn as letters of the layout.
fn number_lines(doc: &Document, fonts: &FontDb, story: &Story, out: &mut StoryLayout) {
    let ln = &doc.line_numbers;
    let family = if ln.family.is_empty() { story.paras.first().and_then(|p| p.runs.first()).map(|r| r.fmt.family.clone()).unwrap_or_else(|| crate::text::DEFAULT_FAMILY.to_string()) } else { ln.family.clone() };
    let Some(font) = fonts.face(&family, "Regular").or_else(|| fonts.face(crate::text::DEFAULT_FAMILY, "Regular")) else { return };
    let every = ln.every.max(1);
    let first = ln.start.max(1) - 1;
    let mut n = first;
    let mut last_page: Option<usize> = None;
    for f in &mut out.frames {
        let Some(Node { kind: Kind::Text(td), .. }) = doc.get(f.node) else { continue };
        let cols = frame_columns(td);
        if cols.is_empty() {
            continue;
        }
        let page = doc.find(f.node).filter(|p| !p.master).map(|p| p.page);
        if ln.restart_page && page != last_page {
            n = first;
        }
        last_page = page;
        let left_hand = doc.facing && page.is_some_and(|p| p % 2 == 1);
        let right = match ln.side {
            0 => false,
            1 => true,
            // Inside: towards the spine (left on a right-hand Lienzo); outside: away from it.
            2 => left_hand,
            _ => !left_hand,
        };
        let mut add = vec![];
        for l in &f.lines {
            let blank = l.end <= l.start;
            if blank && !ln.count_blank {
                continue;
            }
            n += 1;
            if n % every != 0 {
                continue;
            }
            let x_line = l.carets.first().copied().unwrap_or(0.0);
            let col = cols.iter().find(|c| x_line >= c.0 - 1.0 && x_line <= c.1 + 1.0).copied().unwrap_or(cols[0]);
            let label = n.to_string();
            let shaped = font.shape(&label);
            let width: f64 = shaped.iter().map(|g| g.adv).sum::<f64>() * ln.size;
            let mut x = if right { col.1 + ln.distance } else { col.0 - ln.distance - width };
            for g in shaped.iter() {
                add.push(LGlyph { font: font.clone(), gid: g.gid, x: x + g.dx * ln.size, y: l.baseline - g.dy * ln.size, size: ln.size, color: ln.color, sx: 1.0, sy: 1.0, skew: 0.0, turn: NO_TURN });
                x += g.adv * ln.size;
            }
        }
        f.glyphs.extend(add);
    }
}

/// Sets a frame's lines one after another along a path: each letter placed and turned at its
/// point (as the path's effect says), the carets and selection mapped through the path.
fn set_on_path(f: &mut FrameLayout, tp: &TextPath, align: Align) {
    let mut bez = tp.path.to_bez();
    if tp.flip {
        bez = bez.reverse_subpaths();
    }
    let mut warp = PathWarp::new(&bez);
    let len = warp.len();
    let path_box = if bez.elements().is_empty() { Rect::ZERO } else { kurbo::Shape::bounding_box(&bez) };
    f.decos.clear();
    f.fills.clear();
    if f.lines.is_empty() || len <= 1e-6 {
        warp.bounds = path_box;
        f.natural = (path_box.width(), path_box.height());
        f.warp = Some(Arc::new(warp));
        return;
    }
    // One row: each line after the one before, a word space apart.
    let (base0, top0, bottom0) = (f.lines[0].baseline, f.lines[0].top, f.lines[0].bottom);
    let gap = ((bottom0 - top0) * 0.25).max(1.0);
    let mut run = 0.0;
    let mut shifts: Vec<(f64, f64, f64, f64)> = vec![];
    for l in f.lines.iter_mut() {
        let x0 = l.carets.iter().copied().fold(f64::MAX, f64::min);
        let x1 = l.carets.iter().copied().fold(f64::MIN, f64::max);
        let (x0, x1) = if x0 <= x1 { (x0, x1) } else { (0.0, 0.0) };
        let dx = run - x0;
        shifts.push((l.top, l.bottom, dx, base0 - l.baseline));
        for c in l.carets.iter_mut() {
            *c += dx;
        }
        run += (x1 - x0) + gap;
        l.baseline = base0;
        l.top = top0;
        l.bottom = bottom0;
    }
    let total = (run - gap).max(0.0);
    let shift_at = |y: f64| {
        shifts
            .iter()
            .find(|(t, b, _, _)| y >= *t - 0.01 && y <= *b + 0.01)
            .or_else(|| shifts.iter().min_by(|a, b| ((a.0 + a.1) / 2.0 - y).abs().total_cmp(&((b.0 + b.1) / 2.0 - y).abs())))
            .map(|s| (s.2, s.3))
            .unwrap_or((0.0, 0.0))
    };
    for g in f.glyphs.iter_mut() {
        let (dx, dy) = shift_at(g.y);
        g.x += dx;
        g.y += dy;
    }
    // Every caret of the row, in order, for the letters' widths and the extra spacing.
    let mut carets: Vec<f64> = f.lines.iter().flat_map(|l| l.carets.iter().copied()).collect();
    carets.sort_by(|a, b| a.total_cmp(b));
    carets.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
    let before = |x: f64| carets.partition_point(|c| *c < x - 0.01) as f64;
    // Between the brackets: where the text starts, and any spreading of a fully justified line.
    let (mut from, mut to) = (tp.start.clamp(0.0, 1.0) * len, tp.end.clamp(0.0, 1.0) * len);
    if to < from {
        std::mem::swap(&mut from, &mut to);
    }
    let count = (carets.len() as f64 - 1.0).max(1.0);
    let mut spacing = tp.spacing;
    let natural_len = total + spacing * count;
    let avail = to - from;
    let origin = match align {
        Align::Center | Align::JustifyCenter => from + (avail - natural_len) / 2.0,
        Align::Right | Align::JustifyRight => to - natural_len,
        Align::JustifyAll if natural_len < avail => {
            spacing += (avail - natural_len) / count;
            from
        }
        _ => from,
    };
    if spacing != 0.0 {
        for l in f.lines.iter_mut() {
            for c in l.carets.iter_mut() {
                *c += spacing * before(*c);
            }
        }
        for g in f.glyphs.iter_mut() {
            g.x += spacing * before(g.x);
        }
        carets = carets.iter().map(|c| c + spacing * before(*c)).collect();
    }
    // How far the baseline sits from the path.
    let asc = f.glyphs.iter().map(|g| g.font.ascent * g.size * g.sy).fold(0.0, f64::max).max(1e-3);
    let desc = f.glyphs.iter().map(|g| g.font.descent * g.size * g.sy).fold(0.0, f64::max);
    let lift = match tp.align {
        PathAlign::Baseline => 0.0,
        PathAlign::Ascender => asc,
        PathAlign::Descender => -desc,
        PathAlign::Center => (asc - desc) / 2.0,
    } - tp.offset;
    warp.origin = origin;
    warp.base = base0;
    warp.lift = lift;
    warp.from = from;
    warp.to = to;
    let centre = path_box.center();
    let mut bounds = path_box;
    // The row's length, for text read as in a mirror (from its end back to its start).
    let row_len = carets.last().copied().unwrap_or(0.0);
    let glyphs = std::mem::take(&mut f.glyphs);
    for mut g in glyphs {
        let next = carets.iter().copied().find(|c| *c > g.x + 0.01).unwrap_or(g.x + g.size * 0.5);
        let adv = (next - g.x).clamp(0.0, g.size * 3.0);
        let stair = tp.effect == PathEffect::Stair && !tp.mirror_h;
        let along = if tp.mirror_h {
            row_len - (g.x + adv / 2.0)
        } else if stair {
            g.x
        } else {
            g.x + adv / 2.0
        };
        let s = origin + along;
        // Letters past the brackets are hidden (as Illustrator's overset path text).
        if s < from - 0.5 || s > to + 0.5 {
            continue;
        }
        let (q, t) = warp.at(s);
        let nrm = kurbo::Vec2::new(-t.y, t.x);
        let rise = g.y - base0 + lift;
        let slope = |k: f64| k.clamp(-4.0, 4.0);
        let (mut xa, mut ya) = match tp.effect {
            PathEffect::Rainbow => (t, nrm),
            PathEffect::Skew => {
                let k = if t.x.abs() > 1e-3 { slope(t.y / t.x) } else { 4.0 * t.y.signum() };
                (kurbo::Vec2::new(1.0, k), kurbo::Vec2::new(0.0, 1.0))
            }
            PathEffect::Ribbon => {
                let k = if nrm.y.abs() > 1e-3 { slope(nrm.x / nrm.y) } else { 4.0 * nrm.x.signum() };
                (kurbo::Vec2::new(1.0, 0.0), kurbo::Vec2::new(k, 1.0))
            }
            PathEffect::Stair => (kurbo::Vec2::new(1.0, 0.0), kurbo::Vec2::new(0.0, 1.0)),
            PathEffect::Gravity => {
                let out = q - centre;
                let l = out.hypot();
                let mut down = if l > 1e-6 { -out / l } else { nrm };
                // Keep the letters on their side of the path.
                if down.dot(nrm) < 0.0 {
                    down = -down;
                }
                (kurbo::Vec2::new(down.y, -down.x), down)
            }
        };
        // Mirrored: each letter turned round along the path, or upside down across it.
        if tp.mirror_h {
            xa = -xa;
        }
        if tp.mirror_v {
            ya = -ya;
        }
        let foot = q + ya * rise;
        let o = if stair { foot } else { foot - xa * (adv / 2.0) };
        g.x = o.x;
        g.y = o.y;
        g.turn = [xa.x, xa.y, ya.x, ya.y];
        // The letter's box, for the text's own box.
        let (ga, gd) = (g.font.ascent * g.size * g.sy, g.font.descent * g.size * g.sy);
        for (u, v) in [(0.0, -ga), (adv, -ga), (adv, gd), (0.0, gd)] {
            let p = o + xa * u + ya * v;
            bounds = bounds.union_pt(p);
        }
        f.glyphs.push(g);
    }
    warp.bounds = bounds;
    f.natural = (bounds.width(), bounds.height());
    f.warp = Some(Arc::new(warp));
}

/// Sets a story into its frames (layout_story adds artistic text's alignment).
fn compose_story(doc: &Document, fonts: &FontDb, story: &Story) -> StoryLayout {
    let marks = Marks::for_story(doc, story, None);
    let (out, placed) = compose_with(doc, fonts, story, &marks);
    // Footnote numbers that start again on every Lienzo: numbered by where they fell, then set
    // again with those numbers.
    if doc.note_opts.restart_page && !placed.is_empty() {
        let pages: std::collections::HashMap<u32, usize> = placed.iter().filter_map(|(id, fid)| doc.find(*fid).map(|p| (*id, p.page))).collect();
        let marks = Marks::for_story(doc, story, Some(&pages));
        return compose_with(doc, fonts, story, &marks).0;
    }
    out
}

/// Sets a story with its notes' numbers and fields as `marks` gives them; also says which frame
/// each footnote went to.
fn compose_with(doc: &Document, fonts: &FontDb, story: &Story, marks: &Marks) -> (StoryLayout, Vec<(u32, u64)>) {
    let mut out = StoryLayout { story: story.id, frames: vec![], overset: false };
    let frames: Vec<(u64, TextData)> = story
        .frames
        .iter()
        .filter_map(|id| match doc.get(*id).map(|n| &n.kind) {
            Some(Kind::Text(t)) => Some((*id, t.clone())),
            _ => None,
        })
        .collect();
    if frames.is_empty() {
        return (out, vec![]);
    }
    // Which side of the spread each frame is on (alignment towards or away from the spine).
    let left_page = |id: u64| doc.find(id).map(|p| !p.master && doc.facing && doc.is_left_page(p.page)).unwrap_or(false);
    // The paragraphs with their nested and GREP styles applied, then the endnotes after the
    // story's own (set like paragraphs, but not edited in place).
    let n_real = story.paras.len();
    let mut eff: Vec<std::borrow::Cow<Para>> = story.paras.iter().map(|p| styled_para(doc, p)).collect();
    eff.extend(endnote_paras(doc, fonts, story, marks).into_iter().map(std::borrow::Cow::Owned));
    let shaped: Vec<ShapedPara> = eff.iter().map(|p| shape_para(fonts, p, marks)).collect();
    let mut fi = 0usize;
    let mut col = 0usize;
    let mut cols = frame_columns(&frames[0].1);
    let mut excl = if frames[0].1.kind == TextKind::Frame { wrap_exclusions(doc, frames[0].0) } else { vec![] };
    let mut cur = FrameLayout { node: frames[0].0, ..Default::default() };
    let mut y = cols[0].2;
    let mut first_in_col = true;
    let mut col_lines_start = 0usize;
    let mut col_glyphs_start = 0usize;
    let mut col_decos_start = 0usize;
    let mut col_fills_start = 0usize;
    // Each list level's count and numbering style.
    let mut counters = [0u32; 9];
    let mut count_styles: [Option<NumStyle>; 9] = [None; 9];
    let artistic = frames[0].1.kind == TextKind::Artistic;
    let mut max_w: f64 = 0.0;
    let mut hyph_run = 0u32;
    // Footnotes: those marked in this column (set at its foot), the room they take there, and
    // those set so far.
    let mut notes = NoteState::default();
    let nopts = &doc.note_opts;

    // Moves to the next column or frame; false when there is none left (overset).
    macro_rules! next_column {
        () => {{
            finish_column(&mut cur, (col_lines_start, col_glyphs_start, col_decos_start, col_fills_start), cols[col], frames[fi].1.valign);
            notes.flush(&mut cur, cols[col], doc, fonts, story, marks);
            col += 1;
            if col >= cols.len() {
                out.frames.push(std::mem::take(&mut cur));
                fi += 1;
                if fi >= frames.len() {
                    false
                } else {
                    cols = frame_columns(&frames[fi].1);
                    excl = wrap_exclusions(doc, frames[fi].0);
                    cur = FrameLayout { node: frames[fi].0, ..Default::default() };
                    col = 0;
                    y = cols[0].2;
                    first_in_col = true;
                    col_lines_start = 0;
                    col_glyphs_start = 0;
                    col_decos_start = 0;
                    col_fills_start = 0;
                    true
                }
            } else {
                y = cols[col].2;
                first_in_col = true;
                col_lines_start = cur.lines.len();
                col_glyphs_start = cur.glyphs.len();
                col_decos_start = cur.decos.len();
                col_fills_start = cur.fills.len();
                true
            }
        }};
    }

    'paras: for (pi, para) in eff.iter().enumerate() {
        let para: &Para = para;
        let sp = &shaped[pi];
        let pf = &para.fmt;
        let n = sp.chars.len();
        // Lists: each level counts on through its paragraphs (from where it starts, or again
        // where a paragraph says so); a level ends the deeper ones' counts, and a paragraph
        // outside lists ends them all.
        let lvl = (pf.list_level as usize).min(8);
        match pf.list {
            ListKind::Number => {
                for c in counters.iter_mut().skip(lvl + 1) {
                    *c = 0;
                }
                if pf.restart || counters[lvl] == 0 || count_styles[lvl] != Some(pf.list_style.numbers) {
                    counters[lvl] = pf.list_style.start.max(1) - 1;
                }
                counters[lvl] += 1;
                count_styles[lvl] = Some(pf.list_style.numbers);
            }
            ListKind::Bullet => {
                for c in counters.iter_mut().skip(lvl + 1) {
                    *c = 0;
                }
            }
            ListKind::None => {
                counters = [0; 9];
                count_styles = [None; 9];
            }
        }
        // On an odd or even Lienzo: where it is already when it's at the top of one.
        let page_of = |id: u64| doc.find(id).map(|p| p.page).unwrap_or(0);
        let parity_ok = |pg: usize| match pf.start {
            ParaStart::OddPage => doc.page_number(pg) % 2 == 1,
            ParaStart::EvenPage => doc.page_number(pg) % 2 == 0,
            _ => true,
        };
        if !artistic && matches!(pf.start, ParaStart::OddPage | ParaStart::EvenPage) && first_in_col && col == 0 && !parity_ok(page_of(frames[fi].0)) {
            let from_page = page_of(frames[fi].0);
            loop {
                if !next_column!() {
                    out.overset = true;
                    break 'paras;
                }
                let pg = page_of(frames[fi].0);
                if col == 0 && pg != from_page && parity_ok(pg) {
                    break;
                }
            }
        }
        // Where the paragraph starts.
        if !artistic && !first_in_col {
            match pf.start {
                ParaStart::NextPage | ParaStart::OddPage | ParaStart::EvenPage => {
                    // On to the first frame of a later Lienzo (odd or even when it says so).
                    let from_page = page_of(frames[fi].0);
                    loop {
                        if !next_column!() {
                            out.overset = true;
                            break 'paras;
                        }
                        let pg = page_of(frames[fi].0);
                        if col == 0 && pg != from_page && parity_ok(pg) {
                            break;
                        }
                    }
                }
                ParaStart::NextColumn => {
                    if !next_column!() {
                        out.overset = true;
                        break 'paras;
                    }
                }
                ParaStart::NextFrame => {
                    let this = fi;
                    while fi == this {
                        if !next_column!() {
                            out.overset = true;
                            break 'paras;
                        }
                    }
                }
                ParaStart::Anywhere => {}
            }
        }
        if !first_in_col {
            y += pf.space_before;
        }
        // An object anchored here (a table): its own height in the flow. A table that may split
        // goes on row by row in the next columns and frames (its header rows again on top when
        // it repeats them); anything else, when it doesn't fit, goes whole to the next one.
        if let Some(aid) = para.anchor {
            if let Some(b) = doc.get(aid).and_then(|n| n.page_bounds()) {
                let table = match doc.get(aid).map(|n| &n.kind) {
                    Some(Kind::Shape(ShapeData { geom: Geom::Table(t), xf, .. })) => Some((t, xf.a())),
                    _ => None,
                };
                // Its rows' heights on the page (the whole table, whatever part it shows now).
                let (rows_h, heads, split) = match table {
                    Some((t, a)) => {
                        let ky = (a.as_coeffs()[2].powi(2) + a.as_coeffs()[3].powi(2)).sqrt();
                        let rows: Vec<f64> = (0..t.rows).map(|r| t.row_abs(r) * ky).collect();
                        let heads = if t.header && t.repeat_header { t.header_count().min(t.rows.saturating_sub(1)) } else { 0 };
                        (rows, heads, !t.keep_whole && !artistic && t.rows > 1)
                    }
                    None => (vec![b.height()], 0, false),
                };
                let n_rows = rows_h.len().max(1);
                if !split {
                    let h: f64 = rows_h.iter().sum();
                    let (cx0, _cx1, _ctop, cbottom) = cols[col];
                    if !artistic && y + h > cbottom + 0.01 && !first_in_col {
                        if !next_column!() {
                            out.overset = true;
                            break 'paras;
                        }
                    }
                    let (cx0, _, _, _) = if fi < frames.len() { cols[col] } else { (cx0, 0.0, 0.0, 0.0) };
                    cur.anchors.push((aid, Point::new(cx0 + pf.left_indent, y), 0, n_rows));
                    y += h + pf.space_after;
                    first_in_col = false;
                    continue 'paras;
                }
                let mut start = 0;
                loop {
                    let (cx0, _, _, cbottom) = cols[col];
                    let head_h: f64 = if start > 0 { rows_h[..heads].iter().sum() } else { 0.0 };
                    let (mut end, mut used) = (start, head_h);
                    while end < n_rows && y + used + rows_h[end] <= cbottom + 0.01 {
                        used += rows_h[end];
                        end += 1;
                    }
                    if end == start {
                        if first_in_col {
                            // Not even one row fits an empty column: it goes in anyway.
                            used += rows_h[start];
                            end = start + 1;
                        } else {
                            if !next_column!() {
                                out.overset = true;
                                break 'paras;
                            }
                            continue;
                        }
                    }
                    cur.anchors.push((aid, Point::new(cx0 + pf.left_indent, y), start, end));
                    y += used;
                    first_in_col = false;
                    if end >= n_rows {
                        break;
                    }
                    start = end;
                    if !next_column!() {
                        out.overset = true;
                        break 'paras;
                    }
                }
                y += pf.space_after;
                continue 'paras;
            }
        }
        let base_size = para.runs.first().map(|r| r.fmt.size).unwrap_or(12.0);
        let line_h_for = |sz: f64| match pf.leading {
            Leading::Auto(pct) => sz * pct / 100.0,
            Leading::Fixed(v) => v,
        };
        // Keep options: the lines kept together (all, or the first few) start in the next column
        // when they don't fit in what's left of this one.
        if !artistic && !first_in_col && (pf.keep_together || pf.keep_start > 0 || pf.keep_next > 0) {
            let (_, _, _, cbottom) = cols[col];
            let lh = line_h_for(base_size);
            let lines_needed = if pf.keep_together {
                let w = (cols[col].1 - cols[col].0 - pf.left_indent - pf.right_indent).max(10.0);
                let total: f64 = sp.adv.iter().sum();
                (total / w).ceil().max(1.0) as u32
            } else {
                pf.keep_start.max(1)
            } + pf.keep_next.min(1);
            if y + lh * lines_needed as f64 > cbottom + 0.01 {
                if !next_column!() {
                    out.overset = true;
                    break 'paras;
                }
            }
        }
        let para_top_line = cur.lines.len();
        // Drop cap: the first characters set large, the first lines indented beside them.
        let drop_n = if pf.drop_lines >= 2 && pf.drop_chars > 0 && n > 0 { (pf.drop_chars as usize).min(n) } else { 0 };
        let mut drop_w = 0.0;
        let mut drop_lines_left = 0u32;
        let drop_scale = if drop_n > 0 {
            let lh = line_h_for(base_size);
            let cap_px = lh * (pf.drop_lines as f64 - 1.0) + base_size * 0.72;
            let font_cap = sp.glyphs[0].first().map(|(g, _)| g.font.cap).unwrap_or(0.7);
            (cap_px / (font_cap * base_size)).max(1.0)
        } else {
            1.0
        };
        if drop_n > 0 {
            drop_w = (0..drop_n).map(|i| sp.adv[i] * drop_scale).sum::<f64>() + base_size * 0.25;
            drop_lines_left = pf.drop_lines;
        }
        // The list mark.
        let marker: Option<String> = match pf.list {
            ListKind::None => None,
            ListKind::Bullet => Some(if pf.list_style.bullet.is_empty() { "•".into() } else { pf.list_style.bullet.clone() }),
            ListKind::Number => {
                let own = list_number(counters[lvl], pf.list_style.numbers);
                // With the levels above first: 1.2, 1.2.1...
                let shown = if pf.list_style.chain && lvl > 0 {
                    let mut parts: Vec<String> = (0..lvl).map(|l| list_number(counters[l].max(1), count_styles[l].unwrap_or(NumStyle::Arabic))).collect();
                    parts.push(own);
                    parts.join(".")
                } else {
                    own
                };
                Some(format!("{}{}", shown, pf.list_style.sep))
            }
        };
        let marker_w = if marker.is_some() { if pf.list_style.indent > 0.0 { pf.list_style.indent } else { base_size * 1.4 } } else { 0.0 };
        let spine_left = left_page(frames[fi].0);
        let align = match pf.align {
            Align::ToSpine => {
                if spine_left {
                    Align::Right
                } else {
                    Align::Left
                }
            }
            Align::AwayFromSpine => {
                if spine_left {
                    Align::Left
                } else {
                    Align::Right
                }
            }
            a => a,
        };
        let justified = matches!(align, Align::Justify | Align::JustifyAll | Align::JustifyCenter | Align::JustifyRight);
        // The Paragraph Composer: all the breaks at once, for justified text in plain columns.
        let mut planned: Option<Vec<(usize, bool)>> = None;
        if justified && !artistic && pf.composer == Composer::Paragraph && excl.is_empty() && n > 0 {
            let (cx0, cx1, _, _) = cols[col];
            let widths = |k: usize| {
                let ind = pf.left_indent + marker_w + if k == 0 { pf.first_indent } else { 0.0 } + if (k as u32) < pf.drop_lines && drop_n > 0 { drop_w } else { 0.0 };
                (cx1 - pf.right_indent - (cx0 + ind)).max(1.0)
            };
            planned = knuth_plass(sp, pf, &widths, 0, drop_n);
        }
        let mut plan_k = 0usize;

        let mut i = 0usize; // next character to set
        let mut first_line = true;
        loop {
            // Characters of this line.
            let indent_l = pf.left_indent + marker_w + if first_line { pf.first_indent } else { 0.0 } + if drop_lines_left > 0 { drop_w } else { 0.0 };
            let line_size = if n == 0 { base_size } else { (i..n).take(64).map(|k| sp.size[k]).fold(0.0, f64::max).max(1.0) };
            let lh = line_h_for(line_size).max(1.0);
            let (cx0, cx1, _ctop, cbottom) = cols[col];
            // The column's footnotes take its foot.
            let cbottom = cbottom - notes.h;
            // Find a span on this band.
            let band_top = y;
            let band_bottom = y + lh;
            if !artistic && band_bottom > cbottom + 0.01 && !(first_in_col && cur.lines.len() == col_lines_start) {
                if !next_column!() {
                    out.overset = true;
                    break 'paras;
                }
                // The plan was made for that column's width: the rest of the paragraph goes line
                // by line if the new one differs.
                let (nx0, nx1, _, _) = cols[col];
                if (nx1 - nx0 - (cx1 - cx0)).abs() > 0.5 {
                    planned = None;
                }
                continue;
            }
            let spans = if artistic { vec![(cx0, cx1)] } else { free_spans(cx0 + indent_l, cx1 - pf.right_indent, band_top, band_bottom, &excl) };
            let span = spans.iter().copied().find(|(a, b)| b - a >= 24.0_f64.min(cx1 - cx0 - indent_l));
            let Some((sx0, mut sx1)) = span else {
                // Nothing fits beside the wrapped object: move down a line.
                y += lh;
                if !artistic && y > cbottom {
                    if !next_column!() {
                        out.overset = true;
                        break 'paras;
                    }
                }
                continue;
            };
            let start = i;
            let plan_before = plan_k;
            // The line's end: from the composer's plan, or filled line by line.
            let mut hyphen_end = false;
            let mut forced = false;
            let end;
            if let Some(plan) = planned.as_ref().filter(|p| plan_k < p.len()) {
                let (e, h) = plan[plan_k];
                plan_k += 1;
                end = e.max(start + 1).min(n);
                hyphen_end = h;
            } else {
                let avail = (sx1 - sx0).max(1.0);
                let mut w = 0.0;
                let mut last_break: Option<usize> = None;
                let mut last_hyph: Option<usize> = None;
                let mut j = i;
                while j < n {
                    let c = sp.chars[j];
                    if forces_break(c) {
                        j += 1;
                        forced = true;
                        break;
                    }
                    let cw = if j < drop_n {
                        0.0
                    } else if c == '\t' {
                        tab_advance(pf, sx0 - cx0 + w, 0.0, 0.0).0
                    } else if is_space(c) {
                        sp.adv[j] * pf.justify.word[if justified { 0 } else { 1 }] / 100.0
                    } else {
                        sp.adv[j]
                    };
                    if !artistic && w + cw > avail && !is_space(c) {
                        break;
                    }
                    w += cw;
                    if is_break_after(c) && !sp.nobreak[j] {
                        last_break = Some(j + 1);
                    }
                    let hyph_w = sp.hyphen_at(j).map(|h| h.1).unwrap_or(0.0);
                    if sp.hyph_after[j] && !sp.nobreak[j] && w + hyph_w <= avail {
                        last_hyph = Some(j + 1);
                    }
                    j += 1;
                }
                // Hyphenate when the word that doesn't fit would leave a wide gap.
                let limit_ok = pf.hyph.limit == 0 || hyph_run < pf.hyph.limit;
                end = if j >= n || forced || artistic {
                    j
                } else {
                    let gap_after_break = last_break.filter(|&b| b > start).map(|b| (start..b).map(|k| sp.adv[k]).sum::<f64>()).map(|used| avail - used);
                    match (last_break.filter(|&b| b > start), last_hyph.filter(|&h| h > start)) {
                        (Some(b), Some(h)) if h > b && limit_ok && gap_after_break.is_some_and(|g| g > avail * 0.12) => {
                            hyphen_end = true;
                            h
                        }
                        (Some(b), _) => b,
                        (None, Some(h)) if limit_ok => {
                            hyphen_end = true;
                            h
                        }
                        _ => {
                            if j > start {
                                j
                            } else {
                                start + 1
                            }
                        }
                    }
                };
            }
            let asc = if n == 0 { line_size * 0.8 } else { (start..end.max(start + 1).min(n)).map(|k| if k < drop_n { 0.0 } else { sp.ascent[k] }).fold(0.0, f64::max).max(line_size * 0.7) };
            let desc = if n == 0 { line_size * 0.2 } else { (start..end.max(start + 1).min(n)).map(|k| sp.descent[k]).fold(0.0, f64::max) };
            // The first line of a column: where its baseline sits (InDesign's First Baseline).
            let first_of_col = first_in_col && cur.lines.len() == col_lines_start;
            let baseline = if first_of_col {
                match frames[fi].1.opts.first_baseline {
                    FirstBaseline::Ascent => y + asc,
                    FirstBaseline::CapHeight => y + (start..end.max(start + 1).min(n)).map(|k| sp.cap.get(k).copied().unwrap_or(0.0)).fold(0.0, f64::max).max(line_size * 0.68),
                    FirstBaseline::XHeight => y + (start..end.max(start + 1).min(n)).map(|k| sp.xheight.get(k).copied().unwrap_or(0.0)).fold(0.0, f64::max).max(line_size * 0.45),
                    FirstBaseline::Leading => y + lh,
                    FirstBaseline::Fixed(v) => y + v,
                }
            } else {
                y + lh - desc.min(lh * 0.3)
            };
            // The baseline grid: the line moves down onto the next grid line, and on to the next
            // column when that takes it past the foot of this one.
            let on_grid = !artistic && (pf.grid == GridAlign::All || (pf.grid == GridAlign::First && first_line));
            let baseline = if on_grid { grid_snap(doc, &frames[fi], baseline) } else { baseline };
            if on_grid && !first_of_col && baseline + desc > cbottom + 0.01 {
                plan_k = plan_before;
                if !next_column!() {
                    out.overset = true;
                    break 'paras;
                }
                let (nx0, nx1, _, _) = cols[col];
                if (nx1 - nx0 - (cx1 - cx0)).abs() > 0.5 {
                    planned = None;
                }
                continue;
            }
            // Footnotes marked on this line take room at the column's foot: when they don't fit
            // under it, the line goes on to the next column with them.
            if !artistic {
                let mut fresh: Vec<u32> = vec![];
                for k in start..end.min(n) {
                    if let Some(id) = note_of(sp.chars[k]) {
                        if pi < n_real && story.note(id).is_some_and(|nt| !nt.end) && !notes.col.contains(&id) && !fresh.contains(&id) && !notes.placed.iter().any(|(p, _)| *p == id) {
                            fresh.push(id);
                        }
                    }
                }
                if !fresh.is_empty() {
                    let width = (cx1 - cx0).max(10.0);
                    let mut add = 0.0;
                    for (k, id) in fresh.iter().enumerate() {
                        add += if notes.col.is_empty() && k == 0 { nopts.space_above } else { nopts.between };
                        add += notes.block(doc, fonts, story, marks, *id, width).height;
                    }
                    if baseline + desc + add > cbottom + 0.01 && !first_of_col {
                        plan_k = plan_before;
                        if !next_column!() {
                            out.overset = true;
                            break 'paras;
                        }
                        let (nx0, nx1, _, _) = cols[col];
                        if (nx1 - nx0 - (cx1 - cx0)).abs() > 0.5 {
                            planned = None;
                        }
                        continue;
                    }
                    notes.col.extend(fresh);
                    notes.h += add;
                }
            }
            i = end;
            let is_last = i >= n;
            if hyphen_end {
                hyph_run += 1;
            } else {
                hyph_run = 0;
            }
            if is_last {
                sx1 -= pf.last_indent;
            }
            // Punctuation that hangs at the line's end gives the line its width.
            let mut trail = end;
            while trail > start && (is_space(sp.chars[trail - 1]) || forces_break(sp.chars[trail - 1])) {
                trail -= 1;
            }
            if pf.hang && trail > start && !hyphen_end {
                sx1 += sp.adv[trail - 1] * hang_share(sp.chars[trail - 1]);
            }
            let avail = (sx1 - sx0).max(1.0);
            // Widths: spaces at the desired word spacing, tabs to their stops.
            let mut adv: Vec<f64> = (start..end).map(|k| if k < drop_n { 0.0 } else if is_space(sp.chars[k]) { sp.adv[k] * pf.justify.word[1] / 100.0 } else { sp.adv[k] }).collect();
            let mut leaders: Vec<(usize, String)> = vec![];
            {
                let mut pen = sx0 - cx0;
                for k in start..end {
                    if sp.chars[k] == '\t' {
                        // What follows up to the next tab (for right, centred and decimal stops).
                        let mut after = 0.0;
                        let mut before_dec = 0.0;
                        let mut seen_dec = false;
                        for m in k + 1..end {
                            let c = sp.chars[m];
                            if c == '\t' {
                                break;
                            }
                            if !seen_dec && (c == '.' || c == ',') {
                                seen_dec = true;
                            }
                            if !seen_dec {
                                before_dec += adv[m - start];
                            }
                            after += adv[m - start];
                        }
                        let (a, leader) = tab_advance(pf, pen, after, before_dec);
                        adv[k - start] = a;
                        if !leader.is_empty() {
                            leaders.push((k, leader));
                        }
                    }
                    pen += adv[k - start];
                }
            }
            let hyphen_w = if hyphen_end { sp.hyphen_at(end.saturating_sub(1)).map(|x| x.1).unwrap_or(0.0) } else { 0.0 };
            let content_w: f64 = (start..trail).map(|k| adv[k - start]).sum::<f64>() + hyphen_w;
            let spaces: Vec<usize> = (start..trail).filter(|&k| is_space(sp.chars[k]) && k >= drop_n).collect();
            let has_tab = (start..trail).any(|k| sp.chars[k] == '\t');
            // Justification: word spacing up to its maximum, then letter spacing, then glyph
            // scaling; past them all, the words take the rest. A tight line uses the minimums.
            let justify_line = justified && !has_tab && (!is_last || align == Align::JustifyAll) && !forced;
            let mut word_extra = 0.0;
            let mut letter_extra = 0.0;
            let mut glyph_k = 1.0;
            if justify_line {
                let mut need = avail - content_w;
                let space_total: f64 = spaces.iter().map(|&k| sp.adv[k]).sum();
                let letters = (start..trail).filter(|&k| !is_space(sp.chars[k]) && k >= drop_n).count().saturating_sub(1) as f64;
                let [wmin, wdes, wmax] = pf.justify.word;
                let [lmin, ldes, lmax] = pf.justify.letter;
                let [gmin, _gdes, gmax] = pf.justify.glyph;
                let em = base_size;
                if need >= 0.0 {
                    if !spaces.is_empty() {
                        let room = space_total * (wmax - wdes).max(0.0) / 100.0;
                        let take = need.min(room);
                        word_extra = take / spaces.len() as f64;
                        need -= take;
                    }
                    if need > 0.0 && letters > 0.0 && lmax > ldes {
                        let room = letters * em * (lmax - ldes) / 100.0 * 0.25;
                        let take = need.min(room);
                        letter_extra = take / letters;
                        need -= take;
                    }
                    if need > 0.0 && gmax > 100.0 {
                        let glyphs_w: f64 = (start..trail).filter(|&k| !is_space(sp.chars[k])).map(|k| adv[k - start]).sum();
                        if glyphs_w > 0.0 {
                            let k = (1.0 + need / glyphs_w).min(gmax / 100.0);
                            need -= glyphs_w * (k - 1.0);
                            glyph_k = k;
                        }
                    }
                    if need > 0.0 {
                        if !spaces.is_empty() {
                            word_extra += need / spaces.len() as f64;
                        } else if letters > 0.0 {
                            letter_extra += need / letters;
                        } else if pf.justify.single == Align::Justify {
                            letter_extra = 0.0;
                        }
                    }
                } else {
                    // Tighter than the desired spacing (the composer allowed it).
                    let mut over = -need;
                    if !spaces.is_empty() {
                        let room = space_total * (wdes - wmin).max(0.0) / 100.0;
                        let take = over.min(room);
                        word_extra = -take / spaces.len() as f64;
                        over -= take;
                    }
                    if over > 0.0 && letters > 0.0 && ldes > lmin {
                        let room = letters * em * (ldes - lmin) / 100.0 * 0.25;
                        let take = over.min(room);
                        letter_extra = -take / letters;
                        over -= take;
                    }
                    if over > 0.0 && gmin < 100.0 {
                        let glyphs_w: f64 = (start..trail).filter(|&k| !is_space(sp.chars[k])).map(|k| adv[k - start]).sum();
                        if glyphs_w > 0.0 {
                            glyph_k = (1.0 - over / glyphs_w).max(gmin / 100.0);
                        }
                    }
                }
            }
            let set_w = content_w + word_extra * spaces.len() as f64 + letter_extra * (trail.saturating_sub(start).saturating_sub(1)) as f64 + (glyph_k - 1.0) * (start..trail).filter(|&k| !is_space(sp.chars[k])).map(|k| adv[k - start]).sum::<f64>();
            let last_align = match align {
                Align::JustifyCenter if is_last || forced => Align::Center,
                Align::JustifyRight if is_last || forced => Align::Right,
                Align::Justify | Align::JustifyCenter | Align::JustifyRight if is_last || forced => Align::Left,
                Align::Justify | Align::JustifyAll | Align::JustifyCenter | Align::JustifyRight if !justify_line && spaces.is_empty() => pf.justify.single,
                a => a,
            };
            let mut x = match last_align {
                Align::Center => sx0 + (avail - set_w) / 2.0,
                Align::Right => sx1 - set_w,
                _ => sx0,
            };
            if artistic {
                x = sx0 + match align {
                    Align::Center => -set_w / 2.0,
                    Align::Right => -set_w,
                    _ => 0.0,
                };
            }
            // Punctuation at the line's start hangs into the margin.
            if pf.hang && start < trail && start >= drop_n {
                x -= sp.adv[start] * hang_share(sp.chars[start]);
            }
            let top = baseline - asc;
            let bottom = baseline + desc;
            let mut carets = Vec::with_capacity(end - start + 1);
            let mut pen = x;
            for k in start..end {
                carets.push(pen);
                if k < drop_n {
                    continue;
                }
                let c = sp.chars[k];
                let mut a = adv[k - start];
                let visible = !(is_space(c) || c == '\t' || forces_break(c) || c == '\u{00AD}' || c == '\u{200B}');
                if visible {
                    a *= glyph_k;
                    for (g, _) in &sp.glyphs[k] {
                        cur.glyphs.push(LGlyph { font: g.font.clone(), gid: g.gid, x: pen + g.dx * glyph_k, y: baseline + g.dy, size: g.size, color: g.color, sx: g.sx * glyph_k, sy: g.sy, skew: g.skew, turn: NO_TURN });
                    }
                }
                if is_space(c) && k < trail {
                    a += word_extra;
                }
                if k + 1 < trail && visible {
                    a += letter_extra;
                }
                // A tab's leader fills its gap.
                if let Some((_, leader)) = leaders.iter().find(|(kk, _)| *kk == k) {
                    let f = &para.runs[sp.fmt_idx[k]].fmt;
                    if let Some(font) = fonts.face(&f.family, &f.style) {
                        let shaped = font.shape(leader);
                        let lw: f64 = shaped.iter().map(|g| g.adv * f.size).sum();
                        if lw > 0.5 {
                            let mut lx = (pen / lw).ceil() * lw;
                            while lx + lw <= pen + a - 1.0 {
                                let mut gx = lx;
                                for g in shaped.iter() {
                                    cur.glyphs.push(LGlyph { font: font.clone(), gid: g.gid, x: gx + g.dx * f.size, y: baseline, size: f.size, color: f.color, sx: 1.0, sy: 1.0, skew: 0.0, turn: NO_TURN });
                                    gx += g.adv * f.size;
                                }
                                lx += lw;
                            }
                        }
                    }
                }
                // Highlight, underline and strike-through.
                let f = &para.runs[sp.fmt_idx[k]].fmt;
                if let Some(hc) = f.highlight {
                    if !forces_break(c) && a > 0.0 {
                        let (ht, hb) = (baseline - sp.ascent[k].max(f.size * 0.75), baseline + sp.descent[k].max(f.size * 0.2));
                        match cur.fills.last_mut() {
                            Some(last) if last.color == hc && (last.rect.y0 - ht).abs() < 0.01 && (last.rect.y1 - hb).abs() < 0.01 && (last.rect.x1 - pen).abs() < 0.6 => last.rect.x1 = pen + a,
                            _ => cur.fills.push(Fill { rect: Rect::new(pen, ht, pen + a, hb), color: hc }),
                        }
                    }
                }
                if (f.underline || f.strike) && !forces_break(c) {
                    let font = sp.glyphs[k].first().map(|(g, _)| g.font.clone());
                    if let Some(font) = font {
                        let size = effective_size(f);
                        let mut line = |o: &LineOpts, y: f64, up: bool| {
                            let thick = if o.weight > 0.0 { o.weight } else { (font.underline_thick * size).max(0.5) };
                            let y = if up { y - o.offset } else { y + o.offset };
                            let color = o.color.unwrap_or(f.color);
                            if o.double {
                                let t = (thick * 0.6).max(0.4);
                                cur.decos.push(Deco { x0: pen, x1: pen + a, y: y - thick * 0.7, thick: t, color });
                                cur.decos.push(Deco { x0: pen, x1: pen + a, y: y + thick * 0.7, thick: t, color });
                            } else {
                                cur.decos.push(Deco { x0: pen, x1: pen + a, y, thick, color });
                            }
                        };
                        if f.underline {
                            line(&f.under, baseline + font.underline_pos * size, false);
                        }
                        if f.strike {
                            line(&f.strike_opts, baseline - font.cap * size * 0.45, true);
                        }
                    }
                }
                pen += a;
            }
            // The hyphen at a hyphenated line's end.
            if hyphen_end {
                if let Some((glyphs, w)) = sp.hyphen_at(end.saturating_sub(1)).cloned() {
                    for g in glyphs {
                        cur.glyphs.push(LGlyph { font: g.font.clone(), gid: g.gid, x: pen + g.dx, y: baseline + g.dy, size: g.size, color: g.color, sx: g.sx, sy: g.sy, skew: g.skew, turn: NO_TURN });
                    }
                    pen += w;
                }
            }
            carets.push(pen);
            // Drop cap glyphs at the first line.
            if first_line && drop_n > 0 {
                let mut dx = sx0 - drop_w;
                let cap_base = baseline + line_h_for(base_size) * (pf.drop_lines as f64 - 1.0);
                for k in 0..drop_n {
                    for (g, _) in &sp.glyphs[k] {
                        cur.glyphs.push(LGlyph { font: g.font.clone(), gid: g.gid, x: dx + g.dx * drop_scale, y: cap_base, size: g.size * drop_scale, color: g.color, sx: g.sx, sy: g.sy, skew: g.skew, turn: NO_TURN });
                    }
                    if let Some(c) = carets.get_mut(k) {
                        *c = dx;
                    }
                    dx += sp.adv[k] * drop_scale;
                }
            }
            // List mark.
            if first_line {
                if let Some(m) = &marker {
                    let f = para.runs.first().map(|r| r.fmt.clone()).unwrap_or_default();
                    if let Some(font) = fonts.face(&f.family, &f.style) {
                        let mx = sx0 - marker_w;
                        let mut mpen = mx;
                        for g in font.shape(m).iter() {
                            cur.glyphs.push(LGlyph { font: font.clone(), gid: g.gid, x: mpen + g.dx * f.size, y: baseline, size: f.size, color: f.color, sx: 1.0, sy: 1.0, skew: 0.0, turn: NO_TURN });
                            mpen += g.adv * f.size;
                        }
                    }
                }
            }
            max_w = max_w.max(pen - x.min(sx0));
            cur.lines.push(LLine { para: pi, start, end, baseline, top, bottom, carets });
            first_in_col = false;
            first_line = false;
            if drop_lines_left > 0 {
                drop_lines_left -= 1;
            }
            y = baseline + desc.min(lh * 0.3).max(0.0);
            y = y.max(top + lh);
            // A column or frame break: what follows starts in the next column or frame.
            let brk = if end > start { sp.chars[end - 1] } else { ' ' };
            if !artistic && (brk == COL_BREAK_C || brk == FRAME_BREAK_C) {
                let this = fi;
                if !next_column!() {
                    if !is_last {
                        out.overset = true;
                    }
                    break 'paras;
                }
                while brk == FRAME_BREAK_C && fi == this {
                    if !next_column!() {
                        out.overset = !is_last;
                        break 'paras;
                    }
                }
            }
            if is_last {
                break;
            }
        }
        // Rules and shading round the paragraph's lines in this frame.
        decorate_para(&mut cur, para_top_line, pi, pf, &cols);
        y += pf.space_after;
    }
    if !out.overset && fi < frames.len() {
        finish_column(&mut cur, (col_lines_start, col_glyphs_start, col_decos_start, col_fills_start), cols[col.min(cols.len() - 1)], frames[fi.min(frames.len() - 1)].1.valign);
        let used_h = cur.lines.last().map(|l| l.bottom).unwrap_or(0.0) + notes.h;
        notes.flush(&mut cur, cols[col.min(cols.len() - 1)], doc, fonts, story, marks);
        cur.natural = (max_w, used_h);
        out.frames.push(cur);
        // Frames the story didn't reach stay empty.
        for (id, _) in frames.iter().skip(fi + 1) {
            out.frames.push(FrameLayout { node: *id, ..Default::default() });
        }
    }
    // The endnotes' lines show but aren't the story's own paragraphs.
    if eff.len() > n_real {
        for f in &mut out.frames {
            f.lines.retain(|l| l.para < n_real);
        }
    }
    (out, notes.placed)
}

/// A paragraph's shading behind its lines and its rules above and below (InDesign's Paragraph
/// Shading and Rules): the lines from `from` that belong to paragraph `pi`.
fn decorate_para(cur: &mut FrameLayout, from: usize, pi: usize, pf: &ParaFmt, cols: &[(f64, f64, f64, f64)]) {
    if pf.shading.is_none() && pf.rule_above.is_none() && pf.rule_below.is_none() && pf.border.is_none() {
        return;
    }
    let lines: Vec<&LLine> = cur.lines[from.min(cur.lines.len())..].iter().filter(|l| l.para == pi).collect();
    let (Some(first), Some(last)) = (lines.first(), lines.last()) else { return };
    // The column the paragraph's first line is in.
    let x_mid = first.carets.first().copied().unwrap_or(0.0);
    let col = cols.iter().find(|c| x_mid >= c.0 - 1.0 && x_mid <= c.1 + 1.0).copied().unwrap_or(cols[0]);
    let (c0, c1) = (col.0 + pf.left_indent, col.1 - pf.right_indent);
    let text_w = |l: &LLine| (l.carets.first().copied().unwrap_or(c0), l.carets.last().copied().unwrap_or(c1));
    if let Some(s) = &pf.shading {
        let top = lines.iter().map(|l| l.top).fold(f64::MAX, f64::min);
        let bottom = lines.iter().map(|l| l.bottom).fold(f64::MIN, f64::max);
        cur.fills.push(Fill { rect: Rect::new(c0 - s.pad[3], top - s.pad[0], c1 + s.pad[1], bottom + s.pad[2]), color: s.color });
    }
    // The border round it: each side its own weight, over the shading.
    if let Some(b) = &pf.border {
        let top = lines.iter().map(|l| l.top).fold(f64::MAX, f64::min);
        let bottom = lines.iter().map(|l| l.bottom).fold(f64::MIN, f64::max);
        let r = Rect::new(c0 - b.pad[3], top - b.pad[0], c1 + b.pad[1], bottom + b.pad[2]);
        let [wt, wr, wb, wl] = b.weight;
        let sides = [
            (wt, Rect::new(r.x0 - wl / 2.0, r.y0 - wt / 2.0, r.x1 + wr / 2.0, r.y0 + wt / 2.0)),
            (wb, Rect::new(r.x0 - wl / 2.0, r.y1 - wb / 2.0, r.x1 + wr / 2.0, r.y1 + wb / 2.0)),
            (wl, Rect::new(r.x0 - wl / 2.0, r.y0 - wt / 2.0, r.x0 + wl / 2.0, r.y1 + wb / 2.0)),
            (wr, Rect::new(r.x1 - wr / 2.0, r.y0 - wt / 2.0, r.x1 + wr / 2.0, r.y1 + wb / 2.0)),
        ];
        for (w, rect) in sides {
            if w > 0.0 {
                cur.fills.push(Fill { rect, color: b.color });
            }
        }
    }
    if let Some(r) = &pf.rule_above {
        let (x0, x1) = if r.column { (c0, c1) } else { text_w(first) };
        cur.decos.push(Deco { x0: x0 + r.left, x1: x1 - r.right, y: first.top - r.offset, thick: r.weight.max(0.1), color: r.color });
    }
    if let Some(r) = &pf.rule_below {
        let (x0, x1) = if r.column { (c0, c1) } else { text_w(last) };
        cur.decos.push(Deco { x0: x0 + r.left, x1: x1 - r.right, y: last.baseline + r.offset, thick: r.weight.max(0.1), color: r.color });
    }
}

/// Vertical alignment of the lines set in one column (lines, glyphs and decorations from `from`):
/// top, centre, bottom, or spread over the column (vertical justification).
fn finish_column(cur: &mut FrameLayout, from: (usize, usize, usize, usize), col: (f64, f64, f64, f64), va: VAlign) {
    let (lf, gf, df, ff) = from;
    if va == VAlign::Top || lf >= cur.lines.len() || col.3 > 1.0e5 {
        return;
    }
    let used = cur.lines.last().map(|l| l.bottom).unwrap_or(col.2) - col.2;
    let free = (col.3 - col.2) - used;
    if free <= 0.0 {
        return;
    }
    // Each line's shift.
    let count = cur.lines.len() - lf;
    let shift = |li: usize| -> f64 {
        match va {
            VAlign::Center => free / 2.0,
            VAlign::Bottom => free,
            VAlign::Justify if count > 1 => free * li as f64 / (count - 1) as f64,
            _ => 0.0,
        }
    };
    let bands: Vec<(f64, f64, f64)> = cur.lines[lf..].iter().enumerate().map(|(k, l)| (l.top, l.bottom, shift(k))).collect();
    let dy_at = |y: f64| -> f64 {
        // The shift of the line a mark sits in (or the nearest above it).
        let mut d = bands.first().map(|b| b.2).unwrap_or(0.0);
        for (t, _, s) in &bands {
            if y >= *t - 0.5 {
                d = *s;
            }
        }
        d
    };
    for (k, l) in cur.lines[lf..].iter_mut().enumerate() {
        let d = shift(k);
        l.baseline += d;
        l.top += d;
        l.bottom += d;
    }
    for g in &mut cur.glyphs[gf..] {
        g.y += dy_at(g.y);
    }
    let (dn, fnn) = (cur.decos.len(), cur.fills.len());
    for d in &mut cur.decos[df.min(dn)..] {
        d.y += dy_at(d.y);
    }
    for f in &mut cur.fills[ff.min(fnn)..] {
        let dy = dy_at(f.rect.center().y);
        f.rect = f.rect + kurbo::Vec2::new(0.0, dy);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc(pages: usize) -> Document {
        crate::sample::new_document(&crate::sample::NewDoc {
            title: "t".into(),
            kind: DocKind::Layout,
            w: 300.0,
            h: 400.0,
            pages,
            facing: false,
            margins: 20.0,
            columns: 1,
            gutter: 0.0,
            bleed: 0.0,
            dpi: 72.0,
            unit: Unit::Pt,
            color: ColorMode::Rgb,
            profile: None,
            transparent: false,
        })
    }

    fn cf() -> CharFmt {
        CharFmt { family: "Georgia".into(), style: "Regular".into(), size: 10.0, ..Default::default() }
    }

    /// A frame `h` tall on page `page`, in story `sid`.
    fn frame(d: &mut Document, page: usize, fid: u64, sid: u64, h: f64) {
        let t = TextData { kind: TextKind::Frame, w: 200.0, h, xf: Xf::translate(20.0, 20.0), story: sid, columns: 1, gutter: 0.0, inset: 0.0, valign: VAlign::Top, fill: Paint::None, stroke: StrokeStyle::default(), opts: FrameOpts::default() };
        d.pages[page].layers[0].children.push(Node::new(fid, "f", Kind::Text(t)));
    }

    #[test]
    fn footnotes_sit_at_the_foot_and_endnotes_after() {
        let fonts = FontDb::quick();
        let mut d = doc(1);
        let (sid, fid) = (500, 501);
        let mut p = Para::new("Texto con nota", "[Párrafo básico]", cf(), ParaFmt::default());
        p.insert(5, &note_char(1).to_string(), cf());
        let mut q = Para::new("Otra", "[Párrafo básico]", cf(), ParaFmt::default());
        q.insert(4, &note_char(2).to_string(), cf());
        let mut s = Story::new(sid, vec![p, q], vec![fid]);
        s.notes.push(Note { id: 1, end: false, paras: vec![Para::new("Una nota al pie.", "[Párrafo básico]", CharFmt { size: 8.0, ..cf() }, ParaFmt::default())] });
        s.notes.push(Note { id: 2, end: true, paras: vec![Para::new("Una nota al final.", "[Párrafo básico]", cf(), ParaFmt::default())] });
        d.stories.push(s.clone());
        frame(&mut d, 0, fid, sid, 300.0);
        let l = layout_story(&d, &fonts, &s);
        let f = l.frame(fid).expect("frame");
        // The note's glyphs at the foot of the frame, under a rule.
        assert!(f.glyphs.iter().any(|g| g.y > 270.0), "footnote at the foot");
        assert!(f.decos.iter().any(|dc| dc.y > 250.0 && (dc.x1 - dc.x0) > 30.0), "rule above the notes");
        // The mark shows its number (glyphs where its character is).
        let line = &f.lines[0];
        assert!(line.carets[6] > line.carets[5], "the mark takes room");
        // The endnote: a title and its text after the story's own lines, which stay two.
        assert_eq!(f.lines.len(), 2);
        let last_body = f.lines.iter().map(|x| x.baseline).fold(0.0, f64::max);
        assert!(f.glyphs.iter().filter(|g| g.y > last_body + 5.0 && g.y < 250.0).count() > 10, "endnotes after the text");
    }

    #[test]
    fn lists_levels_grid_highlight_pages_nested_grep() {
        let fonts = FontDb::quick();
        let mut d = doc(2);
        d.char_styles.push(CharStyle { name: "Rojo".into(), color: Some(Rgba::hex(0xFF0000)), ..Default::default() });
        d.baseline_grid = BaselineGrid { start: 30.0, every: 20.0, ..Default::default() };
        let (sid, f1, f2) = (600, 601, 602);
        let num = |lvl: u32| {
            let mut pf = ParaFmt { list: ListKind::Number, list_level: lvl, ..Default::default() };
            pf.list_style.chain = true;
            Para::new("a", "[Párrafo básico]", cf(), pf)
        };
        let mut hl = Para::new("resaltado", "[Párrafo básico]", CharFmt { highlight: Some(Rgba::hex(0xFFFF00)), under: LineOpts { double: true, ..Default::default() }, underline: true, ..cf() }, ParaFmt::default());
        hl.fmt.grid = GridAlign::All;
        let mut nested = Para::new("Primera palabra y 2024", "[Párrafo básico]", cf(), ParaFmt::default());
        nested.fmt.nested = vec![NestedStyle { style: "Rojo".into(), count: 1, unit: NestUnit::Words, through: false }];
        nested.fmt.grep = vec![GrepStyle { style: "Rojo".into(), pattern: r"\d+".into() }];
        let mut next_page = Para::new("Lienzo dos", "[Párrafo básico]", cf(), ParaFmt::default());
        next_page.fmt.start = ParaStart::NextPage;
        let s = Story::new(sid, vec![num(0), num(1), num(1), hl, nested, next_page], vec![f1, f2]);
        d.stories.push(s.clone());
        frame(&mut d, 0, f1, sid, 300.0);
        frame(&mut d, 1, f2, sid, 300.0);
        let l = layout_story(&d, &fonts, &s);
        let a = l.frame(f1).expect("first frame");
        // Marks: "1." then "1.1." and "1.2." (two and four glyphs before the "a").
        let glyphs_on = |li: usize| {
            let b = a.lines[li].baseline;
            a.glyphs.iter().filter(|g| (g.y - b).abs() < 0.5).count()
        };
        assert_eq!(glyphs_on(0), 3);
        assert_eq!(glyphs_on(1), 5);
        assert_eq!(glyphs_on(2), 5);
        // The highlighted line sits on the baseline grid (page y = 30 + k·20).
        let hl_line = a.lines.iter().find(|x| x.para == 3).expect("highlight line");
        let page_y = hl_line.baseline + 20.0;
        assert!(((page_y - 30.0) / 20.0 - ((page_y - 30.0) / 20.0).round()).abs() < 1e-6, "on the grid: {page_y}");
        assert!(a.fills.iter().any(|f| f.color == Rgba::hex(0xFFFF00) && f.rect.width() > 20.0), "highlight behind the text");
        let b = hl_line.baseline;
        assert!(a.decos.iter().filter(|dc| dc.y > b && dc.y < b + 6.0).count() >= 2, "double underline");
        // Nested style on the first word, GREP style on the digits, the rest as it was.
        let nl = a.lines.iter().find(|x| x.para == 4).expect("nested line");
        let red = a.glyphs.iter().filter(|g| (g.y - nl.baseline).abs() < 0.5 && g.color == Rgba::hex(0xFF0000)).count();
        assert_eq!(red, "Primera".len() + "2024".len());
        // The last paragraph starts on the next Lienzo's frame.
        let b2 = l.frame(f2).expect("second frame");
        assert!(b2.lines.iter().any(|x| x.para == 5));
        assert!(!a.lines.iter().any(|x| x.para == 5));
    }
}
