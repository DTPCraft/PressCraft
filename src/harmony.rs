//! The colour wheel (Scribus's Extras ▸ Color Wheel): harmonies of a base colour — monochrome,
//! analogous, complementary, split complementary, triad, tetrad and square — shown on a wheel
//! and as swatches, previewed as people with colour blindness see them, and added to Muestras or
//! kept as colour schemes of the document that Graph's diagrams and Chart's charts can use.

use crate::app::App;
use crate::model::{ColorScheme, Kind, Rgba};
use eframe::egui::{self, Color32, Pos2, RichText, Sense, Stroke, Vec2};

/// How the colours of a harmony are found round the wheel.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Harmony {
    #[default]
    Analogous,
    Monochrome,
    Complementary,
    Split,
    Triad,
    Tetrad,
    Square,
    Compound,
    Shades,
}

impl Harmony {
    pub const ALL: [Harmony; 9] = [Harmony::Analogous, Harmony::Monochrome, Harmony::Complementary, Harmony::Split, Harmony::Triad, Harmony::Tetrad, Harmony::Square, Harmony::Compound, Harmony::Shades];
    pub fn name(self) -> &'static str {
        match self {
            Harmony::Analogous => "Análoga",
            Harmony::Monochrome => "Monocromática",
            Harmony::Complementary => "Complementaria",
            Harmony::Split => "Complementaria dividida",
            Harmony::Triad => "Tríada",
            Harmony::Tetrad => "Tétrada (rectángulo)",
            Harmony::Square => "Cuadrado",
            Harmony::Compound => "Compuesta",
            Harmony::Shades => "Sombras",
        }
    }
    /// Whether the angle between its colours can be changed.
    pub fn angled(self) -> bool {
        matches!(self, Harmony::Analogous | Harmony::Split | Harmony::Tetrad | Harmony::Compound)
    }
    pub fn default_angle(self) -> f32 {
        match self {
            Harmony::Tetrad => 60.0,
            _ => 30.0,
        }
    }
    /// The colours of the harmony of `base` (the base first) on the digital wheel (RGB).
    pub fn colors(self, base: Rgba, angle: f32) -> Vec<Rgba> {
        self.colors_on(base, angle, false)
    }

    /// The colours of the harmony of `base` on the digital wheel (RGB, light's: red's
    /// complement is cyan) or the artist's wheel (`artist`: RYB, paint's: red's complement is
    /// green).
    pub fn colors_on(self, base: Rgba, angle: f32, artist: bool) -> Vec<Rgba> {
        let [h, s, v] = base.to_hsv();
        let base = base.with_a(1.0);
        // Turning round the wheel: on the artist's, through its own hues.
        let turn = |dh: f32| if artist { ryb_to_rgb(rgb_to_ryb(h) + dh) } else { h + dh };
        let at = |dh: f32| Rgba::from_hsv(turn(dh), s, v).with_a(1.0);
        let tone = |dh: f32, ks: f32, kv: f32| Rgba::from_hsv(turn(dh), (s * ks).clamp(0.0, 1.0), (v * kv).clamp(0.0, 1.0)).with_a(1.0);
        let a = angle;
        match self {
            Harmony::Monochrome => vec![base, tone(0.0, 1.0, 0.72), tone(0.0, 0.55, 1.15), tone(0.0, 0.3, 1.25), tone(0.0, 1.0, 0.45)],
            Harmony::Analogous => vec![base, at(-a), at(a), at(-2.0 * a), at(2.0 * a)],
            Harmony::Complementary => vec![base, at(180.0), tone(0.0, 0.55, 1.15), tone(180.0, 0.55, 1.15), tone(180.0, 1.0, 0.6)],
            Harmony::Split => vec![base, at(180.0 - a), at(180.0 + a)],
            Harmony::Triad => vec![base, at(120.0), at(240.0)],
            Harmony::Tetrad => vec![base, at(a), at(180.0), at(180.0 + a)],
            Harmony::Square => vec![base, at(90.0), at(180.0), at(270.0)],
            Harmony::Compound => vec![base, at(a), tone(180.0 - a, 0.85, 0.9), at(180.0), tone(180.0 + a / 2.0, 0.7, 1.1)],
            Harmony::Shades => vec![base, tone(0.0, 1.0, 0.82), tone(0.0, 1.0, 0.64), tone(0.0, 1.0, 0.46), tone(0.0, 1.0, 0.3)],
        }
    }
}

/// The artist's wheel (red, yellow, blue) against the digital one: its hues where the digital
/// wheel has them (Itten's circle).
const RYB_RGB: [(f32, f32); 7] = [(0.0, 0.0), (60.0, 35.0), (120.0, 60.0), (180.0, 120.0), (240.0, 240.0), (300.0, 282.0), (360.0, 360.0)];

fn rgb_to_ryb(h: f32) -> f32 {
    let h = h.rem_euclid(360.0);
    for w in RYB_RGB.windows(2) {
        let ((r0, g0), (r1, g1)) = (w[0], w[1]);
        if h >= g0 && h <= g1 {
            return r0 + (h - g0) / (g1 - g0).max(1e-6) * (r1 - r0);
        }
    }
    h
}

fn ryb_to_rgb(h: f32) -> f32 {
    let h = h.rem_euclid(360.0);
    for w in RYB_RGB.windows(2) {
        let ((r0, g0), (r1, g1)) = (w[0], w[1]);
        if h >= r0 && h <= r1 {
            return g0 + (h - r0) / (r1 - r0).max(1e-6) * (g1 - g0);
        }
    }
    h
}

/// The kinds of sight the colours can be previewed with.
pub const VISIONS: [&str; 5] = ["Visión normal", "Protanopía (sin rojo)", "Deuteranopía (sin verde)", "Tritanopía (sin azul)", "Acromatopsia (grises)"];

/// How a colour looks to someone with that kind of colour blindness (simple sRGB matrices, as
/// Scribus's preview does).
pub fn simulate(c: Rgba, vision: usize) -> Rgba {
    let m: [[f32; 3]; 3] = match vision {
        1 => [[0.567, 0.433, 0.0], [0.558, 0.442, 0.0], [0.0, 0.242, 0.758]],
        2 => [[0.625, 0.375, 0.0], [0.7, 0.3, 0.0], [0.0, 0.3, 0.7]],
        3 => [[0.95, 0.05, 0.0], [0.0, 0.433, 0.567], [0.0, 0.475, 0.525]],
        4 => [[0.299, 0.587, 0.114], [0.299, 0.587, 0.114], [0.299, 0.587, 0.114]],
        _ => return c,
    };
    let f = |r: [f32; 3]| (r[0] * c.r + r[1] * c.g + r[2] * c.b).clamp(0.0, 1.0);
    Rgba { r: f(m[0]), g: f(m[1]), b: f(m[2]), a: c.a }
}

fn c32(c: Rgba) -> Color32 {
    let [r, g, b, _] = crate::colormgmt::screen(c).to_u8();
    Color32::from_rgb(r, g, b)
}

/// What the wheel remembers between frames.
#[derive(Clone)]
struct State {
    open: bool,
    base: Rgba,
    kind: Harmony,
    angle: f32,
    vision: usize,
    pos: Option<Pos2>,
    /// The artist's wheel (RYB) instead of the digital one (RGB).
    artist: bool,
}

fn state_id() -> egui::Id {
    egui::Id::new("color-harmony-wheel")
}

impl App {
    /// Opens the colour wheel with the colour being edited as its base.
    pub(crate) fn open_harmony(&mut self, ctx: &egui::Context) {
        let base = self.edit_color();
        let mut st = ctx.data(|d| d.get_temp::<State>(state_id())).unwrap_or(State { open: false, base, kind: Harmony::Analogous, angle: 30.0, vision: 0, pos: None, artist: false });
        st.open = true;
        st.base = base;
        ctx.data_mut(|d| d.insert_temp(state_id(), st));
    }

    /// The harmonies inside the Color palette (its list's «Armonías»): the wheel round the colour
    /// being edited, the kind of harmony, its colours (a click makes one the colour), and what's
    /// done with them. Returns a colour picked.
    pub(crate) fn harmony_inline(&mut self, ui: &mut egui::Ui, base: Rgba) -> Option<Rgba> {
        let ctx = ui.ctx().clone();
        let mut st = ctx.data(|d| d.get_temp::<State>(state_id())).unwrap_or(State { open: false, base, kind: Harmony::Analogous, angle: 30.0, vision: 0, pos: None, artist: false });
        let out = self.harmony_body(ui, &mut st);
        ctx.data_mut(|d| d.insert_temp(state_id(), st));
        out
    }

    /// The harmonies' controls and what's done with their colours (shared by the Color palette
    /// and the card). Returns a colour picked.
    fn harmony_body(&mut self, ui: &mut egui::Ui, st: &mut State) -> Option<Rgba> {
        let pal = self.pal;
        let mut add_swatches = false;
        let mut save_scheme: Option<String> = None;
        let mut use_on: Option<u64> = None;
        let mut pick: Option<Rgba> = None;
        let target = self
            .tab()
            .and_then(|t| t.first_selected().map(|n| n.id).or_else(|| self.graph.sel.map(|g| g.0)).and_then(|id| t.doc.get(id)))
            .and_then(|n| match &n.kind {
                Kind::Shape(s) if matches!(s.geom, crate::model::Geom::Diagram(_) | crate::model::Geom::Chart(_)) => Some((n.id, matches!(s.geom, crate::model::Geom::Chart(_)))),
                _ => None,
            });
        let colors = st.kind.colors_on(st.base, st.angle, st.artist);
        let size = ui.available_width().min(200.0);
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), size), Sense::click_and_drag());
        let c = rect.center();
        let rad = size / 2.0 - 6.0;
        let [_, _, v] = st.base.to_hsv();
        {
            use egui::epaint::{Mesh, Vertex};
            let mut mesh = Mesh::default();
            let n = 96;
            let centre = c32(Rgba::from_hsv(0.0, 0.0, v));
            mesh.vertices.push(Vertex { pos: c, uv: egui::epaint::WHITE_UV, color: centre });
            for i in 0..=n {
                let a = i as f32 / n as f32 * std::f32::consts::TAU;
                let p = c + Vec2::new(a.cos(), -a.sin()) * rad;
                mesh.vertices.push(Vertex { pos: p, uv: egui::epaint::WHITE_UV, color: c32(Rgba::from_hsv(a.to_degrees(), 1.0, v)) });
            }
            for i in 0..n as u32 {
                mesh.indices.extend_from_slice(&[0, i + 1, i + 2]);
            }
            ui.painter().add(egui::Shape::mesh(mesh));
            ui.painter().circle_stroke(c, rad, Stroke::new(1.0, pal.line));
        }
        let spot = |col: Rgba| {
            let [h, s, _] = col.to_hsv();
            let a = h.to_radians();
            c + Vec2::new(a.cos(), -a.sin()) * rad * s
        };
        for (i, col) in colors.iter().enumerate() {
            let p = spot(*col);
            ui.painter().line_segment([c, p], Stroke::new(1.0, Color32::from_white_alpha(150)));
            let r = if i == 0 { 8.0 } else { 6.0 };
            ui.painter().circle_filled(p, r, c32(simulate(*col, st.vision)));
            ui.painter().circle_stroke(p, r, Stroke::new(2.0, Color32::WHITE));
            ui.painter().circle_stroke(p, r + 1.0, Stroke::new(1.0, Color32::from_black_alpha(90)));
        }
        if let Some(h) = resp.interact_pointer_pos().filter(|_| resp.dragged() || resp.clicked()) {
            let d = h - c;
            let s = (d.length() / rad).clamp(0.0, 1.0);
            let hue = (-d.y).atan2(d.x).to_degrees().rem_euclid(360.0);
            st.base = Rgba::from_hsv(hue, s, v.max(0.05));
        }
        let mut vv = v * 100.0;
        if crate::theme::pslider(ui, "Brillo", &mut vv, 0.0..=100.0, " %", 0, false).changed() {
            let [h, s, _] = st.base.to_hsv();
            st.base = Rgba::from_hsv(h, s, vv / 100.0);
        }
        let w = ui.available_width();
        crate::theme::segmented(ui, &pal, &mut st.artist, &[(false, "Digital (RGB)"), (true, "Artística (RYB)")], w);
        ui.horizontal(|ui| {
            ui.label(RichText::new("Armonía").size(12.0));
            let mut k = st.kind;
            crate::theme::combo("harmony-kind").width((ui.available_width() - 4.0).max(120.0)).selected_text(k.name()).show_ui(ui, |ui| {
                for h in Harmony::ALL {
                    ui.selectable_value(&mut k, h, h.name());
                }
            });
            if k != st.kind {
                st.kind = k;
                st.angle = k.default_angle();
            }
        });
        if st.kind.angled() {
            crate::theme::pslider(ui, "Ángulo", &mut st.angle, 5.0..=90.0, "°", 0, false);
        }
        ui.horizontal(|ui| {
            ui.label(RichText::new("Vista").size(12.0));
            let mut vi = st.vision;
            crate::theme::combo("harmony-vision").width((ui.available_width() - 4.0).max(120.0)).selected_text(VISIONS[vi]).show_ui(ui, |ui| {
                for (i, name) in VISIONS.iter().enumerate() {
                    ui.selectable_value(&mut vi, i, *name);
                }
            });
            st.vision = vi;
        });
        ui.add_space(4.0);
        let colors = st.kind.colors_on(st.base, st.angle, st.artist);
        let n = colors.len().max(1) as f32;
        let cw = ((ui.available_width() - (n - 1.0) * 6.0) / n).min(56.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            for col in &colors {
                let (r, resp) = ui.allocate_exact_size(Vec2::new(cw, 30.0), Sense::click_and_drag());
                ui.painter().rect_filled(r, 6.0, c32(simulate(*col, st.vision)));
                ui.painter().rect_stroke(r, 6.0, Stroke::new(1.0, pal.line), egui::StrokeKind::Inside);
                crate::dropstyle::source(&resp, crate::dropstyle::StyleDrop::Color(*col));
                if resp.on_hover_text(format!("#{} — clic: color actual; arrástralo a un objeto", simulate(*col, st.vision).to_hex())).clicked() {
                    pick = Some(simulate(*col, st.vision));
                }
            }
        });
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            if ui.button("Añadir a Muestras").clicked() {
                add_swatches = true;
            }
            if let Some(name) = crate::palettes::name_popup(ui, "harmony-scheme", "Guardar como esquema…", &format!("Esquema {}", st.kind.name().to_lowercase())) {
                save_scheme = Some(name);
            }
            if let Some((id, chart)) = target {
                if ui.button(if chart { "Usar en el gráfico" } else { "Usar en el diagrama" }).clicked() {
                    use_on = Some(id);
                }
            }
        });
        let colors: Vec<Rgba> = st.kind.colors_on(st.base, st.angle, st.artist).into_iter().map(|c| simulate(c, st.vision)).collect();
        if add_swatches {
            for c in &colors {
                let exists = self.tab().is_some_and(|t| t.doc.swatches.iter().any(|s| s.color == *c));
                if !exists {
                    self.add_swatch(*c);
                }
            }
        }
        if let Some(name) = save_scheme {
            let cols = colors.clone();
            self.edit("Guardar esquema de color", |t| t.doc.schemes.push(ColorScheme { name, colors: cols }));
        }
        if let Some(id) = use_on {
            let cols = colors.clone();
            self.edit("Esquema de color", |t| {
                if let Some(n) = t.doc.get_mut(id) {
                    if let Kind::Shape(s) = &mut n.kind {
                        match &mut s.geom {
                            crate::model::Geom::Diagram(d) => d.colors = cols.clone(),
                            crate::model::Geom::Chart(c) => {
                                c.colors = cols.clone();
                                for s in &mut c.series {
                                    s.color = None;
                                }
                                c.point_colors.clear();
                            }
                            _ => {}
                        }
                    }
                }
            });
        }
        pick
    }

    /// The harmonies' own card (opened from Graph's and Chart's «Armonías…»), while it's open.
    pub(crate) fn harmony_window(&mut self, ctx: &egui::Context) {
        let Some(mut st) = ctx.data(|d| d.get_temp::<State>(state_id())) else { return };
        if !st.open {
            return;
        }
        let pal = self.pal;
        let pos = st.pos.unwrap_or_else(|| egui::pos2(self.canvas_rect.right() - 380.0, self.canvas_rect.top() + 60.0).max(self.canvas_rect.left_top() + Vec2::splat(20.0)));
        let mut pick: Option<Rgba> = None;
        let area = egui::Area::new(egui::Id::new("color-harmony-area")).order(egui::Order::Foreground).default_pos(pos).movable(true).constrain(true).show(ctx, |ui| {
            egui::Frame::popup(&ctx.global_style()).corner_radius(12).inner_margin(egui::Margin::same(12)).show(ui, |ui| {
                ui.set_width(320.0);
                ui.horizontal(|ui| {
                    crate::icons::paint(ui, "palette", egui::Rect::from_min_size(ui.cursor().min + Vec2::new(0.0, 1.0), Vec2::splat(16.0)), pal.accent);
                    ui.add_space(22.0);
                    ui.label(RichText::new("Armonías").font(crate::theme::semibold(14.0)).color(pal.ink));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Listo").clicked() {
                            st.open = false;
                        }
                    });
                });
                ui.label(RichText::new("Elige un color base en la rueda y el tipo de armonía; añade los colores a Muestras o guárdalos como esquema para Graph y Chart. También están en la paleta Color (su lista: «Armonías»).").size(11.0).color(pal.muted));
                ui.add_space(4.0);
                pick = self.harmony_body(ui, &mut st);
            });
        });
        st.pos = Some(area.response.rect.min);
        ctx.data_mut(|d| d.insert_temp(state_id(), st));
        if let Some(c) = pick {
            self.set_edit_color(c);
        }
    }
}

/// A scheme's tile among Graph's themes and Chart's colours: its first five colours.
pub fn scheme_tile(ui: &mut egui::Ui, pal: &crate::theme::Pal, colors: &[Rgba], on: bool, tip: &str) -> bool {
    let (r, resp) = ui.allocate_exact_size(Vec2::new(54.0, 22.0), Sense::click());
    ui.painter().rect_filled(r, 6.0, pal.field);
    let shown = colors.len().clamp(1, 5);
    let cw = (r.width() - 8.0) / shown as f32;
    for (k, col) in colors.iter().take(5).enumerate() {
        let cr = egui::Rect::from_min_size(egui::pos2(r.left() + 4.0 + k as f32 * cw, r.top() + 4.0), Vec2::new(cw - 1.0, r.height() - 8.0));
        ui.painter().rect_filled(cr, 2.0, c32(*col));
    }
    ui.painter().rect_stroke(r, 6.0, Stroke::new(if on { 2.0 } else { 1.0 }, if on { pal.accent } else { pal.line }), egui::StrokeKind::Inside);
    resp.on_hover_text(tip).clicked()
}
