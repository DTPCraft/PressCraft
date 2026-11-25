//! Fills tiny-skia can't draw by itself — conical, square and shaped gradients, mesh fills,
//! two-colour patterns and procedural textures — made as a picture over the object's own box (or
//! one tile of the pattern) and used as the paint of its outline. Also the noise behind the
//! textures and small previews for the fill palette.

use crate::model::*;
use crate::render::{skia_color, skia_xf, to_skia_path};
use kurbo::{Affine, BezPath, Rect};
use tiny_skia::{FillRule, FilterQuality, Mask, Pixmap, PremultipliedColorU8, SpreadMode, Transform};

/// Fills `path` (local units, already converted) with any paint. `local` is the same path as
/// curves (for shaped gradients), `bbox` the object's box, `a` local → target pixels.
pub fn fill_path(target: &mut Pixmap, path: &tiny_skia::Path, local: &BezPath, p: &Paint, bbox: Rect, a: Affine, clip: Option<&Mask>) {
    fill_path_rule(target, path, local, p, bbox, a, clip, FillRule::EvenOdd)
}

/// The same with a fill rule (outlines are filled with Winding).
#[allow(clippy::too_many_arguments)]
pub fn fill_path_rule(target: &mut Pixmap, path: &tiny_skia::Path, local: &BezPath, p: &Paint, bbox: Rect, a: Affine, clip: Option<&Mask>, rule: FillRule) {
    match p {
        Paint::None => {}
        Paint::Solid(_) | Paint::Linear(_) | Paint::Radial(_) => {
            if let Some(paint) = crate::render::make_paint(p, bbox) {
                target.fill_path(path, &paint, rule, skia_xf(a), clip);
            }
        }
        Paint::Pattern(pf) => {
            let k = (a.determinant().abs().sqrt()).clamp(0.05, 64.0);
            let tile = pattern_tile(pf, k);
            let tr = Transform::from_rotate(pf.angle as f32).pre_scale((1.0 / k) as f32, (1.0 / k) as f32);
            let shader = tiny_skia::Pattern::new(tile.as_ref(), SpreadMode::Repeat, FilterQuality::Bilinear, 1.0, tr);
            let paint = tiny_skia::Paint { shader, anti_alias: true, ..Default::default() };
            target.fill_path(path, &paint, rule, skia_xf(a), clip);
        }
        _ => {
            if bbox.width() <= 1e-6 || bbox.height() <= 1e-6 {
                return;
            }
            let k = a.determinant().abs().sqrt();
            let img = box_image(p, local, bbox, k);
            let tr = Transform::from_translate(bbox.x0 as f32, bbox.y0 as f32).pre_scale((bbox.width() / img.width() as f64) as f32, (bbox.height() / img.height() as f64) as f32);
            let shader = tiny_skia::Pattern::new(img.as_ref(), SpreadMode::Pad, FilterQuality::Bilinear, 1.0, tr);
            let paint = tiny_skia::Paint { shader, anti_alias: true, ..Default::default() };
            target.fill_path(path, &paint, rule, skia_xf(a), clip);
        }
    }
}

/// The paint over the object's box as a picture, `k` target pixels per local unit (at most
/// 640 pixels across, the fills are smooth).
pub fn box_image(p: &Paint, local: &BezPath, bbox: Rect, k: f64) -> Pixmap {
    let scale = (k.max(0.05)).min(640.0 / bbox.width().max(bbox.height()).max(1e-6));
    let w = ((bbox.width() * scale).ceil() as u32).clamp(2, 640);
    let h = ((bbox.height() * scale).ceil() as u32).clamp(2, 640);
    let mut pm = Pixmap::new(w, h).unwrap();
    // Shaped gradients go by the distance to the outline.
    let dist = if let Paint::Shaped(_) = p { Some(distance_field(local, bbox, w, h)) } else { None };
    let pixels = pm.pixels_mut();
    for y in 0..h {
        for x in 0..w {
            let (u, v) = ((x as f64 + 0.5) / w as f64, (y as f64 + 0.5) / h as f64);
            let c = match p {
                Paint::Shaped(g) => {
                    let d = dist.as_ref().map(|d| d[(y * w + x) as usize]).unwrap_or(0.0);
                    g.color_at(d)
                }
                Paint::Texture(t) => {
                    let (px, py) = (bbox.x0 + u * bbox.width(), bbox.y0 + v * bbox.height());
                    t.a.lerp(t.b, texture_value(t, px, py))
                }
                other => other.sample(u, v),
            };
            pixels[(y * w + x) as usize] = premul(c);
        }
    }
    pm
}

fn premul(c: Rgba) -> PremultipliedColorU8 {
    let c = crate::colormgmt::exposed(c);
    let a = c.a.clamp(0.0, 1.0);
    let ch = |v: f32| ((v.clamp(0.0, 1.0) * a) * 255.0 + 0.5) as u8;
    PremultipliedColorU8::from_rgba(ch(c.r), ch(c.g), ch(c.b), (a * 255.0 + 0.5) as u8).unwrap_or(PremultipliedColorU8::TRANSPARENT)
}

/// For each pixel of the box: 0 on the outline (or outside) growing to 1 at the point farthest
/// inside (a chamfer distance transform of the shape's mask).
fn distance_field(local: &BezPath, bbox: Rect, w: u32, h: u32) -> Vec<f32> {
    let mut mask = Mask::new(w, h).unwrap();
    let to_img = Affine::scale_non_uniform(w as f64 / bbox.width(), h as f64 / bbox.height()) * Affine::translate((-bbox.x0, -bbox.y0));
    if let Some(sp) = to_skia_path(local) {
        mask.fill_path(&sp, FillRule::EvenOdd, false, skia_xf(to_img));
    }
    let (wi, hi) = (w as usize, h as usize);
    let big = 1e9f32;
    let mut d: Vec<f32> = mask.data().iter().map(|&m| if m > 127 { big } else { 0.0 }).collect();
    // Treat the box's border as outside too.
    for x in 0..wi {
        d[x] = d[x].min(0.5);
        d[(hi - 1) * wi + x] = d[(hi - 1) * wi + x].min(0.5);
    }
    for y in 0..hi {
        d[y * wi] = d[y * wi].min(0.5);
        d[y * wi + wi - 1] = d[y * wi + wi - 1].min(0.5);
    }
    let (o, dg) = (1.0f32, std::f32::consts::SQRT_2);
    for y in 0..hi {
        for x in 0..wi {
            let i = y * wi + x;
            let mut v = d[i];
            if x > 0 {
                v = v.min(d[i - 1] + o);
            }
            if y > 0 {
                v = v.min(d[i - wi] + o);
                if x > 0 {
                    v = v.min(d[i - wi - 1] + dg);
                }
                if x + 1 < wi {
                    v = v.min(d[i - wi + 1] + dg);
                }
            }
            d[i] = v;
        }
    }
    for y in (0..hi).rev() {
        for x in (0..wi).rev() {
            let i = y * wi + x;
            let mut v = d[i];
            if x + 1 < wi {
                v = v.min(d[i + 1] + o);
            }
            if y + 1 < hi {
                v = v.min(d[i + wi] + o);
                if x + 1 < wi {
                    v = v.min(d[i + wi + 1] + dg);
                }
                if x > 0 {
                    v = v.min(d[i + wi - 1] + dg);
                }
            }
            d[i] = v;
        }
    }
    let max = d.iter().copied().filter(|v| *v < big).fold(1.0f32, f32::max);
    d.iter().map(|v| (v / max).clamp(0.0, 1.0)).collect()
}

/// One tile of a pattern at `k` pixels per point.
pub fn pattern_tile(pf: &PatternFill, k: f64) -> Pixmap {
    let s = (pf.scale.max(1.0) * k).clamp(4.0, 512.0) as f32;
    let n = s.ceil() as u32;
    let mut pm = Pixmap::new(n, n).unwrap();
    pm.fill(skia_color(pf.bg));
    let mut paint = tiny_skia::Paint { anti_alias: true, ..Default::default() };
    paint.set_color(skia_color(pf.fg));
    let mut pb = tiny_skia::PathBuilder::new();
    let rect = |pb: &mut tiny_skia::PathBuilder, x: f32, y: f32, w: f32, h: f32| {
        if let Some(r) = tiny_skia::Rect::from_xywh(x, y, w, h) {
            pb.push_rect(r);
        }
    };
    let line_w = (s * 0.12).max(1.0);
    match pf.kind {
        PatternKind::Stripes => rect(&mut pb, 0.0, 0.0, s, s * 0.5),
        PatternKind::Dots => pb.push_circle(s / 2.0, s / 2.0, s * 0.22),
        PatternKind::Checker => {
            rect(&mut pb, 0.0, 0.0, s / 2.0, s / 2.0);
            rect(&mut pb, s / 2.0, s / 2.0, s / 2.0, s / 2.0);
        }
        PatternKind::Grid => {
            rect(&mut pb, 0.0, 0.0, s, line_w);
            rect(&mut pb, 0.0, 0.0, line_w, s);
        }
        PatternKind::Diagonal | PatternKind::Crosshatch => {
            let mut st = tiny_skia::PathBuilder::new();
            for off in [-s, 0.0, s] {
                st.move_to(off, s);
                st.line_to(off + s, 0.0);
                if pf.kind == PatternKind::Crosshatch {
                    st.move_to(off, 0.0);
                    st.line_to(off + s, s);
                }
            }
            if let Some(p) = st.finish() {
                let stroke = tiny_skia::Stroke { width: line_w * 1.4, ..Default::default() };
                pm.stroke_path(&p, &paint, &stroke, Transform::identity(), None);
            }
        }
        PatternKind::Waves => {
            let mut st = tiny_skia::PathBuilder::new();
            st.move_to(0.0, s * 0.5);
            st.cubic_to(s * 0.25, s * 0.15, s * 0.25, s * 0.15, s * 0.5, s * 0.5);
            st.cubic_to(s * 0.75, s * 0.85, s * 0.75, s * 0.85, s, s * 0.5);
            if let Some(p) = st.finish() {
                let stroke = tiny_skia::Stroke { width: line_w * 1.5, line_cap: tiny_skia::LineCap::Round, ..Default::default() };
                pm.stroke_path(&p, &paint, &stroke, Transform::identity(), None);
            }
        }
        PatternKind::Bricks => {
            let m = line_w * 0.8;
            rect(&mut pb, 0.0, 0.0, s, m);
            rect(&mut pb, 0.0, s / 2.0, s, m);
            rect(&mut pb, s / 2.0, 0.0, m, s / 2.0);
            rect(&mut pb, 0.0, s / 2.0, m, s / 2.0);
        }
        PatternKind::Hexagons => {
            let mut st = tiny_skia::PathBuilder::new();
            let (r, cx, cy) = (s * 0.45, s / 2.0, s / 2.0);
            for i in 0..=6 {
                let t = std::f32::consts::FRAC_PI_6 + i as f32 * std::f32::consts::TAU / 6.0;
                let (x, y) = (cx + r * t.cos(), cy + r * t.sin());
                if i == 0 {
                    st.move_to(x, y);
                } else {
                    st.line_to(x, y);
                }
            }
            if let Some(p) = st.finish() {
                let stroke = tiny_skia::Stroke { width: line_w, ..Default::default() };
                pm.stroke_path(&p, &paint, &stroke, Transform::identity(), None);
            }
        }
        PatternKind::Zigzag => {
            let mut st = tiny_skia::PathBuilder::new();
            st.move_to(0.0, s * 0.7);
            st.line_to(s * 0.5, s * 0.3);
            st.line_to(s, s * 0.7);
            if let Some(p) = st.finish() {
                let stroke = tiny_skia::Stroke { width: line_w * 1.5, line_join: tiny_skia::LineJoin::Miter, ..Default::default() };
                pm.stroke_path(&p, &paint, &stroke, Transform::identity(), None);
            }
        }
        PatternKind::Scales => {
            let mut st = tiny_skia::PathBuilder::new();
            for (cx, cy) in [(0.0, 0.0), (s, 0.0), (s / 2.0, s / 2.0), (0.0, s), (s, s)] {
                st.push_circle(cx, cy, s * 0.5);
            }
            if let Some(p) = st.finish() {
                let stroke = tiny_skia::Stroke { width: line_w, ..Default::default() };
                pm.stroke_path(&p, &paint, &stroke, Transform::identity(), None);
            }
        }
        PatternKind::Stars => {
            let (cx, cy, r) = (s / 2.0, s / 2.0, s * 0.32);
            for i in 0..10 {
                let t = -std::f32::consts::FRAC_PI_2 + i as f32 * std::f32::consts::PI / 5.0;
                let rr = if i % 2 == 0 { r } else { r * 0.45 };
                let (x, y) = (cx + rr * t.cos(), cy + rr * t.sin());
                if i == 0 {
                    pb.move_to(x, y);
                } else {
                    pb.line_to(x, y);
                }
            }
            pb.close();
        }
    }
    if let Some(p) = pb.finish() {
        pm.fill_path(&p, &paint, FillRule::Winding, Transform::identity(), None);
    }
    pm
}

// ---------------------------------------------------------------------------------------------
// Noise

fn hash(x: i32, y: i32, seed: u32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x8da6_b343) ^ (y as u32).wrapping_mul(0xd816_3841) ^ seed.wrapping_mul(0xcb1a_b31f);
    h ^= h >> 13;
    h = h.wrapping_mul(0x85eb_ca6b);
    h ^= h >> 16;
    (h & 0xFFFF) as f32 / 65535.0
}

/// Smooth value noise in 0..1.
pub fn noise(x: f64, y: f64, seed: u32) -> f32 {
    let (xi, yi) = (x.floor() as i32, y.floor() as i32);
    let (fx, fy) = ((x - x.floor()) as f32, (y - y.floor()) as f32);
    let s = |t: f32| t * t * (3.0 - 2.0 * t);
    let (u, v) = (s(fx), s(fy));
    let a = hash(xi, yi, seed) + (hash(xi + 1, yi, seed) - hash(xi, yi, seed)) * u;
    let b = hash(xi, yi + 1, seed) + (hash(xi + 1, yi + 1, seed) - hash(xi, yi + 1, seed)) * u;
    a + (b - a) * v
}

/// Fractal noise: octaves of value noise, 0..1.
pub fn fbm(x: f64, y: f64, seed: u32, octaves: u32) -> f32 {
    let (mut sum, mut amp, mut freq, mut norm) = (0.0f32, 0.5f32, 1.0f64, 0.0f32);
    for o in 0..octaves {
        sum += noise(x * freq, y * freq, seed.wrapping_add(o * 101)) * amp;
        norm += amp;
        amp *= 0.5;
        freq *= 2.0;
    }
    sum / norm.max(1e-6)
}

/// The texture's value (0..1) at a point in points.
pub fn texture_value(t: &TextureFill, x: f64, y: f64) -> f32 {
    let s = t.scale.max(1.0);
    let (u, v) = (x / s, y / s);
    match t.kind {
        TextureKind::Clouds => fbm(u, v, t.seed, 5),
        TextureKind::Marble => {
            let n = fbm(u, v, t.seed, 5) as f64;
            (((u * 2.0 + n * 6.0).sin() + 1.0) / 2.0).powf(0.7) as f32
        }
        TextureKind::Wood => {
            let n = fbm(u * 0.6, v * 3.0, t.seed, 3) as f64;
            let r = ((u * u + (v * 0.25) * (v * 0.25)).sqrt() * 6.0 + n * 3.0).fract();
            (r * r) as f32
        }
        TextureKind::Granite => {
            let n = fbm(u * 6.0, v * 6.0, t.seed, 4);
            if n > 0.62 {
                1.0
            } else {
                n * 0.8
            }
        }
        TextureKind::Waves => {
            let n = fbm(u, v, t.seed, 3) as f64;
            (((u * 3.0 + n * 4.0).sin() * (v * 2.0 + n * 3.0).cos() + 1.0) / 2.0) as f32
        }
        TextureKind::Cells => {
            // Distance to the nearest of one random point per cell.
            let (cx, cy) = (u.floor() as i32, v.floor() as i32);
            let mut best = f64::MAX;
            for dy in -1..=1 {
                for dx in -1..=1 {
                    let (gx, gy) = (cx + dx, cy + dy);
                    let px = gx as f64 + hash(gx, gy, t.seed) as f64;
                    let py = gy as f64 + hash(gx, gy, t.seed ^ 0x55) as f64;
                    best = best.min((px - u).hypot(py - v));
                }
            }
            (best / 1.1).min(1.0) as f32
        }
    }
}

/// A small square preview of a paint (fill palette swatches).
pub fn preview(p: &Paint, px: u32) -> Pixmap {
    let px = px.clamp(4, 256);
    let bbox = Rect::new(0.0, 0.0, 100.0, 100.0);
    let mut pm = Pixmap::new(px, px).unwrap();
    let path = kurbo::Shape::to_path(&bbox, 0.1);
    let k = px as f64 / 100.0;
    if let Some(sp) = to_skia_path(&kurbo::Shape::to_path(&bbox, 0.1)) {
        fill_path(&mut pm, &sp, &path, p, bbox, Affine::scale(k), None);
    }
    pm
}
