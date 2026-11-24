//! Carrying looks onto objects, Affinity's and CorelDRAW's way in Pixelmator's look: a swatch, the
//! fill and stroke chips, a row of Appearance, an object's effects or a text style is dragged from
//! its panel and let go on any object of the canvas, chosen or not. A colour let go inside a shape
//! fills it and on its edge (or with ⌥) colours its stroke; on a text it colours its letters (⌥:
//! their stroke); with the Gradient tool, on a stop of the chosen gradient it changes that colour
//! and on its line it adds one. While it's carried, the object under the pointer is outlined and
//! a label says what will change.

use crate::app::App;
use crate::model::*;
use eframe::egui::{self, Color32, Pos2, Rect, Stroke, Vec2};
use kurbo::{Point, Shape as _};

/// What is carried.
#[derive(Clone, Debug)]
pub enum StyleDrop {
    Color(Rgba),
    Fill(Paint),
    Stroke(StrokeStyle),
    /// An object's effects (shadows, glow, outline, blur...) and its fading transparency and
    /// extrusion.
    Effects(Box<(Effects, Option<Fade>, Option<Extrude>)>),
    ParaStyle(String),
    CharStyle(String),
}

/// What a drop changes on the object under it.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Part {
    Fill,
    Stroke,
    Effects,
    Style,
    /// A stop of the chosen gradient (Gradient tool).
    Stop(usize),
    /// A new stop at this place of the gradient's line.
    NewStop(f64),
}

impl StyleDrop {
    /// The colour it carries, if it's one.
    fn color(&self) -> Option<Rgba> {
        match self {
            StyleDrop::Color(c) => Some(*c),
            StyleDrop::Fill(Paint::Solid(c)) => Some(*c),
            _ => None,
        }
    }

    /// Its chip, under the pointer while it's carried.
    fn paint_chip(&self, p: &egui::Painter, r: Rect, dark: bool) {
        match self {
            StyleDrop::Color(c) => crate::theme::paint_chip(p, r, &Paint::Solid(*c), 4.0),
            StyleDrop::Fill(pt) => crate::theme::paint_chip(p, r, pt, 4.0),
            StyleDrop::Stroke(s) => {
                crate::theme::paint_chip(p, r, &s.paint, 4.0);
                let t = (s.width as f32).clamp(1.5, 5.0);
                p.rect_filled(r.shrink(t), 2.0, if dark { Color32::from_gray(38) } else { Color32::from_gray(246) });
            }
            StyleDrop::Effects(_) => {
                p.rect_filled(r, 4.0, if dark { Color32::from_gray(60) } else { Color32::WHITE });
                crate::icons::paint_with(p, p.ctx(), "sparkles", r.shrink(3.0), Color32::from_rgb(0x7B, 0x5C, 0xFF));
            }
            StyleDrop::ParaStyle(_) | StyleDrop::CharStyle(_) => {
                p.rect_filled(r, 4.0, if dark { Color32::from_gray(60) } else { Color32::WHITE });
                p.text(r.center(), egui::Align2::CENTER_CENTER, if matches!(self, StyleDrop::ParaStyle(_)) { "¶" } else { "A" }, egui::FontId::proportional(13.0), Color32::from_rgb(0x7B, 0x5C, 0xFF));
            }
        }
    }
}

/// Makes a widget a source of `d`: dragging it carries `d` (the widget must sense drags).
pub fn source(resp: &egui::Response, d: StyleDrop) {
    if resp.drag_started() {
        egui::DragAndDrop::set_payload(&resp.ctx, d);
    }
}

/// While a look is carried: its chip under the pointer, above everything.
pub fn paint_carried(ctx: &egui::Context) {
    let Some(d) = egui::DragAndDrop::payload::<StyleDrop>(ctx) else { return };
    let (pos, dark) = (ctx.input(|i| i.pointer.hover_pos()), ctx.global_style().visuals.dark_mode);
    let Some(pos) = pos else { return };
    ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
    let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::new("style-drop-chip")));
    let r = Rect::from_min_size(pos + Vec2::new(14.0, 12.0), Vec2::new(30.0, 20.0));
    painter.rect_filled(r.translate(Vec2::new(0.0, 2.0)).expand(1.0), 5.0, Color32::from_black_alpha(60));
    painter.rect_filled(r.expand(1.5), 5.0, Color32::WHITE);
    d.paint_chip(&painter, r, dark);
}

/// The fill and stroke of a text's letters added in Appearance: the topmost fill (or stroke)
/// becomes `a`, or `a` is added.
fn put_letters(n: &mut Node, a: Appearance) {
    let fill = a.is_fill();
    match n.appearance.iter().rposition(|x| x.is_fill() == fill) {
        Some(k) => n.appearance[k] = a,
        None => n.appearance.push(a),
    }
}

impl App {
    /// The object a carried look would change at `pos`, and what of it.
    fn drop_target(&self, pos: Pos2, d: &StyleDrop, alt: bool) -> Option<(u64, Part)> {
        let tab = self.docs.get(self.active)?;
        // On the chosen gradient (Gradient tool): its stops and its line.
        if self.tool() == crate::tools::Tool::Gradient && d.color().is_some() {
            if let Some((id, _, Ok(i))) = self.grad_drop_at(pos) {
                return Some((id, Part::Stop(i)));
            }
            if let Some((id, _, t)) = self.grad_line_at(pos) {
                return Some((id, Part::NewStop(t)));
            }
        }
        let (page, pt) = self.page_point(tab, pos);
        let tol = 4.0 / tab.zoom;
        let id = tab.pages().get(page).and_then(|pg| crate::tools::hit_test(pg, pt, tol, true))?;
        let n = tab.doc.get(id)?;
        let part = match (d, &n.kind) {
            (StyleDrop::Effects(_), _) => Part::Effects,
            (StyleDrop::ParaStyle(_) | StyleDrop::CharStyle(_), Kind::Text(_)) => Part::Style,
            (StyleDrop::Stroke(_), Kind::Shape(_) | Kind::Text(_)) => Part::Stroke,
            (StyleDrop::Color(_) | StyleDrop::Fill(_), Kind::Text(_)) => {
                if alt {
                    Part::Stroke
                } else {
                    Part::Fill
                }
            }
            (StyleDrop::Color(_) | StyleDrop::Fill(_), Kind::Shape(s)) => {
                // Inside the shape: its fill; on its edge (or outside it, on a wide stroke): its
                // stroke.
                let bez = s.geom.to_bez();
                let local = s.xf.a().inverse() * pt;
                let scale = s.xf.a().determinant().abs().sqrt().max(1e-6);
                let edge = (4.0 / tab.zoom / scale).max(s.stroke.width / 2.0);
                let near = bez.segments().any(|seg| kurbo::ParamCurveNearest::nearest(&seg, local, 0.01).distance_sq <= edge * edge);
                let inside = bez.winding(local) != 0;
                if alt || !inside || near || matches!(s.geom, Geom::Connector(_)) {
                    Part::Stroke
                } else {
                    Part::Fill
                }
            }
            _ => return None,
        };
        Some((id, part))
    }

    /// Lets a carried look go on the object under `pos`.
    fn drop_apply(&mut self, pos: Pos2, d: &StyleDrop, alt: bool) {
        let Some((id, part)) = self.drop_target(pos, d, alt) else { return };
        let is_text = matches!(self.docs[self.active].doc.get(id).map(|n| &n.kind), Some(Kind::Text(_)));
        match (part, d) {
            (Part::Stop(i), _) => {
                if let (Some(c), Some((gid, extra, _))) = (d.color(), self.grad_drop_at(pos)) {
                    self.set_grad_stop(gid, extra, i, c);
                }
            }
            (Part::NewStop(_), _) => {
                self.add_grad_stop(pos, d.color());
            }
            (Part::Effects, StyleDrop::Effects(fx)) => {
                let (e, fade, ex) = (fx.0.clone(), fx.1.clone(), fx.2.clone());
                self.edit("Soltar efectos", |t| {
                    if let Some(n) = t.doc.get_mut(id) {
                        n.effects = e;
                        n.vfx.fade = fade;
                        n.vfx.extrude = ex;
                    }
                });
            }
            (Part::Style, StyleDrop::ParaStyle(name)) => self.on_text(id, |app| app.apply_para_style(name)),
            (Part::Style, StyleDrop::CharStyle(name)) => self.on_text(id, |app| app.apply_char_style(name)),
            // A text: its letters' colour, or a fill or stroke over them.
            (Part::Fill, _) if is_text => match d {
                StyleDrop::Fill(p) if d.color().is_none() => {
                    let p = p.clone();
                    self.edit("Soltar relleno", |t| {
                        if let Some(n) = t.doc.get_mut(id) {
                            put_letters(n, Appearance::Fill(p));
                        }
                    });
                }
                _ => {
                    if let Some(c) = d.color() {
                        self.on_text(id, |app| app.format_text("Color de texto", &move |f: &mut CharFmt| f.color = c));
                    }
                }
            },
            (Part::Stroke, _) if is_text => {
                let st = match d {
                    StyleDrop::Stroke(s) => s.clone(),
                    StyleDrop::Fill(p) => StrokeStyle { paint: p.clone(), width: 1.0, ..StrokeStyle::default() },
                    StyleDrop::Color(c) => StrokeStyle { paint: Paint::Solid(*c), width: 1.0, ..StrokeStyle::default() },
                    _ => return,
                };
                self.edit("Soltar trazo", |t| {
                    if let Some(n) = t.doc.get_mut(id) {
                        put_letters(n, Appearance::Stroke(st));
                    }
                });
            }
            (Part::Fill, _) => {
                let p = match d {
                    StyleDrop::Color(c) => Paint::Solid(*c),
                    StyleDrop::Fill(p) => p.clone(),
                    _ => return,
                };
                self.edit("Soltar relleno", |t| {
                    if let Some(Node { kind: Kind::Shape(s), .. }) = t.doc.get_mut(id) {
                        s.fill = p;
                    }
                });
            }
            (Part::Stroke, _) => {
                let d = d.clone();
                self.edit("Soltar trazo", |t| {
                    if let Some(Node { kind: Kind::Shape(s), .. }) = t.doc.get_mut(id) {
                        match d {
                            StyleDrop::Stroke(st) => s.stroke = st,
                            StyleDrop::Color(c) => s.stroke.paint = Paint::Solid(c),
                            StyleDrop::Fill(p) => s.stroke.paint = p,
                            _ => {}
                        }
                        if s.stroke.width <= 0.0 {
                            s.stroke.width = 1.0;
                        }
                    }
                });
            }
            _ => {}
        }
    }

    /// Runs a text command on one text object, chosen or not; the selection stays as it was.
    fn on_text(&mut self, id: u64, f: impl FnOnce(&mut App)) {
        let ai = self.active;
        let (sel, text) = (self.docs[ai].sel.clone(), self.docs[ai].text.take());
        self.docs[ai].sel = vec![id];
        f(self);
        let tab = &mut self.docs[ai];
        tab.sel = sel;
        tab.text = text;
    }

    /// The canvas's side of carrying looks, every frame: the object a look would change is
    /// outlined with what will change, and it changes when the look is let go over it.
    pub(crate) fn canvas_drop(&mut self, ui: &egui::Ui, resp: &egui::Response, painter: &egui::Painter) {
        let ctx = ui.ctx().clone();
        if !egui::DragAndDrop::has_payload_of_type::<StyleDrop>(&ctx) {
            return;
        }
        let (pos, alt) = ctx.input(|i| (i.pointer.hover_pos(), i.modifiers.alt));
        let Some(pos) = pos.filter(|p| self.canvas_rect.contains(*p)) else { return };
        if let Some(d) = resp.dnd_release_payload::<StyleDrop>() {
            self.drop_apply(pos, &d, alt);
            return;
        }
        let Some(d) = resp.dnd_hover_payload::<StyleDrop>() else { return };
        let Some((id, part)) = self.drop_target(pos, &d, alt) else { return };
        let tab = &self.docs[self.active];
        let accent = self.pal.accent;
        let label = match part {
            Part::Fill if matches!(tab.doc.get(id).map(|n| &n.kind), Some(Kind::Text(_))) => "Color de las letras",
            Part::Fill => "Relleno",
            Part::Stroke if matches!(tab.doc.get(id).map(|n| &n.kind), Some(Kind::Text(_))) => "Trazo de las letras",
            Part::Stroke => "Trazo",
            Part::Effects => "Efectos",
            Part::Style => "Estilo",
            Part::Stop(_) => "Color del degradado",
            Part::NewStop(_) => "Añadir color",
        };
        if !matches!(part, Part::Stop(_) | Part::NewStop(_)) {
            if let (Some(n), Some(page)) = (tab.doc.get(id), tab.page_of(id)) {
                let a = crate::canvas::xf_to_screen(tab, self.canvas_rect, page);
                let outline: Option<kurbo::BezPath> = match &n.kind {
                    Kind::Shape(s) => Some(s.xf.a() * s.geom.to_bez()),
                    _ => n.page_bounds().map(|b| b.to_path(0.1)),
                };
                if let Some(b) = outline {
                    for line in crate::canvas::bez_to_screen(a, &b) {
                        painter.add(egui::Shape::line(line.clone(), Stroke::new(4.0, Color32::WHITE)));
                        painter.add(egui::Shape::line(line, Stroke::new(2.0, accent)));
                    }
                }
            }
        }
        let font = egui::FontId::proportional(11.5);
        let galley = painter.layout_no_wrap(label.to_string(), font, Color32::WHITE);
        let r = Rect::from_min_size(pos + Vec2::new(14.0, 36.0), galley.size() + Vec2::new(14.0, 6.0));
        painter.rect_filled(r, 9.0, accent);
        painter.galley(r.min + Vec2::new(7.0, 3.0), galley, Color32::WHITE);
        let _ = Point::ZERO;
    }
}
