//! Drawing the live vector effects: the sides of an extrusion (shaded by a light from the upper
//! left, back faces first), fading transparency over an object's box, and glyph outlines bent by
//! an envelope or perspective.

use crate::model::*;
use crate::render::{skia_color, skia_xf, to_skia_path};
use eframe::egui;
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
/// The envelope shapes of the deformation list: their corners' and sides' places at full strength.
pub const ENVELOPES: [(&str, [[f64; 2]; 8]); 3] = [
    ("Abultar", [[0.0, 0.0], [0.5, -0.2], [1.0, 0.0], [1.2, 0.5], [1.0, 1.0], [0.5, 1.2], [0.0, 1.0], [-0.2, 0.5]]),
    ("Pellizcar", [[0.0, 0.0], [0.5, 0.2], [1.0, 0.0], [0.8, 0.5], [1.0, 1.0], [0.5, 0.8], [0.0, 1.0], [0.2, 0.5]]),
    ("Embudo", [[0.0, 0.0], [0.5, 0.0], [1.0, 0.0], [0.85, 0.5], [0.7, 1.0], [0.5, 1.0], [0.3, 1.0], [0.15, 0.5]]),
];

/// An envelope shape at a strength (1: as listed).
pub fn envelope_at(kind: usize, amount: f64) -> [[f64; 2]; 8] {
    let base = ENVELOPES[kind.min(ENVELOPES.len() - 1)].1;
    std::array::from_fn(|i| {
        let id = ENVELOPE_IDENTITY[i];
        [id[0] + (base[i][0] - id[0]) * amount, id[1] + (base[i][1] - id[1]) * amount]
    })
}

/// A perspective from how much its top (or bottom, below 0) narrows and its left (or right) side.
pub fn perspective_at(across: f64, down: f64) -> [[f64; 2]; 4] {
    let (t, b) = (across.max(0.0) * 0.5, (-across).max(0.0) * 0.5);
    let (l, r) = (down.max(0.0) * 0.5, (-down).max(0.0) * 0.5);
    [[t, l], [1.0 - t, r], [1.0 - b, 1.0 - r], [b, 1.0 - l]]
}

/// One deformation of the list: none, a warp, an envelope shape or a perspective.
#[derive(Clone, Copy, PartialEq)]
enum Deform {
    None,
    Warp(WarpKind),
    Envelope(u8),
    Perspective,
}

/// The deformations as one list (Illustrator's warps, the envelope's shapes and the perspective),
/// and the chosen one's controls; their handles on the Lienzo are the Envoltura and Perspectiva
/// tools'.
pub fn deform_options(ui: &mut egui::Ui, pal: &crate::theme::Pal, v: &mut VectorFx) {
    use crate::theme::pslider;
    use eframe::egui::RichText;
    let cur = if let Some(w) = &v.warp {
        Deform::Warp(w.kind)
    } else if v.envelope.is_some() {
        Deform::Envelope(v.envelope_kind.unwrap_or(0))
    } else if v.perspective.is_some() {
        Deform::Perspective
    } else {
        Deform::None
    };
    let name = |d: Deform| match d {
        Deform::None => "Ninguna",
        Deform::Warp(k) => k.name(),
        Deform::Envelope(i) => ENVELOPES[(i as usize).min(2)].0,
        Deform::Perspective => "Perspectiva",
    };
    let mut pick = cur;
    let w = ui.available_width();
    crate::theme::combo("deform-kind").width(w).height(420.0).selected_text(name(cur)).show_ui(ui, |ui| {
        ui.selectable_value(&mut pick, Deform::None, "Ninguna");
        for k in WarpKind::ALL {
            ui.selectable_value(&mut pick, Deform::Warp(k), k.name());
        }
        for (i, (n, _)) in ENVELOPES.iter().enumerate() {
            ui.selectable_value(&mut pick, Deform::Envelope(i as u8), *n);
        }
        ui.selectable_value(&mut pick, Deform::Perspective, "Perspectiva");
    });
    if pick != cur {
        let keep = v.warp.unwrap_or_default();
        v.warp = None;
        v.envelope = None;
        v.envelope_kind = None;
        v.perspective = None;
        match pick {
            Deform::Warp(k) => v.warp = Some(Warp { kind: k, ..keep }),
            Deform::Envelope(i) => {
                v.envelope_amount = 1.0;
                v.envelope_kind = Some(i);
                v.envelope = Some(envelope_at(i as usize, 1.0));
            }
            Deform::Perspective => v.perspective = Some(perspective_at(0.3, 0.0)),
            Deform::None => {}
        }
    }
    let hint = |ui: &mut egui::Ui, s: &str| {
        ui.label(RichText::new(s).size(11.0).color(pal.muted));
    };
    if let Some(wp) = &mut v.warp {
        let mut b = wp.bend * 100.0;
        if pslider(ui, "Curvatura", &mut b, -100.0..=100.0, " %", 0, false).changed() {
            wp.bend = b / 100.0;
        }
        let mut h = wp.hdist * 100.0;
        if pslider(ui, "Distorsión horizontal", &mut h, -100.0..=100.0, " %", 0, false).changed() {
            wp.hdist = h / 100.0;
        }
        let mut vv = wp.vdist * 100.0;
        if pslider(ui, "Distorsión vertical", &mut vv, -100.0..=100.0, " %", 0, false).changed() {
            wp.vdist = vv / 100.0;
        }
        hint(ui, "En el Lienzo, con la herramienta Envoltura: el tirador redondo de arriba curva, los de la derecha y abajo distorsionan.");
    } else if let Some(i) = v.envelope_kind.filter(|_| v.envelope.is_some()) {
        let mut amt = v.envelope_amount * 100.0;
        if pslider(ui, "Intensidad", &mut amt, -200.0..=200.0, " %", 0, false).changed() {
            v.envelope_amount = amt / 100.0;
            v.envelope = Some(envelope_at(i as usize, v.envelope_amount));
        }
        hint(ui, "En el Lienzo, con la herramienta Envoltura: arrastra las esquinas y los lados.");
    } else if v.envelope.is_some() {
        hint(ui, "Una envoltura hecha a mano: ajústala con la herramienta Envoltura.");
    } else if let Some(p) = &mut v.perspective {
        // How much the top (or bottom) and the left (or right) narrow, read from the corners.
        let mut across = ((p[0][0] - 0.0) - (p[3][0] - 0.0)) * 2.0 * 100.0;
        let mut down = ((p[0][1]) - (p[1][1])) * 2.0 * 100.0;
        let a = pslider(ui, "Horizontal", &mut across, -100.0..=100.0, " %", 0, false).on_hover_text("Estrecha el lado de arriba (o el de abajo)").changed();
        let b = pslider(ui, "Vertical", &mut down, -100.0..=100.0, " %", 0, false).on_hover_text("Estrecha el lado izquierdo (o el derecho)").changed();
        if a || b {
            *p = perspective_at(across / 100.0, down / 100.0);
        }
        hint(ui, "En el Lienzo, con la herramienta Perspectiva: arrastra sus cuatro esquinas.");
    }
}

/// The extrusion's options (CorelDRAW's and TraceDraw's, in Pixelmator's look): its kind, depth,
/// direction and far face, its colour (one, the object's or shaded), the light and a bevel.
pub fn extrude_options(ui: &mut egui::Ui, pal: &crate::theme::Pal, ex: &mut Option<Extrude>) {
    use crate::theme::{pslider, segmented};
    use eframe::egui::RichText;
    let mut on = ex.is_some();
    ui.horizontal(|ui| {
        ui.label(RichText::new("Extruir el objeto").size(12.0));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            crate::theme::toggle(ui, pal, &mut on);
        });
    });
    if on != ex.is_some() {
        *ex = on.then(Extrude::default);
    }
    let Some(e) = ex else { return };
    let w = ui.available_width();
    let mut kind = e.kind();
    ui.horizontal(|ui| {
        ui.label(RichText::new("Tipo").size(12.0));
        crate::theme::combo("extrude-kind").width((ui.available_width() - 4.0).max(120.0)).selected_text(EXTRUDE_KINDS[kind].0).show_ui(ui, |ui| {
            for (i, (n, _, _)) in EXTRUDE_KINDS.iter().enumerate() {
                ui.selectable_value(&mut kind, i, *n);
            }
        });
    });
    if kind != e.kind() {
        e.front = EXTRUDE_KINDS[kind].1;
        e.base = EXTRUDE_KINDS[kind].2;
    }
    pslider(ui, "Profundidad", &mut e.depth, 0.0..=1000.0, " pt", 1, false);
    pslider(ui, "Dirección", &mut e.angle, -180.0..=180.0, "°", 0, false).on_hover_text("Hacia dónde va el fondo (0°: a la derecha, 90°: abajo)");
    pslider(ui, "Tamaño del fondo", &mut e.base, 0.0..=300.0, " %", 0, false).on_hover_text("Menos de 100 %: se estrecha hacia el punto de fuga; más: se ensancha");
    crate::theme::section_title(ui, pal, "Color");
    segmented(ui, pal, &mut e.color_mode, &[(0, "Sólido"), (1, "Del objeto"), (2, "Sombreado")], w);
    ui.horizontal(|ui| {
        if e.color_mode != 1 {
            crate::colorui::edit(ui, &mut e.color);
            ui.label(RichText::new(if e.color_mode == 2 { "junto al objeto" } else { "color" }).size(11.0).color(pal.muted));
        }
        if e.color_mode == 2 {
            crate::colorui::edit(ui, &mut e.color2);
            ui.label(RichText::new("al fondo").size(11.0).color(pal.muted));
        }
    });
    crate::theme::section_title(ui, pal, "Luz");
    pslider(ui, "Desde", &mut e.light, 0.0..=360.0, "°", 0, false).on_hover_text("De dónde viene la luz que aclara y oscurece las caras");
    let mut p = e.power * 100.0;
    if pslider(ui, "Intensidad", &mut p, 0.0..=100.0, " %", 0, false).changed() {
        e.power = p / 100.0;
    }
    let mut s = e.shade * 100.0;
    if pslider(ui, "Sombreado de las caras", &mut s, 0.0..=100.0, " %", 0, false).changed() {
        e.shade = s / 100.0;
    }
    crate::theme::section_title(ui, pal, "Bisel");
    pslider(ui, "Ancho del bisel", &mut e.bevel, 0.0..=60.0, " pt", 1, false).on_hover_text("Un chaflán alrededor de la cara del objeto, iluminado como las caras");
    ui.label(RichText::new("En el Lienzo, con la herramienta Extrusión: el tirador del fondo da la profundidad y la dirección; el de su esquina, el tamaño del fondo. Con trazo se extruye su borde exterior.").size(11.0).color(pal.muted));
}

/// The light's direction (towards where it comes from) for an extrusion.
fn light_dir(e: &Extrude) -> Vec2 {
    let (s, c) = e.light.to_radians().sin_cos();
    Vec2::new(c, s)
}

/// A bevel round the object's face: a band inside its outline, each stretch lit by how it faces
/// the light (drawn over the object).
pub fn draw_bevel(target: &mut Pixmap, local: &BezPath, fill: Option<Rgba>, e: &Extrude, a: Affine, clip: Option<&Mask>) {
    if e.bevel <= 0.0 {
        return;
    }
    let scale = a.determinant().abs().sqrt().max(1e-6);
    let polys = polygons(local, (0.4 / scale).max(0.01));
    let base = if e.color_mode == 1 { fill.unwrap_or(e.color) } else { e.color };
    let light = light_dir(e);
    let mut paint = tiny_skia::Paint { anti_alias: true, ..Default::default() };
    for poly in polys.iter().filter(|p| p.len() >= 3) {
        let n = poly.len();
        let area: f64 = (0..n).map(|i| poly[i].x * poly[(i + 1) % n].y - poly[(i + 1) % n].x * poly[i].y).sum();
        let sign = if area >= 0.0 { 1.0 } else { -1.0 };
        // Each corner moved inwards along its bisector, as far as the bevel's width.
        let inner: Vec<Point> = (0..n)
            .map(|i| {
                let (p, v, q) = (poly[(i + n - 1) % n], poly[i], poly[(i + 1) % n]);
                let e0 = (v - p).normalize();
                let e1 = (q - v).normalize();
                let n0 = Vec2::new(-e0.y, e0.x) * sign;
                let n1 = Vec2::new(-e1.y, e1.x) * sign;
                let bis = (n0 + n1).normalize();
                let k = (1.0 / bis.dot(n0).max(0.25)).min(4.0);
                v + bis * e.bevel * k
            })
            .collect();
        for i in 0..n {
            let (p, q) = (poly[i], poly[(i + 1) % n]);
            if p.distance(q) < 1e-9 {
                continue;
            }
            let edge = (q - p).normalize();
            let normal = Vec2::new(edge.y, -edge.x) * sign;
            let lit = (0.5 + 0.5 * normal.dot(light)) as f32;
            let k = 1.0 + (lit - 0.5) * 0.9 * e.power;
            let mut b = BezPath::new();
            b.move_to(p);
            b.line_to(q);
            b.line_to(inner[(i + 1) % n]);
            b.line_to(inner[i]);
            b.close_path();
            if let Some(sp) = to_skia_path(&b) {
                paint.set_color(skia_color(shade(base, k)));
                target.fill_path(&sp, &paint, FillRule::Winding, skia_xf(a), clip);
            }
        }
    }
}

/// An extrusion, with the object's fill (for «Del objeto»).
pub fn draw_extrusion_with(target: &mut Pixmap, local: &BezPath, stroke: Option<&StrokeStyle>, fill: Option<Rgba>, e: &Extrude, a: Affine, clip: Option<&Mask>) {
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
    let near_c = if e.color_mode == 1 { fill.unwrap_or(e.color) } else { e.color };
    let far_c = if e.color_mode == 2 { e.color2 } else { near_c };
    // Behind: the far face first, under the sides.
    if !e.front {
        if let Some(sp) = to_skia_path(&face(&polys, &far)) {
            paint.set_color(skia_color(shade(far_c, 1.0 - e.shade * 0.6 * e.power)));
            target.fill_path(&sp, &paint, FillRule::EvenOdd, skia_xf(a), clip);
        }
    }
    // Sides, farthest first.
    let light = light_dir(e);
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
            let k = 1.0 - e.shade * (1.0 - lit) * e.power;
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
            if e.color_mode == 2 {
                // Shaded from the object's colour to the far one along the depth.
                let (p0, p1) = (q[0].midpoint(q[1]), q[3].midpoint(q[2]));
                let (c0, c1) = (shade(near_c, k), shade(far_c, k));
                if let Some(sh) = tiny_skia::LinearGradient::new(tiny_skia::Point::from_xy(p0.x as f32, p0.y as f32), tiny_skia::Point::from_xy(p1.x as f32, p1.y as f32), vec![tiny_skia::GradientStop::new(0.0, skia_color(c0)), tiny_skia::GradientStop::new(1.0, skia_color(c1))], tiny_skia::SpreadMode::Pad, tiny_skia::Transform::identity()) {
                    let gp = tiny_skia::Paint { shader: sh, anti_alias: true, ..Default::default() };
                    target.fill_path(&sp, &gp, FillRule::Winding, skia_xf(a), clip);
                    target.stroke_path(&sp, &gp, &hair, skia_xf(a), clip);
                    continue;
                }
            }
            paint.set_color(skia_color(shade(near_c, k)));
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
