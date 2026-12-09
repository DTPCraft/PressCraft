//! Cotas (dimension lines, TraceDraw's and CorelDRAW's): a live object that measures between
//! two points (aligned, horizontal or vertical), a segment or an angle, with extension lines,
//! arrowheads and its value as text; points taken on objects follow them when they move. Also the
//! distances shown between the objects being moved and their neighbours.

use crate::app::App;
use crate::model::*;
use crate::text::FontDb;
use crate::theme::{num_field, section, segmented};
use eframe::egui::{self, Color32, RichText};
use kurbo::{Affine, BezPath, ParamCurve, ParamCurveNearest, Point, Rect, Shape as _, Vec2};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use crate::theme::Tip;

/// What a dimension measures.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum DimKind {
    /// Between two points, along their line.
    #[default]
    Aligned,
    Horizontal,
    Vertical,
    /// The angle at a vertex between two sides.
    Angular,
    /// A segment of an object (its two ends), clicked.
    Segment,
}

impl DimKind {
    pub const ALL: [DimKind; 5] = [DimKind::Aligned, DimKind::Horizontal, DimKind::Vertical, DimKind::Angular, DimKind::Segment];
    pub fn name(self) -> &'static str {
        match self {
            DimKind::Aligned => "Paralela",
            DimKind::Horizontal => "Horizontal",
            DimKind::Vertical => "Vertical",
            DimKind::Angular => "Angular",
            DimKind::Segment => "Segmento",
        }
    }
    /// Clicks it takes: the points measured and where the line (or arc) goes.
    fn clicks(self) -> usize {
        match self {
            DimKind::Angular => 4,
            DimKind::Segment => 2,
            _ => 3,
        }
    }
}

/// A point of a dimension taken on an object: the object and the point in its own units.
pub type Anchor = Option<(u64, [f64; 2])>;

/// A dimension line in the document (its own units; placed by its object's transform).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Dimension {
    pub kind: DimKind,
    /// The points measured (`v` is an angle's vertex) and where its line or arc goes.
    pub a: [f64; 2],
    pub b: [f64; 2],
    pub v: [f64; 2],
    pub place: [f64; 2],
    /// The objects `a`, `b` and `v` were taken on (they follow them).
    pub attach: [Anchor; 3],
    pub unit: Unit,
    pub precision: u8,
    pub show_units: bool,
    pub prefix: String,
    pub suffix: String,
    /// How many real units a page unit stands for (1:N).
    pub scale: f64,
    pub family: String,
    pub text_size: f64,
    /// 0 above the line, 1 in it, 2 below.
    pub text_pos: u8,
    /// 0 arrow, 1 open arrow, 2 dot, 3 tick, 4 none.
    pub arrows: u8,
    pub line_w: f64,
    /// The gap between the object and its extension lines, and how far they go past the line.
    pub gap: f64,
    pub over: f64,
    #[serde(skip)]
    pub built: Option<Arc<DimBuilt>>,
}

impl Default for Dimension {
    fn default() -> Self {
        Dimension {
            kind: DimKind::Aligned,
            a: [0.0, 0.0],
            b: [100.0, 0.0],
            v: [0.0, 0.0],
            place: [50.0, -20.0],
            attach: [None, None, None],
            unit: Unit::Mm,
            precision: 1,
            show_units: true,
            prefix: String::new(),
            suffix: String::new(),
            scale: 1.0,
            family: crate::text::DEFAULT_FAMILY.to_string(),
            text_size: 9.0,
            text_pos: 0,
            arrows: 0,
            line_w: 0.5,
            gap: 2.0,
            over: 2.0,
            built: None,
        }
    }
}

/// A dimension's outline as made.
#[derive(Clone, Debug, PartialEq)]
pub struct DimBuilt {
    pub path: BezPath,
    pub bounds: Rect,
    pub text: String,
}

fn pt(a: [f64; 2]) -> Point {
    Point::new(a[0], a[1])
}

/// A segment from `a` to `b` as a band `w` wide (square ends when `square`).
fn band(a: Point, b: Point, w: f64, round: bool) -> Option<BezPath> {
    let mut pb = tiny_skia::PathBuilder::new();
    pb.move_to(a.x as f32, a.y as f32);
    pb.line_to(b.x as f32, b.y as f32);
    let p = pb.finish()?;
    let st = tiny_skia::Stroke { width: w.max(0.01) as f32, line_cap: if round { tiny_skia::LineCap::Round } else { tiny_skia::LineCap::Butt }, ..Default::default() };
    Some(crate::strokes::skia_to_bez(&p.stroke(&st, 8.0)?))
}

/// A number the Spanish way (decimal comma).
fn number(v: f64, decimals: u8) -> String {
    format!("{:.*}", decimals as usize, v).replace('.', ",")
}

impl Dimension {
    /// Its value and the text shown.
    pub fn label(&self) -> String {
        let (a, b) = (pt(self.a), pt(self.b));
        let v = match self.kind {
            DimKind::Horizontal => (b.x - a.x).abs(),
            DimKind::Vertical => (b.y - a.y).abs(),
            DimKind::Angular => {
                let (_, sweep) = self.arc();
                let deg = sweep.abs().to_degrees();
                return format!("{}{}°{}", self.prefix, number(deg, self.precision), self.suffix);
            }
            _ => a.distance(b),
        };
        let real = v * self.scale.max(1e-9) / self.unit.pts(72.0);
        let unit = if self.show_units { format!(" {}", self.unit.short()) } else { String::new() };
        format!("{}{}{}{}", self.prefix, number(real, self.precision), unit, self.suffix)
    }

    /// An angle's start and sweep (radians), the way that holds where its arc was placed.
    fn arc(&self) -> (f64, f64) {
        let (v, a, b, p) = (pt(self.v), pt(self.a), pt(self.b), pt(self.place));
        let a0 = (a - v).atan2();
        let a1 = (b - v).atan2();
        let ap = (p - v).atan2();
        let tau = std::f64::consts::TAU;
        let delta = (a1 - a0).rem_euclid(tau);
        if (ap - a0).rem_euclid(tau) <= delta {
            (a0, delta)
        } else {
            (a0, delta - tau)
        }
    }

    /// The dimension line's two ends (linear kinds).
    fn line_ends(&self) -> (Point, Point) {
        let (a, b, p) = (pt(self.a), pt(self.b), pt(self.place));
        match self.kind {
            DimKind::Horizontal => (Point::new(a.x, p.y), Point::new(b.x, p.y)),
            DimKind::Vertical => (Point::new(p.x, a.y), Point::new(p.x, b.y)),
            _ => {
                let u = (b - a).normalize();
                if !u.x.is_finite() {
                    return (a, b);
                }
                let n = Vec2::new(-u.y, u.x);
                let off = (p - a).dot(n);
                (a + n * off, b + n * off)
            }
        }
    }

    /// An arrowhead (or what replaces it) at `tip`, pointing along `dir`.
    fn head(&self, tip: Point, dir: Vec2, parts: &mut Vec<BezPath>) {
        let l = (self.text_size * 0.55).max(self.line_w * 4.0);
        let w = l * 0.32;
        let n = Vec2::new(-dir.y, dir.x);
        let base = tip - dir * l;
        match self.arrows {
            0 => {
                let mut p = BezPath::new();
                p.move_to(tip);
                p.line_to(base + n * w);
                p.line_to(base - n * w);
                p.close_path();
                parts.push(p);
            }
            1 => {
                parts.extend(band(tip, base + n * w, self.line_w, true));
                parts.extend(band(tip, base - n * w, self.line_w, true));
            }
            2 => parts.push(kurbo::Circle::new(tip, (self.line_w * 2.5).max(l * 0.18)).to_path(0.02)),
            3 => {
                let s = (dir + n).normalize() * l * 0.4;
                parts.extend(band(tip - s, tip + s, self.line_w * 1.6, false));
            }
            _ => {}
        }
    }

    pub fn build(&self, fonts: &FontDb) -> DimBuilt {
        let lw = self.line_w.max(0.05);
        let mut parts: Vec<BezPath> = vec![];
        let text = self.label();
        let face = fonts.face(&self.family, "Regular").or_else(|| fonts.face(crate::text::DEFAULT_FAMILY, "Regular"));
        let size = self.text_size.max(1.0);
        let tw = face.as_ref().map(|f| f.shape(&text).iter().map(|g| g.adv).sum::<f64>() * size).unwrap_or(size * 0.55 * text.chars().count() as f64);
        let cap = face.as_ref().map(|f| f.cap).unwrap_or(0.7) * size;
        // Where the text goes: its middle, the way it reads and the side it sits on.
        let mut label_at: (Point, f64) = (Point::ZERO, 0.0);
        if self.kind == DimKind::Angular {
            let (v, r) = (pt(self.v), pt(self.place).distance(pt(self.v)).max(1.0));
            let (a0, sweep) = self.arc();
            let arc = kurbo::Arc { center: v, radii: Vec2::new(r, r), start_angle: a0, sweep_angle: sweep, x_rotation: 0.0 };
            let mut arcp = BezPath::new();
            arcp.move_to(arc.start());
            for el in arc.append_iter(0.05) {
                arcp.push(el);
            }
            if let Some(sp) = crate::render::to_skia_path(&arcp) {
                let st = tiny_skia::Stroke { width: lw as f32, ..Default::default() };
                if let Some(o) = sp.stroke(&st, 8.0) {
                    parts.push(crate::strokes::skia_to_bez(&o));
                }
            }
            // Extension lines along the sides out to the arc.
            for s in [pt(self.a), pt(self.b)] {
                let d = s - v;
                let len = d.hypot();
                if len > 1e-9 && r > len + self.gap {
                    let dir = d / len;
                    parts.extend(band(s + dir * self.gap, v + dir * (r + self.over), lw, false));
                }
            }
            // Arrowheads at the arc's ends, along it.
            let e0 = Vec2::new(-a0.sin(), a0.cos()) * -sweep.signum();
            let a1 = a0 + sweep;
            let e1 = Vec2::new(-a1.sin(), a1.cos()) * sweep.signum();
            self.head(v + Vec2::new(a0.cos(), a0.sin()) * r, e0, &mut parts);
            self.head(v + Vec2::new(a1.cos(), a1.sin()) * r, e1, &mut parts);
            let mid = a0 + sweep / 2.0;
            label_at = (v + Vec2::new(mid.cos(), mid.sin()) * (r + size * 0.9), 0.0);
        } else {
            let (a, b) = (pt(self.a), pt(self.b));
            let (p, q) = self.line_ends();
            for (m, e) in [(a, p), (b, q)] {
                let d = e - m;
                let len = d.hypot();
                if len > self.gap + 1e-6 {
                    let dir = d / len;
                    parts.extend(band(m + dir * self.gap, e + dir * self.over, lw, false));
                }
            }
            let d = q - p;
            let len = d.hypot();
            if len > 1e-6 {
                let dir = d / len;
                let mut angle = dir.y.atan2(dir.x);
                if angle > std::f64::consts::FRAC_PI_2 + 1e-6 || angle < -std::f64::consts::FRAC_PI_2 - 1e-6 {
                    angle += std::f64::consts::PI;
                }
                let mid = p.midpoint(q);
                // The text's up (perpendicular to the line, towards the top of the letters).
                let up = Vec2::new(angle.sin(), -angle.cos());
                let pad = size * 0.3;
                if self.text_pos == 1 && len > tw + 2.0 * pad {
                    parts.extend(band(p, mid - dir * (tw / 2.0 + pad), lw, false));
                    parts.extend(band(mid + dir * (tw / 2.0 + pad), q, lw, false));
                } else {
                    parts.extend(band(p, q, lw, false));
                }
                self.head(p, -dir, &mut parts);
                self.head(q, dir, &mut parts);
                let shift = match self.text_pos {
                    1 => 0.0,
                    2 => -(cap / 2.0 + lw + pad),
                    _ => cap / 2.0 + lw + pad,
                };
                label_at = (mid + up * shift, angle);
            }
        }
        // Everything as one outline (overlapping pieces joined), then the text over it.
        let mut path = match parts.len() {
            0 => BezPath::new(),
            1 => parts[0].clone(),
            _ => {
                let cs: Vec<_> = parts.iter().map(crate::booleans::flatten).collect();
                crate::booleans::run(crate::booleans::BoolOp::Add, &cs).into_iter().next().unwrap_or_default()
            }
        };
        if let Some(face) = &face {
            let (c, angle) = label_at;
            let at = Affine::translate(c.to_vec2()) * Affine::rotate(angle) * Affine::translate((-tw / 2.0, cap / 2.0));
            let mut x = 0.0;
            for g in face.shape(&text).iter() {
                if let Some(gp) = face.glyph_path(g.gid) {
                    let mut gb = crate::strokes::skia_to_bez(&gp);
                    gb.apply_affine(at * Affine::translate((x + g.dx * size, -g.dy * size)) * Affine::scale(size));
                    path.extend(gb);
                }
                x += g.adv * size;
            }
        }
        let bounds = if path.elements().is_empty() { Rect::from_points(pt(self.a), pt(self.b)) } else { path.bounding_box() };
        DimBuilt { path, bounds, text }
    }

    pub fn rebuild(&mut self, fonts: &FontDb) -> bool {
        if self.built.is_some() {
            return false;
        }
        self.built = Some(Arc::new(self.build(fonts)));
        true
    }

    pub fn bounds(&self) -> Rect {
        self.built.as_ref().map(|b| b.bounds).unwrap_or_else(|| Rect::from_points(pt(self.a), pt(self.b)).union_pt(pt(self.place)))
    }
}

/// Dimensions follow the objects their points were taken on, and are made again when changed.
pub fn rebuild_doc(doc: &mut Document, fonts: &FontDb) {
    let mut moves: Vec<(u64, usize, [f64; 2])> = vec![];
    for master in [false, true] {
        for page in doc.page_list(master) {
            for layer in &page.layers {
                layer.walk(&mut |n| {
                    let Kind::Shape(s) = &n.kind else { return };
                    let Geom::Dim(d) = &s.geom else { return };
                    let inv = s.xf.a().inverse();
                    for (i, at) in d.attach.iter().enumerate() {
                        let Some((oid, lp)) = at else { continue };
                        let Some(o) = doc.get(*oid) else { continue };
                        let Some((_, own)) = crate::render::node_frame(o) else { continue };
                        let now = inv * (own * pt(*lp));
                        let cur = [d.a, d.b, d.v][i];
                        if (now.x - cur[0]).abs() > 1e-6 || (now.y - cur[1]).abs() > 1e-6 {
                            moves.push((n.id, i, [now.x, now.y]));
                        }
                    }
                });
            }
        }
    }
    for (id, i, p) in moves {
        if let Some(Node { kind: Kind::Shape(ShapeData { geom: Geom::Dim(d), .. }), .. }) = doc.get_mut(id) {
            // The line keeps its distance from what it measures.
            let old = [d.a, d.b, d.v][i];
            match i {
                0 => d.a = p,
                1 => d.b = p,
                _ => d.v = p,
            }
            if i == 0 || (i == 2 && d.kind == DimKind::Angular) {
                d.place = [d.place[0] + p[0] - old[0], d.place[1] + p[1] - old[1]];
            }
            d.built = None;
        }
    }
    for master in [false, true] {
        for page in doc.page_list_mut(master).iter_mut() {
            for layer in &mut page.layers {
                layer.walk_mut(&mut |n| {
                    if let Kind::Shape(ShapeData { geom: Geom::Dim(d), .. }) = &mut n.kind {
                        d.rebuild(fonts);
                    }
                });
            }
        }
    }
}

impl App {
    /// The one chosen object that is a dimension.
    pub(crate) fn dim_target(&self) -> Option<u64> {
        let tab = self.tab()?;
        let [id] = tab.sel.as_slice() else { return None };
        matches!(&tab.doc.get(*id)?.kind, Kind::Shape(s) if matches!(s.geom, Geom::Dim(_))).then_some(*id)
    }

    /// The point a click takes on an object near it (which it then follows): its centre, or its
    /// contour (a node of it, or the nearest point of its outline), as Cotas' options allow; or
    /// the click itself.
    pub(crate) fn dim_snap(&self, page: usize, p: Point) -> (Point, Anchor) {
        let (q, a, _) = self.dim_snap_from(page, p, None);
        (q, a)
    }

    /// Where a point of Cotas or Medir goes, and the object it's anchored to: first the
    /// document's snapping (the magnet's list, as every tool: a line from `from` may also meet a
    /// path square or touch it), then the tool's own anchoring to the centre or the outline of
    /// the objects. Also what the document's snapping hit.
    pub(crate) fn dim_snap_from(&self, page: usize, p: Point, from: Option<Point>) -> (Point, Anchor, Option<crate::snapping::SnapHit>) {
        let Some(tab) = self.tab() else { return (p, None, None) };
        let hit = if self.settings.snap && !self.mods_now.command {
            let o = self.settings.snap_to;
            let t = crate::tools::snap_targets(tab, page, &[], &o, self.settings.grid);
            Some(t.snap(p, o.radius as f64 / tab.zoom, from)).filter(|h| h.node.is_some() || !h.lines.is_empty())
        } else {
            None
        };
        // Snapped by the document: anchored to an object only where it landed exactly on one.
        let (p, tol) = match &hit {
            Some(h) => (h.at, 0.75 / tab.zoom),
            None => (p, 9.0 / tab.zoom),
        };
        let (q, a) = self.dim_anchor(page, p, tol);
        match hit {
            Some(h) => (h.at, a, Some(h)),
            None => (q, a, None),
        }
    }

    /// `dim_snap_from` that also shows where it snapped.
    pub(crate) fn dim_snap_shown(&mut self, page: usize, p: Point, from: Option<Point>) -> (Point, Anchor) {
        let (q, a, hit) = self.dim_snap_from(page, p, from);
        self.snap_lines.clear();
        self.snap_node = None;
        self.snap_kind = None;
        if let Some(h) = hit.filter(|_| self.settings.snap_to.show) {
            self.snap_lines = h.lines;
            self.snap_node = h.node.map(|n| (page, n));
            self.snap_kind = h.kind;
            self.snap_at = Some(page);
        }
        (q, a)
    }

    /// The tool's own anchoring: the nearest centre or outline point of an object within `tol`.
    fn dim_anchor(&self, page: usize, p: Point, tol: f64) -> (Point, Anchor) {
        let Some(tab) = self.tab() else { return (p, None) };
        let (centre, contour) = (self.dim_snap_center, self.dim_snap_contour);
        let mut best: Option<(f64, Point, u64)> = None;
        let Some(pg) = tab.pages().get(page) else { return (p, None) };
        let mut consider = |n: &Node| {
            if matches!(&n.kind, Kind::Shape(s) if matches!(s.geom, Geom::Dim(_))) || matches!(n.kind, Kind::Group) || !n.visible {
                return;
            }
            let Some(b) = n.page_bounds() else { return };
            if !b.inflate(tol, tol).contains(p) {
                return;
            }
            // Its outline on the page (a text or a picture: its box).
            let outline = match &n.kind {
                Kind::Shape(s) => {
                    let mut bez = s.geom.to_bez();
                    bez.apply_affine(s.xf.a());
                    bez
                }
                _ => crate::render::node_frame(n).map(|(bx, own)| own * bx.to_path(0.1)).unwrap_or_else(|| b.to_path(0.1)),
            };
            // Exact places (the centre, the outline's nodes) win over a point slid along it.
            let mut offer = |c: Point, bonus: f64| {
                let d = c.distance(p);
                if d <= tol && best.is_none_or(|x| d - bonus < x.0) {
                    best = Some((d - bonus, c, n.id));
                }
            };
            if centre {
                let c = crate::render::node_frame(n).map(|(bx, own)| own * bx.center()).unwrap_or(b.center());
                offer(c, tol * 0.3);
            }
            if contour {
                for el in outline.elements() {
                    if let Some(e) = el.end_point() {
                        offer(e, tol * 0.3);
                    }
                }
                for seg in outline.segments() {
                    let near = seg.nearest(p, 0.01);
                    offer(seg.eval(near.t), 0.0);
                }
            }
        };
        for l in pg.layers.iter().filter(|l| l.visible) {
            for c in &l.children {
                c.walk(&mut |n| consider(n));
            }
        }
        match best {
            Some((_, c, id)) => {
                let anchor = tab.doc.get(id).and_then(crate::render::node_frame).map(|(_, own)| {
                    let l = own.inverse() * c;
                    (id, [l.x, l.y])
                });
                (c, anchor)
            }
            None => (p, None),
        }
    }

    /// The segment of an object nearest a click (its two ends, taken on the object).
    fn dim_segment(&self, page: usize, p: Point) -> Option<[(Point, Anchor); 2]> {
        let tab = self.tab()?;
        let tol = 8.0 / tab.zoom;
        let id = tab.pages().get(page).and_then(|pg| crate::tools::hit_test(pg, p, tol, true))?;
        let n = tab.doc.get(id)?;
        let Kind::Shape(s) = &n.kind else { return None };
        let a = s.xf.a();
        let mut best: Option<(f64, Point, Point)> = None;
        for seg in s.geom.to_bez().segments() {
            let seg = a * seg;
            let near = seg.nearest(p, 0.01);
            let d = near.distance_sq.sqrt();
            if best.is_none_or(|b| d < b.0) {
                best = Some((d, seg.start(), seg.end()));
            }
        }
        let (_, s0, s1) = best.filter(|b| b.0 <= tol * 2.0)?;
        let inv = a.inverse();
        let l0 = inv * s0;
        let l1 = inv * s1;
        Some([(s0, Some((id, [l0.x, l0.y]))), (s1, Some((id, [l1.x, l1.y])))])
    }

    /// A click with Cotas: the next point (the measured ones, then where the line goes); the
    /// last one makes the dimension.
    pub(crate) fn dim_press(&mut self, page: usize, p: Point) -> bool {
        if self.dim_pts.is_empty() || self.dim_page != page {
            self.dim_pts.clear();
            self.dim_page = page;
        }
        let kind = self.dim_draft.kind;
        if kind == DimKind::Segment && self.dim_pts.is_empty() {
            match self.dim_segment(page, p) {
                Some(seg) => self.dim_pts.extend(seg),
                None => {
                    self.hint = "Haz clic sobre un segmento de un objeto para medirlo.".into();
                    return true;
                }
            }
        } else if self.dim_pts.len() + 1 < kind.clicks() + usize::from(kind == DimKind::Segment) {
            let from = self.dim_pts.last().map(|x| x.0);
            let s = self.dim_snap_shown(page, p, from);
            self.dim_pts.push(s);
        } else {
            // Where the line (or the arc) goes: the dimension is made.
            let mut d = self.dim_draft.clone();
            d.built = None;
            let pts = std::mem::take(&mut self.dim_pts);
            let at = |i: usize| pts.get(i).map(|x| [x.0.x, x.0.y]).unwrap_or([p.x, p.y]);
            if kind == DimKind::Angular {
                d.v = at(0);
                d.a = at(1);
                d.b = at(2);
                d.attach = [pts.get(1).and_then(|x| x.1), pts.get(2).and_then(|x| x.1), pts.first().and_then(|x| x.1)];
            } else {
                d.a = at(0);
                d.b = at(1);
                d.attach = [pts.first().and_then(|x| x.1), pts.get(1).and_then(|x| x.1), None];
            }
            d.place = [p.x, p.y];
            let ink = self.dim_ink;
            self.edit("Cota", |t| {
                let id = t.doc.new_id();
                let node = Node::new(id, "Cota", Kind::Shape(ShapeData { geom: Geom::Dim(Box::new(d)), fill: Paint::Solid(ink), stroke: StrokeStyle::default(), xf: Xf::default(), frame: false }));
                t.insert(page, node);
                t.sel = vec![id];
            });
            self.hint.clear();
            return true;
        }
        self.hint = match (kind, self.dim_pts.len()) {
            (DimKind::Angular, 1) => "Haz clic en un punto del primer lado.",
            (DimKind::Angular, 2) => "Haz clic en un punto del segundo lado.",
            (DimKind::Angular, _) => "Haz clic donde va el arco.",
            (DimKind::Segment, _) => "Haz clic donde va la línea de cota.",
            (_, 1) => "Haz clic en el segundo punto.",
            _ => "Haz clic donde va la línea de cota.",
        }
        .into();
        true
    }

    /// The dimension being drawn, up to the pointer.
    pub(crate) fn paint_dim_draft(&self, painter: &egui::Painter) {
        if self.tool() != crate::tools::Tool::Dimension || self.dim_pts.is_empty() {
            return;
        }
        let Some(tab) = self.tab() else { return };
        let Some((page, cur)) = self.cursor_pt.filter(|c| c.0 == self.dim_page) else { return };
        let to = |p: Point| crate::canvas::page_to_screen(tab, self.canvas_rect, page, p);
        let mut d = self.dim_draft.clone();
        let pts: Vec<Point> = self.dim_pts.iter().map(|x| x.0).collect();
        let accent = self.pal.accent;
        let st = egui::Stroke::new(1.0, accent);
        for q in &pts {
            painter.circle_filled(to(*q), 3.5, accent);
        }
        let enough = pts.len() + 1 >= d.kind.clicks() + usize::from(d.kind == DimKind::Segment);
        if !enough {
            if let Some(last) = pts.last() {
                painter.add(egui::Shape::dashed_line(&[to(*last), to(cur)], st, 4.0, 3.0));
            }
            return;
        }
        if d.kind == DimKind::Angular {
            d.v = [pts[0].x, pts[0].y];
            d.a = [pts[1].x, pts[1].y];
            d.b = [pts[2].x, pts[2].y];
        } else {
            d.a = [pts[0].x, pts[0].y];
            d.b = [pts[1].x, pts[1].y];
        }
        d.place = [cur.x, cur.y];
        let b = d.build(&self.fonts);
        // The outline as thin lines over the Lienzo.
        let mut poly: Vec<egui::Pos2> = vec![];
        let flush = |poly: &mut Vec<egui::Pos2>| {
            if poly.len() >= 2 {
                painter.add(egui::Shape::line(std::mem::take(poly), egui::Stroke::new(1.0, accent)));
            }
            poly.clear();
        };
        kurbo::flatten(b.path.elements().iter().copied(), 0.25, |el| match el {
            kurbo::PathEl::MoveTo(p) => {
                flush(&mut poly);
                poly.push(to(p));
            }
            kurbo::PathEl::LineTo(p) => poly.push(to(p)),
            kurbo::PathEl::ClosePath => {
                if let Some(f) = poly.first().copied() {
                    poly.push(f);
                }
                flush(&mut poly);
            }
            _ => {}
        });
        flush(&mut poly);
    }

    /// Cotas' options: what it measures, its units and text, its lines and arrowheads.
    pub(crate) fn dim_options(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal;
        let target = self.dim_target();
        let (mut d, mut ink) = match target {
            Some(id) => {
                let n = self.tab().and_then(|t| t.doc.get(id));
                let d = n.and_then(|n| match &n.kind {
                    Kind::Shape(ShapeData { geom: Geom::Dim(d), .. }) => Some((**d).clone()),
                    _ => None,
                });
                let ink = n.and_then(|n| if let Kind::Shape(s) = &n.kind { s.fill.main_color() } else { None }).unwrap_or(Rgba::BLACK);
                (d.unwrap_or_default(), ink)
            }
            None => (self.dim_draft.clone(), self.dim_ink),
        };
        d.built = None;
        let (before, ink_before) = (d.clone(), ink);
        let w = ui.available_width();
        section(ui, &pal, "Cota", None, |ui| {
            egui::Grid::new("dim-grid").num_columns(2).spacing([8.0, 6.0]).show(ui, |ui| {
                ui.label("Tipo");
                crate::theme::combo("dim-kind").width((w - 110.0).max(100.0)).selected_text(d.kind.name()).show_ui(ui, |ui| {
                    for k in DimKind::ALL {
                        ui.selectable_value(&mut d.kind, k, k.name());
                    }
                });
                ui.end_row();
                if d.kind != DimKind::Angular {
                    ui.label("Unidades");
                    crate::theme::combo("dim-unit").width((w - 110.0).max(100.0)).selected_text(d.unit.name()).show_ui(ui, |ui| {
                        for u in Unit::ALL {
                            ui.selectable_value(&mut d.unit, u, u.name());
                        }
                    });
                    ui.end_row();
                    ui.label("Escala 1:");
                    num_field!(ui, &mut d.scale, 0.0001..=1000000.0, ui.add(crate::units::Num::new(&mut d.scale).range(0.0001..=1000000.0).speed(0.1).max_decimals(4)));
                    ui.end_row();
                }
                ui.label("Decimales");
                num_field!(ui, &mut d.precision, 0..=4, ui.add(crate::units::Num::new(&mut d.precision).range(0..=4)));
                ui.end_row();
                ui.label("Prefijo");
                ui.add(egui::TextEdit::singleline(&mut d.prefix).desired_width((w - 110.0).max(80.0)));
                ui.end_row();
                ui.label("Sufijo");
                ui.add(egui::TextEdit::singleline(&mut d.suffix).desired_width((w - 110.0).max(80.0)));
                ui.end_row();
            });
            if d.kind != DimKind::Angular {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Mostrar unidades").size(12.0));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        crate::theme::toggle(ui, &pal, &mut d.show_units);
                    });
                });
            }
            // Where the points anchor on the objects (and follow them).
            ui.horizontal(|ui| {
                ui.label(RichText::new("Anclar al").size(12.0)).tip("Los puntos de la cota se ajustan a los objetos por su centro o por su contorno, y los siguen cuando se mueven");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.toggle_value(&mut self.dim_snap_contour, "Contorno");
                    ui.toggle_value(&mut self.dim_snap_center, "Centro");
                });
            });
        });
        section(ui, &pal, "Texto y líneas", None, |ui| {
            ui.label(RichText::new("Texto").size(11.5).color(pal.muted));
            segmented(ui, &pal, &mut d.text_pos, &[(0, "Encima"), (1, "En la línea"), (2, "Debajo")], ui.available_width());
            egui::Grid::new("dim-grid2").num_columns(2).spacing([8.0, 6.0]).show(ui, |ui| {
                ui.label("Tamaño");
                num_field!(ui, &mut d.text_size, 2.0..=200.0, ui.add(crate::units::Num::new(&mut d.text_size).range(2.0..=200.0).speed(0.2).max_decimals(1).suffix(" pt")));
                ui.end_row();
                ui.label("Puntas");
                let names = ["Flecha", "Flecha abierta", "Punto", "Marca", "Ninguna"];
                crate::theme::combo("dim-arrows").width((w - 110.0).max(100.0)).selected_text(names[(d.arrows as usize).min(4)]).show_ui(ui, |ui| {
                    for (i, n) in names.iter().enumerate() {
                        ui.selectable_value(&mut d.arrows, i as u8, *n);
                    }
                });
                ui.end_row();
                ui.label("Grosor");
                num_field!(ui, &mut d.line_w, 0.05..=20.0, ui.add(crate::units::Num::new(&mut d.line_w).range(0.05..=20.0).speed(0.05).max_decimals(2).suffix(" pt")));
                ui.end_row();
                ui.label("Separación");
                num_field!(ui, &mut d.gap, 0.0..=100.0, ui.add(crate::units::Num::new(&mut d.gap).range(0.0..=100.0).speed(0.1).max_decimals(1).suffix(" pt"))).tip("Entre el objeto y las líneas de extensión");
                ui.end_row();
                ui.label("Prolongación");
                num_field!(ui, &mut d.over, 0.0..=100.0, ui.add(crate::units::Num::new(&mut d.over).range(0.0..=100.0).speed(0.1).max_decimals(1).suffix(" pt"))).tip("Cuánto pasan las líneas de extensión de la línea de cota");
                ui.end_row();
                ui.label("Color");
                crate::colorui::edit(ui, &mut ink);
                ui.end_row();
            });
            ui.add(egui::Label::new(RichText::new(match d.kind {
                DimKind::Angular => "Clic en el vértice, en un punto de cada lado y donde va el arco.",
                DimKind::Segment => "Clic en un segmento de un objeto y donde va la línea.",
                _ => "Clic en dos puntos (se ajustan a las esquinas, centros y nodos de los objetos, y los siguen) y donde va la línea.",
            }).size(11.0).color(pal.muted)).wrap());
        });
        if d != before || ink != ink_before {
            // The settings are the next dimension's too (not its points).
            let mut style = d.clone();
            style.a = self.dim_draft.a;
            style.b = self.dim_draft.b;
            style.v = self.dim_draft.v;
            style.place = self.dim_draft.place;
            style.attach = [None, None, None];
            if target.is_none() && d.kind != before.kind {
                self.dim_pts.clear();
            }
            self.dim_draft = style;
            self.dim_ink = ink;
            if let Some(id) = target {
                let dd = d.clone();
                self.live_edit("Cota", |t| {
                    if let Some(Node { kind: Kind::Shape(s), .. }) = t.doc.get_mut(id) {
                        s.geom = Geom::Dim(Box::new(dd));
                        if ink != ink_before {
                            s.fill = Paint::Solid(ink);
                        }
                    }
                });
            }
        }
    }

    /// While objects are moved: the distances from them to their nearest neighbours left,
    /// right, above and below, as measured lines with their value.
    pub(crate) fn paint_move_distances(&self, painter: &egui::Painter) {
        let crate::tools::Drag::MoveSel { page, moved: true, orig, .. } = &self.drag else { return };
        let Some(tab) = self.tab() else { return };
        let moving: Vec<u64> = orig.iter().map(|(id, _)| *id).collect();
        let Some(mb) = moving.iter().filter_map(|id| tab.doc.get(*id).and_then(|n| n.page_bounds())).reduce(|a, b| a.union(b)) else { return };
        let Some(pg) = tab.pages().get(*page) else { return };
        let mut others: Vec<Rect> = vec![];
        for l in pg.layers.iter().filter(|l| l.visible) {
            for c in &l.children {
                if c.visible && !moving.contains(&c.id) && !c.children.iter().any(|k| moving.contains(&k.id)) {
                    if let Some(b) = c.page_bounds() {
                        others.push(b);
                    }
                }
            }
        }
        let to = |p: Point| crate::canvas::page_to_screen(tab, self.canvas_rect, *page, p);
        let unit = tab.doc.unit;
        let k = unit.pts(72.0);
        let col = Color32::from_rgb(0xFF, 0x37, 0x5F);
        let label = |a: Point, b: Point, v: f64| {
            let (sa, sb) = (to(a), to(b));
            painter.line_segment([sa, sb], egui::Stroke::new(1.0, col));
            for (s, dir) in [(sa, sb - sa), (sb, sa - sb)] {
                let n = egui::vec2(-dir.y, dir.x).normalized() * 4.0;
                painter.line_segment([s - n, s + n], egui::Stroke::new(1.0, col));
            }
            let text = format!("{} {}", number(v / k, 1), unit.short());
            let m = sa + (sb - sa) / 2.0;
            let galley = painter.layout_no_wrap(text, egui::FontId::proportional(10.5), Color32::WHITE);
            let r = egui::Rect::from_center_size(m, galley.size() + egui::vec2(8.0, 4.0));
            painter.rect_filled(r, 4.0, col);
            painter.galley(r.min + egui::vec2(4.0, 2.0), galley, Color32::WHITE);
        };
        // The nearest neighbour each way whose span overlaps the moved objects'.
        let mut best: [Option<(f64, Rect)>; 4] = [None; 4];
        for o in &others {
            let vert_overlap = o.y0 < mb.y1 && o.y1 > mb.y0;
            let horiz_overlap = o.x0 < mb.x1 && o.x1 > mb.x0;
            let ds = [
                (vert_overlap && o.x1 <= mb.x0).then(|| mb.x0 - o.x1),
                (vert_overlap && o.x0 >= mb.x1).then(|| o.x0 - mb.x1),
                (horiz_overlap && o.y1 <= mb.y0).then(|| mb.y0 - o.y1),
                (horiz_overlap && o.y0 >= mb.y1).then(|| o.y0 - mb.y1),
            ];
            for (i, d) in ds.iter().enumerate() {
                if let Some(d) = d {
                    if best[i].is_none_or(|b| *d < b.0) {
                        best[i] = Some((*d, *o));
                    }
                }
            }
        }
        for (i, b) in best.iter().enumerate() {
            let Some((d, o)) = b else { continue };
            if *d < 0.01 {
                continue;
            }
            match i {
                0 | 1 => {
                    let y = (mb.y0.max(o.y0) + mb.y1.min(o.y1)) / 2.0;
                    let (x0, x1) = if i == 0 { (o.x1, mb.x0) } else { (mb.x1, o.x0) };
                    label(Point::new(x0, y), Point::new(x1, y), *d);
                }
                _ => {
                    let x = (mb.x0.max(o.x0) + mb.x1.min(o.x1)) / 2.0;
                    let (y0, y1) = if i == 2 { (o.y1, mb.y0) } else { (mb.y1, o.y0) };
                    label(Point::new(x, y0), Point::new(x, y1), *d);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dimensions_measure() {
        let fonts = FontDb::quick();
        let d = Dimension { a: [0.0, 0.0], b: [72.0 / 25.4 * 50.0, 0.0], place: [40.0, -20.0], ..Default::default() };
        assert_eq!(d.label(), "50,0 mm");
        let b = d.build(&fonts);
        assert!(!b.path.elements().is_empty());
        let ang = Dimension { kind: DimKind::Angular, v: [0.0, 0.0], a: [50.0, 0.0], b: [0.0, 50.0], place: [30.0, 30.0], precision: 0, ..Default::default() };
        assert_eq!(ang.label(), "90°");
        assert!(!ang.build(&fonts).path.elements().is_empty());
    }
}

impl App {
    /// The measure being shown: being dragged, or the last one.
    fn measure_now(&self) -> Option<(usize, Point, Point)> {
        match &self.drag {
            crate::tools::Drag::Measure { page, a, b } => Some((*page, *a, *b)),
            _ => self.measure_last,
        }
    }

    /// A length in Medir's unit.
    fn measure_text(&self, v: f64) -> String {
        format!("{} {}", number(v / self.measure_unit.pts(72.0), self.measure_precision), self.measure_unit.short())
    }

    /// Where the line from `a` to `b` crosses the outlines of the page's objects (0..1 along it).
    fn measure_hits(&self, page: usize, a: Point, b: Point) -> Vec<f64> {
        let Some(tab) = self.tab() else { return vec![] };
        let Some(pg) = tab.pages().get(page) else { return vec![] };
        let d = b - a;
        let len2 = d.hypot2();
        if len2 < 1e-9 {
            return vec![];
        }
        let lb = kurbo::Rect::from_points(a, b);
        let mut ts: Vec<f64> = vec![];
        for l in pg.layers.iter().filter(|l| l.visible) {
            for c in &l.children {
                c.walk(&mut |n| {
                    let Kind::Shape(s) = &n.kind else { return };
                    if matches!(s.geom, Geom::Dim(_)) || !n.visible {
                        return;
                    }
                    if !n.page_bounds().is_some_and(|bb| bb.inflate(1.0, 1.0).intersect(lb.inflate(1.0, 1.0)).area() > 0.0) {
                        return;
                    }
                    let mut bez = s.geom.to_bez();
                    bez.apply_affine(s.xf.a());
                    let mut prev: Option<Point> = None;
                    let mut first: Option<Point> = None;
                    let mut cross = |p0: Point, p1: Point, ts: &mut Vec<f64>| {
                        let e = p1 - p0;
                        let den = d.cross(e);
                        if den.abs() < 1e-12 {
                            return;
                        }
                        let t = (p0 - a).cross(e) / den;
                        let u = (p0 - a).cross(d) / den;
                        if (0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u) {
                            ts.push(t);
                        }
                    };
                    kurbo::flatten(bez.elements().iter().copied(), 0.1, |el| match el {
                        kurbo::PathEl::MoveTo(q) => {
                            prev = Some(q);
                            first = Some(q);
                        }
                        kurbo::PathEl::LineTo(q) => {
                            if let Some(p0) = prev {
                                cross(p0, q, &mut ts);
                            }
                            prev = Some(q);
                        }
                        kurbo::PathEl::ClosePath => {
                            if let (Some(p0), Some(f)) = (prev, first) {
                                cross(p0, f, &mut ts);
                            }
                            prev = first;
                        }
                        _ => {}
                    });
                });
            }
        }
        ts.sort_by(|x, y| x.partial_cmp(y).unwrap_or(std::cmp::Ordering::Equal));
        ts.dedup_by(|x, y| (*x - *y).abs() < 1e-6);
        ts.truncate(80);
        ts
    }

    /// Medir on the Lienzo: the line, its length and angle as it moves, and (when asked) where it
    /// crosses the objects with the length of each stretch.
    pub(crate) fn paint_measure(&self, painter: &egui::Painter) {
        if self.tool() != crate::tools::Tool::Measure {
            return;
        }
        let Some((page, a, b)) = self.measure_now() else { return };
        let Some(tab) = self.tab() else { return };
        let to = |p: Point| crate::canvas::page_to_screen(tab, self.canvas_rect, page, p);
        let (sa, sb) = (to(a), to(b));
        let col = Color32::from_rgb(0xFF, 0x37, 0x5F);
        painter.line_segment([sa, sb], egui::Stroke::new(3.0, Color32::from_black_alpha(60)));
        painter.line_segment([sa, sb], egui::Stroke::new(1.5, col));
        for s in [sa, sb] {
            painter.circle_filled(s, 4.0, Color32::WHITE);
            painter.circle_stroke(s, 4.0, egui::Stroke::new(1.5, col));
        }
        let pill = |at: egui::Pos2, text: String| {
            let galley = painter.layout_no_wrap(text, egui::FontId::proportional(11.0), Color32::WHITE);
            let r = egui::Rect::from_center_size(at, galley.size() + egui::vec2(10.0, 5.0));
            painter.rect_filled(r, 5.0, col);
            painter.galley(r.min + egui::vec2(5.0, 2.5), galley, Color32::WHITE);
        };
        let d = b - a;
        let len = d.hypot();
        // The angle from the horizontal, counted upwards as on paper.
        let ang = (-d.y).atan2(d.x).to_degrees();
        // Its arc beside the start.
        if len * tab.zoom > 30.0 {
            let r = 22.0f32;
            let a1 = -(ang.to_radians()) as f32;
            let steps = 24;
            let pts: Vec<egui::Pos2> = (0..=steps).map(|i| sa + egui::vec2((a1 * i as f32 / steps as f32).cos(), (a1 * i as f32 / steps as f32).sin()) * r).collect();
            painter.add(egui::Shape::line(pts, egui::Stroke::new(1.0, col)));
            painter.line_segment([sa, sa + egui::vec2(r + 8.0, 0.0)], egui::Stroke::new(1.0, col.gamma_multiply(0.6)));
        }
        pill(sa + (sb - sa) / 2.0 + egui::vec2(0.0, -16.0), format!("{} · {}°", self.measure_text(len), number(ang, 1)));
        // Where it crosses the objects, and each stretch's length.
        if self.measure_hits {
            let ts = self.measure_hits(page, a, b);
            let mut prev = 0.0;
            for t in ts.iter().copied().chain(std::iter::once(1.0)) {
                let q = a + d * t;
                if t < 1.0 {
                    painter.circle_filled(to(q), 3.5, Color32::from_rgb(0xFF, 0xCC, 0x00));
                    painter.circle_stroke(to(q), 3.5, egui::Stroke::new(1.0, Color32::BLACK));
                }
                let seg = (t - prev) * len;
                if !ts.is_empty() && seg * tab.zoom > 34.0 {
                    let m = a + d * ((t + prev) / 2.0);
                    let galley = painter.layout_no_wrap(self.measure_text(seg), egui::FontId::proportional(10.0), Color32::BLACK);
                    let r = egui::Rect::from_center_size(to(m) + egui::vec2(0.0, 12.0), galley.size() + egui::vec2(8.0, 4.0));
                    painter.rect_filled(r, 4.0, Color32::from_rgb(0xFF, 0xCC, 0x00));
                    painter.galley(r.min + egui::vec2(4.0, 2.0), galley, Color32::BLACK);
                }
                prev = t;
            }
        }
    }

    /// Medir's options: its unit and decimals, the crossings, the values now and making a
    /// dimension of it.
    pub(crate) fn measure_options(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal;
        let now = self.measure_now();
        let mut make = false;
        section(ui, &pal, "Medir", None, |ui| {
            egui::Grid::new("measure-grid").num_columns(2).spacing([8.0, 6.0]).show(ui, |ui| {
                ui.label("Unidades");
                let w = (ui.available_width() - 10.0).max(100.0);
                crate::theme::combo("measure-unit").width(w).selected_text(self.measure_unit.name()).show_ui(ui, |ui| {
                    for u in Unit::ALL {
                        ui.selectable_value(&mut self.measure_unit, u, u.name());
                    }
                });
                ui.end_row();
                ui.label("Decimales");
                num_field!(ui, &mut self.measure_precision, 0..=4, ui.add(crate::units::Num::new(&mut self.measure_precision).range(0..=4)));
                ui.end_row();
            });
            ui.horizontal(|ui| {
                ui.label(RichText::new("Cruces con los objetos").size(12.0)).tip("Marca dónde la línea cruza los contornos y mide cada tramo");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    crate::theme::toggle(ui, &pal, &mut self.measure_hits);
                });
            });
            if let Some((_, a, b)) = now {
                let d = b - a;
                egui::Grid::new("measure-values").num_columns(2).spacing([8.0, 3.0]).show(ui, |ui| {
                    for (k, v) in [("Distancia", self.measure_text(d.hypot())), ("Ángulo", format!("{}°", number((-d.y).atan2(d.x).to_degrees(), self.measure_precision.max(1)))), ("Horizontal", self.measure_text(d.x.abs())), ("Vertical", self.measure_text(d.y.abs()))] {
                        ui.label(RichText::new(k).size(12.0).color(pal.muted));
                        ui.label(RichText::new(v).size(12.0));
                        ui.end_row();
                    }
                });
            }
            ui.add_space(4.0);
            ui.add_enabled_ui(now.is_some(), |ui| {
                if ui.button("Convertir en cota").tip("Deja esta medida en el Lienzo como una cota que sigue a los objetos").clicked() {
                    make = true;
                }
            });
        });
        if let (true, Some((page, a, b))) = (make, now) {
            let mut d = self.dim_draft.clone();
            d.kind = DimKind::Aligned;
            d.built = None;
            d.a = [a.x, a.y];
            d.b = [b.x, b.y];
            let dir = (b - a).normalize();
            let n = kurbo::Vec2::new(dir.y, -dir.x) * 20.0;
            let m = a.midpoint(b) + n;
            d.place = [m.x, m.y];
            d.attach = [self.dim_snap(page, a).1, self.dim_snap(page, b).1, None];
            let ink = self.dim_ink;
            self.edit("Cota", |t| {
                let id = t.doc.new_id();
                t.insert(page, Node::new(id, "Cota", Kind::Shape(ShapeData { geom: Geom::Dim(Box::new(d)), fill: Paint::Solid(ink), stroke: StrokeStyle::default(), xf: Xf::default(), frame: false })));
                t.sel = vec![id];
            });
        }
    }
}
