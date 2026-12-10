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
            let tr = Transform::from_translate(pf.offset[0] as f32, pf.offset[1] as f32).pre_concat(Transform::from_rotate(pf.angle as f32)).pre_scale((1.0 / k) as f32, (1.0 / k) as f32);
            let shader = tiny_skia::Pattern::new(tile.as_ref(), SpreadMode::Repeat, FilterQuality::Bilinear, 1.0, tr);
            let paint = tiny_skia::Paint { shader, anti_alias: true, ..Default::default() };
            target.fill_path(path, &paint, rule, skia_xf(a), clip);
        }
        Paint::Dots(d) => fill_dots(target, path, d, bbox, a, clip, rule),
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
    // A mesh whose nodes were dragged: its cells drawn as shaded triangles.
    if let Paint::Mesh(m) = p {
        if m.warped() {
            for (px, c) in pm.pixels_mut().iter_mut().zip(m.raster(w as usize, h as usize)) {
                *px = premul(c);
            }
            return pm;
        }
    }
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
                    let (px, py) = (bbox.x0 + u * bbox.width() - t.offset[0], bbox.y0 + v * bbox.height() - t.offset[1]);
                    t.a.lerp(t.b, texture_value(t, px, py))
                }
                Paint::Procedural(pf) => {
                    let (px, py) = (bbox.x0 + u * bbox.width(), bbox.y0 + v * bbox.height());
                    pf.colors.color_at(proc_value(pf, px, py))
                }
                other => other.sample(u, v),
            };
            pixels[(y * w + x) as usize] = premul(c);
        }
    }
    pm
}

fn premul(c: Rgba) -> PremultipliedColorU8 {
    let c = crate::colormgmt::exposed(crate::spot::filter(c));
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

/// Draws motif shapes (a pattern tile's, a symbol's, a line's motif) scaled by `m` into `pm`;
/// `tint` paints them all in that colour instead of their own.
pub fn draw_shapes(pm: &mut Pixmap, shapes: &[MotifShape], m: Affine, tint: Option<&Paint>, clip: Option<&Mask>) {
    // Tinted with a colour, a motif of several colours keeps its light and shade: each colour
    // becomes the tint, as much lighter or darker as it was than the motif's first colour.
    let lum = |c: Rgba| 0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b;
    let base = shapes.iter().find_map(|s| match &s.fill {
        Paint::Solid(c) => Some(*c),
        _ => s.stroke.as_ref().and_then(|(p, _)| if let Paint::Solid(c) = p { Some(*c) } else { None }),
    });
    let shade = |own: &Paint| -> Option<Paint> {
        let (Some(Paint::Solid(t)), Some(b), Paint::Solid(c)) = (tint, base, own) else { return tint.cloned() };
        let (lb, lc) = (lum(b) as f64, lum(*c) as f64);
        let k = |x: f32, f: f64, up: bool| -> f32 { if up { (x as f64 + (1.0 - x as f64) * f) as f32 } else { (x as f64 * f) as f32 } };
        let out = if (lc - lb).abs() < 0.02 {
            *t
        } else if lc > lb {
            let f = ((lc - lb) / (1.0 - lb).max(0.05)).clamp(0.0, 1.0);
            Rgba { r: k(t.r, f, true), g: k(t.g, f, true), b: k(t.b, f, true), a: t.a * c.a }
        } else {
            let f = (lc / lb.max(0.05)).clamp(0.0, 1.0);
            Rgba { r: k(t.r, f, false), g: k(t.g, f, false), b: k(t.b, f, false), a: t.a * c.a }
        };
        Some(Paint::Solid(out))
    };
    for s in shapes {
        let local = s.path.to_bez();
        let Some(sp) = to_skia_path(&local) else { continue };
        let bbox = kurbo::Shape::bounding_box(&local);
        let tinted = if tint.is_some() { shade(&s.fill) } else { None };
        let fill = if s.fill.is_none() { &s.fill } else { tinted.as_ref().unwrap_or(&s.fill) };
        fill_path(pm, &sp, &local, fill, bbox, m, clip);
        if let Some((p, w)) = &s.stroke {
            let tp = if tint.is_some() { shade(p) } else { None };
            let p = tp.as_ref().unwrap_or(p);
            let st = StrokeStyle { paint: p.clone(), width: *w, ..Default::default() };
            crate::strokes::draw(pm, &local, &st, bbox, m, clip, matches!(local.elements().last(), Some(kurbo::PathEl::ClosePath)));
        }
    }
}

/// One tile of a pattern at `k` pixels per point.
pub fn pattern_tile(pf: &PatternFill, k: f64) -> Pixmap {
    // A tile made from objects: their shapes (or picture) in a box `scale` points wide.
    if let Some(t) = &pf.tile {
        let (tw, th) = (t.w.max(1e-6), t.h.max(1e-6));
        let w_pt = pf.scale.max(1.0);
        let h_pt = w_pt * th / tw;
        let (nw, nh) = (((w_pt * k).round() as u32).clamp(2, 1024), ((h_pt * k).round() as u32).clamp(2, 1024));
        let mut pm = Pixmap::new(nw, nh).unwrap();
        if pf.bg.a > 0.0 {
            pm.fill(skia_color(pf.bg));
        }
        let m = Affine::scale_non_uniform(nw as f64 / tw, nh as f64 / th);
        if let Some(img) = &t.image {
            let tr = skia_xf(Affine::scale_non_uniform(nw as f64 / img.w() as f64, nh as f64 / img.h() as f64));
            pm.draw_pixmap(0, 0, img.0.as_ref().as_ref(), &tiny_skia::PixmapPaint { quality: FilterQuality::Bilinear, ..Default::default() }, tr, None);
        }
        draw_shapes(&mut pm, &t.shapes, m, None, None);
        return pm;
    }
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
        PatternKind::Triangles => {
            pb.move_to(0.0, s);
            pb.line_to(s / 2.0, 0.0);
            pb.line_to(s, s);
            pb.close();
        }
        PatternKind::Diamonds => {
            pb.move_to(s / 2.0, 0.0);
            pb.line_to(s, s / 2.0);
            pb.line_to(s / 2.0, s);
            pb.line_to(0.0, s / 2.0);
            pb.close();
        }
        PatternKind::Crosses => {
            let t = s * 0.12;
            rect(&mut pb, s / 2.0 - t, s * 0.25, t * 2.0, s * 0.5);
            rect(&mut pb, s * 0.25, s / 2.0 - t, s * 0.5, t * 2.0);
        }
        PatternKind::Hearts => {
            let (cx, cy, r) = (s / 2.0, s * 0.42, s * 0.16);
            pb.move_to(cx, cy + r * 2.4);
            pb.cubic_to(cx - r * 3.2, cy + r * 0.4, cx - r * 1.6, cy - r * 2.0, cx, cy - r * 0.4);
            pb.cubic_to(cx + r * 1.6, cy - r * 2.0, cx + r * 3.2, cy + r * 0.4, cx, cy + r * 2.4);
            pb.close();
        }
        PatternKind::Herringbone => {
            let mut st = tiny_skia::PathBuilder::new();
            for off in [-s, 0.0] {
                st.move_to(0.0, s * 0.5 + off);
                st.line_to(s * 0.5, off);
                st.move_to(s * 0.5, off);
                st.line_to(s, s * 0.5 + off);
                st.move_to(0.0, s + off);
                st.line_to(s * 0.5, s * 0.5 + off);
                st.move_to(s * 0.5, s * 0.5 + off);
                st.line_to(s, s + off);
            }
            if let Some(p) = st.finish() {
                let stroke = tiny_skia::Stroke { width: line_w * 1.6, line_cap: tiny_skia::LineCap::Square, ..Default::default() };
                pm.stroke_path(&p, &paint, &stroke, Transform::identity(), None);
            }
        }
        PatternKind::Weave => {
            let h = s / 2.0;
            let g = line_w * 0.6;
            for (x, y, horiz) in [(0.0, 0.0, true), (h, 0.0, false), (0.0, h, false), (h, h, true)] {
                if horiz {
                    for k in 0..3 {
                        rect(&mut pb, x + g, y + g + k as f32 * (h - 2.0 * g) / 3.0, h - 2.0 * g, (h - 2.0 * g) / 3.0 - g * 0.5);
                    }
                } else {
                    for k in 0..3 {
                        rect(&mut pb, x + g + k as f32 * (h - 2.0 * g) / 3.0, y + g, (h - 2.0 * g) / 3.0 - g * 0.5, h - 2.0 * g);
                    }
                }
            }
        }
        PatternKind::Plaid => {
            let mut light = paint.clone();
            let c = pf.fg;
            light.set_color(skia_color(Rgba { a: c.a * 0.45, ..c }));
            let mut bands = tiny_skia::PathBuilder::new();
            if let Some(r) = tiny_skia::Rect::from_xywh(0.0, s * 0.3, s, s * 0.4) {
                bands.push_rect(r);
            }
            if let Some(r) = tiny_skia::Rect::from_xywh(s * 0.3, 0.0, s * 0.4, s) {
                bands.push_rect(r);
            }
            if let Some(p) = bands.finish() {
                pm.fill_path(&p, &light, FillRule::Winding, Transform::identity(), None);
            }
            rect(&mut pb, 0.0, s * 0.47, s, line_w * 0.6);
            rect(&mut pb, s * 0.47, 0.0, line_w * 0.6, s);
        }
        PatternKind::Houndstooth => {
            let q = s / 4.0;
            // The classic broken check: a square, two teeth and a slanted tail.
            rect(&mut pb, 0.0, 0.0, q * 2.0, q * 2.0);
            pb.move_to(q * 2.0, 0.0);
            pb.line_to(q * 3.0, 0.0);
            pb.line_to(q * 2.0, q);
            pb.close();
            pb.move_to(0.0, q * 2.0);
            pb.line_to(q, q * 2.0);
            pb.line_to(0.0, q * 3.0);
            pb.close();
            pb.move_to(q * 2.0, q * 2.0);
            pb.line_to(s, q);
            pb.line_to(s, q * 2.0);
            pb.line_to(q * 2.0, s);
            pb.line_to(q, s);
            pb.close();
        }
        PatternKind::Circles => {
            let mut st = tiny_skia::PathBuilder::new();
            st.push_circle(s / 2.0, s / 2.0, s * 0.38);
            st.push_circle(s / 2.0, s / 2.0, s * 0.2);
            if let Some(p) = st.finish() {
                let stroke = tiny_skia::Stroke { width: line_w, ..Default::default() };
                pm.stroke_path(&p, &paint, &stroke, Transform::identity(), None);
            }
        }
        PatternKind::Leaves => {
            let (cx, cy) = (s / 2.0, s / 2.0);
            let (l, w) = (s * 0.4, s * 0.17);
            pb.move_to(cx - l, cy + l * 0.5);
            pb.cubic_to(cx - l * 0.2, cy - w * 2.2, cx + l * 0.6, cy - w * 1.4, cx + l, cy - l * 0.5);
            pb.cubic_to(cx + l * 0.2, cy + w * 2.2, cx - l * 0.6, cy + w * 1.4, cx - l, cy + l * 0.5);
            pb.close();
        }
        PatternKind::Chevron => {
            // Two bands of «V» across the tile.
            for y in [0.0, s / 2.0] {
                let t = s * 0.18;
                pb.move_to(0.0, y + s * 0.25);
                pb.line_to(s / 2.0, y);
                pb.line_to(s, y + s * 0.25);
                pb.line_to(s, y + s * 0.25 + t);
                pb.line_to(s / 2.0, y + t);
                pb.line_to(0.0, y + s * 0.25 + t);
                pb.close();
            }
        }
        PatternKind::Polka => {
            pb.push_circle(s * 0.25, s * 0.25, s * 0.14);
            pb.push_circle(s * 0.75, s * 0.75, s * 0.14);
        }
        PatternKind::Cubes => {
            // Tumbling blocks: each cube's top lit, its two sides in the motif's colour and half of it.
            let (cx, h) = (s / 2.0, s / 2.0);
            let mut left = tiny_skia::PathBuilder::new();
            left.move_to(0.0, h * 0.5);
            left.line_to(cx, h);
            left.line_to(cx, s);
            left.line_to(0.0, s - h * 0.5);
            left.close();
            if let Some(p) = left.finish() {
                pm.fill_path(&p, &paint, FillRule::Winding, Transform::identity(), None);
            }
            let mut half = paint.clone();
            half.set_color(skia_color(pf.fg.lerp(pf.bg, 0.5)));
            let mut right = tiny_skia::PathBuilder::new();
            right.move_to(cx, h);
            right.line_to(s, h * 0.5);
            right.line_to(s, s - h * 0.5);
            right.line_to(cx, s);
            right.close();
            if let Some(p) = right.finish() {
                pm.fill_path(&p, &half, FillRule::Winding, Transform::identity(), None);
            }
        }
        PatternKind::GreekKey => {
            // A meander line through the tile.
            let mut st = tiny_skia::PathBuilder::new();
            let q = s / 4.0;
            st.move_to(0.0, q * 3.0);
            st.line_to(q * 3.0, q * 3.0);
            st.line_to(q * 3.0, q);
            st.line_to(q, q);
            st.line_to(q, q * 2.0);
            st.line_to(q * 2.0, q * 2.0);
            st.move_to(q * 3.0, q * 3.0);
            st.line_to(s, q * 3.0);
            if let Some(p) = st.finish() {
                let stroke = tiny_skia::Stroke { width: line_w * 1.2, line_join: tiny_skia::LineJoin::Miter, ..Default::default() };
                pm.stroke_path(&p, &paint, &stroke, Transform::identity(), None);
            }
        }
        PatternKind::Tiles => {
            // Roof tiles: rounded bottoms, rows shifted by half.
            let mut st = tiny_skia::PathBuilder::new();
            for (cx, cy) in [(s * 0.25, s * 0.5), (s * 0.75, s * 0.5), (0.0, s), (s * 0.5, s), (s, s)] {
                st.move_to(cx - s * 0.25, cy - s * 0.5);
                st.line_to(cx - s * 0.25, cy - s * 0.25);
                st.cubic_to(cx - s * 0.25, cy + s * 0.02, cx + s * 0.25, cy + s * 0.02, cx + s * 0.25, cy - s * 0.25);
                st.line_to(cx + s * 0.25, cy - s * 0.5);
            }
            if let Some(p) = st.finish() {
                let stroke = tiny_skia::Stroke { width: line_w, ..Default::default() };
                pm.stroke_path(&p, &paint, &stroke, Transform::identity(), None);
            }
        }
        PatternKind::Flowers => {
            // Five round petals round a heart.
            let (cx, cy, r) = (s / 2.0, s / 2.0, s * 0.13);
            for i in 0..5 {
                let t = -std::f32::consts::FRAC_PI_2 + i as f32 * std::f32::consts::TAU / 5.0;
                pb.push_circle(cx + t.cos() * r * 1.35, cy + t.sin() * r * 1.35, r);
            }
            if let Some(p) = pb.finish() {
                pm.fill_path(&p, &paint, FillRule::Winding, Transform::identity(), None);
            }
            pb = tiny_skia::PathBuilder::new();
            let mut heart = paint.clone();
            heart.set_color(skia_color(pf.bg));
            let mut c = tiny_skia::PathBuilder::new();
            c.push_circle(cx, cy, r * 0.55);
            if let Some(p) = c.finish() {
                pm.fill_path(&p, &heart, FillRule::Winding, Transform::identity(), None);
            }
        }
        PatternKind::Rings => {
            // Rings linked across the tile's edges.
            let mut st = tiny_skia::PathBuilder::new();
            for (cx, cy) in [(0.0, 0.0), (s, 0.0), (0.0, s), (s, s), (s / 2.0, s / 2.0)] {
                st.push_circle(cx, cy, s * 0.36);
            }
            if let Some(p) = st.finish() {
                let stroke = tiny_skia::Stroke { width: line_w, ..Default::default() };
                pm.stroke_path(&p, &paint, &stroke, Transform::identity(), None);
            }
        }
        PatternKind::Clover => {
            // Four round leaves round the middle (quatrefoils).
            let (cx, cy, r) = (s / 2.0, s / 2.0, s * 0.15);
            for (dx, dy) in [(0.0, -1.0), (1.0, 0.0), (0.0, 1.0), (-1.0, 0.0)] {
                pb.push_circle(cx + dx * r, cy + dy * r, r);
            }
        }
        PatternKind::Argyle => {
            // A diamond filling the tile, thin dashed lines crossing over it.
            let mut d = tiny_skia::PathBuilder::new();
            d.move_to(s / 2.0, 0.0);
            d.line_to(s, s / 2.0);
            d.line_to(s / 2.0, s);
            d.line_to(0.0, s / 2.0);
            d.close();
            if let Some(p) = d.finish() {
                pm.fill_path(&p, &paint, FillRule::Winding, Transform::identity(), None);
            }
            let mut st = tiny_skia::PathBuilder::new();
            st.move_to(0.0, 0.0);
            st.line_to(s, s);
            st.move_to(s, 0.0);
            st.line_to(0.0, s);
            if let Some(p) = st.finish() {
                let mut thin = paint.clone();
                thin.set_color(skia_color(pf.bg));
                let stroke = tiny_skia::Stroke { width: (line_w * 0.45).max(0.8), dash: tiny_skia::StrokeDash::new(vec![s * 0.05, s * 0.05], 0.0), ..Default::default() };
                pm.stroke_path(&p, &thin, &stroke, Transform::identity(), None);
            }
        }
        PatternKind::Quatrefoil => {
            let mut st = tiny_skia::PathBuilder::new();
            let (cx, cy, r) = (s / 2.0, s / 2.0, s * 0.17);
            for (dx, dy) in [(0.0, -1.0), (1.0, 0.0), (0.0, 1.0), (-1.0, 0.0)] {
                st.push_circle(cx + dx * r, cy + dy * r, r);
            }
            if let Some(p) = st.finish() {
                let stroke = tiny_skia::Stroke { width: line_w, ..Default::default() };
                pm.stroke_path(&p, &paint, &stroke, Transform::identity(), None);
            }
        }
        PatternKind::Trellis => {
            // A Moroccan trellis: bulging curves from each side's middle round the tile.
            let mut st = tiny_skia::PathBuilder::new();
            st.move_to(0.0, s * 0.5);
            st.cubic_to(s * 0.25, s * 0.5, s * 0.25, 0.0, s * 0.5, 0.0);
            st.cubic_to(s * 0.75, 0.0, s * 0.75, s * 0.5, s, s * 0.5);
            st.move_to(0.0, s * 0.5);
            st.cubic_to(s * 0.25, s * 0.5, s * 0.25, s, s * 0.5, s);
            st.cubic_to(s * 0.75, s, s * 0.75, s * 0.5, s, s * 0.5);
            if let Some(p) = st.finish() {
                let stroke = tiny_skia::Stroke { width: line_w * 1.2, ..Default::default() };
                pm.stroke_path(&p, &paint, &stroke, Transform::identity(), None);
            }
        }
        PatternKind::Seigaiha => {
            // Japanese waves: fans of rings, each row over the one behind it.
            let mut back = paint.clone();
            back.set_color(skia_color(pf.bg));
            for (cx, cy) in [(0.0, 0.0), (s, 0.0), (s * 0.5, s * 0.5), (0.0, s), (s, s)] {
                let mut f = tiny_skia::PathBuilder::new();
                f.push_circle(cx, cy, s * 0.5);
                if let Some(p) = f.finish() {
                    pm.fill_path(&p, &back, FillRule::Winding, Transform::identity(), None);
                }
                let mut st = tiny_skia::PathBuilder::new();
                for k in [0.48f32, 0.34, 0.2] {
                    st.push_circle(cx, cy, s * k);
                }
                if let Some(p) = st.finish() {
                    let stroke = tiny_skia::Stroke { width: line_w * 0.8, ..Default::default() };
                    pm.stroke_path(&p, &paint, &stroke, Transform::identity(), None);
                }
            }
        }
        PatternKind::Ogee => {
            let mut st = tiny_skia::PathBuilder::new();
            st.move_to(s * 0.5, 0.0);
            st.cubic_to(s * 0.5, s * 0.25, s, s * 0.25, s, s * 0.5);
            st.cubic_to(s, s * 0.75, s * 0.5, s * 0.75, s * 0.5, s);
            st.cubic_to(s * 0.5, s * 0.75, 0.0, s * 0.75, 0.0, s * 0.5);
            st.cubic_to(0.0, s * 0.25, s * 0.5, s * 0.25, s * 0.5, 0.0);
            if let Some(p) = st.finish() {
                let stroke = tiny_skia::Stroke { width: line_w, ..Default::default() };
                pm.stroke_path(&p, &paint, &stroke, Transform::identity(), None);
            }
        }
        PatternKind::Truchet => {
            // Quarter circles in four squares, turned alternately (Truchet tiles).
            let h = s / 2.0;
            let k = 0.552_284_8f32;
            let mut st = tiny_skia::PathBuilder::new();
            let mut quarter = |st: &mut tiny_skia::PathBuilder, cx: f32, cy: f32, r: f32, a0: f32| {
                let (s0, c0) = a0.sin_cos();
                let (s1, c1) = (a0 + std::f32::consts::FRAC_PI_2).sin_cos();
                st.move_to(cx + r * c0, cy + r * s0);
                st.cubic_to(cx + r * c0 - k * r * s0, cy + r * s0 + k * r * c0, cx + r * c1 + k * r * s1, cy + r * s1 - k * r * c1, cx + r * c1, cy + r * s1);
            };
            for i in 0..2 {
                for j in 0..2 {
                    let (x0, y0) = (i as f32 * h, j as f32 * h);
                    let half = std::f32::consts::FRAC_PI_2;
                    if (i + j) % 2 == 0 {
                        quarter(&mut st, x0, y0, h / 2.0, 0.0);
                        quarter(&mut st, x0 + h, y0 + h, h / 2.0, half * 2.0);
                    } else {
                        quarter(&mut st, x0 + h, y0, h / 2.0, half);
                        quarter(&mut st, x0, y0 + h, h / 2.0, half * 3.0);
                    }
                }
            }
            if let Some(p) = st.finish() {
                let stroke = tiny_skia::Stroke { width: line_w * 1.3, ..Default::default() };
                pm.stroke_path(&p, &paint, &stroke, Transform::identity(), None);
            }
        }
        PatternKind::Pinwheel => {
            let c = s / 2.0;
            for (ax, ay, bx, by) in [(0.0, 0.0, c, 0.0), (s, 0.0, s, c), (s, s, c, s), (0.0, s, 0.0, c)] {
                pb.move_to(ax, ay);
                pb.line_to(bx, by);
                pb.line_to(c, c);
                pb.close();
            }
        }
        PatternKind::Lattice => {
            let w = line_w * 2.2;
            rect(&mut pb, 0.0, s / 2.0 - w / 2.0, s, w);
            rect(&mut pb, s / 2.0 - w / 2.0, 0.0, w, s);
        }
        PatternKind::Arrows => {
            let (y0, y1, ym) = (s * 0.25, s * 0.75, s * 0.5);
            pb.move_to(s * 0.15, y0);
            pb.line_to(s * 0.45, y0);
            pb.line_to(s * 0.8, ym);
            pb.line_to(s * 0.45, y1);
            pb.line_to(s * 0.15, y1);
            pb.line_to(s * 0.5, ym);
            pb.close();
        }
        PatternKind::Spirals => {
            let mut st = tiny_skia::PathBuilder::new();
            let (cx, cy) = (s / 2.0, s / 2.0);
            for i in 0..=72 {
                let t = i as f32 / 72.0 * std::f32::consts::TAU * 2.5;
                let r = s * 0.42 * (i as f32 / 72.0);
                let (x, y) = (cx + r * t.cos(), cy + r * t.sin());
                if i == 0 {
                    st.move_to(x, y);
                } else {
                    st.line_to(x, y);
                }
            }
            if let Some(p) = st.finish() {
                let stroke = tiny_skia::Stroke { width: line_w, line_cap: tiny_skia::LineCap::Round, ..Default::default() };
                pm.stroke_path(&p, &paint, &stroke, Transform::identity(), None);
            }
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
        TextureKind::Cells => (cells(u, v, t.seed).0 / 1.1).min(1.0) as f32,
        TextureKind::Sand => {
            let grain = hash((u * 60.0) as i32, (v * 60.0) as i32, t.seed);
            (fbm(u * 2.0, v * 2.0, t.seed, 3) * 0.5 + grain * 0.5).clamp(0.0, 1.0)
        }
        TextureKind::Paper => {
            let fibres = noise(u * 40.0, v * 3.0, t.seed ^ 9) * 0.25 + noise(u * 3.0, v * 40.0, t.seed ^ 3) * 0.25;
            (fbm(u * 3.0, v * 3.0, t.seed, 4) * 0.3 + fibres + 0.2).clamp(0.0, 1.0)
        }
        TextureKind::Cloth => {
            let (a, b) = ((u * 24.0 * std::f64::consts::PI).sin(), (v * 24.0 * std::f64::consts::PI).sin());
            let weave = if ((u * 12.0).floor() as i64 + (v * 12.0).floor() as i64) % 2 == 0 { a.abs() } else { b.abs() };
            (weave as f32 * 0.7 + fbm(u * 8.0, v * 8.0, t.seed, 2) * 0.3).clamp(0.0, 1.0)
        }
        TextureKind::Leather => {
            let (d1, d2) = cells(u * 5.0, v * 5.0, t.seed);
            let crease = ((d2 - d1) * 6.0).min(1.0) as f32;
            (crease * 0.7 + fbm(u * 6.0, v * 6.0, t.seed, 3) * 0.3).clamp(0.0, 1.0)
        }
        TextureKind::Cork => {
            let spots = hash((u * 30.0) as i32, (v * 30.0) as i32, t.seed);
            let n = fbm(u * 4.0, v * 4.0, t.seed, 4);
            if spots > 0.82 {
                0.1
            } else {
                n * 0.6 + 0.3
            }
        }
        TextureKind::Concrete => {
            let pit = hash((u * 45.0) as i32, (v * 45.0) as i32, t.seed ^ 77);
            let n = fbm(u * 5.0, v * 5.0, t.seed, 5) * 0.6 + 0.25;
            if pit > 0.97 {
                n * 0.3
            } else {
                n
            }
        }
        TextureKind::Rust => {
            let n = fbm(u * 2.5, v * 2.5, t.seed, 6);
            let speck = fbm(u * 18.0, v * 18.0, t.seed ^ 5, 2);
            (n * n * 1.3 + speck * 0.25).clamp(0.0, 1.0)
        }
        TextureKind::Terrazzo => {
            let (d1, _) = cells(u * 3.0, v * 3.0, t.seed);
            let chip = hash((u * 3.0).floor() as i32, (v * 3.0).floor() as i32, t.seed ^ 31);
            if d1 < 0.22 {
                chip
            } else {
                0.85 + noise(u * 30.0, v * 30.0, t.seed) * 0.1
            }
        }
        TextureKind::Stone => {
            // Rounded stones with dark joints between them.
            let (d1, d2) = cells(u * 2.2, v * 2.2, t.seed);
            let joint = ((d2 - d1) * 5.0).min(1.0) as f32;
            (joint * (0.55 + fbm(u * 6.0, v * 6.0, t.seed, 4) * 0.45)).clamp(0.0, 1.0)
        }
        TextureKind::Denim => {
            // A diagonal twill with white flecks.
            let twill = (((u + v) * 40.0).sin() * 0.5 + 0.5) as f32;
            let fleck = noise(u * 60.0, v * 6.0, t.seed ^ 13);
            (twill * 0.55 + fleck * 0.35 + fbm(u * 3.0, v * 3.0, t.seed, 3) * 0.1).clamp(0.0, 1.0)
        }
        TextureKind::Foam => {
            // Bubbles: bright rims round dark middles.
            let (d1, _) = cells(u * 4.0, v * 4.0, t.seed);
            let rim = 1.0 - ((d1 - 0.42).abs() * 9.0).min(1.0);
            (rim as f32 * 0.8 + fbm(u * 8.0, v * 8.0, t.seed, 2) * 0.2).clamp(0.0, 1.0)
        }
        TextureKind::Smoke => {
            let warp = fbm(u, v, t.seed ^ 3, 4) as f64 * 2.0;
            let n = turbulence(u + warp, v * 0.6 + warp, t.seed, 6);
            (n * n * 1.6).clamp(0.0, 1.0)
        }
        TextureKind::Gravel => {
            let (d1, _) = cells(u * 7.0, v * 7.0, t.seed);
            let shade = hash((u * 7.0).floor() as i32, (v * 7.0).floor() as i32, t.seed ^ 91);
            if d1 < 0.4 {
                shade * 0.7 + 0.3
            } else {
                0.12
            }
        }
        TextureKind::Caustics => {
            // The bright web light makes at the bottom of a pool.
            let warp = fbm(u * 0.8, v * 0.8, t.seed ^ 7, 3) as f64 * 1.5;
            let (d1, d2) = cells(u * 2.0 + warp, v * 2.0 + warp, t.seed);
            let line = 1.0 - ((d2 - d1) * 7.0).min(1.0);
            (line * line) as f32
        }
        TextureKind::Fur => {
            // Long hairs: noise stretched one way, with darker roots.
            let n = fbm(u * 1.5, v * 9.0, t.seed, 4);
            let streak = turbulence(u * 3.0, v * 14.0, t.seed ^ 5, 3);
            (n * 0.6 + streak * 0.4).powf(1.2).clamp(0.0, 1.0)
        }
        TextureKind::Bark => {
            let n = fbm(u * 4.0, v * 0.8, t.seed, 5) as f64;
            (((n * 10.0).sin().abs()).powf(0.4) * 0.85 + fbm(u * 9.0, v * 9.0, t.seed ^ 3, 2) as f64 * 0.15) as f32
        }
        TextureKind::Crumpled => {
            let (d1, d2) = cells(u * 2.5, v * 2.5, t.seed);
            let ridge = (d2 - d1).min(1.0) as f32;
            (0.55 + 0.4 * ridge - 0.15 * fbm(u * 8.0, v * 8.0, t.seed ^ 11, 3)).clamp(0.0, 1.0)
        }
        TextureKind::Ice => {
            let (d1, d2) = cells(u * 1.8, v * 1.8, t.seed);
            let edge = 1.0 - ((d2 - d1) * 10.0).min(1.0);
            (0.55 * fbm(u * 3.0, v * 3.0, t.seed ^ 2, 4) + 0.45 * edge as f32).clamp(0.0, 1.0)
        }
        TextureKind::Moss => {
            let n = fbm(u * 6.0, v * 6.0, t.seed, 5);
            let patches = fbm(u * 1.2, v * 1.2, t.seed ^ 3, 3);
            (n * 0.6 + patches * 0.4).powf(1.3)
        }
        TextureKind::Strata => {
            let w = fbm(u * 0.8, v * 0.8, t.seed, 4) as f64;
            ((((v * 4.0 + w * 3.0) * std::f64::consts::PI).sin() * 0.5 + 0.5) * 0.8 + fbm(u * 6.0, v * 6.0, t.seed ^ 9, 2) as f64 * 0.2) as f32
        }
        TextureKind::Burlap => {
            let tau = std::f64::consts::TAU;
            let a = (u * 8.0 * tau).sin() * 0.5 + 0.5;
            let b = (v * 8.0 * tau).sin() * 0.5 + 0.5;
            (a.max(b) as f32 * 0.7 + fbm(u * 20.0, v * 20.0, t.seed, 2) * 0.3).clamp(0.0, 1.0)
        }
        TextureKind::Snow => {
            let n = fbm(u * 2.0, v * 2.0, t.seed, 4);
            let sparkle = if hash((u * 40.0) as i32, (v * 40.0) as i32, t.seed) > 0.985 { 1.0 } else { 0.0 };
            (0.8 + 0.15 * n + 0.05 * sparkle).min(1.0)
        }
    }
}

/// Worley noise: the distances to the nearest and second nearest of one random point per cell.
fn cells(u: f64, v: f64, seed: u32) -> (f64, f64) {
    let (cx, cy) = (u.floor() as i32, v.floor() as i32);
    let (mut d1, mut d2) = (f64::MAX, f64::MAX);
    for dy in -1..=1 {
        for dx in -1..=1 {
            let (gx, gy) = (cx + dx, cy + dy);
            let px = gx as f64 + hash(gx, gy, seed) as f64;
            let py = gy as f64 + hash(gx, gy, seed ^ 0x55) as f64;
            let d = (px - u).hypot(py - v);
            if d < d1 {
                d2 = d1;
                d1 = d;
            } else if d < d2 {
                d2 = d;
            }
        }
    }
    (d1, d2)
}

/// Turbulence: octaves of folded noise (|2n − 1|), 0..1.
fn turbulence(x: f64, y: f64, seed: u32, octaves: u32) -> f32 {
    let (mut sum, mut amp, mut freq, mut norm) = (0.0f32, 0.5f32, 1.0f64, 0.0f32);
    for o in 0..octaves {
        sum += (noise(x * freq, y * freq, seed.wrapping_add(o * 131)) * 2.0 - 1.0).abs() * amp;
        norm += amp;
        amp *= 0.5;
        freq *= 2.0;
    }
    sum / norm.max(1e-6)
}

/// A procedural fill's value (0..1, mapped to its colours) at a point in points.
pub fn proc_value(p: &ProcFill, x: f64, y: f64) -> f32 {
    let s = p.scale.max(1.0);
    let (sx, sy) = (x - p.offset[0], y - p.offset[1]);
    let (c, sn) = (p.angle.to_radians().cos(), p.angle.to_radians().sin());
    let (u, v) = ((sx * c + sy * sn) / s, (-sx * sn + sy * c) / s);
    let oct = p.detail.clamp(1, 8);
    let seed = p.seed;
    use std::f64::consts::{PI, TAU};
    let raw: f32 = match p.kind {
        ProcKind::Fractal => fbm(u, v, seed, oct),
        ProcKind::Turbulence => turbulence(u, v, seed, oct),
        ProcKind::Marble => (((u * 3.0 + turbulence(u, v, seed, oct) as f64 * 8.0).sin() + 1.0) / 2.0) as f32,
        ProcKind::Wood => {
            let r = (u * u + v * v).sqrt() * 8.0 + fbm(u, v, seed, oct) as f64 * 2.0;
            (r.fract() * 0.8 + 0.2 * fbm(u * 20.0, v * 2.0, seed, 2) as f64) as f32
        }
        ProcKind::Cells => cells(u * 2.0, v * 2.0, seed).0.min(1.0) as f32,
        ProcKind::Cracks => {
            let (d1, d2) = cells(u * 2.0, v * 2.0, seed);
            (((d2 - d1) / 0.12).min(1.0) * 0.9 + fbm(u * 4.0, v * 4.0, seed, 3) as f64 * 0.1) as f32
        }
        ProcKind::Spots => {
            let n = fbm(u * 1.5, v * 1.5, seed, oct);
            ((n - 0.45) * 6.0 + 0.5).clamp(0.0, 1.0)
        }
        ProcKind::Camouflage => (fbm(u, v, seed, oct.min(4)) * 4.0).floor() / 3.0,
        ProcKind::Rays => {
            let a = v.atan2(u);
            (((a * 12.0 + fbm(u, v, seed, oct) as f64 * 4.0).sin() + 1.0) / 2.0) as f32
        }
        ProcKind::Spiral => {
            let (a, r) = (v.atan2(u), (u * u + v * v).sqrt());
            (((a * 3.0 + r * TAU * 2.0).sin() + 1.0) / 2.0) as f32
        }
        ProcKind::Rings => {
            let r = (u * u + v * v).sqrt();
            (((r * TAU * 2.0 + fbm(u, v, seed, oct) as f64 * 3.0).sin() + 1.0) / 2.0) as f32
        }
        ProcKind::Plasma => {
            let w = (u.sin() + v.sin() + (u + v).sin() + ((u * u + v * v).sqrt() * PI).sin()) / 4.0;
            ((w + 1.0) / 2.0) as f32 * 0.8 + fbm(u, v, seed, oct) * 0.2
        }
        ProcKind::Fabric => {
            let (a, b) = ((u * 10.0 * PI).sin().abs(), (v * 10.0 * PI).sin().abs());
            let over = ((u * 5.0).floor() as i64 + (v * 5.0).floor() as i64) % 2 == 0;
            ((if over { a } else { b }) * 0.8) as f32 + fbm(u * 6.0, v * 6.0, seed, 2) * 0.2
        }
        ProcKind::Bark => {
            let n = fbm(u * 6.0, v * 0.6, seed, oct);
            (1.0 - ((n - 0.5).abs() * 4.0).min(1.0)) * 0.8 + fbm(u * 20.0, v * 20.0, seed, 2) * 0.2
        }
        ProcKind::Ridged => {
            // Ridged multifractal: sharp crests where the noise folds.
            let (mut sum, mut amp, mut freq, mut norm) = (0.0f32, 0.5f32, 1.0f64, 0.0f32);
            for o in 0..oct {
                let r = 1.0 - (noise(u * freq, v * freq, seed.wrapping_add(o * 77)) * 2.0 - 1.0).abs();
                sum += r * r * amp;
                norm += amp;
                amp *= 0.5;
                freq *= 2.0;
            }
            sum / norm.max(1e-6)
        }
        ProcKind::Swirl => {
            let (r, a) = ((u * u + v * v).sqrt(), v.atan2(u));
            let tw = a + r * 2.5;
            let (su, sv) = (r * tw.cos(), r * tw.sin());
            fbm(su * 2.0, sv * 2.0, seed, oct)
        }
        ProcKind::Interference => {
            // Two sets of rings crossing (a moiré).
            let r1 = ((u - 0.6).powi(2) + v * v).sqrt();
            let r2 = ((u + 0.6).powi(2) + v * v).sqrt();
            ((((r1 * TAU * 3.0).sin() + (r2 * TAU * 3.0).sin()) / 4.0 + 0.5) as f32 * 0.9 + fbm(u, v, seed, oct.min(3)) * 0.1).clamp(0.0, 1.0)
        }
        ProcKind::Lava => {
            let warp = fbm(u * 0.7, v * 0.7, seed ^ 5, oct) as f64 * 3.0;
            let (d1, d2) = cells(u * 1.5 + warp, v * 1.5 + warp, seed);
            let crack = 1.0 - ((d2 - d1) * 6.0).min(1.0);
            (crack as f32 * 0.85 + fbm(u * 3.0, v * 3.0, seed, 3) * 0.15).clamp(0.0, 1.0)
        }
        ProcKind::Flames => {
            // Tongues rising: noise stretched upwards, fading towards the top.
            let n = turbulence(u * 1.2, v * 0.45 + fbm(u, v, seed ^ 9, 2) as f64 * 0.6, seed, oct);
            let rise = (0.5 + v * 0.35).clamp(0.0, 1.0) as f32;
            (n * 1.5 * rise).clamp(0.0, 1.0)
        }
        ProcKind::Veins => {
            let n = fbm(u * 1.5, v * 1.5, seed, oct) as f64;
            let w = ((n * 18.0).sin().abs()).powf(0.15);
            (1.0 - w) as f32
        }
        ProcKind::Ripples => {
            let r = (u * u + v * v).sqrt();
            ((r * TAU * 4.0 + fbm(u, v, seed, oct) as f64 * 2.0).sin() * 0.5 + 0.5) as f32
        }
        ProcKind::Contours => {
            // Lines of equal height on a noise landscape (a map's contours).
            let n = fbm(u * 0.8, v * 0.8, seed, oct) as f64;
            let f = (n * 12.0).fract();
            let d = f.min(1.0 - f) * 2.0;
            (1.0 - (d * 6.0).min(1.0)) as f32
        }
        ProcKind::Crystals => {
            let (d1, _) = cells(u * 2.0, v * 2.0, seed);
            (d1 as f32 * 1.2 + hash((u * 2.0).floor() as i32, (v * 2.0).floor() as i32, seed) * 0.3).min(1.0)
        }
        ProcKind::Nebula => {
            let n = fbm(u * 0.7, v * 0.7, seed, oct);
            let t = turbulence(u * 1.5 + n as f64, v * 1.5, seed ^ 7, oct);
            (n * 0.6 + t * 0.4).powf(1.4)
        }
        ProcKind::Zebra => {
            let w = fbm(u * 0.6, v * 0.6, seed, oct.min(4)) as f64 * 4.0;
            ((((u * 3.0 + w) * PI).sin() * 4.0).clamp(-1.0, 1.0) * 0.5 + 0.5) as f32
        }
        ProcKind::Bubbles => {
            let (d1, _) = cells(u * 1.5, v * 1.5, seed);
            let ring = 1.0 - ((d1 - 0.35).abs() * 12.0).min(1.0);
            (ring as f32 * 0.9 + if d1 < 0.3 { 0.1 } else { 0.0 }).min(1.0)
        }
        ProcKind::Warp => {
            // A checkerboard bent by noise.
            let wu = u + fbm(u, v, seed, oct) as f64 * 1.5;
            let wv = v + fbm(u + 5.2, v + 1.3, seed, oct) as f64 * 1.5;
            if (wu.floor() as i64 + wv.floor() as i64).rem_euclid(2) == 0 {
                1.0
            } else {
                0.0
            }
        }
        ProcKind::Aurora => {
            let curtain = ((u * 1.5 + fbm(u * 0.5, v * 0.3, seed, oct) as f64 * 4.0) * PI).sin().abs().powf(4.0);
            (curtain as f32 * (0.4 + 0.6 * fbm(u * 0.3, v * 2.0, seed ^ 3, 3))).clamp(0.0, 1.0)
        }
    };
    (((raw - 0.5) as f64 * p.contrast.clamp(0.0, 3.0) + 0.5).clamp(0.0, 1.0)) as f32
}

/// Dots on a grid inside the object (vector, so they stay crisp at any zoom): their shape, size
/// and fade, the grid turned and shifted.
#[allow(clippy::too_many_arguments)]
fn fill_dots(target: &mut Pixmap, path: &tiny_skia::Path, d: &DotsFill, bbox: Rect, a: Affine, clip: Option<&Mask>, rule: FillRule) {
    let to = skia_xf(a);
    if d.bg.a > 0.0 {
        let mut paint = tiny_skia::Paint { anti_alias: true, ..Default::default() };
        paint.set_color(skia_color(d.bg));
        target.fill_path(path, &paint, rule, to, clip);
    }
    // The object as a mask (within the clip there is).
    let Some(mut mask) = Mask::new(target.width(), target.height()) else { return };
    mask.fill_path(path, rule, true, to);
    if let Some(c) = clip {
        for (v, c) in mask.data_mut().iter_mut().zip(c.data()) {
            *v = ((*v as u32 * *c as u32) / 255) as u8;
        }
    }
    let k = a.determinant().abs().sqrt().max(1e-6);
    // Too many dots to see: the grid gets coarser (at most about 120 000).
    let mut step = d.spacing.max(0.5);
    let area = bbox.width() * bbox.height();
    while area / (step * step) > 120_000.0 {
        step *= 1.5;
    }
    let (ca, sa) = (d.angle.to_radians().cos(), d.angle.to_radians().sin());
    let to_grid = |p: kurbo::Point| ((p.x - d.offset[0]) * ca + (p.y - d.offset[1]) * sa, -(p.x - d.offset[0]) * sa + (p.y - d.offset[1]) * ca);
    let corners = [bbox.origin(), kurbo::Point::new(bbox.x1, bbox.y0), kurbo::Point::new(bbox.x1, bbox.y1), kurbo::Point::new(bbox.x0, bbox.y1)].map(to_grid);
    let (gx0, gx1) = (corners.iter().map(|c| c.0).fold(f64::MAX, f64::min), corners.iter().map(|c| c.0).fold(f64::MIN, f64::max));
    let (gy0, gy1) = (corners.iter().map(|c| c.1).fold(f64::MAX, f64::min), corners.iter().map(|c| c.1).fold(f64::MIN, f64::max));
    let (fc, fs) = (d.fade_angle.to_radians().cos(), d.fade_angle.to_radians().sin());
    let proj: Vec<f64> = [bbox.origin(), kurbo::Point::new(bbox.x1, bbox.y0), kurbo::Point::new(bbox.x1, bbox.y1), kurbo::Point::new(bbox.x0, bbox.y1)].iter().map(|p| p.x * fc + p.y * fs).collect();
    let (p0, p1) = (proj.iter().copied().fold(f64::MAX, f64::min), proj.iter().copied().fold(f64::MIN, f64::max));
    let mut pb = tiny_skia::PathBuilder::new();
    let mut j = (gy0 / step).floor() as i64 - 1;
    while (j as f64) * step <= gy1 + step {
        let shift = if d.stagger && j.rem_euclid(2) == 1 { step / 2.0 } else { 0.0 };
        let mut i = ((gx0 - shift) / step).floor() as i64 - 1;
        while (i as f64) * step + shift <= gx1 + step {
            let (u, v) = (i as f64 * step + shift, j as f64 * step);
            let p = kurbo::Point::new(d.offset[0] + u * ca - v * sa, d.offset[1] + u * sa + v * ca);
            let t = if p1 > p0 { ((p.x * fc + p.y * fs) - p0) / (p1 - p0) } else { 0.0 };
            let r = d.size.max(0.05) / 2.0 * (1.0 - d.fade.clamp(0.0, 1.0) * t);
            if r * k > 0.15 {
                dot(&mut pb, d.shape, p, r, d.angle);
            }
            i += 1;
        }
        j += 1;
    }
    if let Some(p) = pb.finish() {
        let mut paint = tiny_skia::Paint { anti_alias: true, ..Default::default() };
        paint.set_color(skia_color(d.fg));
        target.fill_path(&p, &paint, FillRule::EvenOdd, to, Some(&mask));
    }
}

/// One dot of a dot fill, centred at `c`, `r` points across (half its size), turned with the grid.
fn dot(pb: &mut tiny_skia::PathBuilder, shape: DotShape, c: kurbo::Point, r: f64, angle: f64) {
    let (cx, cy, r) = (c.x as f32, c.y as f32, r as f32);
    let (ca, sa) = (angle.to_radians().cos() as f32, angle.to_radians().sin() as f32);
    let at = |x: f32, y: f32| (cx + x * ca - y * sa, cy + x * sa + y * ca);
    let poly = |pb: &mut tiny_skia::PathBuilder, pts: &[(f32, f32)]| {
        for (i, (x, y)) in pts.iter().enumerate() {
            let (px, py) = at(*x, *y);
            if i == 0 {
                pb.move_to(px, py);
            } else {
                pb.line_to(px, py);
            }
        }
        pb.close();
    };
    match shape {
        DotShape::Circle => pb.push_circle(cx, cy, r),
        DotShape::Ring => {
            pb.push_circle(cx, cy, r);
            pb.push_circle(cx, cy, r * 0.55);
        }
        DotShape::Square => poly(pb, &[(-r, -r), (r, -r), (r, r), (-r, r)]),
        DotShape::Diamond => poly(pb, &[(0.0, -r), (r, 0.0), (0.0, r), (-r, 0.0)]),
        DotShape::Line => poly(pb, &[(-r, -r * 0.3), (r, -r * 0.3), (r, r * 0.3), (-r, r * 0.3)]),
        DotShape::Star => {
            let pts: Vec<(f32, f32)> = (0..10)
                .map(|i| {
                    let t = -std::f32::consts::FRAC_PI_2 + i as f32 * std::f32::consts::PI / 5.0;
                    let rr = if i % 2 == 0 { r } else { r * 0.45 };
                    (rr * t.cos(), rr * t.sin())
                })
                .collect();
            poly(pb, &pts);
        }
        DotShape::Heart => {
            let s = r / 1.2;
            let pts: Vec<(f32, f32)> = (0..24)
                .map(|i| {
                    let t = i as f32 / 24.0 * std::f32::consts::TAU;
                    // The heart curve, scaled to the dot.
                    let x = 16.0 * t.sin().powi(3);
                    let y = -(13.0 * t.cos() - 5.0 * (2.0 * t).cos() - 2.0 * (3.0 * t).cos() - (4.0 * t).cos());
                    (x / 17.0 * s, y / 17.0 * s)
                })
                .collect();
            poly(pb, &pts);
        }
        DotShape::Triangle => poly(pb, &[(0.0, -r), (r * 0.87, r * 0.5), (-r * 0.87, r * 0.5)]),
        DotShape::Hexagon => {
            let pts: Vec<(f32, f32)> = (0..6).map(|i| i as f32 * std::f32::consts::TAU / 6.0).map(|t| (r * t.cos(), r * t.sin())).collect();
            poly(pb, &pts);
        }
        DotShape::Cross => {
            let w = r * 0.32;
            poly(pb, &[(-w, -r), (w, -r), (w, -w), (r, -w), (r, w), (w, w), (w, r), (-w, r), (-w, w), (-r, w), (-r, -w), (-w, -w)]);
        }
        DotShape::Ellipse => {
            let pts: Vec<(f32, f32)> = (0..20).map(|i| i as f32 / 20.0 * std::f32::consts::TAU).map(|t| (r * t.cos(), r * 0.55 * t.sin())).collect();
            poly(pb, &pts);
        }
        DotShape::Drop => {
            // A drop: round below, pointed above.
            let pts: Vec<(f32, f32)> = (0..20)
                .map(|i| {
                    let t = i as f32 / 20.0 * std::f32::consts::TAU;
                    let k = (1.0 - t.cos()) / 2.0;
                    (r * 0.75 * t.sin() * k.sqrt(), -r * t.cos())
                })
                .collect();
            poly(pb, &pts);
        }
        DotShape::Octagon => {
            let pts: Vec<(f32, f32)> = (0..8).map(|i| std::f32::consts::FRAC_PI_8 + i as f32 * std::f32::consts::TAU / 8.0).map(|t| (r * t.cos(), r * t.sin())).collect();
            poly(pb, &pts);
        }
        DotShape::Pentagon => {
            let pts: Vec<(f32, f32)> = (0..5).map(|i| -std::f32::consts::FRAC_PI_2 + i as f32 * std::f32::consts::TAU / 5.0).map(|t| (r * t.cos(), r * t.sin())).collect();
            poly(pb, &pts);
        }
        DotShape::Plus => {
            let w = r * 0.18;
            poly(pb, &[(-w, -r), (w, -r), (w, -w), (r, -w), (r, w), (w, w), (w, r), (-w, r), (-w, w), (-r, w), (-r, -w), (-w, -w)]);
        }
        DotShape::Asterisk => {
            // Three thin bars through the middle.
            let w = r * 0.14;
            for k in 0..3 {
                let t = k as f32 * std::f32::consts::PI / 3.0;
                let (c, s) = (t.cos(), t.sin());
                let rot = |x: f32, y: f32| (x * c - y * s, x * s + y * c);
                poly(pb, &[rot(-r, -w), rot(r, -w), rot(r, w), rot(-r, w)]);
            }
        }
        DotShape::Moon => {
            // A crescent: the outer circle's left side, then the inner circle's left side back.
            let mut pts: Vec<(f32, f32)> = (0..=20).map(|i| (40.0f32 + i as f32 * 14.0).to_radians()).map(|t| (r * t.cos(), r * t.sin())).collect();
            let rr = r * 0.766;
            pts.extend((0..=20).map(|i| (303.0f32 - i as f32 * (246.0 / 20.0)).to_radians()).map(|t| (r * 0.35 + rr * t.cos(), rr * t.sin())));
            poly(pb, &pts);
        }
        DotShape::Flower => {
            let pr = r * 0.42;
            for i in 0..5 {
                let t = -std::f32::consts::FRAC_PI_2 + i as f32 * std::f32::consts::TAU / 5.0;
                let (px, py) = at(t.cos() * r * 0.55, t.sin() * r * 0.55);
                pb.push_circle(px, py, pr);
            }
        }
    }
}
