//! Graph's later kinds of diagram, laid out by PressCraft's own engine: Ishikawa (cause and
//! effect), synoptic charts with braces, pyramids and funnels, Venn diagrams and Gantt charts,
//! with what each draws besides its nodes (a spine, a grid, bars...). Block diagrams and data
//! flow diagrams go by layers as flowcharts do, entities (ER) too, and classes (UML) as trees.

use super::*;
use crate::model::ArrowHead;

/// What a layout gives besides the nodes' boxes: their own outlines, where their text goes,
/// where a node's line starts from (Ishikawa), what's drawn besides, and its own texts.
#[derive(Default)]
pub(super) struct Extra {
    pub paths: HashMap<u32, BezPath>,
    pub text_rects: HashMap<u32, Rect>,
    pub anchors: HashMap<u32, Point>,
    pub decor: Vec<Decor>,
    pub labels: Vec<DLabel>,
}

/// The ends a kind gives its lines unless they have their own: (start, end).
pub(super) fn default_heads(kind: DiagramKind, link: bool) -> (Option<ArrowHead>, Option<ArrowHead>) {
    match (kind, link) {
        // Cardinalities: one at the parent's end, many at the child's.
        (DiagramKind::Er, _) => (Some(ArrowHead::CrowOne), Some(ArrowHead::CrowMany)),
        // Inheritance: a hollow triangle at the parent (the superclass); associations navigable.
        (DiagramKind::Uml, false) => (Some(ArrowHead::HollowTriangle), None),
        (DiagramKind::Uml, true) => (None, Some(ArrowHead::Open)),
        _ => (None, None),
    }
}

fn poly(pts: &[(f64, f64)]) -> BezPath {
    let mut b = BezPath::new();
    for (i, p) in pts.iter().enumerate() {
        if i == 0 {
            b.move_to(*p);
        } else {
            b.line_to(*p);
        }
    }
    b.close_path();
    b
}

fn seg(a: Point, b: Point) -> BezPath {
    let mut p = BezPath::new();
    p.move_to(a);
    p.line_to(b);
    p
}

fn text_size(w: &Work, id: u32) -> (f64, f64) {
    let lines = w.lines.get(&id).map(|v| v.as_slice()).unwrap_or(&[]);
    (lines.iter().map(|l| l.w).fold(0.0, f64::max), lines.iter().map(|l| line_h(l) + l.pad).sum())
}

// ---------------------------------------------------------------------------------------------
// Ishikawa

/// The problem in the head on the right, its categories at the ends of ribs leaning to the head
/// (above and below the spine in turn), each cause on a bone off its category's rib, each
/// sub-cause off its cause's bone.
pub(super) fn ishikawa(w: &Work, rects: &mut HashMap<u32, Rect>, outs: &mut HashMap<u32, Vec2>, ex: &mut Extra) {
    let d = w.d;
    let Some(&root) = w.roots.first() else { return };
    let size = |id: u32| w.size.get(&id).copied().unwrap_or((40.0, 16.0));
    let cats: Vec<u32> = w.kids_of(root).to_vec();
    // Each category's causes in order, with how deep they are under it (1: a cause).
    let rows: Vec<Vec<(u32, u32)>> = cats
        .iter()
        .map(|c| {
            let mut out = vec![];
            let mut stack: Vec<(u32, u32)> = w.kids_of(*c).iter().rev().map(|k| (*k, 1)).collect();
            while let Some((id, dp)) = stack.pop() {
                out.push((id, dp));
                for k in w.kids_of(id).iter().rev() {
                    stack.push((*k, dp + 1));
                }
            }
            out
        })
        .collect();
    let gap = d.gap.clamp(2.0, 60.0);
    let rh = rows.iter().flatten().map(|(id, _)| size(*id).1).fold(d.size * 1.5, f64::max) + gap * 0.4;
    let side_rows = |top: bool| rows.iter().enumerate().filter(|(i, _)| (i % 2 == 0) == top).map(|(_, r)| r.len()).max().unwrap_or(0);
    let rib_h = |n: usize| (n as f64 + 0.6) * rh + gap;
    let (h_top, h_bot) = (rib_h(side_rows(true)), rib_h(side_rows(false)));
    let slope = 0.5;
    let indent = |dp: u32| dp.saturating_sub(1) as f64 * 14.0;
    // The head: the problem, its left side where the spine ends.
    let (hw, hh) = size(root);
    rects.insert(root, Rect::new(0.0, -hh / 2.0, hw, hh / 2.0));
    outs.insert(root, Vec2::new(-1.0, 0.0));
    // The ribs' feet on the spine, from the head back: each column far enough from the next for
    // its causes' text and its categories' boxes.
    let cols = cats.len().div_ceil(2);
    let text_w = |j: usize| (0..2).filter_map(|s| rows.get(2 * j + s)).flatten().map(|(id, dp)| size(*id).0 + indent(*dp) + 6.0).fold(0.0, f64::max);
    let box_w = |i: usize| cats.get(i).map(|c| size(*c).0).unwrap_or(0.0);
    let mut xs = vec![0.0; cols];
    for j in 0..cols {
        xs[j] = if j == 0 {
            let fit_top = -gap - box_w(0) / 2.0 + slope * h_top;
            let fit_bot = -gap - box_w(1) / 2.0 + slope * h_bot;
            (-gap * 2.5).min(fit_top).min(fit_bot)
        } else {
            let k = j - 1;
            let need = (text_w(k) + gap).max((box_w(2 * k) + box_w(2 * j)) / 2.0 + gap).max((box_w(2 * k + 1) + box_w(2 * j + 1)) / 2.0 + gap).max(rh * 2.0);
            xs[k] - need
        };
    }
    for (i, c) in cats.iter().enumerate() {
        let top = i % 2 == 0;
        let foot = xs[i / 2];
        let h = if top { h_top } else { h_bot };
        let sgn = if top { -1.0 } else { 1.0 };
        let s = slope * h;
        let (cw, ch) = size(*c);
        let cy = sgn * (h + 2.0 + ch / 2.0);
        rects.insert(*c, Rect::from_center_size((foot - s, cy), (cw, ch)));
        outs.insert(*c, Vec2::new(0.0, -sgn));
        ex.anchors.insert(*c, Point::new(foot, 0.0));
        // The rib's place across at a height.
        let rib_x = |y: f64| foot - s * (y.abs() / h);
        let mut bone_y: HashMap<u32, f64> = HashMap::new();
        for (k, (id, dp)) in rows[i].iter().enumerate() {
            let y = if top { -h + (k as f64 + 1.0) * rh } else { h - (k as f64 + 0.15) * rh };
            let (tw, th) = size(*id);
            let parent = d.node(*id).and_then(|n| n.parent).unwrap_or(*c);
            let (x1, anchor) = if *dp <= 1 {
                (rib_x(y) - 3.0, Point::new(rib_x(y), y))
            } else {
                // Off its cause's bone, just before the rib.
                let py = bone_y.get(&parent).copied().unwrap_or(y);
                let ax = rib_x(py) - 10.0 - indent(*dp) * 0.6;
                (ax - 3.0, Point::new(ax, py))
            };
            rects.insert(*id, Rect::new(x1 - tw, y - th, x1, y));
            outs.insert(*id, Vec2::new(-1.0, 0.0));
            ex.anchors.insert(*id, anchor);
            bone_y.insert(*id, y);
        }
    }
    // Any other root: under the fish, one after another.
    let mut y = h_bot + d.size * 4.0;
    for r in w.roots.iter().skip(1) {
        let mut stack = vec![*r];
        while let Some(id) = stack.pop() {
            if rects.contains_key(&id) {
                continue;
            }
            let (tw, th) = size(id);
            rects.insert(id, Rect::new(-tw, y, 0.0, y + th));
            y += th + gap;
            stack.extend(w.kids_of(id).iter().rev().copied());
        }
    }
}

/// An Ishikawa's spine (to the head, with its arrowhead) and lines: each category's rib from
/// its foot on the spine, each cause's bone from its rib (a sub-cause's from its cause's bone)
/// under its text. Wherever a node was moved, its line still starts from its place.
pub(super) fn ishikawa_lines(d: &Diagram, w: &Work, rects: &HashMap<u32, Rect>, anchors: &HashMap<u32, Point>, theme: &Theme, edges: &mut Vec<LEdge>, decor: &mut Vec<Decor>) {
    let Some(&root) = w.roots.first() else { return };
    let Some(head) = rects.get(&root).copied() else { return };
    let line = darker(hex(theme.line), 0.25);
    // The spine: from behind the last rib (or the causes' text) to the head.
    let tail = w.kids_of(root).iter().filter_map(|c| anchors.get(c).map(|p| p.x)).fold(-d.size * 6.0, f64::min);
    let back = w.vis.iter().filter(|id| **id != root && d.depth(**id) >= 1).filter_map(|id| rects.get(id).map(|r| r.x0)).fold(tail, f64::min) - d.gap;
    let wide = (d.link_width * 2.2).max(1.5);
    let mut spine = BezPath::new();
    spine.move_to((back, 0.0));
    let end = Point::new(head.x0 - wide * 2.5, head.center().y);
    if end.y.abs() > 0.5 {
        spine.line_to((end.x.min(-d.gap), 0.0));
    }
    spine.line_to(end);
    decor.push(Decor::line(spine, line, wide));
    let dir = Vec2::new(1.0, 0.0);
    decor.push(Decor::fill(crate::strokes::arrow_head(ArrowHead::Triangle, Point::new(head.x0, head.center().y), dir, wide * 0.8), line));
    for id in &w.vis {
        let Some(n) = d.node(*id) else { continue };
        let Some(p) = n.parent else { continue };
        let (Some(r), Some(a)) = (rects.get(id).copied(), anchors.get(id).copied()) else { continue };
        let mut path = BezPath::new();
        path.move_to(a);
        let width;
        if p == root {
            // A rib: to the side of the category's box that faces the spine.
            let to = if r.center().y < 0.0 { Point::new(r.center().x, r.y1) } else { Point::new(r.center().x, r.y0) };
            path.line_to(to);
            width = d.link_width * 1.4;
        } else {
            // A bone: to the text's end, then under it.
            if (a.y - r.y1).abs() > 0.5 {
                path.line_to((a.x, r.y1));
            }
            path.line_to((r.x1, r.y1));
            path.line_to((r.x0, r.y1));
            width = d.link_width;
        }
        let mut e = LEdge::new(p, *id, path, width, if p == root { line } else { hex(theme.line) });
        e.label = n.label.clone();
        edges.push(e);
    }
}

// ---------------------------------------------------------------------------------------------
// Synoptic charts

/// A synoptic chart's braces: one before each node's children, its point towards the node,
/// as the line from the node to its first child (its look is that line's).
pub(super) fn braces(d: &Diagram, w: &Work, rects: &HashMap<u32, Rect>, theme: &Theme, edges: &mut Vec<LEdge>) {
    for p in &w.vis {
        let kids = w.kids_of(*p);
        let Some(first) = kids.first().copied() else { continue };
        let Some(rp) = rects.get(p).copied() else { continue };
        let ks: Vec<Rect> = kids.iter().filter_map(|k| rects.get(k).copied()).collect();
        if ks.is_empty() {
            continue;
        }
        let y0 = ks.iter().map(|r| r.y0).fold(f64::MAX, f64::min);
        let y1 = ks.iter().map(|r| r.y1).fold(f64::MIN, f64::max);
        let xr = ks.iter().map(|r| r.x0).fold(f64::MAX, f64::min) - 3.0;
        let mut xl = rp.x1 + 4.0;
        if xl > xr - 8.0 {
            xl = xr - 14.0;
        }
        let xm = xl + (xr - xl) * 0.5;
        let r = ((y1 - y0) / 4.0).min((xr - xl) * 0.6).max(1.0);
        let cy = if y1 - y0 > 4.0 * r { rp.center().y.clamp(y0 + 2.0 * r, y1 - 2.0 * r) } else { (y0 + y1) / 2.0 };
        let mut path = BezPath::new();
        path.move_to((xr, y0));
        path.quad_to((xm, y0), (xm, y0 + r));
        path.line_to((xm, cy - r));
        path.quad_to((xm, cy), (xl, cy));
        path.quad_to((xm, cy), (xm, cy + r));
        path.line_to((xm, y1 - r));
        path.quad_to((xm, y1), (xr, y1));
        let dp = w.depth.get(p).copied().unwrap_or(0) as usize;
        let colour = if dp == 0 { hex(theme.root) } else { darker(hex(theme.colors[(dp - 1) % 6]), 0.2) };
        edges.push(LEdge::new(*p, first, path, d.link_width, colour));
    }
}

// ---------------------------------------------------------------------------------------------
// Pyramids and funnels

/// Each node a level, in order (the first the pyramid's top or the funnel's mouth): bands as
/// tall as the tallest text, their sides straight from the point (or the mouth) down. A text
/// that doesn't fit its level goes beside it.
pub(super) fn levels(w: &Work, funnel: bool, rects: &mut HashMap<u32, Rect>, outs: &mut HashMap<u32, Vec2>, ex: &mut Extra) {
    let d = w.d;
    let ids = w.vis.clone();
    let n = ids.len();
    if n == 0 {
        return;
    }
    let need = |id: u32| text_size(w, id).0 + d.size * 1.6;
    let lh = ids.iter().map(|id| text_size(w, *id).1 + d.size * 1.1).fold(d.size * 2.6, f64::max);
    let gap = d.gap.clamp(0.0, 40.0);
    let total = n as f64 * lh + (n - 1) as f64 * gap;
    let widest = ids.iter().map(|id| need(*id)).fold(0.0, f64::max);
    // How wide at a depth (0: the top): a pyramid from its point, a funnel to its spout.
    let (top_w, bottom_w) = if funnel {
        let mut w0: f64 = (widest * 1.15).max(total * 1.15);
        for (i, id) in ids.iter().enumerate() {
            let mid = i as f64 * (lh + gap) + lh / 2.0;
            w0 = w0.max(need(*id) / (1.0 - 0.7 * mid / total).max(0.2));
        }
        (w0, w0 * 0.3)
    } else {
        let mut w0: f64 = total * 1.15;
        for (i, id) in ids.iter().enumerate().skip(1) {
            let mid = i as f64 * (lh + gap) + lh / 2.0;
            w0 = w0.max(need(*id) * total / mid);
        }
        (0.0, w0.min((widest * 3.0).max(total * 1.15)))
    };
    let width_at = |y: f64| top_w + (bottom_w - top_w) * (y / total).clamp(0.0, 1.0);
    for (i, id) in ids.iter().enumerate() {
        let y0 = i as f64 * (lh + gap);
        let y1 = y0 + lh;
        let (a, b) = (width_at(y0) / 2.0, width_at(y1) / 2.0);
        let path = if a < 0.5 { poly(&[(0.0, y0), (b, y1), (-b, y1)]) } else { poly(&[(-a, y0), (a, y0), (b, y1), (-b, y1)]) };
        let r = Rect::new(-a.max(b), y0, a.max(b), y1);
        rects.insert(*id, r);
        ex.paths.insert(*id, path);
        outs.insert(*id, Vec2::new(0.0, 1.0));
        // Its text inside where it's widest enough (a pyramid's point holds it low).
        let ty = if a < 0.5 { y0 + lh * 0.3 } else { y0 };
        let room = width_at((ty + y1) / 2.0);
        if need(*id) <= room {
            ex.text_rects.insert(*id, Rect::new(-room / 2.0, ty, room / 2.0, y1));
        } else {
            let x = r.x1 + d.size * 1.5;
            ex.text_rects.insert(*id, Rect::new(x, y0, x + need(*id), y1));
            let mid = (y0 + y1) / 2.0;
            ex.decor.push(Decor::line(seg(Point::new((width_at(mid) / 2.0) + 3.0, mid), Point::new(x + d.size * 0.3, mid)), Rgba::hex(0xAEAEB2), 0.8));
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Venn diagrams

/// The root's children are the sets: circles crossing each other (side by side, in a triangle,
/// in a ring), their names outside them. What hangs from a set is in it, alone in its own part;
/// linked to other sets as well, in the part they share. The root's text is the title above.
pub(super) fn venn(w: &Work, rects: &mut HashMap<u32, Rect>, outs: &mut HashMap<u32, Vec2>, ex: &mut Extra) {
    let d = w.d;
    let Some(&root) = w.roots.first() else { return };
    let sets: Vec<u32> = w.kids_of(root).to_vec();
    let k = sets.len();
    let index: HashMap<u32, usize> = sets.iter().enumerate().map(|(i, s)| (*s, i)).collect();
    // Each part (the sets it's in) and what goes in it.
    let mut parts: Vec<(Vec<usize>, Vec<u32>)> = vec![];
    for (i, s) in sets.iter().enumerate() {
        let mut stack: Vec<u32> = w.kids_of(*s).iter().rev().copied().collect();
        while let Some(item) = stack.pop() {
            let mut sets_in = vec![i];
            for l in &d.links {
                if l.from == item {
                    sets_in.extend(index.get(&l.to));
                } else if l.to == item {
                    sets_in.extend(index.get(&l.from));
                }
            }
            sets_in.sort();
            sets_in.dedup();
            match parts.iter_mut().find(|(p, _)| *p == sets_in) {
                Some((_, v)) => v.push(item),
                None => parts.push((sets_in, vec![item])),
            }
            stack.extend(w.kids_of(item).iter().rev().copied());
        }
    }
    let gap = d.gap.clamp(2.0, 40.0);
    let block = |items: &[u32]| -> (f64, f64) {
        let wd = items.iter().map(|i| text_size(w, *i).0).fold(0.0, f64::max);
        let ht: f64 = items.iter().map(|i| text_size(w, *i).1).sum::<f64>() + gap * 0.3 * items.len().saturating_sub(1) as f64;
        (wd, ht)
    };
    let (bw, bh) = parts.iter().map(|(_, v)| block(v)).fold((0.0, 0.0), |a: (f64, f64), b| (a.0.max(b.0), a.1.max(b.1)));
    let grow = match k {
        0..=2 => 1.0,
        3 => 1.2,
        _ => 1.35,
    };
    let r = (d.size * 6.5).max(bw * 0.95 + d.size).max(bh * 0.85 + d.size) * grow;
    let centres: Vec<Point> = match k {
        0 => vec![],
        1 => vec![Point::ZERO],
        2 => vec![Point::new(-0.6 * r, 0.0), Point::new(0.6 * r, 0.0)],
        3 => [-150.0f64, -30.0, 90.0].iter().map(|a| Point::new(0.62 * r * a.to_radians().cos(), 0.62 * r * a.to_radians().sin())).collect(),
        _ => (0..k).map(|i| (-90.0 + 360.0 * i as f64 / k as f64).to_radians()).map(|a| Point::new(0.78 * r * a.cos(), 0.78 * r * a.sin())).collect(),
    };
    let out_of = |p: Point| {
        let v = p.to_vec2();
        if v.hypot() < 1e-6 {
            Vec2::new(0.0, -1.0)
        } else {
            v / v.hypot()
        }
    };
    let mut top = -r;
    for (i, s) in sets.iter().enumerate() {
        let c = centres[i];
        let u = out_of(c);
        rects.insert(*s, Rect::from_center_size(c, (2.0 * r, 2.0 * r)));
        ex.paths.insert(*s, kurbo::Circle::new(c, r).to_path(0.05));
        outs.insert(*s, u);
        // Its name outside it: above (below for the lowest of three), or out from the middle.
        let (tw, th) = text_size(w, *s);
        let at = match k {
            1 => Point::new(c.x, c.y - r - gap - th / 2.0),
            2 => Point::new(c.x + u.x * r * 0.35, c.y - r - gap - th / 2.0),
            3 if i < 2 => Point::new(c.x + u.x * r * 0.3, c.y - r - gap - th / 2.0),
            3 => Point::new(c.x, c.y + r + gap + th / 2.0),
            _ => c + u * (r + gap + tw.max(th) / 2.0),
        };
        let label = Rect::from_center_size(at, (tw + 8.0, th + 4.0));
        top = top.min(label.y0);
        ex.text_rects.insert(*s, label);
    }
    // What's in each part, one under another round the part's middle.
    for (sets_in, items) in &parts {
        let at = if sets_in.len() == 1 {
            let c = centres[sets_in[0]];
            match k {
                1 => c,
                3 => c + out_of(c) * 0.4 * r,
                _ => c + out_of(c) * 0.45 * r,
            }
        } else {
            let m = sets_in.iter().map(|i| centres[*i].to_vec2()).fold(Vec2::ZERO, |a, b| a + b) / sets_in.len() as f64;
            if sets_in.len() == k || m.hypot() < 1e-6 {
                m.to_point()
            } else {
                (m + m / m.hypot() * 0.12 * r).to_point()
            }
        };
        let (_, ht) = block(items);
        let mut y = at.y - ht / 2.0;
        for it in items {
            let (tw, th) = text_size(w, *it);
            let box_w = tw + d.size * 0.4;
            rects.insert(*it, Rect::new(at.x - box_w / 2.0, y, at.x + box_w / 2.0, y + th));
            outs.insert(*it, Vec2::new(0.0, 1.0));
            y += th + gap * 0.3;
        }
    }
    // The title above everything.
    let (tw, th) = text_size(w, root);
    let y = top - gap * 1.5 - th / 2.0;
    rects.insert(root, Rect::from_center_size((0.0, y), (tw + d.size * 0.4, th)));
    outs.insert(root, Vec2::new(0.0, 1.0));
    // Other roots and anything not placed: under the sets.
    let mut y = r * 1.4 + gap * 2.0;
    for id in &w.vis {
        if rects.contains_key(id) {
            continue;
        }
        let (tw, th) = text_size(w, *id);
        rects.insert(*id, Rect::new(-tw / 2.0, y, tw / 2.0, y + th));
        y += th + gap;
    }
}

// ---------------------------------------------------------------------------------------------
// Gantt charts

/// Days since 1970-01-01 of a civil date (Howard Hinnant's algorithm).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

/// The civil date of a day since 1970-01-01.
fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// A Gantt's first day as days since 1970 (AAAA-MM-DD; also DD/MM/AAAA).
pub fn parse_day(s: &str) -> Option<i64> {
    let s = s.trim();
    let nums: Vec<i64> = s.split(['-', '/', '.']).map(|p| p.trim().parse().ok()).collect::<Option<Vec<i64>>>()?;
    let (y, m, d) = match nums.as_slice() {
        [y, m, d] if *y > 31 => (*y, *m, *d),
        [d, m, y] if *y > 31 => (*y, *m, *d),
        _ => return None,
    };
    ((1..=12).contains(&m) && (1..=31).contains(&d)).then(|| days_from_civil(y, m, d))
}

/// Today as AAAA-MM-DD (the computer's clock, in UTC).
pub fn today_iso() -> String {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let (y, m, d) = civil_from_days((secs / 86_400) as i64);
    format!("{y:04}-{m:02}-{d:02}")
}

const MONTHS: [&str; 12] = ["enero", "febrero", "marzo", "abril", "mayo", "junio", "julio", "agosto", "septiembre", "octubre", "noviembre", "diciembre"];

/// Every node's first day and its end (days from the project's start): a task where it says,
/// else after what leads to it and after the task before it, three days long; a phase over its
/// tasks.
pub fn gantt_days(d: &Diagram) -> HashMap<u32, (f64, f64)> {
    let mut span: HashMap<u32, (f64, f64)> = HashMap::new();
    let mut preds: HashMap<u32, Vec<u32>> = HashMap::new();
    for l in &d.links {
        preds.entry(l.to).or_default().push(l.from);
    }
    fn sched(d: &Diagram, id: u32, cursor: f64, preds: &HashMap<u32, Vec<u32>>, span: &mut HashMap<u32, (f64, f64)>, guard: usize) -> (f64, f64) {
        let Some(n) = d.node(id) else { return (cursor, cursor) };
        let after = preds.get(&id).map(|ps| ps.iter().filter_map(|p| span.get(p).map(|s| s.1)).fold(cursor, f64::max)).unwrap_or(cursor);
        let kids = d.kids(id);
        if kids.is_empty() || guard == 0 {
            let s = n.start.unwrap_or(after).max(0.0);
            let e = s + n.days.unwrap_or(3.0).clamp(0.0, 3650.0);
            span.insert(id, (s, e));
            return (s, e);
        }
        let mut c = n.start.unwrap_or(after).max(0.0);
        let (mut lo, mut hi) = (f64::MAX, f64::MIN);
        for k in kids {
            let (s, e) = sched(d, k, c, preds, span, guard - 1);
            lo = lo.min(s);
            hi = hi.max(e);
            c = e;
        }
        span.insert(id, (lo, hi));
        (lo, hi)
    }
    let mut cursor = 0.0;
    for r in d.roots() {
        let (_, e) = sched(d, r, cursor, &preds, &mut span, 64);
        cursor = e;
    }
    span
}

/// Tasks in rows (phases in bold over their tasks), their names in a column on the left, their
/// bars over the days on the right: a phase's span as a bracket, a task's as a bar with what's
/// done darker, a milestone (no days) as a diamond. Weeks (or months) and days above, weekends
/// shaded; dependencies (links) as arrows from one bar's end to the next one's start.
pub(super) fn gantt(w: &Work, theme: &Theme, rects: &mut HashMap<u32, Rect>, edges: &mut Vec<LEdge>, outs: &mut HashMap<u32, Vec2>, ex: &mut Extra) {
    let d = w.d;
    let span = gantt_days(d);
    let size = d.size;
    let rows: Vec<u32> = w.vis.clone();
    if rows.is_empty() {
        return;
    }
    let indent = size * 1.2;
    let rh = rows.iter().map(|id| text_size(w, *id).1).fold(size * 1.25, f64::max) + d.gap.clamp(2.0, 40.0);
    let name_w = rows.iter().map(|id| text_size(w, *id).0 + indent * w.depth.get(id).copied().unwrap_or(0) as f64 + size * 2.0).fold(size * 9.0, f64::max);
    let head_h = size * 1.75;
    let hh = head_h * 2.0;
    let dw = d.level_gap.clamp(6.0, 80.0);
    let first = parse_day(&d.day0);
    let last = span.values().map(|s| s.1).fold(1.0, f64::max).ceil() as i64;
    // Whole weeks (from a Monday when the first day is a date).
    let lead = first.map(|f| (f + 3).rem_euclid(7)).unwrap_or(0);
    let days = (((last + lead) as f64 / 7.0).ceil() as i64 * 7 - lead).max(7);
    let x0 = name_w + size * 0.6;
    let x_end = x0 + days as f64 * dw;
    let y_end = hh + rows.len() as f64 * rh;
    let grid = Rgba::hex(0xE5E5EA);
    let rule = Rgba::hex(0xC7C7CC);
    let muted = Rgba::hex(0x6E6E73);
    // The header and every other row shaded.
    ex.decor.push(Decor::fill(Rect::new(0.0, 0.0, x_end, hh).to_path(0.1), Rgba::hex(0xF2F2F7)));
    for i in (1..rows.len()).step_by(2) {
        let y = hh + i as f64 * rh;
        ex.decor.push(Decor::fill(Rect::new(0.0, y, x_end, y + rh).to_path(0.1), Rgba::hex(0xFAFAFC)));
    }
    // Weekends, then the days' and weeks' lines.
    let weekday = |i: i64| match first {
        Some(f) => (f + i + 4).rem_euclid(7),
        None => (i + 1).rem_euclid(7),
    };
    for i in 0..days {
        if matches!(weekday(i), 0 | 6) {
            let x = x0 + i as f64 * dw;
            ex.decor.push(Decor::fill(Rect::new(x, head_h, x + dw, y_end).to_path(0.1), Rgba { r: 0.0, g: 0.0, b: 0.2, a: 0.045 }));
        }
    }
    for i in 0..=days {
        let x = x0 + i as f64 * dw;
        let week = weekday(i) == 1;
        ex.decor.push(Decor::line(seg(Point::new(x, if week { 0.0 } else { head_h }), Point::new(x, y_end)), if week { rule } else { grid }, if week { 0.8 } else { 0.5 }));
    }
    ex.decor.push(Decor::line(seg(Point::new(x0, head_h), Point::new(x_end, head_h)), grid, 0.6));
    ex.decor.push(Decor::line(seg(Point::new(0.0, hh), Point::new(x_end, hh)), rule, 1.0));
    ex.decor.push(Decor::line(seg(Point::new(x0, 0.0), Point::new(x0, y_end)), rule, 1.0));
    ex.decor.push(Decor::line(Rect::new(0.0, 0.0, x_end, y_end).to_path(0.1), rule, 1.0));
    // The header's texts: the task column, the weeks (or months) and the days.
    let small = size * 0.82;
    ex.labels.push(DLabel { text: "Tarea".into(), at: Point::new(size * 0.8, hh - head_h * 0.5 + size * 0.35), size: small, bold: true, color: muted, align: 0.0 });
    match first {
        Some(f) => {
            let mut i = 0;
            while i < days {
                let (y, m, dd) = civil_from_days(f + i);
                let text = format!("{} {}", MONTHS[(m - 1) as usize], y);
                ex.labels.push(DLabel { text, at: Point::new(x0 + i as f64 * dw + 4.0, head_h * 0.5 + small * 0.35), size: small, bold: true, color: muted, align: 0.0 });
                // On to the first of the next month.
                let len = match m {
                    2 => {
                        if (y % 4 == 0 && y % 100 != 0) || y % 400 == 0 {
                            29
                        } else {
                            28
                        }
                    }
                    4 | 6 | 9 | 11 => 30,
                    _ => 31,
                };
                i += len - dd + 1;
                if i < days {
                    let x = x0 + i as f64 * dw;
                    ex.decor.push(Decor::line(seg(Point::new(x, 0.0), Point::new(x, head_h)), rule, 0.8));
                }
            }
        }
        None => {
            for wk in 0..(days / 7) {
                let text = if dw * 7.0 > small * 5.5 { format!("Semana {}", wk + 1) } else { format!("S{}", wk + 1) };
                ex.labels.push(DLabel { text, at: Point::new(x0 + (wk as f64 * 7.0 + 3.5) * dw, head_h * 0.5 + small * 0.35), size: small, bold: true, color: muted, align: 0.5 });
            }
        }
    }
    let every = if dw >= small * 1.5 { 1 } else if dw * 2.0 >= small * 1.5 { 2 } else { 7 };
    for i in 0..days {
        let n = match first {
            Some(f) => civil_from_days(f + i).2,
            None => i + 1,
        };
        if every == 7 && weekday(i) != 1 || every == 2 && i % 2 == 1 {
            continue;
        }
        ex.labels.push(DLabel { text: n.to_string(), at: Point::new(x0 + (i as f64 + 0.5) * dw, head_h * 1.5 + small * 0.35), size: small * 0.92, bold: false, color: muted, align: 0.5 });
    }
    // Each row: its name in the column, its bar over its days.
    let mut row_y: HashMap<u32, f64> = HashMap::new();
    for (i, id) in rows.iter().enumerate() {
        let y = hh + i as f64 * rh;
        row_y.insert(*id, y);
        let dp = w.depth.get(id).copied().unwrap_or(0);
        rects.insert(*id, Rect::new(indent * dp as f64, y, name_w, y + rh));
        outs.insert(*id, Vec2::new(0.0, 1.0));
        let Some(n) = d.node(*id) else { continue };
        let (s, e) = span.get(id).copied().unwrap_or((0.0, 3.0));
        let br = w.branch.get(id).copied().unwrap_or(0);
        let colour = n.paint.as_ref().and_then(|p| p.main_color()).or(n.fill).unwrap_or(if dp == 0 { hex(theme.root) } else { hex(theme.colors[br % 6]) });
        let (xa, xb) = (x0 + s * dw, x0 + e * dw);
        let mid = y + rh / 2.0;
        let summary = !d.kids(*id).is_empty();
        let mut bar = |path: BezPath, c: Rgba| ex.decor.push(Decor { path, fill: Some(c), stroke: None, dash: vec![], node: Some(*id) });
        if summary {
            // A phase: a bracket over its tasks' days.
            let (t0, t1) = (mid - rh * 0.16, mid + rh * 0.06);
            let k = (rh * 0.22).min((xb - xa) / 2.0).max(1.0);
            let c = darker(colour, 0.25);
            bar(Rect::new(xa, t0, xb, t1).to_path(0.1), c);
            bar(poly(&[(xa, t1), (xa + k, t1), (xa, t1 + k)]), c);
            bar(poly(&[(xb - k, t1), (xb, t1), (xb, t1 + k)]), c);
        } else if n.days == Some(0.0) {
            // A milestone.
            let k = rh * 0.28;
            bar(poly(&[(xa, mid - k), (xa + k, mid), (xa, mid + k), (xa - k, mid)]), colour);
        } else {
            let r = Rect::new(xa + 0.8, y + rh * 0.24, (xb - 0.8).max(xa + 1.6), y + rh * 0.76);
            bar(kurbo::RoundedRect::from_rect(r, (r.height() * 0.3).min(4.0)).to_path(0.1), mix(colour, Rgba::WHITE, 0.15));
            if n.done > 0.0 {
                let dn = Rect::new(r.x0, r.y0, r.x0 + r.width() * n.done.clamp(0.0, 1.0), r.y1);
                bar(kurbo::RoundedRect::from_rect(dn, (r.height() * 0.3).min(4.0)).to_path(0.1), darker(colour, 0.28));
            }
        }
    }
    // Dependencies: from the end of one bar to the start of the next, at right angles.
    let ink = darker(hex(theme.line), 0.3);
    for (i, l) in d.links.iter().enumerate() {
        let (Some(ya), Some(yb)) = (row_y.get(&l.from).copied(), row_y.get(&l.to).copied()) else { continue };
        let (Some(sa), Some(sb)) = (span.get(&l.from).copied(), span.get(&l.to).copied()) else { continue };
        let (xa, xb) = (x0 + sa.1 * dw, x0 + sb.0 * dw);
        let (ya, yb) = (ya + rh / 2.0, yb + rh / 2.0);
        let mut path = BezPath::new();
        path.move_to((xa, ya));
        if xb >= xa + 10.0 {
            path.line_to((xa + 5.0, ya));
            path.line_to((xa + 5.0, yb));
        } else {
            let between = if yb > ya { yb - rh / 2.0 } else { yb + rh / 2.0 };
            path.line_to((xa + 5.0, ya));
            path.line_to((xa + 5.0, between));
            path.line_to((xb - 6.0, between));
            path.line_to((xb - 6.0, yb));
        }
        path.line_to((xb, yb));
        let mut e = LEdge::new(l.from, l.to, path, d.link_width.min(2.0), ink);
        e.arrow = arrival(&e.path);
        e.link = Some(i);
        e.label = l.label.clone();
        edges.push(e);
    }
}
