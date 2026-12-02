//! Duplicación avanzada (Affinity's power duplicate, Illustrator's «Transformar de nuevo»,
//! CorelDRAW's «Paso y repetición»): each new copy gets, on top of the last, the same change —
//! moved, turned, scaled, slanted or reflected.
//!
//! On the Lienzo: duplicate (⌘J), change the copy as you like, and duplicate again: each next copy
//! repeats that change. In Transformar: how many copies and the change, then «Duplicar».

use crate::app::App;
use crate::model::*;
use crate::ops::sel_in_order;
use crate::tools::duplicate_stories;
use eframe::egui::{self, RichText};
use kurbo::{Affine, Point, Vec2};

/// Transformar's «Duplicación avanzada»: how many copies and the change each one adds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DupParams {
    pub count: u32,
    /// Moved (document points).
    pub dx: f64,
    pub dy: f64,
    /// Turned (degrees), scaled (%), slanted (degrees), round the reference point.
    pub turn: f64,
    pub scale: f64,
    pub skew: f64,
    /// Reflected: 0 no, 1 across (left-right), 2 up-down.
    pub flip: u8,
}

impl Default for DupParams {
    fn default() -> Self {
        DupParams { count: 5, dx: 20.0, dy: 0.0, turn: 0.0, scale: 100.0, skew: 0.0, flip: 0 }
    }
}

impl DupParams {
    /// The change one copy adds, on the page, round `about`.
    pub fn step(&self, about: Point) -> Affine {
        let k = (self.scale / 100.0).clamp(0.01, 100.0);
        let flip = match self.flip {
            1 => Affine::scale_non_uniform(-1.0, 1.0),
            2 => Affine::scale_non_uniform(1.0, -1.0),
            _ => Affine::IDENTITY,
        };
        let skew = Affine::new([1.0, 0.0, self.skew.to_radians().tan(), 1.0, 0.0, 0.0]);
        let local = Affine::rotate(self.turn.to_radians()) * Affine::scale(k) * skew * flip;
        Affine::translate((self.dx, self.dy)) * Affine::translate(about.to_vec2()) * local * Affine::translate(-about.to_vec2())
    }
}

/// The transform that tells where an object is (a group: its first part's).
fn ref_xf(n: &Node) -> Option<Affine> {
    n.xf().or_else(|| n.children.iter().find_map(ref_xf))
}

fn near_identity(a: Affine) -> bool {
    let c = a.as_coeffs();
    (c[0] - 1.0).abs() < 1e-9 && c[1].abs() < 1e-9 && c[2].abs() < 1e-9 && (c[3] - 1.0).abs() < 1e-9 && c[4].abs() < 1e-6 && c[5].abs() < 1e-6
}

impl App {
    /// Duplicar (⌘J), as Affinity's power duplicate: when the chosen objects are the copies made
    /// last, the change made to them since repeats on a new copy of them; otherwise the copy goes
    /// a little down and to the right (and that is the change the next one repeats).
    pub fn power_duplicate(&mut self) {
        let Some(tab) = self.tab() else { return };
        if tab.sel.is_empty() {
            return;
        }
        let sel = tab.sel.clone();
        let first = sel_in_order(tab).first().map(|x| x.0).unwrap_or(sel[0]);
        let now_xf = tab.doc.get(first).and_then(ref_xf);
        let step = match (&self.dup_track, now_xf) {
            (Some((ids, src)), Some(cur)) if *ids == sel => {
                let d = cur * src.inverse();
                if near_identity(d) {
                    Affine::translate((10.0, 10.0))
                } else {
                    d
                }
            }
            _ => Affine::translate((10.0, 10.0)),
        };
        let made = self.duplicate_with(&[step], "Duplicar");
        if let (Some(cur), false) = (now_xf, made.is_empty()) {
            self.dup_track = Some((made, cur));
        }
    }

    /// Copies of the chosen objects, the i-th moved by `steps[i]` (each a page transform),
    /// each right above what it copies; they end up chosen. Returns their ids.
    pub fn duplicate_with(&mut self, steps: &[Affine], label: &str) -> Vec<u64> {
        let Some(tab) = self.tab() else { return vec![] };
        let order = sel_in_order(tab);
        if order.is_empty() || steps.is_empty() {
            return vec![];
        }
        let mut last = vec![];
        self.edit(label, |t| {
            let mut new_ids = vec![];
            let mut last_ids = vec![];
            for (id, _) in &order {
                let mut prev = *id;
                let Some(p0) = t.doc.find(*id) else { continue };
                let Some(orig) = t.doc.node(&p0).cloned() else { continue };
                let mut acc = Affine::IDENTITY;
                for s in steps {
                    acc = *s * acc;
                    let Some(p) = t.doc.find(prev) else { break };
                    let mut c = orig.clone();
                    let mut next = t.doc.next_id + 1;
                    c.reassign_ids(&mut next);
                    t.doc.next_id = next;
                    c.transform_by(acc);
                    let cid = c.id;
                    if let Some((list, i)) = t.doc.siblings_mut(&p) {
                        list.insert(i + 1, c);
                    }
                    prev = cid;
                    new_ids.push(cid);
                }
                last_ids.push(prev);
            }
            duplicate_stories(&mut t.doc, &new_ids);
            t.sel = last_ids.clone();
            last = last_ids;
        });
        last
    }

    /// Transformar's «Duplicación avanzada»: the copies and the change each adds, then Duplicar.
    pub(crate) fn duplicate_section(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal;
        if self.tab().is_none_or(|t| t.sel.is_empty()) {
            return;
        }
        let mut p = self.dup;
        let unit = self.tab().map(|t| t.doc.unit).unwrap_or(Unit::Pt);
        let k = self.tab().map(|t| t.doc.unit.pts(t.doc.dpi)).unwrap_or(1.0);
        let u = format!(" {}", unit.short());
        let (mut dx, mut dy) = (p.dx / k, p.dy / k);
        egui::Grid::new("dup-grid").num_columns(2).spacing([8.0, 5.0]).show(ui, |ui| {
            ui.label(RichText::new("Copias").size(12.0));
            crate::theme::num_field!(ui, &mut p.count, 1..=500, ui.add(egui::DragValue::new(&mut p.count).range(1..=500).speed(0.1)));
            ui.end_row();
            ui.label(RichText::new("Mover").size(12.0));
            ui.horizontal(|ui| {
                crate::theme::num_field!(ui, &mut dx, ui.add(egui::DragValue::new(&mut dx).speed(0.5).max_decimals(2).prefix("X ").suffix(u.clone())));
                crate::theme::num_field!(ui, &mut dy, ui.add(egui::DragValue::new(&mut dy).speed(0.5).max_decimals(2).prefix("Y ").suffix(u.clone())));
            });
            ui.end_row();
            ui.label(RichText::new("Girar").size(12.0));
            crate::theme::num_field!(ui, &mut p.turn, -360.0..=360.0, ui.add(egui::DragValue::new(&mut p.turn).range(-360.0..=360.0).speed(0.5).max_decimals(1).suffix("°")));
            ui.end_row();
            ui.label(RichText::new("Escalar").size(12.0));
            crate::theme::num_field!(ui, &mut p.scale, 1.0..=1000.0, ui.add(egui::DragValue::new(&mut p.scale).range(1.0..=1000.0).speed(0.5).max_decimals(1).suffix(" %")));
            ui.end_row();
            ui.label(RichText::new("Inclinar").size(12.0));
            crate::theme::num_field!(ui, &mut p.skew, -80.0..=80.0, ui.add(egui::DragValue::new(&mut p.skew).range(-80.0..=80.0).speed(0.5).max_decimals(1).suffix("°")));
            ui.end_row();
            ui.label(RichText::new("Reflejar").size(12.0));
            let names = ["Ninguna", "Horizontal", "Vertical"];
            let w = ui.available_width().max(110.0);
            crate::theme::combo("dup-flip").width(w).selected_text(names[(p.flip as usize).min(2)]).show_ui(ui, |ui| {
                for (i, n) in names.iter().enumerate() {
                    ui.selectable_value(&mut p.flip, i as _, *n);
                }
            });
            ui.end_row();
        });
        p.dx = dx * k;
        p.dy = dy * k;
        self.dup = p;
        if crate::dialogs_ui::primary(ui, &pal, "Duplicar") {
            let about = self.tab().and_then(|t| t.pivot_point()).unwrap_or(Point::ZERO);
            let step = p.step(about);
            let steps = vec![step; p.count.max(1) as usize];
            let made = self.duplicate_with(&steps, "Duplicación avanzada");
            let src = self.tab().and_then(|t| made.first().and_then(|id| t.doc.get(*id)).and_then(ref_xf));
            if let Some(cur) = src {
                // The next ⌘J goes on with the same change.
                self.dup_track = Some((made, step.inverse() * cur));
            }
        }
        ui.label(
            RichText::new(crate::keys::os("Cada copia suma el mismo cambio a la anterior, desde el punto de referencia. En el Lienzo: duplica (⌘J), mueve, gira o escala la copia y vuelve a duplicar: cada copia nueva repite ese cambio."))
                .size(11.0)
                .color(pal.muted),
        );
        let _ = Vec2::ZERO;
    }
}
