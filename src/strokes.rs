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
    let points = st.width_points();
    let area: Option<BezPath> = if points.is_some() || st.nib.is_some() {
        Some(variable_outline(local, st.width, points.as_deref(), st.nib))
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
/// at every point, the width following the control points along the line (eased between
/// them) and, for a nib, the direction of the line.
pub fn variable_outline(path: &BezPath, width: f64, profile: Option<&[WidthPoint]>, nib: Option<Nib>) -> BezPath {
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
        // With width points, straight stretches are sampled along their length too (a straight
        // line has only its two ends otherwise, and the points between would do nothing).
        let pts = if profile.is_some() {
            let total: f64 = pts.windows(2).map(|w| w[0].distance(w[1])).sum();
            let step = (total / 160.0).max(tol);
            let mut dense = vec![pts[0]];
            for w in pts.windows(2) {
                let n = (w[0].distance(w[1]) / step).ceil().max(1.0) as usize;
                for k in 1..=n {
                    dense.push(w[0].lerp(w[1], k as f64 / n as f64));
                }
            }
            dense
        } else {
            pts
        };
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
            let f = profile.map(|p| width_at(p, t)).unwrap_or(1.0);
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

/// The box an outline covers when drawn with `st` along `path` (local units): the path's own box
/// out to the outline's outer edge (half the width for a centred outline, all of it outside,
/// none inside), with the tips of mitred corners, square caps and arrowheads — what Affinity and
/// Illustrator show as the object's box.
pub fn stroke_bounds(path: &BezPath, st: &StrokeStyle) -> Rect {
    if path.elements().is_empty() {
        return Rect::ZERO;
    }
    let g = path.bounding_box();
    if !st.visible() {
        return g;
    }
    let closed = matches!(path.elements().last(), Some(PathEl::ClosePath));
    let points = st.width_points();
    let peak = points.as_ref().map(|p| p.iter().map(|w| w.w).fold(0.0f64, f64::max)).unwrap_or(1.0);
    let w = st.width * peak.max(0.0);
    let reach = if closed {
        match st.align {
            StrokeAlign::Inside => 0.0,
            StrokeAlign::Outside => w,
            StrokeAlign::Center => w / 2.0,
        }
    } else {
        w / 2.0
    };
    let mut b = g.inflate(reach, reach);
    if reach <= 0.0 {
        return b;
    }
    let (corners, ends) = joins(path);
    // A mitred corner reaches out to its tip (where the miter limit allows it).
    if st.join == Join::Miter && points.is_none() && st.nib.is_none() {
        for (v, din, dout) in &corners {
            let cos = (-*din).dot(*dout).clamp(-1.0, 1.0);
            let half = cos.acos() / 2.0;
            let bis = *din - *dout;
            if half.sin() < 1e-6 || bis.hypot() < 1e-9 {
                continue;
            }
            let ratio = 1.0 / half.sin();
            if ratio > st.miter.max(1.0) {
                continue;
            }
            b = b.union_pt(*v + bis.normalize() * reach * ratio);
        }
    }
    if !closed {
        for (tip, dir, start) in &ends {
            // Square caps stick out past the end by half the width.
            if st.cap == Cap::Square {
                let n = Vec2::new(-dir.y, dir.x);
                for s in [-1.0, 1.0] {
                    b = b.union_pt(*tip + *dir * reach + n * reach * s);
                }
            }
            let kind = if *start { st.start_arrow } else { st.end_arrow };
            if kind != ArrowHead::None {
                b = b.union(arrow_head(kind, *tip, *dir, st.width).bounding_box());
            }
        }
    }
    b
}

/// The corners of a path (point, the direction coming in, the direction going out) and the ends
/// of its open parts (point, the direction pointing out of the line, whether it's a start).
fn joins(path: &BezPath) -> (Vec<(Point, Vec2, Vec2)>, Vec<(Point, Vec2, bool)>) {
    let unit = |v: Vec2| if v.hypot() > 1e-9 { Some(v.normalize()) } else { None };
    let mut corners = vec![];
    let mut ends = vec![];
    // Each segment of the current part: its start, end, and the directions at both.
    let mut segs: Vec<(Point, Point, Vec2, Vec2)> = vec![];
    let mut start = Point::ZERO;
    let mut cur = Point::ZERO;
    let flush = |segs: &mut Vec<(Point, Point, Vec2, Vec2)>, closed: bool, corners: &mut Vec<(Point, Vec2, Vec2)>, ends: &mut Vec<(Point, Vec2, bool)>| {
        for w in segs.windows(2) {
            corners.push((w[0].1, w[0].3, w[1].2));
        }
        if let (Some(f), Some(l)) = (segs.first().copied(), segs.last().copied()) {
            if closed {
                corners.push((f.0, l.3, f.2));
            } else {
                ends.push((f.0, -f.2, true));
                ends.push((l.1, l.3, false));
            }
        }
        segs.clear();
    };
    for el in path.elements() {
        match *el {
            PathEl::MoveTo(p) => {
                flush(&mut segs, false, &mut corners, &mut ends);
                start = p;
                cur = p;
            }
            PathEl::LineTo(p) => {
                if let Some(d) = unit(p - cur) {
                    segs.push((cur, p, d, d));
                }
                cur = p;
            }
            PathEl::QuadTo(c, p) => {
                let a = unit(c - cur).or(unit(p - cur));
                let z = unit(p - c).or(unit(p - cur));
                if let (Some(a), Some(z)) = (a, z) {
                    segs.push((cur, p, a, z));
                }
                cur = p;
            }
            PathEl::CurveTo(c1, c2, p) => {
                let a = unit(c1 - cur).or(unit(c2 - cur)).or(unit(p - cur));
                let z = unit(p - c2).or(unit(p - c1)).or(unit(p - cur));
                if let (Some(a), Some(z)) = (a, z) {
                    segs.push((cur, p, a, z));
                }
                cur = p;
            }
            PathEl::ClosePath => {
                if let Some(d) = unit(start - cur) {
                    segs.push((cur, start, d, d));
                }
                flush(&mut segs, true, &mut corners, &mut ends);
                cur = start;
            }
        }
    }
    flush(&mut segs, false, &mut corners, &mut ends);
    (corners, ends)
}
