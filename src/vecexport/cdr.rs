//! CorelDRAW drawings (CDR), every page in one file.
//!
//! X3 (version 13) is a plain RIFF file (`RIFF … CDRD`); X4 and X5 (versions 14 and 15) are ZIP
//! containers holding the RIFF data as `content/riffData.cdr` together with the thumbnails and
//! metadata files CorelDRAW writes (`metadata/…`, `color/…`, `links.xml`).
//!
//! The RIFF data follows what CorelDRAW X5 itself writes (checked record by record against files
//! CorelDRAW saved): `vrsn`, a compressed list (`LIST cmpr`, zlib with a table of block lengths)
//! holding the bitmaps (`LIST bmpt`), and a second one with the document (`LIST doc`: `mcfg`
//! settings, fills `fild`, outlines `outl`), the master page with its Guides, Desktop and Grid
//! layers, and the pages (`LIST page` › `LIST gobj` › `LIST layr`), each page with its size (`loda`
//! argument 0x4aba). Objects are `LIST obj` with `flgs`, `bbox`, `obbx`, `usdn` and a `LIST lgob`
//! holding the `loda` record (its argument table: geometry 0x1e, fill 0x14, outline 0x0a), the
//! fill transform `ftil` and the transform list `trfl` › `trfd`. Coordinates are 1/254000 inch,
//! y up, from the page centre; objects are listed topmost first.
//!
//! What is written: paths as curves (Béziers, compound paths with holes; non-zero fills that an
//! even-odd fill would show differently are made even-odd outlines), solid fills and outlines in
//! RGB or CMYK, outline widths, caps, joins and dash patterns (CorelDRAW's dashes are whole
//! multiples of the width; other patterns become separate dashes), two-colour linear and radial
//! gradients as native fountain fills where CorelDRAW's fountain (spread over the object's box)
//! matches them, other gradients as bands, pictures as bitmap objects (24-bit RGB), named
//! top-level groups as layers, and every page with its own size. Transparency is flattened
//! (or rasterized) before, as for the other formats here.
//!
//! The model of the page as Corel objects (`corel_page`) is shared with the CMX writer.

use super::*;
use std::collections::HashMap;
use std::io::Write as _;

// =============================================================================================
// The page as Corel objects (CDR and CMX)

/// A colour as Corel files hold it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum CColor {
    Rgb([u8; 3]),
    /// Percentages (0–100).
    Cmyk([u8; 4]),
}

pub(super) fn ccolor(c: Rgb, o: &VecOptions) -> CColor {
    match o.color {
        ColorMode::Rgb => CColor::Rgb(rgb8(c)),
        ColorMode::Cmyk => CColor::Cmyk(to_cmyk(c, o.to_cmyk.as_ref()).map(|v| (v * 100.0).round().clamp(0.0, 100.0) as u8)),
        ColorMode::Gray => CColor::Cmyk([0, 0, 0, ((1.0 - to_gray(c)) * 100.0).round().clamp(0.0, 100.0) as u8]),
    }
}

/// A two-colour fountain fill, spread over the object's bounding box as CorelDRAW does.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Fountain {
    pub radial: bool,
    /// Linear: the direction (degrees, counter-clockwise, y up) from the first colour to the
    /// second.
    pub angle: f64,
    /// Radial: the edge pad (percent) that brings the circle in from the box's corners.
    pub edge: u16,
    /// Linear: the colour at the back end; radial: the colour outside.
    pub from: CColor,
    /// Linear: the colour at the front end; radial: the colour at the centre.
    pub to: CColor,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) enum CFill {
    Solid(CColor),
    Fountain(Fountain),
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct CLine {
    pub color: CColor,
    /// Points.
    pub width: f64,
    pub cap: Cap,
    pub join: Join,
    /// Dashes and gaps in line widths (empty: solid).
    pub dash: Vec<u16>,
}

pub(super) enum CObj {
    /// A path (page space, points, y down); filled with the even-odd rule.
    Curve { path: BezPath, fill: Option<CFill>, line: Option<CLine> },
    /// An upright picture over `rect` (page space), opaque.
    Bitmap { px: Arc<image::RgbaImage>, rect: Rect },
    /// Objects that make one thing (a gradient's bands), in drawing order.
    Group(Vec<CObj>),
}

pub(super) struct CLayer {
    pub name: String,
    /// In drawing order (bottom first).
    pub objs: Vec<CObj>,
}

pub(super) struct CPage {
    pub w: f64,
    pub h: f64,
    pub title: String,
    /// Bottom first.
    pub layers: Vec<CLayer>,
    /// The prepared items (for thumbnails).
    pub items: Vec<Item>,
}

/// A page as Corel objects. `max_dash`: the longest dash pattern the format holds; `max_nodes`:
/// the most nodes a curve holds (bigger ones are split).
pub(super) fn corel_page(sc: &Scene, o: &VecOptions, max_dash: usize, max_nodes: usize) -> CPage {
    let caps = Caps { opacity: false, image_alpha: false, image_any_xf: false, clipping: false };
    let items = prepare(sc, o, caps);
    let tol = o.tolerance.max(0.01);
    let mut runs: Vec<(usize, Vec<CObj>)> = vec![];
    for it in leaves(&items) {
        let mut objs = vec![];
        match it {
            Item::Path(p) => path_objs(p, tol, o, max_dash, &mut objs),
            Item::Image(im) => {
                let mut flat = vec![];
                flat_image(im, &mut flat);
                for f in flat {
                    if let Flat::Picture { px, xf } = f {
                        let rect = xf.transform_rect_bbox(Rect::new(0.0, 0.0, px.width() as f64, px.height() as f64));
                        if rect.width() > 1e-6 && rect.height() > 1e-6 {
                            objs.push(CObj::Bitmap { px, rect });
                        }
                    }
                }
            }
            Item::Group(_) => {}
        }
        if objs.is_empty() {
            continue;
        }
        let objs = objs.into_iter().flat_map(|o| split_large(o, tol, max_nodes)).collect();
        match runs.last_mut() {
            Some((l, v)) if *l == it.layer() => v.extend(objs),
            _ => runs.push((it.layer(), objs)),
        }
    }
    let mut layers = vec![];
    for (l, objs) in runs {
        let name = sc.layers.get(l).filter(|n| !n.is_empty()).cloned().unwrap_or_else(|| "Capa".to_string());
        layers.push(CLayer { name, objs });
    }
    if layers.is_empty() {
        layers.push(CLayer { name: "Capa 1".into(), objs: vec![] });
    }
    CPage { w: sc.w, h: sc.h, title: sc.title.clone(), layers, items }
}

fn node_count(path: &BezPath) -> usize {
    path.elements().iter().map(|e| if matches!(e, PathEl::CurveTo(..) | PathEl::QuadTo(..)) { 3 } else { 1 }).sum()
}

/// A filled area too big for one curve as horizontal strips (polygons, even-odd), each reaching a
/// little into the next so that no seam shows.
fn strips(path: &BezPath, tol: f64, max: usize, depth: u32) -> Vec<BezPath> {
    let polys = simple_area(&polygons(path, tol), true);
    let total: usize = polys.iter().map(|p| p.len() + 1).sum();
    if total <= max || depth > 6 {
        return if polys.is_empty() { vec![] } else { vec![poly_path(&polys)] };
    }
    let n = total * 5 / (max * 4) + 2;
    let bb = path.bounding_box();
    let h = bb.height() / n as f64;
    let mut out = vec![];
    for k in 0..n {
        let y0 = bb.y0 + k as f64 * h - if k > 0 { 0.05 } else { 0.0 };
        let y1 = if k + 1 == n { bb.y1 } else { bb.y0 + (k + 1) as f64 * h };
        let r = Rect::new(bb.x0 - 1.0, y0, bb.x1 + 1.0, y1);
        let clip = Arc::new(ClipShape { path: r.to_path(0.1), even_odd: false, rect: Some(r) });
        let piece = clip_area(&polys, true, &[clip], tol);
        if !piece.is_empty() {
            out.extend(strips(&poly_path(&piece), tol, max, depth + 1));
        }
    }
    out
}

/// A path's subpaths as open runs of at most `max` nodes (an outline too long for one curve).
fn line_runs(path: &BezPath, max: usize) -> Vec<BezPath> {
    let mut out = vec![];
    let mut cur = BezPath::new();
    let (mut n, mut last, mut start) = (0, Point::ZERO, Point::ZERO);
    let mut flush = |cur: &mut BezPath| {
        if cur.elements().len() > 1 {
            out.push(std::mem::take(cur));
        } else {
            cur.truncate(0);
        }
    };
    for el in path.elements() {
        let (seg, k, end) = match *el {
            PathEl::MoveTo(p) => {
                flush(&mut cur);
                cur.move_to(p);
                (n, last, start) = (1, p, p);
                continue;
            }
            PathEl::ClosePath => (PathEl::LineTo(start), 1, start),
            PathEl::LineTo(p) => (*el, 1, p),
            PathEl::QuadTo(_, p) | PathEl::CurveTo(_, _, p) => (*el, 3, p),
        };
        if n + k > max {
            flush(&mut cur);
            cur.move_to(last);
            n = 1;
        }
        cur.push(seg);
        n += k;
        last = end;
    }
    flush(&mut cur);
    out
}

/// A curve with more nodes than a curve holds (`max`), as several: each outer contour with the
/// holes in it (so even-odd fills stay right), packed into pieces small enough; a contour too
/// big alone becomes strips of its area and runs of its outline.
fn split_large(obj: CObj, tol: f64, max: usize) -> Vec<CObj> {
    let CObj::Curve { path, fill, line } = obj else { return vec![obj] };
    if node_count(&path) <= max {
        return vec![CObj::Curve { path, fill, line }];
    }
    let mut subs: Vec<BezPath> = vec![];
    for el in path.elements() {
        if matches!(el, PathEl::MoveTo(_)) || subs.is_empty() {
            subs.push(BezPath::new());
        }
        subs.last_mut().unwrap().push(*el);
    }
    let polys: Vec<Vec<Point>> = subs.iter().map(|s| polygons(s, tol).into_iter().next().unwrap_or_default()).collect();
    let boxes: Vec<Rect> = subs.iter().map(|s| s.bounding_box()).collect();
    // Which subpaths hold each one (a point of it inside them).
    let holders = |i: usize| -> Vec<usize> {
        let Some(&p) = polys[i].first() else { return vec![] };
        (0..subs.len())
            .filter(|&j| j != i && boxes[j].x0 <= boxes[i].x0 && boxes[j].y0 <= boxes[i].y0 && boxes[j].x1 >= boxes[i].x1 && boxes[j].y1 >= boxes[i].y1)
            .filter(|&j| polys[j].len() > 2 && inside(std::slice::from_ref(&polys[j]), true, p))
            .collect()
    };
    let held: Vec<Vec<usize>> = (0..subs.len()).map(holders).collect();
    // An outer contour (held by an even number) takes the holes whose innermost holder it is.
    let mut groups: Vec<Vec<usize>> = vec![];
    let mut group_of = vec![usize::MAX; subs.len()];
    for i in 0..subs.len() {
        if held[i].len() % 2 == 0 {
            group_of[i] = groups.len();
            groups.push(vec![i]);
        }
    }
    for i in 0..subs.len() {
        if held[i].len() % 2 == 1 {
            let parent = held[i].iter().copied().filter(|&j| held[j].len() + 1 == held[i].len()).min_by(|&a, &b| boxes[a].area().total_cmp(&boxes[b].area()));
            match parent.map(|j| group_of[j]).filter(|&g| g != usize::MAX) {
                Some(g) => groups[g].push(i),
                None => {
                    group_of[i] = groups.len();
                    groups.push(vec![i]);
                }
            }
        }
    }
    let mut out = vec![];
    let mut cur = BezPath::new();
    for g in groups {
        let mut part = BezPath::new();
        for &i in &g {
            part.extend(subs[i].elements().iter().copied());
        }
        let size = node_count(&part);
        if size > max {
            // Alone too big: its area in strips, its outline in runs.
            if fill.is_some() {
                for s in strips(&part, tol, max, 0) {
                    out.push(CObj::Curve { path: s, fill: fill.clone(), line: None });
                }
            }
            if line.is_some() {
                for r in line_runs(&part, max) {
                    out.push(CObj::Curve { path: r, fill: None, line: line.clone() });
                }
            }
            continue;
        }
        if !cur.elements().is_empty() && node_count(&cur) + size > max {
            out.push(CObj::Curve { path: std::mem::take(&mut cur), fill: fill.clone(), line: line.clone() });
        }
        cur.extend(part.elements().iter().copied());
    }
    if !cur.elements().is_empty() {
        out.push(CObj::Curve { path: cur, fill, line });
    }
    out
}

/// The path with every subpath closed (a fill closes them), and whether all already were.
fn closed_form(path: &BezPath) -> (BezPath, bool) {
    let mut out = BezPath::new();
    let mut open = false;
    let mut all = true;
    for el in path.elements() {
        match el {
            PathEl::MoveTo(_) => {
                if open {
                    out.close_path();
                    all = false;
                }
                open = true;
            }
            PathEl::ClosePath => open = false,
            _ => {}
        }
        out.push(*el);
    }
    if open {
        out.close_path();
        all = false;
    }
    (out, all)
}

/// The net area of polygons filled even-odd (outer contours and holes turn opposite ways).
fn net_area(polys: &[Vec<Point>]) -> f64 {
    polys
        .iter()
        .map(|p| {
            let n = p.len();
            (0..n).map(|i| p[i].to_vec2().cross(p[(i + 1) % n].to_vec2())).sum::<f64>() / 2.0
        })
        .sum::<f64>()
        .abs()
}

/// A fill as an even-odd shape: `None` when the path itself will do (it is even-odd, or the
/// non-zero rule covers the same area), else its area as even-odd polygons.
fn even_odd_form(path: &BezPath, even_odd: bool, tol: f64) -> Option<BezPath> {
    if even_odd {
        return None;
    }
    let polys = polygons(path, tol);
    if polys.len() < 2 {
        // One contour: the rules differ only where it crosses itself.
        let p = polys.first()?;
        if !self_crossing(p) {
            return None;
        }
    }
    let nz = simple_area(&polys, false);
    let eo = simple_area(&polys, true);
    let (a, b) = (net_area(&nz), net_area(&eo));
    if (a - b).abs() <= a.max(1e-9) * 1e-6 + 1e-6 {
        None
    } else {
        Some(poly_path(&nz))
    }
}

/// Whether a closed polygon crosses itself (pairs of edges that are not neighbours).
fn self_crossing(p: &[Point]) -> bool {
    let n = p.len();
    if n > 4000 {
        return true;
    }
    if n < 4 {
        return false;
    }
    for i in 0..n {
        let (a, b) = (p[i], p[(i + 1) % n]);
        for j in i + 2..n {
            if i == 0 && j == n - 1 {
                continue;
            }
            let (c, d) = (p[j], p[(j + 1) % n]);
            let d1 = (b - a).cross(c - a);
            let d2 = (b - a).cross(d - a);
            let d3 = (d - c).cross(a - c);
            let d4 = (d - c).cross(b - c);
            if d1 * d2 < 0.0 && d3 * d4 < 0.0 {
                return true;
            }
        }
    }
    false
}
fn path_objs(p: &PathItem, tol: f64, o: &VecOptions, max_dash: usize, out: &mut Vec<CObj>) {
    if p.path.elements().is_empty() {
        return;
    }
    let clips = active_clips(&p.clips, path_bounds(p));
    // The fill, kept back to be joined with a plain outline of the same path.
    let mut pending: Option<(BezPath, CFill, bool)> = None;
    if let Some(f) = &p.fill {
        let (shape, same) = if clips.is_empty() {
            let (closed, all_closed) = closed_form(&p.path);
            match even_odd_form(&closed, f.even_odd, tol) {
                Some(s) => (s, false),
                None => (closed, all_closed),
            }
        } else {
            (poly_path(&clip_area(&polygons(&p.path, tol), f.even_odd, &clips, tol)), false)
        };
        if !shape.elements().is_empty() {
            match &f.paint {
                Paint::Solid(c) => pending = Some((shape, CFill::Solid(ccolor(*c, o)), same)),
                Paint::Gradient(g) => match fountain(g, &shape, o) {
                    Some(fnt) => pending = Some((shape, CFill::Fountain(fnt), same)),
                    None => push_bands(g, &shape, tol, o, out),
                },
            }
        }
    }
    let flush = |pending: &mut Option<(BezPath, CFill, bool)>, out: &mut Vec<CObj>| {
        if let Some((path, fill, _)) = pending.take() {
            out.push(CObj::Curve { path, fill: Some(fill), line: None });
        }
    };
    if let Some(s) = &p.stroke {
        match (&s.paint, s.page_width()) {
            (Paint::Solid(c), Some(width)) if clips.is_empty() && width > 1e-6 => {
                let mut path = p.path.clone();
                let mut dash = vec![];
                let mut same = true;
                if let Some((d, off)) = s.page_dash().filter(|(d, _)| !d.is_empty()) {
                    if d.len() <= max_dash && dash_in_widths(&d, width, off) {
                        dash = d.iter().map(|v| (v / width).round().clamp(1.0, 1000.0) as u16).collect();
                    } else {
                        path = s.dashed(&p.path);
                        same = false;
                    }
                }
                let line = CLine { color: ccolor(*c, o), width, cap: s.cap, join: s.join, dash };
                match pending.take() {
                    Some((shape, fill, true)) if same => out.push(CObj::Curve { path: shape, fill: Some(fill), line: Some(line) }),
                    other => {
                        let mut other = other;
                        flush(&mut other, out);
                        if path.elements().len() > 1 {
                            out.push(CObj::Curve { path, fill: None, line: Some(line) });
                        }
                    }
                }
            }
            _ => {
                flush(&mut pending, out);
                let outline = s.outline(&p.path, tol);
                let polys = if clips.is_empty() { simple_area(&polygons(&outline, tol), false) } else { clip_area(&polygons(&outline, tol), false, &clips, tol) };
                let shape = poly_path(&polys);
                if shape.elements().is_empty() {
                    return;
                }
                match &s.paint {
                    Paint::Solid(c) => out.push(CObj::Curve { path: shape, fill: Some(CFill::Solid(ccolor(*c, o))), line: None }),
                    Paint::Gradient(g) => match fountain(g, &shape, o) {
                        Some(fnt) => out.push(CObj::Curve { path: shape, fill: Some(CFill::Fountain(fnt)), line: None }),
                        None => push_bands(g, &shape, tol, o, out),
                    },
                }
            }
        }
    }
    flush(&mut pending, out);
}

/// A gradient as flat bands cut to the (even-odd) shape, grouped.
fn push_bands(g: &Gradient, shape: &BezPath, tol: f64, o: &VecOptions, out: &mut Vec<CObj>) {
    let polys = polygons(shape, tol);
    let objs: Vec<CObj> = gradient_polygons(g, &polys, tol).into_iter().map(|(pieces, c)| CObj::Curve { path: poly_path(&pieces), fill: Some(CFill::Solid(ccolor(c, o))), line: None }).collect();
    if !objs.is_empty() {
        out.push(CObj::Group(objs));
    }
}

/// The two-colour fountain fill (spread over the shape's box) that draws a gradient exactly, if
/// there is one: a linear gradient whose colour changes evenly across the box, or a radial one
/// centred in the box whose colour changes evenly out to where CorelDRAW's circle ends.
fn fountain(g: &Gradient, shape: &BezPath, o: &VecOptions) -> Option<Fountain> {
    if !g.opaque() || g.xf.determinant().abs() < 1e-12 {
        return None;
    }
    let bb = shape.bounding_box();
    if bb.width() < 1e-6 || bb.height() < 1e-6 {
        return None;
    }
    // Whether the colour along t in [t0, t1] changes evenly (within a level of 8 bits).
    let even = |t0: f64, t1: f64| -> Option<(Rgb, Rgb)> {
        let (c0, _) = g.at(t0);
        let (c1, _) = g.at(t1);
        for k in 1..64 {
            let u = k as f64 / 64.0;
            let (c, _) = g.at(t0 + (t1 - t0) * u);
            for i in 0..3 {
                let lin = c0[i] + (c1[i] - c0[i]) * u as f32;
                if (lin - c[i]).abs() > 1.2 / 255.0 {
                    return None;
                }
            }
        }
        Some((c0, c1))
    };
    let corners = [Point::new(bb.x0, bb.y0), Point::new(bb.x1, bb.y0), Point::new(bb.x1, bb.y1), Point::new(bb.x0, bb.y1)];
    if !g.radial {
        let d = g.p1 - g.p0;
        let l2 = d.hypot2();
        if l2 < 1e-18 {
            return None;
        }
        // t(x) = x·gv + t0 in page space.
        let c = g.xf.inverse().as_coeffs();
        let gv = Vec2::new((c[0] * d.x + c[1] * d.y) / l2, (c[2] * d.x + c[3] * d.y) / l2);
        let t0 = ((c[4] - g.p0.x) * d.x + (c[5] - g.p0.y) * d.y) / l2;
        let len = gv.hypot();
        if len < 1e-12 {
            return None;
        }
        let n = gv / len;
        let (mut smin, mut smax) = (f64::MAX, f64::MIN);
        for p in &corners {
            let s = p.to_vec2().dot(n);
            smin = smin.min(s);
            smax = smax.max(s);
        }
        let (ta, tb) = (smin * len + t0, smax * len + t0);
        let (from, to) = even(ta, tb)?;
        Some(Fountain { radial: false, angle: (-n.y).atan2(n.x).to_degrees(), edge: 0, from: ccolor(from, o), to: ccolor(to, o) })
    } else {
        // Concentric circles only (no focal point), seen as circles on the page.
        let scale = similarity_scale(g.xf)?;
        if g.r0.abs() > 1e-9 || (g.p0 - g.p1).hypot() > 1e-9 * (1.0 + g.r1.abs()) || g.r1 <= 1e-9 {
            return None;
        }
        let centre = g.xf * g.p1;
        let r = g.r1 * scale;
        let mid = bb.center();
        if (centre.x - mid.x).abs() > bb.width() * 0.002 || (centre.y - mid.y).abs() > bb.height() * 0.002 {
            return None;
        }
        // CorelDRAW's circle reaches the box's corners, brought in by twice the edge pad.
        let half_diag = 0.5 * bb.width().hypot(bb.height());
        let want = 50.0 * (1.0 - r / half_diag);
        let edge = if want <= 0.0 { 0.0 } else { want.ceil() };
        if edge > 49.0 {
            return None;
        }
        let reach = half_diag * (1.0 - 2.0 * edge / 100.0);
        let (centre_c, outer_c) = even(0.0, reach / r)?;
        Some(Fountain { radial: true, angle: 0.0, edge: edge as u16, from: ccolor(outer_c, o), to: ccolor(centre_c, o) })
    }
}
// ---------------------------------------------------------------------------------------------
// Curves as Corel nodes (CDR and CMX)

/// The nodes of a path: points (in the caller's units) and node types as CorelDRAW writes them:
/// 0x00 start, 0x40 line, 0x80 curve end, 0xC0 control point; 0x04 on every node but the one that
/// closes a subpath (0x08, also set on the start of a closed subpath); 0x10 smooth, 0x20
/// symmetric.
pub(super) fn corel_nodes(path: &BezPath, q: &dyn Fn(Point) -> (i32, i32)) -> (Vec<(i32, i32)>, Vec<u8>) {
    // Subpaths as (start, segments, closed); a segment is (control points of a curve, end).
    type Seg = (Option<(Point, Point)>, Point);
    let mut subs: Vec<(Point, Vec<Seg>, bool)> = vec![];
    let mut last = Point::ZERO;
    for el in path.elements() {
        let seg = match *el {
            PathEl::MoveTo(p) => {
                subs.push((p, vec![], false));
                last = p;
                continue;
            }
            PathEl::ClosePath => {
                if let Some(s) = subs.last_mut() {
                    s.2 = true;
                    last = s.0;
                }
                continue;
            }
            PathEl::LineTo(p) => (None, p),
            PathEl::QuadTo(c, p) => (Some((last + (c - last) * (2.0 / 3.0), p + (c - p) * (2.0 / 3.0))), p),
            PathEl::CurveTo(c1, c2, p) => (Some((c1, c2)), p),
        };
        if subs.last().map_or(true, |s| s.2) {
            subs.push((last, vec![], false));
        }
        subs.last_mut().unwrap().1.push(seg);
        last = seg.1;
    }
    let mut pts = vec![];
    let mut types = vec![];
    for (start, mut segs, closed) in subs {
        if segs.is_empty() {
            continue;
        }
        if closed && q(segs.last().unwrap().1) != q(start) {
            segs.push((None, start));
        }
        let n = segs.len();
        let from = |i: usize| if i == 0 { start } else { segs[i - 1].1 };
        // The direction a segment arrives with and the one it leaves with.
        let tan_in = |i: usize| -> Vec2 {
            let end = segs[i].1;
            let cands = match segs[i].0 {
                Some((c1, c2)) => [c2, c1, from(i)],
                None => [from(i); 3],
            };
            cands.iter().map(|c| end - *c).find(|v| v.hypot() > 1e-12).unwrap_or(Vec2::ZERO)
        };
        let tan_out = |i: usize| -> Vec2 {
            let f = from(i);
            let cands = match segs[i].0 {
                Some((c1, c2)) => [c1, c2, segs[i].1],
                None => [segs[i].1; 3],
            };
            cands.iter().map(|c| *c - f).find(|v| v.hypot() > 1e-12).unwrap_or(Vec2::ZERO)
        };
        // Smooth (0x10) where a node's two directions line up, symmetric (0x20) where two curves
        // meet with handles of one length.
        let smooth = |a: usize, b: usize| -> u8 {
            let (u, v) = (tan_in(a), tan_out(b));
            let (lu, lv) = (u.hypot(), v.hypot());
            if lu < 1e-9 || lv < 1e-9 || u.cross(v).abs() > 1e-4 * lu * lv || u.dot(v) <= 0.0 {
                return 0;
            }
            if segs[a].0.is_some() && segs[b].0.is_some() && (lu - lv).abs() <= 1e-3 * lu.max(lv) {
                0x20
            } else {
                0x10
            }
        };
        let start_flag = if closed { smooth(n - 1, 0) } else { 0 };
        pts.push(q(start));
        types.push(if closed { 0x0C | start_flag } else { 0x04 });
        for i in 0..n {
            let (ctrl, end) = segs[i];
            if let Some((c1, c2)) = ctrl {
                pts.push(q(c1));
                types.push(0xC0);
                pts.push(q(c2));
                types.push(0xC0);
            }
            let kind = if ctrl.is_some() { 0x80 } else { 0x40 };
            pts.push(q(end));
            types.push(if i + 1 < n {
                kind | 0x04 | smooth(i, i + 1)
            } else if closed {
                kind | 0x08 | start_flag
            } else {
                kind | 0x04
            });
        }
    }
    (pts, types)
}

// =============================================================================================
// CDR records

/// CorelDRAW's coordinate units (1/254000 inch) a point.
const UNITS: f64 = 254000.0 / 72.0;
/// The version tag records carry since X3.
const TAG_1300: u32 = 0x514;
/// The halftone screen CorelDRAW gives fills and outlines: 45°, 60 lines an inch.
const SCREEN: [u8; 8] = [0x40, 0xa5, 0xae, 0x02, 0x3c, 0x00, 0x00, 0x00];

/// Page space (points, y down) → CDR (1/254000 inch, y up, origin at the page centre).
#[derive(Clone, Copy)]
struct Space {
    w: f64,
    h: f64,
}

impl Space {
    fn pt(&self, p: Point) -> (i32, i32) {
        (clamp_i32((p.x - self.w / 2.0) * UNITS), clamp_i32((self.h / 2.0 - p.y) * UNITS))
    }

    /// A page rectangle as left, top, right, bottom.
    fn rect(&self, r: Rect) -> [i32; 4] {
        let (a, b) = (self.pt(Point::new(r.x0, r.y0)), self.pt(Point::new(r.x1, r.y1)));
        [a.0, a.1, b.0, b.1]
    }
}

fn clamp_i32(v: f64) -> i32 {
    v.round().clamp(-2.0e9, 2.0e9) as i32
}

enum Chunk {
    Leaf([u8; 4], Vec<u8>),
    List([u8; 4], Vec<Chunk>),
}

fn leaf(id: &[u8; 4], data: Vec<u8>) -> Chunk {
    Chunk::Leaf(*id, data)
}

fn list(id: &[u8; 4], items: Vec<Chunk>) -> Chunk {
    Chunk::List(*id, items)
}

/// A chunk as RIFF, padded to an even length. With `blocks`, lengths go into that table and
/// the chunk holds their index (as inside CorelDRAW's compressed lists).
fn serialize(c: &Chunk, out: &mut Vec<u8>, blocks: &mut Option<Vec<u32>>) {
    let start = out.len();
    out.extend_from_slice(match c {
        Chunk::Leaf(id, _) => id,
        Chunk::List(..) => b"LIST",
    });
    let slot = blocks.as_mut().map(|b| {
        b.push(0);
        b.len() - 1
    });
    put_u32(out, slot.unwrap_or(0) as u32);
    let body = out.len();
    match c {
        Chunk::Leaf(_, data) => out.extend_from_slice(data),
        Chunk::List(ty, items) => {
            out.extend_from_slice(ty);
            for it in items {
                serialize(it, out, blocks);
            }
        }
    }
    let len = (out.len() - body) as u32;
    match (blocks.as_mut(), slot) {
        (Some(b), Some(i)) => b[i] = len,
        _ => out[start + 4..start + 8].copy_from_slice(&len.to_le_bytes()),
    }
    if len % 2 == 1 {
        out.push(0);
    }
}

/// A compressed list (`LIST cmpr`) holding chunks: their bytes and their block lengths, each
/// zlib-compressed after a `CPng` header.
fn compressed(items: &[Chunk]) -> Vec<u8> {
    let mut data = vec![];
    let mut blocks = Some(vec![]);
    for it in items {
        serialize(it, &mut data, &mut blocks);
    }
    let mut braw = vec![];
    for b in blocks.unwrap_or_default() {
        put_u32(&mut braw, b);
    }
    let zd = miniz_oxide::deflate::compress_to_vec_zlib(&data, 6);
    let zb = miniz_oxide::deflate::compress_to_vec_zlib(&braw, 6);
    let mut body = vec![];
    body.extend_from_slice(b"cmpr");
    for v in [zd.len() + 8, data.len(), zb.len() + 8, braw.len()] {
        put_u32(&mut body, v as u32);
    }
    for z in [&zd, &zb] {
        body.extend_from_slice(b"CPng");
        put_u16(&mut body, 1);
        put_u16(&mut body, 4);
        body.extend_from_slice(z);
    }
    let mut out = vec![];
    out.extend_from_slice(b"LIST");
    put_u32(&mut out, body.len() as u32);
    out.extend_from_slice(&body);
    if body.len() % 2 == 1 {
        out.push(0);
    }
    out
}

/// A `loda` record: its header, the table of argument offsets (one more: the end), the argument
/// types in reverse order, and the arguments.
fn loda(kind: u32, args: &[(u32, Vec<u8>)]) -> Vec<u8> {
    let n = args.len();
    let types_at = 20 + 4 * (n + 1);
    let data_at = types_at + 4 * n;
    let total = data_at + args.iter().map(|a| a.1.len()).sum::<usize>();
    let mut b = Vec::with_capacity(total);
    for v in [total, n, 20, types_at, kind as usize] {
        put_u32(&mut b, v as u32);
    }
    let mut at = data_at;
    for a in args {
        put_u32(&mut b, at as u32);
        at += a.1.len();
    }
    put_u32(&mut b, at as u32);
    for a in args.iter().rev() {
        put_u32(&mut b, a.0);
    }
    for a in args {
        b.extend_from_slice(&a.1);
    }
    b
}

/// A transform record: x' = a·x + b·y + tx, y' = c·x + d·y + ty (tx, ty in CDR units).
fn trfd(m: [f64; 6]) -> Vec<u8> {
    let mut b = vec![];
    for v in [96u32, 1, 16, 0xffff, 24, 96, TAG_1300, 0] {
        put_u32(&mut b, v);
    }
    put_u16(&mut b, 8);
    b.extend_from_slice(&[0; 6]);
    for v in m {
        put_f64(&mut b, v);
    }
    b.extend_from_slice(&[0; 8]);
    b
}

fn identity6() -> Vec<u8> {
    let mut b = vec![];
    for v in [1.0, 0.0, 0.0, 0.0, 1.0, 0.0] {
        put_f64(&mut b, v);
    }
    b
}
/// A colour's 12 bytes: model (5 RGB, 2 CMYK), palette, 4 bytes, value (B G R 0 or C M Y K).
fn color12(c: CColor) -> Vec<u8> {
    let mut b = vec![];
    let (model, v) = match c {
        CColor::Rgb([r, g, bl]) => (5, [bl, g, r, 0]),
        CColor::Cmyk(v) => (2, v),
    };
    put_u16(&mut b, model);
    put_u16(&mut b, 5);
    put_u32(&mut b, 0);
    b.extend_from_slice(&v);
    b
}

/// A colour as fills, outlines and layers hold it: header, the colour, (X5) the palette block,
/// five bytes.
fn color_rec(c: CColor, ver: u32) -> Vec<u8> {
    let mut b = vec![0x01, 0x0c, 0, 0, 0];
    b.extend_from_slice(&color12(c));
    if ver >= 1500 {
        b.extend_from_slice(&[0x07, 0x10, 0, 0, 0]);
        b.extend_from_slice(&[0; 16]);
    }
    b.extend_from_slice(&[0; 5]);
    b
}

/// A fill record (`fild`): none, solid or a two-colour fountain.
fn fild(id: u32, fill: Option<&CFill>, ver: u32) -> Vec<u8> {
    let mut b = vec![];
    put_u32(&mut b, id);
    put_u32(&mut b, TAG_1300);
    let (kind, body): (u16, Vec<u8>) = match fill {
        None => {
            put_u32(&mut b, 10);
            put_u16(&mut b, 0);
            b.extend_from_slice(&[0; 8]);
            return b;
        }
        Some(CFill::Solid(c)) => {
            let mut d = color_rec(*c, ver);
            d.extend_from_slice(&[0; 8]);
            d.extend_from_slice(&SCREEN);
            d.extend_from_slice(&[0; 8]);
            (1, d)
        }
        Some(CFill::Fountain(f)) => {
            let mut d = vec![if f.radial { 2 } else { 1 }];
            d.extend_from_slice(&[0; 9]);
            d.extend_from_slice(&SCREEN);
            d.extend_from_slice(&(f.edge as i16).to_le_bytes());
            // The angle in millionths of a degree, nudged up so that readers that go through
            // radians and truncate to whole degrees keep a whole angle whole.
            let a = f.angle.rem_euclid(360.0);
            put_i32(&mut d, (a * 1.0e6).round() as i32 + 1);
            put_i32(&mut d, 0); // centre offsets
            put_i32(&mut d, 0);
            d.extend_from_slice(&[0, 0]);
            d.extend_from_slice(&[0, 0, 1, 0]); // two colours
            d.push(50); // midpoint
            d.push(0);
            put_u16(&mut d, 2);
            for (c, at) in [(f.from, 0u16), (f.to, 100)] {
                d.extend_from_slice(&color_rec(c, ver));
                put_u16(&mut d, at);
            }
            d.extend_from_slice(&[0; 8]);
            (2, d)
        }
    };
    put_u32(&mut b, body.len() as u32 + 18);
    put_u16(&mut b, kind);
    put_u32(&mut b, TAG_1300);
    put_u32(&mut b, body.len() as u32);
    b.extend_from_slice(&body);
    b.extend_from_slice(&[0; 8]);
    b
}

/// An outline record (`outl`): blocks 5, 3 (screen angle), 2 (colour) and 1 (the line).
fn outl(id: u32, line: Option<&CLine>, ver: u32) -> Vec<u8> {
    let mut b = vec![];
    put_u32(&mut b, id);
    put_u32(&mut b, 5);
    put_u32(&mut b, 48);
    b.extend_from_slice(&[0; 48]);
    put_u32(&mut b, 3);
    put_u32(&mut b, 4);
    b.extend_from_slice(&SCREEN[..4]);
    let color = line.map_or(CColor::Cmyk([0, 0, 0, 100]), |l| l.color);
    let c = color_rec(color, ver);
    put_u32(&mut b, 2);
    put_u32(&mut b, c.len() as u32);
    b.extend_from_slice(&c);
    let mut l = vec![];
    match line {
        None => {
            for v in [1u16, 0, 0] {
                put_u16(&mut l, v);
            }
            put_i32(&mut l, 762);
        }
        Some(line) => {
            put_u16(&mut l, if line.dash.is_empty() { 2 } else { 4 });
            put_u16(&mut l, match line.cap {
                Cap::Butt => 0,
                Cap::Round => 1,
                Cap::Square => 2,
            });
            put_u16(&mut l, match line.join {
                Join::Miter => 0,
                Join::Round => 1,
                Join::Bevel => 2,
            });
            put_i32(&mut l, clamp_i32(line.width * UNITS).max(1));
        }
    }
    put_u16(&mut l, 100); // stretch
    put_u16(&mut l, 0);
    put_u16(&mut l, 0);
    l.extend_from_slice(&identity6()); // the pen's shape
    l.extend_from_slice(&color12(color));
    l.extend_from_slice(&[0; 8]);
    l.extend_from_slice(&SCREEN);
    let dash: &[u16] = line.map_or(&[], |l| &l.dash);
    put_u16(&mut l, dash.len() as u16);
    for k in 0..11 {
        put_u16(&mut l, dash.get(k).copied().unwrap_or(0));
    }
    put_u32(&mut l, 0); // arrow heads
    put_u32(&mut l, 0);
    l.extend_from_slice(&[0; 6]);
    put_u32(&mut b, 1);
    put_u32(&mut b, l.len() as u32);
    b.extend_from_slice(&l);
    b.extend_from_slice(&[0; 8]);
    b
}

/// A bitmap record (`bmp `): CorelDRAW's header, then the picture as a 24-bit image ("RImage",
/// rows bottom up, B G R, padded to 4 bytes) over white.
fn bmp_rec(id: u32, px: &image::RgbaImage) -> Vec<u8> {
    let (_, bits) = dib24(px);
    let (w, h) = (px.width(), px.height());
    let stride = (w * 3 + 3) & !3;
    let total = 54 + 64 + bits.len();
    let mut b = Vec::with_capacity(total);
    put_u32(&mut b, id);
    put_u32(&mut b, 1);
    b.extend_from_slice(&[0x55, 0x49, 0, 0]);
    for v in [total as u32 - 8, 0, 32, 0, 0, 2, 255] {
        put_u32(&mut b, v);
    }
    b.extend_from_slice(b"RI");
    put_u32(&mut b, total as u32 - 40);
    put_u32(&mut b, 0);
    put_u32(&mut b, 78);
    for v in [1, 1, w, h, 1, 24, stride, bits.len() as u32] {
        put_u32(&mut b, v);
    }
    b.extend_from_slice(&[0; 16]);
    put_u32(&mut b, 64);
    b.extend_from_slice(&[0; 12]);
    b.extend_from_slice(&bits);
    b
}
/// CorelDRAW X5's document settings (`mcfg`, 8323 bytes) as it writes them for a new document:
/// the bytes that are not zero (the page size goes in at 12).
const MCFG_LEN: usize = 8323;
const MCFG_RUNS: &[(usize, &[u8])] = &[
    (0, &[0x14, 0x05, 0x00, 0x00, 0x7b, 0x20]),
    (20, &[0x03, 0x00, 0x00, 0x00, 0x01]),
    (38, &[0x01]),
    (684, &[0x10, 0x40]),
    (692, &[0x10, 0x40, 0x01]),
    (702, &[0xf0, 0x3f, 0x01, 0x00, 0x01, 0x00, 0x01]),
    (716, &[0xd0, 0x38, 0xb4, 0x00, 0xd0, 0x38, 0xb4, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0xd0, 0x38, 0xb4, 0x00, 0xd0, 0x38, 0xb4, 0x00, 0x01]),
    (760, &[0x01, 0x0c, 0x00, 0x00, 0x00, 0x05, 0x00, 0x05]),
    (777, &[0x07, 0x10]),
    (811, &[0x01, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01]),
    (827, &[0x03, 0x00, 0x00, 0x00, 0x0c, 0xf8, 0x00, 0x00, 0x0c, 0xf8, 0x00, 0x00, 0xec, 0x09, 0x00, 0x00, 0x02, 0x00, 0x00, 0x00, 0x02, 0x00, 0x00, 0x00, 0x01]),
    (859, &[0x01, 0x00, 0x9c, 0x31]),
    (869, &[0xec, 0x09, 0x00, 0x00, 0xec, 0x09, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01]),
    (893, &[0x01]),
    (909, &[0x01, 0x0c, 0x00, 0x00, 0x00, 0x05, 0x00, 0x05, 0x00, 0x00, 0x00, 0x00, 0x00, 0xc4, 0x00, 0x00, 0x00, 0x07, 0x10]),
    (952, &[0x01, 0x0c, 0x00, 0x00, 0x00, 0x05, 0x00, 0x05, 0x00, 0x00, 0x00, 0x00, 0x00, 0x20, 0x00, 0xc4, 0x00, 0x07, 0x10]),
    (995, &[0x01, 0x0c, 0x00, 0x00, 0x00, 0x05, 0x00, 0x05, 0x00, 0x00, 0x00, 0x00, 0x00, 0xc4, 0x00, 0xc4, 0x00, 0x07, 0x10]),
    (1192, &[0x03, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01]),
    (1212, &[0x01]),
    (1236, &[0x02]),
    (1244, &[0x04, 0x00, 0x00, 0x00, 0x64]),
    (1260, &[0x01, 0x00, 0x00, 0x00, 0x01, 0x0c, 0x00, 0x00, 0x00, 0x05, 0x00, 0x05, 0x00, 0x00, 0x00, 0x00, 0x00, 0xff, 0x00, 0x00, 0x00, 0x07, 0x10]),
    (1307, &[0x01, 0x0c, 0x00, 0x00, 0x00, 0x05, 0x00, 0x05]),
    (1321, &[0x64, 0x00, 0x00, 0x07, 0x10]),
    (1350, &[0x01]),
    (1386, &[0x01]),
    (1404, &[0xf0, 0x3f]),
    (1412, &[0xf0, 0x3f]),
    (1420, &[0xf0, 0x3f]),
    (1428, &[0xf0, 0x3f, 0x02, 0x00, 0x00, 0x00, 0x9a, 0x99, 0x99, 0x99, 0x99, 0x99, 0xc9, 0x3f, 0x01]),
    (1452, &[0x10, 0x40]),
    (1460, &[0x10, 0x40, 0x04, 0x01]),
    (1479, &[0x01]),
    (7745, &[0x28, 0x40, 0x01, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x54, 0xe3, 0xa5, 0x9b, 0xc4, 0x20, 0xea, 0x3f, 0x54, 0xe3, 0xa5, 0x9b, 0xc4, 0x20, 0xea, 0x3f, 0x54, 0xe3, 0xa5, 0x9b, 0xc4, 0x20, 0xea, 0x3f, 0x80, 0x66, 0xab, 0x13, 0x80, 0x4a, 0x5d, 0x05, 0x80, 0x58, 0x84, 0x0c]),
];
/// Strings (UTF-16) in the settings: the default style names and the grid kind.
const MCFG_TEXT: &[(usize, &str)] = &[(1038, "CorelDefaultID_10900"), (1088, "CorelDefaultID_10900"), (1138, "CorelDefaultID_10900"), (7797, "Isometric")];

fn mcfg(w: f64, h: f64) -> Vec<u8> {
    let mut b = vec![0u8; MCFG_LEN];
    for (at, bytes) in MCFG_RUNS {
        b[*at..*at + bytes.len()].copy_from_slice(bytes);
    }
    for (at, s) in MCFG_TEXT {
        for (i, u) in s.encode_utf16().enumerate() {
            b[at + 2 * i..at + 2 * i + 2].copy_from_slice(&u.to_le_bytes());
        }
    }
    b[12..16].copy_from_slice(&clamp_i32(w * UNITS).to_le_bytes());
    b[16..20].copy_from_slice(&clamp_i32(h * UNITS).to_le_bytes());
    b
}

fn utf16z(s: &str) -> Vec<u8> {
    let mut b: Vec<u8> = s.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
    b.extend_from_slice(&[0, 0]);
    b
}

fn u32le(v: u32) -> Vec<u8> {
    v.to_le_bytes().to_vec()
}

fn box_bytes(r: [i32; 4]) -> Vec<u8> {
    r.iter().flat_map(|v| v.to_le_bytes()).collect()
}

fn obbx(r: [i32; 4]) -> Vec<u8> {
    let mut b = box_bytes(r);
    b.extend(box_bytes(r));
    b
}

/// A layer's GUID: the same for a kind of layer everywhere, so pages refer to the master's.
fn guid(seed: u32) -> Vec<u8> {
    let mut x = 0x9E37_79B9_7F4A_7C15u64 ^ (seed as u64 + 1).wrapping_mul(0xD6E8_FEB8_6659_FD93);
    (0..16)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x >> 24) as u8
        })
        .collect()
}
// ---------------------------------------------------------------------------------------------
// Writing the document

#[derive(Default)]
struct Writer {
    ver: u32,
    next_id: u32,
    serial: u32,
    fills: Vec<Chunk>,
    fill_ids: HashMap<Vec<u8>, u32>,
    outls: Vec<Chunk>,
    outl_ids: HashMap<Vec<u8>, u32>,
    bmps: Vec<Chunk>,
    bmp_ids: HashMap<usize, u32>,
    colors: Vec<CColor>,
    has_rgb: bool,
    has_cmyk: bool,
    objects: usize,
}

impl Writer {
    fn id(&mut self) -> u32 {
        self.next_id += 1;
        self.next_id
    }

    fn note_color(&mut self, c: CColor) {
        match c {
            CColor::Rgb(_) => self.has_rgb = true,
            CColor::Cmyk(_) => self.has_cmyk = true,
        }
        if self.colors.len() < 256 && !self.colors.contains(&c) {
            self.colors.push(c);
        }
    }

    fn fill_id(&mut self, fill: Option<&CFill>) -> u32 {
        match fill {
            Some(CFill::Solid(c)) => self.note_color(*c),
            Some(CFill::Fountain(f)) => {
                self.note_color(f.from);
                self.note_color(f.to);
            }
            None => {}
        }
        let key = fild(0, fill, self.ver);
        if let Some(id) = self.fill_ids.get(&key) {
            return *id;
        }
        let id = self.id();
        self.fills.push(list(b"filc", vec![leaf(b"fild", fild(id, fill, self.ver))]));
        self.fill_ids.insert(key, id);
        id
    }

    fn outl_id(&mut self, line: Option<&CLine>) -> u32 {
        if let Some(l) = line {
            self.note_color(l.color);
        }
        let key = outl(0, line, self.ver);
        if let Some(id) = self.outl_ids.get(&key) {
            return *id;
        }
        let id = self.id();
        self.outls.push(leaf(b"outl", outl(id, line, self.ver)));
        self.outl_ids.insert(key, id);
        id
    }

    fn bmp_id(&mut self, px: &Arc<image::RgbaImage>) -> u32 {
        let key = Arc::as_ptr(px) as usize;
        if let Some(id) = self.bmp_ids.get(&key) {
            return *id;
        }
        let id = self.id();
        self.bmps.push(leaf(b"bmp ", bmp_rec(id, px)));
        self.bmp_ids.insert(key, id);
        self.has_rgb = true;
        id
    }

    /// The records every object starts with: flags, box, oriented box, serial number.
    fn head(&mut self, flags: u32, r: [i32; 4]) -> Vec<Chunk> {
        self.serial += 1;
        vec![leaf(b"flgs", u32le(flags)), leaf(b"bbox", box_bytes(r)), leaf(b"obbx", obbx(r)), leaf(b"usdn", u32le(self.serial))]
    }

    /// An object or group (and what it holds), with the page area it covers.
    fn object(&mut self, obj: &CObj, sp: Space) -> Option<(Chunk, Rect)> {
        match obj {
            CObj::Curve { path, fill, line } => {
                let bb = path.bounding_box();
                // Nodes from the first one, which the transform puts in place (as CorelDRAW).
                let origin = sp.pt(match path.elements().first() {
                    Some(PathEl::MoveTo(p)) => *p,
                    _ => bb.origin(),
                });
                let (pts, types) = corel_nodes(path, &|p| {
                    let (x, y) = sp.pt(p);
                    (x - origin.0, y - origin.1)
                });
                if pts.len() < 2 || pts.len() > 0xffff {
                    return None;
                }
                let mut coords = vec![];
                put_u16(&mut coords, pts.len() as u16);
                put_u16(&mut coords, 0);
                for (x, y) in &pts {
                    put_i32(&mut coords, *x);
                    put_i32(&mut coords, *y);
                }
                coords.extend_from_slice(&types);
                let fill_id = self.fill_id(fill.as_ref());
                let outl_id = self.outl_id(line.as_ref());
                let args = [(0x2ee0, u32le(0)), (0x1e, coords), (0x14, u32le(fill_id)), (0x0a, u32le(outl_id))];
                let mut lgob = vec![leaf(b"loda", loda(3, &args))];
                if fill.is_some() {
                    lgob.push(leaf(b"ftil", identity6()));
                }
                lgob.push(list(b"trfl", vec![leaf(b"trfd", trfd([1.0, 0.0, origin.0 as f64, 0.0, 1.0, origin.1 as f64]))]));
                self.objects += 1;
                let grow = line.as_ref().map_or(0.0, |l| l.width / 2.0);
                let mut v = self.head(0x0800_0200, sp.rect(bb));
                v.push(list(b"lgob", lgob));
                Some((list(b"obj ", v), bb.inflate(grow, grow)))
            }
            CObj::Bitmap { px, rect } => {
                if px.width() == 0 || px.height() == 0 {
                    return None;
                }
                let id = self.bmp_id(px);
                let r = sp.rect(*rect);
                // Local coordinates: the bottom-left corner at 0, 0.
                let (w, h) = (r[2] - r[0], r[1] - r[3]);
                let mut c = vec![];
                for v in [0, 0, w, h] {
                    put_i32(&mut c, v);
                }
                c.extend_from_slice(&[0; 32]);
                put_u32(&mut c, id);
                c.extend_from_slice(&[0; 20]);
                put_u16(&mut c, 5);
                put_u16(&mut c, 0);
                for (x, y) in [(0, 0), (0, h), (w, h), (w, 0), (0, 0)] {
                    put_i32(&mut c, x);
                    put_i32(&mut c, y);
                }
                c.extend_from_slice(&[0x0C, 0x44, 0x44, 0x44, 0x48]);
                let lgob = vec![
                    leaf(b"loda", loda(5, &[(0x2ee0, u32le(0)), (0x1e, c)])),
                    list(b"trfl", vec![leaf(b"trfd", trfd([1.0, 0.0, r[0] as f64, 0.0, 1.0, r[3] as f64]))]),
                ];
                self.objects += 1;
                let mut v = self.head(0x0800_0200, r);
                v.push(list(b"lgob", lgob));
                Some((list(b"obj ", v), *rect))
            }
            CObj::Group(items) => {
                let mut kids = vec![];
                let mut bb: Option<Rect> = None;
                // Topmost first.
                for it in items.iter().rev() {
                    if let Some((c, b)) = self.object(it, sp) {
                        kids.push(c);
                        bb = Some(bb.map_or(b, |a| a.union(b)));
                    }
                }
                let bb = bb?;
                let lgob = vec![leaf(b"loda", loda(0, &[(0x2ee0, u32le(0))])), list(b"trfl", vec![leaf(b"trfd", trfd([1.0, 0.0, 0.0, 0.0, 1.0, 0.0]))])];
                let mut v = self.head(0x1000_0000, sp.rect(bb));
                v.push(list(b"lgob", lgob));
                v.extend(kids);
                Some((list(b"grp ", v), bb))
            }
        }
    }

    /// A layer's `loda`: kind (0 a layer, 0x0c guides, 0x11 desktop, 0x0b grid), its GUID, its
    /// colour and (unless it only stands for the master page's) its name.
    fn layer_loda(&self, kind: u32, seed: u32, color: CColor, name: Option<&str>) -> Chunk {
        let mut args = vec![(0x9c72, guid(seed)), (0x2ee0, u32le(0)), (0x7d0, color_rec(color, self.ver))];
        if let Some(n) = name {
            args.push((0x3e8, utf16z(n)));
        }
        list(b"lgob", vec![leaf(b"loda", loda(kind, &args))])
    }

    /// The master page's layers (`own`: with their names) or a page's references to them.
    fn master_layer(&self, which: usize, own: bool) -> Chunk {
        let (flags, kind, color, name) = match which {
            0 => (0x9801_000a, 0x0c, CColor::Rgb([0, 0, 255]), "Guides"),
            1 => (0x9801_0008, 0x11, CColor::Cmyk([0, 0, 0, 100]), "Desktop"),
            _ => (0x9801_015a, 0x0b, CColor::Rgb([194, 194, 193]), "Grid"),
        };
        list(b"layr", vec![leaf(b"flgs", u32le(flags)), self.layer_loda(kind, which as u32, color, own.then_some(name))])
    }

    fn master_page(&self) -> Chunk {
        let tiny = [-2, 2, 2, -2];
        let layers = (0..3).map(|i| self.master_layer(i, true)).collect();
        list(b"page", vec![leaf(b"flgs", u32le(0x9001_0040)), leaf(b"bbox", box_bytes(tiny)), leaf(b"obbx", obbx(tiny)), list(b"gobj", layers)])
    }

    /// A page: its layers topmost first (each with its objects topmost first), then its size.
    fn page(&mut self, p: &CPage, index: usize) -> (Chunk, [i32; 4]) {
        let sp = Space { w: p.w, h: p.h };
        let seed = 16 + index as u32 * 1024;
        let mut layers = vec![self.master_layer(0, false), self.master_layer(1, false)];
        layers.push(list(b"layr", vec![leaf(b"flgs", u32le(0x9800_000a)), self.layer_loda(0x0c, seed, CColor::Rgb([0, 0, 255]), Some("Guides"))]));
        let mut all: Option<Rect> = None;
        for (li, layer) in p.layers.iter().enumerate().rev() {
            let mut v = vec![leaf(b"flgs", u32le(0x9800_0000)), self.layer_loda(0, seed + 1 + li as u32, CColor::Cmyk([0, 0, 0, 100]), Some(&layer.name))];
            for obj in layer.objs.iter().rev() {
                if let Some((c, b)) = self.object(obj, sp) {
                    v.push(c);
                    all = Some(all.map_or(b, |a| a.union(b)));
                }
            }
            layers.push(list(b"layr", v));
        }
        layers.push(self.master_layer(2, false));
        let r = all.map_or([-2, 2, 2, -2], |b| sp.rect(b));
        let mut size = vec![];
        put_i32(&mut size, clamp_i32(p.w * UNITS));
        put_i32(&mut size, clamp_i32(p.h * UNITS));
        put_u32(&mut size, 3);
        put_u32(&mut size, (p.w > p.h) as u32);
        let props = list(b"lgob", vec![leaf(b"loda", loda(0, &[(0x4aba, size), (0x2ee0, u32le(0))]))]);
        (list(b"page", vec![leaf(b"flgs", u32le(0x9000_0040)), leaf(b"bbox", box_bytes(r)), leaf(b"obbx", obbx(r)), list(b"gobj", layers), props]), r)
    }
}
/// A page drawn `max` pixels on its longer side (previews).
pub(super) fn thumbnail(p: &CPage, max: u32) -> image::RgbaImage {
    let k = max as f64 / p.w.max(p.h).max(1e-9);
    let (w, h) = (((p.w * k).round() as u32).max(1), ((p.h * k).round() as u32).max(1));
    let refs: Vec<&Item> = p.items.iter().collect();
    match render(&refs, Rect::new(0.0, 0.0, p.w, p.h), w, h, Some([255, 255, 255, 255])) {
        Some(pm) => unpremultiply(&pm),
        None => image::RgbaImage::from_pixel(w, h, image::Rgba([255, 255, 255, 255])),
    }
}

/// A picture as a 24-bit BMP file.
fn bmp_file(px: &image::RgbaImage) -> Vec<u8> {
    let (head, bits) = dib24(px);
    let mut b = vec![];
    b.extend_from_slice(b"BM");
    put_u32(&mut b, (14 + head.len() + bits.len()) as u32);
    put_u32(&mut b, 0);
    put_u32(&mut b, (14 + head.len()) as u32);
    b.extend_from_slice(&head);
    b.extend_from_slice(&bits);
    b
}

/// A preview as the `DISP` chunk holds it (CDR X3, CMX): a 24-bit DIB after a word.
pub(super) fn disp(px: &image::RgbaImage) -> Vec<u8> {
    let (head, bits) = dib24(px);
    let mut b = vec![];
    put_u32(&mut b, 8);
    b.extend_from_slice(&head);
    b.extend_from_slice(&bits);
    b
}

fn xml_text(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

pub(super) fn write(scenes: &[Scene], o: &VecOptions) -> Result<Vec<u8>, String> {
    let ver: u32 = match o.cdr_version {
        CdrVersion::X3 => 1300,
        CdrVersion::X4 => 1400,
        CdrVersion::X5 => 1500,
    };
    // Readers count a curve's nodes in 16 bits.
    let pages: Vec<CPage> = scenes.iter().map(|s| corel_page(s, o, 10, 60000)).collect();
    let Some(first) = pages.first() else { return Err("No hay ninguna página que exportar.".into()) };
    let mut w = Writer { ver, ..Default::default() };
    // What layers and objects without fill or outline refer to.
    w.fill_id(None);
    w.outl_id(None);
    let master = w.master_page();
    let mut page_chunks = vec![];
    let mut first_box = [-2, 2, 2, -2];
    for (i, p) in pages.iter().enumerate() {
        let (c, r) = w.page(p, i);
        if i == 0 {
            first_box = r;
        }
        page_chunks.push(c);
    }
    let doc = list(
        b"doc ",
        vec![
            leaf(b"pfrd", vec![0, 0]),
            leaf(b"mcfg", mcfg(first.w, first.h)),
            leaf(b"ptrt", box_bytes(first_box)),
            list(b"filt", std::mem::take(&mut w.fills)),
            list(b"otlt", std::mem::take(&mut w.outls)),
        ],
    );
    let mut content = vec![doc, master];
    content.extend(page_chunks);
    let bitmaps = if w.bmps.is_empty() { vec![] } else { vec![list(b"bmpt", std::mem::take(&mut w.bmps))] };
    let mut riff = vec![];
    riff.extend_from_slice(b"RIFF");
    put_u32(&mut riff, 0);
    riff.extend_from_slice(match ver {
        1300 => b"CDRD",
        1400 => b"CDRE",
        _ => b"CDRF",
    });
    let mut plain = None;
    serialize(&leaf(b"vrsn", (ver as u16).to_le_bytes().to_vec()), &mut riff, &mut plain);
    if ver < 1400 {
        // Before X4 the preview is in the RIFF data.
        serialize(&leaf(b"DISP", disp(&thumbnail(first, 128))), &mut riff, &mut plain);
    }
    riff.extend(compressed(&bitmaps));
    riff.extend(compressed(&content));
    let n = riff.len() as u32 - 8;
    riff[4..8].copy_from_slice(&n.to_le_bytes());
    if ver < 1400 {
        return Ok(riff);
    }
    container(riff, &pages, &w, o)
}

/// X4 and X5: the RIFF data in a ZIP container with CorelDRAW's thumbnails and metadata.
fn container(riff: Vec<u8>, pages: &[CPage], w: &Writer, o: &VecOptions) -> Result<Vec<u8>, String> {
    let first = &pages[0];
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let stored = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    let deflated = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let fail = |e: &dyn std::fmt::Display| format!("No se pudo escribir el archivo CDR: {e}");
    let mut add = |name: &str, data: &[u8], opts: zip::write::SimpleFileOptions| -> Result<(), String> {
        zip.start_file(name, opts).map_err(|e| fail(&e))?;
        zip.write_all(data).map_err(|e| fail(&e))
    };
    add("content/riffData.cdr", &riff, stored)?;
    let thumbs: Vec<image::RgbaImage> = pages.iter().map(|p| thumbnail(p, 256)).collect();
    add("metadata/thumbnails/thumbnail.bmp", &bmp_file(&thumbs[0]), deflated)?;
    for (i, t) in thumbs.iter().enumerate() {
        add(&format!("metadata/thumbnails/page{}.bmp", i + 1), &bmp_file(t), deflated)?;
    }
    let model = if o.color == ColorMode::Rgb { "Rgb" } else { "Cmyk" };
    let color_xml = format!(
        "<Color><ColorContext><ColorModel>{model}</ColorModel><RenderingIntent>RelativeColorimetric</RenderingIntent></ColorContext><HasRgbObjects>{}</HasRgbObjects><HasCmykObjects>{}</HasCmykObjects><HasGrayscaleObjects>false</HasGrayscaleObjects></Color>",
        w.has_rgb, w.has_cmyk
    );
    add("color/color.xml", color_xml.as_bytes(), deflated)?;
    let mut names: Vec<String> = vec![];
    for p in pages {
        for l in &p.layers {
            if !names.contains(&l.name) {
                names.push(l.name.clone());
            }
        }
    }
    let bag = |v: &[String]| -> String {
        if v.is_empty() {
            "<rdf:Bag />".to_string()
        } else {
            format!("<rdf:Bag>{}</rdf:Bag>", v.iter().map(|s| format!("<rdf:li>{}</rdf:li>", xml_text(s))).collect::<String>())
        }
    };
    let rdf = |body: String| {
        format!("<?xml version=\"1.0\" encoding=\"UTF-8\" ?>\n<x:xmpmeta xmlns:x=\"adobe:ns:meta/\"><rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\"><rdf:Description rdf:about=\"\" xmlns=\"http://namespace.corel.com/Cdr/metadata\">{body}</rdf:Description></rdf:RDF></x:xmpmeta>\n")
    };
    let mm = |pt: f64| num(pt / 72.0 * 25.4, 1);
    let meta = rdf(format!(
        "<FontsUsed><rdf:Bag /></FontsUsed><CoreVersion>{v}</CoreVersion><Title>{}</Title><ProductName>PressCraft</ProductName><AppVersion>{v}</AppVersion><NumPages>{}</NumPages><NumLayers>{}</NumLayers><PageWidth>{}</PageWidth><PageHeight>{}</PageHeight><PageDimensions>{} x {} mm</PageDimensions><PageOrientation>{}</PageOrientation><Objects><Total>{}</Total></Objects><LayerNames>{}</LayerNames>",
        xml_text(&first.title),
        pages.len(),
        names.len(),
        clamp_i32(first.w * UNITS),
        clamp_i32(first.h * UNITS),
        mm(first.w),
        mm(first.h),
        if first.w > first.h { 2 } else { 1 },
        w.objects,
        bag(&names),
        v = w.ver,
    ));
    add("metadata/metadata.xml", meta.as_bytes(), deflated)?;
    let text = rdf(format!("<ObjectNames><rdf:Bag /></ObjectNames><LayerNames>{}</LayerNames><PageNames><rdf:Bag /></PageNames><TextData />", bag(&names)));
    add("metadata/textinfo.xml", text.as_bytes(), deflated)?;
    let mut palette = String::from("<?xml version=\"1.0\"?>\n<palette guid=\"6f1c7a52-3e0b-4d4a-9c1e-5072657373c4\" name=\"Document Palette\"><colors><page>");
    let unit = |v: u8, max: f64| num(v as f64 / max, 6);
    for c in &w.colors {
        match c {
            CColor::Rgb(v) => {
                let _ = write!(palette, "<color cs=\"RGB\" tints=\"{},{},{}\"/>", unit(v[0], 255.0), unit(v[1], 255.0), unit(v[2], 255.0));
            }
            CColor::Cmyk(v) => {
                let _ = write!(palette, "<color cs=\"CMYK\" tints=\"{},{},{},{}\"/>", unit(v[0], 100.0), unit(v[1], 100.0), unit(v[2], 100.0), unit(v[3], 100.0));
            }
        }
    }
    palette.push_str("</page></colors></palette>");
    add("color/docPalette.xml", palette.as_bytes(), deflated)?;
    add("links.xml", b"<?xml version=\"1.0\" encoding=\"UTF-8\" ?>\n<linkInfo />", deflated)?;
    let cur = zip.finish().map_err(|e| fail(&e))?;
    Ok(cur.into_inner())
}
