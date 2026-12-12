//! The settings of «Formas y figuras», shape by shape, as the tool's options show them and as a
//! chosen shape shows them again: a rectangle's corners and how it's drawn (two or three points),
//! an ellipse's way of drawing, a triangle's kind (scalene, isosceles, equilateral), its angles
//! and the rounding of its corners, a polygon's sides and radii, a star's points and radii, and a
//! gear's circles (head, pitch, clearance and root), teeth and tooth face. The triangle's and the
//! gear's outlines are drawn here in the shape's own size, and their handles on the Lienzo change
//! them as the settings do.

use crate::app::App;
use crate::model::{Geom, Kind, Node, ShapeData, ShapeKind};
use crate::tools::Tool;
use eframe::egui::{self, RichText};
use kurbo::{BezPath, Point, Vec2};
use std::f64::consts::{FRAC_PI_2, PI, TAU};
use crate::theme::Tip;

/// A triangle's kinds.
pub const TRI_KINDS: [(u8, &str); 3] = [(0, "Escaleno"), (1, "Isósceles"), (2, "Equilátero")];

/// A gear's circles and tooth, in % of the head circle: pitch, clearance and root circles, and
/// the tooth's face (its top, as a share of its width on the pitch circle).
pub const GEAR_DEFAULTS: [f64; 4] = [82.0, 72.0, 66.0, 45.0];

/// A gear's settings with what's unset (0) as its default.
pub fn gear_params(x: &[f64; 4]) -> [f64; 4] {
    let mut out = [0.0; 4];
    for i in 0..4 {
        out[i] = if x[i] > 0.0 { x[i] } else { GEAR_DEFAULTS[i] };
    }
    // The circles keep their order: root < clearance < pitch < head.
    out[0] = out[0].clamp(30.0, 98.0);
    out[2] = out[2].clamp(15.0, out[0] - 2.0);
    out[1] = out[1].clamp(out[2] + 0.5, out[0] - 1.0);
    out[3] = out[3].clamp(5.0, 100.0);
    out
}

/// A point at radius `r` and angle `t` round the middle of a unit circle.
fn polar(r: f64, t: f64) -> Point {
    Point::new(r * t.cos(), r * t.sin())
}

/// An arc round the middle (unit space) from angle `a0` to `a1`, added to `b`.
fn arc_to(b: &mut BezPath, r: f64, a0: f64, a1: f64) {
    let arc = kurbo::Arc::new(Point::ZERO, (r, r), a0, a1 - a0, 0.0);
    arc.to_cubic_beziers(0.0005, |p1, p2, p| b.curve_to(p1, p2, p));
}

/// A gear in its box: `teeth` teeth between its root circle and its head circle (the box's edge),
/// each tooth straight-flanked from the clearance circle up through the pitch circle to its face,
/// rounded down to the root; its bore in the middle.
pub fn gear_path(w: f64, h: f64, teeth: f64, x: &[f64; 4]) -> BezPath {
    let [pitch, clear, root, face] = gear_params(x).map(|v| v / 100.0);
    let n = (teeth.round() as usize).clamp(3, 120);
    let p = TAU / n as f64;
    let hp = p / 4.0;
    let ht = (hp * face).max(p * 0.01);
    let hb = (hp * 1.35).min(p / 2.0 * 0.94);
    // How wide the tooth is where its flank leaves the clearance circle.
    let k = ((clear - root) / (pitch - root).max(1e-6)).clamp(0.0, 1.0);
    let hc = hb + (hp - hb) * k;
    let mut b = BezPath::new();
    for i in 0..n {
        let t = -FRAC_PI_2 + i as f64 * p;
        if i == 0 {
            b.move_to(polar(root, t - p / 2.0));
        }
        arc_to(&mut b, root, t - p / 2.0, t - hb);
        b.quad_to(polar(root, t - hc), polar(clear, t - hc));
        b.quad_to(polar(pitch, t - hp), polar(1.0, t - ht));
        arc_to(&mut b, 1.0, t - ht, t + ht);
        b.quad_to(polar(pitch, t + hp), polar(clear, t + hc));
        b.quad_to(polar(root, t + hc), polar(root, t + hb));
        arc_to(&mut b, root, t + hb, t + p / 2.0);
    }
    b.close_path();
    // The bore, the other way round (a hole).
    let bore = root * 0.4;
    b.move_to(polar(bore, 0.0));
    arc_to(&mut b, bore, 0.0, -TAU);
    b.close_path();
    b.apply_affine(kurbo::Affine::translate((w / 2.0, h / 2.0)) * kurbo::Affine::scale_non_uniform(w / 2.0, h / 2.0));
    b
}

/// A triangle's corners in its box: its apex across the top at `apex` (0..1; a third kind
/// forces it to the middle), its base along the bottom.
pub fn triangle_points(w: f64, h: f64, apex: f64, kind: u8) -> [Point; 3] {
    let a = if kind >= 1 { 0.5 } else { apex.clamp(0.0, 1.0) };
    [Point::new(a * w, 0.0), Point::new(w, h), Point::new(0.0, h)]
}

/// A polygon with its corners rounded by `r` (points): each corner cut back where a circle of
/// that radius would touch its sides, and curved through it.
pub fn rounded_polygon(pts: &[Point], r: f64) -> BezPath {
    let n = pts.len();
    let mut b = BezPath::new();
    if n < 3 {
        return b;
    }
    for i in 0..n {
        let (prev, v, next) = (pts[(i + n - 1) % n], pts[i], pts[(i + 1) % n]);
        let (e0, e1) = (prev - v, next - v);
        let (l0, l1) = (e0.hypot().max(1e-9), e1.hypot().max(1e-9));
        let cos = (e0.dot(e1) / (l0 * l1)).clamp(-1.0, 1.0);
        let half = cos.acos() / 2.0;
        let cut = if r > 0.0 && half > 1e-3 { (r / half.tan()).min(l0 * 0.45).min(l1 * 0.45) } else { 0.0 };
        let (a, z) = (v + e0 / l0 * cut, v + e1 / l1 * cut);
        if i == 0 {
            b.move_to(a);
        } else {
            b.line_to(a);
        }
        if cut > 0.0 {
            // A circular arc's cubic: its handles (4/3)·tan(turn/4)·radius long, the radius
            // being the cut times tan(half the corner's angle).
            let turn = PI - 2.0 * half;
            let k = (4.0 / 3.0 * (turn / 4.0).tan() * half.tan()).clamp(0.0, 1.0);
            b.curve_to(a + (v - a) * k, z + (v - z) * k, z);
        }
    }
    b.close_path();
    b
}

/// A triangle in its box, its corners rounded by `round` points.
pub fn triangle_path(w: f64, h: f64, apex: f64, kind: u8, round: f64) -> BezPath {
    rounded_polygon(&triangle_points(w, h, apex, kind), round.max(0.0))
}

/// A triangle's angles (degrees): at its left and right base corners and at its apex.
pub fn triangle_angles(w: f64, h: f64, apex: f64, kind: u8) -> [f64; 3] {
    let [p0, p1, p2] = triangle_points(w.abs().max(1e-9), h.abs().max(1e-9), apex, kind);
    let ang = |v: Point, a: Point, b: Point| {
        let (e0, e1) = (a - v, b - v);
        (e0.dot(e1) / (e0.hypot() * e1.hypot()).max(1e-12)).clamp(-1.0, 1.0).acos().to_degrees()
    };
    [ang(p2, p1, p0), ang(p1, p0, p2), ang(p0, p1, p2)]
}

/// The apex and height a triangle of base `w` takes for base angles `left` and `right`.
pub fn triangle_from_angles(w: f64, left: f64, right: f64) -> (f64, f64) {
    let (ta, tb) = (left.clamp(1.0, 178.0).to_radians().tan(), right.clamp(1.0, 178.0).to_radians().tan());
    let s = (ta + tb).max(1e-9);
    (tb / s, w * ta * tb / s)
}

/// The height an equilateral triangle of base `w` has.
pub fn equilateral_height(w: f64) -> f64 {
    w.abs() * 3f64.sqrt() / 2.0
}

/// A shape's own settings by the tool that draws it, for the tool's options (no shape) or a
/// chosen shape of that kind.
pub fn tool_for_geom(g: &Geom) -> Option<Tool> {
    match g {
        Geom::Rect { .. } => Some(Tool::Rect),
        Geom::Ellipse { .. } => Some(Tool::Ellipse),
        Geom::Polygon { star, .. } => Some(if *star { Tool::Star } else { Tool::Polygon }),
        Geom::Preset { kind, .. } => Some(Tool::Shape(*kind)),
        _ => None,
    }
}

impl App {
    /// The settings of the shape `tool` draws: for the next one drawn, and for `target` (a chosen
    /// shape of the same kind) at once.
    pub(crate) fn figure_settings(&mut self, ui: &mut egui::Ui, tool: Tool, target: Option<(u64, Geom)>) {
        use crate::theme::{pslider, segmented};
        let pal = self.pal;
        let w = ui.available_width();
        let hint = |ui: &mut egui::Ui, s: &str| crate::theme::note(ui, s);
        let mut geom = target.as_ref().map(|t| t.1.clone());
        let before = geom.clone();
        let mut xf_shift: Option<Vec2> = None;
        match tool {
            Tool::Rect | Tool::Rect3 => {
                if target.is_none() {
                    let mut three = tool == Tool::Rect3;
                    ui.label(RichText::new("Dibujar con").size(11.0).color(pal.muted));
                    if segmented(ui, &pal, &mut three, &[(false, "Dos puntos"), (true, "Tres puntos")], w) {
                        self.set_tool(if three { Tool::Rect3 } else { Tool::Rect });
                    }
                    hint(ui, if three { "Tres puntos: la base en cualquier ángulo, luego la altura." } else { "Dos puntos: arrastra de una esquina a la opuesta; ⇧ cuadrado, ⌥ desde el centro." });
                }
                if crate::corneredit::corner_kind_title(ui, &pal) {
                    self.open_corner_editor();
                }
                let shown = match &geom {
                    Some(Geom::Rect { ck, .. }) => ck.map(|k| k[0]).or(Some(crate::model::CornerKind::Rounded)),
                    _ => Some(self.shape_opts.corner),
                };
                let offered = self.tab().map(|t| crate::model::CornerKind::offered(&t.doc.library)).unwrap_or_else(|| crate::model::CornerKind::ALL.to_vec());
                if let Some(k) = crate::palettes::corner_picker(ui, &pal, shown, &offered) {
                    self.shape_opts.corner = k;
                    if let Some(Geom::Rect { ck, .. }) = &mut geom {
                        *ck = (k != crate::model::CornerKind::Rounded).then_some([k; 4]);
                    }
                }
                // An ornamental corner's shape (also dragged with its round handle).
                let shown = match &geom {
                    Some(Geom::Rect { ck, .. }) => ck.map(|k| k[0]),
                    _ => Some(self.shape_opts.corner),
                };
                if let Some(k) = shown.filter(|k| k.shape().is_some()) {
                    if let Some(v) = crate::palettes::corner_shape_slider(ui, k) {
                        let nk = k.with_shape(v);
                        self.shape_opts.corner = nk;
                        if let Some(Geom::Rect { ck: Some(kinds), .. }) = &mut geom {
                            for x in kinds.iter_mut() {
                                if x.same(nk) {
                                    *x = nk;
                                }
                            }
                        }
                    }
                }
                let mut r = match &geom {
                    Some(g @ Geom::Rect { .. }) => g.rect_radii().map(|v| v[0]).unwrap_or(0.0),
                    _ => self.shape_opts.radius,
                };
                if pslider(ui, "Radio de las esquinas", &mut r, 0.0..=200.0, " pt", 1, false).changed() {
                    self.shape_opts.radius = r;
                    if let Some(Geom::Rect { r: rr, rc, .. }) = &mut geom {
                        *rr = r;
                        *rc = None;
                    }
                }
                hint(ui, "En el Lienzo, los rombos naranjas de las esquinas cambian su radio (⇧ elige esquinas, ⌥ una sola).");
            }
            Tool::Ellipse | Tool::Ellipse3 => {
                if target.is_none() {
                    let mut three = tool == Tool::Ellipse3;
                    ui.label(RichText::new("Dibujar con").size(11.0).color(pal.muted));
                    if segmented(ui, &pal, &mut three, &[(false, "Dos puntos"), (true, "Tres puntos")], w) {
                        self.set_tool(if three { Tool::Ellipse3 } else { Tool::Ellipse });
                    }
                    hint(ui, if three { "Tres puntos: el eje en cualquier ángulo, luego el otro eje." } else { "Dos puntos: arrastra la caja; ⇧ círculo, ⌥ desde el centro." });
                } else if let Some(Geom::Ellipse { w: ew, h: eh }) = &mut geom {
                    let (mut a, mut b) = (*ew, *eh);
                    let mut ch = pslider(ui, "Ancho", &mut a, 1.0..=4000.0, " pt", 1, false).changed();
                    ch |= pslider(ui, "Alto", &mut b, 1.0..=4000.0, " pt", 1, false).changed();
                    if ch {
                        *ew = a;
                        *eh = b;
                    }
                    if ui.button("Círculo").tip("El alto igual al ancho").clicked() {
                        *eh = *ew;
                    }
                }
            }
            Tool::Polygon | Tool::Star => {
                let star = tool == Tool::Star;
                let (mut n, mut inner, mut round, size) = match &geom {
                    Some(Geom::Polygon { sides, inner, round, w, .. }) => (*sides, *inner, *round, Some(*w)),
                    _ => (if star { self.shape_opts.star_points } else { self.shape_opts.sides }, self.shape_opts.inner, self.shape_opts.poly_round, None),
                };
                let mut ch = pslider(ui, if star { "Puntas" } else { "Lados" }, &mut n, 3..=60, "", 0, false).changed();
                if let Some(w0) = size {
                    // The radii in points: the outer one round the corners (the points), the inner
                    // one to the middle of the sides (or between the points).
                    let mut outer = w0.abs() / 2.0;
                    let mut inn = if star { outer * inner } else { outer * (PI / n.max(3) as f64).cos() };
                    if pslider(ui, "Radio exterior", &mut outer, 1.0..=4000.0, " pt", 1, false).changed() {
                        if let Some(Geom::Polygon { w, h, .. }) = &mut geom {
                            let k = outer / (w.abs() / 2.0).max(1e-9);
                            let (w0, h0) = (*w, *h);
                            *w *= k;
                            *h *= k;
                            xf_shift = Some(Vec2::new((w0 - *w) / 2.0, (h0 - *h) / 2.0));
                        }
                    }
                    if pslider(ui, "Radio interior", &mut inn, 0.5..=4000.0, " pt", 1, false).changed() {
                        if star {
                            inner = (inn / outer.max(1e-9)).clamp(0.02, 1.5);
                            ch = true;
                        } else if let Some(Geom::Polygon { w, h, .. }) = &mut geom {
                            let r = inn / (PI / n.max(3) as f64).cos().max(1e-9);
                            let k = r / (w.abs() / 2.0).max(1e-9);
                            let (w0, h0) = (*w, *h);
                            *w *= k;
                            *h *= k;
                            xf_shift = Some(Vec2::new((w0 - *w) / 2.0, (h0 - *h) / 2.0));
                        }
                    }
                } else if star {
                    let mut pct = inner * 100.0;
                    if pslider(ui, "Radio interior", &mut pct, 2.0..=150.0, " %", 0, false).tip("Del radio exterior").changed() {
                        inner = pct / 100.0;
                        ch = true;
                    }
                }
                let mut rd = round * 200.0;
                if pslider(ui, "Redondez de las aristas", &mut rd, 0.0..=100.0, " %", 0, false).changed() {
                    round = rd / 200.0;
                    ch = true;
                }
                if ch {
                    if star {
                        self.shape_opts.star_points = n;
                    } else {
                        self.shape_opts.sides = n;
                    }
                    self.shape_opts.inner = inner;
                    self.shape_opts.poly_round = round;
                    if let Some(Geom::Polygon { sides, inner: i0, round: r0, .. }) = &mut geom {
                        *sides = n;
                        *i0 = inner;
                        *r0 = round;
                    }
                }
                hint(ui, "En el Lienzo: la punta exterior cambia el tamaño, la interior la nitidez y el giro, la del lado el redondeo.");
            }
            Tool::Shape(ShapeKind::Triangle) => {
                let (tw, th, mut apex, mut x) = match &geom {
                    Some(Geom::Preset { w, h, a, x, .. }) => (*w, *h, *a / 100.0, *x),
                    _ => (100.0, 86.6, self.shape_opts.preset[ShapeKind::Triangle.idx()] / 100.0, self.shape_opts.figure[ShapeKind::Triangle.idx()]),
                };
                let mut kind = x[0].round().clamp(0.0, 2.0) as u8;
                let mut ch = false;
                ui.label(RichText::new("Tipo de triángulo").size(11.0).color(pal.muted));
                if segmented(ui, &pal, &mut kind, &TRI_KINDS, w) {
                    x[0] = kind as f64;
                    ch = true;
                }
                let mut new_h: Option<f64> = None;
                match kind {
                    0 => {
                        let [l, r, top] = triangle_angles(tw, th, apex, 0);
                        let (mut l2, mut r2) = (l, r);
                        let a = pslider(ui, "Ángulo izquierdo", &mut l2, 1.0..=178.0, "°", 1, false).changed();
                        let b = pslider(ui, "Ángulo derecho", &mut r2, 1.0..=178.0, "°", 1, false).changed();
                        if a || b {
                            if l2 + r2 > 178.0 {
                                if a {
                                    l2 = 178.0 - r2;
                                } else {
                                    r2 = 178.0 - l2;
                                }
                            }
                            let (ap, hh) = triangle_from_angles(tw.abs(), l2, r2);
                            apex = ap;
                            new_h = Some(hh);
                            ch = true;
                        }
                        ui.label(RichText::new(format!("Ángulo del vértice: {top:.1}°")).size(11.0).color(pal.muted));
                        hint(ui, "Arrastra el vértice en el Lienzo para moverlo.");
                    }
                    1 => {
                        let [l, _, top] = triangle_angles(tw, th, 0.5, 1);
                        let mut base = l;
                        if pslider(ui, "Ángulo de la base", &mut base, 1.0..=89.0, "°", 1, false).changed() {
                            new_h = Some(tw.abs() / 2.0 * base.to_radians().tan());
                            ch = true;
                        }
                        ui.label(RichText::new(format!("Ángulo del vértice: {top:.1}°")).size(11.0).color(pal.muted));
                        apex = 0.5;
                    }
                    _ => {
                        apex = 0.5;
                        if ch || (th - equilateral_height(tw)).abs() > 0.01 {
                            new_h = Some(equilateral_height(tw));
                        }
                        hint(ui, "Sus tres lados y ángulos (60°) iguales; arrastra para darle tamaño.");
                    }
                }
                let mut rr = x[1];
                if pslider(ui, "Redondez de las aristas", &mut rr, 0.0..=200.0, " pt", 1, false).changed() {
                    x[1] = rr;
                    ch = true;
                }
                if ch || new_h.is_some() {
                    self.shape_opts.figure[ShapeKind::Triangle.idx()] = x;
                    self.shape_opts.preset[ShapeKind::Triangle.idx()] = apex * 100.0;
                    if let Some(Geom::Preset { h, a, x: gx, .. }) = &mut geom {
                        *a = apex * 100.0;
                        *gx = x;
                        if let Some(nh) = new_h {
                            // The base stays where it is; the apex goes up or down.
                            let nh = nh.clamp(0.5, 20000.0) * h.signum();
                            xf_shift = Some(Vec2::new(0.0, *h - nh));
                            *h = nh;
                        }
                    }
                }
            }
            Tool::Shape(ShapeKind::Cog) => {
                let (gw, teeth, mut x) = match &geom {
                    Some(Geom::Preset { w, a, x, .. }) => (Some(*w), *a, *x),
                    _ => (None, self.shape_opts.preset[ShapeKind::Cog.idx()], self.shape_opts.figure[ShapeKind::Cog.idx()]),
                };
                let mut p = gear_params(&x);
                let mut n = teeth.round();
                let mut ch = pslider(ui, "Número de dientes", &mut n, 3.0..=120.0, "", 0, false).changed();
                if let Some(w0) = gw {
                    let mut d = w0.abs();
                    if pslider(ui, "Circunferencia de cabeza", &mut d, 2.0..=4000.0, " pt", 1, false).tip("Su diámetro: la del borde de los dientes").changed() {
                        if let Some(Geom::Preset { w, h, .. }) = &mut geom {
                            let k = d / w.abs().max(1e-9);
                            let (w1, h1) = (*w, *h);
                            *w *= k;
                            *h *= k;
                            xf_shift = Some(Vec2::new((w1 - *w) / 2.0, (h1 - *h) / 2.0));
                        }
                    }
                }
                ch |= pslider(ui, "Circunferencia primitiva", &mut p[0], 30.0..=98.0, " %", 1, false).tip("Donde engrana con otra rueda (de la de cabeza)").changed();
                ch |= pslider(ui, "Circunferencia de holgura", &mut p[1], 15.0..=97.0, " %", 1, false).tip("Donde el flanco del diente se separa del fondo").changed();
                ch |= pslider(ui, "Circunferencia de pie", &mut p[2], 15.0..=96.0, " %", 1, false).tip("El fondo entre los dientes").changed();
                ch |= pslider(ui, "Cara del diente", &mut p[3], 5.0..=100.0, " %", 0, false).tip("El ancho de la punta del diente respecto a su ancho en la primitiva").changed();
                if ch {
                    x = p;
                    let x = gear_params(&x);
                    self.shape_opts.figure[ShapeKind::Cog.idx()] = x;
                    self.shape_opts.preset[ShapeKind::Cog.idx()] = n;
                    if let Some(Geom::Preset { a, x: gx, .. }) = &mut geom {
                        *a = n;
                        *gx = x;
                    }
                }
                hint(ui, "En el Lienzo, los rombos sobre el diente de arriba cambian las circunferencias primitiva, de holgura y de pie.");
            }
            Tool::Shape(k) => {
                if let Some(p) = k.param() {
                    let mut v = match &geom {
                        Some(Geom::Preset { a, .. }) => *a,
                        _ => self.shape_opts.preset[k.idx()],
                    };
                    if pslider(ui, p.label, &mut v, p.min..=p.max, p.suffix, if p.whole { 0 } else { 1 }, false).changed() {
                        let v = if p.whole { v.round() } else { v };
                        self.shape_opts.preset[k.idx()] = v;
                        if let Some(Geom::Preset { a, .. }) = &mut geom {
                            *a = v;
                        }
                    }
                } else {
                    hint(ui, "Esta figura no tiene ajustes propios: arrástrala para darle tamaño.");
                }
            }
            _ => {}
        }
        if target.is_none() {
            hint(ui, "Mayús guarda las proporciones; ⌥ dibuja desde el centro. Elegida otra vez, la figura muestra aquí sus ajustes.");
        }
        if let (Some((id, _)), Some(g)) = (target, geom) {
            if Some(&g) != before.as_ref() {
                self.live_edit("Ajustes de la figura", |t| {
                    if let Some(Node { kind: Kind::Shape(ShapeData { geom, xf, .. }), .. }) = t.doc.get_mut(id) {
                        *geom = g;
                        if let Some(v) = xf_shift {
                            xf.set(xf.a() * kurbo::Affine::translate(v));
                        }
                    }
                });
            }
        }
    }
}
