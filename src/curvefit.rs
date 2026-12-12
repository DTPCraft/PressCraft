//! Curves fitted back to outlines made of many short straight pieces («Contornear trazado»,
//! «Crear contornos», arrowheads and markers made from objects): the corners are found and stay
//! sharp, long straight stretches stay lines, and the smooth runs between them become a few
//! cubic Béziers (Philip Schneider's fitting, as Trace fits its outlines) within a small
//! tolerance of the outline.

use kurbo::{BezPath, PathEl, Point, Vec2};

/// A turn this sharp (radians) is always a corner.
const HARD_TURN: f64 = 0.6;
/// A turn at least this sharp is a corner when it stands out from its neighbours'.
const SOFT_TURN: f64 = 0.12;

/// `path` drawn again with few nodes: its curves flattened within a tenth of `tol`, then each
/// outline's smooth runs fitted with cubic Béziers within `tol` (its corners and long straight
/// stretches kept as they are).
pub fn fit(path: &BezPath, tol: f64) -> BezPath {
    let ft = tol / 10.0;
    let mut out = BezPath::new();
    for (pts, closed) in polylines(path, ft) {
        fit_outline(&pts, closed, tol, ft, &mut out);
    }
    out
}

/// Closed outlines given as polygons whose points lie within `ft` of the shape they come from,
/// fitted within `tol`.
pub fn fit_polygons(polys: &[Vec<[f64; 2]>], tol: f64, ft: f64) -> BezPath {
    let mut out = BezPath::new();
    for c in polys {
        let pts: Vec<Point> = c.iter().map(|p| Point::new(p[0], p[1])).collect();
        fit_outline(&pts, true, tol, ft, &mut out);
    }
    out
}

/// How many nodes a path has (each segment's end, and each outline's start).
pub fn node_count(path: &BezPath) -> usize {
    let mut n = 0;
    let mut start: Option<Point> = None;
    let mut last = Point::ZERO;
    for el in path.elements() {
        match el {
            PathEl::MoveTo(p) => {
                n += 1;
                start = Some(*p);
                last = *p;
            }
            PathEl::LineTo(p) | PathEl::QuadTo(_, p) | PathEl::CurveTo(_, _, p) => {
                n += 1;
                last = *p;
            }
            // A closing segment that ends where the outline started adds no node.
            PathEl::ClosePath => {
                if start.is_some_and(|s| s.distance(last) < 1e-9) {
                    n -= 1;
                }
            }
        }
    }
    n
}

/// The path's outlines as points (curves flattened within `ft`), each closed or open.
fn polylines(path: &BezPath, ft: f64) -> Vec<(Vec<Point>, bool)> {
    let mut out = vec![];
    let mut cur: Vec<Point> = vec![];
    let mut start = Point::ZERO;
    kurbo::flatten(path.elements().iter().copied(), ft, |el| match el {
        PathEl::MoveTo(p) => {
            if cur.len() > 1 {
                out.push((std::mem::take(&mut cur), false));
            }
            cur.clear();
            cur.push(p);
            start = p;
        }
        PathEl::LineTo(p) => {
            if cur.is_empty() {
                cur.push(start);
            }
            cur.push(p);
        }
        PathEl::ClosePath => {
            if cur.len() > 1 {
                out.push((std::mem::take(&mut cur), true));
            }
            cur.clear();
        }
        _ => {}
    });
    if cur.len() > 1 {
        out.push((cur, false));
    }
    out
}

/// Points closer than a quarter of `ft` merged, and points on the straight line between their
/// neighbours left out (a boolean operation splits straight edges where others cross them).
fn clean(raw: &[Point], closed: bool, ft: f64) -> Vec<Point> {
    let eps = ft * 0.25;
    let mut v: Vec<Point> = Vec::with_capacity(raw.len());
    for &p in raw {
        if v.last().is_none_or(|q| q.distance(p) > eps) {
            v.push(p);
        }
    }
    if closed {
        while v.len() > 2 && v[0].distance(v[v.len() - 1]) <= eps {
            v.pop();
        }
    }
    let n = v.len();
    if n < 3 {
        return v;
    }
    let d = ft * 0.05;
    // Whether q lies on the straight way from p to r (and between them).
    let flat = |p: Point, q: Point, r: Point| {
        let base = r - p;
        let l2 = base.hypot2();
        if l2 < 1e-24 {
            return false;
        }
        let along = (q - p).dot(base);
        (q - p).cross(base).abs() / l2.sqrt() <= d && along > 0.0 && along < l2
    };
    if !closed {
        let mut out = vec![v[0]];
        for i in 1..n - 1 {
            if !flat(*out.last().unwrap_or(&v[0]), v[i], v[i + 1]) {
                out.push(v[i]);
            }
        }
        out.push(v[n - 1]);
        return out;
    }
    // A closed outline starts at its sharpest point, so the pass never drops where it starts.
    let sharp = (0..n)
        .max_by(|&a, &b| {
            let s = |i: usize| (v[i] - v[(i + n - 1) % n]).cross(v[(i + 1) % n] - v[i]).abs();
            s(a).total_cmp(&s(b))
        })
        .unwrap_or(0);
    let ring: Vec<Point> = (0..n).map(|k| v[(sharp + k) % n]).collect();
    let mut out = vec![ring[0]];
    for i in 1..n {
        let next = if i + 1 < n { ring[i + 1] } else { ring[0] };
        if !flat(*out.last().unwrap_or(&ring[0]), ring[i], next) {
            out.push(ring[i]);
        }
    }
    if out.len() >= 3 {
        out
    } else {
        ring
    }
}

/// One outline fitted into `out`: corners, straight stretches and the smooth runs between them.
fn fit_outline(raw: &[Point], closed: bool, tol: f64, ft: f64, out: &mut BezPath) {
    let pts = clean(raw, closed, ft);
    let n = pts.len();
    if n < 2 || (closed && n < 3) {
        if n >= 2 {
            out.move_to(pts[0]);
            out.line_to(pts[1]);
        }
        return;
    }
    let first = out.elements().len();
    // Segment j runs from point j to point j + 1 (a closed outline's last one back to 0).
    let m = if closed { n } else { n - 1 };
    let seg = |j: usize| pts[(j + 1) % n] - pts[j];
    let len: Vec<f64> = (0..m).map(|j| seg(j).hypot()).collect();
    let prev_seg = |i: usize| -> Option<usize> {
        if i > 0 {
            Some(i - 1)
        } else {
            closed.then_some(m - 1)
        }
    };
    let next_seg = |i: usize| -> Option<usize> { (i < m).then_some(i) };
    // How much the outline turns at each point (radians, signed).
    let theta: Vec<f64> = (0..n)
        .map(|i| match (prev_seg(i), next_seg(i)) {
            (Some(a), Some(b)) => {
                let (a, b) = (seg(a), seg(b));
                a.cross(b).atan2(a.dot(b))
            }
            _ => 0.0,
        })
        .collect();
    let around = |i: usize, d: isize| -> Option<usize> {
        let j = i as isize + d;
        if closed {
            Some(j.rem_euclid(n as isize) as usize)
        } else {
            (j >= 0 && j < n as isize).then_some(j as usize)
        }
    };
    // Corners: a sharp turn, or one that stands out from its neighbours' (a smooth curve
    // flattened finely turns little at each point, and about as much as the points beside it).
    let mut corner = vec![false; n];
    for i in 0..n {
        let (Some(a), Some(b)) = (prev_seg(i), next_seg(i)) else { continue };
        let t = theta[i].abs();
        let near = [-1isize, 1].iter().filter_map(|d| around(i, *d)).map(|j| theta[j].abs()).fold(0.0, f64::max);
        let long = len[a].max(len[b]);
        if t >= HARD_TURN || (t >= SOFT_TURN && t > 2.5 * near && t * long > 16.0 * ft) {
            corner[i] = true;
        }
    }
    // Straight stretches: a segment much longer than its neighbours on the same smooth run.
    let mut line = vec![false; m];
    for j in 0..m {
        let before = if corner[j] { 0.0 } else { prev_seg(j).map(|k| len[k]).unwrap_or(0.0) };
        let end = (j + 1) % n;
        let after = if corner[end] || (!closed && j + 1 >= m) { 0.0 } else { len[(j + 1) % m] };
        if len[j] > 3.0 * tol && len[j] >= 4.0 * before.max(after) {
            line[j] = true;
        }
    }
    let mut brk = corner.clone();
    for j in 0..m {
        if line[j] {
            brk[j] = true;
            brk[(j + 1) % n] = true;
        }
    }
    if !closed {
        brk[0] = true;
        brk[n - 1] = true;
    }
    let bps: Vec<usize> = (0..n).filter(|i| brk[*i]).collect();
    if bps.is_empty() {
        // A smooth closed outline: from its sharpest bend, in two halves.
        let curv = |i: usize| theta[i].abs() / (len[(i + m - 1) % m] + len[i % m]).max(1e-12);
        let s = (0..n).max_by(|a, b| curv(*a).total_cmp(&curv(*b))).unwrap_or(0);
        let ring: Vec<Point> = (0..=n).map(|k| pts[(s + k) % n]).collect();
        // The half way round, by length.
        let total: f64 = len.iter().sum();
        let mut acc = 0.0;
        let mut h = n / 2;
        for k in 0..n {
            acc += len[(s + k) % m];
            if acc >= total / 2.0 {
                h = (k + 1).clamp(1, n - 1);
                break;
            }
        }
        let t0 = bessel(ring[n - 1], ring[0], ring[1]);
        let th = bessel(ring[h - 1], ring[h], ring[h + 1]);
        out.move_to(ring[0]);
        fit_run(&ring[..=h], t0, -th, tol, out);
        fit_run(&ring[h..], th, -t0, tol, out);
        out.close_path();
        guard(raw, closed, tol, first, out);
        return;
    }
    // The runs from one break to the next (round to the first one when closed).
    let runs: Vec<(usize, usize)> = if closed {
        (0..bps.len()).map(|k| (bps[k], if k + 1 < bps.len() { bps[k + 1] } else { bps[0] + n })).collect()
    } else {
        bps.windows(2).map(|w| (w[0], w[1])).collect()
    };
    out.move_to(pts[bps[0]]);
    for (a, b) in runs {
        let run: Vec<Point> = (a..=b).map(|k| pts[k % n]).collect();
        if run.len() == 2 {
            out.line_to(run[1]);
            continue;
        }
        // The end tangents: along the straight stretch it runs into smoothly, else its own.
        let (ia, ib) = (a % n, b % n);
        let t1 = match prev_seg(ia) {
            Some(k) if line[k] && !corner[ia] => seg(k).normalize(),
            _ => end_tangent(&run),
        };
        let t2 = match next_seg(ib) {
            Some(k) if line[k] && !corner[ib] => -seg(k).normalize(),
            _ => {
                let back: Vec<Point> = run.iter().rev().copied().collect();
                end_tangent(&back)
            }
        };
        fit_run(&run, t1, t2, tol, out);
    }
    if closed {
        out.close_path();
    }
    guard(raw, closed, tol, first, out);
}

/// A fit that strays from the outline's box (a wild curve) gives way to the outline itself.
fn guard(raw: &[Point], closed: bool, tol: f64, first: usize, out: &mut BezPath) {
    let mut bb = kurbo::Rect::from_points(raw[0], raw[0]);
    for p in raw {
        bb = bb.union_pt(*p);
    }
    let slack = (tol * 4.0).max(1e-6);
    let bb = bb.inflate(slack, slack);
    // The curves themselves (not their handles) have to stay inside.
    let mut tame = true;
    let mut last = Point::ZERO;
    for el in &out.elements()[first..] {
        match el {
            PathEl::MoveTo(p) | PathEl::LineTo(p) | PathEl::QuadTo(_, p) => {
                tame &= bb.contains(*p);
                last = *p;
            }
            PathEl::CurveTo(a, b, p) => {
                let c = kurbo::CubicBez::new(last, *a, *b, *p);
                tame &= [0.25, 0.5, 0.75, 1.0].iter().all(|t| bb.contains(kurbo::ParamCurve::eval(&c, *t)));
                last = *p;
            }
            PathEl::ClosePath => {}
        }
    }
    if tame {
        return;
    }
    let mut keep: Vec<PathEl> = out.elements()[..first].to_vec();
    keep.push(PathEl::MoveTo(raw[0]));
    for p in &raw[1..] {
        keep.push(PathEl::LineTo(*p));
    }
    if closed {
        keep.push(PathEl::ClosePath);
    }
    *out = BezPath::from_vec(keep);
}

/// The direction a run of points leaves its first point: the chord to the next point turned by
/// the share of the bend there that belongs to it (as on the circle through three points).
fn end_tangent(p: &[Point]) -> Vec2 {
    let d1 = p[1] - p[0];
    let l1 = d1.hypot();
    if p.len() < 3 || l1 < 1e-12 {
        return unit(d1);
    }
    let d2 = p[2] - p[1];
    let l2 = d2.hypot();
    if l2 < 1e-12 {
        return d1 / l1;
    }
    let turn = d1.cross(d2).atan2(d1.dot(d2));
    let r = -turn * l1 / (l1 + l2);
    let (s, c) = r.sin_cos();
    let u = d1 / l1;
    Vec2::new(u.x * c - u.y * s, u.x * s + u.y * c)
}

/// The direction of travel through `b` (Bessel's tangent: the nearer neighbour counts more).
fn bessel(a: Point, b: Point, c: Point) -> Vec2 {
    let (d1, d2) = (b - a, c - b);
    let (l1, l2) = (d1.hypot(), d2.hypot());
    if l1 < 1e-12 || l2 < 1e-12 {
        return unit(c - a);
    }
    unit(d1 * (l2 / (l1 * (l1 + l2))) + d2 * (l1 / (l2 * (l1 + l2))))
}

fn unit(v: Vec2) -> Vec2 {
    let l = v.hypot();
    if l > 1e-12 {
        v / l
    } else {
        Vec2::new(1.0, 0.0)
    }
}

/// A run of points (each a corner of the outline's polygon, within its tolerance of the real
/// outline) fitted with as few cubics as it takes: from each point on, the longest stretch one
/// cubic fits (found by halving), the next one going on with the same tangent. The chords'
/// middles count too, so a curve can't bulge between two points far apart.
fn fit_run(run: &[Point], t1: Vec2, t2: Vec2, tol: f64, out: &mut BezPath) {
    let mut lens: Vec<f64> = run.windows(2).map(|w| w[0].distance(w[1])).collect();
    lens.sort_by(|a, b| a.total_cmp(b));
    let typical = lens.get(lens.len() / 2).copied().unwrap_or(1.0).max(1e-9);
    let mut samples: Vec<Point> = Vec::with_capacity(run.len() * 2);
    // Where each of the run's points is among the samples.
    let mut at: Vec<usize> = Vec::with_capacity(run.len());
    samples.push(run[0]);
    at.push(0);
    for w in run.windows(2) {
        let l = w[0].distance(w[1]);
        let k = ((l / typical).ceil() as usize).clamp(2, 16);
        for s in 1..=k {
            samples.push(w[0].lerp(w[1], s as f64 / k as f64));
        }
        at.push(samples.len() - 1);
    }
    let n = run.len();
    // The direction back into the run from its point `j`, and on from it.
    let back = |j: usize| if j + 1 >= n { unit(t2) } else { -bessel(run[j - 1], run[j], run[j + 1]) };
    let on = |j: usize| if j == 0 { unit(t1) } else { -back(j) };
    let span = |a: usize, b: usize| one_cubic(&samples[at[a]..=at[b]], on(a), back(b), tol);
    // Each piece: the point it ends at, and its cubic (none: straight there).
    let mut pieces: Vec<(usize, Option<[Point; 4]>)> = vec![];
    let mut i = 0;
    while i + 1 < n {
        let Some(mut best) = span(i, i + 1) else {
            // Not even to the next point: straight there (on the outline's polygon).
            pieces.push((i + 1, None));
            i += 1;
            continue;
        };
        let mut j = i + 1;
        if j + 1 < n {
            if let Some(b) = span(i, n - 1) {
                best = b;
                j = n - 1;
            } else {
                let (mut lo, mut hi) = (j, n - 1);
                while hi - lo > 1 {
                    let mid = (lo + hi) / 2;
                    match span(i, mid) {
                        Some(b) => {
                            best = b;
                            lo = mid;
                        }
                        None => hi = mid,
                    }
                }
                j = lo;
            }
        }
        pieces.push((j, Some(best)));
        i = j;
    }
    // Evened out: as many pieces (or one fewer) of about the same length, when they fit, so the
    // nodes spread evenly instead of leaving a sliver at the end.
    let k = pieces.len();
    if k >= 2 && pieces.iter().all(|p| p.1.is_some()) {
        let mut acc = vec![0.0; n];
        for m in 1..n {
            acc[m] = acc[m - 1] + run[m - 1].distance(run[m]);
        }
        'even: for parts in [k - 1, k] {
            if parts < 2 {
                continue;
            }
            let mut even = vec![];
            let mut from = 0;
            for q in 1..=parts {
                let to = if q == parts {
                    n - 1
                } else {
                    let target = acc[n - 1] * q as f64 / parts as f64;
                    let p = acc.partition_point(|v| *v < target).min(n - 1);
                    if p > 0 && target - acc[p - 1] < acc[p] - target { p - 1 } else { p }
                };
                if to <= from || (q < parts && to >= n - 1) {
                    continue 'even;
                }
                let Some(b) = span(from, to) else { continue 'even };
                even.push((to, Some(b)));
                from = to;
            }
            pieces = even;
            break;
        }
    }
    for (j, p) in pieces {
        match p {
            Some(b) => push_cubic(b, tol, out),
            None => out.line_to(run[j]),
        }
    }
}

/// Philip Schneider's curve fitting (Graphics Gems, 1990): one cubic through the points with the
/// given end tangents (`t2` pointing back from the last point) by least squares, re-parameterised
/// with Newton's method; when it stays within `tol` of every point.
fn one_cubic(pts: &[Point], t1: Vec2, t2: Vec2, tol: f64) -> Option<[Point; 4]> {
    let n = pts.len();
    if n < 2 {
        return None;
    }
    if n == 2 {
        return Some([pts[0], pts[0].lerp(pts[1], 1.0 / 3.0), pts[0].lerp(pts[1], 2.0 / 3.0), pts[1]]);
    }
    let tol2 = tol * tol;
    let mut u = chord_params(pts);
    let mut bez = generate(pts, &u, t1, t2);
    let mut err = max_error(pts, &bez, &u);
    if err > tol2 && err <= tol2 * 2500.0 {
        for _ in 0..8 {
            u = reparameterize(pts, &u, &bez);
            bez = generate(pts, &u, t1, t2);
            err = max_error(pts, &bez, &u);
            if err <= tol2 {
                break;
            }
        }
    }
    (err <= tol2).then_some(bez)
}

fn chord_params(pts: &[Point]) -> Vec<f64> {
    let mut u = Vec::with_capacity(pts.len());
    u.push(0.0);
    for i in 1..pts.len() {
        let d = u[i - 1] + (pts[i] - pts[i - 1]).hypot();
        u.push(d);
    }
    let total = *u.last().unwrap_or(&1.0);
    if total > 0.0 {
        for v in &mut u {
            *v /= total;
        }
    }
    u
}

fn bez_at(b: &[Point; 4], t: f64) -> Point {
    let mt = 1.0 - t;
    let (a, c, d, e) = (mt * mt * mt, 3.0 * mt * mt * t, 3.0 * mt * t * t, t * t * t);
    Point::new(a * b[0].x + c * b[1].x + d * b[2].x + e * b[3].x, a * b[0].y + c * b[1].y + d * b[2].y + e * b[3].y)
}

/// The cubic from the first point to the last with the given end tangents whose handle lengths
/// fit the points best (least squares).
fn generate(pts: &[Point], u: &[f64], t1: Vec2, t2: Vec2) -> [Point; 4] {
    let (p0, p3) = (pts[0], pts[pts.len() - 1]);
    let (mut c00, mut c01, mut c11, mut x0, mut x1) = (0.0, 0.0, 0.0, 0.0, 0.0);
    for (p, &t) in pts.iter().zip(u) {
        let mt = 1.0 - t;
        let (b0, b1, b2, b3) = (mt * mt * mt, 3.0 * mt * mt * t, 3.0 * mt * t * t, t * t * t);
        let (a1, a2) = (t1 * b1, t2 * b2);
        c00 += a1.dot(a1);
        c01 += a1.dot(a2);
        c11 += a2.dot(a2);
        let tmp = p.to_vec2() - (p0.to_vec2() * (b0 + b1) + p3.to_vec2() * (b2 + b3));
        x0 += a1.dot(tmp);
        x1 += a2.dot(tmp);
    }
    let det = c00 * c11 - c01 * c01;
    let seg = (p3 - p0).hypot();
    let (mut al1, mut al2) = if det.abs() > 1e-12 { ((x0 * c11 - x1 * c01) / det, (c00 * x1 - c01 * x0) / det) } else { (seg / 3.0, seg / 3.0) };
    let eps = 1e-6 * seg;
    // Handles pointing backwards, or far longer than the curve could need, are a failed fit:
    // a third of the chord each instead (the split that follows sorts it out).
    if al1 < eps || al2 < eps || !al1.is_finite() || !al2.is_finite() || al1 > 4.0 * seg || al2 > 4.0 * seg {
        al1 = seg / 3.0;
        al2 = seg / 3.0;
    }
    [p0, p0 + t1 * al1, p3 + t2 * al2, p3]
}

/// The greatest squared distance from a point to where the curve is at its parameter.
fn max_error(pts: &[Point], b: &[Point; 4], u: &[f64]) -> f64 {
    (1..pts.len() - 1).map(|i| (bez_at(b, u[i]) - pts[i]).hypot2()).fold(0.0, f64::max)
}

fn reparameterize(pts: &[Point], u: &[f64], b: &[Point; 4]) -> Vec<f64> {
    let d1 = [b[1] - b[0], b[2] - b[1], b[3] - b[2]].map(|v| v * 3.0);
    let d2 = [d1[1] - d1[0], d1[2] - d1[1]].map(|v| v * 2.0);
    pts.iter()
        .zip(u)
        .map(|(p, &t)| {
            let q = bez_at(b, t);
            let mt = 1.0 - t;
            let q1 = d1[0] * (mt * mt) + d1[1] * (2.0 * mt * t) + d1[2] * (t * t);
            let q2 = d2[0] * mt + d2[1] * t;
            let diff = q - *p;
            let num = diff.dot(q1);
            let den = q1.dot(q1) + diff.dot(q2);
            if den.abs() < 1e-12 {
                t
            } else {
                (t - num / den).clamp(0.0, 1.0)
            }
        })
        .collect()
}

/// A fitted cubic, or a line when it runs straight (its handles on the chord, within a fraction
/// of the tolerance).
fn push_cubic(b: [Point; 4], tol: f64, out: &mut BezPath) {
    let chord = b[3] - b[0];
    let len = chord.hypot();
    if len < 1e-12 {
        out.curve_to(b[1], b[2], b[3]);
        return;
    }
    let nrm = Vec2::new(-chord.y, chord.x) / len;
    let lin = tol * 0.5;
    let (d1, d2) = ((b[1] - b[0]).dot(nrm).abs(), (b[2] - b[0]).dot(nrm).abs());
    let (s1, s2) = ((b[1] - b[0]).dot(chord) / (len * len), (b[2] - b[0]).dot(chord) / (len * len));
    if d1 < lin && d2 < lin && (-0.05..=1.05).contains(&s1) && (-0.05..=1.05).contains(&s2) {
        out.line_to(b[3]);
    } else {
        out.curve_to(b[1], b[2], b[3]);
    }
}

/// The greatest distance from any point of `a` to `b` (both flattened within `ft`): how far `a`
/// strays from `b`.
pub fn stray(a: &BezPath, b: &BezPath, ft: f64) -> f64 {
    let pa: Vec<Point> = polylines(a, ft).into_iter().flat_map(|(p, _)| p).collect();
    let segs: Vec<(Point, Point)> = polylines(b, ft)
        .into_iter()
        .flat_map(|(p, closed)| {
            let n = p.len();
            let m = if closed { n } else { n.saturating_sub(1) };
            (0..m).map(move |j| (p[j], p[(j + 1) % n])).collect::<Vec<_>>()
        })
        .collect();
    let mut worst: f64 = 0.0;
    for p in pa {
        let mut best = f64::MAX;
        for &(s, e) in &segs {
            let d = e - s;
            let l2 = d.hypot2();
            let t = if l2 > 0.0 { ((p - s).dot(d) / l2).clamp(0.0, 1.0) } else { 0.0 };
            best = best.min((p - (s + d * t)).hypot2());
        }
        worst = worst.max(best);
    }
    worst.sqrt()
}

impl crate::app::App {
    /// PRESSCRAFT_TEST=outlinefit: a circle, an ellipse, a rounded rectangle, an S curve with
    /// round ends, a dashed one, a zigzag with round joins and a text; then (`convert`) their lines
    /// as outlines («Contornear trazado») and the text's letters («Crear contornos»), all chosen
    /// with the node tool so their nodes show.
    pub(crate) fn test_outline_fit(&mut self, convert: bool) {
        use crate::model::*;
        if convert {
            let Some(tab) = self.tab() else { return };
            let mut lines = vec![];
            let mut texts = vec![];
            if let Some(p) = tab.pages().get(tab.page) {
                for n in p.layers.iter().flat_map(|l| l.children.iter()) {
                    match n.kind {
                        Kind::Text(_) => texts.push(n.id),
                        Kind::Shape(_) => lines.push(n.id),
                        _ => {}
                    }
                }
            }
            if let Some(t) = self.tab_mut() {
                t.sel = lines;
            }
            self.expand_stroke();
            let mut all = self.tab().map(|t| t.sel.clone()).unwrap_or_default();
            if let Some(t) = self.tab_mut() {
                t.sel = texts;
            }
            self.create_outlines();
            all.extend(self.tab().map(|t| t.sel.clone()).unwrap_or_default());
            if let Some(t) = self.tab_mut() {
                t.sel = all;
            }
            self.set_tool(crate::tools::Tool::Node);
            return;
        }
        self.set_persona(crate::app::Persona::Vector);
        self.set_tool(crate::tools::Tool::Move);
        let Some(tab) = self.tab_mut() else { return };
        let page = tab.page;
        if let Some(pg) = tab.pages_mut().get_mut(page) {
            for l in &mut pg.layers {
                l.children.clear();
            }
        }
        let ink = Rgba::hex(0x1C3D6E);
        let line = |w: f64| StrokeStyle::solid(ink, w);
        let mut round = line(14.0);
        round.cap = Cap::Round;
        round.join = Join::Round;
        let mut dashed = line(6.0);
        dashed.dash = vec![3.0, 2.0];
        dashed.cap = Cap::Round;
        let path = |d: &str| Geom::Path(VPath::from_bez(&BezPath::from_svg(d).unwrap_or_default()));
        let s_curve = "M0 80 C40 -10 120 -10 150 50 S260 120 300 20";
        let items = [
            ("Círculo", Geom::Ellipse { w: 120.0, h: 120.0 }, line(12.0), (40.0, 50.0)),
            ("Elipse", Geom::Ellipse { w: 170.0, h: 100.0 }, line(8.0), (210.0, 60.0)),
            ("Rectángulo redondeado", Geom::Rect { w: 170.0, h: 110.0, r: 24.0, rc: None, ck: None }, line(8.0), (420.0, 55.0)),
            ("Curva en S", path(s_curve), round.clone(), (40.0, 230.0)),
            ("Curva con guiones", path(s_curve), dashed, (360.0, 230.0)),
            ("Zigzag", path("M0 60 L50 0 L100 60 L150 0 L200 60"), round, (40.0, 400.0)),
        ];
        for (name, geom, stroke, at) in items {
            let id = tab.doc.new_id();
            tab.insert(page, Node::new(id, name, Kind::Shape(ShapeData { geom, fill: Paint::None, stroke, xf: Xf::translate(at.0, at.1), frame: false })));
        }
        let cf = CharFmt { family: crate::text::DEFAULT_FAMILY.into(), style: "Regular".into(), size: 72.0, color: ink, ..CharFmt::default() };
        let (text, _) = crate::sample::text_node(&mut tab.doc, "Texto", 300.0, 380.0, 300.0, 110.0, vec![Para::new("Curvas", "[Párrafo básico]", cf, ParaFmt::default())], 1);
        tab.insert(page, text);
        tab.sel.clear();
        tab.touch();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn circle_poly(c: Point, r: f64, ft: f64) -> Vec<[f64; 2]> {
        let path = kurbo::Shape::to_path(&kurbo::Circle::new(c, r), 1e-4);
        polylines(&path, ft).remove(0).0.iter().map(|p| [p.x, p.y]).collect()
    }

    #[test]
    fn circle_becomes_few_curves() {
        let ft = 0.004;
        let poly = circle_poly(Point::new(100.0, 100.0), 60.0, ft);
        let fitted = fit_polygons(&[poly.clone()], 0.04, ft);
        let exact = kurbo::Shape::to_path(&kurbo::Circle::new((100.0, 100.0), 60.0), 1e-5);
        let nodes = node_count(&fitted);
        let err = stray(&fitted, &exact, 0.002).max(stray(&exact, &fitted, 0.002));
        assert!(poly.len() > 100, "{}", poly.len());
        assert!(nodes <= 8, "{nodes} nodes");
        assert!(err < 0.06, "{err}");
    }

    #[test]
    fn rounded_rectangle_keeps_lines() {
        let rr = kurbo::Shape::to_path(&kurbo::RoundedRect::new(0.0, 0.0, 200.0, 120.0, 20.0), 1e-5);
        let fitted = fit(&rr, 0.04);
        let lines = fitted.elements().iter().filter(|e| matches!(e, PathEl::LineTo(_))).count();
        let nodes = node_count(&fitted);
        let err = stray(&fitted, &rr, 0.002).max(stray(&rr, &fitted, 0.002));
        assert!(nodes <= 10, "{nodes} nodes: {:?}", fitted.elements());
        assert!(lines >= 4, "{lines} lines");
        assert!(err < 0.06, "{err}");
    }

    #[test]
    fn polygons_keep_their_corners() {
        let mut star = BezPath::new();
        for i in 0..10 {
            let a = i as f64 * std::f64::consts::PI / 5.0;
            let r = if i % 2 == 0 { 50.0 } else { 20.0 };
            let p = Point::new(r * a.cos(), r * a.sin());
            if i == 0 {
                star.move_to(p);
            } else {
                star.line_to(p);
            }
        }
        star.close_path();
        let fitted = fit(&star, 0.04);
        assert_eq!(node_count(&fitted), 10);
        assert!(fitted.elements().iter().all(|e| !matches!(e, PathEl::CurveTo(..))));
    }
}
