//! More of Stitch, after StitchConsole (observed 2026-12-02): a library of motifs (each drawn
//! here, in a unit box) for motif fills and motif runs; program split fills (the needle goes down
//! where each row crosses a pattern, so the pattern shows in the thread's sheen) and the carving
//! stamp (one drawing pressed into a fill the same way); appliqué (placement line, a stop to lay
//! the fabric, tack-down, a stop to trim it, satin over the edge); and a sewing order with fewer
//! thread changes and shorter travel that sews the same picture.

use crate::stitch::{Block, MM};
use kurbo::{Point, Rect, Vec2};
use serde::{Deserialize, Serialize};

/// A motif of the library.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum Motif {
    #[default]
    Heart,
    Star,
    Flower,
    Leaf,
    Circle,
    Diamond,
    Clover,
    Drop,
    Moon,
    Sun,
    Wave,
    Loop,
}

impl Motif {
    pub const ALL: [Motif; 12] = [Motif::Heart, Motif::Star, Motif::Flower, Motif::Leaf, Motif::Circle, Motif::Diamond, Motif::Clover, Motif::Drop, Motif::Moon, Motif::Sun, Motif::Wave, Motif::Loop];
    pub fn name(self) -> &'static str {
        match self {
            Motif::Heart => "Corazón",
            Motif::Star => "Estrella",
            Motif::Flower => "Flor",
            Motif::Leaf => "Hoja",
            Motif::Circle => "Círculo",
            Motif::Diamond => "Rombo",
            Motif::Clover => "Trébol",
            Motif::Drop => "Gota",
            Motif::Moon => "Luna",
            Motif::Sun => "Sol",
            Motif::Wave => "Onda",
            Motif::Loop => "Lazada",
        }
    }
    /// Whether it's a closed shape (it can be sewn solid); the others are lines.
    pub fn closed(self) -> bool {
        !matches!(self, Motif::Wave | Motif::Loop)
    }
    /// Its outline in a unit box centred on the origin (y down), as a polyline.
    pub fn points(self) -> Vec<Point> {
        let tau = std::f64::consts::TAU;
        let ring = |n: usize, r: &dyn Fn(f64) -> f64| -> Vec<Point> {
            (0..n)
                .map(|i| {
                    let t = tau * i as f64 / n as f64;
                    let rr = r(t);
                    Point::new(rr * t.cos(), rr * t.sin())
                })
                .collect()
        };
        let fit = |pts: Vec<Point>| -> Vec<Point> {
            let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
            for p in &pts {
                x0 = x0.min(p.x);
                y0 = y0.min(p.y);
                x1 = x1.max(p.x);
                y1 = y1.max(p.y);
            }
            let k = 1.0 / (x1 - x0).max(y1 - y0).max(1e-9);
            let c = Point::new((x0 + x1) / 2.0, (y0 + y1) / 2.0);
            pts.into_iter().map(|p| Point::new((p.x - c.x) * k, (p.y - c.y) * k)).collect()
        };
        match self {
            Motif::Heart => fit((0..48)
                .map(|i| {
                    let t = tau * i as f64 / 48.0;
                    let x = 16.0 * t.sin().powi(3);
                    let y = -(13.0 * t.cos() - 5.0 * (2.0 * t).cos() - 2.0 * (3.0 * t).cos() - (4.0 * t).cos());
                    Point::new(x, y)
                })
                .collect()),
            Motif::Star => fit((0..10)
                .map(|i| {
                    let a = -std::f64::consts::FRAC_PI_2 + std::f64::consts::PI * i as f64 / 5.0;
                    let r = if i % 2 == 0 { 1.0 } else { 0.42 };
                    Point::new(r * a.cos(), r * a.sin())
                })
                .collect()),
            Motif::Flower => fit(ring(72, &|t| 0.55 + 0.45 * (2.5 * t).cos().abs())),
            Motif::Leaf => {
                let mut v = vec![];
                for i in 0..=20 {
                    let t = std::f64::consts::PI * i as f64 / 20.0;
                    v.push(Point::new(0.5 * (t - std::f64::consts::FRAC_PI_2).sin(), -0.28 * t.sin()));
                }
                for i in 1..20 {
                    let t = std::f64::consts::PI * i as f64 / 20.0;
                    v.push(Point::new(-0.5 * (t - std::f64::consts::FRAC_PI_2).sin(), 0.28 * t.sin()));
                }
                fit(v)
            }
            Motif::Circle => fit(ring(36, &|_| 1.0)),
            Motif::Diamond => fit(vec![Point::new(0.0, -0.5), Point::new(0.32, 0.0), Point::new(0.0, 0.5), Point::new(-0.32, 0.0)]),
            Motif::Clover => fit(ring(72, &|t| 0.35 + 0.65 * (1.5 * t).cos().abs())),
            Motif::Drop => fit((0..40)
                .map(|i| {
                    let t = tau * i as f64 / 40.0;
                    Point::new(0.55 * t.sin() * (t / 2.0).sin(), -t.cos())
                })
                .collect()),
            Motif::Moon => {
                let mut v = vec![];
                for i in 0..=24 {
                    let a = std::f64::consts::FRAC_PI_2 * 0.35 + (tau - std::f64::consts::PI * 0.35) * i as f64 / 24.0;
                    v.push(Point::new(a.cos(), a.sin()));
                }
                for i in (1..24).rev() {
                    let a = std::f64::consts::FRAC_PI_2 * 0.35 + (tau - std::f64::consts::PI * 0.35) * i as f64 / 24.0;
                    let p = Point::new(0.42 + 0.78 * a.cos(), 0.78 * a.sin());
                    if p.distance(Point::ZERO) < 1.0 {
                        v.push(p);
                    }
                }
                fit(v)
            }
            Motif::Sun => fit((0..32)
                .map(|i| {
                    let t = tau * i as f64 / 32.0;
                    let r = if i % 2 == 0 { 1.0 } else { 0.72 };
                    Point::new(r * t.cos(), r * t.sin())
                })
                .collect()),
            Motif::Wave => (0..=24)
                .map(|i| {
                    let t = i as f64 / 24.0;
                    Point::new(t - 0.5, -0.25 * (tau * t).sin())
                })
                .collect(),
            Motif::Loop => (0..=32)
                .map(|i| {
                    let t = i as f64 / 32.0;
                    let a = tau * t;
                    Point::new(t - 0.5 - 0.22 * a.sin(), -0.25 * (1.0 - a.cos()))
                })
                .collect(),
        }
    }
}

/// A pattern for program split fills (in a unit cell that repeats), or a stamp.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum SplitPattern {
    #[default]
    Bricks,
    Waves,
    Scales,
    Lattice,
    Hexagons,
    Key,
    Chains,
    Chevrons,
    /// One drawing (the chosen motif) pressed into a tatami fill: the carving stamp.
    Stamp,
}

impl SplitPattern {
    pub const ALL: [SplitPattern; 9] = [SplitPattern::Bricks, SplitPattern::Waves, SplitPattern::Scales, SplitPattern::Lattice, SplitPattern::Hexagons, SplitPattern::Key, SplitPattern::Chains, SplitPattern::Chevrons, SplitPattern::Stamp];
    pub fn name(self) -> &'static str {
        match self {
            SplitPattern::Bricks => "Ladrillos",
            SplitPattern::Waves => "Ondas",
            SplitPattern::Scales => "Escamas",
            SplitPattern::Lattice => "Celosía",
            SplitPattern::Hexagons => "Hexágonos",
            SplitPattern::Key => "Greca",
            SplitPattern::Chains => "Cadenas",
            SplitPattern::Chevrons => "Espigas",
            SplitPattern::Stamp => "Sello (un motivo tallado)",
        }
    }
    /// Its lines in the unit cell (u along the rows, v across them).
    fn cell(self) -> Vec<Vec<(f64, f64)>> {
        let tau = std::f64::consts::TAU;
        match self {
            SplitPattern::Bricks => vec![vec![(0.0, 0.0), (0.0, 0.5)], vec![(0.5, 0.5), (0.5, 1.0)]],
            SplitPattern::Waves => vec![(0..=16).map(|i| {
                let v = i as f64 / 16.0;
                (0.5 + 0.22 * (tau * v).sin(), v)
            }).collect()],
            SplitPattern::Scales => vec![
                (0..=12).map(|i| {
                    let a = std::f64::consts::PI * i as f64 / 12.0;
                    (0.5 + 0.5 * a.cos(), 0.5 * a.sin())
                }).collect(),
                (0..=12).map(|i| {
                    let a = std::f64::consts::PI * i as f64 / 12.0;
                    (0.5 * a.cos(), 0.5 + 0.5 * a.sin())
                }).collect(),
                (0..=12).map(|i| {
                    let a = std::f64::consts::PI * i as f64 / 12.0;
                    (1.0 + 0.5 * a.cos(), 0.5 + 0.5 * a.sin())
                }).collect(),
            ],
            SplitPattern::Lattice => vec![vec![(0.0, 0.0), (1.0, 1.0)], vec![(1.0, 0.0), (0.0, 1.0)]],
            SplitPattern::Hexagons => {
                let h = 1.0 / 3.0;
                vec![vec![(0.25, 0.0), (0.0, h), (0.25, 2.0 * h), (0.75, 2.0 * h), (1.0, h), (0.75, 0.0)], vec![(0.25, 2.0 * h), (0.25, 1.0)], vec![(0.75, 2.0 * h), (0.75, 1.0)]]
            }
            SplitPattern::Key => vec![vec![(0.1, 1.0), (0.1, 0.1), (0.9, 0.1), (0.9, 0.7), (0.4, 0.7), (0.4, 0.4), (0.6, 0.4)], vec![(0.9, 0.9), (0.9, 1.0)]],
            SplitPattern::Chains => vec![(0..=24).map(|i| {
                let a = tau * i as f64 / 24.0;
                (0.5 + 0.3 * a.cos(), 0.5 + 0.48 * a.sin())
            }).collect()],
            SplitPattern::Chevrons => vec![vec![(0.0, 0.0), (0.5, 0.5), (0.0, 1.0)], vec![(0.5, 0.0), (1.0, 0.5), (0.5, 1.0)]],
            SplitPattern::Stamp => vec![],
        }
    }
}

/// Where a pattern's lines (tiled over the plane in cells `size` big, in the rows' frame) cross
/// the row at `y`, sorted.
fn crossings(segs: &[(Point, Point)], y: f64) -> Vec<f64> {
    let mut xs = vec![];
    for (a, b) in segs {
        if (a.y <= y && b.y > y) || (b.y <= y && a.y > y) {
            xs.push(a.x + (y - a.y) / (b.y - a.y) * (b.x - a.x));
        }
    }
    xs.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    xs
}

/// The pattern's segments over `area` (the rows' frame), or the stamp's (one motif, `size`
/// across, at the area's centre, turned by `turn`).
pub fn pattern_segments(p: SplitPattern, motif: Motif, size: f64, area: Rect, turn: f64) -> Vec<(Point, Point)> {
    let mut out = vec![];
    if p == SplitPattern::Stamp {
        let c = area.center();
        let pts: Vec<Point> = motif.points().into_iter().map(|q| {
            let (s, co) = turn.sin_cos();
            Point::new(c.x + (q.x * co - q.y * s) * size, c.y + (q.x * s + q.y * co) * size)
        }).collect();
        for w in pts.windows(2) {
            out.push((w[0], w[1]));
        }
        if motif.closed() && pts.len() > 2 {
            out.push((*pts.last().unwrap(), pts[0]));
        }
        return out;
    }
    let cell = p.cell();
    let size = size.max(1.0);
    let (i0, i1) = ((area.x0 / size).floor() as i64 - 1, (area.x1 / size).ceil() as i64 + 1);
    let (j0, j1) = ((area.y0 / size).floor() as i64 - 1, (area.y1 / size).ceil() as i64 + 1);
    if (i1 - i0) * (j1 - j0) > 40_000 {
        return out;
    }
    for j in j0..j1 {
        for i in i0..i1 {
            for line in &cell {
                for w in line.windows(2) {
                    let a = Point::new((i as f64 + w[0].0) * size, (j as f64 + w[0].1) * size);
                    let b = Point::new((i as f64 + w[1].0) * size, (j as f64 + w[1].1) * size);
                    out.push((a, b));
                }
            }
        }
    }
    out
}

/// The needle points of one row's span from `a` to `b` at `y` (the rows' frame): where it crosses
/// the pattern, no closer than `min` apart, and never more than `max` apart; with `regular`, a
/// tatami's staggered points too (the stamp keeps the fill as it is).
pub fn split_points(segs: &[(Point, Point)], a: f64, b: f64, y: f64, min: f64, max: f64, regular: Option<(f64, f64)>) -> Vec<f64> {
    let mut xs: Vec<f64> = crossings(segs, y).into_iter().filter(|x| *x > a + min && *x < b - min).collect();
    if let Some((len, off)) = regular {
        let mut x = ((a - off) / len).floor() * len + off;
        while x < b - len * 0.3 {
            if x > a + len * 0.3 {
                xs.push(x);
            }
            x += len;
        }
        xs.sort_by(|p, q| p.partial_cmp(q).unwrap_or(std::cmp::Ordering::Equal));
    }
    let mut pts = vec![a];
    for x in xs {
        if x - pts.last().copied().unwrap_or(a) >= min {
            pts.push(x);
        }
    }
    if b - pts.last().copied().unwrap_or(a) < min && pts.len() > 1 {
        pts.pop();
    }
    pts.push(b);
    // No stitch longer than the machine likes.
    let mut out = vec![pts[0]];
    for w in pts.windows(2) {
        let d = w[1] - w[0];
        let n = (d / max).ceil().max(1.0) as usize;
        for k in 1..=n {
            out.push(w[0] + d * k as f64 / n as f64);
        }
    }
    out
}

/// Whether `p` is inside the polygons (even-odd).
pub fn inside(polys: &[Vec<Point>], p: Point) -> bool {
    let mut c = false;
    for poly in polys {
        for k in 0..poly.len() {
            let (a, b) = (poly[k], poly[(k + 1) % poly.len()]);
            if (a.y > p.y) != (b.y > p.y) && p.x < a.x + (p.y - a.y) / (b.y - a.y) * (b.x - a.x) {
                c = !c;
            }
        }
    }
    c
}

fn place(motif: &[Point], at: Point, size: f64, turn: f64) -> Vec<Point> {
    let (s, c) = turn.sin_cos();
    motif.iter().map(|q| Point::new(at.x + (q.x * c - q.y * s) * size, at.y + (q.x * s + q.y * c) * size)).collect()
}

/// A motif fill: the motif in rows across the polygons (`size` across, `gap` apart, every other
/// row shifted by `shift` of a cell, turned by `angle`), whole motifs only, each sewn as running
/// stitch (`run` long) or, `solid`, filled with satin rungs `density` apart; one row after
/// another, a jump between motifs.
#[allow(clippy::too_many_arguments)]
pub fn motif_fill(polys: &[Vec<Point>], motif: Motif, size: f64, gap: f64, shift: f64, angle: f64, run: f64, solid: bool, density: f64) -> Vec<(Point, bool)> {
    let mut out: Vec<(Point, bool)> = vec![];
    let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for p in polys.iter().flatten() {
        x0 = x0.min(p.x);
        y0 = y0.min(p.y);
        x1 = x1.max(p.x);
        y1 = y1.max(p.y);
    }
    if x1 <= x0 || size <= 0.1 {
        return out;
    }
    let shape = motif.points();
    let cell = size + gap.max(0.0);
    let c = Point::new((x0 + x1) / 2.0, (y0 + y1) / 2.0);
    let reach = ((x1 - x0).hypot(y1 - y0) / 2.0 / cell).ceil() as i64 + 1;
    let (s, co) = angle.sin_cos();
    for j in -reach..=reach {
        let mut row: Vec<Vec<Point>> = vec![];
        for i in -reach..=reach {
            let u = i as f64 * cell + if j.rem_euclid(2) == 1 { shift * cell } else { 0.0 };
            let v = j as f64 * cell;
            let at = Point::new(c.x + u * co - v * s, c.y + u * s + v * co);
            let placed = place(&shape, at, size, angle);
            if placed.iter().all(|p| inside(polys, *p)) && inside(polys, at) {
                row.push(placed);
            }
        }
        if j.rem_euclid(2) == 1 {
            row.reverse();
        }
        for m in row {
            let mut first = true;
            let push = |out: &mut Vec<(Point, bool)>, p: Point, first: &mut bool| {
                out.push((p, *first && !out.is_empty()));
                *first = false;
            };
            if solid && motif.closed() {
                let from = out.last().map(|p| p.0);
                let rungs = crate::stitch::fill_rows(&[m.clone()], angle + std::f64::consts::FRAC_PI_2, density.max(0.2 * MM), 0.0, from);
                for p in rungs {
                    push(&mut out, p, &mut first);
                }
            } else {
                let mut line = m.clone();
                if motif.closed() {
                    line.push(m[0]);
                }
                for p in crate::stitch::run_points(&line, run) {
                    push(&mut out, p, &mut first);
                }
            }
        }
    }
    out
}

/// A motif run along a polyline: the motif `size` across every `size + gap` along it, each one
/// turned with the line, sewn as one running stitch (the line between them, each motif round
/// from the point where it hangs on the line and back).
pub fn motif_run(line: &[Point], motif: Motif, size: f64, gap: f64, run: f64) -> Vec<Point> {
    if line.len() < 2 || size <= 0.1 {
        return line.to_vec();
    }
    let mut cum = vec![0.0];
    for w in line.windows(2) {
        cum.push(cum.last().unwrap() + w[0].distance(w[1]));
    }
    let total = *cum.last().unwrap();
    let step = (size + gap.max(0.0)).max(0.5 * MM);
    let n = (total / step).floor().max(1.0) as usize;
    // Fit the line exactly: the leftover shared out.
    let step = total / n as f64;
    let at = |s: f64| -> (Point, Vec2) {
        let i = match cum.iter().position(|c| *c >= s) {
            Some(0) => 1,
            Some(i) => i,
            None => line.len() - 1,
        };
        let (a, b) = (line[i - 1], line[i]);
        let t = ((s - cum[i - 1]) / (cum[i] - cum[i - 1]).max(1e-9)).clamp(0.0, 1.0);
        (a + (b - a) * t, (b - a).normalize())
    };
    let shape = motif.points();
    let mut out = vec![line[0]];
    let mut s_prev = 0.0;
    for k in 0..n {
        let s = (k as f64 + 0.5) * step;
        // Along the line to where the motif hangs.
        let mut piece: Vec<Point> = vec![at(s_prev).0];
        for (i, c) in cum.iter().enumerate() {
            if *c > s_prev && *c < s {
                piece.push(line[i]);
            }
        }
        let (p, dir) = at(s);
        piece.push(p);
        for q in crate::stitch::run_points(&piece, run).into_iter().skip(1) {
            out.push(q);
        }
        // The motif, standing on the line (its lowest point on it), round and back.
        let turn = dir.y.atan2(dir.x);
        let nrm = Vec2::new(dir.y, -dir.x);
        let mut m = place(&shape, Point::ZERO, size, turn);
        let low = m.iter().map(|q| q.to_vec2().dot(-nrm)).fold(f64::MIN, f64::max);
        for q in &mut m {
            *q = p + q.to_vec2() + nrm * low;
        }
        let start = (0..m.len()).min_by(|&a, &b| m[a].distance(p).partial_cmp(&m[b].distance(p)).unwrap_or(std::cmp::Ordering::Equal)).unwrap_or(0);
        let mut ring: Vec<Point> = (0..m.len()).map(|i| m[(start + i) % m.len()]).collect();
        if motif.closed() {
            ring.push(ring[0]);
        } else {
            let back: Vec<Point> = ring.iter().rev().copied().collect();
            ring.extend(back);
        }
        let mut loop_pts = vec![p];
        loop_pts.extend(ring);
        loop_pts.push(p);
        for q in crate::stitch::run_points(&loop_pts, run.min(size / 3.0).max(0.6 * MM)).into_iter().skip(1) {
            out.push(q);
        }
        s_prev = s;
    }
    // To the end of the line.
    let mut piece: Vec<Point> = vec![at(s_prev).0];
    for (i, c) in cum.iter().enumerate() {
        if *c > s_prev {
            piece.push(line[i]);
        }
    }
    for q in crate::stitch::run_points(&piece, run).into_iter().skip(1) {
        out.push(q);
    }
    out
}

/// Appliqué: a placement line round the shape, a stop to lay the fabric, a tack-down just inside
/// the line, a stop to trim the fabric, and satin `width` wide over the edge.
pub fn applique(subs: &[(Vec<Point>, bool)], width: f64, density: f64, run: f64) -> Vec<Vec<(Point, bool)>> {
    let closed: Vec<Vec<Point>> = subs.iter().filter(|(s, c)| *c && s.len() > 3).map(|(s, _)| s.clone()).collect();
    let mut place_line = vec![];
    let mut tack = vec![];
    let mut cover = vec![];
    for poly in &closed {
        for (j, p) in crate::stitch::run_points(poly, run).iter().enumerate() {
            place_line.push((*p, j == 0 && !place_line.is_empty()));
        }
        let mut inner = crate::stitch::offset_poly(&poly[..poly.len() - 1], -0.6 * MM);
        if let Some(&f) = inner.first() {
            inner.push(f);
        }
        for (j, p) in crate::stitch::run_points(&inner, run * 0.8).iter().enumerate() {
            tack.push((*p, j == 0 && !tack.is_empty()));
        }
        for (j, p) in crate::stitch::satin_points(poly, width, density).iter().enumerate() {
            cover.push((*p, j == 0 && !cover.is_empty()));
        }
    }
    vec![place_line, tack, cover]
}

fn bbox(b: &Block) -> Rect {
    let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for (p, _) in &b.pts {
        x0 = x0.min(p.x);
        y0 = y0.min(p.y);
        x1 = x1.max(p.x);
        y1 = y1.max(p.y);
    }
    Rect::new(x0, y0, x1, y1)
}

/// The blocks in an order that sews the same picture with fewer thread changes and shorter
/// travel: a block may go earlier when nothing sewn before it in the layers overlaps it; of those
/// that may go next, one of the thread already in the needle (nearest first), else the first in
/// the layers. Stops (appliqué) keep their place among their own object's blocks.
pub fn sew_order(blocks: Vec<Block>) -> Vec<Block> {
    let n = blocks.len();
    if n < 3 {
        return blocks;
    }
    let boxes: Vec<Rect> = blocks.iter().map(bbox).collect();
    let pad = 0.3 * MM;
    let overlaps = |i: usize, j: usize| {
        let (a, b) = (boxes[i], boxes[j]);
        a.x0 - pad < b.x1 && b.x0 - pad < a.x1 && a.y0 - pad < b.y1 && b.y0 - pad < a.y1
    };
    let mut done = vec![false; n];
    let mut out: Vec<Block> = Vec::with_capacity(n);
    let mut order: Vec<usize> = vec![];
    let mut thread: Option<crate::model::Rgba> = None;
    let mut at: Option<Point> = None;
    for _ in 0..n {
        let ready: Vec<usize> = (0..n).filter(|&j| !done[j] && (0..j).all(|k| done[k] || !overlaps(k, j))).collect();
        let pick = ready
            .iter()
            .copied()
            .filter(|&j| Some(blocks[j].color) == thread && !blocks[j].stop)
            .min_by(|&a, &b| {
                let d = |j: usize| at.map(|p| blocks[j].pts.first().map(|q| q.0.distance(p)).unwrap_or(0.0)).unwrap_or(0.0);
                d(a).partial_cmp(&d(b)).unwrap_or(std::cmp::Ordering::Equal)
            })
            .or_else(|| ready.first().copied());
        let Some(j) = pick else { break };
        done[j] = true;
        order.push(j);
        thread = Some(blocks[j].color);
        at = blocks[j].pts.last().map(|p| p.0);
    }
    // Anything left (none should be) in the layers' order.
    for (j, d) in done.iter().enumerate() {
        if !d {
            order.push(j);
        }
    }
    let mut slots: Vec<Option<Block>> = blocks.into_iter().map(Some).collect();
    for j in order {
        if let Some(b) = slots[j].take() {
            out.push(b);
        }
    }
    out
}
