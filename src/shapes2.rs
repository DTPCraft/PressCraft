//! The «Formas y figuras» shapes added to reach Affinity's range (Pixelmator Pro groups its own
//! in collections, which PressCraft follows). Every shape is drawn inside the unit box (0,0)-(1,1)
//! with y down, from at most one setting `a` (`ShapeKind::param`). Shapes made of several parts
//! add them with the same turning direction (so they join) and holes with the opposite one.

use crate::model::ShapeKind;
use kurbo::{Affine, BezPath, PathEl, Point, Rect, Shape};
use std::f64::consts::{FRAC_PI_2, PI, TAU};

/// Adds `c` to `b` turning clockwise on screen (or counter-clockwise for a hole).
fn add(b: &mut BezPath, c: BezPath, hole: bool) {
    let clockwise = c.area() > 0.0;
    let c = if clockwise == hole { c.reverse_subpaths() } else { c };
    for el in c.elements() {
        b.push(*el);
    }
}

fn polygon(pts: &[(f64, f64)]) -> BezPath {
    let mut c = BezPath::new();
    for (i, p) in pts.iter().enumerate() {
        if i == 0 {
            c.move_to(*p);
        } else {
            c.line_to(*p);
        }
    }
    c.close_path();
    c
}

fn oval(r: Rect) -> BezPath {
    let mut c = kurbo::Ellipse::from_rect(r).to_path(0.002);
    if !matches!(c.elements().last(), Some(PathEl::ClosePath)) {
        c.close_path();
    }
    c
}

/// An arc of the circle (cx, cy, r) appended to `c` from angle `t0` turning by `sweep`.
fn arc(c: &mut BezPath, center: (f64, f64), r: (f64, f64), t0: f64, sweep: f64) {
    kurbo::Arc::new(center, r, t0, sweep, 0.0).to_cubic_beziers(0.001, |p1, p2, p| c.curve_to(p1, p2, p));
}

fn polar(c: (f64, f64), r: f64, t: f64) -> Point {
    Point::new(c.0 + r * t.cos(), c.1 + r * t.sin())
}

/// A ring sector between radii `r0` < `r1` from angle `t0` turning by `sweep`.
fn ring_sector(c: (f64, f64), r0: f64, r1: f64, t0: f64, sweep: f64) -> BezPath {
    let mut p = BezPath::new();
    p.move_to(polar(c, r1, t0));
    arc(&mut p, c, (r1, r1), t0, sweep);
    p.line_to(polar(c, r0, t0 + sweep));
    arc(&mut p, c, (r0, r0), t0 + sweep, -sweep);
    p.close_path();
    p
}

/// An arrowhead at the end of a ring sector, pointing along the turn.
fn ring_head(c: (f64, f64), r0: f64, r1: f64, t: f64, dir: f64) -> BezPath {
    let mid = (r0 + r1) / 2.0;
    let w = (r1 - r0) * 0.95;
    let ahead = dir * ((r1 - r0) * 1.1 / mid);
    polygon(&[polar(c, mid - w, t).into(), polar(c, mid + w, t).into(), polar(c, mid, t + ahead).into()])
}

/// Scales the path to fill the unit box.
fn fit(mut b: BezPath) -> BezPath {
    let r = b.bounding_box();
    if r.width() > 1e-9 && r.height() > 1e-9 {
        b.apply_affine(Affine::scale_non_uniform(1.0 / r.width(), 1.0 / r.height()) * Affine::translate((-r.x0, -r.y0)));
    }
    b
}

/// The closed contours of a path, one path each.
fn contours(p: &BezPath) -> Vec<BezPath> {
    let mut out: Vec<BezPath> = vec![];
    for el in p.elements() {
        if matches!(el, PathEl::MoveTo(_)) || out.is_empty() {
            out.push(BezPath::new());
        }
        out.last_mut().unwrap().push(*el);
    }
    out
}

/// Joins overlapping parts into one outline (no lines left inside where they meet), with the
/// same boolean engine as Objeto ▸ Combinar ▸ Añadir; holes are added afterwards.
fn union(parts: &[BezPath]) -> BezPath {
    let mut b = BezPath::new();
    if parts.len() >= 2 {
        // The engine works in page points: the unit box is scaled up so curves stay smooth.
        let s = Affine::scale(1000.0);
        let items: Vec<_> = parts
            .iter()
            .map(|p| {
                let mut q = p.clone();
                q.apply_affine(s);
                crate::booleans::flatten(&q)
            })
            .collect();
        for mut p in crate::booleans::run(crate::booleans::BoolOp::Add, &items) {
            p.apply_affine(s.inverse());
            for c in contours(&p) {
                add(&mut b, c, false);
            }
        }
    }
    if b.elements().is_empty() {
        for p in parts {
            add(&mut b, p.clone(), false);
        }
    }
    b
}

/// A thin closed sliver along a segment: drawn as a line by the outline, invisible in the fill
/// (the inner edges of the cube and the gem).
fn edge(b: &mut BezPath, a: (f64, f64), z: (f64, f64)) {
    b.move_to(a);
    b.line_to(z);
    b.close_path();
}

pub(crate) fn figure(k: ShapeKind, a: f64) -> BezPath {
    let mut b = BezPath::new();
    let c = (0.5, 0.5);
    match k {
        ShapeKind::RightTriangle => add(&mut b, polygon(&[(0.0, 0.0), (1.0, 1.0), (0.0, 1.0)]), false),
        ShapeKind::Parallelogram => {
            let t = (a / 100.0).clamp(0.0, 0.8);
            add(&mut b, polygon(&[(t, 0.0), (1.0, 0.0), (1.0 - t, 1.0), (0.0, 1.0)]), false);
        }
        ShapeKind::Semicircle => {
            let mut p = BezPath::new();
            p.move_to((0.0, 1.0));
            arc(&mut p, (0.5, 1.0), (0.5, 1.0), PI, PI);
            p.close_path();
            add(&mut b, p, false);
        }
        ShapeKind::QuarterCircle => {
            let mut p = BezPath::new();
            p.move_to((0.0, 1.0));
            p.line_to((0.0, 0.0));
            arc(&mut p, (0.0, 1.0), (1.0, 1.0), -FRAC_PI_2, FRAC_PI_2);
            p.close_path();
            add(&mut b, p, false);
        }
        ShapeKind::Segment => {
            let sweep = a.clamp(20.0, 340.0).to_radians();
            let t0 = -FRAC_PI_2 - sweep / 2.0;
            let mut p = BezPath::new();
            p.move_to(polar(c, 0.5, t0));
            arc(&mut p, c, (0.5, 0.5), t0, sweep);
            p.close_path();
            add(&mut b, p, false);
            b = fit(b);
        }
        ShapeKind::Arc => {
            let sweep = a.clamp(20.0, 350.0).to_radians();
            add(&mut b, ring_sector(c, 0.32, 0.5, -FRAC_PI_2 - sweep / 2.0, sweep), false);
            b = fit(b);
        }
        ShapeKind::Tear => {
            let mut p = BezPath::new();
            p.move_to((0.5, 0.0));
            p.curve_to((0.56, 0.16), (0.85, 0.4), (0.85, 0.65));
            arc(&mut p, (0.5, 0.65), (0.35, 0.35), 0.0, PI);
            p.curve_to((0.15, 0.4), (0.44, 0.16), (0.5, 0.0));
            p.close_path();
            add(&mut b, p, false);
            b = fit(b);
        }
        ShapeKind::Leaf => {
            // Two curves meeting in sharp points at both ends.
            let mut p = BezPath::new();
            p.move_to((0.5, 0.0));
            p.curve_to((0.92, 0.2), (0.96, 0.66), (0.5, 1.0));
            p.curve_to((0.04, 0.66), (0.08, 0.2), (0.5, 0.0));
            p.close_path();
            add(&mut b, p, false);
            b = fit(b);
        }
        ShapeKind::Frame => {
            let t = (a / 100.0).clamp(0.02, 0.45);
            add(&mut b, polygon(&[(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)]), false);
            add(&mut b, polygon(&[(t, t), (1.0 - t, t), (1.0 - t, 1.0 - t), (t, 1.0 - t)]), true);
        }
        ShapeKind::Corner => {
            let t = (a / 100.0).clamp(0.05, 0.95);
            add(&mut b, polygon(&[(0.0, 0.0), (t, 0.0), (t, 1.0 - t), (1.0, 1.0 - t), (1.0, 1.0), (0.0, 1.0)]), false);
        }
        ShapeKind::RoundCorner => {
            let t = (a / 100.0).clamp(0.05, 0.95);
            let mut p = BezPath::new();
            p.move_to((0.0, 0.0));
            arc(&mut p, (1.0, 0.0), (1.0, 1.0), PI, -FRAC_PI_2);
            p.line_to((1.0, 1.0 - t));
            arc(&mut p, (1.0, 0.0), (1.0 - t, 1.0 - t), FRAC_PI_2, FRAC_PI_2);
            p.close_path();
            add(&mut b, p, false);
        }
        ShapeKind::XMark => {
            let w = (a / 100.0).clamp(0.08, 0.6) / 2.0;
            let mut p = polygon(&[(0.5 - w, 0.0), (0.5 + w, 0.0), (0.5 + w, 0.5 - w), (1.0, 0.5 - w), (1.0, 0.5 + w), (0.5 + w, 0.5 + w), (0.5 + w, 1.0), (0.5 - w, 1.0), (0.5 - w, 0.5 + w), (0.0, 0.5 + w), (0.0, 0.5 - w), (0.5 - w, 0.5 - w)]);
            p.apply_affine(Affine::rotate_about(PI / 4.0, (0.5, 0.5)));
            add(&mut b, p, false);
            b = fit(b);
        }
        ShapeKind::Check => {
            add(&mut b, polygon(&[(0.0, 0.56), (0.16, 0.4), (0.38, 0.62), (0.84, 0.1), (1.0, 0.26), (0.38, 0.92)]), false);
            b = fit(b);
        }
        ShapeKind::Cylinder => {
            let mut p = BezPath::new();
            p.move_to((0.0, 0.15));
            p.line_to((0.0, 0.85));
            arc(&mut p, (0.5, 0.85), (0.5, 0.15), PI, -PI);
            p.line_to((1.0, 0.15));
            arc(&mut p, (0.5, 0.15), (0.5, 0.15), 0.0, -PI);
            p.close_path();
            add(&mut b, p, false);
            // The near rim of the top, as a line.
            let mut rim = BezPath::new();
            rim.move_to((0.0, 0.15));
            arc(&mut rim, (0.5, 0.15), (0.5, 0.15), PI, -PI);
            arc(&mut rim, (0.5, 0.15), (0.5, 0.15), 0.0, PI);
            rim.close_path();
            add(&mut b, rim, false);
        }
        ShapeKind::Cube => {
            add(&mut b, polygon(&[(0.5, 0.0), (1.0, 0.25), (1.0, 0.75), (0.5, 1.0), (0.0, 0.75), (0.0, 0.25)]), false);
            add(&mut b, polygon(&[(0.0, 0.25), (0.5, 0.0), (1.0, 0.25), (0.5, 0.5)]), false);
            edge(&mut b, (0.5, 0.5), (0.5, 1.0));
        }
        ShapeKind::DoubleStar => {
            let n = (a.round() as usize).clamp(3, 30);
            let mut pts = vec![];
            for i in 0..n * 2 {
                let t = -FRAC_PI_2 + i as f64 * PI / n as f64;
                let r = if i % 2 == 1 { 0.2 } else if (i / 2) % 2 == 0 { 0.5 } else { 0.36 };
                pts.push(polar(c, r, t).into());
            }
            add(&mut b, polygon(&pts), false);
        }
        ShapeKind::SquareStar => {
            let n = (a.round() as usize).clamp(3, 30);
            let step = TAU / n as f64;
            let w = step * 0.16;
            let mut pts = vec![];
            for i in 0..n {
                let t = -FRAC_PI_2 + i as f64 * step;
                pts.push(polar(c, 0.27, t - step / 2.0).into());
                pts.push(polar(c, 0.5, t - w).into());
                pts.push(polar(c, 0.5, t + w).into());
            }
            add(&mut b, polygon(&pts), false);
        }
        ShapeKind::Seal => {
            let n = (a.round() as usize).clamp(6, 40);
            let step = TAU / n as f64;
            let mut p = BezPath::new();
            p.move_to(polar(c, 0.43, -FRAC_PI_2));
            for i in 0..n {
                let t = -FRAC_PI_2 + i as f64 * step;
                p.curve_to(polar(c, 0.56, t + step * 0.25), polar(c, 0.56, t + step * 0.75), polar(c, 0.43, t + step));
            }
            p.close_path();
            add(&mut b, p, false);
            b = fit(b);
        }
        ShapeKind::Sun => {
            let n = (a.round() as usize).clamp(6, 36);
            add(&mut b, oval(Rect::new(0.27, 0.27, 0.73, 0.73)), false);
            let step = TAU / n as f64;
            for i in 0..n {
                let t = -FRAC_PI_2 + i as f64 * step;
                let w = step * 0.22;
                add(&mut b, polygon(&[polar(c, 0.3, t - w).into(), polar(c, 0.5, t).into(), polar(c, 0.3, t + w).into()]), false);
            }
        }
        ShapeKind::Flower => {
            // Round petals that overlap their neighbours: the outline is each petal's outer arc,
            // from where it meets the petal before to where it meets the next.
            let n = (a.round() as usize).clamp(3, 16);
            let step = TAU / n as f64;
            let s = (step / 2.0).sin();
            let pr = 0.625 * s / (1.0 + 1.25 * s);
            let d = 0.5 - pr;
            let centers: Vec<Point> = (0..n).map(|i| polar(c, d, -FRAC_PI_2 + i as f64 * step)).collect();
            // Where petals i and j meet, on the outside.
            let meet = |ci: Point, cj: Point| -> Point {
                let m = ci.midpoint(cj);
                let half = (cj - ci).hypot() / 2.0;
                let h = (pr * pr - half * half).max(0.0).sqrt();
                let along = (cj - ci) / (2.0 * half).max(1e-9);
                let normal = kurbo::Vec2::new(-along.y, along.x);
                let (p1, p2) = (m + normal * h, m - normal * h);
                if (p1 - Point::new(c.0, c.1)).hypot() > (p2 - Point::new(c.0, c.1)).hypot() {
                    p1
                } else {
                    p2
                }
            };
            let mut p = BezPath::new();
            for i in 0..n {
                let ci = centers[i];
                let (from, to) = (meet(ci, centers[(i + n - 1) % n]), meet(ci, centers[(i + 1) % n]));
                if i == 0 {
                    p.move_to(from);
                }
                let (a0, a1) = ((from - ci).atan2(), (to - ci).atan2());
                let mut sweep = (a1 - a0).rem_euclid(TAU);
                // The arc goes round the outside of the flower.
                let mid = a0 + sweep / 2.0;
                if (polar((ci.x, ci.y), pr, mid) - Point::new(c.0, c.1)).hypot() < d {
                    sweep -= TAU;
                }
                arc(&mut p, (ci.x, ci.y), (pr, pr), a0, sweep);
            }
            p.close_path();
            add(&mut b, p, false);
            b = fit(b);
        }
        ShapeKind::Gem => {
            add(&mut b, polygon(&[(0.25, 0.0), (0.75, 0.0), (1.0, 0.3), (0.5, 1.0), (0.0, 0.3)]), false);
            edge(&mut b, (0.0, 0.3), (1.0, 0.3));
            edge(&mut b, (0.25, 0.0), (0.38, 0.3));
            edge(&mut b, (0.75, 0.0), (0.62, 0.3));
            edge(&mut b, (0.38, 0.3), (0.5, 1.0));
            edge(&mut b, (0.62, 0.3), (0.5, 1.0));
        }
        ShapeKind::Chevron => {
            let p = (a / 100.0).clamp(0.1, 0.9) * 0.5;
            add(&mut b, polygon(&[(0.0, 0.0), (1.0 - p, 0.0), (1.0, 0.5), (1.0 - p, 1.0), (0.0, 1.0), (p, 0.5)]), false);
        }
        ShapeKind::HomePlate => {
            let p = (a / 100.0).clamp(0.05, 0.9);
            add(&mut b, polygon(&[(0.0, 0.0), (1.0 - p, 0.0), (1.0, 0.5), (1.0 - p, 1.0), (0.0, 1.0)]), false);
        }
        ShapeKind::QuadArrow => {
            let (s, h, l) = (0.08, 0.19, 0.2);
            add(
                &mut b,
                polygon(&[
                    (0.5, 0.0),
                    (0.5 + h, l),
                    (0.5 + s, l),
                    (0.5 + s, 0.5 - s),
                    (1.0 - l, 0.5 - s),
                    (1.0 - l, 0.5 - h),
                    (1.0, 0.5),
                    (1.0 - l, 0.5 + h),
                    (1.0 - l, 0.5 + s),
                    (0.5 + s, 0.5 + s),
                    (0.5 + s, 1.0 - l),
                    (0.5 + h, 1.0 - l),
                    (0.5, 1.0),
                    (0.5 - h, 1.0 - l),
                    (0.5 - s, 1.0 - l),
                    (0.5 - s, 0.5 + s),
                    (l, 0.5 + s),
                    (l, 0.5 + h),
                    (0.0, 0.5),
                    (l, 0.5 - h),
                    (l, 0.5 - s),
                    (0.5 - s, 0.5 - s),
                    (0.5 - s, l),
                    (0.5 - h, l),
                ]),
                false,
            );
        }
        ShapeKind::CurvedArrow => {
            let (cc, r0, r1) = ((0.5, 0.9), 0.32, 0.5);
            let (t0, sweep) = (PI, PI * 0.72);
            b = fit(union(&[ring_sector(cc, r0, r1, t0, sweep), ring_head(cc, r0, r1, t0 + sweep, 1.0)]));
        }
        ShapeKind::UTurnArrow => {
            let (cc, r0, r1) = ((0.5, 0.42), 0.18, 0.4);
            let m = (r0 + r1) / 2.0;
            b = fit(union(&[
                ring_sector(cc, r0, r1, PI, PI),
                polygon(&[(cc.0 - r1, cc.1 - 0.001), (cc.0 - r0, cc.1 - 0.001), (cc.0 - r0, 1.0), (cc.0 - r1, 1.0)]),
                polygon(&[(cc.0 + r0, cc.1 - 0.001), (cc.0 + r1, cc.1 - 0.001), (cc.0 + r1, 0.63), (cc.0 + r0, 0.63)]),
                polygon(&[(cc.0 + m - 0.2, 0.62), (cc.0 + m + 0.2, 0.62), (cc.0 + m, 0.95)]),
            ]));
        }
        ShapeKind::CircularArrow => {
            let (r0, r1) = (0.3, 0.46);
            let (t0, sweep) = (-FRAC_PI_2 + 0.5, TAU * 0.78);
            b = fit(union(&[ring_sector(c, r0, r1, t0, sweep), ring_head(c, r0, r1, t0 + sweep, 1.0)]));
        }
        ShapeKind::CalloutEllipse => {
            let tx = (a / 100.0).clamp(0.15, 0.85);
            b = union(&[oval(Rect::new(0.0, 0.0, 1.0, 0.8)), polygon(&[(tx - 0.08, 0.6), (tx + 0.1, 0.7), ((tx - 0.12).max(0.0), 1.0)])]);
        }
        ShapeKind::Bookmark => add(&mut b, polygon(&[(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.5, 0.74), (0.0, 1.0)]), false),
        ShapeKind::Tag => {
            add(&mut b, polygon(&[(0.0, 0.5), (0.28, 0.0), (1.0, 0.0), (1.0, 1.0), (0.28, 1.0)]), false);
            add(&mut b, oval(Rect::new(0.15, 0.42, 0.31, 0.58)), true);
        }
        ShapeKind::Shield => {
            let mut p = BezPath::new();
            p.move_to((0.0, 0.1));
            p.line_to((0.5, 0.0));
            p.line_to((1.0, 0.1));
            p.line_to((1.0, 0.45));
            p.curve_to((1.0, 0.75), (0.75, 0.92), (0.5, 1.0));
            p.curve_to((0.25, 0.92), (0.0, 0.75), (0.0, 0.45));
            p.close_path();
            add(&mut b, p, false);
        }
        ShapeKind::Flag => {
            let mut p = BezPath::new();
            p.move_to((0.06, 0.06));
            p.curve_to((0.38, -0.04), (0.66, 0.16), (1.0, 0.06));
            p.line_to((1.0, 0.58));
            p.curve_to((0.66, 0.68), (0.38, 0.48), (0.06, 0.58));
            p.close_path();
            b = fit(union(&[polygon(&[(0.0, 0.0), (0.07, 0.0), (0.07, 1.0), (0.0, 1.0)]), p]));
        }
        ShapeKind::Pin => {
            let mut p = BezPath::new();
            p.move_to((0.5, 1.0));
            p.curve_to((0.3, 0.75), (0.12, 0.6), (0.12, 0.38));
            arc(&mut p, (0.5, 0.38), (0.38, 0.38), PI, PI);
            p.curve_to((0.88, 0.6), (0.7, 0.75), (0.5, 1.0));
            p.close_path();
            add(&mut b, p, false);
            add(&mut b, oval(Rect::new(0.36, 0.24, 0.64, 0.52)), true);
            b = fit(b);
        }
        ShapeKind::House => add(&mut b, polygon(&[(0.5, 0.0), (1.0, 0.45), (0.88, 0.45), (0.88, 1.0), (0.58, 1.0), (0.58, 0.68), (0.42, 0.68), (0.42, 1.0), (0.12, 1.0), (0.12, 0.45), (0.0, 0.45)]), false),
        ShapeKind::Ribbon => {
            // The band in front, its two notched ends behind and lower.
            b = fit(union(&[
                polygon(&[(0.0, 0.32), (0.3, 0.32), (0.3, 0.85), (0.0, 0.85), (0.09, 0.585)]),
                polygon(&[(1.0, 0.32), (0.7, 0.32), (0.7, 0.85), (1.0, 0.85), (0.91, 0.585)]),
                polygon(&[(0.16, 0.12), (0.84, 0.12), (0.84, 0.66), (0.16, 0.66)]),
            ]));
        }
        ShapeKind::Cat => {
            b = union(&[oval(Rect::new(0.0, 0.22, 1.0, 1.0)), polygon(&[(0.06, 0.48), (0.12, 0.0), (0.42, 0.28)]), polygon(&[(0.94, 0.48), (0.88, 0.0), (0.58, 0.28)])]);
            add(&mut b, oval(Rect::new(0.26, 0.5, 0.4, 0.68)), true);
            add(&mut b, oval(Rect::new(0.6, 0.5, 0.74, 0.68)), true);
            add(&mut b, polygon(&[(0.45, 0.74), (0.55, 0.74), (0.5, 0.8)]), true);
        }
        _ => add(&mut b, polygon(&[(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)]), false),
    }
    b
}
