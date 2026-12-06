//! Silueta (CorelDRAW's and TraceDraw's Contour): the object's outline repeated in steps outward,
//! inward or to its middle, a live effect drawn with the object (outside steps behind it, inside
//! ones over it) and coloured from the object's fill and outline to the last step's. The tool drags
//! from an object's edge outward or inward; its options set the steps, the offset, the corners and
//! the last step's colours.

use crate::app::App;
use crate::model::*;
use crate::theme::{num_field, section, segmented};
use eframe::egui::{self, RichText};
use kurbo::{Affine, BezPath, Point, Shape as _};
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::sync::{Arc, Mutex};

/// Offsets already worked out, by outline and settings (an effect is drawn every time the Lienzo
/// is, so they're kept).
static CACHE: Mutex<Option<HashMap<u64, Arc<Vec<BezPath>>>>> = Mutex::new(None);

fn key(local: &BezPath, c: &Contour) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for el in local.elements() {
        for p in [el.end_point()].into_iter().flatten() {
            p.x.to_bits().hash(&mut h);
            p.y.to_bits().hash(&mut h);
        }
        std::mem::discriminant(el).hash(&mut h);
    }
    (c.dir, c.steps, c.offset.to_bits(), c.corners).hash(&mut h);
    h.finish()
}

/// The outline moved out (or in) by `d`, its corners as asked.
fn offset(local: &BezPath, d: f64, corners: u8, outward: bool) -> Option<BezPath> {
    let sp = crate::render::to_skia_path(local)?;
    let st = tiny_skia::Stroke {
        width: (2.0 * d) as f32,
        line_join: match corners {
            0 => tiny_skia::LineJoin::Miter,
            1 => tiny_skia::LineJoin::Round,
            _ => tiny_skia::LineJoin::Bevel,
        },
        miter_limit: 8.0,
        ..Default::default()
    };
    let band = crate::strokes::skia_to_bez(&sp.stroke(&st, 4.0)?);
    let op = if outward { crate::booleans::BoolOp::Add } else { crate::booleans::BoolOp::Subtract };
    crate::booleans::run(op, &[crate::booleans::flatten(local), crate::booleans::flatten(&band)]).into_iter().find(|p| !p.elements().is_empty())
}

/// The contour's steps (the object's own units), nearest the object first.
pub fn steps(local: &BezPath, c: &Contour) -> Arc<Vec<BezPath>> {
    let k = key(local, c);
    if let Some(hit) = CACHE.lock().ok().and_then(|g| g.as_ref().and_then(|m| m.get(&k).cloned())) {
        return hit;
    }
    let d = c.offset.max(0.05);
    let n = if c.dir == 2 { 200 } else { c.steps.clamp(1, 200) as usize };
    let mut out = vec![];
    for i in 1..=n {
        match offset(local, d * i as f64, c.corners, c.dir == 0) {
            Some(p) => out.push(p),
            None => break,
        }
    }
    let out = Arc::new(out);
    if let Ok(mut g) = CACHE.lock() {
        let m = g.get_or_insert_with(HashMap::new);
        if m.len() > 400 {
            m.clear();
        }
        m.insert(k, out.clone());
    }
    out
}

/// Each step's fill and outline colours, from the object's to the last step's.
pub fn step_colours(s: &ShapeData, c: &Contour, n: usize) -> Vec<(Option<Rgba>, Option<Rgba>)> {
    let f0 = s.fill.main_color();
    let s0 = s.stroke.visible().then(|| s.stroke.paint.main_color()).flatten();
    (1..=n)
        .map(|i| {
            let t = i as f32 / n.max(1) as f32;
            (f0.map(|f| f.lerp(c.fill, t)), s0.map(|o| o.lerp(c.stroke, t)))
        })
        .collect()
}

/// Draws a shape's contour: `behind` the outside steps (before the object), else the inside
/// ones (after it).
pub fn draw(target: &mut tiny_skia::Pixmap, local: &BezPath, s: &ShapeData, c: &Contour, a: Affine, clip: Option<&tiny_skia::Mask>, behind: bool) {
    if (c.dir == 0) != behind {
        return;
    }
    let st = steps(local, c);
    let cols = step_colours(s, c, st.len());
    let order: Vec<usize> = if behind { (0..st.len()).rev().collect() } else { (0..st.len()).collect() };
    let mut paint = tiny_skia::Paint { anti_alias: true, ..Default::default() };
    for i in order {
        let Some(sp) = crate::render::to_skia_path(&st[i]) else { continue };
        let (f, o) = cols[i];
        if let Some(f) = f {
            paint.set_color(crate::render::skia_color(f));
            target.fill_path(&sp, &paint, tiny_skia::FillRule::EvenOdd, crate::render::skia_xf(a), clip);
        }
        if let Some(o) = o {
            paint.set_color(crate::render::skia_color(o));
            let stroke = tiny_skia::Stroke { width: s.stroke.width.max(0.1) as f32, line_join: tiny_skia::LineJoin::Round, ..Default::default() };
            target.stroke_path(&sp, &paint, &stroke, crate::render::skia_xf(a), clip);
        }
    }
}

impl App {
    /// The one chosen shape (to give a contour, or whose contour is edited).
    fn contour_target(&self) -> Option<u64> {
        let tab = self.tab()?;
        let [id] = tab.sel.as_slice() else { return None };
        matches!(&tab.doc.get(*id)?.kind, Kind::Shape(s) if !matches!(s.geom, Geom::Table(_) | Geom::Chart(_) | Geom::Diagram(_) | Geom::Pack(_))).then_some(*id)
    }

    /// A press with Silueta on a shape: dragged outward or inward from its edge.
    pub(crate) fn contour_press(&mut self, page: usize, p: Point, tol: f64) -> bool {
        let Some(tab) = self.tab() else { return false };
        let hit = tab.pages().get(page).and_then(|pg| crate::tools::hit_test(pg, p, tol, true));
        let id = match hit {
            Some(id) if matches!(tab.doc.get(id).map(|n| &n.kind), Some(Kind::Shape(_))) => id,
            _ => match self.contour_target() {
                Some(id) => id,
                None => return true,
            },
        };
        let Some(orig) = self.tab().and_then(|t| t.doc.get(id)).cloned() else { return true };
        if let Some(t) = self.tab_mut() {
            t.sel = vec![id];
            t.snapshot("Silueta");
        }
        self.drag = crate::tools::Drag::FxHandle { node: id, kind: 7, idx: 0, orig };
        true
    }

    /// The contour as the pointer goes: outward when it's outside the object, inward inside it,
    /// the last step where it is.
    pub(crate) fn contour_drag(&self, n: &mut Node, p: Point) {
        let Kind::Shape(s) = &n.kind else { return };
        let mut outline = s.geom.to_bez();
        outline.apply_affine(s.xf.a());
        let cs = crate::booleans::flatten(&outline);
        // How far the pointer is from the outline, and on which side.
        let mut best = f64::INFINITY;
        let mut odd = false;
        for c in &cs {
            let k = c.len();
            for i in 0..k {
                let (a, b) = (Point::new(c[i][0], c[i][1]), Point::new(c[(i + 1) % k][0], c[(i + 1) % k][1]));
                let d = b - a;
                let t = ((p - a).dot(d) / d.hypot2().max(1e-12)).clamp(0.0, 1.0);
                best = best.min(p.distance(a + d * t));
                if (a.y > p.y) != (b.y > p.y) && p.x < a.x + (p.y - a.y) * (b.x - a.x) / (b.y - a.y) {
                    odd = !odd;
                }
            }
        }
        let mut c = n.vfx.contour.clone().unwrap_or_else(|| self.contour_draft.clone());
        let scale = s.xf.a().determinant().abs().sqrt().max(1e-9);
        let steps = if c.dir == 2 { c.steps.max(1) } else { c.steps.max(1) };
        c.dir = if odd { if self.contour_draft.dir == 2 { 2 } else { 1 } } else { 0 };
        c.offset = ((best / scale) / steps as f64).max(0.1);
        c.offset = (c.offset * 10.0).round() / 10.0;
        n.vfx.contour = Some(c);
    }

    /// Silueta's options: which way, how many steps and how far apart, the corners and the last
    /// step's colours; they apply to the chosen object's contour as they change.
    pub(crate) fn contour_options(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal;
        let target = self.contour_target();
        let current = target.and_then(|id| self.tab().and_then(|t| t.doc.get(id)).and_then(|n| n.vfx.contour.clone()));
        let mut c = current.clone().unwrap_or_else(|| self.contour_draft.clone());
        let before = c.clone();
        let mut apply = false;
        let mut clear = false;
        section(ui, &pal, "Silueta", None, |ui| {
            let w = ui.available_width();
            segmented(ui, &pal, &mut c.dir, &[(0, "Fuera"), (1, "Dentro"), (2, "Al centro")], w);
            egui::Grid::new("contour-grid").num_columns(2).spacing([8.0, 6.0]).show(ui, |ui| {
                if c.dir != 2 {
                    ui.label("Pasos");
                    num_field!(ui, &mut c.steps, 1..=200, ui.add(egui::DragValue::new(&mut c.steps).range(1..=200)));
                    ui.end_row();
                }
                ui.label("Desplazamiento");
                num_field!(ui, &mut c.offset, 0.1..=500.0, ui.add(egui::DragValue::new(&mut c.offset).range(0.1..=500.0).speed(0.1).max_decimals(2).suffix(" pt")));
                ui.end_row();
                ui.label("Último relleno");
                crate::colorui::edit(ui, &mut c.fill);
                ui.end_row();
                ui.label("Último trazo");
                crate::colorui::edit(ui, &mut c.stroke);
                ui.end_row();
            });
            ui.label(RichText::new("Esquinas").size(11.5).color(pal.muted));
            segmented(ui, &pal, &mut c.corners, &[(0, "En inglete"), (1, "Redondeadas"), (2, "Biseladas")], w);
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if target.is_some() && current.is_none() {
                    apply = crate::dialogs_ui::primary(ui, &pal, "Aplicar");
                }
                if current.is_some() {
                    clear = crate::dialogs_ui::secondary(ui, "Quitar silueta");
                }
            });
            ui.add(egui::Label::new(RichText::new("Arrastra desde el borde de un objeto hacia fuera para una silueta exterior, o hacia su centro para una interior. Los pasos van del color del objeto al del último paso.").size(11.0).color(pal.muted)).wrap());
        });
        if c != before {
            self.contour_draft = c.clone();
            if let (Some(id), true) = (target, current.is_some()) {
                let cc = c.clone();
                self.live_edit("Silueta", |t| {
                    if let Some(n) = t.doc.get_mut(id) {
                        n.vfx.contour = Some(cc);
                    }
                });
            }
        }
        if let (true, Some(id)) = (apply, target) {
            let cc = c.clone();
            self.edit("Silueta", |t| {
                if let Some(n) = t.doc.get_mut(id) {
                    n.vfx.contour = Some(cc);
                }
            });
        }
        if let (true, Some(id)) = (clear, target) {
            self.edit("Quitar silueta", |t| {
                if let Some(n) = t.doc.get_mut(id) {
                    n.vfx.contour = None;
                }
            });
        }
    }
}

/// The contour's steps as page paths with their colours (for PDF and SVG), outside ones first.
pub fn page_steps(local: &BezPath, s: &ShapeData, c: &Contour, a: Affine) -> Vec<(BezPath, Option<Rgba>, Option<Rgba>)> {
    let st = steps(local, c);
    let cols = step_colours(s, c, st.len());
    let order: Vec<usize> = if c.dir == 0 { (0..st.len()).rev().collect() } else { (0..st.len()).collect() };
    order
        .into_iter()
        .map(|i| {
            let mut p = st[i].clone();
            p.apply_affine(a);
            (p, cols[i].0, cols[i].1)
        })
        .collect()
}

/// The box a contour reaches (the object's own units), for redrawing.
pub fn reach(c: &Contour) -> f64 {
    if c.dir == 0 {
        c.offset * c.steps as f64
    } else {
        0.0
    }
}

#[allow(dead_code)]
fn _bbox(p: &BezPath) -> kurbo::Rect {
    p.bounding_box()
}
