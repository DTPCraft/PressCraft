//! Outlines: inside, centred on or outside a shape; variable-width and calligraphic pens drawn as
//! filled outlines; arrowheads at the ends of open paths. Every outline is turned into an area
//! and filled, so any fill (gradients, patterns, textures) works on lines too.

use crate::model::*;
use crate::render::{skia_stroke, skia_xf, to_skia_path};
use kurbo::{Affine, BezPath, PathEl, Point, Rect, Shape as _, Vec2};
use tiny_skia::{FillRule, Mask, Pixmap};

/// Draws `st` along `local` (the shape's path in its own units; `closed` shapes can have their
/// outline inside or outside), `a` mapping local units to target pixels.
pub fn draw(target: &mut Pixmap, local: &BezPath, st: &StrokeStyle, bbox: Rect, a: Affine, clip: Option<&Mask>, closed: bool) {
    if !st.visible() || local.elements().is_empty() {
        return;
    }
    let scale = a.determinant().abs().sqrt().max(1e-6) as f32;
    let area: Option<BezPath> = if st.profile.is_some() || st.nib.is_some() {
        Some(variable_outline(local, st.width, st.profile, st.nib))
    } else {
        let Some(sp) = to_skia_path(local) else { return };
        let mut stroke = skia_stroke(st);
        if closed && st.align != StrokeAlign::Center {
            stroke.width *= 2.0;
        }
        sp.stroke(&stroke, scale).map(|p| skia_to_bez(&p))
    };
    let Some(area) = area else { return };
    let Some(area_sp) = to_skia_path(&area) else { return };
    // Inside: keep what falls in the shape; outside: what falls out of it.
    let own_clip: Option<Mask> = if closed && st.align != StrokeAlign::Center {
        to_skia_path(local).and_then(|sp| {
            let mut m = Mask::new(target.width(), target.height())?;
            m.fill_path(&sp, FillRule::EvenOdd, true, skia_xf(a));
            if st.align == StrokeAlign::Outside {
                for v in m.data_mut() {
                    *v = 255 - *v;
                }
            }
            if let Some(c) = clip {
                for (v, c) in m.data_mut().iter_mut().zip(c.data()) {
                    *v = ((*v as u32 * *c as u32) / 255) as u8;
                }
            }
            Some(m)
        })
    } else {
        None
    };
    let use_clip = own_clip.as_ref().or(clip);
    let paint_box = area.bounding_box().union(bbox);
    crate::paints::fill_path_rule(target, &area_sp, &area, &st.paint, paint_box, a, use_clip, FillRule::Winding);
    if !closed {
        for (start, kind) in [(true, st.start_arrow), (false, st.end_arrow)] {
            if kind == ArrowHead::None {
                continue;
            }
            if let Some((tip, dir)) = end_of(local, start) {
                let head = arrow_head(kind, tip, dir, st.width);
                if let Some(sp) = to_skia_path(&head) {
                    crate::paints::fill_path_rule(target, &sp, &head, &st.paint, head.bounding_box(), a, clip, FillRule::Winding);
                }
            }
        }
    }
}

/// tiny-skia's path as curves.
pub fn skia_to_bez(p: &tiny_skia::Path) -> BezPath {
    use tiny_skia::PathSegment as S;
    let mut b = BezPath::new();
    let pt = |p: tiny_skia::Point| Point::new(p.x as f64, p.y as f64);
    for s in p.segments() {
        match s {
            S::MoveTo(p) => b.move_to(pt(p)),
            S::LineTo(p) => b.line_to(pt(p)),
            S::QuadTo(c, p) => b.quad_to(pt(c), pt(p)),
            S::CubicTo(c1, c2, p) => b.curve_to(pt(c1), pt(c2), pt(p)),
            S::Close => b.close_path(),
        }
    }
    b
}

/// The end of an open path (its first or last point) and the direction it points in there.
pub fn end_of(path: &BezPath, start: bool) -> Option<(Point, Vec2)> {
    let els = path.elements();
    if start {
        let p0 = match els.first()? {
            PathEl::MoveTo(p) => *p,
            _ => return None,
        };
        let next = match els.get(1)? {
            PathEl::LineTo(p) => *p,
            PathEl::QuadTo(c, p) => if c.distance(p0) > 1e-6 { *c } else { *p },
            PathEl::CurveTo(c, _, p) => if c.distance(p0) > 1e-6 { *c } else { *p },
            _ => return None,
        };
        let d = p0 - next;
        (d.hypot() > 1e-9).then(|| (p0, d.normalize()))
    } else {
        let mut prev = Point::ZERO;
        let mut last: Option<(Point, Point)> = None;
        for el in els {
            match *el {
                PathEl::MoveTo(p) => prev = p,
                PathEl::LineTo(p) => {
                    last = Some((prev, p));
                    prev = p;
                }
                PathEl::QuadTo(c, p) => {
                    last = Some((if c.distance(p) > 1e-6 { c } else { prev }, p));
                    prev = p;
                }
                PathEl::CurveTo(_, c2, p) => {
                    last = Some((if c2.distance(p) > 1e-6 { c2 } else { prev }, p));
                    prev = p;
                }
                PathEl::ClosePath => {}
            }
        }
        let (from, tip) = last?;
        let d = tip - from;
        (d.hypot() > 1e-9).then(|| (tip, d.normalize()))
    }
}

/// An arrowhead with its tip at `tip`, pointing along `dir`, sized for a line `w` wide.
pub fn arrow_head(kind: ArrowHead, tip: Point, dir: Vec2, w: f64) -> BezPath {
    let len = (w * 4.0).max(5.0);
    let half = (w * 2.2).max(3.0);
    let ang = dir.y.atan2(dir.x);
    let m = Affine::translate(tip.to_vec2()) * Affine::rotate(ang);
    let mut b = BezPath::new();
    match kind {
        ArrowHead::None => {}
        ArrowHead::Triangle => {
            b.move_to((0.0, 0.0));
            b.line_to((-len, -half));
            b.line_to((-len * 0.8, 0.0));
            b.line_to((-len, half));
            b.close_path();
        }
        ArrowHead::Open => {
            let t = (w * 0.9).max(0.8);
            b.move_to((0.0, 0.0));
            b.line_to((-len, -half));
            b.line_to((-len + t, -half - t * 0.2));
            b.line_to((t * 0.4, 0.0));
            b.line_to((-len + t, half + t * 0.2));
            b.line_to((-len, half));
            b.close_path();
        }
        ArrowHead::Circle => {
            let r = half * 0.75;
            for el in kurbo::Shape::path_elements(&kurbo::Circle::new((-r, 0.0), r), 0.05) {
                b.push(el);
            }
        }
        ArrowHead::Square => {
            let s = half * 0.75;
            for el in kurbo::Shape::path_elements(&Rect::new(-2.0 * s, -s, 0.0, s), 0.05) {
                b.push(el);
            }
        }
        ArrowHead::Diamond => {
            b.move_to((0.0, 0.0));
            b.line_to((-len * 0.6, -half * 0.8));
            b.line_to((-len * 1.2, 0.0));
            b.line_to((-len * 0.6, half * 0.8));
            b.close_path();
        }
        ArrowHead::Bar => {
            let t = (w * 0.8).max(0.8);
            for el in kurbo::Shape::path_elements(&Rect::new(-t, -half, t, half), 0.05) {
                b.push(el);
            }
        }
    }
    b.apply_affine(m);
    b
}

/// The area a variable-width or calligraphic line covers: its sides offset by half the width
/// at every point, the width following the profile (start, middle, end) and, for a nib, the
/// direction of the line.
pub fn variable_outline(path: &BezPath, width: f64, profile: Option<[f64; 3]>, nib: Option<Nib>) -> BezPath {
    let tol = (width * 0.05).clamp(0.05, 0.5);
    let mut subs: Vec<(Vec<Point>, bool)> = vec![];
    kurbo::flatten(path.elements().iter().copied(), tol, |el| match el {
        PathEl::MoveTo(p) => subs.push((vec![p], false)),
        PathEl::LineTo(p) => {
            if let Some((s, _)) = subs.last_mut() {
                if s.last().map(|q| q.distance(p) > 1e-6).unwrap_or(true) {
                    s.push(p);
                }
            }
        }
        PathEl::ClosePath => {
            if let Some((s, c)) = subs.last_mut() {
                *c = true;
                if let Some(f) = s.first().copied() {
                    s.push(f);
                }
            }
        }
        _ => {}
    });
    let mut out = BezPath::new();
    for (pts, _closed) in subs {
        if pts.len() < 2 {
            continue;
        }
        let mut acc = vec![0.0];
        for i in 1..pts.len() {
            acc.push(acc[i - 1] + pts[i].distance(pts[i - 1]));
        }
        let total = acc.last().copied().unwrap_or(1.0).max(1e-9);
        let (mut left, mut right) = (vec![], vec![]);
        for i in 0..pts.len() {
            let (a, b) = (pts[i.saturating_sub(1)], pts[(i + 1).min(pts.len() - 1)]);
            let d = b - a;
            let d = if d.hypot() < 1e-9 { Vec2::new(1.0, 0.0) } else { d.normalize() };
            let n = Vec2::new(-d.y, d.x);
            let t = acc[i] / total;
            let f = match profile {
                Some([s, m, e]) => {
                    if t < 0.5 {
                        s + (m - s) * t * 2.0
                    } else {
                        m + (e - m) * (t - 0.5) * 2.0
                    }
                }
                None => 1.0,
            };
            let mut w = width * f.max(0.0);
            if let Some(nb) = nib {
                let rel = d.y.atan2(d.x) - nb.angle.to_radians();
                w *= nb.thin.clamp(0.02, 1.0) + (1.0 - nb.thin.clamp(0.02, 1.0)) * rel.sin().abs();
            }
            left.push(pts[i] + n * (w / 2.0));
            right.push(pts[i] - n * (w / 2.0));
        }
        out.move_to(left[0]);
        for p in &left[1..] {
            out.line_to(*p);
        }
        for p in right.iter().rev() {
            out.line_to(*p);
        }
        out.close_path();
    }
    out
}
