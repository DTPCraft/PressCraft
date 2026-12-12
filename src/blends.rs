//! Mezclar (CorelDRAW's and TraceDraw's Blend): two objects joined by a live series of in-between
//! copies that go step by step from one to the other in shape, fill and outline colour, outline
//! width, opacity, size and place (and turn, when asked). A blend is a group holding its two ends
//! and the steps made between them; the steps are made again whenever an end moves, changes shape
//! or colour, or the blend's settings change, so it stays live (as Silueta does, src/contour.rs).
//! Shapes of any number of nodes blend smoothly: their outlines are cut into the same number of
//! pieces, closed ones turned to start at matching points and run the same way round. Text blends
//! through its letters' outlines; what has no outline (pictures, tables, charts) blends its box.
//! The tool drags from one object to another; its options set the steps, the turn (with «Bucle»),
//! the way colours go round the wheel and how the objects and the colours are spaced.

use crate::app::{App, DocTab};
use crate::model::*;
use crate::text::StoryLayout;
use crate::theme::{num_field, section, segmented, Tip};
use eframe::egui::{self, RichText};
use kurbo::{Affine, BezPath, ParamCurve, PathEl, Point, Rect, Shape as _};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// A blend, set on the group that holds it: its two ends (`from` below, `to` on top, two of the
/// group's members by id) and the steps made between them (`made`, the group's other members).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BlendSpec {
    pub from: u64,
    pub to: u64,
    pub made: Vec<u64>,
    /// How many objects go between the two ends.
    pub steps: u32,
    /// How far the steps turn from the start to the end (degrees, clockwise as the Lienzo turns
    /// objects), and whether they also turn round the blend's middle (a loop).
    pub rotation: f64,
    pub looped: bool,
    /// How the colours go: 0 straight from one to the other, 1 round the colour wheel clockwise
    /// (the hue increasing), 2 counterclockwise.
    pub colors: u8,
    /// How the objects and the colours are spaced along the blend (-100..100, 0 evenly; above 0
    /// they gather at the start, below 0 at the end).
    pub accel: f64,
    pub color_accel: f64,
}

impl Default for BlendSpec {
    fn default() -> Self {
        BlendSpec { from: 0, to: 0, made: vec![], steps: 20, rotation: 0.0, looped: false, colors: 0, accel: 0.0, color_accel: 0.0 }
    }
}

impl BlendSpec {
    /// Its settings alone (no ends, no steps): what the next blend is made with.
    pub fn settings(&self) -> BlendSpec {
        BlendSpec { from: 0, to: 0, made: vec![], ..self.clone() }
    }
}

/// Where a step of a blend falls (0 the start, 1 the end) once spaced by an acceleration.
pub fn ease(t: f64, accel: f64) -> f64 {
    let p = 4f64.powf(accel.clamp(-100.0, 100.0) / 100.0);
    t.clamp(0.0, 1.0).powf(p)
}

// ---------------------------------------------------------------------------------------------
// Colours

/// A colour between two: straight through, or round the hue wheel one way or the other.
pub fn mix_color(a: Rgba, b: Rgba, t: f32, way: u8) -> Rgba {
    if way == 0 {
        return a.lerp(b, t);
    }
    let (ha, hb) = (a.to_hsv(), b.to_hsv());
    // A grey has no hue of its own: it takes the other colour's.
    let (mut h0, mut h1) = (ha[0], hb[0]);
    if ha[1] < 1e-4 {
        h0 = h1;
    }
    if hb[1] < 1e-4 {
        h1 = h0;
    }
    let d = if way == 1 { (h1 - h0).rem_euclid(360.0) } else { -(h0 - h1).rem_euclid(360.0) };
    let s = ha[1] + (hb[1] - ha[1]) * t;
    let v = ha[2] + (hb[2] - ha[2]) * t;
    Rgba::from_hsv((h0 + d * t).rem_euclid(360.0), s, v).with_a(a.a + (b.a - a.a) * t)
}

/// The same paint with every colour `k` times as opaque.
fn fade(p: &Paint, k: f32) -> Paint {
    if k >= 0.999 {
        return p.clone();
    }
    let mut p = p.clone();
    match &mut p {
        Paint::Solid(c) => c.a *= k,
        _ => {
            if let Some(g) = p.gradient_mut() {
                for s in &mut g.stops {
                    s.1.a *= k;
                }
            }
        }
    }
    p
}

/// A gradient with `g`'s stops and places, every stop `c`.
fn flat(g: &Gradient, c: Rgba) -> Gradient {
    Gradient { stops: g.stops.iter().map(|s| (s.0, c)).collect(), start: g.start, end: g.end, mids: g.mids.clone() }
}

fn mix_gradient(a: &Gradient, b: &Gradient, t: f32, way: u8) -> Gradient {
    let stops: Vec<(f32, Rgba)> = if a.stops.len() == b.stops.len() {
        a.stops.iter().zip(&b.stops).map(|(x, y)| (x.0 + (y.0 - x.0) * t, mix_color(x.1, y.1, t, way))).collect()
    } else {
        // Every place either one has a stop, each gradient's colour there.
        let mut at: Vec<f32> = a.stops.iter().chain(&b.stops).map(|s| s.0).collect();
        at.sort_by(|x, y| x.total_cmp(y));
        at.dedup_by(|x, y| (*x - *y).abs() < 1e-4);
        at.into_iter().map(|u| (u, mix_color(a.color_at(u), b.color_at(u), t, way))).collect()
    };
    let l = |x: [f64; 2], y: [f64; 2]| [x[0] + (y[0] - x[0]) * t as f64, x[1] + (y[1] - x[1]) * t as f64];
    let mids = if a.mids.len() == b.mids.len() && a.stops.len() == b.stops.len() { a.mids.iter().zip(&b.mids).map(|(x, y)| x + (y - x) * t).collect() } else { vec![] };
    Gradient { stops, start: l(a.start, b.start), end: l(a.end, b.end), mids }
}

/// A gradient fill of the same kind as `like` (linear when it isn't one).
fn gradient_like(like: &Paint, g: Gradient) -> Paint {
    match like {
        Paint::Radial(_) => Paint::Radial(g),
        Paint::Conical(_) => Paint::Conical(g),
        Paint::Square(_) => Paint::Square(g),
        Paint::Shaped(_) => Paint::Shaped(g),
        _ => Paint::Linear(g),
    }
}

/// No paint as the other one, every colour see-through (a fill or an outline that fades in).
fn clear_like(p: &Paint) -> Paint {
    match p {
        Paint::Solid(c) => Paint::Solid(c.with_a(0.0)),
        _ => match p.gradient() {
            Some(g) => gradient_like(p, flat(g, g.stops.first().map(|s| s.1).unwrap_or(Rgba::CLEAR).with_a(0.0))),
            None => Paint::Solid(p.main_color().unwrap_or(Rgba::CLEAR).with_a(0.0)),
        },
    }
}

/// A paint between two: colours with colours, gradients stop by stop.
pub fn mix_paint(a: &Paint, b: &Paint, t: f32, way: u8) -> Paint {
    match (a, b) {
        (Paint::None, Paint::None) => Paint::None,
        (Paint::None, o) => mix_paint(&clear_like(o), o, t, way),
        (o, Paint::None) => mix_paint(o, &clear_like(o), t, way),
        (Paint::Solid(x), Paint::Solid(y)) => Paint::Solid(mix_color(*x, *y, t, way)),
        _ => match (a.gradient(), b.gradient()) {
            (Some(ga), Some(gb)) => gradient_like(if t < 0.5 { a } else { b }, mix_gradient(ga, gb, t, way)),
            (Some(ga), None) => gradient_like(a, mix_gradient(ga, &flat(ga, b.main_color().unwrap_or(Rgba::CLEAR)), t, way)),
            (None, Some(gb)) => gradient_like(b, mix_gradient(&flat(gb, a.main_color().unwrap_or(Rgba::CLEAR)), gb, t, way)),
            (None, None) => Paint::Solid(mix_color(a.main_color().unwrap_or(Rgba::CLEAR), b.main_color().unwrap_or(Rgba::CLEAR), t, way)),
        },
    }
}

// ---------------------------------------------------------------------------------------------
// Outlines

/// A sub-path as cubic pieces: where it starts and each piece's two handles and end. `tail`: how
/// many of its last pieces only close it (an open path closed to blend with a closed one).
#[derive(Clone, Debug)]
struct Sub {
    start: Point,
    segs: Vec<[Point; 3]>,
    closed: bool,
    tail: usize,
}

fn line_seg(a: Point, b: Point) -> [Point; 3] {
    [a.lerp(b, 1.0 / 3.0), a.lerp(b, 2.0 / 3.0), b]
}

impl Sub {
    fn end(&self) -> Point {
        self.segs.last().map(|s| s[2]).unwrap_or(self.start)
    }
    /// Its nodes: where each piece starts (and, open, where the last one ends).
    fn nodes(&self) -> Vec<Point> {
        let mut v = vec![self.start];
        let n = self.segs.len();
        for (i, s) in self.segs.iter().enumerate() {
            if !(self.closed && i + 1 == n) {
                v.push(s[2]);
            }
        }
        v
    }
    fn bez(&self) -> BezPath {
        let mut b = BezPath::new();
        b.move_to(self.start);
        for s in &self.segs {
            b.curve_to(s[0], s[1], s[2]);
        }
        if self.closed {
            b.close_path();
        }
        b
    }
    fn area(&self) -> f64 {
        if self.closed {
            self.bez().area()
        } else {
            0.0
        }
    }
    /// How big it is (its box, with a little for its length), to pair it with another.
    fn size(&self) -> f64 {
        let mut r = Rect::from_points(self.start, self.start);
        let mut len = 0.0;
        let mut p0 = self.start;
        for s in &self.segs {
            for q in s {
                r = r.union_pt(*q);
            }
            len += p0.distance(s[2]);
            p0 = s[2];
        }
        r.width() * r.height() + len * 1e-3
    }
    fn centroid(&self) -> Point {
        let n = self.nodes();
        let k = n.len().max(1) as f64;
        let s = n.iter().fold(kurbo::Vec2::ZERO, |a, p| a + p.to_vec2());
        (s / k).to_point()
    }
    /// The other way round.
    fn reversed(&self) -> Sub {
        let n = self.segs.len();
        let start_of = |i: usize| if i == 0 { self.start } else { self.segs[i - 1][2] };
        let segs = (0..n).rev().map(|i| [self.segs[i][1], self.segs[i][0], start_of(i)]).collect();
        Sub { start: self.end(), segs, closed: self.closed, tail: 0 }
    }
    /// A closed one started at its node `k`.
    fn rotated(&self, k: usize) -> Sub {
        let n = self.segs.len();
        if n == 0 || k % n == 0 {
            return self.clone();
        }
        let k = k % n;
        let start = self.segs[k - 1][2];
        let segs = self.segs[k..].iter().chain(&self.segs[..k]).copied().collect();
        Sub { start, segs, closed: self.closed, tail: 0 }
    }
    /// Cut into `n` pieces, the longest halved each time (its shape doesn't change).
    fn split_to(&mut self, n: usize) {
        while self.segs.len() < n {
            let len = |i: usize, s: &[Point; 3], segs: &Vec<[Point; 3]>, start: Point| {
                let p0 = if i == 0 { start } else { segs[i - 1][2] };
                p0.distance(s[0]) + s[0].distance(s[1]) + s[1].distance(s[2])
            };
            let Some(i) = (0..self.segs.len()).max_by(|a, b| len(*a, &self.segs[*a], &self.segs, self.start).total_cmp(&len(*b, &self.segs[*b], &self.segs, self.start))) else { return };
            let p0 = if i == 0 { self.start } else { self.segs[i - 1][2] };
            let s = self.segs[i];
            let (l, r) = kurbo::CubicBez::new(p0, s[0], s[1], s[2]).subdivide();
            self.segs[i] = [l.p1, l.p2, l.p3];
            self.segs.insert(i + 1, [r.p1, r.p2, r.p3]);
            if i + self.tail >= self.segs.len() - 1 && self.tail > 0 {
                self.tail += 1;
            }
        }
    }
    /// A sub-path shrunk to one point, `n` pieces long.
    fn point(q: Point, n: usize, closed: bool) -> Sub {
        Sub { start: q, segs: vec![[q, q, q]; n.max(1)], closed, tail: 0 }
    }
}

/// A path's sub-paths as cubic pieces (lines and quadratic curves turned into cubic ones).
fn subs_of(b: &BezPath) -> Vec<Sub> {
    let mut out: Vec<Sub> = vec![];
    let mut cur: Option<Sub> = None;
    let mut last = Point::ZERO;
    let new = |p: Point| Sub { start: p, segs: vec![], closed: false, tail: 0 };
    for el in b.elements() {
        match *el {
            PathEl::MoveTo(p) => {
                if let Some(s) = cur.take().filter(|s| !s.segs.is_empty()) {
                    out.push(s);
                }
                cur = Some(new(p));
                last = p;
            }
            PathEl::LineTo(p) => {
                cur.get_or_insert_with(|| new(last)).segs.push(line_seg(last, p));
                last = p;
            }
            PathEl::QuadTo(c, p) => {
                cur.get_or_insert_with(|| new(last)).segs.push([last + (c - last) * (2.0 / 3.0), p + (c - p) * (2.0 / 3.0), p]);
                last = p;
            }
            PathEl::CurveTo(c1, c2, p) => {
                cur.get_or_insert_with(|| new(last)).segs.push([c1, c2, p]);
                last = p;
            }
            PathEl::ClosePath => {
                if let Some(mut s) = cur.take() {
                    if last.distance(s.start) > 1e-9 {
                        s.segs.push(line_seg(last, s.start));
                    }
                    s.closed = true;
                    last = s.start;
                    if !s.segs.is_empty() {
                        out.push(s);
                    }
                }
            }
        }
    }
    if let Some(s) = cur.take().filter(|s| !s.segs.is_empty()) {
        out.push(s);
    }
    out
}

/// The nodes centred on their middle and scaled to a common size (to compare outlines).
fn normalized(pts: &[Point]) -> Vec<kurbo::Vec2> {
    let k = pts.len().max(1) as f64;
    let c = pts.iter().fold(kurbo::Vec2::ZERO, |a, p| a + p.to_vec2()) / k;
    let r = (pts.iter().map(|p| (p.to_vec2() - c).hypot2()).sum::<f64>() / k).sqrt();
    if r < 1e-9 {
        return vec![kurbo::Vec2::ZERO; pts.len()];
    }
    pts.iter().map(|p| (p.to_vec2() - c) / r).collect()
}

/// Two sub-paths ready to blend: as many pieces each, starting at matching places and going the
/// same way; what each was (closed or open).
#[derive(Clone, Debug)]
struct Morph {
    a: Sub,
    b: Sub,
    a_closed: bool,
    b_closed: bool,
}

impl Morph {
    fn new(a: Sub, b: Sub) -> Morph {
        let (a_closed, b_closed) = (a.closed, b.closed);
        let (mut a, mut b) = (a, b);
        // An open one blending with a closed one closes with a straight piece of its own (left
        // out of the steps that stay open).
        if a_closed != b_closed {
            let open = if a_closed { &mut b } else { &mut a };
            if open.end().distance(open.start) > 1e-9 {
                let (e, s) = (open.end(), open.start);
                open.segs.push(line_seg(e, s));
                open.tail = 1;
            }
            open.closed = true;
        }
        let n = a.segs.len().max(b.segs.len());
        // The one that turns to fit: the second, or the one that was closed already (an open
        // one keeps its closing piece last).
        let move_a = a_closed && !b_closed;
        if a.closed {
            // The same way round.
            if a.area() * b.area() < 0.0 {
                if move_a {
                    a = a.reversed();
                } else {
                    b = b.reversed();
                }
            }
            a.split_to(n);
            b.split_to(n);
            // Started where they match best (their nodes compared centred and at one size).
            let (na, nb) = (normalized(&a.nodes()), normalized(&b.nodes()));
            let m = na.len().min(nb.len());
            if m > 1 {
                let cost = |k: usize| (0..m).map(|i| (na[i] - nb[(i + k) % m]).hypot2()).sum::<f64>();
                let best = (0..m).min_by(|x, y| cost(*x).total_cmp(&cost(*y))).unwrap_or(0);
                if move_a {
                    a = a.rotated((m - best) % m);
                } else {
                    b = b.rotated(best);
                }
            }
        } else {
            a.split_to(n);
            b.split_to(n);
            // Open ones: the second one turned round when its other end fits the first's start.
            let (na, nb) = (normalized(&a.nodes()), normalized(&b.nodes()));
            let m = na.len().min(nb.len());
            let same: f64 = (0..m).map(|i| (na[i] - nb[i]).hypot2()).sum();
            let back: f64 = (0..m).map(|i| (na[i] - nb[m - 1 - i]).hypot2()).sum();
            if back + 1e-9 < same {
                b = b.reversed();
            }
        }
        Morph { a, b, a_closed, b_closed }
    }

    /// The sub-path `t` of the way from one to the other, added to `out`.
    fn at(&self, t: f64, out: &mut BezPath) {
        let closed = if self.a_closed == self.b_closed {
            self.a_closed
        } else if t < 0.5 {
            self.a_closed
        } else {
            self.b_closed
        };
        let tail = if closed { 0 } else { self.a.tail.max(self.b.tail) };
        let n = self.a.segs.len().min(self.b.segs.len()).saturating_sub(tail);
        let mut p0 = self.a.start.lerp(self.b.start, t);
        out.move_to(p0);
        for i in 0..n {
            let (x, y) = (self.a.segs[i], self.b.segs[i]);
            let (c1, c2, p) = (x[0].lerp(y[0], t), x[1].lerp(y[1], t), x[2].lerp(y[2], t));
            // Straight pieces stay lines (their nodes stay corners).
            let d = p - p0;
            let along = |q: Point| (q - p0).cross(d).abs() <= 1e-6 * d.hypot2().max(1e-12);
            if (d.hypot() > 1e-9 && along(c1) && along(c2)) || (d.hypot() <= 1e-9 && c1.distance(p0) < 1e-9 && c2.distance(p0) < 1e-9) {
                out.line_to(p);
            } else {
                out.curve_to(c1, c2, p);
            }
            p0 = p;
        }
        if closed {
            out.close_path();
        }
    }
}

/// Where `p` of box `from` falls in box `to` (the same place in it).
fn map_between(p: Point, from: Rect, to: Rect) -> Point {
    let u = if from.width() > 1e-9 { (p.x - from.x0) / from.width() } else { 0.5 };
    let v = if from.height() > 1e-9 { (p.y - from.y0) / from.height() } else { 0.5 };
    Point::new(to.x0 + u * to.width(), to.y0 + v * to.height())
}

fn bounds(b: &BezPath) -> Rect {
    if b.elements().is_empty() {
        Rect::ZERO
    } else {
        b.bounding_box()
    }
}

/// The sub-paths of two outlines paired, the biggest with the biggest; one left over shrinks to
/// (or grows from) a point at the same place of the other outline.
fn morphs(a: &BezPath, b: &BezPath) -> Vec<Morph> {
    let (ba, bb) = (bounds(a), bounds(b));
    let mut sa = subs_of(a);
    let mut sb = subs_of(b);
    sa.sort_by(|x, y| y.size().total_cmp(&x.size()));
    sb.sort_by(|x, y| y.size().total_cmp(&x.size()));
    let n = sa.len().max(sb.len());
    let mut out = vec![];
    for i in 0..n {
        match (sa.get(i), sb.get(i)) {
            (Some(x), Some(y)) => out.push(Morph::new(x.clone(), y.clone())),
            (Some(x), None) => out.push(Morph::new(x.clone(), Sub::point(map_between(x.centroid(), ba, bb), x.segs.len(), x.closed))),
            (None, Some(y)) => out.push(Morph::new(Sub::point(map_between(y.centroid(), bb, ba), y.segs.len(), y.closed), y.clone())),
            (None, None) => {}
        }
    }
    out
}

/// The outline `t` of the way from `a` to `b` (both page units), however many nodes each has.
pub fn blend_path(a: &BezPath, b: &BezPath, t: f64) -> BezPath {
    let mut out = BezPath::new();
    for m in morphs(a, b) {
        m.at(t, &mut out);
    }
    out
}

// ---------------------------------------------------------------------------------------------
// The ends and the steps

/// One outline of an end, in page units, with its own fill, outline and opacity.
#[derive(Clone)]
struct Part {
    path: BezPath,
    fill: Paint,
    stroke: StrokeStyle,
    opacity: f32,
}

/// A text's letters as outlines (page units), one per colour.
fn text_parts(n: &Node, layouts: &HashMap<u64, StoryLayout>) -> Option<Vec<(Rgba, BezPath)>> {
    let Kind::Text(t) = &n.kind else { return None };
    let fl = layouts.get(&t.story).and_then(|l| l.frame(n.id))?;
    let mut groups: Vec<(Rgba, BezPath)> = vec![];
    for g in &fl.glyphs {
        let Some(p) = g.font.glyph_path(g.gid) else { continue };
        let mut b = crate::strokes::skia_to_bez(&p);
        b.apply_affine(crate::text::glyph_affine(t.xf.a(), g));
        match groups.iter_mut().find(|x| x.0 == g.color) {
            Some(x) => x.1.extend(b.elements().iter().copied()),
            None => groups.push((g.color, b)),
        }
    }
    (!groups.is_empty()).then_some(groups)
}

/// The outlines an object is made of, in order; false when it has something with no outline (a
/// picture, a table, a chart, a diagram, a package, a frame with content).
fn collect(n: &Node, layouts: &HashMap<u64, StoryLayout>, k: f32, out: &mut Vec<Part>) -> bool {
    if !n.visible {
        return true;
    }
    match &n.kind {
        Kind::Group => n.children.iter().all(|c| collect(c, layouts, k * n.opacity, out)),
        Kind::Shape(s) => {
            if matches!(s.geom, Geom::Table(_) | Geom::Chart(_) | Geom::Diagram(_) | Geom::Pack(_)) || !n.children.is_empty() {
                return false;
            }
            let raw = s.geom.to_bez();
            let mut path = if n.vfx.warps() { n.vfx.warp_path(&raw, s.local_bounds()) } else { raw };
            let a = s.xf.a();
            path.apply_affine(a);
            let mut stroke = s.stroke.clone();
            stroke.width *= a.determinant().abs().sqrt();
            stroke.paint = fade(&stroke.paint, n.stroke_opacity);
            out.push(Part { path, fill: fade(&s.fill, n.fill_opacity), stroke, opacity: k * n.opacity });
            true
        }
        Kind::Text(_) => match text_parts(n, layouts) {
            Some(g) => {
                for (c, path) in g {
                    out.push(Part { path, fill: Paint::Solid(c), stroke: StrokeStyle::default(), opacity: k * n.opacity });
                }
                true
            }
            None => false,
        },
        _ => false,
    }
}

fn parts_of(n: &Node, layouts: &HashMap<u64, StoryLayout>) -> Option<Vec<Part>> {
    let mut v = vec![];
    (collect(n, layouts, 1.0, &mut v) && !v.is_empty()).then_some(v)
}

/// Several outlines as one (their first fill and outline).
fn merged(parts: &[Part]) -> Part {
    let mut path = BezPath::new();
    for p in parts {
        path.extend(p.path.elements().iter().copied());
    }
    let fill = parts.iter().find(|p| !p.fill.is_none()).map(|p| p.fill.clone()).unwrap_or(Paint::None);
    let stroke = parts.iter().find(|p| p.stroke.visible()).or(parts.first()).map(|p| p.stroke.clone()).unwrap_or_default();
    let opacity = parts.iter().map(|p| p.opacity).fold(0.0, f32::max);
    Part { path, fill, stroke, opacity }
}

fn shape_node(name: &str, path: &BezPath, fill: Paint, stroke: StrokeStyle, opacity: f32) -> Node {
    let mut n = Node::new(0, name, Kind::Shape(ShapeData { geom: Geom::Path(VPath::from_bez(path)), fill, stroke, xf: Xf::default(), frame: false }));
    n.opacity = opacity.clamp(0.0, 1.0);
    n
}

/// The turn of a step `t` of the way (its own middle `c`, the blend's middle `middle`).
fn turn(spec: &BlendSpec, t: f64, c: Point, middle: Point) -> Affine {
    if spec.rotation.abs() < 1e-9 {
        return Affine::IDENTITY;
    }
    let phi = (spec.rotation * t).to_radians();
    let own = Affine::rotate_about(phi, c);
    if spec.looped {
        Affine::rotate_about(phi, middle) * own
    } else {
        own
    }
}

/// Steps between two objects made of outlines.
fn path_steps(spec: &BlendSpec, pa: Vec<Part>, pb: Vec<Part>, n: usize) -> Vec<Node> {
    let (pa, pb) = if pa.len() == pb.len() { (pa, pb) } else { (vec![merged(&pa)], vec![merged(&pb)]) };
    let ms: Vec<Vec<Morph>> = pa.iter().zip(&pb).map(|(x, y)| morphs(&x.path, &y.path)).collect();
    let centre = |ps: &[Part]| ps.iter().map(|p| bounds(&p.path)).reduce(|a, b| a.union(b)).unwrap_or(Rect::ZERO).center();
    let middle = centre(&pa).midpoint(centre(&pb));
    let mut out = vec![];
    for i in 1..=n {
        let t = i as f64 / (n + 1) as f64;
        let (to, tc) = (ease(t, spec.accel), ease(t, spec.color_accel) as f32);
        let mut paths: Vec<BezPath> = ms
            .iter()
            .map(|m| {
                let mut b = BezPath::new();
                for x in m {
                    x.at(to, &mut b);
                }
                b
            })
            .collect();
        let c = paths.iter().filter(|p| !p.elements().is_empty()).map(bounds).reduce(|a, b| a.union(b)).map(|r| r.center()).unwrap_or(middle);
        let m = turn(spec, to, c, middle);
        for p in &mut paths {
            p.apply_affine(m);
        }
        let name = format!("Paso {i}");
        let mut shapes: Vec<Node> = paths
            .iter()
            .zip(pa.iter().zip(&pb))
            .map(|(path, (x, y))| {
                let mut stroke = if to < 0.5 { x.stroke.clone() } else { y.stroke.clone() };
                // A missing outline fades in (or out) at the other one's width.
                let wa = if x.stroke.visible() { x.stroke.width } else { y.stroke.width };
                let wb = if y.stroke.visible() { y.stroke.width } else { x.stroke.width };
                stroke.width = (wa + (wb - wa) * to).max(0.0);
                stroke.paint = mix_paint(&x.stroke.paint, &y.stroke.paint, tc, spec.colors);
                shape_node(&name, path, mix_paint(&x.fill, &y.fill, tc, spec.colors), stroke, x.opacity + (y.opacity - x.opacity) * tc)
            })
            .collect();
        if shapes.len() == 1 {
            out.push(shapes.remove(0));
        } else {
            let mut g = Node::new(0, &name, Kind::Group);
            g.children = shapes;
            g.expanded = false;
            out.push(g);
        }
    }
    out
}

/// Texts turned into the outlines of their letters (a copy of an end that has no outline of its
/// own, such as a group with a picture, must not share a text's story).
fn outline_texts(n: &mut Node, layouts: &HashMap<u64, StoryLayout>) {
    if matches!(n.kind, Kind::Text(_)) {
        let mut v = vec![];
        let shapes: Vec<Node> = if collect(n, layouts, 1.0, &mut v) { v.into_iter().map(|p| shape_node(&n.name, &p.path, p.fill, p.stroke, p.opacity)).collect() } else { vec![] };
        let mut g = Node::new(0, &n.name, Kind::Group);
        g.visible = n.visible && !shapes.is_empty();
        g.children = shapes;
        *n = g;
        return;
    }
    for c in &mut n.children {
        outline_texts(c, layouts);
    }
}

/// Steps between objects without outlines: copies of the nearer end, moved, sized and turned from
/// one end's box to the other's.
fn box_steps(spec: &BlendSpec, a: &Node, b: &Node, n: usize, layouts: &HashMap<u64, StoryLayout>) -> Vec<Node> {
    let boxed = |x: &Node| x.box_page_bounds().or_else(|| x.page_bounds()).filter(|r| r.width() > 1e-6 || r.height() > 1e-6);
    let (Some(ra), Some(rb)) = (boxed(a), boxed(b)) else { return vec![] };
    let middle = ra.center().midpoint(rb.center());
    let lerp = |x: f64, y: f64, t: f64| x + (y - x) * t;
    let mut out = vec![];
    for i in 1..=n {
        let t = i as f64 / (n + 1) as f64;
        let (to, tc) = (ease(t, spec.accel), ease(t, spec.color_accel) as f32);
        let (src, rs) = if to < 0.5 { (a, ra) } else { (b, rb) };
        let r = Rect::new(lerp(ra.x0, rb.x0, to), lerp(ra.y0, rb.y0, to), lerp(ra.x1, rb.x1, to), lerp(ra.y1, rb.y1, to));
        let (sx, sy) = (if rs.width() > 1e-6 { r.width() / rs.width() } else { 1.0 }, if rs.height() > 1e-6 { r.height() / rs.height() } else { 1.0 });
        let fit = Affine::translate(r.center().to_vec2()) * Affine::scale_non_uniform(sx, sy) * Affine::translate(-rs.center().to_vec2());
        let mut c = src.clone();
        outline_texts(&mut c, layouts);
        c.walk_mut(&mut |x| x.blend_spec = None);
        c.transform_by(turn(spec, to, r.center(), middle) * fit);
        c.name = format!("Paso {i}");
        c.locked = false;
        c.opacity = (a.opacity + (b.opacity - a.opacity) * tc).clamp(0.0, 1.0);
        out.push(c);
    }
    out
}

/// The steps between two objects (no ids yet).
pub fn steps(spec: &BlendSpec, a: &Node, b: &Node, layouts: &HashMap<u64, StoryLayout>) -> Vec<Node> {
    let n = spec.steps.clamp(1, 999) as usize;
    match (parts_of(a, layouts), parts_of(b, layouts)) {
        (Some(pa), Some(pb)) => path_steps(spec, pa, pb, n),
        _ => box_steps(spec, a, b, n, layouts),
    }
}

/// Gives new steps the ids of the ones they replace (in order, down through what they hold), and
/// new ids where there were none.
fn give_ids(fresh: &mut [Node], old: &[&Node], doc: &mut Document) {
    for (i, n) in fresh.iter_mut().enumerate() {
        let mut pool: Vec<u64> = vec![];
        if let Some(o) = old.get(i) {
            o.walk(&mut |m| pool.push(m.id));
        }
        let mut k = 0;
        n.walk_mut(&mut |m| {
            m.id = pool.get(k).copied().unwrap_or(0);
            k += 1;
        });
        n.walk_mut(&mut |m| {
            if m.id == 0 {
                m.id = doc.new_id();
            }
        });
    }
}

/// Makes a blend's steps again from its ends as they are now. A blend that lost an end loses its
/// steps too, and a group left with one object gives way to it.
fn rebuild_one(doc: &mut Document, id: u64, layouts: &HashMap<u64, StoryLayout>) {
    let Some(g) = doc.get(id) else { return };
    let Some(spec) = g.blend_spec.as_deref().cloned() else { return };
    let a = g.children.iter().find(|c| c.id == spec.from).cloned();
    let b = g.children.iter().find(|c| c.id == spec.to).cloned();
    match (a, b) {
        (Some(a), Some(b)) if spec.from != spec.to => {
            let mut fresh = steps(&spec, &a, &b, layouts);
            let old: Vec<Node> = g.children.iter().filter(|c| spec.made.contains(&c.id)).cloned().collect();
            let others: Vec<Node> = g.children.iter().filter(|c| c.id != spec.from && c.id != spec.to && !spec.made.contains(&c.id)).cloned().collect();
            let old_refs: Vec<&Node> = old.iter().collect();
            give_ids(&mut fresh, &old_refs, doc);
            let made: Vec<u64> = fresh.iter().map(|n| n.id).collect();
            let mut children = vec![a];
            children.extend(fresh);
            children.push(b);
            children.extend(others);
            if let Some(g) = doc.get_mut(id) {
                if g.children != children {
                    g.children = children;
                }
                if let Some(s) = g.blend_spec.as_deref_mut() {
                    if s.made != made {
                        s.made = made;
                    }
                }
            }
        }
        _ => {
            let Some(p) = doc.find(id) else { return };
            let Some(g) = doc.node_mut(&p) else { return };
            g.children.retain(|c| !spec.made.contains(&c.id));
            g.blend_spec = None;
            if g.children.len() <= 1 && p.idx.len() > 1 {
                let kids = std::mem::take(&mut g.children);
                if let Some((list, i)) = doc.siblings_mut(&p) {
                    list.remove(i);
                    for (k, c) in kids.into_iter().enumerate() {
                        list.insert(i + k, c);
                    }
                }
            }
        }
    }
}

/// Every blend of the document made again from its ends (inner blends first).
pub fn rebuild_doc(doc: &mut Document, layouts: &HashMap<u64, StoryLayout>) {
    let mut ids: Vec<u64> = vec![];
    doc.all_nodes(&mut |n| {
        if n.blend_spec.is_some() && n.is_group() {
            ids.push(n.id);
        }
    });
    for id in ids.into_iter().rev() {
        rebuild_one(doc, id, layouts);
    }
}

/// Invertir: the blend's start and end change places (its steps' order with them).
pub fn invert(doc: &mut Document, id: u64, layouts: &HashMap<u64, StoryLayout>) {
    if let Some(Some(s)) = doc.get_mut(id).map(|n| n.blend_spec.as_deref_mut()) {
        std::mem::swap(&mut s.from, &mut s.to);
    }
    rebuild_doc(doc, layouts);
}

/// Separar mezcla: the blend becomes a group of objects of their own, its steps among them.
pub fn separate(doc: &mut Document, id: u64) {
    if let Some(n) = doc.get_mut(id).filter(|n| n.blend_spec.is_some()) {
        n.blend_spec = None;
        if n.name == "Mezcla" {
            n.name = "Grupo".into();
        }
    }
}

/// Quitar mezcla: its steps go and its two objects stay where the blend was; their ids.
pub fn unblend(doc: &mut Document, id: u64) -> Vec<u64> {
    let Some(p) = doc.find(id) else { return vec![] };
    let Some(g) = doc.node(&p).cloned() else { return vec![] };
    let Some(spec) = g.blend_spec.as_deref() else { return vec![] };
    let keep: Vec<Node> = g.children.iter().filter(|c| !spec.made.contains(&c.id)).cloned().collect();
    let ids: Vec<u64> = keep.iter().map(|c| c.id).collect();
    if let Some((list, i)) = doc.siblings_mut(&p) {
        list.remove(i);
        for (k, c) in keep.into_iter().enumerate() {
            list.insert(i + k, c);
        }
    }
    ids
}

/// A blend's end under `pt` (the one on top first): its ends are taken on their own, its steps
/// belong to the whole blend.
pub fn end_at(n: &Node, pt: Point, tol: f64) -> Option<&Node> {
    let s = n.blend_spec.as_deref()?;
    [s.to, s.from].into_iter().filter_map(|id| n.children.iter().find(|c| c.id == id)).find(|c| c.visible && !c.locked && crate::tools::node_hit(c, pt, tol))
}

/// The blend a node is, or is an end or a step of.
pub fn blend_of(doc: &Document, id: u64) -> Option<u64> {
    let n = doc.get(id)?;
    if n.blend_spec.is_some() && n.is_group() {
        return Some(id);
    }
    let p = doc.find(id)?;
    if p.idx.len() < 2 {
        return None;
    }
    let parent = NodePath { master: p.master, page: p.page, idx: p.idx[..p.idx.len() - 1].to_vec() };
    doc.node(&parent).filter(|g| g.blend_spec.is_some() && g.is_group()).map(|g| g.id)
}

/// The object a blend starts or ends at under `p`: the whole object there (a group, a blend).
fn object_at(tab: &DocTab, page: usize, p: Point, tol: f64) -> Option<u64> {
    let hit = tab.pages().get(page).and_then(|pg| crate::tools::hit_test(pg, p, tol, false))?;
    let path = tab.doc.find(hit)?;
    if path.idx.len() <= 2 {
        return Some(hit);
    }
    tab.doc.node(&NodePath { master: path.master, page: path.page, idx: path.idx[..2].to_vec() }).map(|n| n.id)
}

/// A new blend between `from` and `to` (both in one page's layers): a group holding them, where
/// the upper one was; its steps made at once.
pub fn make(tab: &mut DocTab, from: u64, to: u64, spec: &BlendSpec) -> Option<u64> {
    let (pa, pb) = (tab.doc.find(from)?, tab.doc.find(to)?);
    if pa.page != pb.page || pa.master != pb.master || from == to {
        return None;
    }
    let (upper, lower) = if pa.idx > pb.idx { (pa, pb) } else { (pb, pa) };
    // Where the group goes once both are out: the upper one's place.
    let mut at = upper.clone();
    let k = at.idx.len();
    if lower.idx.len() == k && lower.idx[..k - 1] == at.idx[..k - 1] && lower.idx[k - 1] < at.idx[k - 1] {
        at.idx[k - 1] -= 1;
    }
    let a = tab.doc.remove(from)?;
    let b = tab.doc.remove(to)?;
    let gid = tab.doc.new_id();
    let mut g = Node::new(gid, "Mezcla", Kind::Group);
    g.expanded = false;
    g.children = vec![a, b];
    g.blend_spec = Some(Box::new(BlendSpec { from, to, made: vec![], ..spec.settings() }));
    let (list, i) = tab.doc.siblings_mut(&at)?;
    let i = i.min(list.len());
    list.insert(i, g);
    rebuild_doc(&mut tab.doc, &tab.layouts);
    Some(gid)
}

impl App {
    /// The blend chosen (or the one whose end is chosen).
    pub(crate) fn blend_target(&self) -> Option<u64> {
        let tab = self.tab()?;
        let [id] = tab.sel.as_slice() else { return None };
        blend_of(&tab.doc, *id)
    }

    /// A press with Mezclar: the object to blend from (dragged to the one to blend into).
    pub(crate) fn blend_press(&mut self, page: usize, p: Point, tol: f64) -> bool {
        let Some(tab) = self.tab() else { return false };
        match object_at(tab, page, p, tol) {
            Some(from) => self.drag = crate::tools::Drag::BlendDraw { page, from, start: p, cur: p },
            None => {
                if let Some(t) = self.tab_mut() {
                    t.sel.clear();
                }
            }
        }
        true
    }

    /// Let go: over another object, the two are blended; a click chooses the object (a blend
    /// whole, to change its settings).
    pub(crate) fn blend_release(&mut self, page: usize, from: u64, start: Point, end: Point) {
        let Some(tab) = self.tab() else { return };
        let zoom = tab.zoom;
        let to = object_at(tab, page, end, 4.0 / zoom).filter(|id| *id != from);
        let spec = self.blend_draft.clone();
        match to {
            Some(to) if end.distance(start) * zoom > 3.0 => {
                let can = tab.doc.find(from).zip(tab.doc.find(to)).is_some_and(|(a, b)| a.page == b.page && a.master == b.master);
                if !can {
                    return;
                }
                self.edit("Mezclar", |t| {
                    if let Some(g) = make(t, from, to, &spec) {
                        t.sel = vec![g];
                        t.page = page;
                    }
                });
            }
            _ => {
                if let Some(t) = self.tab_mut() {
                    t.sel = vec![from];
                    t.page = page;
                }
            }
        }
    }

    /// While Mezclar is dragged: a line from the object to the pointer and, over another object,
    /// the outlines of the steps it would make.
    pub(crate) fn paint_blend_drag(&self, painter: &egui::Painter) {
        let crate::tools::Drag::BlendDraw { page, from, cur, .. } = &self.drag else { return };
        let Some(tab) = self.tab() else { return };
        let Some(a) = tab.doc.get(*from) else { return };
        let xf = crate::canvas::xf_to_screen(tab, self.canvas_rect, *page);
        let accent = self.pal.accent;
        if let Some(b) = object_at(tab, *page, *cur, 4.0 / tab.zoom).filter(|id| id != from).and_then(|id| tab.doc.get(id)) {
            let spec = BlendSpec { steps: self.blend_draft.steps.min(40), ..self.blend_draft.settings() };
            let ink = egui::Stroke::new(1.0, accent.gamma_multiply(0.8));
            for s in steps(&spec, a, b, &tab.layouts) {
                s.walk(&mut |n| {
                    let path = match &n.kind {
                        Kind::Shape(sd) => {
                            let mut p = sd.geom.to_bez();
                            p.apply_affine(sd.xf.a());
                            p
                        }
                        Kind::Group => return,
                        _ => match n.page_bounds() {
                            Some(r) => r.to_path(0.1),
                            None => return,
                        },
                    };
                    for line in crate::canvas::bez_to_screen(xf, &path) {
                        painter.add(egui::Shape::line(line, ink));
                    }
                });
            }
        }
        let c = a.box_page_bounds().or_else(|| a.page_bounds()).map(|r| r.center()).unwrap_or(*cur);
        let (p, q) = (crate::canvas::pt(xf * c), crate::canvas::pt(xf * *cur));
        painter.line_segment([p, q], egui::Stroke::new(2.0, egui::Color32::WHITE));
        painter.line_segment([p, q], egui::Stroke::new(1.0, accent));
        painter.circle_filled(p, 3.5, accent);
        painter.circle_filled(q, 3.0, accent);
    }

    /// Mezclar's options: the steps, the turn and its loop, the way of the colours and the
    /// spacing of objects and colours; they apply to the chosen blend as they change (or to the
    /// next one). Invertir, Separar mezcla and Quitar mezcla act on the chosen blend.
    pub(crate) fn blend_options(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal;
        let target = self.blend_target();
        let current = target.and_then(|id| self.tab().and_then(|t| t.doc.get(id)).and_then(|n| n.blend_spec.as_deref().cloned()));
        let mut s = current.clone().unwrap_or_else(|| self.blend_draft.clone());
        let before = s.clone();
        let (mut flip, mut split, mut clear) = (false, false, false);
        section(ui, &pal, "Mezcla", None, |ui| {
            let w = ui.available_width();
            egui::Grid::new("blend-grid").num_columns(2).spacing([8.0, 6.0]).show(ui, |ui| {
                ui.label("Pasos").tip("Cuántos objetos hay entre el inicial y el final");
                num_field!(ui, &mut s.steps, 1..=999, ui.add(crate::units::Num::new(&mut s.steps).range(1..=999)));
                ui.end_row();
                ui.label("Rotación").tip("Cuánto giran los pasos del primero al último");
                ui.horizontal(|ui| {
                    num_field!(ui, &mut s.rotation, -360.0..=360.0, ui.add(crate::units::Num::new(&mut s.rotation).range(-360.0..=360.0).speed(1.0).max_decimals(1).suffix("°")));
                    crate::theme::checkbox(ui, &mut s.looped, "Bucle").tip("Los pasos giran también alrededor del centro de la mezcla");
                });
                ui.end_row();
            });
            ui.label(RichText::new("Color").size(11.5).color(pal.muted)).tip("Directo: de un color al otro en línea recta. Horario y Antihorario: dando la vuelta al círculo cromático en ese sentido.");
            segmented(ui, &pal, &mut s.colors, &[(0, "Directo"), (1, "Horario"), (2, "Antihorario")], w);
            ui.add_space(2.0);
            crate::theme::pslider(ui, "Aceleración de objetos", &mut s.accel, -100.0..=100.0, "", 0, false).tip("Hacia la derecha, los pasos se juntan cerca del objeto inicial; hacia la izquierda, cerca del final");
            crate::theme::pslider(ui, "Aceleración de color", &mut s.color_accel, -100.0..=100.0, "", 0, false).tip("Hacia la derecha, los colores cambian despacio al principio y deprisa al final; hacia la izquierda, al revés");
            ui.add_space(4.0);
            // As «Organizar»'s buttons: two side by side, then one as wide as both.
            let on = current.is_some();
            ui.horizontal(|ui| {
                let half = ((ui.available_width() - 6.0) / 2.0).max(60.0);
                flip = ui.add_enabled(on, egui::Button::new("Invertir").min_size(egui::vec2(half, 22.0))).tip("Intercambia el principio y el final de la mezcla").clicked();
                split = ui.add_enabled(on, egui::Button::new("Separar mezcla").min_size(egui::vec2(half, 22.0))).tip("Convierte la mezcla en un grupo de objetos independientes").clicked();
            });
            let full = ui.available_width();
            clear = ui.add_enabled(on, egui::Button::new("Quitar mezcla").min_size(egui::vec2(full, 22.0))).tip("Borra los pasos y deja los dos objetos").clicked();
            crate::theme::note(ui, "Arrastra de un objeto a otro para mezclarlos: pasos intermedios que cambian de forma, color, grosor y opacidad. Mueve, cambia o colorea un extremo y la mezcla le sigue.");
        });
        if s != before {
            self.blend_draft = s.settings();
            if let (Some(id), true) = (target, current.is_some()) {
                let ss = s.clone();
                self.live_edit("Mezcla", |t| {
                    if let Some(n) = t.doc.get_mut(id) {
                        n.blend_spec = Some(Box::new(ss));
                    }
                    rebuild_doc(&mut t.doc, &t.layouts);
                });
            }
        }
        let Some(id) = target.filter(|_| current.is_some()) else { return };
        if flip {
            self.edit("Invertir mezcla", |t| {
                invert(&mut t.doc, id, &t.layouts);
                t.sel = vec![id];
            });
        }
        if split {
            self.edit("Separar mezcla", |t| {
                separate(&mut t.doc, id);
                t.sel = vec![id];
            });
        }
        if clear {
            self.edit("Quitar mezcla", |t| {
                t.sel = unblend(&mut t.doc, id);
            });
        }
    }
}

impl App {
    /// PRESSCRAFT_TEST=mezclar: a page of blends (a star into a circle; a square into a triangle,
    /// turning, round the colour wheel), Mezclar chosen with the second one picked;
    /// =mezclardrag: two shapes and Mezclar dragged from one onto the other, still held (its
    /// preview); =mezclarflyout: the Cortar button's list open, Mezclar in it; =mezclarsave: the
    /// page of blends saved as Guardar saves it (a PressCraft PDF, left in the temporary folder)
    /// and opened again, then the circle moved down: its blend follows it.
    pub(crate) fn blend_test(&mut self) {
        let test = std::env::var("PRESSCRAFT_TEST").unwrap_or_default();
        if !test.starts_with("mezclar") {
            return;
        }
        let f = self.frame_no;
        if f == 20 {
            let nd = crate::sample::NewDoc { title: "Mezclas".into(), kind: DocKind::Vector, w: 595.0, h: 842.0, pages: 1, facing: false, margins: 36.0, columns: 1, gutter: 12.0, bleed: 0.0, dpi: 300.0, unit: Unit::Mm, color: ColorMode::Rgb, profile: None, transparent: false };
            let mut tab = DocTab::new(crate::sample::new_document(&nd), None);
            let add = |tab: &mut DocTab, name: &str, geom: Geom, at: (f64, f64), fill: u32, stroke: Option<(u32, f64)>| {
                let id = tab.doc.new_id();
                let st = stroke.map(|(c, w)| StrokeStyle::solid(Rgba::hex(c), w)).unwrap_or_default();
                tab.insert(0, Node::new(id, name, Kind::Shape(ShapeData { geom, fill: Paint::Solid(Rgba::hex(fill)), stroke: st, xf: Xf::translate(at.0, at.1), frame: false })));
                id
            };
            let star = add(&mut tab, "Estrella", Geom::Polygon { w: 130.0, h: 130.0, sides: 5, star: true, inner: 0.45, round: 0.0, twist: 0.0 }, (60.0, 90.0), 0xE5484D, Some((0x7A1020, 2.0)));
            let circle = add(&mut tab, "Círculo", Geom::Ellipse { w: 90.0, h: 90.0 }, (430.0, 110.0), 0x0A84FF, Some((0x0B2A6B, 7.0)));
            let square = add(&mut tab, "Cuadrado", Geom::Rect { w: 110.0, h: 110.0, r: 0.0, rc: None, ck: None }, (60.0, 430.0), 0xFFD60A, None);
            let tri = add(&mut tab, "Triángulo", Geom::Preset { kind: ShapeKind::Triangle, w: 120.0, h: 110.0, a: 50.0, x: [0.0; 4] }, (420.0, 520.0), 0x7B5CFF, None);
            if test == "mezclardrag" {
                tab.sel.clear();
            } else {
                let one = BlendSpec { steps: 7, ..BlendSpec::default() };
                let two = BlendSpec { steps: 6, rotation: 90.0, colors: 1, accel: 30.0, ..BlendSpec::default() };
                make(&mut tab, star, circle, &one);
                let g = make(&mut tab, square, tri, &two);
                tab.sel = g.into_iter().collect();
            }
            self.set_persona(crate::app::Persona::Vector);
            self.docs.push(tab);
            self.active = self.docs.len() - 1;
            self.set_tool(if test == "mezclarflyout" { crate::tools::Tool::Move } else { crate::tools::Tool::Blend });
        }
        let ev = |e: &mut Vec<egui::Event>, pos: egui::Pos2, button: Option<(egui::PointerButton, bool)>| {
            e.push(egui::Event::PointerMoved(pos));
            if let Some((b, pressed)) = button {
                e.push(egui::Event::PointerButton { pos, button: b, pressed, modifiers: egui::Modifiers::NONE });
            }
        };
        if test == "mezclardrag" && (40..=70).contains(&f) {
            let Some(tab) = self.tab() else { return };
            let (a, b) = (crate::canvas::page_to_screen(tab, self.canvas_rect, 0, Point::new(125.0, 160.0)), crate::canvas::page_to_screen(tab, self.canvas_rect, 0, Point::new(475.0, 155.0)));
            match f {
                40 => ev(&mut self.pending_events, a, None),
                42 => ev(&mut self.pending_events, a, Some((egui::PointerButton::Primary, true))),
                43..=70 => ev(&mut self.pending_events, a + (b - a) * ((f - 42) as f32 / 28.0), None),
                _ => {}
            }
        }
        if test == "mezclarsave" && f == 100 {
            // Left out of the recent documents.
            let Some(tab) = self.tab() else { return };
            let path = std::env::temp_dir().join("presscraft-mezclar.pdf");
            match crate::export::save_native(tab, &self.fonts, &path).and_then(|_| crate::fileio::open_any_with(&path, Some(&self.fonts))) {
                Ok(doc) => {
                    self.docs.push(DocTab::new(doc, None));
                    self.active = self.docs.len() - 1;
                }
                Err(e) => println!("PRESSCRAFT_BLENDS: no se pudo guardar y abrir: {e}"),
            }
        }
        if test == "mezclarsave" && f == 140 {
            let mut circle = None;
            if let Some(t) = self.tab() {
                for l in &t.doc.pages[0].layers {
                    l.walk(&mut |n| {
                        if n.name == "Círculo" {
                            circle = Some(n.id);
                        }
                    });
                }
            }
            if let Some(id) = circle {
                self.edit("Mover", |t| {
                    if let Some(n) = t.doc.get_mut(id) {
                        n.transform_by(Affine::translate((0.0, 160.0)));
                    }
                });
            }
        }
        if test == "mezclarsave" && f == 200 {
            let Some(tab) = self.tab() else { return };
            let mut found = vec![];
            for l in &tab.doc.pages[0].layers {
                l.walk(&mut |n| {
                    if let Some(s) = n.blend_spec.as_deref() {
                        found.push(format!("{} pasos {} de {}", n.name, s.made.len(), n.children.len()));
                    }
                });
            }
            println!("PRESSCRAFT_BLENDS: {} documentos, mezclas {found:?}", self.docs.len());
        }
        // The Cortar button of the tools bar (its seventh), right-clicked.
        if test == "mezclarflyout" && (f == 40 || f == 41 || f == 42) {
            let at = egui::pos2(33.0, 339.0);
            match f {
                40 => ev(&mut self.pending_events, at, None),
                41 => ev(&mut self.pending_events, at, Some((egui::PointerButton::Secondary, true))),
                _ => ev(&mut self.pending_events, at, Some((egui::PointerButton::Secondary, false))),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn square_to_star_keeps_its_ends() {
        let sq = Rect::new(0.0, 0.0, 100.0, 100.0).to_path(0.1);
        let star = Geom::Polygon { w: 100.0, h: 100.0, sides: 5, star: true, inner: 0.5, round: 0.0, twist: 0.0 }.to_bez();
        let mut star = star;
        star.apply_affine(Affine::translate((300.0, 0.0)));
        let a = blend_path(&sq, &star, 0.0);
        let b = blend_path(&sq, &star, 1.0);
        assert!((bounds(&a).width() - 100.0).abs() < 1e-6);
        assert!((bounds(&b).center().x - bounds(&star).center().x).abs() < 1e-6);
        assert!((b.area().abs() - star.area().abs()).abs() < 1e-3);
        let mid = blend_path(&sq, &star, 0.5);
        assert!((bounds(&mid).center().x - 200.0).abs() < 20.0);
    }

    #[test]
    fn hue_goes_round_the_wheel() {
        let red = Rgba::rgb(255, 0, 0);
        let blue = Rgba::rgb(0, 0, 255);
        // Clockwise (hue increasing) from red to blue passes green; counterclockwise magenta.
        assert!(mix_color(red, blue, 0.5, 1).g > 0.9);
        assert!(mix_color(red, blue, 0.5, 2).r > 0.9 && mix_color(red, blue, 0.5, 2).b > 0.9);
        let d = mix_color(red, blue, 0.5, 0);
        assert!((d.r - 0.5).abs() < 1e-6 && (d.b - 0.5).abs() < 1e-6);
    }
}
