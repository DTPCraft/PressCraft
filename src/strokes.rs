//! Outlines: inside, centred on or outside a shape; variable-width and calligraphic pens drawn as
//! filled outlines; arrowheads at the ends of open paths. Every outline is turned into an area
//! and filled, so any fill (gradients, patterns, textures) works on lines too.

use crate::model::*;
use crate::render::{skia_stroke, skia_xf, to_skia_path};
use kurbo::{Affine, BezPath, PathEl, Point, Rect, Shape as _, Vec2};
use tiny_skia::{FillRule, Mask, Pixmap};

/// Draws `st` along `local` (the shape's path in its own units; `closed` shapes can have their
/// outline inside or outside), `a` mapping local units to target pixels: the line (or motifs
/// along it), then its arrowheads and markers.
pub fn draw(target: &mut Pixmap, local: &BezPath, st: &StrokeStyle, bbox: Rect, a: Affine, clip: Option<&Mask>, closed: bool) {
    if !st.visible() || local.elements().is_empty() {
        return;
    }
    // Several lines side by side (a plain stroke's; motifs and brushes draw their own way).
    if !st.lines.is_empty() && st.motif.is_none() {
        for (path, sub) in multi_lines(local, st, closed) {
            draw_line(target, &path, &sub, bbox, a, clip, closed);
        }
        draw_markers(target, local, st, a, clip, closed);
        return;
    }
    match &st.motif {
        Some(m) => {
            if m.keep_line {
                draw_line(target, local, st, bbox, a, clip, closed);
            }
            draw_motifs(target, local, st, m, a, clip);
        }
        None => draw_line(target, local, st, bbox, a, clip, closed),
    }
    draw_markers(target, local, st, a, clip, closed);
}

/// The area a line covers, in its own units: variable-width, calligraphic and rough lines as
/// outlines (cut into their dashes first), plain ones by the stroker (which dashes them itself).
pub fn stroke_area(local: &BezPath, st: &StrokeStyle, scale: f32, closed: bool) -> Option<BezPath> {
    // A line drawn as a pattern (waves, saw teeth, diamonds, bars...).
    if st.pattern != LinePattern::None {
        return pattern_area_h(local, st.pattern, st.width, st.spacing, if st.pattern_height > 0.0 { st.pattern_height } else { 1.0 }, st.cap, scale);
    }
    let points = st.width_points();
    if points.is_some() || st.nib.is_some() || st.rough > 0.0 {
        let pieces = if st.dash.len() >= 2 { dash_pieces(local, &st.dash_spaced(), st.width) } else { vec![(local.clone(), 0.0, 1.0)] };
        let mut out = BezPath::new();
        for (i, (piece, t0, t1)) in pieces.iter().enumerate() {
            let pts = points.as_deref().map(|p| remap_widths(p, *t0, *t1));
            let mut o = variable_outline(piece, st.width, pts.as_deref(), st.nib);
            if st.rough > 0.0 {
                o = roughen(&o, st.width * st.rough.clamp(0.0, 2.0) * 0.32, 17 + i as u32);
            }
            for el in o.elements() {
                out.push(*el);
            }
        }
        return Some(out);
    }
    let sp = to_skia_path(local)?;
    let mut stroke = skia_stroke(st);
    if closed && st.align != StrokeAlign::Center {
        stroke.width *= 2.0;
    }
    // tiny-skia's stroker leaves the dash pattern out (only its painter applies it): the path is
    // cut into its dashes first.
    let sp = match stroke.dash.take() {
        Some(d) => sp.dash(&d, scale)?,
        None => sp,
    };
    sp.stroke(&stroke, scale).map(|p| skia_to_bez(&p))
}

/// The line itself: its area, filled with its paint (inside or outside a closed shape).
fn draw_line(target: &mut Pixmap, local: &BezPath, st: &StrokeStyle, bbox: Rect, a: Affine, clip: Option<&Mask>, closed: bool) {
    let scale = a.determinant().abs().sqrt().max(1e-6) as f32;
    let Some(area) = stroke_area(local, st, scale, closed) else { return };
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
}

/// The lines of a stroke of several lines, each as its own centred line: the outline moved across
/// to where that line runs (the lines from the inside out, together inside, on or outside a closed
/// outline as the stroke says; centred on an open one) and the line's own style.
pub fn multi_lines(local: &BezPath, st: &StrokeStyle, closed: bool) -> Vec<(BezPath, StrokeStyle)> {
    let lines = st.all_lines();
    let total = st.band_width();
    // Positions out from the outline (positive: outwards). An open line's band is centred on
    // it; a closed shape's first line sits as the stroke says and the others go inwards.
    let w0 = lines.first().map(|l| l.1).unwrap_or(0.0);
    let outer0 = if !closed {
        total / 2.0
    } else {
        match st.align {
            StrokeAlign::Center => w0 / 2.0,
            StrokeAlign::Inside => 0.0,
            StrokeAlign::Outside => w0,
        }
    };
    // Which way is out: the side away from the largest loop's inside.
    let subs = flat_subpaths(local);
    let mut sign = 1.0;
    if closed {
        let biggest = subs.iter().map(|(p, _)| signed_area(p)).max_by(|a, b| a.abs().total_cmp(&b.abs())).unwrap_or(0.0);
        sign = if biggest > 0.0 { -1.0 } else { 1.0 };
    }
    let mut out = vec![];
    let mut outer = outer0;
    for (paint, w, dash, gap) in lines {
        let centre = outer - w / 2.0;
        outer -= w + gap;
        if w <= 0.0 || paint.is_none() {
            continue;
        }
        let mut path = BezPath::new();
        for (pts, cl) in &subs {
            let moved = offset_polyline(pts, *cl, centre * sign);
            for (i, p) in moved.iter().enumerate() {
                if i == 0 {
                    path.move_to(*p);
                } else {
                    path.line_to(*p);
                }
            }
            if *cl {
                path.close_path();
            }
        }
        let sub = StrokeStyle { paint, width: w, dash, cap: st.cap, join: st.join, miter: st.miter, align: StrokeAlign::Center, ..StrokeStyle::default() };
        out.push((path, sub));
    }
    out
}

/// A path flattened into its sub-paths' points (and whether each is closed).
pub(crate) fn flat_subpaths(path: &BezPath) -> Vec<(Vec<Point>, bool)> {
    let mut subs: Vec<(Vec<Point>, bool)> = vec![];
    kurbo::flatten(path.elements().iter().copied(), 0.05, |el| match el {
        PathEl::MoveTo(p) => subs.push((vec![p], false)),
        PathEl::LineTo(p) => {
            if let Some((s, _)) = subs.last_mut() {
                if s.last().is_none_or(|q| q.distance(p) > 1e-6) {
                    s.push(p);
                }
            }
        }
        PathEl::ClosePath => {
            if let Some((s, c)) = subs.last_mut() {
                *c = true;
                if s.len() > 1 && s.first().zip(s.last()).is_some_and(|(a, b)| a.distance(*b) < 1e-6) {
                    s.pop();
                }
            }
        }
        _ => {}
    });
    subs.retain(|(s, _)| s.len() >= 2);
    subs
}

/// Walks a flattened line by length: the point and the way it goes at a distance along it.
struct Walk {
    pts: Vec<Point>,
    at: Vec<f64>,
}

impl Walk {
    fn new(mut pts: Vec<Point>, closed: bool) -> Walk {
        if closed {
            if let Some(f) = pts.first().copied() {
                pts.push(f);
            }
        }
        let mut at = vec![0.0];
        for w in pts.windows(2) {
            let l = at.last().copied().unwrap_or(0.0) + w[0].distance(w[1]);
            at.push(l);
        }
        Walk { pts, at }
    }
    fn len(&self) -> f64 {
        self.at.last().copied().unwrap_or(0.0)
    }
    fn at(&self, s: f64) -> (Point, Vec2) {
        let s = s.clamp(0.0, self.len());
        let i = self.at.partition_point(|v| *v < s).clamp(1, self.pts.len().saturating_sub(1).max(1));
        let (a, b) = (self.pts[i - 1], self.pts[i.min(self.pts.len() - 1)]);
        let seg = (self.at[i.min(self.at.len() - 1)] - self.at[i - 1]).max(1e-9);
        let t = ((s - self.at[i - 1]) / seg).clamp(0.0, 1.0);
        let d = b - a;
        let dir = if d.hypot() > 1e-9 { d / d.hypot() } else { Vec2::new(1.0, 0.0) };
        (a.lerp(b, t), dir)
    }
}

/// The area of a line drawn as a pattern along `local` (its height as designed).
pub fn pattern_area(local: &BezPath, pat: LinePattern, w: f64, spacing: f64, cap: Cap, scale: f32) -> Option<BezPath> {
    pattern_area_h(local, pat, w, spacing, 1.0, cap, scale)
}

/// The stretches of a flattened line between its corners (where it turns more than 25°): each
/// is laid out on its own with whole repeats, so every corner falls where the pattern crosses
/// the line and all corners look the same. A closed line with no corner is one stretch.
fn stretches(pts: &[Point], closed: bool) -> Vec<Vec<Point>> {
    let n = pts.len();
    if n < 2 {
        return vec![];
    }
    let turn = |i: usize| -> bool {
        let (p, v, q) = (pts[(i + n - 1) % n], pts[i], pts[(i + 1) % n]);
        let (a, b) = (v - p, q - v);
        if a.hypot() < 1e-9 || b.hypot() < 1e-9 {
            return false;
        }
        let cos = (a.dot(b) / (a.hypot() * b.hypot())).clamp(-1.0, 1.0);
        cos.acos() > 25f64.to_radians()
    };
    let corners: Vec<usize> = if closed { (0..n).filter(|i| turn(*i)).collect() } else { (1..n - 1).filter(|i| turn(*i)).collect() };
    if corners.is_empty() {
        let mut v = pts.to_vec();
        if closed {
            v.push(pts[0]);
        }
        return vec![v];
    }
    let mut out = vec![];
    if closed {
        for k in 0..corners.len() {
            let (s, e) = (corners[k], corners[(k + 1) % corners.len()]);
            let mut run = vec![];
            let mut i = s;
            loop {
                run.push(pts[i]);
                if i == e && run.len() > 1 {
                    break;
                }
                i = (i + 1) % n;
                if run.len() > n + 1 {
                    break;
                }
            }
            out.push(run);
        }
    } else {
        let mut start = 0;
        for c in corners.into_iter().chain([n - 1]) {
            out.push(pts[start..=c].to_vec());
            start = c;
        }
    }
    out
}

/// The area of a line drawn as a pattern along `local`: waves, zigzag, saw and scallops as lines
/// `w` thick swinging across the path; diamonds filled; slanted bars across it. `spacing`
/// stretches the repeat and `height` how far it swings. Each stretch between corners holds whole
/// repeats that start and end on the line, so all corners are alike. Lengths are in line widths
/// so the pattern grows with the line.
pub fn pattern_area_h(local: &BezPath, pat: LinePattern, w: f64, spacing: f64, height: f64, cap: Cap, scale: f32) -> Option<BezPath> {
    let w = w.max(0.05);
    let k = if spacing.is_finite() { spacing.clamp(0.1, 10.0) } else { 1.0 };
    let hk = if height.is_finite() { height.clamp(0.05, 10.0) } else { 1.0 };
    let amp = w * 2.5 * hk;
    let mut lines = BezPath::new();
    let mut shapes = BezPath::new();
    for (pts, closed) in flat_subpaths(local) {
        let mut first_run = true;
        for run in stretches(&pts, closed) {
            let walk = Walk::new(run, false);
            let len = walk.len();
            if len <= 1e-6 {
                continue;
            }
            let side = |s: f64, off: f64| {
                let (p, d) = walk.at(s);
                p + Vec2::new(-d.y, d.x) * off
            };
            // Whole repeats along the stretch.
            let fit = |period: f64| {
                let n = (len / period).round().max(1.0);
                (n as usize, len / n)
            };
            // The stretches of a line join at their corners (where the pattern is on the line).
            let mut put = |q: Point, start: bool| {
                if start && first_run {
                    lines.move_to(q);
                } else if start {
                    lines.line_to(q);
                } else {
                    lines.line_to(q);
                }
            };
            match pat {
                LinePattern::None => {}
                LinePattern::Wave => {
                    let (n, period) = fit(w * 10.0 * k);
                    let steps = (n * 24).min(20_000);
                    for i in 0..=steps {
                        let s = len * i as f64 / steps as f64;
                        put(side(s, amp * (std::f64::consts::TAU * s / period).sin()), i == 0);
                    }
                }
                LinePattern::Zigzag => {
                    // From the line up, down across it and back: each half repeat a peak.
                    let (n, period) = fit(w * 8.0 * k);
                    put(side(0.0, 0.0), true);
                    for i in 0..(n * 2).min(20_000) {
                        let s = (i as f64 + 0.5) * period / 2.0;
                        put(side(s, if i % 2 == 0 { -amp * 0.5 } else { amp * 0.5 }), false);
                    }
                    put(side(len, 0.0), false);
                }
                LinePattern::Saw => {
                    // Teeth rising through the line, the corners halfway up one.
                    let (n, period) = fit(w * 8.0 * k);
                    put(side(0.0, 0.0), true);
                    for i in 0..n.min(10_000) {
                        let s0 = i as f64 * period;
                        let mid = s0 + period / 2.0;
                        put(side(mid, amp * 0.5), false);
                        put(side(mid, -amp * 0.5), false);
                        put(side((s0 + period).min(len), 0.0), false);
                    }
                }
                LinePattern::Scallops => {
                    let (n, period) = fit(w * 8.0 * k);
                    for i in 0..n.min(10_000) {
                        let s0 = i as f64 * period;
                        for j in 0..=12 {
                            let u = j as f64 / 12.0;
                            put(side(s0 + u * period, -amp * 0.8 * (std::f64::consts::PI * u).sin()), i == 0 && j == 0);
                        }
                    }
                }
                LinePattern::Diamonds => {
                    let (n, period) = fit(w * (4.0 + 1.6 * k));
                    let (half_l, half_h) = (w * 2.0, w * 1.4 * hk);
                    for i in 0..n.min(20_000) {
                        let s = (i as f64 + 0.5) * period;
                        let (c, d) = walk.at(s);
                        let nrm = Vec2::new(-d.y, d.x);
                        shapes.move_to(c - d * half_l);
                        shapes.line_to(c + nrm * half_h);
                        shapes.line_to(c + d * half_l);
                        shapes.line_to(c - nrm * half_h);
                        shapes.close_path();
                    }
                }
                LinePattern::SlashRight | LinePattern::SlashLeft => {
                    let (n, period) = fit(w * 3.5 * k);
                    let lean = if pat == LinePattern::SlashRight { 1.0 } else { -1.0 };
                    for i in 0..n.min(20_000) {
                        let s = (i as f64 + 0.5) * period;
                        let (c, d) = walk.at(s);
                        let nrm = Vec2::new(-d.y, d.x);
                        // «/»: from below-behind to above-ahead (page y points down).
                        lines.move_to(c - d * (w * 1.2 * lean) + nrm * amp);
                        lines.line_to(c + d * (w * 1.2 * lean) - nrm * amp);
                    }
                }
            }
            first_run = false;
        }
        // A closed line's pattern closes on itself.
        if closed && matches!(pat, LinePattern::Wave | LinePattern::Zigzag | LinePattern::Saw | LinePattern::Scallops) && !lines.elements().is_empty() {
            lines.close_path();
        }
    }
    let mut out = BezPath::new();
    if !lines.elements().is_empty() {
        let sp = to_skia_path(&lines)?;
        let round = cap == Cap::Round || matches!(pat, LinePattern::Wave | LinePattern::Scallops);
        let stroke = tiny_skia::Stroke {
            width: w as f32,
            line_cap: if round { tiny_skia::LineCap::Round } else { tiny_skia::LineCap::Butt },
            line_join: if pat == LinePattern::Zigzag || pat == LinePattern::Saw { tiny_skia::LineJoin::Miter } else { tiny_skia::LineJoin::Round },
            miter_limit: 8.0,
            dash: None,
        };
        if let Some(p) = sp.stroke(&stroke, scale.max(0.01)) {
            out.extend(skia_to_bez(&p));
        }
    }
    out.extend(shapes);
    (!out.elements().is_empty()).then_some(out)
}

pub(crate) fn signed_area(pts: &[Point]) -> f64 {
    let n = pts.len();
    (0..n).map(|i| pts[i].x * pts[(i + 1) % n].y - pts[(i + 1) % n].x * pts[i].y).sum::<f64>() / 2.0
}

/// Points moved `d` along the right of their way (mitred at the corners, up to four times).
pub(crate) fn offset_polyline(pts: &[Point], closed: bool, d: f64) -> Vec<Point> {
    let n = pts.len();
    if d.abs() < 1e-9 || n < 2 {
        return pts.to_vec();
    }
    let seg_normal = |i: usize| -> Vec2 {
        let (a, b) = (pts[i % n], pts[(i + 1) % n]);
        let t = b - a;
        let len = t.hypot();
        if len < 1e-12 {
            Vec2::ZERO
        } else {
            Vec2::new(-t.y / len, t.x / len)
        }
    };
    (0..n)
        .map(|i| {
            let (np, nn) = if closed {
                (seg_normal((i + n - 1) % n), seg_normal(i))
            } else {
                (seg_normal(if i == 0 { 0 } else { i - 1 }), seg_normal(if i + 1 < n { i } else { n - 2 }))
            };
            let m = np + nn;
            let ml = m.hypot();
            let dir = if ml < 1e-9 { nn } else { m / ml };
            let cos = dir.dot(nn).max(0.25);
            pts[i] + dir * (d / cos)
        })
        .collect()
}

/// The arrowheads at the ends (built-in or the line's own markers) and the markers on the nodes
/// between them, in the line's paint.
fn draw_markers(target: &mut Pixmap, local: &BezPath, st: &StrokeStyle, a: Affine, clip: Option<&Mask>, closed: bool) {
    for (head, _) in marker_shapes(local, st, closed) {
        if let Some(sp) = to_skia_path(&head) {
            crate::paints::fill_path_rule(target, &sp, &head, &st.paint, head.bounding_box(), a, clip, FillRule::Winding);
        }
    }
}

/// Every arrowhead and marker of a line as areas in its own units (also for the outline's box
/// and for exporting): the shape, and whether it is a marker on a node between the ends.
pub fn marker_shapes(local: &BezPath, st: &StrokeStyle, closed: bool) -> Vec<(BezPath, bool)> {
    let mut out = vec![];
    let w = st.width;
    let place = |m: &Marker, tip: Point, dir: Vec2| -> BezPath {
        let mut b = m.path.to_bez();
        b.apply_affine(m.transform(tip, dir, w));
        if m.outline {
            // A line marker: its outline as a band as wide as half the line.
            let thin = StrokeStyle { width: (w * 0.5).max(0.3), cap: Cap::Round, join: Join::Round, ..Default::default() };
            if let Some(sp) = to_skia_path(&b) {
                if let Some(p) = sp.stroke(&skia_stroke(&thin), 1.0) {
                    return skia_to_bez(&p);
                }
            }
        }
        b
    };
    if !closed {
        for (start, kind, own) in [(true, st.start_arrow, &st.start_marker), (false, st.end_arrow, &st.end_marker)] {
            let Some((tip, dir)) = end_of(local, start) else { continue };
            match own {
                Some(m) => out.push((place(m, tip, dir), false)),
                None if kind != ArrowHead::None => out.push((arrow_head(kind, tip, dir, w), false)),
                None => {}
            }
        }
    }
    if let Some(m) = &st.mid_marker {
        for (p, dir) in inner_nodes(local, closed) {
            out.push((place(m, p, dir), true));
        }
    }
    out
}

/// The nodes between a path's ends (every node of a closed one), each with the direction the
/// path runs through it (the mean of the ways in and out).
pub fn inner_nodes(path: &BezPath, closed: bool) -> Vec<(Point, Vec2)> {
    let mut out = vec![];
    let mut sub: Vec<(Point, Vec2, Vec2)> = vec![];
    let mut start = Point::ZERO;
    let mut cur = Point::ZERO;
    let flush = |sub: &mut Vec<(Point, Vec2, Vec2)>, was_closed: bool, out: &mut Vec<(Point, Vec2)>| {
        let n = sub.len();
        if n == 0 {
            return;
        }
        for i in 0..n {
            let (p, din, dout) = sub[i];
            let is_end = i == 0 || i == n - 1;
            if is_end && !(was_closed && closed) {
                continue;
            }
            // A closed path's first node also takes the way in from its last segment.
            let din = if i == 0 { sub[n - 1].1 } else { din };
            let d = din + dout;
            let d = if d.hypot() > 1e-9 { d.normalize() } else { dout };
            out.push((p, d));
        }
        sub.clear();
    };
    let dir = |a: Point, b: Point| {
        let d = b - a;
        if d.hypot() > 1e-9 {
            d.normalize()
        } else {
            Vec2::ZERO
        }
    };
    let mut last_closed = false;
    for el in path.elements() {
        match *el {
            PathEl::MoveTo(p) => {
                flush(&mut sub, last_closed, &mut out);
                last_closed = false;
                start = p;
                cur = p;
                sub.push((p, Vec2::ZERO, Vec2::ZERO));
            }
            PathEl::LineTo(p) => {
                let d = dir(cur, p);
                if let Some(l) = sub.last_mut() {
                    l.2 = d;
                }
                sub.push((p, d, Vec2::ZERO));
                cur = p;
            }
            PathEl::QuadTo(c, p) => {
                if let Some(l) = sub.last_mut() {
                    l.2 = dir(cur, c);
                }
                sub.push((p, dir(c, p), Vec2::ZERO));
                cur = p;
            }
            PathEl::CurveTo(c1, c2, p) => {
                if let Some(l) = sub.last_mut() {
                    l.2 = dir(cur, if c1.distance(cur) > 1e-9 { c1 } else { c2 });
                }
                sub.push((p, dir(if c2.distance(p) > 1e-9 { c2 } else { c1 }, p), Vec2::ZERO));
                cur = p;
            }
            PathEl::ClosePath => {
                if cur.distance(start) > 1e-9 {
                    let d = dir(cur, start);
                    if let Some(l) = sub.last_mut() {
                        l.2 = d;
                    }
                    if let Some(f) = sub.first_mut() {
                        f.1 = d;
                    }
                } else if sub.len() > 1 {
                    // The last node is the first: its way out is the first node's.
                    let first_out = sub[0].2;
                    sub.pop();
                    if let Some(l) = sub.last_mut() {
                        let _ = l;
                    }
                    if let Some(f) = sub.first_mut() {
                        f.2 = first_out;
                    }
                }
                last_closed = true;
                cur = start;
            }
        }
    }
    flush(&mut sub, last_closed, &mut out);
    out
}

/// A path flattened into points with their distance along it (for dashing and motifs).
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
    /// The point at distance `s` and the direction there.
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
    /// The stretch from `s0` to `s1` as a polyline.
    fn piece(&self, s0: f64, s1: f64) -> BezPath {
        let mut b = BezPath::new();
        b.move_to(self.point(s0).0);
        for (k, s) in self.at.iter().enumerate() {
            if *s > s0 && *s < s1 {
                b.line_to(self.pts[k]);
            }
        }
        b.line_to(self.point(s1).0);
        b
    }
}

/// A path cut into its dashes (dash and gap lengths in line widths): each dash with where it
/// starts and ends along the whole path (0..1).
pub fn dash_pieces(path: &BezPath, pattern: &[f64], width: f64) -> Vec<(BezPath, f64, f64)> {
    let w = width.max(0.05);
    let lens: Vec<f64> = pattern.iter().map(|d| (d * w).max(0.1)).collect();
    if lens.len() < 2 || lens.iter().sum::<f64>() <= 0.0 {
        return vec![(path.clone(), 0.0, 1.0)];
    }
    let tracks = Track::of(path, (w * 0.05).clamp(0.02, 0.5));
    let total: f64 = tracks.iter().map(|t| t.len()).sum::<f64>().max(1e-9);
    let mut out = vec![];
    let mut done = 0.0;
    for t in &tracks {
        let (mut s, mut k) = (0.0, 0usize);
        let l = t.len();
        let mut guard = 0;
        while s < l && guard < 200_000 {
            guard += 1;
            let seg = lens[k % lens.len()];
            if k % 2 == 0 {
                let e = (s + seg).min(l);
                // Dots (a dash of 0.01) still need a little length to show.
                let e = if e - s < 0.05 * w { (s + 0.05 * w).min(l) } else { e };
                if e > s {
                    out.push((t.piece(s, e), (done + s) / total, (done + e) / total));
                }
            }
            s += seg;
            k += 1;
        }
        done += l;
    }
    out
}

/// Width points along the stretch `t0..t1` of a line, as points along that stretch alone.
fn remap_widths(p: &[WidthPoint], t0: f64, t1: f64) -> Vec<WidthPoint> {
    let w_at = |t: f64| -> f64 {
        if p.is_empty() {
            return 1.0;
        }
        if t <= p[0].t {
            return p[0].w;
        }
        for k in 1..p.len() {
            if t <= p[k].t {
                let (a, b) = (p[k - 1], p[k]);
                let f = if b.t > a.t { (t - a.t) / (b.t - a.t) } else { 0.0 };
                let f = f * f * (3.0 - 2.0 * f);
                return a.w + (b.w - a.w) * f;
            }
        }
        p[p.len() - 1].w
    };
    let span = (t1 - t0).max(1e-9);
    let mut out = vec![WidthPoint::new(0.0, w_at(t0))];
    for q in p {
        if q.t > t0 && q.t < t1 {
            out.push(WidthPoint::new((q.t - t0) / span, q.w));
        }
    }
    out.push(WidthPoint::new(1.0, w_at(t1)));
    out
}

/// An outline made rough (a dry brush, charcoal): every point pushed in or out along the edge by
/// smooth noise up to `amp`.
fn roughen(outline: &BezPath, amp: f64, seed: u32) -> BezPath {
    if amp <= 1e-6 {
        return outline.clone();
    }
    let step = (amp * 0.7).max(0.05);
    let mut out = BezPath::new();
    for t in Track::of(outline, (amp * 0.2).max(0.01)) {
        let l = t.len();
        let n = ((l / step).ceil() as usize).clamp(3, 20_000);
        for i in 0..=n {
            let s = l * i as f64 / n as f64;
            let (p, d) = t.point(s);
            let nrm = Vec2::new(-d.y, d.x);
            let k = (crate::paints::noise(s / (amp * 2.5), 0.0, seed) as f64 - 0.5) * 2.0 + (crate::paints::noise(s / (amp * 0.7), 3.7, seed ^ 7) as f64 - 0.5);
            let q = p + nrm * (k * amp);
            if i == 0 {
                out.move_to(q);
            } else if i < n {
                out.line_to(q);
            }
        }
        out.close_path();
    }
    out
}

/// Motifs along a line: copies one after another, one copy bent along it, or scattered copies;
/// vector motifs in their own colours (or the line's), pictures as they are.
fn draw_motifs(target: &mut Pixmap, local: &BezPath, st: &StrokeStyle, m: &Motif, a: Affine, clip: Option<&Mask>) {
    let w = st.width.max(0.05);
    let (mw0, mh0) = (m.w.max(1e-6), m.h.max(1e-6));
    let h = m.size.max(0.02) * w;
    let len_one = h * mw0 / mh0;
    let tint = if m.tint && !st.paint.is_none() { Some(&st.paint) } else { None };
    let draw_copy = |target: &mut Pixmap, xf: Affine| {
        if let Some(img) = &m.image {
            let to = a * xf * Affine::scale_non_uniform(mw0 / img.w().max(1) as f64, mh0 / img.h().max(1) as f64);
            target.draw_pixmap(0, 0, img.0.as_ref().as_ref(), &tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Bilinear, ..Default::default() }, skia_xf(to), clip);
        }
        crate::paints::draw_shapes(target, &m.shapes, a * xf, tint, clip);
    };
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
    for t in Track::of(local, (w * 0.05).clamp(0.02, 0.5)) {
        let l = t.len();
        match m.mode {
            MotifMode::Stretch if m.image.is_none() => {
                // One copy bent along the whole line: its length to the line's, its height across it.
                // Long straight stretches of the motif are cut into short ones first, so they bend
                // with the line instead of cutting across its curves.
                let step = mw0 / 320.0;
                // Where along the line each place of the motif goes: all of it stretched, or only
                // its middle (its ends keep their proportions, at the motif's height).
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
                bend_shapes(target, m, &t, &along, step, h, tint, a, clip);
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
                    draw_copy(target, place(p, d, scale, turn, across));
                    s += step * (0.6 + rand() * 0.8);
                }
            }
            _ => {
                // Copies one after another, whole (never bent): the line is cut at its corners,
                // each stretch filled with copies end to end (without spacing exactly, each copy's
                // ends on the line), so they meet at the corners and follow curves chord by chord.
                let corners: Vec<f64> = {
                    let n = t.pts.len();
                    let mut v = vec![];
                    for i in 1..n.saturating_sub(1) {
                        let (d0, d1) = (t.pts[i] - t.pts[i - 1], t.pts[i + 1] - t.pts[i]);
                        if d0.hypot() > 1e-9 && d1.hypot() > 1e-9 && d0.normalize().dot(d1.normalize()) < 0.9 {
                            v.push(t.at[i]);
                        }
                    }
                    v
                };
                let mut bounds = vec![0.0];
                bounds.extend(corners.iter().copied().filter(|c| *c > 1e-6 && *c < l - 1e-6));
                bounds.push(l);
                let seamless = m.spacing.abs() < 1e-6;
                for piece in bounds.windows(2) {
                    let (s0, s1) = (piece[0], piece[1]);
                    let span = s1 - s0;
                    if span < 1e-6 {
                        continue;
                    }
                    // The arc each copy takes along this stretch.
                    let arcs: Vec<(f64, f64)> = if seamless {
                        let n = ((span / len_one).round() as usize).clamp(1, 50_000);
                        (0..n).map(|i| (s0 + span * i as f64 / n as f64, s0 + span * (i + 1) as f64 / n as f64)).collect()
                    } else {
                        let step = (len_one * (1.0 + m.spacing)).max(len_one * 0.05).max(0.2);
                        let n = ((((span - len_one) / step).floor() as i64 + 1).max(1) as usize).min(50_000);
                        let fit = if n > 1 { (span - len_one) / (n - 1) as f64 } else { 0.0 };
                        (0..n)
                            .map(|i| {
                                let c = if n > 1 { s0 + len_one / 2.0 + fit * i as f64 } else { s0 + span / 2.0 };
                                ((c - len_one / 2.0).max(s0), (c + len_one / 2.0).min(s1))
                            })
                            .collect()
                    };
                    for (a0, a1) in arcs {
                        let (pa, pb) = (t.point(a0).0, t.point(a1).0);
                        let chord = pb - pa;
                        let len = chord.hypot();
                        if len < 1e-9 {
                            continue;
                        }
                        // The copy whole, as long as its chord: its ends on the line.
                        let k = len / len_one;
                        draw_copy(target, place(pa.midpoint(pb), chord / len, k, 0.0, 0.0));
                    }
                }
            }
        }
    }
}

/// A vector motif's shapes bent along a stretch of a line: a place `x` of the motif goes to
/// `along(x)` on the line, its height across it (long straight runs are cut into steps of `step`
/// first, so they bend with the line).
#[allow(clippy::too_many_arguments)]
fn bend_shapes(target: &mut Pixmap, m: &Motif, t: &Track, along: &dyn Fn(f64) -> f64, step: f64, h: f64, tint: Option<&Paint>, a: Affine, clip: Option<&Mask>) {
    let (mw0, mh0) = (m.w.max(1e-6), m.h.max(1e-6));
    let step = step.max(1e-6);
    // The way across the line turns smoothly round its corners (over about the motif's height),
    // so a copy bending round a corner sweeps round it instead of folding over itself.
    let l = t.len();
    let closed = t.pts.len() > 2 && t.pts[0].distance(t.pts[t.pts.len() - 1]) < 1e-6;
    let r = (h * 0.5).min(l * 0.25);
    let dir_at = |s: f64| -> Vec2 {
        let at = |x: f64| if closed { x.rem_euclid(l) } else { x.clamp(0.0, l) };
        let sum = t.point(at(s - r)).1 + t.point(at(s)).1 * 2.0 + t.point(at(s + r)).1;
        if sum.hypot() > 1e-9 {
            sum.normalize()
        } else {
            t.point(at(s)).1
        }
    };
    for s in &m.shapes {
        let mut b = BezPath::new();
        for tr in Track::of(&s.path.to_bez(), mw0 / 600.0) {
            let mut started = false;
            for (k, q1) in tr.pts.iter().enumerate() {
                let n = if k == 0 { 1 } else { ((q1.x - tr.pts[k - 1].x).abs().max((q1.y - tr.pts[k - 1].y).abs() * 0.25) / step).ceil().clamp(1.0, 4000.0) as usize };
                for j in 1..=n {
                    let q = if k == 0 { *q1 } else { tr.pts[k - 1].lerp(*q1, j as f64 / n as f64) };
                    let sa = along(q.x);
                    let p = t.point(if closed { sa.rem_euclid(l) } else { sa }).0;
                    let d = dir_at(sa);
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
        if let Some(sp) = to_skia_path(&b) {
            let paint = tint.unwrap_or(&s.fill);
            crate::paints::fill_path(target, &sp, &b, paint, b.bounding_box(), a, clip);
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
        // Outlines drawn as lines as thick as the line (a stroke turned into a fill).
        ArrowHead::HollowTriangle | ArrowHead::HollowDiamond | ArrowHead::CrowMany | ArrowHead::CrowOneMany | ArrowHead::CrowZeroMany | ArrowHead::CrowOne | ArrowHead::CrowZeroOne => {
            let t = (w * 0.9).max(0.8);
            let mut lines = BezPath::new();
            let ring = |lines: &mut BezPath, c: Point, r: f64| {
                for el in kurbo::Shape::path_elements(&kurbo::Circle::new(c, r), 0.05) {
                    lines.push(el);
                }
            };
            let crow = (len * 1.1).max(7.0);
            let spread = (half * 1.15).max(4.5);
            match kind {
                ArrowHead::HollowTriangle => {
                    let (l, h) = (len * 1.25, half * 1.3);
                    lines.move_to((0.0, 0.0));
                    lines.line_to((-l, -h));
                    lines.line_to((-l, h));
                    lines.close_path();
                }
                ArrowHead::HollowDiamond => {
                    let (l, h) = (len * 1.5, half * 0.95);
                    lines.move_to((0.0, 0.0));
                    lines.line_to((-l / 2.0, -h));
                    lines.line_to((-l, 0.0));
                    lines.line_to((-l / 2.0, h));
                    lines.close_path();
                }
                _ => {
                    // The foot: three lines from a point on the line out to the end.
                    let foot = matches!(kind, ArrowHead::CrowMany | ArrowHead::CrowOneMany | ArrowHead::CrowZeroMany);
                    if foot {
                        for y in [-spread, 0.0, spread] {
                            lines.move_to((-crow, 0.0));
                            lines.line_to((0.0, y));
                        }
                    }
                    let bar = |lines: &mut BezPath, x: f64| {
                        lines.move_to((x, -spread * 0.85));
                        lines.line_to((x, spread * 0.85));
                    };
                    match kind {
                        ArrowHead::CrowOneMany => bar(&mut lines, -crow - t * 2.2),
                        ArrowHead::CrowOne => {
                            bar(&mut lines, -crow * 0.45);
                            bar(&mut lines, -crow * 0.8);
                        }
                        ArrowHead::CrowZeroOne => bar(&mut lines, -crow * 0.45),
                        _ => {}
                    }
                    if matches!(kind, ArrowHead::CrowZeroMany | ArrowHead::CrowZeroOne) {
                        let r = spread * 0.55;
                        let x = if foot { -crow - t - r } else { -crow * 0.45 - t * 1.5 - r };
                        ring(&mut lines, Point::new(x, 0.0), r);
                    }
                }
            }
            let style = kurbo::Stroke::new(t).with_caps(kurbo::Cap::Butt).with_join(kurbo::Join::Miter);
            b = kurbo::stroke(lines, &style, &kurbo::StrokeOpts::default(), 0.02);
        }
    }
    b.apply_affine(m);
    b
}

/// How far back from its tip a line stops under an arrowhead (0: it runs to the tip).
pub fn head_back(kind: ArrowHead, w: f64) -> f64 {
    let len = (w * 4.0).max(5.0);
    match kind {
        ArrowHead::Triangle => len * 0.95 * 0.8,
        ArrowHead::HollowTriangle => len * 1.25,
        ArrowHead::HollowDiamond => len * 1.5,
        _ => 0.0,
    }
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
            if let Some((_, c)) = subs.last_mut() {
                *c = true;
            }
        }
        _ => {}
    });
    let mut out = BezPath::new();
    for (mut pts, closed) in subs {
        // A closed outline goes round once (its first point isn't repeated at its end).
        while closed && pts.len() > 2 && pts[0].distance(*pts.last().unwrap()) < 1e-6 {
            pts.pop();
        }
        if pts.len() < 2 {
            continue;
        }
        let n = pts.len();
        let segs = if closed { n } else { n - 1 };
        // With width points, straight stretches are sampled along their length too (a straight
        // line has only its two ends otherwise, and the points between would do nothing).
        let pts = if profile.is_some() {
            let total: f64 = (0..segs).map(|i| pts[i].distance(pts[(i + 1) % n])).sum();
            let step = (total / 160.0).max(tol);
            let mut dense = vec![pts[0]];
            for i in 0..segs {
                let (p0, p1) = (pts[i], pts[(i + 1) % n]);
                let k = (p0.distance(p1) / step).ceil().max(1.0) as usize;
                for j in 1..=k {
                    dense.push(p0.lerp(p1, j as f64 / k as f64));
                }
            }
            if closed {
                dense.pop();
            }
            dense
        } else {
            pts
        };
        let n = pts.len();
        if n < 2 {
            continue;
        }
        let mut acc = vec![0.0];
        for i in 1..n {
            acc.push(acc[i - 1] + pts[i].distance(pts[i - 1]));
        }
        let total = (acc[n - 1] + if closed { pts[n - 1].distance(pts[0]) } else { 0.0 }).max(1e-9);
        let width_at_pt = |i: usize, d: Vec2| -> f64 {
            let t = acc[i] / total;
            let f = profile.map(|p| width_at(p, t)).unwrap_or(1.0);
            let mut w = width * f.max(0.0);
            if let Some(nb) = nib {
                let rel = d.y.atan2(d.x) - nb.angle.to_radians();
                w *= nb.thin.clamp(0.02, 1.0) + (1.0 - nb.thin.clamp(0.02, 1.0)) * rel.sin().abs();
            }
            w
        };
        let dir = |i: usize, j: usize| {
            let d = pts[j] - pts[i];
            if d.hypot() < 1e-12 {
                Vec2::new(1.0, 0.0)
            } else {
                d.normalize()
            }
        };
        let (mut left, mut right) = (vec![], vec![]);
        for i in 0..n {
            let prev = if i > 0 { Some(i - 1) } else if closed { Some(n - 1) } else { None };
            let next = if i + 1 < n { Some(i + 1) } else if closed { Some(0) } else { None };
            let din = prev.map(|p| dir(p, i));
            let dout = next.map(|q| dir(i, q));
            let p = pts[i];
            match (din, dout) {
                (Some(a), Some(c)) => {
                    let (na, nc) = (Vec2::new(-a.y, a.x), Vec2::new(-c.y, c.x));
                    let mid = a + c;
                    let w = width_at_pt(i, if mid.hypot() > 1e-9 { mid.normalize() } else { c });
                    let m = na + nc;
                    let ml = m.hypot();
                    let cos_half = if ml > 1e-9 { (m / ml).dot(na) } else { 0.0 };
                    if cos_half > 0.3 {
                        // A corner keeps its width: out along the bisector as far as it takes.
                        let off = m / ml * (w / 2.0 / cos_half);
                        left.push(p + off);
                        right.push(p - off);
                    } else {
                        // Very sharp: bevelled.
                        left.push(p + na * (w / 2.0));
                        left.push(p + nc * (w / 2.0));
                        right.push(p - na * (w / 2.0));
                        right.push(p - nc * (w / 2.0));
                    }
                }
                (Some(a), None) | (None, Some(a)) => {
                    let nn = Vec2::new(-a.y, a.x);
                    let w = width_at_pt(i, a);
                    left.push(p + nn * (w / 2.0));
                    right.push(p - nn * (w / 2.0));
                }
                (None, None) => {}
            }
        }
        if left.is_empty() {
            continue;
        }
        if closed {
            // Two rings, one each way round: the band between them is the line (non-zero).
            out.move_to(left[0]);
            for q in &left[1..] {
                out.line_to(*q);
            }
            out.close_path();
            out.move_to(*right.last().unwrap());
            for q in right.iter().rev().skip(1) {
                out.line_to(*q);
            }
            out.close_path();
        } else {
            out.move_to(left[0]);
            for q in &left[1..] {
                out.line_to(*q);
            }
            for q in right.iter().rev() {
                out.line_to(*q);
            }
            out.close_path();
        }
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
    // A stroke of several lines reaches as far as all of them together; a pattern as far as it
    // swings.
    let h = if st.pattern_height > 0.0 { st.pattern_height.max(0.2) } else { 1.0 };
    let w = if st.pattern != LinePattern::None { st.width * st.pattern.reach() * 2.0 * h.max(1.0) } else if st.lines.is_empty() { st.width * peak.max(0.0) } else { st.band_width() };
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

#[cfg(test)]
mod motif_look {
    use super::*;

    /// Every corner kind on a rectangle, in target/motif_look/corners.png (run by hand).
    #[test]
    #[ignore]
    fn corner_pictures() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/motif_look");
        let _ = std::fs::create_dir_all(&dir);
        let kinds = CornerKind::ALL;
        let mut pm = Pixmap::new(1200, 160 * ((kinds.len() as u32 + 5) / 6)).unwrap();
        pm.fill(tiny_skia::Color::WHITE);
        for (i, k) in kinds.iter().enumerate() {
            let (x, y) = ((i % 6) as f64 * 200.0 + 30.0, (i / 6) as f64 * 160.0 + 25.0);
            let p = crate::model_ext::cornered_rect(kurbo::Rect::new(x, y, x + 140.0, y + 110.0), [36.0; 4], [*k; 4]);
            let fill = Paint::Solid(Rgba::hex(0xDCE6F5));
            let mut b = kurbo::BezPath::new();
            for el in p.elements() { b.push(*el); }
            if let Some(sp) = crate::render::to_skia_path(&b) { crate::paints::fill_path(&mut pm, &sp, &b, &fill, b.bounding_box(), Affine::IDENTITY, None); }
            let st = StrokeStyle { paint: Paint::Solid(Rgba::hex(0x1C3D6E)), width: 2.0, ..Default::default() };
            draw(&mut pm, &b, &st, b.bounding_box(), Affine::IDENTITY, None, true);
        }
        pm.save_png(dir.join("corners.png")).unwrap();
    }

    /// Pictures of motifs along a square and a circle in target/motif_look (run by hand).
    #[test]
    #[ignore]
    fn motif_pictures() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/motif_look");
        let _ = std::fs::create_dir_all(&dir);
        let shapes = [kurbo::Shape::to_path(&kurbo::Rect::new(30.0, 30.0, 170.0, 170.0), 0.1), kurbo::Shape::to_path(&kurbo::Circle::new((100.0, 100.0), 70.0), 0.1)];
        for m in builtin_motifs() {
            let mut pm = Pixmap::new(800, 400).unwrap();
            pm.fill(tiny_skia::Color::WHITE);
            for (i, p) in shapes.iter().enumerate() {
                let st = StrokeStyle { paint: Paint::Solid(Rgba::hex(0x3A7A3A)), width: 6.0, motif: Some(m.clone()), ..Default::default() };
                let a = Affine::scale(2.0) * Affine::translate((i as f64 * 200.0, 0.0));
                draw(&mut pm, p, &st, p.bounding_box(), a, None, true);
            }
            pm.save_png(dir.join(format!("{}.png", m.name.replace(' ', "_")))).unwrap();
        }
    }
}
