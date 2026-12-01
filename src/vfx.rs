//! Drawing the live vector effects: the sides of an extrusion (shaded by a light from the upper
//! left, back faces first), fading transparency over an object's box, and glyph outlines bent by
//! an envelope or perspective.

use crate::model::*;
use crate::render::{skia_color, skia_xf, to_skia_path};
use kurbo::{Affine, BezPath, PathEl, Point, Rect, Vec2};
use tiny_skia::{FillRule, Mask, Pixmap};

/// The polygons of a path (flattened), each closed.
fn polygons(path: &BezPath, tol: f64) -> Vec<Vec<Point>> {
    let mut polys: Vec<Vec<Point>> = vec![];
    kurbo::flatten(path.elements().iter().copied(), tol, |el| match el {
        PathEl::MoveTo(p) => polys.push(vec![p]),
        PathEl::LineTo(p) => {
            if let Some(v) = polys.last_mut() {
                if v.last().map(|q| q.distance(p) > 1e-9).unwrap_or(true) {
                    v.push(p);
                }
            }
        }
        _ => {}
    });
    polys.retain(|v| v.len() >= 2);
    polys
}

fn shade(c: Rgba, k: f32) -> Rgba {
    Rgba { r: c.r * k, g: c.g * k, b: c.b * k, a: c.a }
}

/// The extrusion behind a shape: its back face moved by depth along the angle, and the side
/// faces between, each shaded by how it faces the light.
/// The outline an object is extruded from: its stroke's outer edge when it has a stroke (inside,
/// centred or outside the path as the stroke sits; an open line's whole stroke), else its path.
pub fn extrusion_profile(local: &BezPath, stroke: Option<&StrokeStyle>, tol: f64) -> Vec<Vec<Point>> {
    let Some(st) = stroke.filter(|s| s.visible()) else { return polygons(local, tol) };
    let mut out = vec![];
    for (pts, closed) in crate::strokes::flat_subpaths(local) {
        if closed && pts.len() >= 3 {
            let reach = match st.align {
                StrokeAlign::Center => st.width / 2.0,
                StrokeAlign::Outside => st.width,
                StrokeAlign::Inside => 0.0,
            };
            // Outwards: of the two sides, the one that encloses more.
            let a = crate::strokes::offset_polyline(&pts, true, reach);
            let b = crate::strokes::offset_polyline(&pts, true, -reach);
            out.push(if crate::strokes::signed_area(&a).abs() >= crate::strokes::signed_area(&b).abs() { a } else { b });
        } else {
            let mut sub = BezPath::new();
            for (i, p) in pts.iter().enumerate() {
                if i == 0 {
                    sub.move_to(*p);
                } else {
                    sub.line_to(*p);
                }
            }
            if let Some(area) = crate::strokes::stroke_area(&sub, st, 1.0, false) {
                out.extend(polygons(&area, tol));
            }
        }
    }
    out
}

/// Draws an extrusion: behind the object (the object its near face; drawn before it) or in front
/// of it (the object its far face; drawn after it, capped with the extrusion's colour). Its sides
/// go from the outline (the stroke's outer edge when there's a stroke) to the far face, which is
/// `base` % of the object's size.
pub fn draw_extrusion(target: &mut Pixmap, local: &BezPath, stroke: Option<&StrokeStyle>, e: &Extrude, a: Affine, clip: Option<&Mask>) {
    if e.depth.abs() < 1e-6 {
        return;
    }
    let (s, c) = e.angle.to_radians().sin_cos();
    let d = Vec2::new(c * e.depth, s * e.depth);
    let scale = a.determinant().abs().sqrt().max(1e-6);
    let polys: Vec<Vec<Point>> = extrusion_profile(local, stroke, (0.4 / scale).max(0.01)).into_iter().filter(|p| p.len() >= 2).collect();
    if polys.is_empty() {
        return;
    }
    let bb = polys.iter().flatten().fold(None::<kurbo::Rect>, |r, p| Some(r.map(|r| r.union_pt(*p)).unwrap_or(kurbo::Rect::from_points(*p, *p)))).unwrap_or_default();
    let centre = bb.center();
    let k = (e.base / 100.0).clamp(0.0, 4.0);
    // Where a point of the outline is on the far face.
    let far = |p: Point| centre + (p - centre) * k + d;
    let mut paint = tiny_skia::Paint { anti_alias: true, ..Default::default() };
    let face = |polys: &Vec<Vec<Point>>, map: &dyn Fn(Point) -> Point| {
        let mut b = BezPath::new();
        for poly in polys {
            for (i, p) in poly.iter().enumerate() {
                if i == 0 {
                    b.move_to(map(*p));
                } else {
                    b.line_to(map(*p));
                }
            }
            b.close_path();
        }
        b
    };
    // Behind: the far face first, under the sides.
    if !e.front {
        if let Some(sp) = to_skia_path(&face(&polys, &far)) {
            paint.set_color(skia_color(shade(e.color, 1.0 - e.shade * 0.6)));
            target.fill_path(&sp, &paint, FillRule::EvenOdd, skia_xf(a), clip);
        }
    }
    // Sides, farthest first.
    let light = Vec2::new(-0.6, -0.8);
    let mut quads: Vec<(f64, [Point; 4], f32)> = vec![];
    for poly in &polys {
        let area: f64 = poly.windows(2).map(|w| w[0].x * w[1].y - w[1].x * w[0].y).sum::<f64>() + {
            let (l, f) = (poly[poly.len() - 1], poly[0]);
            l.x * f.y - f.x * l.y
        };
        let sign = if area >= 0.0 { 1.0 } else { -1.0 };
        let n = poly.len();
        for i in 0..n {
            let (p, q) = (poly[i], poly[(i + 1) % n]);
            if p.distance(q) < 1e-9 {
                continue;
            }
            let edge = (q - p).normalize();
            // The outward normal (y points down).
            let normal = Vec2::new(edge.y, -edge.x) * sign;
            let lit = (0.5 + 0.5 * normal.dot(light)) as f32;
            let k = 1.0 - e.shade * (1.0 - lit);
            let mid = p.midpoint(q);
            // Behind, the sides nearest the far face are farthest from the eye; in front, the
            // other way round.
            let depth_key = if e.front { -mid.to_vec2().dot(d) } else { mid.to_vec2().dot(d) };
            quads.push((depth_key, [p, q, far(q), far(p)], k));
        }
    }
    quads.sort_by(|x, y| y.0.partial_cmp(&x.0).unwrap_or(std::cmp::Ordering::Equal));
    let hair = tiny_skia::Stroke { width: (0.6 / scale) as f32, ..Default::default() };
    for (_, q, k) in quads {
        let mut b = BezPath::new();
        b.move_to(q[0]);
        b.line_to(q[1]);
        b.line_to(q[2]);
        b.line_to(q[3]);
        b.close_path();
        if let Some(sp) = to_skia_path(&b) {
            paint.set_color(skia_color(shade(e.color, k)));
            target.fill_path(&sp, &paint, FillRule::Winding, skia_xf(a), clip);
            // A hairline in the same colour hides the seams between faces.
            target.stroke_path(&sp, &paint, &hair, skia_xf(a), clip);
        }
    }
    // In front: its near face (lit), over the sides.
    if e.front {
        if let Some(sp) = to_skia_path(&face(&polys, &far)) {
            paint.set_color(skia_color(shade(e.color, 1.0)));
            target.fill_path(&sp, &paint, FillRule::EvenOdd, skia_xf(a), clip);
        }
    }
}

/// Fades an object drawn alone in `layer`: its opacity goes from `from` to `to` along the fade
/// (or out from its centre), `bx` being the object's box and `a` its units → layer pixels.
pub fn apply_fade(layer: &mut Pixmap, f: &Fade, bx: Rect, a: Affine) {
    if bx.width() <= 1e-9 || bx.height() <= 1e-9 || a.determinant().abs() < 1e-12 {
        return;
    }
    let inv = a.inverse();
    let (w, h) = (layer.width(), layer.height());
    let (sx, sy, ex, ey) = (f.start[0], f.start[1], f.end[0], f.end[1]);
    let (dx, dy) = (ex - sx, ey - sy);
    let l2 = (dx * dx + dy * dy).max(1e-9);
    let pixels = layer.pixels_mut();
    for y in 0..h {
        for x in 0..w {
            let i = (y * w + x) as usize;
            let px = pixels[i];
            if px.alpha() == 0 {
                continue;
            }
            let p = inv * Point::new(x as f64 + 0.5, y as f64 + 0.5);
            let (u, v) = ((p.x - bx.x0) / bx.width(), (p.y - bx.y0) / bx.height());
            let t = if f.radial { ((u - sx).powi(2) + (v - sy).powi(2)).sqrt() / l2.sqrt() } else { ((u - sx) * dx + (v - sy) * dy) / l2 };
            let o = f.from + (f.to - f.from) * t.clamp(0.0, 1.0) as f32;
            let k = o.clamp(0.0, 1.0);
            let m = |c: u8| (c as f32 * k + 0.5) as u8;
            pixels[i] = tiny_skia::PremultipliedColorU8::from_rgba(m(px.red()), m(px.green()), m(px.blue()), m(px.alpha())).unwrap_or(px);
        }
    }
}

/// A text frame's glyphs as outlines bent by the envelope or perspective of its box.
pub fn draw_warped_glyphs(target: &mut Pixmap, fl: &crate::text::FrameLayout, vfx: &VectorFx, bx: Rect, fx: Affine, clip: Option<&Mask>) {
    let mut paint = tiny_skia::Paint { anti_alias: true, ..Default::default() };
    for g in &fl.glyphs {
        let Some(gp) = g.font.glyph_path(g.gid) else { continue };
        let mut b = crate::strokes::skia_to_bez(&gp);
        b.apply_affine(crate::text::glyph_affine(Affine::IDENTITY, g));
        let warped = vfx.warp_path(&b, bx);
        if let Some(sp) = to_skia_path(&warped) {
            paint.set_color(skia_color(g.color));
            target.fill_path(&sp, &paint, FillRule::Winding, skia_xf(fx), clip);
        }
    }
    for d in &fl.decos {
        let r = Rect::new(d.x0, d.y - d.thick / 2.0, d.x1, d.y + d.thick / 2.0);
        let warped = vfx.warp_path(&kurbo::Shape::to_path(&r, 0.1), bx);
        if let Some(sp) = to_skia_path(&warped) {
            paint.set_color(skia_color(d.color));
            target.fill_path(&sp, &paint, FillRule::Winding, skia_xf(fx), clip);
        }
    }
}
