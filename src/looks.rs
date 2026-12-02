//! The Relleno and Trazado tools' options: the chosen object's fills (or strokes) as a stack —
//! the ones added on top first, its own one always last — to choose, add, reorder and take away,
//! each with its own opacity and blend mode; then the chosen one's settings (every kind of fill;
//! every stroke option, with the brushes in one list), and the Color palette for it. Neither
//! shows the other's settings.

use crate::app::{App, ColorTarget};
use crate::model::*;
use crate::palettes::LookPick;
use eframe::egui::{self, RichText, Vec2};

/// The blend modes a fill or stroke can take (Pixelmator's list).
pub const LAYER_BLENDS: [Blend; 15] = [
    Blend::Normal,
    Blend::Multiply,
    Blend::Screen,
    Blend::Darken,
    Blend::Overlay,
    Blend::ColorDodge,
    Blend::ColorBurn,
    Blend::HardLight,
    Blend::SoftLight,
    Blend::Difference,
    Blend::Exclusion,
    Blend::Hue,
    Blend::Saturation,
    Blend::Color,
    Blend::Luminosity,
];

/// What's done to the stack.
enum StackAct {
    Add,
    Remove(usize),
    /// Towards the top (drawn later) or the bottom.
    Up(usize),
    Down(usize),
}

impl App {
    /// The Relleno tool's options: the fills, the chosen one's settings, the Color palette.
    pub(crate) fn fill_tool_options(&mut self, ui: &mut egui::Ui) {
        self.look_tool_options(ui, true);
    }

    /// The Trazado tool's options: the strokes, the chosen one's settings, the Color palette.
    pub(crate) fn stroke_tool_options(&mut self, ui: &mut egui::Ui) {
        self.look_tool_options(ui, false);
    }

    fn look_tool_options(&mut self, ui: &mut egui::Ui, fill: bool) {
        use crate::theme::section;
        let pal = self.pal;
        self.color_target = if fill { ColorTarget::Fill } else { ColorTarget::Stroke };
        section(ui, &pal, if fill { "Rellenos" } else { "Trazados" }, None, |ui| self.look_stack(ui, fill));
        if fill {
            section(ui, &pal, "Relleno", None, |ui| self.panel_fill(ui));
        } else {
            section(ui, &pal, "Trazado", None, |ui| self.panel_outline(ui));
        }
        // The Color palette as it is (its colour systems and harmonies, and Muestras), for the
        // fill or stroke chosen above.
        self.color_sections(ui);
    }

    /// The chosen object's fills (or strokes): the added ones on top first, its own one always
    /// last; a click chooses one, «+» adds one on top, the arrows move the chosen one up or down
    /// the stack, the bin takes it away; the chosen one's opacity and blend mode below.
    fn look_stack(&mut self, ui: &mut egui::Ui, fill: bool) {
        let pal = self.pal;
        let Some(n) = self.tab().and_then(|t| t.first_selected().cloned()) else {
            ui.label(RichText::new(if fill { "Sin un objeto elegido, el relleno de abajo es el de las formas nuevas." } else { "Sin un objeto elegido, el trazado de abajo es el de las formas nuevas." }).size(11.0).color(pal.muted));
            return;
        };
        let (own_fill, own_stroke) = match &n.kind {
            Kind::Shape(s) => (s.fill.clone(), s.stroke.clone()),
            Kind::Text(t) => (t.fill.clone(), t.stroke.clone()),
            _ => {
                ui.label(RichText::new("Este objeto no tiene relleno ni trazado.").size(11.0).color(pal.muted));
                return;
            }
        };
        let text = matches!(n.kind, Kind::Text(_));
        let own = if fill { LookPick::Fill } else { LookPick::Stroke };
        let mut chosen = match self.look_sel {
            Some((id, LookPick::Extra(k))) if id == n.id && n.appearance.get(k).is_some_and(|a| a.is_fill() == fill) => LookPick::Extra(k),
            _ => own,
        };
        let bg = if pal.dark { egui::Color32::from_gray(38) } else { egui::Color32::from_gray(246) };
        let extras: Vec<usize> = (0..n.appearance.len()).rev().filter(|k| n.appearance[*k].is_fill() == fill).collect();
        let mut act: Option<StackAct> = None;
        let detail = |mix: Mix| {
            let mut s = String::new();
            if mix.opacity < 0.999 {
                s.push_str(&format!("{:.0} %", mix.opacity * 100.0));
            }
            if mix.blend != Blend::Normal {
                if !s.is_empty() {
                    s.push_str(" · ");
                }
                s.push_str(mix.blend.name());
            }
            s
        };
        let mut row = |ui: &mut egui::Ui, pick: LookPick, title: String, about: String, deletable: bool, chip: &dyn Fn(&egui::Painter, egui::Rect)| {
            let w = ui.available_width();
            let (r, resp) = ui.allocate_exact_size(Vec2::new(w, 28.0), egui::Sense::click());
            if chosen == pick {
                ui.painter().rect_filled(r, 6.0, pal.sel);
            } else if resp.hovered() {
                ui.painter().rect_filled(r, 6.0, pal.hover);
            }
            let cr = egui::Rect::from_min_size(egui::pos2(r.left() + 6.0, r.center().y - 8.0), Vec2::new(26.0, 16.0));
            chip(ui.painter(), cr);
            ui.painter().text(egui::pos2(cr.right() + 8.0, r.center().y), egui::Align2::LEFT_CENTER, title, crate::theme::semibold(12.0), pal.ink);
            ui.painter().text(egui::pos2(r.right() - if deletable { 30.0 } else { 8.0 }, r.center().y), egui::Align2::RIGHT_CENTER, about, egui::FontId::proportional(11.0), pal.muted);
            if resp.clicked() {
                chosen = pick;
            }
            if deletable {
                let del = egui::Rect::from_center_size(egui::pos2(r.right() - 15.0, r.center().y), Vec2::splat(20.0));
                let dr = ui.interact(del, ui.id().with(("stack-del", r.min.y as i32)), egui::Sense::click()).on_hover_text("Quitar");
                crate::icons::paint(ui, "trash-2", del.shrink(3.0), if dr.hovered() { pal.ink } else { pal.muted });
                if dr.clicked() {
                    if let LookPick::Extra(k) = pick {
                        act = Some(StackAct::Remove(k));
                    }
                }
            }
        };
        for (pos, k) in extras.iter().enumerate() {
            let a = n.appearance[*k].clone();
            let mix = n.mix_of(*k);
            let number = extras.len() - pos + 1;
            match &a {
                Appearance::Fill(p) => {
                    let about = [crate::palettes::paint_name(p).to_string(), detail(mix)].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ");
                    row(ui, LookPick::Extra(*k), format!("Relleno {number}"), about, true, &|pt, r| crate::theme::paint_chip(pt, r, p, 4.0));
                }
                Appearance::Stroke(s) => {
                    let about = [format!("{:.1} pt", s.width), detail(mix)].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ");
                    row(ui, LookPick::Extra(*k), format!("Trazado {number}"), about, true, &|pt, r| crate::palettes::stroke_chip(pt, r, s, bg));
                }
            }
        }
        // Its own fill or stroke: always listed, at the bottom of the stack.
        if fill {
            let mix = Mix { opacity: n.fill_opacity, blend: n.fill_blend };
            let about = [crate::palettes::paint_name(&own_fill).to_string(), detail(mix)].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ");
            row(ui, own, if text { "Fondo del marco".into() } else { "Relleno".into() }, about, false, &|pt, r| crate::theme::paint_chip(pt, r, &own_fill, 4.0));
        } else {
            let mix = Mix { opacity: n.stroke_opacity, blend: n.stroke_blend };
            let about = [if own_stroke.visible() { format!("{:.1} pt", own_stroke.width) } else { "Ninguno".into() }, detail(mix)].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ");
            row(ui, own, if text { "Trazado del marco".into() } else { "Trazado".into() }, about, false, &|pt, r| crate::palettes::stroke_chip(pt, r, &own_stroke, bg));
        }
        // Add on top; move the chosen one up or down among the added ones.
        ui.horizontal(|ui| {
            let w = ui.available_width();
            if ui.add_sized(Vec2::new((w - 64.0).max(90.0), 22.0), egui::Button::new(if fill { "+ Añadir relleno" } else { "+ Añadir trazado" })).on_hover_text("Uno nuevo encima de los demás").clicked() {
                act = Some(StackAct::Add);
            }
            let extra = if let LookPick::Extra(k) = chosen { Some(k) } else { None };
            let top = extras.first().copied();
            let bottom = extras.last().copied();
            if crate::theme::icon_button(ui, &pal, "arrow-up", 26.0, false, "Subirlo en el apilado").clicked() {
                if let Some(k) = extra.filter(|k| Some(*k) != top) {
                    act = Some(StackAct::Up(k));
                }
            }
            if crate::theme::icon_button(ui, &pal, "arrow-down", 26.0, false, "Bajarlo en el apilado").clicked() {
                if let Some(k) = extra.filter(|k| Some(*k) != bottom) {
                    act = Some(StackAct::Down(k));
                }
            }
        });
        // The chosen one's opacity and blend mode.
        let mix = match chosen {
            LookPick::Extra(k) => n.mix_of(k),
            _ if fill => Mix { opacity: n.fill_opacity, blend: n.fill_blend },
            _ => Mix { opacity: n.stroke_opacity, blend: n.stroke_blend },
        };
        let mut m = mix;
        let mut op = m.opacity * 100.0;
        if crate::theme::pslider(ui, "Opacidad", &mut op, 0.0..=100.0, " %", 0, false).changed() {
            m.opacity = (op / 100.0).clamp(0.0, 1.0);
        }
        ui.horizontal(|ui| {
            ui.label(RichText::new("Fusión").size(12.0));
            crate::theme::combo(("stack-blend", fill)).width((ui.available_width() - 4.0).max(120.0)).height(360.0).selected_text(m.blend.name()).show_ui(ui, |ui| {
                for b in LAYER_BLENDS {
                    ui.selectable_value(&mut m.blend, b, b.name());
                }
            });
        });
        let id = n.id;
        if m != mix {
            let pick = chosen;
            self.live_edit(if fill { "Opacidad y fusión del relleno" } else { "Opacidad y fusión del trazado" }, |t| {
                if let Some(nd) = t.doc.get_mut(id) {
                    match pick {
                        LookPick::Extra(k) => nd.set_mix(k, m),
                        _ if fill => {
                            nd.fill_opacity = m.opacity;
                            nd.fill_blend = m.blend;
                        }
                        _ => {
                            nd.stroke_opacity = m.opacity;
                            nd.stroke_blend = m.blend;
                        }
                    }
                }
            });
        }
        match act {
            Some(StackAct::Add) => {
                let new_one = if fill { Appearance::Fill(Paint::Solid(own_fill.main_color().unwrap_or(Rgba::hex(0x7B5CFF)).with_a(0.6))) } else { Appearance::Stroke(StrokeStyle { paint: Paint::Solid(Rgba::hex(0xFF9F0A)), width: (own_stroke.width + 2.0).max(2.0), ..own_stroke.clone() }) };
                let k = n.appearance.len();
                self.edit(if fill { "Añadir relleno" } else { "Añadir trazado" }, |t| {
                    if let Some(nd) = t.doc.get_mut(id) {
                        nd.push_look(new_one);
                    }
                });
                chosen = LookPick::Extra(k);
            }
            Some(StackAct::Remove(k)) => {
                self.edit(if fill { "Quitar relleno" } else { "Quitar trazado" }, |t| {
                    if let Some(nd) = t.doc.get_mut(id) {
                        nd.remove_look(k);
                    }
                });
                chosen = own;
            }
            Some(StackAct::Up(k)) | Some(StackAct::Down(k)) => {
                let up = matches!(act, Some(StackAct::Up(_)));
                // The next one of the same kind above (later in the stack) or below it.
                let other = if up { (k + 1..n.appearance.len()).find(|j| n.appearance[*j].is_fill() == fill) } else { (0..k).rev().find(|j| n.appearance[*j].is_fill() == fill) };
                if let Some(j) = other {
                    self.edit("Cambiar el apilado", |t| {
                        if let Some(nd) = t.doc.get_mut(id) {
                            nd.swap_looks(k, j);
                        }
                    });
                    chosen = LookPick::Extra(j);
                }
            }
            None => {}
        }
        self.look_sel = Some((id, chosen));
    }
}
