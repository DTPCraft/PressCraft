//! Advanced repeat (Matriz de repetición): an object drawn again in live copies — round a centre,
//! in a grid, mirrored across an axis or in a line — as Illustrator's Repeat, Affinity's power
//! duplicate and Inkscape's tiled clones do. It is set up on the Lienzo, with handles on the
//! chosen object, and in the Transformación palette; «Expandir» turns the copies into objects.
//!
//! The copies live in `Node::repeat` (model.rs) and are drawn by `render::render_node`; a click on
//! any copy picks the object (`tools::node_hit`).

use crate::app::App;
use crate::model::*;
use crate::tools::{Drag, Tool};
use eframe::egui::{self, Color32, Pos2, RichText, Stroke};
use kurbo::{Affine, Point, Vec2};
use crate::theme::Tip;

/// The handles of a repeat on the Lienzo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RepeatPart {
    /// Radial: the ring's centre (and so its radius).
    Center,
    /// Radial: on the ring between the first two copies; round the ring, how many copies.
    Count,
    /// Radial: the last copy; round the ring, the angle they spread over.
    Sweep,
    /// Grid: the gaps across and down, and how many columns and rows (the far corner).
    GapX,
    GapY,
    Cells,
    /// Mirror: the axis (moved across) and its end (turns it); with both axes, the level one.
    Axis,
    AxisTurn,
    Axis2,
    /// Linear: the last copy (the step between copies).
    Step,
}

/// The chosen object's repeat, where it is.
pub(crate) struct RepeatOn {
    pub node: u64,
    pub page: usize,
    /// The object's own box on the page (what the copies are laid out from).
    pub b: kurbo::Rect,
    pub rep: Repeat,
}

/// The kinds, as the palette and the menus name them.
pub const KINDS: [(RepeatKind, &str); 4] = [(RepeatKind::Radial, "Radial"), (RepeatKind::Grid, "Cuadrícula"), (RepeatKind::Mirror, "Simetría"), (RepeatKind::Linear, "Lineal")];

/// Mirror: the axis' normal (the side the reflection goes to) and the box's half reach along it.
fn mirror_frame(r: &Repeat, b: kurbo::Rect) -> (Vec2, f64) {
    let a = r.axis_angle.to_radians();
    let n = Vec2::new(a.sin(), a.cos());
    (n, n.x.abs() * b.width() / 2.0 + n.y.abs() * b.height() / 2.0)
}

/// Where a mirror's axis crosses the line from the box's centre along its normal.
pub fn axis_point(r: &Repeat, b: kurbo::Rect) -> Point {
    let (n, half) = mirror_frame(r, b);
    b.center() + n * (half + r.axis_offset)
}

/// The copies' layout handles, on the page.
fn handle_points(r: &Repeat, b: kurbo::Rect, zoom: f64) -> Vec<(RepeatPart, Point)> {
    let c0 = b.center();
    match r.kind {
        RepeatKind::Radial => {
            let c = c0 + Vec2::new(r.center[0], r.center[1]);
            let n = r.count.clamp(1, 360) as f64;
            let full = r.sweep.abs() >= 359.99;
            let step = r.sweep / if full { n } else { (n - 1.0).max(1.0) };
            let at = |deg: f64| c + (Affine::rotate(deg.to_radians()) * (c0 - c).to_point()).to_vec2();
            let mut v = vec![(RepeatPart::Center, c), (RepeatPart::Count, at(step / 2.0))];
            if !full {
                v.push((RepeatPart::Sweep, at(r.sweep)));
            }
            v
        }
        RepeatKind::Grid => {
            let (cw, ch) = (b.width() + r.gap[0], b.height() + r.gap[1]);
            let far = Point::new(b.x0 + r.cols.max(1) as f64 * cw - r.gap[0], b.y0 + r.rows.max(1) as f64 * ch - r.gap[1]);
            // The gap handles sit a quarter along the box's sides, clear of the selection's own
            // handles at their middles.
            vec![(RepeatPart::GapX, Point::new(b.x1 + r.gap[0] / 2.0, b.y0 + b.height() * 0.25)), (RepeatPart::GapY, Point::new(b.x0 + b.width() * 0.25, b.y1 + r.gap[1] / 2.0)), (RepeatPart::Cells, far)]
        }
        RepeatKind::Mirror if r.both => {
            let (pv, _) = crate::model::axis_of(b, 90.0, r.axis_offset);
            let (ph, _) = crate::model::axis_of(b, 0.0, r.offset2);
            vec![(RepeatPart::Axis, pv), (RepeatPart::Axis2, ph)]
        }
        RepeatKind::Mirror => {
            let p = axis_point(r, b);
            let a = r.axis_angle.to_radians();
            let d = Vec2::new(a.cos(), -a.sin());
            let reach = (b.width().max(b.height()) * 0.7).max(48.0 / zoom);
            vec![(RepeatPart::Axis, p), (RepeatPart::AxisTurn, p + d * reach)]
        }
        RepeatKind::Linear => {
            let n = r.count.max(1) as f64 - 1.0;
            vec![(RepeatPart::Step, c0 + Vec2::new(r.step[0] * n, r.step[1] * n))]
        }
    }
}

/// The repeat after one of its handles is dragged to `p` (page points); `fine` (⇧) snaps angles
/// to 15° and keeps the ring's centre straight under or beside the object.
pub fn drag_part(orig: &Repeat, part: RepeatPart, b: kurbo::Rect, p: Point, fine: bool) -> Repeat {
    let mut r = orig.clone();
    let c0 = b.center();
    let deg_of = |v: Vec2| v.y.atan2(v.x).to_degrees();
    match part {
        RepeatPart::Center => {
            let mut v = p - c0;
            if fine {
                if v.x.abs() < v.y.abs() {
                    v.x = 0.0;
                } else {
                    v.y = 0.0;
                }
            }
            if v.hypot() < 1.0 {
                v = Vec2::new(0.0, 1.0);
            }
            r.center = [v.x, v.y];
        }
        RepeatPart::Count | RepeatPart::Sweep => {
            let c = c0 + Vec2::new(r.center[0], r.center[1]);
            // The angle round the ring from the object (0..360, the way the copies go).
            let mut a = (deg_of(p - c) - deg_of(c0 - c)).rem_euclid(360.0);
            if fine {
                a = (a / 15.0).round() * 15.0;
            }
            if part == RepeatPart::Count {
                let step = (2.0 * a).clamp(2.0, 359.0);
                let full = r.sweep.abs() >= 359.99;
                let n = (r.sweep.abs() / step).round();
                r.count = if full { n.clamp(2.0, 72.0) as u32 } else { (n + 1.0).clamp(2.0, 72.0) as u32 };
            } else {
                r.sweep = if a > 355.0 || a < 1.0 { 360.0 } else { a.max(5.0) };
            }
        }
        RepeatPart::GapX => r.gap[0] = ((p.x - b.x1) * 2.0).max(-b.width() * 0.9).round(),
        RepeatPart::GapY => r.gap[1] = ((p.y - b.y1) * 2.0).max(-b.height() * 0.9).round(),
        RepeatPart::Cells => {
            let (cw, ch) = ((b.width() + r.gap[0]).max(1.0), (b.height() + r.gap[1]).max(1.0));
            r.cols = ((p.x - b.x0 + r.gap[0]) / cw).round().clamp(1.0, 50.0) as u32;
            r.rows = ((p.y - b.y0 + r.gap[1]) / ch).round().clamp(1.0, 50.0) as u32;
        }
        RepeatPart::Axis if r.both => r.axis_offset = (p.x - b.x1).round(),
        RepeatPart::Axis2 => r.offset2 = (p.y - b.y1).round(),
        RepeatPart::Axis => {
            let (n, half) = mirror_frame(&r, b);
            r.axis_offset = ((p - c0).dot(n) - half).round();
        }
        RepeatPart::AxisTurn => {
            // The axis turns round where it crosses now.
            let pivot = axis_point(orig, b);
            let mut a = -deg_of(p - pivot);
            if fine {
                a = (a / 15.0).round() * 15.0;
            }
            r.axis_angle = a.rem_euclid(360.0);
            let (n, half) = mirror_frame(&r, b);
            r.axis_offset = (pivot - c0).dot(n) - half;
        }
        RepeatPart::Step => {
            let n = (r.count.max(2) - 1) as f64;
            let mut v = (p - c0) / n;
            if fine {
                if v.x.abs() < v.y.abs() {
                    v.x = 0.0;
                } else {
                    v.y = 0.0;
                }
            }
            r.step = [v.x.round(), v.y.round()];
        }
    }
    r
}

/// The objects a repeat expands into: each copy, a node of its own (fresh ids from `next`), the
/// object first.
pub fn expand(n: &Node, next: &mut u64) -> Vec<Node> {
    let Some(copies) = n.repeat_instances() else { return vec![n.clone()] };
    copies
        .iter()
        .enumerate()
        .map(|(i, (t, op))| {
            let mut c = n.clone();
            c.repeat = None;
            c.transform_by(*t);
            c.opacity = (c.opacity * op).clamp(0.0, 1.0);
            if i > 0 {
                c.reassign_ids(next);
                c.name = format!("{} {}", n.name, i + 1);
            }
            c
        })
        .collect()
}

impl App {
    /// The chosen object's repeat, with the selection tool and one object chosen.
    pub(crate) fn repeat_on(&self) -> Option<RepeatOn> {
        if self.tool() != Tool::Move {
            return None;
        }
        let tab = self.tab()?;
        if tab.sel.len() != 1 {
            return None;
        }
        let id = tab.sel[0];
        let n = tab.doc.get(id)?;
        let rep = n.repeat.clone()?;
        Some(RepeatOn { node: id, page: tab.page_of(id)?, b: n.repeat_box()?, rep })
    }

    fn repeat_screen_points(&self, on: &RepeatOn) -> Vec<(RepeatPart, Pos2)> {
        let Some(tab) = self.tab() else { return vec![] };
        let sc = |p: Point| crate::canvas::page_to_screen(tab, self.canvas_rect, on.page, p);
        handle_points(&on.rep, on.b, tab.zoom).into_iter().map(|(k, p)| (k, sc(p))).collect()
    }

    /// Draws the chosen object's copies' outlines and the repeat's handles (Illustrator's repeat
    /// widgets, drawn Pixelmator's way: white knobs ringed in the accent colour).
    pub(crate) fn paint_repeat_widgets(&self, painter: &egui::Painter, hover: Option<Pos2>) {
        if !matches!(self.drag, Drag::None | Drag::Repeat { .. }) {
            return;
        }
        let Some(on) = self.repeat_on() else { return };
        let Some(tab) = self.tab() else { return };
        let sc = |p: Point| crate::canvas::page_to_screen(tab, self.canvas_rect, on.page, p);
        let accent = self.pal.accent;
        let dark = Color32::from_rgb(0x1D, 0x1D, 0x1F);
        let soft = Stroke::new(1.0, accent.gamma_multiply(0.55));
        // Every copy's box, faint (the object's own has the selection's).
        for (i, (t, _)) in on.rep.instances(on.b).iter().enumerate().skip(1) {
            let q = [Point::new(on.b.x0, on.b.y0), Point::new(on.b.x1, on.b.y0), Point::new(on.b.x1, on.b.y1), Point::new(on.b.x0, on.b.y1)].map(|p| sc(*t * p));
            let mut pts = q.to_vec();
            pts.push(q[0]);
            painter.add(egui::Shape::dashed_line(&pts, soft, 4.0, 3.0));
            if i > 400 {
                break;
            }
        }
        let c0 = sc(on.b.center());
        let pts = self.repeat_screen_points(&on);
        match on.rep.kind {
            RepeatKind::Radial => {
                let c = pts[0].1;
                let r = c.distance(c0);
                painter.circle_stroke(c, r, Stroke::new(1.0, accent.gamma_multiply(0.8)));
                painter.line_segment([c, c0], soft);
            }
            RepeatKind::Mirror if on.rep.both => {
                // The upright axis through the first handle, the level one through the second.
                let reach = 260.0;
                let (v, h) = (pts[0].1, pts[1].1);
                painter.add(egui::Shape::dashed_line(&[v - egui::vec2(0.0, reach), v + egui::vec2(0.0, reach)], Stroke::new(1.5, accent), 7.0, 4.0));
                painter.add(egui::Shape::dashed_line(&[h - egui::vec2(reach, 0.0), h + egui::vec2(reach, 0.0)], Stroke::new(1.5, accent), 7.0, 4.0));
            }
            RepeatKind::Mirror => {
                let (a, b) = (pts[0].1, pts[1].1);
                let d = (b - a).normalized();
                let far = (b - a).length() * 1.6;
                painter.add(egui::Shape::dashed_line(&[a - d * far, a + d * far], Stroke::new(1.5, accent), 7.0, 4.0));
            }
            RepeatKind::Linear => {
                painter.add(egui::Shape::dashed_line(&[c0, pts[0].1], Stroke::new(1.0, accent.gamma_multiply(0.8)), 5.0, 4.0));
            }
            RepeatKind::Grid => {}
        }
        let hot = hover.and_then(|h| pts.iter().find(|(_, p)| p.distance(h) <= 9.0).map(|(k, _)| *k));
        for (part, p) in &pts {
            let on_it = hot == Some(*part) || matches!(self.drag, Drag::Repeat { part: dp, .. } if dp == *part);
            let r = if on_it { 6.5 } else { 5.5 };
            match part {
                RepeatPart::Center | RepeatPart::Axis | RepeatPart::Axis2 => {
                    painter.circle_filled(*p, r, Color32::WHITE);
                    painter.circle_stroke(*p, r, Stroke::new(1.5, accent));
                    painter.line_segment([*p - egui::vec2(3.0, 0.0), *p + egui::vec2(3.0, 0.0)], Stroke::new(1.2, accent));
                    painter.line_segment([*p - egui::vec2(0.0, 3.0), *p + egui::vec2(0.0, 3.0)], Stroke::new(1.2, accent));
                }
                RepeatPart::Count => {
                    // A pill with the number of copies.
                    let label = on.rep.count.to_string();
                    let galley = painter.layout_no_wrap(label, egui::FontId::proportional(11.0), Color32::WHITE);
                    let w = galley.size().x.max(10.0) + 10.0;
                    let rect = egui::Rect::from_center_size(*p, egui::vec2(w, 17.0));
                    painter.rect_filled(rect, 8.5, accent);
                    painter.rect_stroke(rect, 8.5, Stroke::new(1.5, Color32::WHITE), egui::StrokeKind::Outside);
                    painter.galley(rect.center() - galley.size() / 2.0, galley, Color32::WHITE);
                }
                RepeatPart::Sweep | RepeatPart::AxisTurn => {
                    painter.circle_filled(*p, r, accent);
                    painter.circle_stroke(*p, r, Stroke::new(1.5, Color32::WHITE));
                }
                RepeatPart::GapX | RepeatPart::GapY => {
                    let size = if *part == RepeatPart::GapX { egui::vec2(5.0, 16.0) } else { egui::vec2(16.0, 5.0) } * if on_it { 1.15 } else { 1.0 };
                    let rect = egui::Rect::from_center_size(*p, size);
                    painter.rect_filled(rect, 2.5, Color32::WHITE);
                    painter.rect_stroke(rect, 2.5, Stroke::new(1.5, accent), egui::StrokeKind::Inside);
                }
                RepeatPart::Cells | RepeatPart::Step => {
                    let rect = egui::Rect::from_center_size(*p, egui::vec2(r * 1.8, r * 1.8));
                    painter.rect_filled(rect, 2.0, Color32::WHITE);
                    painter.rect_stroke(rect, 2.0, Stroke::new(1.5, accent), egui::StrokeKind::Inside);
                }
            }
        }
        let tip_of = |k: RepeatPart| match k {
            RepeatPart::Center => format!("Centro · radio {:.0} pt", on.rep.radius()),
            RepeatPart::Count => format!("{} copias: gira para cambiarlas", on.rep.count),
            RepeatPart::Sweep => format!("Ángulo {:.0}°", on.rep.sweep),
            RepeatPart::GapX => format!("Separación horizontal {:.0} pt", on.rep.gap[0]),
            RepeatPart::GapY => format!("Separación vertical {:.0} pt", on.rep.gap[1]),
            RepeatPart::Cells => format!("{} × {} copias", on.rep.cols, on.rep.rows),
            RepeatPart::Axis => "Mover el eje de simetría".to_string(),
            RepeatPart::Axis2 => format!("Eje horizontal · {:.0} pt", on.rep.offset2),
            RepeatPart::AxisTurn => format!("Girar el eje · {:.0}°", on.rep.axis_angle),
            RepeatPart::Step => format!("Paso {:.0}, {:.0} pt", on.rep.step[0], on.rep.step[1]),
        };
        let shown = match &self.drag {
            Drag::Repeat { part, .. } => Some(*part),
            _ => hot,
        };
        if let Some(k) = shown {
            if let Some((_, p)) = pts.iter().find(|(q, _)| *q == k) {
                let text = tip_of(k);
                let galley = painter.layout_no_wrap(text, egui::FontId::proportional(11.0), Color32::WHITE);
                let rect = egui::Rect::from_min_size(*p + egui::vec2(12.0, -26.0), galley.size() + egui::vec2(12.0, 6.0));
                painter.rect_filled(rect, 6.0, dark.gamma_multiply(0.92));
                painter.galley(rect.min + egui::vec2(6.0, 3.0), galley, Color32::WHITE);
            }
        }
    }

    /// A press on one of the repeat's handles starts dragging it.
    pub(crate) fn press_repeat_handle(&mut self, pos: Pos2) -> bool {
        let Some(on) = self.repeat_on() else { return false };
        let pts = self.repeat_screen_points(&on);
        let Some((part, _)) = pts.iter().find(|(_, p)| p.distance(pos) <= 9.0).copied() else { return false };
        if let Some(t) = self.tab_mut() {
            t.snapshot("Matriz de repetición");
        }
        self.drag = Drag::Repeat { node: on.node, part, page: on.page, b: on.b, orig: on.rep };
        true
    }

    /// Dragging a handle of the repeat.
    pub(crate) fn drag_repeat(&mut self, node: u64, part: RepeatPart, page: usize, b: kurbo::Rect, orig: &Repeat, pos: Pos2, mods: egui::Modifiers) {
        let raw = self.to_page(page, pos);
        // The reference handles (the ring's centre, the mirror's axis, the line's last copy, the
        // grid's gaps and far corner) snap to guides, objects and their nodes (⌘ lets go).
        let p = match part {
            RepeatPart::Count | RepeatPart::Sweep => raw,
            _ => self.snapped_to_refs(page, raw, &[], mods),
        };
        let r = drag_part(orig, part, b, p, mods.shift);
        if let Some(t) = self.tab_mut() {
            if let Some(n) = t.doc.get_mut(node) {
                n.repeat = Some(r);
            }
            t.touch();
        }
    }

    /// Gives the chosen objects a repeat of `kind` (None: takes theirs away).
    pub(crate) fn set_repeat(&mut self, kind: Option<RepeatKind>) {
        let ids = self.tab().map(|t| t.sel.clone()).unwrap_or_default();
        if ids.is_empty() {
            return;
        }
        let label = if kind.is_some() { "Matriz de repetición" } else { "Quitar la repetición" };
        self.edit(label, |t| {
            for id in &ids {
                if let Some(n) = t.doc.get_mut(*id) {
                    n.repeat = match (kind, n.repeat.take()) {
                        (None, _) => None,
                        (Some(k), Some(mut r)) => {
                            r.kind = k;
                            Some(r)
                        }
                        (Some(k), None) => n.repeat_box().map(|b| Repeat::new(k, b)),
                    };
                }
            }
        });
        if kind.is_some() {
            // The handles show with the selection tool.
            self.set_tool(Tool::Move);
            self.hint = "Arrastra los controles de la repetición en el Lienzo; Transformación ▸ Matriz de repetición tiene el resto.".into();
        }
    }

    /// Turns the chosen objects' repeats into objects: each a group of its copies.
    pub(crate) fn expand_repeat(&mut self) {
        let ids: Vec<u64> = self.tab().map(|t| t.sel.iter().copied().filter(|id| t.doc.get(*id).is_some_and(|n| n.repeat.is_some())).collect()).unwrap_or_default();
        if ids.is_empty() {
            return;
        }
        let mut groups = vec![];
        self.edit("Expandir la repetición", |t| {
            for id in &ids {
                let Some(n) = t.doc.get(*id).cloned() else { continue };
                let mut next = t.doc.next_id;
                let copies = expand(&n, &mut next);
                let gid = next;
                next += 1;
                t.doc.next_id = next;
                let mut g = Node::new(gid, &format!("Repetición de {}", n.name), Kind::Group);
                g.children = copies;
                crate::tools::replace_node(&mut t.doc, *id, g);
                groups.push(gid);
            }
            t.sel = groups.clone();
            t.touch();
        });
    }

    /// Transformación ▸ Matriz de repetición: the kind and every setting of the chosen objects'
    /// repeat, «Expandir» and «Quitar».
    pub(crate) fn repeat_section(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal;
        let Some(tab) = self.tab() else { return };
        let Some(first) = tab.first_selected() else { return };
        let had = first.repeat.clone();
        let b = first.repeat_box();
        // The kind, from a list: none (the default) or one of four (Illustrator's Radial, Grid and
        // Mirror; Affinity's linear power duplicate); each shows its own settings.
        let mut k: u8 = match had.as_ref().map(|r| r.kind) {
            None => 0,
            Some(RepeatKind::Radial) => 1,
            Some(RepeatKind::Grid) => 2,
            Some(RepeatKind::Mirror) => 3,
            Some(RepeatKind::Linear) => 4,
        };
        let k0 = k;
        let names = ["Ninguna", "Radial", "Cuadrícula", "Simetría", "Lineal"];
        ui.horizontal(|ui| {
            ui.label(RichText::new("Tipo").size(12.0));
            crate::theme::combo("repeat-kind").width((ui.available_width() - 4.0).max(110.0)).selected_text(names[(k as usize).min(4)]).show_ui(ui, |ui| {
                for (i, n) in names.iter().enumerate() {
                    ui.selectable_value(&mut k, i as u8, *n);
                }
            });
        });
        if k != k0 {
            self.set_repeat(match k {
                1 => Some(RepeatKind::Radial),
                2 => Some(RepeatKind::Grid),
                3 => Some(RepeatKind::Mirror),
                4 => Some(RepeatKind::Linear),
                _ => None,
            });
            return;
        }
        let Some(mut r) = had.clone() else {
            crate::theme::note(ui, "Repite el objeto en copias vivas: alrededor de un centro, en filas y columnas, reflejado o en línea. Sus controles aparecen en el Lienzo.");
            return;
        };
        let u = " pt";
        let row = |ui: &mut egui::Ui, label: &str, add: &mut dyn FnMut(&mut egui::Ui) -> bool| -> bool {
            let mut ch = false;
            ui.horizontal(|ui| {
                ui.allocate_ui_with_layout(egui::vec2(96.0, 20.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.set_min_width(96.0);
                    ui.add(egui::Label::new(RichText::new(label).size(12.0)).truncate());
                });
                ch = add(ui);
            });
            ch
        };
        let mut changed = false;
        match r.kind {
            RepeatKind::Radial => {
                changed |= row(ui, "Copias", &mut |ui| crate::theme::num_field!(ui, &mut r.count, 2..=72, ui.add(crate::units::Num::new(&mut r.count).range(2..=72).speed(0.1))).changed());
                let mut radius = r.radius();
                if row(ui, "Radio", &mut |ui| crate::theme::num_field!(ui, &mut radius, 1.0..=5000.0, ui.add(crate::units::Num::new(&mut radius).range(1.0..=5000.0).speed(0.5).max_decimals(1).suffix(u))).changed()) {
                    let len = r.radius().max(1e-9);
                    r.center = [r.center[0] / len * radius, r.center[1] / len * radius];
                    changed = true;
                }
                changed |= row(ui, "Ángulo", &mut |ui| crate::theme::num_field!(ui, &mut r.sweep, 5.0..=360.0, ui.add(crate::units::Num::new(&mut r.sweep).range(5.0..=360.0).speed(0.5).max_decimals(1).suffix("°"))).changed());
                changed |= row(ui, "Escala por copia", &mut |ui| crate::theme::num_field!(ui, &mut r.scale, 5.0..=400.0, ui.add(crate::units::Num::new(&mut r.scale).range(5.0..=400.0).speed(0.5).max_decimals(1).suffix(" %"))).changed());
                changed |= crate::theme::checkbox(ui, &mut r.rotate, "Girar las copias con el círculo").changed();
            }
            RepeatKind::Grid => {
                changed |= row(ui, "Columnas", &mut |ui| crate::theme::num_field!(ui, &mut r.cols, 1..=50, ui.add(crate::units::Num::new(&mut r.cols).range(1..=50).speed(0.1))).changed());
                changed |= row(ui, "Filas", &mut |ui| crate::theme::num_field!(ui, &mut r.rows, 1..=50, ui.add(crate::units::Num::new(&mut r.rows).range(1..=50).speed(0.1))).changed());
                changed |= row(ui, "Separación", &mut |ui| {
                    let a = crate::theme::num_field!(ui, &mut r.gap[0], -500.0..=2000.0, ui.add(crate::units::Num::new(&mut r.gap[0]).range(-500.0..=2000.0).speed(0.5).max_decimals(1).prefix("X ").suffix(u))).changed();
                    let c = crate::theme::num_field!(ui, &mut r.gap[1], -500.0..=2000.0, ui.add(crate::units::Num::new(&mut r.gap[1]).range(-500.0..=2000.0).speed(0.5).max_decimals(1).prefix("Y ").suffix(u))).changed();
                    a || c
                });
                let mut shift = r.shift * 100.0;
                if row(ui, "Desplazar filas", &mut |ui| crate::theme::num_field!(ui, &mut shift, -100.0..=100.0, ui.add(crate::units::Num::new(&mut shift).range(-100.0..=100.0).speed(0.5).max_decimals(0).suffix(" %"))).changed()) {
                    r.shift = shift / 100.0;
                    changed = true;
                }
                changed |= row(ui, "Escala por copia", &mut |ui| crate::theme::num_field!(ui, &mut r.scale, 5.0..=400.0, ui.add(crate::units::Num::new(&mut r.scale).range(5.0..=400.0).speed(0.5).max_decimals(1).suffix(" %"))).changed());
                changed |= crate::theme::checkbox(ui, &mut r.flip_cols, "Reflejar las columnas alternas").changed();
                changed |= crate::theme::checkbox(ui, &mut r.flip_rows, "Reflejar las filas alternas").changed();
            }
            RepeatKind::Mirror => {
                // Upright axis, level axis, both (four copies) or any angle.
                let level = r.axis_angle.rem_euclid(180.0) < 0.01 || r.axis_angle.rem_euclid(180.0) > 179.99;
                let upright = (r.axis_angle.rem_euclid(180.0) - 90.0).abs() < 0.01;
                let mut mode: u8 = if r.both { 2 } else if upright { 0 } else if level { 1 } else { 3 };
                let was = mode;
                crate::theme::segmented(ui, &pal, &mut mode, &[(0, "Vertical"), (1, "Horizontal"), (2, "Ambos"), (3, "Ángulo")], ui.available_width());
                if mode != was {
                    match mode {
                        0 => {
                            r.both = false;
                            r.axis_angle = 90.0;
                        }
                        1 => {
                            r.both = false;
                            r.axis_angle = 0.0;
                        }
                        2 => r.both = true,
                        _ => {
                            r.both = false;
                            if upright || level {
                                r.axis_angle = 45.0;
                            }
                        }
                    }
                    changed = true;
                }
                if mode == 3 {
                    changed |= row(ui, "Ángulo del eje", &mut |ui| crate::theme::num_field!(ui, &mut r.axis_angle, 0.0..=360.0, ui.add(crate::units::Num::new(&mut r.axis_angle).range(0.0..=360.0).speed(0.5).max_decimals(1).suffix("°"))).changed());
                }
                if mode == 2 {
                    changed |= row(ui, "Separación vertical", &mut |ui| crate::theme::num_field!(ui, &mut r.axis_offset, -2000.0..=2000.0, ui.add(crate::units::Num::new(&mut r.axis_offset).range(-2000.0..=2000.0).speed(0.5).max_decimals(1).suffix(u))).changed());
                    changed |= row(ui, "Separación horizontal", &mut |ui| crate::theme::num_field!(ui, &mut r.offset2, -2000.0..=2000.0, ui.add(crate::units::Num::new(&mut r.offset2).range(-2000.0..=2000.0).speed(0.5).max_decimals(1).suffix(u))).changed());
                } else {
                    changed |= row(ui, "Separación", &mut |ui| crate::theme::num_field!(ui, &mut r.axis_offset, -2000.0..=2000.0, ui.add(crate::units::Num::new(&mut r.axis_offset).range(-2000.0..=2000.0).speed(0.5).max_decimals(1).suffix(u))).changed());
                }
                changed |= row(ui, "Escala del reflejo", &mut |ui| crate::theme::num_field!(ui, &mut r.scale, 5.0..=400.0, ui.add(crate::units::Num::new(&mut r.scale).range(5.0..=400.0).speed(0.5).max_decimals(1).suffix(" %"))).changed());
            }
            RepeatKind::Linear => {
                changed |= row(ui, "Copias", &mut |ui| crate::theme::num_field!(ui, &mut r.count, 2..=200, ui.add(crate::units::Num::new(&mut r.count).range(2..=200).speed(0.1))).changed());
                changed |= row(ui, "Paso", &mut |ui| {
                    let a = crate::theme::num_field!(ui, &mut r.step[0], ui.add(crate::units::Num::new(&mut r.step[0]).speed(0.5).max_decimals(1).prefix("X ").suffix(u))).changed();
                    let c = crate::theme::num_field!(ui, &mut r.step[1], ui.add(crate::units::Num::new(&mut r.step[1]).speed(0.5).max_decimals(1).prefix("Y ").suffix(u))).changed();
                    a || c
                });
                changed |= row(ui, "Giro por copia", &mut |ui| crate::theme::num_field!(ui, &mut r.turn, -360.0..=360.0, ui.add(crate::units::Num::new(&mut r.turn).range(-360.0..=360.0).speed(0.5).max_decimals(1).suffix("°"))).changed());
                changed |= row(ui, "Escala por copia", &mut |ui| crate::theme::num_field!(ui, &mut r.scale, 5.0..=400.0, ui.add(crate::units::Num::new(&mut r.scale).range(5.0..=400.0).speed(0.5).max_decimals(1).suffix(" %"))).changed());
                let mut fade = r.fade * 100.0;
                if row(ui, "Desvanecer", &mut |ui| crate::theme::num_field!(ui, &mut fade, 0.0..=100.0, ui.add(crate::units::Num::new(&mut fade).range(0.0..=100.0).speed(0.5).max_decimals(0).suffix(" %"))).changed()) {
                    r.fade = fade / 100.0;
                    changed = true;
                }
            }
        }
        if changed {
            let ids = self.tab().map(|t| t.sel.clone()).unwrap_or_default();
            let r2 = r.clone();
            self.live_edit("Matriz de repetición", |t| {
                for id in &ids {
                    if let Some(n) = t.doc.get_mut(*id) {
                        if n.repeat.is_some() {
                            n.repeat = Some(r2.clone());
                        }
                    }
                }
            });
        }
        let copies = had.as_ref().zip(b).map(|(r, b)| r.instances(b).len()).unwrap_or(0);
        // An embroidered object: what its copies cost to sew, before they're expanded.
        let sewn = self.tab().and_then(|t| t.first_selected().filter(|n| n.stitch.is_some()).map(|n| crate::stitch::cached_blocks(n, &t.doc, &t.layouts).iter().map(|b| b.stitches()).sum::<usize>()));
        if let Some(each) = sewn {
            ui.label(RichText::new(format!("Bordado: {} puntadas en total ({} por copia, {copies} copias)", each * copies.max(1), each)).size(11.0).color(pal.muted));
        }
        ui.horizontal(|ui| {
            if ui.button("Expandir").tip(format!("Convierte las {copies} copias en objetos, en un grupo")).clicked() {
                self.expand_repeat();
            }
            if ui.button("Quitar").tip("Deja solo el objeto").clicked() {
                self.set_repeat(None);
            }
        });
        crate::theme::note(ui, "En el Lienzo, arrastra los controles de la repetición (⇧ ajusta a 15° o a la vertical); un clic en cualquier copia elige el objeto.");
    }

    /// PRESSCRAFT_TEST=repeat: an empty page with a radial flower, a grid of tiles, a mirrored
    /// shape and a fading line of copies; the flower chosen, its handles showing.
    pub(crate) fn test_repeat(&mut self) {
        self.set_persona(crate::app::Persona::Vector);
        self.set_tool(Tool::Move);
        let Some(tab) = self.tab_mut() else { return };
        let page = tab.page;
        if let Some(pg) = tab.pages_mut().get_mut(page) {
            for l in &mut pg.layers {
                l.children.clear();
            }
        }
        let shape = |tab: &mut crate::app::DocTab, name: &str, geom: Geom, x: f64, y: f64, c: u32| {
            let id = tab.doc.new_id();
            let n = Node::new(id, name, Kind::Shape(ShapeData { geom, fill: Paint::Solid(Rgba::hex(c)), stroke: StrokeStyle::solid(Rgba::hex(0x1D1D1F), 1.0), xf: Xf::translate(x, y), frame: false }));
            tab.insert(page, n);
            id
        };
        let petal = shape(tab, "Pétalo", Geom::Ellipse { w: 34.0, h: 70.0 }, 163.0, 40.0, 0xFF6B6B);
        let tile = shape(tab, "Baldosa", Geom::Polygon { w: 40.0, h: 40.0, sides: 6, star: false, inner: 0.5, round: 0.0, twist: 0.0 }, 300.0, 50.0, 0x4D96FF);
        let wing = shape(tab, "Ala", Geom::Polygon { w: 90.0, h: 70.0, sides: 3, star: false, inner: 0.5, round: 0.2, twist: 0.0 }, 70.0, 330.0, 0x6BCB77);
        let dot = shape(tab, "Paso", Geom::Rect { w: 40.0, h: 40.0, r: 8.0, rc: None, ck: None }, 300.0, 330.0, 0xFFB000);
        let set = |tab: &mut crate::app::DocTab, id: u64, f: &dyn Fn(&mut Repeat)| {
            if let Some(n) = tab.doc.get_mut(id) {
                let mut r = Repeat::new(RepeatKind::Radial, n.repeat_box().unwrap_or_default());
                f(&mut r);
                n.repeat = Some(r);
            }
        };
        set(tab, petal, &|r| {
            r.count = 10;
            r.center = [0.0, 100.0];
        });
        set(tab, tile, &|r| {
            r.kind = RepeatKind::Grid;
            r.cols = 4;
            r.rows = 3;
            r.gap = [6.0, 4.0];
            r.shift = 0.5;
        });
        set(tab, wing, &|r| {
            r.kind = RepeatKind::Mirror;
            r.axis_offset = 10.0;
        });
        set(tab, dot, &|r| {
            r.kind = RepeatKind::Linear;
            r.count = 6;
            r.step = [36.0, 18.0];
            r.turn = 15.0;
            r.scale = 92.0;
            r.fade = 0.7;
        });
        tab.sel = vec![petal];
        tab.touch();
        self.open_palette(crate::studio::P_TRANSFORM);
    }
}
