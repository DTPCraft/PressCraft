//! The Relleno and Trazado tools' options: the chosen object's fills (or strokes) as a stack —
//! the ones added on top first, its own one always last — to choose, add, reorder and take away,
//! each with its own opacity and blend mode; then the chosen one's settings (every kind of fill;
//! every stroke option, with the brushes in one list), and the Color palette for it. Neither
//! shows the other's settings.

use crate::app::{App, ColorTarget};
use crate::model::*;
use crate::palettes::LookPick;
use eframe::egui::{self, RichText, Vec2};
use crate::theme::Tip;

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
    /// The object's own one and the lowest added one change places.
    OwnUp(usize),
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
        // No Color palette here: a colour field above opens it beside the options.
    }

    /// The chosen object's fills (or strokes): the added ones on top first, its own one at the
    /// bottom; a click chooses one, a double click on its name renames it, «+» adds one on top,
    /// the arrows move the chosen one up or down the stack (the bottom one too), the bin takes
    /// an added one away; the chosen one's opacity, blur (strokes) and blend mode below.
    fn look_stack(&mut self, ui: &mut egui::Ui, fill: bool) {
        // A stroke's lengths show in the document's stroke unit.
        let unit = if fill { crate::model::Unit::Pt } else { self.tab().map(|t| t.doc.units.stroke).unwrap_or(crate::model::Unit::Pt) };
        crate::units::scope(unit, || self.look_stack_body(ui, fill))
    }

    fn look_stack_body(&mut self, ui: &mut egui::Ui, fill: bool) {
        let pal = self.pal;
        let Some(n) = self.tab().and_then(|t| t.first_selected().cloned()) else {
            ui.label(RichText::new(if fill { "Sin objeto elegido" } else { "Sin objeto elegido" }).size(11.0).color(pal.muted)).tip(if fill { "Sin un objeto elegido, el relleno de abajo es el de las formas nuevas." } else { "Sin un objeto elegido, el trazado de abajo es el de las formas nuevas." });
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
            if mix.blur > 0.0 {
                if !s.is_empty() {
                    s.push_str(" · ");
                }
                s.push_str(&format!("desenfoque {:.1}", mix.blur));
            }
            if mix.blend != Blend::Normal {
                if !s.is_empty() {
                    s.push_str(" · ");
                }
                s.push_str(mix.blend.name());
            }
            s
        };
        // A name being typed: (object, which one, the text so far).
        let rename_id = egui::Id::new(("look-rename", fill));
        let mut renaming: Option<(u64, LookPick, String)> = ui.ctx().data(|d| d.get_temp(rename_id));
        if renaming.as_ref().is_some_and(|r| r.0 != n.id) {
            renaming = None;
        }
        let mut rename_done: Option<(LookPick, String)> = None;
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
            let editing = renaming.as_ref().is_some_and(|x| x.1 == pick);
            if editing {
                let tr = egui::Rect::from_min_max(egui::pos2(cr.right() + 6.0, r.top() + 3.0), egui::pos2(r.right() - if deletable { 34.0 } else { 8.0 }, r.bottom() - 3.0));
                if let Some(x) = renaming.as_mut() {
                    let te = ui.put(tr, egui::TextEdit::singleline(&mut x.2).font(crate::theme::semibold(12.0)));
                    if !te.has_focus() && !te.lost_focus() {
                        te.request_focus();
                    }
                    if te.lost_focus() || ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        rename_done = Some((pick, x.2.clone()));
                    }
                }
            } else {
                ui.painter().text(egui::pos2(cr.right() + 8.0, r.center().y), egui::Align2::LEFT_CENTER, &title, crate::theme::semibold(12.0), pal.ink);
                ui.painter().text(egui::pos2(r.right() - if deletable { 30.0 } else { 8.0 }, r.center().y), egui::Align2::RIGHT_CENTER, about, egui::FontId::proportional(11.0), pal.muted);
            }
            let resp = resp.tip("Doble clic: cambiarle el nombre");
            if resp.clicked() {
                chosen = pick;
            }
            if resp.double_clicked() {
                chosen = pick;
                renaming = Some((n.id, pick, title.clone()));
            }
            if deletable {
                let del = egui::Rect::from_center_size(egui::pos2(r.right() - 15.0, r.center().y), Vec2::splat(20.0));
                let dr = ui.interact(del, ui.id().with(("stack-del", r.min.y as i32)), egui::Sense::click()).tip("Quitar");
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
                    let title = n.look_name(*k).cloned().unwrap_or_else(|| format!("Relleno {number}"));
                    row(ui, LookPick::Extra(*k), title, about, true, &|pt, r| crate::theme::paint_chip(pt, r, p, 4.0));
                }
                Appearance::Stroke(s) => {
                    let about = [format!("{:.1} pt", s.width), detail(mix)].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ");
                    let title = n.look_name(*k).cloned().unwrap_or_else(|| format!("Trazado {number}"));
                    row(ui, LookPick::Extra(*k), title, about, true, &|pt, r| crate::palettes::stroke_chip(pt, r, s, bg));
                }
            }
        }
        // Its own fill or stroke: the bottom of the stack («Relleno 1», «Trazado 1» unless named).
        if fill {
            let mix = Mix { opacity: n.fill_opacity, blend: n.fill_blend, blur: 0.0 };
            let about = [crate::palettes::paint_name(&own_fill).to_string(), detail(mix)].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ");
            let title = n.fill_name.clone().unwrap_or_else(|| if text { "Fondo del marco".into() } else { "Relleno 1".into() });
            row(ui, own, title, about, false, &|pt, r| crate::theme::paint_chip(pt, r, &own_fill, 4.0));
        } else {
            let mix = Mix { opacity: n.stroke_opacity, blend: n.stroke_blend, blur: n.stroke_blur };
            let about = [if own_stroke.visible() { format!("{:.1} pt", own_stroke.width) } else { "Ninguno".into() }, detail(mix)].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ");
            let title = n.stroke_name.clone().unwrap_or_else(|| if text { "Trazado del marco".into() } else { "Trazado 1".into() });
            row(ui, own, title, about, false, &|pt, r| crate::palettes::stroke_chip(pt, r, &own_stroke, bg));
        }
        ui.ctx().data_mut(|d| match &renaming {
            Some(r) if rename_done.is_none() => {
                d.insert_temp(rename_id, r.clone());
            }
            _ => d.remove::<(u64, LookPick, String)>(rename_id),
        });
        // Add on top; move the chosen one up or down (its own one too).
        ui.horizontal(|ui| {
            let w = ui.available_width();
            if ui.add_sized(Vec2::new((w - 64.0).max(90.0), 22.0), egui::Button::new(if fill { "+ Añadir relleno" } else { "+ Añadir trazado" })).tip("Uno nuevo encima de los demás").clicked() {
                act = Some(StackAct::Add);
            }
            let top = extras.first().copied();
            let lowest = extras.last().copied();
            if crate::theme::icon_button(ui, &pal, "arrow-up", 26.0, false, "Subirlo en el apilado").clicked() {
                match chosen {
                    LookPick::Extra(k) if Some(k) != top => act = Some(StackAct::Up(k)),
                    LookPick::Extra(_) => {}
                    _ => {
                        if let Some(k) = lowest {
                            act = Some(StackAct::OwnUp(k));
                        }
                    }
                }
            }
            if crate::theme::icon_button(ui, &pal, "arrow-down", 26.0, false, "Bajarlo en el apilado").clicked() {
                match chosen {
                    LookPick::Extra(k) if Some(k) == lowest => act = Some(StackAct::OwnUp(k)),
                    LookPick::Extra(k) => act = Some(StackAct::Down(k)),
                    _ => {}
                }
            }
        });
        // The chosen one's opacity, blur (strokes) and blend mode.
        let mix = match chosen {
            LookPick::Extra(k) => n.mix_of(k),
            _ if fill => Mix { opacity: n.fill_opacity, blend: n.fill_blend, blur: 0.0 },
            _ => Mix { opacity: n.stroke_opacity, blend: n.stroke_blend, blur: n.stroke_blur },
        };
        let mut m = mix;
        let mut op = m.opacity * 100.0;
        if crate::theme::pslider(ui, "Opacidad", &mut op, 0.0..=100.0, " %", 0, false).changed() {
            m.opacity = (op / 100.0).clamp(0.0, 1.0);
        }
        if !fill {
            crate::theme::pslider(ui, "Desenfoque", &mut m.blur, 0.0..=50.0, " pt", 1, false).tip("Difumina este trazado");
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
            self.live_edit(if fill { "Opacidad y fusión del relleno" } else { "Opacidad, desenfoque y fusión del trazado" }, |t| {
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
                            nd.stroke_blur = m.blur.max(0.0);
                        }
                    }
                }
            });
        }
        if let Some((pick, name)) = rename_done {
            let name = Some(name.trim().to_string()).filter(|s| !s.is_empty());
            self.edit(if fill { "Nombre del relleno" } else { "Nombre del trazado" }, |t| {
                if let Some(nd) = t.doc.get_mut(id) {
                    match pick {
                        LookPick::Extra(k) => nd.set_look_name(k, name),
                        _ if fill => nd.fill_name = name,
                        _ => nd.stroke_name = name,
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
            // The bottom one and the lowest added one change places (what's chosen goes with
            // what moved).
            Some(StackAct::OwnUp(k)) => {
                self.edit("Cambiar el apilado", |t| {
                    if let Some(nd) = t.doc.get_mut(id) {
                        nd.swap_own_look(k, fill);
                    }
                });
                chosen = if chosen == own { LookPick::Extra(k) } else { own };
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
