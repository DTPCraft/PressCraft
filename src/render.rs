//! Draws documents with tiny-skia: pages and their master items, vector shapes with solid and
//! gradient fills, strokes with caps, joins and dashes, text from the composer, pixel layers,
//! adjustment layers on what lies below, blend modes, opacity, layer masks, content clipped to
//! frames, and layer effects (drop shadow, inner shadow, outer glow, outline, colour overlay,
//! blur). The same code renders the canvas, thumbnails and exports.

use crate::model::{Document, Effects, Geom, Gradient, Kind, Node, Page, Paint, Rgba, StrokeStyle};
use crate::text::{FontDb, StoryLayout};
use kurbo::{Affine, BezPath, PathEl, Point, Rect};
use std::collections::HashMap;
use tiny_skia::{FillRule, Mask, Pixmap, PixmapPaint, Transform};

pub struct Ctx<'a> {
    pub doc: &'a Document,
    pub fonts: &'a FontDb,
    pub layouts: &'a HashMap<u64, StoryLayout>,
    /// The Outline view: every object as a thin line, without fills, effects or adjustments.
    pub outline: bool,
    /// Faster, rougher drawing while something is being dragged.
    pub draft: bool,
    /// The number of the page being drawn: master text shows it where it has "#".
    pub page_number: std::cell::Cell<Option<u32>>,
    /// The grid, drawn on the paper under everything on the page (the screen only).
    pub grid: Option<GridDraw>,
    /// Stitch: embroidered objects drawn as their stitches in thread (the screen only).
    pub stitches: bool,
}

/// How the grid is drawn: spacing (points), kind (GRID_KINDS), stronger line every `major`
/// spacings (0: none) and colour. It starts at each page's ruler zero.
#[derive(Clone, Copy)]
pub struct GridDraw {
    pub size: f64,
    pub kind: u8,
    pub major: u32,
    pub color: [u8; 4],
}

/// The grid of `page` drawn into `target` (through `xf`), only where `target` shows the page,
/// in hairlines of one pixel; when its spacing gets under 5 pixels only the stronger lines stay,
/// or none.
fn draw_grid(target: &mut Pixmap, page: &Page, xf: Affine, g: &GridDraw) {
    let c = xf.as_coeffs();
    let scale = (c[0] * c[0] + c[1] * c[1]).sqrt();
    let mut step = g.size.max(0.25);
    let mut major = g.major;
    if step * scale < 5.0 {
        if major > 1 && step * major as f64 * scale >= 5.0 {
            step *= major as f64;
            major = 0;
        } else {
            return;
        }
    }
    // Only the part of the page the target shows.
    let seen = xf.inverse().transform_rect_bbox(kurbo::Rect::new(0.0, 0.0, target.width() as f64, target.height() as f64)).intersect(page.rect());
    if seen.width() <= 0.0 || seen.height() <= 0.0 {
        return;
    }
    let z = page.zero();
    let (kx0, kx1) = (((seen.x0 - z.x) / step).ceil() as i64, ((seen.x1 - z.x) / step).floor() as i64);
    let (ky0, ky1) = (((seen.y0 - z.y) / step).ceil() as i64, ((seen.y1 - z.y) / step).floor() as i64);
    if (kx1 - kx0).max(0) * (ky1 - ky0).max(0) > 400_000 {
        return;
    }
    let strong = |k: i64| major > 1 && k.rem_euclid(major as i64) == 0;
    let [r, gg, b, a] = g.color;
    let paint = |alpha: u8| {
        let mut p = tiny_skia::Paint { anti_alias: false, ..Default::default() };
        p.set_color_rgba8(r, gg, b, alpha);
        p
    };
    let px = |p: Point| {
        let q = xf * p;
        ((q.x.floor() + 0.5) as f32, (q.y.floor() + 0.5) as f32)
    };
    let mut weak = tiny_skia::PathBuilder::new();
    let mut bold = tiny_skia::PathBuilder::new();
    match g.kind {
        // Dots and crosses where the lines would meet.
        1 | 2 => {
            for kx in kx0..=kx1 {
                for ky in ky0..=ky1 {
                    let (x, y) = px(Point::new(z.x + kx as f64 * step, z.y + ky as f64 * step));
                    let pb = if strong(kx) && strong(ky) { &mut bold } else { &mut weak };
                    if g.kind == 1 {
                        pb.push_rect(tiny_skia::Rect::from_xywh(x - 1.0, y - 1.0, 2.0, 2.0).unwrap());
                    } else {
                        pb.move_to(x - 3.0, y);
                        pb.line_to(x + 3.0, y);
                        pb.move_to(x, y - 3.0);
                        pb.line_to(x, y + 3.0);
                    }
                }
            }
        }
        // Lines across the page.
        _ => {
            for kx in kx0..=kx1 {
                let x = z.x + kx as f64 * step;
                let (a0, a1) = (px(Point::new(x, seen.y0)), px(Point::new(x, seen.y1)));
                let pb = if strong(kx) { &mut bold } else { &mut weak };
                pb.move_to(a0.0, a0.1);
                pb.line_to(a1.0, a1.1);
            }
            for ky in ky0..=ky1 {
                let y = z.y + ky as f64 * step;
                let (a0, a1) = (px(Point::new(seen.x0, y)), px(Point::new(seen.x1, y)));
                let pb = if strong(ky) { &mut bold } else { &mut weak };
                pb.move_to(a0.0, a0.1);
                pb.line_to(a1.0, a1.1);
            }
        }
    }
    let hair = tiny_skia::Stroke { width: 1.0, ..Default::default() };
    for (pb, alpha) in [(weak, a), (bold, (a as u16 * 2).min(255) as u8)] {
        if let Some(path) = pb.finish() {
            if g.kind == 1 {
                target.fill_path(&path, &paint(alpha), FillRule::Winding, Transform::identity(), None);
            } else {
                target.stroke_path(&path, &paint(alpha), &hair, Transform::identity(), None);
            }
        }
    }
}

pub fn skia_xf(a: Affine) -> Transform {
    let c = a.as_coeffs();
    Transform::from_row(c[0] as f32, c[1] as f32, c[2] as f32, c[3] as f32, c[4] as f32, c[5] as f32)
}

pub fn to_skia_path(b: &BezPath) -> Option<tiny_skia::Path> {
    let mut pb = tiny_skia::PathBuilder::new();
    for el in b.elements() {
        match *el {
            PathEl::MoveTo(p) => pb.move_to(p.x as f32, p.y as f32),
            PathEl::LineTo(p) => pb.line_to(p.x as f32, p.y as f32),
            PathEl::QuadTo(c, p) => pb.quad_to(c.x as f32, c.y as f32, p.x as f32, p.y as f32),
            PathEl::CurveTo(a, b, p) => pb.cubic_to(a.x as f32, a.y as f32, b.x as f32, b.y as f32, p.x as f32, p.y as f32),
            PathEl::ClosePath => pb.close(),
        }
    }
    pb.finish()
}

pub fn skia_color(c: Rgba) -> tiny_skia::Color {
    // A separation's plate being printed (spot inks apart: src/spot.rs).
    let c = crate::spot::filter(c);
    // An HDR document's colours brighter than white come in with the view's exposure.
    let c = crate::colormgmt::exposed(c);
    tiny_skia::Color::from_rgba(c.r.clamp(0.0, 1.0), c.g.clamp(0.0, 1.0), c.b.clamp(0.0, 1.0), c.a.clamp(0.0, 1.0)).unwrap_or(tiny_skia::Color::BLACK)
}

fn gradient_shader(g: &Gradient, radial: bool, bbox: Rect) -> Option<tiny_skia::Shader<'static>> {
    let map = |p: [f64; 2]| tiny_skia::Point::from_xy((bbox.x0 + p[0] * bbox.width()) as f32, (bbox.y0 + p[1] * bbox.height()) as f32);
    let mut stops: Vec<tiny_skia::GradientStop> = g.render_stops().iter().map(|(t, c)| tiny_skia::GradientStop::new(*t, skia_color(*c))).collect();
    if stops.len() == 1 {
        stops.push(stops[0]);
    }
    let (s, e) = (map(g.start), map(g.end));
    if radial {
        let r = ((e.x - s.x).powi(2) + (e.y - s.y).powi(2)).sqrt().max(0.5);
        tiny_skia::RadialGradient::new(s, 0.0, s, r, stops, tiny_skia::SpreadMode::Pad, Transform::identity())
    } else {
        tiny_skia::LinearGradient::new(s, e, stops, tiny_skia::SpreadMode::Pad, Transform::identity())
    }
}

/// A tiny-skia paint for a fill or stroke (gradients spread over `bbox`, the shape's own box).
pub fn make_paint(p: &Paint, bbox: Rect) -> Option<tiny_skia::Paint<'static>> {
    let mut paint = tiny_skia::Paint { anti_alias: true, ..Default::default() };
    match p {
        Paint::None => return None,
        Paint::Solid(c) => paint.set_color(skia_color(*c)),
        Paint::Linear(g) => paint.shader = gradient_shader(g, false, bbox)?,
        Paint::Radial(g) => paint.shader = gradient_shader(g, true, bbox)?,
        // Drawn as pictures by `paints::fill_path`; elsewhere their main colour.
        other => paint.set_color(skia_color(other.main_color()?)),
    }
    Some(paint)
}

pub fn skia_stroke(s: &StrokeStyle) -> tiny_skia::Stroke {
    let mut st = tiny_skia::Stroke {
        width: s.width as f32,
        miter_limit: s.miter as f32,
        line_cap: match s.cap {
            crate::model::Cap::Butt => tiny_skia::LineCap::Butt,
            crate::model::Cap::Round => tiny_skia::LineCap::Round,
            crate::model::Cap::Square => tiny_skia::LineCap::Square,
        },
        line_join: match s.join {
            crate::model::Join::Miter => tiny_skia::LineJoin::Miter,
            crate::model::Join::Round => tiny_skia::LineJoin::Round,
            crate::model::Join::Bevel => tiny_skia::LineJoin::Bevel,
        },
        dash: None,
    };
    if s.dash.len() >= 2 {
        let v: Vec<f32> = s.dash_spaced().iter().map(|d| (d * s.width).max(0.1) as f32).collect();
        st.dash = tiny_skia::StrokeDash::new(v, 0.0);
    }
    st
}

fn checker_pattern() -> Pixmap {
    let mut pm = Pixmap::new(16, 16).unwrap();
    pm.fill(tiny_skia::Color::from_rgba8(255, 255, 255, 255));
    let mut paint = tiny_skia::Paint::default();
    paint.set_color_rgba8(214, 214, 218, 255);
    for (x, y) in [(0.0, 0.0), (8.0, 8.0)] {
        if let Some(r) = tiny_skia::Rect::from_xywh(x, y, 8.0, 8.0) {
            pm.fill_rect(r, &paint, Transform::identity(), None);
        }
    }
    pm
}

/// Fills a rectangle (device pixels) with the transparency checkerboard.
pub fn fill_checker(target: &mut Pixmap, path: &tiny_skia::Path, xf: Transform) {
    let pat = checker_pattern();
    let shader = tiny_skia::Pattern::new(pat.as_ref(), tiny_skia::SpreadMode::Repeat, tiny_skia::FilterQuality::Nearest, 1.0, Transform::identity());
    let paint = tiny_skia::Paint { shader, anti_alias: false, ..Default::default() };
    target.fill_path(path, &paint, FillRule::Winding, xf, None);
}

fn avg_scale(a: Affine) -> f64 {
    a.determinant().abs().sqrt().max(1e-6)
}

/// Draws a page (paper, master items, layers) with `xf` mapping page points to target pixels.
pub fn render_page(ctx: &Ctx, page: &Page, target: &mut Pixmap, xf: Affine, clip_to_page: bool) {
    let page_rect = to_skia_path(&kurbo::Shape::to_path(&page.rect(), 0.1)).unwrap();
    let sxf = skia_xf(xf);
    match page.bg {
        _ if ctx.outline => {
            let mut paint = tiny_skia::Paint::default();
            paint.set_color(tiny_skia::Color::WHITE);
            target.fill_path(&page_rect, &paint, FillRule::Winding, sxf, None);
        }
        Some(c) => {
            let mut paint = tiny_skia::Paint::default();
            paint.set_color(skia_color(c));
            target.fill_path(&page_rect, &paint, FillRule::Winding, sxf, None);
        }
        None => fill_checker(target, &page_rect, sxf),
    }
    // The grid lies on the paper, under the master's items and the page's own.
    if let Some(g) = &ctx.grid {
        draw_grid(target, page, xf, g);
    }
    let clip = if clip_to_page {
        let mut m = Mask::new(target.width(), target.height()).unwrap();
        m.fill_path(&page_rect, FillRule::Winding, true, sxf);
        Some(m)
    } else {
        None
    };
    // Master items show this page's number where their text has "#".
    let number = ctx.page_number.get();
    if let Some(mi) = page.master {
        if let Some(master) = ctx.doc.masters.get(mi) {
            for n in &master.layers {
                render_node(ctx, n, target, xf, clip.as_ref());
            }
        }
    }
    ctx.page_number.set(None);
    for n in &page.layers {
        render_node(ctx, n, target, xf, clip.as_ref());
    }
    ctx.page_number.set(number);
}

/// A story with "#" replaced by a page number.
fn numbered_story(s: &crate::model::Story, n: u32) -> crate::model::Story {
    let mut s = s.clone();
    let num = n.to_string();
    for p in &mut s.paras {
        while let Some(ci) = p.text.chars().position(|c| c == '#' || c == crate::model::FIELD_PAGE) {
            let f = p.fmt_at(ci).clone();
            p.delete(ci, ci + 1);
            p.insert(ci, &num, f);
        }
    }
    s
}

fn needs_isolation(n: &Node) -> bool {
    match n.kind {
        Kind::Adjust(_) => false,
        Kind::Group => n.opacity < 0.999 || n.blend != crate::model::Blend::Normal || n.effects.any() || n.mask.is_some() || n.vfx.fade.is_some(),
        _ => n.opacity < 0.999 || n.blend != crate::model::Blend::Normal || n.effects.any() || n.mask.is_some() || !n.children.is_empty() || n.vfx.fade.is_some(),
    }
}

/// A node's own box and the map from its units to page units (what a fade spreads over).
pub fn node_frame(n: &Node) -> Option<(Rect, Affine)> {
    match &n.kind {
        Kind::Shape(s) => Some((s.local_bounds(), s.xf.a())),
        Kind::Text(t) => Some((Rect::new(0.0, 0.0, t.w, t.h), t.xf.a())),
        Kind::Pixel(p) => Some((Rect::new(0.0, 0.0, p.raster.0.width() as f64, p.raster.0.height() as f64), p.xf.a())),
        Kind::Group => n.page_bounds().map(|b| (b, Affine::IDENTITY)),
        Kind::Adjust(_) => None,
    }
}

fn fx_extent(e: &Effects) -> f64 {
    let mut x: f64 = 2.0;
    if e.drop_shadow.on {
        x = x.max(e.drop_shadow.blur * 2.5 + e.drop_shadow.dx.abs().max(e.drop_shadow.dy.abs()));
    }
    if e.outer_glow.on {
        x = x.max(e.outer_glow.blur * 2.5);
    }
    if let Some((_, w)) = e.outline {
        x = x.max(w + 2.0);
    }
    if e.gaussian_blur > 0.0 {
        x = x.max(e.gaussian_blur * 2.5);
    }
    if let Some((d, _)) = e.motion_blur {
        x = x.max(d + 2.0);
    }
    if e.bevel.on && e.bevel.emboss {
        x = x.max(e.bevel.size * 1.5 + 2.0);
    }
    x
}

/// A blur along one direction: `dist` pixels long at `angle` degrees.
fn motion_blur(layer: &mut Pixmap, dist: f32, angle: f64) {
    let (w, h) = (layer.width() as i32, layer.height() as i32);
    let taps = (dist.round() as i32).clamp(2, 96);
    let (dx, dy) = ((angle.to_radians().cos() * dist as f64) as f32, (-angle.to_radians().sin() * dist as f64) as f32);
    let src: Vec<[f32; 4]> = layer.pixels().iter().map(|p| [p.red() as f32, p.green() as f32, p.blue() as f32, p.alpha() as f32]).collect();
    let out = layer.pixels_mut();
    for y in 0..h {
        for x in 0..w {
            let mut acc = [0.0f32; 4];
            for k in 0..taps {
                let t = k as f32 / (taps - 1) as f32 - 0.5;
                let (sx, sy) = ((x as f32 + dx * t).round() as i32, (y as f32 + dy * t).round() as i32);
                if sx >= 0 && sy >= 0 && sx < w && sy < h {
                    let p = src[(sy * w + sx) as usize];
                    for c in 0..4 {
                        acc[c] += p[c];
                    }
                }
            }
            let n = taps as f32;
            let a = (acc[3] / n).round().clamp(0.0, 255.0) as u8;
            let ch = |v: f32| ((v / n).round().clamp(0.0, 255.0) as u8).min(a);
            out[(y * w + x) as usize] = tiny_skia::PremultipliedColorU8::from_rgba(ch(acc[0]), ch(acc[1]), ch(acc[2]), a).unwrap_or(tiny_skia::PremultipliedColorU8::TRANSPARENT);
        }
    }
}

/// A gradient laid over the object's colours (its alpha kept), across the box of what it covers.
fn gradient_overlay(layer: &mut Pixmap, g: &crate::model::GradientOverlay) {
    let (w, h) = (layer.width() as usize, layer.height() as usize);
    let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0usize, 0usize);
    for (i, p) in layer.pixels().iter().enumerate() {
        if p.alpha() > 0 {
            let (x, y) = (i % w, i / w);
            x0 = x0.min(x);
            y0 = y0.min(y);
            x1 = x1.max(x);
            y1 = y1.max(y);
        }
    }
    if x1 < x0 || y1 < y0 {
        return;
    }
    let (ca, sa) = (g.angle.to_radians().cos(), -g.angle.to_radians().sin());
    let (cx, cy) = ((x0 + x1) as f64 / 2.0, (y0 + y1) as f64 / 2.0);
    let half = ((x1 - x0) as f64 * ca.abs() + (y1 - y0) as f64 * sa.abs()).max(1.0) / 2.0;
    for (i, p) in layer.pixels_mut().iter_mut().enumerate() {
        let a = p.alpha();
        if a == 0 {
            continue;
        }
        let (x, y) = ((i % w) as f64, (i / w) as f64);
        let t = (((x - cx) * ca + (y - cy) * sa) / half * 0.5 + 0.5).clamp(0.0, 1.0) as f32;
        let c = g.colors.color_at(t);
        let k = (g.opacity * c.a).clamp(0.0, 1.0);
        let af = a as f32 / 255.0;
        let un = |v: u8| v as f32 / 255.0 / af;
        let (r, gg, b) = (un(p.red()), un(p.green()), un(p.blue()));
        let mix = |o: f32, n: f32| o + (n - o) * k;
        *p = crate::raster::premul([mix(r, c.r), mix(gg, c.g), mix(b, c.b), af]);
    }
}

/// Light and shade where the object's edge slopes (bevel), and outside it too (emboss).
fn bevel(layer: &mut Pixmap, under: &mut Pixmap, b: &crate::model::BevelFx, scale: f64) -> bool {
    let (w, h) = (layer.width() as i32, layer.height() as i32);
    let size = (b.size * scale).max(1.0) as f32;
    // A height map: the object's coverage, softened by the bevel's size.
    let mut hm = Pixmap::new(w as u32, h as u32).unwrap();
    for (o, p) in hm.pixels_mut().iter_mut().zip(layer.pixels()) {
        let a = p.alpha();
        *o = tiny_skia::PremultipliedColorU8::from_rgba(a, a, a, 255).unwrap();
    }
    crate::filters::gaussian_blur(&mut hm, size * 0.5);
    let ht: Vec<f32> = hm.pixels().iter().map(|p| p.red() as f32 / 255.0).collect();
    let at = |x: i32, y: i32| ht[(y.clamp(0, h - 1) * w + x.clamp(0, w - 1)) as usize];
    let (lx, ly) = (b.angle.to_radians().cos() as f32, -b.angle.to_radians().sin() as f32);
    let gain = size * 1.6;
    let mut outside = false;
    let src: Vec<u8> = layer.pixels().iter().map(|p| p.alpha()).collect();
    for y in 0..h {
        for x in 0..w {
            let gx = (at(x + 1, y) - at(x - 1, y)) * 0.5;
            let gy = (at(x, y + 1) - at(x, y - 1)) * 0.5;
            // Facing the light: the slope falls away from the middle towards the light.
            let shade = (-(gx * lx + gy * ly) * gain).clamp(-1.0, 1.0) * b.depth;
            if shade.abs() < 0.004 {
                continue;
            }
            let i = (y * w + x) as usize;
            let a = src[i] as f32 / 255.0;
            let (c, k) = if shade > 0.0 { (b.highlight, shade) } else { (b.shadow, -shade) };
            if a > 0.0 {
                let p = layer.pixels()[i];
                let un = |v: u8| v as f32 / 255.0 / a;
                let (r, g, bl) = (un(p.red()), un(p.green()), un(p.blue()));
                let mix = |o: f32, n: f32| o + (n - o) * k;
                layer.pixels_mut()[i] = crate::raster::premul([mix(r, c.r), mix(g, c.g), mix(bl, c.b), a]);
            }
            if b.emboss && a < 1.0 {
                // The surround rises too: light and shade outside the edge, under the object.
                let o = k * (1.0 - a);
                if o > 0.004 {
                    under.pixels_mut()[i] = crate::raster::premul([c.r, c.g, c.b, o]);
                    outside = true;
                }
            }
        }
    }
    outside
}

/// Film grain: small light and dark specks over the object's colours.
fn grain(layer: &mut Pixmap, amount: f32) {
    let w = layer.width() as usize;
    for (i, p) in layer.pixels_mut().iter_mut().enumerate() {
        let a = p.alpha();
        if a == 0 {
            continue;
        }
        let (x, y) = ((i % w) as u32, (i / w) as u32);
        let mut hsh = x.wrapping_mul(0x8da6_b343) ^ y.wrapping_mul(0xd816_3841);
        hsh ^= hsh >> 13;
        hsh = hsh.wrapping_mul(0x85eb_ca6b);
        hsh ^= hsh >> 16;
        let n = ((hsh & 0xFFFF) as f32 / 65535.0 - 0.5) * amount * 0.6;
        let af = a as f32 / 255.0;
        let un = |v: u8| (v as f32 / 255.0 / af + n).clamp(0.0, 1.0);
        *p = crate::raster::premul([un(p.red()), un(p.green()), un(p.blue()), af]);
    }
}

/// Draws one node (and what it holds) onto `target`, with every copy of its advanced repeat.
pub fn render_node(ctx: &Ctx, n: &Node, target: &mut Pixmap, xf: Affine, clip: Option<&Mask>) {
    if !n.visible {
        return;
    }
    if let Some(copies) = n.repeat_instances() {
        for (t, op) in copies {
            if op >= 0.999 {
                render_node_once(ctx, n, target, xf * t, clip);
            } else if op > 0.001 {
                // A faded copy: the object at that opacity (its own kept).
                let mut c = n.clone();
                c.opacity = (c.opacity * op).clamp(0.0, 1.0);
                render_node_once(ctx, &c, target, xf * t, clip);
            }
        }
        return;
    }
    render_node_once(ctx, n, target, xf, clip);
}

/// Draws one node (and what it holds) once, where `xf` puts it.
fn render_node_once(ctx: &Ctx, n: &Node, target: &mut Pixmap, xf: Affine, clip: Option<&Mask>) {
    // Stitch: an embroidered object as its stitches, in thread.
    if ctx.stitches && !ctx.outline && n.stitch.is_some() {
        crate::stitch::draw_node(ctx, n, target, xf, clip);
        return;
    }
    if ctx.outline {
        draw_outline(ctx, n, target, xf, clip);
        return;
    }
    if let Kind::Adjust(adj) = &n.kind {
        let mut cover: Option<Vec<u8>> = clip.map(|m| m.data().to_vec());
        if let Some(md) = &n.mask {
            if md.enabled {
                let lm = mask_coverage(md, target.width(), target.height(), xf);
                cover = Some(match cover {
                    Some(c) => c.iter().zip(&lm).map(|(a, b)| ((*a as u32 * *b as u32) / 255) as u8).collect(),
                    None => lm,
                });
            }
        }
        crate::filters::apply_adj(target, adj, n.opacity, cover.as_deref());
        return;
    }
    if !needs_isolation(n) {
        draw_content(ctx, n, target, xf, clip);
        return;
    }
    // An isolated layer the size of what the node covers on screen.
    let Some(b) = n.page_bounds() else { return };
    let ext = fx_extent(&n.effects) * avg_scale(xf);
    let dev = xf.transform_rect_bbox(b).inflate(ext + 2.0, ext + 2.0);
    // Cut to the target, but with the effects' reach past its edges: a blur, a bevel or a
    // shadow near an edge is worked out on the whole object there, so it looks the same however
    // the view is scrolled (and a view drawn in strips shows no seams).
    let reach = if n.effects.any() { ext + 2.0 } else { 0.0 };
    let dev = dev.intersect(Rect::new(-reach, -reach, target.width() as f64 + reach, target.height() as f64 + reach));
    if dev.width() < 1.0 || dev.height() < 1.0 {
        return;
    }
    let (x0, y0) = (dev.x0.floor() as i32, dev.y0.floor() as i32);
    let (w, h) = ((dev.x1.ceil() as i32 - x0).max(1) as u32, (dev.y1.ceil() as i32 - y0).max(1) as u32);
    let Some(mut layer) = Pixmap::new(w, h) else { return };
    let lxf = Affine::translate((-(x0 as f64), -(y0 as f64))) * xf;
    draw_content(ctx, n, &mut layer, lxf, None);
    if let Some(md) = &n.mask {
        if md.enabled {
            let cov = mask_coverage(md, w, h, lxf);
            if let Some(m) = Mask::from_vec(cov, tiny_skia::IntSize::from_wh(w, h).unwrap()) {
                layer.apply_mask(&m);
            }
        }
    }
    if let (Some(f), Some((bx, own))) = (&n.vfx.fade, node_frame(n)) {
        crate::vfx::apply_fade(&mut layer, f, bx, lxf * own);
    }
    if n.effects.any() {
        apply_effects(&n.effects, &mut layer, avg_scale(xf));
    }
    let paint = PixmapPaint { opacity: n.opacity.clamp(0.0, 1.0), blend_mode: n.blend.skia(), quality: tiny_skia::FilterQuality::Nearest };
    target.draw_pixmap(x0, y0, layer.as_ref(), &paint, Transform::identity(), clip);
}

/// Draws something on its own layer and lays it on the target with an opacity and a blend mode
/// (straight onto the target when it has neither).
fn mixed(target: &mut Pixmap, mix: crate::model::Mix, area: Rect, clip: Option<&Mask>, draw: impl FnOnce(&mut Pixmap, Affine, Option<&Mask>)) {
    let blend = mix.blend;
    if mix.plain() {
        draw(target, Affine::IDENTITY, clip);
        return;
    }
    if mix.opacity <= 0.001 {
        return;
    }
    // A blur (device pixels here) spreads past the area: drawn over a bigger layer, then blurred.
    let spread = if mix.blur > 0.0 { (mix.blur as f64 * 3.0).ceil() + 2.0 } else { 0.0 };
    let area = area.inflate(spread, spread).intersect(Rect::new(-spread, -spread, target.width() as f64 + spread, target.height() as f64 + spread));
    if !(area.width() >= 1.0 && area.height() >= 1.0) {
        return;
    }
    let (x0, y0) = (area.x0.floor() as i32, area.y0.floor() as i32);
    let (w, h) = ((area.x1.ceil() as i32 - x0).max(1) as u32, (area.y1.ceil() as i32 - y0).max(1) as u32);
    let Some(mut layer) = Pixmap::new(w, h) else { return };
    draw(&mut layer, Affine::translate((-(x0 as f64), -(y0 as f64))), None);
    if mix.blur > 0.0 {
        crate::filters::gaussian_blur(&mut layer, mix.blur);
    }
    // The target's clip, cut to the layer's place.
    let cut = clip.and_then(|m| {
        let mut v = vec![0u8; (w * h) as usize];
        let tw = m.width() as i32;
        for yy in 0..h as i32 {
            for xx in 0..w as i32 {
                let (sx, sy) = (x0 + xx, y0 + yy);
                if sx >= 0 && sy >= 0 && sx < tw && sy < m.height() as i32 {
                    v[(yy * w as i32 + xx) as usize] = m.data()[(sy * tw + sx) as usize];
                }
            }
        }
        Mask::from_vec(v, tiny_skia::IntSize::from_wh(w, h)?)
    });
    if let Some(c) = &cut {
        layer.apply_mask(c);
    }
    target.draw_pixmap(x0, y0, layer.as_ref(), &PixmapPaint { blend_mode: blend.skia(), opacity: mix.opacity.clamp(0.0, 1.0), ..Default::default() }, Transform::identity(), None);
}

/// Coverage of a layer mask over a target of the given size.
fn mask_coverage(md: &crate::model::MaskData, w: u32, h: u32, xf: Affine) -> Vec<u8> {
    let mut pm = Pixmap::new(w, h).unwrap();
    pm.draw_pixmap(0, 0, md.raster.0.as_ref().as_ref(), &PixmapPaint { quality: tiny_skia::FilterQuality::Bilinear, ..Default::default() }, skia_xf(xf * md.xf.a()), None);
    // The mask raster keeps its value in red; where it isn't drawn it hides nothing outside.
    pm.pixels().iter().map(|p| p.red()).collect()
}

fn draw_content(ctx: &Ctx, n: &Node, target: &mut Pixmap, xf: Affine, clip: Option<&Mask>) {
    match &n.kind {
        Kind::Group => {
            for c in &n.children {
                render_node(ctx, c, target, xf, clip);
            }
        }
        Kind::Shape(s) => {
            let raw = s.geom.to_bez();
            let lb = s.local_bounds();
            // Envelope and perspective bend the outline; the box the fill spreads over follows.
            let local = if n.vfx.warps() { n.vfx.warp_path(&raw, lb) } else { raw };
            let bbox = if n.vfx.warps() { n.vfx.warped_box(lb) } else { lb };
            let Some(path) = to_skia_path(&local) else { return };
            let a = xf * s.xf.a();
            let t = skia_xf(a);
            if let Some(e) = n.vfx.extrude.as_ref().filter(|e| !e.front) {
                crate::vfx::draw_extrusion_with(target, &local, Some(&s.stroke), s.fill.main_color(), crate::vfx::paint_opaque(&s.fill) && n.fill_opacity >= 0.999, e, a, clip);
            }
            // A contour's outside steps, behind the object.
            if let Some(c) = &n.vfx.contour {
                crate::contour::draw(target, &local, s, c, a, clip, true);
            }
            // A code's background (its quiet zone) under its bars or modules.
            if let Geom::Code(c) = &s.geom {
                if c.bg.a > 0.0 {
                    if let Some(bgp) = to_skia_path(&kurbo::Shape::to_path(&lb, 0.1)) {
                        let mut bgpaint = tiny_skia::Paint { anti_alias: true, ..Default::default() };
                        bgpaint.set_color(skia_color(c.bg));
                        target.fill_path(&bgp, &bgpaint, FillRule::Winding, t, clip);
                    }
                }
            }
            if let Geom::Table(tb) = &s.geom {
                crate::tables::draw(ctx, target, &tb.shown(), a, clip);
                return;
            }
            // A chart (Chart): its background and border (the object's fill and stroke), then
            // what it shows.
            if let Geom::Chart(ch) = &s.geom {
                crate::paints::fill_path(target, &path, &local, &s.fill, bbox, a, clip);
                if s.stroke.visible() {
                    crate::strokes::draw(target, &local, &s.stroke, bbox, a, clip, true);
                }
                crate::chart::draw(ctx, target, ch, a, clip);
                draw_appearance(target, &n.appearance, &local, bbox, a, clip);
                return;
            }
            // A package (Pack): its printed area in the object's fill, then its dieline.
            if let Geom::Pack(pk) = &s.geom {
                crate::paints::fill_path(target, &path, &local, &s.fill, bbox, a, clip);
                crate::pack::draw(ctx, target, pk, a, clip);
                return;
            }
            // A diagram (Graph): its background when it has one, then its lines and nodes.
            if let Geom::Diagram(dg) = &s.geom {
                crate::paints::fill_path(target, &path, &local, &s.fill, bbox, a, clip);
                crate::graph::draw(ctx, target, dg, a, clip);
                return;
            }
            // Its fill and its stroke each blend their own way when they say so.
            let dev = a.transform_rect_bbox(crate::strokes::stroke_bounds(&local, &s.stroke).union(bbox)).inflate(2.0, 2.0);
            mixed(target, crate::model::Mix { opacity: n.fill_opacity, blend: n.fill_blend, blur: 0.0 }, dev, clip, |pm, off, c| crate::paints::fill_path(pm, &path, &local, &s.fill, bbox, off * a, c));
            if !n.children.is_empty() {
                // Content placed in the frame, clipped to its shape.
                let mut sub = Pixmap::new(target.width(), target.height()).unwrap();
                for c in &n.children {
                    render_node(ctx, c, &mut sub, xf, None);
                }
                let mut m = Mask::new(target.width(), target.height()).unwrap();
                m.fill_path(&path, FillRule::EvenOdd, true, t);
                sub.apply_mask(&m);
                target.draw_pixmap(0, 0, sub.as_ref(), &PixmapPaint::default(), Transform::identity(), clip);
            }
            if s.stroke.visible() {
                let closed = matches!(local.elements().last(), Some(PathEl::ClosePath));
                mixed(target, crate::model::Mix { opacity: n.stroke_opacity, blend: n.stroke_blend, blur: n.stroke_blur * avg_scale(a) as f32 }, dev, clip, |pm, off, c| crate::strokes::draw(pm, &local, &s.stroke, bbox, off * a, c, closed));
            }
            draw_appearance_mixed(target, n, &local, bbox, a, clip);
            // A contour's inside steps, over the object.
            if let Some(c) = &n.vfx.contour {
                crate::contour::draw(target, &local, s, c, a, clip, false);
            }
            // An extrusion in front of the object covers it, the object itself its near face; a
            // bevel goes round its face.
            if let Some(e) = n.vfx.extrude.as_ref().filter(|e| e.front) {
                crate::vfx::draw_extrusion_with(target, &local, Some(&s.stroke), s.fill.main_color(), crate::vfx::paint_opaque(&s.fill) && n.fill_opacity >= 0.999, e, a, clip);
                let scale = a.determinant().abs().sqrt().max(1e-6);
                if let Some(f) = crate::vfx::extrusion_far(&local, Some(&s.stroke), e, (0.4 / scale).max(0.01)) {
                    crate::paints::fill_path(target, &path, &local, &s.fill, bbox, a * f, clip);
                    if s.stroke.visible() {
                        let closed = matches!(local.elements().last(), Some(PathEl::ClosePath));
                        crate::strokes::draw(target, &local, &s.stroke, bbox, a * f, clip, closed);
                    }
                }
            }
            if let Some(e) = n.vfx.extrude.as_ref() {
                crate::vfx::draw_bevel(target, &local, s.fill.main_color(), e, a, clip);
            }
        }
        Kind::Text(tdata) => {
            let fx = xf * tdata.xf.a();
            let t = skia_xf(fx);
            let rect = Rect::new(0.0, 0.0, tdata.w, tdata.h);
            // Text on a path: the frame's fill and stroke draw the path itself.
            let (frame_path, frame_closed) = match &tdata.opts.path {
                Some(tp) => (tp.path.to_bez(), tp.path.subs.first().is_some_and(|s| s.closed)),
                None => (kurbo::Shape::to_path(&rect, 0.1), true),
            };
            let frame_path = if n.vfx.warps() { n.vfx.warp_path(&frame_path, rect) } else { frame_path };
            if let Some(rpath) = to_skia_path(&frame_path) {
                crate::paints::fill_path(target, &rpath, &frame_path, &tdata.fill, rect, fx, clip);
            }
            if n.vfx.warps() {
                if let Some(fl) = ctx.layouts.get(&tdata.story).and_then(|l| l.frame(n.id)) {
                    crate::vfx::draw_warped_glyphs(target, fl, &n.vfx, rect, fx, clip);
                }
                if tdata.stroke.visible() {
                    crate::strokes::draw(target, &frame_path, &tdata.stroke, rect, fx, clip, frame_closed);
                }
                return;
            }
            let numbered = ctx.page_number.get().and_then(|num| {
                let s = ctx.doc.story(tdata.story)?;
                s.paras.iter().any(|p| p.text.contains('#') || p.text.contains(crate::model::FIELD_PAGE)).then(|| crate::text::layout_story(ctx.doc, ctx.fonts, &numbered_story(s, num)))
            });
            let fl = match &numbered {
                Some(l) => l.frame(n.id),
                None => ctx.layouts.get(&tdata.story).and_then(|l| l.frame(n.id)),
            };
            if let Some(fl) = fl {
                draw_glyphs(target, fl, fx, clip);
                // A picture placed in the text: seen through its letters.
                if !n.children.is_empty() {
                    let letters = glyph_outline(fl);
                    if let Some(lp) = to_skia_path(&letters) {
                        if let Some(mut sub) = Pixmap::new(target.width(), target.height()) {
                            for c in &n.children {
                                render_node(ctx, c, &mut sub, xf, None);
                            }
                            if let Some(mut m) = Mask::new(target.width(), target.height()) {
                                m.fill_path(&lp, FillRule::Winding, true, t);
                                sub.apply_mask(&m);
                                target.draw_pixmap(0, 0, sub.as_ref(), &PixmapPaint::default(), Transform::identity(), clip);
                            }
                        }
                    }
                }
                // More fills and strokes go on the letters themselves.
                if !n.appearance.is_empty() {
                    let letters = glyph_outline(fl);
                    let lb = if letters.elements().is_empty() { rect } else { kurbo::Shape::bounding_box(&letters) };
                    draw_appearance(target, &n.appearance, &letters, lb, fx, clip);
                }
            }
            if tdata.stroke.visible() {
                crate::strokes::draw(target, &frame_path, &tdata.stroke, rect, fx, clip, frame_closed);
            }
            // Lines between the columns (InDesign's column rules).
            if let Some((w, c)) = tdata.opts.col_rule.filter(|_| tdata.columns > 1) {
                let cols = crate::compose::frame_columns(tdata);
                let mut paint = tiny_skia::Paint { anti_alias: true, ..Default::default() };
                paint.set_color(skia_color(c));
                for pair in cols.windows(2) {
                    let x = (pair[0].1 + pair[1].0) / 2.0;
                    let (y0, y1) = (pair[0].2, pair[0].3.min(tdata.h));
                    if let Some(p) = to_skia_path(&kurbo::Shape::to_path(&kurbo::Line::new((x, y0), (x, y1)), 0.1)) {
                        target.stroke_path(&p, &paint, &tiny_skia::Stroke { width: w.max(0.1) as f32, ..Default::default() }, skia_xf(fx), clip);
                    }
                }
            }
            let _ = t;
        }
        Kind::Pixel(p) => {
            let a = xf * p.xf.a();
            let scale = avg_scale(a);
            let quality = if ctx.draft || scale >= 2.0 { tiny_skia::FilterQuality::Nearest } else { tiny_skia::FilterQuality::Bilinear };
            if crate::spot::spot_plate() {
                // A picture holds no spot ink: on a spot plate it knocks the ink out (white).
                let white = tinted_alpha(p.raster.0.as_ref(), Rgba::WHITE, 1.0);
                target.draw_pixmap(0, 0, white.as_ref(), &PixmapPaint { quality, ..Default::default() }, skia_xf(a), clip);
            } else {
                target.draw_pixmap(0, 0, p.raster.0.as_ref().as_ref(), &PixmapPaint { quality, ..Default::default() }, skia_xf(a), clip);
            }
            for c in &n.children {
                render_node(ctx, c, target, xf, clip);
            }
        }
        Kind::Adjust(_) => {}
    }
}

/// The Outline view of a node: hairlines for shapes and glyphs, frames with a cross for pictures.
fn draw_outline(ctx: &Ctx, n: &Node, target: &mut Pixmap, xf: Affine, clip: Option<&Mask>) {
    let mut ink = tiny_skia::Paint { anti_alias: true, ..Default::default() };
    ink.set_color(tiny_skia::Color::from_rgba8(0x22, 0x22, 0x26, 255));
    let mut faint = ink.clone();
    faint.set_color(tiny_skia::Color::from_rgba8(0x9A, 0x9A, 0xA2, 255));
    let hair = tiny_skia::Stroke { width: 0.0, ..Default::default() };
    let rect_path = |w: f64, h: f64| to_skia_path(&kurbo::Shape::to_path(&Rect::new(0.0, 0.0, w, h), 0.1));
    match &n.kind {
        Kind::Group => {
            for c in &n.children {
                render_node(ctx, c, target, xf, clip);
            }
        }
        Kind::Shape(s) => {
            if let Some(path) = to_skia_path(&s.geom.to_bez()) {
                target.stroke_path(&path, &ink, &hair, skia_xf(xf * s.xf.a()), clip);
            }
            for c in &n.children {
                render_node(ctx, c, target, xf, clip);
            }
        }
        Kind::Text(t) => {
            let fx = xf * t.xf.a();
            let guide = match &t.opts.path {
                Some(tp) => to_skia_path(&tp.path.to_bez()),
                None => rect_path(t.w, t.h),
            };
            if let Some(p) = guide {
                target.stroke_path(&p, &faint, &hair, skia_xf(fx), clip);
            }
            if let Some(fl) = ctx.layouts.get(&t.story).and_then(|l| l.frame(n.id)) {
                for g in &fl.glyphs {
                    if let Some(path) = g.font.glyph_path(g.gid) {
                        target.stroke_path(&path, &ink, &hair, skia_xf(crate::text::glyph_affine(fx, g)), clip);
                    }
                }
            }
        }
        Kind::Pixel(p) => {
            let a = xf * p.xf.a();
            let (w, h) = (p.raster.0.width() as f64, p.raster.0.height() as f64);
            if let Some(r) = rect_path(w, h) {
                target.stroke_path(&r, &ink, &hair, skia_xf(a), clip);
            }
            let mut pb = tiny_skia::PathBuilder::new();
            pb.move_to(0.0, 0.0);
            pb.line_to(w as f32, h as f32);
            pb.move_to(w as f32, 0.0);
            pb.line_to(0.0, h as f32);
            if let Some(x) = pb.finish() {
                target.stroke_path(&x, &faint, &hair, skia_xf(a), clip);
            }
            for c in &n.children {
                render_node(ctx, c, target, xf, clip);
            }
        }
        Kind::Adjust(_) => {}
    }
}

/// A frame's letters as one outline, in the frame's own coordinates.
pub fn glyph_outline(fl: &crate::text::FrameLayout) -> kurbo::BezPath {
    let mut out = kurbo::BezPath::new();
    for g in &fl.glyphs {
        let Some(p) = g.font.glyph_path(g.gid) else { continue };
        let a = crate::text::glyph_affine(Affine::IDENTITY, g);
        let mut b = crate::strokes::skia_to_bez(&p);
        b.apply_affine(a);
        out.extend(b);
    }
    out
}

/// An object's other fills and strokes, each with its own opacity and blend mode.
fn draw_appearance_mixed(target: &mut Pixmap, n: &Node, local: &kurbo::BezPath, bbox: Rect, a: Affine, clip: Option<&Mask>) {
    if n.appearance_mix.iter().all(|m| m.plain()) {
        draw_appearance(target, &n.appearance, local, bbox, a, clip);
        return;
    }
    let Some(path) = to_skia_path(local) else { return };
    let closed = matches!(local.elements().last(), Some(PathEl::ClosePath));
    for (k, l) in n.appearance.iter().enumerate() {
        let mut mix = n.mix_of(k);
        mix.blur *= avg_scale(a) as f32;
        let reach = match l {
            crate::model::Appearance::Stroke(s) => crate::strokes::stroke_bounds(local, s).union(bbox),
            _ => bbox,
        };
        let dev = a.transform_rect_bbox(reach).inflate(2.0, 2.0);
        match l {
            crate::model::Appearance::Fill(p) => mixed(target, mix, dev, clip, |pm, off, c| crate::paints::fill_path(pm, &path, local, p, bbox, off * a, c)),
            crate::model::Appearance::Stroke(s) if s.visible() => mixed(target, mix, dev, clip, |pm, off, c| crate::strokes::draw(pm, local, s, bbox, off * a, c, closed)),
            _ => {}
        }
    }
}

/// An object's other fills and strokes (Affinity's Appearance), in order, over its own.
fn draw_appearance(target: &mut Pixmap, list: &[crate::model::Appearance], local: &kurbo::BezPath, bbox: Rect, a: Affine, clip: Option<&Mask>) {
    if list.is_empty() {
        return;
    }
    let Some(path) = to_skia_path(local) else { return };
    let closed = matches!(local.elements().last(), Some(PathEl::ClosePath));
    for l in list {
        match l {
            crate::model::Appearance::Fill(p) => crate::paints::fill_path(target, &path, local, p, bbox, a, clip),
            crate::model::Appearance::Stroke(s) if s.visible() => crate::strokes::draw(target, local, s, bbox, a, clip, closed),
            _ => {}
        }
    }
}

pub fn draw_glyphs(target: &mut Pixmap, fl: &crate::text::FrameLayout, fx: Affine, clip: Option<&Mask>) {
    let mut paint = tiny_skia::Paint { anti_alias: true, ..Default::default() };
    // Paragraph shading, behind the letters.
    for f in &fl.fills {
        if let Some(p) = to_skia_path(&kurbo::Shape::to_path(&f.rect, 0.1)) {
            paint.set_color(skia_color(f.color));
            target.fill_path(&p, &paint, FillRule::Winding, skia_xf(fx), clip);
        }
    }
    for g in &fl.glyphs {
        let Some(path) = g.font.glyph_path(g.gid) else { continue };
        paint.set_color(skia_color(g.color));
        let a = crate::text::glyph_affine(fx, g);
        target.fill_path(&path, &paint, FillRule::Winding, skia_xf(a), clip);
    }
    for d in &fl.decos {
        let r = Rect::new(d.x0, d.y - d.thick / 2.0, d.x1, d.y + d.thick / 2.0);
        if let Some(p) = to_skia_path(&kurbo::Shape::to_path(&r, 0.1)) {
            paint.set_color(skia_color(d.color));
            target.fill_path(&p, &paint, FillRule::Winding, skia_xf(fx), clip);
        }
    }
}

/// An alpha-only copy of a layer, tinted with `c` at `opacity`.
fn tinted_alpha(layer: &Pixmap, c: Rgba, opacity: f32) -> Pixmap {
    let mut out = Pixmap::new(layer.width(), layer.height()).unwrap();
    for (o, p) in out.pixels_mut().iter_mut().zip(layer.pixels()) {
        let a = p.alpha() as f32 / 255.0 * opacity * c.a;
        *o = crate::raster::premul([c.r, c.g, c.b, a]);
    }
    out
}

fn apply_effects(e: &Effects, layer: &mut Pixmap, scale: f64) {
    let (w, h) = (layer.width(), layer.height());
    if e.gaussian_blur > 0.0 {
        crate::filters::gaussian_blur(layer, (e.gaussian_blur * scale) as f32);
    }
    if let Some((d, ang)) = e.motion_blur {
        if d > 0.0 {
            motion_blur(layer, (d * scale) as f32, ang);
        }
    }
    if let Some(c) = e.color_overlay {
        for p in layer.pixels_mut() {
            let a = p.alpha() as f32 / 255.0;
            *p = crate::raster::premul([c.r, c.g, c.b, a]);
        }
    }
    if let Some(g) = &e.gradient_overlay {
        gradient_overlay(layer, g);
    }
    let mut under = Pixmap::new(w, h).unwrap();
    let mut has_under = false;
    if e.bevel.on {
        has_under |= bevel(layer, &mut under, &e.bevel, scale);
    }
    if e.inner_glow.on {
        // Light round the inside of the edge: the outside's coverage, softened, kept inside.
        let s = &e.inner_glow;
        let mut inv = Pixmap::new(w, h).unwrap();
        for (o, p) in inv.pixels_mut().iter_mut().zip(layer.pixels()) {
            *o = crate::raster::premul([s.color.r, s.color.g, s.color.b, 1.0 - p.alpha() as f32 / 255.0]);
        }
        crate::filters::gaussian_blur(&mut inv, (s.blur * scale) as f32);
        for p in inv.pixels_mut() {
            let a = (p.alpha() as f32 / 255.0 * 1.6).min(1.0);
            *p = crate::raster::premul([s.color.r, s.color.g, s.color.b, a]);
        }
        let mask_data: Vec<u8> = layer.pixels().iter().map(|p| p.alpha()).collect();
        if let Some(m) = Mask::from_vec(mask_data, tiny_skia::IntSize::from_wh(w, h).unwrap()) {
            inv.apply_mask(&m);
            layer.draw_pixmap(0, 0, inv.as_ref(), &PixmapPaint { opacity: s.opacity, ..Default::default() }, Transform::identity(), None);
        }
    }
    if e.grain > 0.0 {
        grain(layer, e.grain);
    }
    if e.drop_shadow.on {
        let s = &e.drop_shadow;
        let mut sh = tinted_alpha(layer, s.color, s.opacity);
        crate::filters::gaussian_blur(&mut sh, (s.blur * scale) as f32);
        under.draw_pixmap((s.dx * scale).round() as i32, (s.dy * scale).round() as i32, sh.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
        has_under = true;
    }
    if e.outer_glow.on {
        let s = &e.outer_glow;
        let mut gl = tinted_alpha(layer, s.color, 1.0);
        crate::filters::gaussian_blur(&mut gl, (s.blur * scale) as f32);
        // Strengthen the glow's core.
        for p in gl.pixels_mut() {
            let a = (p.alpha() as f32 / 255.0 * 1.8).min(1.0) * s.opacity;
            *p = crate::raster::premul([s.color.r, s.color.g, s.color.b, a]);
        }
        under.draw_pixmap(0, 0, gl.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
        has_under = true;
    }
    if let Some((c, width)) = e.outline {
        let mut ol = tinted_alpha(layer, c, 1.0);
        let r = (width * scale).max(1.0) as f32;
        crate::filters::gaussian_blur(&mut ol, r * 0.9);
        for p in ol.pixels_mut() {
            let a = if p.alpha() > 8 { 1.0 } else { p.alpha() as f32 / 8.0 };
            *p = crate::raster::premul([c.r, c.g, c.b, a * c.a]);
        }
        under.draw_pixmap(0, 0, ol.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
        has_under = true;
    }
    if e.inner_shadow.on {
        let s = &e.inner_shadow;
        // Inverse alpha, offset and blurred, kept inside the shape.
        let mut inv = Pixmap::new(w, h).unwrap();
        for (o, p) in inv.pixels_mut().iter_mut().zip(layer.pixels()) {
            *o = crate::raster::premul([s.color.r, s.color.g, s.color.b, 1.0 - p.alpha() as f32 / 255.0]);
        }
        let mut shifted = Pixmap::new(w, h).unwrap();
        shifted.fill(skia_color(s.color));
        shifted.draw_pixmap((s.dx * scale).round() as i32, (s.dy * scale).round() as i32, inv.as_ref(), &PixmapPaint { blend_mode: tiny_skia::BlendMode::Source, ..Default::default() }, Transform::identity(), None);
        crate::filters::gaussian_blur(&mut shifted, (s.blur * scale) as f32);
        let mask_data: Vec<u8> = layer.pixels().iter().map(|p| p.alpha()).collect();
        if let Some(m) = Mask::from_vec(mask_data, tiny_skia::IntSize::from_wh(w, h).unwrap()) {
            shifted.apply_mask(&m);
            layer.draw_pixmap(0, 0, shifted.as_ref(), &PixmapPaint { opacity: s.opacity, ..Default::default() }, Transform::identity(), None);
        }
    }
    if has_under {
        under.draw_pixmap(0, 0, layer.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
        *layer = under;
    }
}

/// A page drawn at `scale` pixels per point (thumbnails, export).
pub fn render_page_image(ctx: &Ctx, page: &Page, scale: f64, transparent: bool) -> Option<Pixmap> {
    let (w, h) = (((page.w * scale).round() as u32).max(1), ((page.h * scale).round() as u32).max(1));
    let mut pm = Pixmap::new(w, h)?;
    if transparent && page.bg.is_none() {
        let mut p2 = page.clone();
        p2.bg = Some(Rgba::CLEAR);
        render_page(ctx, &p2, &mut pm, Affine::scale(scale), true);
    } else {
        render_page(ctx, page, &mut pm, Affine::scale(scale), true);
    }
    Some(pm)
}

/// The composite of the page at the document's pixel resolution (eyedropper, magic wand,
/// histogram, "copy merged").
pub fn composite_at(ctx: &Ctx, page: &Page, px_per_pt: f64) -> Option<Pixmap> {
    let (w, h) = (((page.w * px_per_pt).round() as u32).max(1), ((page.h * px_per_pt).round() as u32).max(1));
    let mut pm = Pixmap::new(w, h)?;
    let mut p2 = page.clone();
    if p2.bg.is_none() {
        p2.bg = Some(Rgba::CLEAR);
    }
    render_page(ctx, &p2, &mut pm, Affine::scale(px_per_pt), true);
    Some(pm)
}
