//! Studio panels (second part): layers, adjustments, effects, transform, align, character,
//! paragraph, styles, glyphs, text wrap, preflight; and the text tools' context bar.

use crate::app::App;
use crate::menus::{Action, AlignTo};
use crate::model::*;
use crate::studio::small_label;
use crate::theme::icon_button;
use eframe::egui::{self, Color32, CornerRadius, Rect, RichText, Sense, Vec2};

impl App {
    pub(crate) fn panel_layers(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal;
        let ctx = ui.ctx().clone();
        let mut act: Option<Action> = None;
        let Some(tab) = self.tab() else { return };
        // Opacity and blend mode of the selected layer.
        if let Some(n) = tab.first_selected().cloned() {
            ui.horizontal(|ui| {
                let mut b = n.blend;
                crate::theme::combo("blend").width(130.0).selected_text(b.name()).show_ui(ui, |ui| {
                    for m in Blend::ALL {
                        ui.selectable_value(&mut b, m, m.name());
                    }
                });
                let mut o = n.opacity * 100.0;
                let r = ui.add(egui::DragValue::new(&mut o).range(0.0..=100.0).suffix(" %"));
                if b != n.blend || r.changed() {
                    let id = n.id;
                    self.live_edit("Capa", |t| {
                        if let Some(x) = t.doc.get_mut(id) {
                            x.blend = b;
                            x.opacity = o / 100.0;
                        }
                    });
                }
            });
        }
        let Some(tab) = self.tab() else { return };
        let page = tab.page;
        let Some(pg) = tab.pages().get(page) else { return };
        let mut rows: Vec<(u64, usize, String, &'static str, bool, bool, bool, bool, bool)> = vec![];
        fn walk(n: &Node, depth: usize, rows: &mut Vec<(u64, usize, String, &'static str, bool, bool, bool, bool, bool)>) {
            let icon = match &n.kind {
                Kind::Group => {
                    if depth == 0 {
                        "layers"
                    } else {
                        "folder"
                    }
                }
                Kind::Shape(s) if s.frame => "frame",
                Kind::Shape(s) => s.geom.icon(),
                Kind::Text(_) => "type",
                Kind::Pixel(_) => "image",
                Kind::Adjust(_) => "sliders-horizontal",
            };
            let has_kids = !n.children.is_empty();
            rows.push((n.id, depth, n.name.clone(), icon, n.visible, n.locked, has_kids, n.expanded, n.mask.is_some()));
            if has_kids && n.expanded {
                for c in n.children.iter().rev() {
                    walk(c, depth + 1, rows);
                }
            }
        }
        for l in pg.layers.iter().rev() {
            walk(l, 0, &mut rows);
        }
        let sel = tab.sel.clone();
        let mut select: Option<(u64, bool)> = None;
        let mut toggle: Option<(u64, u8)> = None;
        let rename_key = ui.id().with("rename");
        let renaming: Option<u64> = ui.data(|d| d.get_temp(rename_key));
        for (id, depth, name, icon, visible, locked, has_kids, expanded, masked) in rows {
            let (r, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 24.0), Sense::click());
            let on = sel.contains(&id);
            if on {
                ui.painter().rect_filled(r, CornerRadius::same(5), pal.accent_soft);
            } else if resp.hovered() {
                ui.painter().rect_filled(r, CornerRadius::same(5), pal.hover);
            }
            let x0 = r.left() + 4.0 + depth as f32 * 14.0;
            // Disclosure, eye, lock.
            if has_kids {
                let cr = Rect::from_center_size(egui::pos2(x0 + 6.0, r.center().y), Vec2::splat(12.0));
                crate::theme::chevron(ui.painter(), cr.center(), 8.0, if expanded { crate::theme::Dir::Down } else { crate::theme::Dir::Right }, pal.muted);
                if ui.interact(cr.expand(3.0), ui.id().with(("exp", id)), Sense::click()).clicked() {
                    toggle = Some((id, 0));
                }
            }
            let ir = Rect::from_center_size(egui::pos2(x0 + 24.0, r.center().y), Vec2::splat(14.0));
            crate::icons::paint(ui, icon, ir, if visible { pal.ink } else { pal.faint });
            let name_x = x0 + 38.0;
            if renaming == Some(id) {
                let mut s = ui.data(|d| d.get_temp::<String>(rename_key.with("text"))).unwrap_or(name.clone());
                let tr = Rect::from_min_max(egui::pos2(name_x, r.top() + 2.0), egui::pos2(r.right() - 48.0, r.bottom() - 2.0));
                let te = ui.put(tr, egui::TextEdit::singleline(&mut s).font(egui::FontId::proportional(12.5)));
                te.request_focus();
                ui.data_mut(|d| d.insert_temp(rename_key.with("text"), s.clone()));
                if te.lost_focus() {
                    ui.data_mut(|d| {
                        d.remove::<u64>(rename_key);
                        d.remove::<String>(rename_key.with("text"));
                    });
                    let nm = s.clone();
                    self.edit("Cambiar nombre", |t| {
                        if let Some(n) = t.doc.get_mut(id) {
                            n.name = nm;
                        }
                    });
                }
            } else {
                // Long names end in "…" before the eye and lock buttons.
                let room = (r.right() - (if masked { 66.0 } else { 46.0 }) - name_x).max(12.0);
                let font = egui::FontId::proportional(12.5);
                let mut shown = name.clone();
                if ui.painter().layout_no_wrap(shown.clone(), font.clone(), pal.ink).size().x > room {
                    let mut chars: Vec<char> = name.chars().collect();
                    while !chars.is_empty() {
                        chars.pop();
                        shown = chars.iter().collect::<String>() + "…";
                        if ui.painter().layout_no_wrap(shown.clone(), font.clone(), pal.ink).size().x <= room {
                            break;
                        }
                    }
                }
                ui.painter().text(egui::pos2(name_x, r.center().y), egui::Align2::LEFT_CENTER, shown, font, if visible { pal.ink } else { pal.faint });
            }
            if masked {
                ui.painter().rect_stroke(Rect::from_center_size(egui::pos2(r.right() - 56.0, r.center().y), Vec2::new(12.0, 10.0)), CornerRadius::same(2), egui::Stroke::new(1.0, pal.muted), egui::StrokeKind::Inside);
            }
            let er = Rect::from_center_size(egui::pos2(r.right() - 34.0, r.center().y), Vec2::splat(14.0));
            let lr = Rect::from_center_size(egui::pos2(r.right() - 14.0, r.center().y), Vec2::splat(13.0));
            crate::icons::paint(ui, if visible { "eye" } else { "eye-off" }, er, pal.muted);
            crate::icons::paint(ui, if locked { "lock" } else { "lock-open" }, lr, if locked { pal.ink } else { pal.faint });
            if ui.interact(er.expand(3.0), ui.id().with(("eye", id)), Sense::click()).clicked() {
                toggle = Some((id, 1));
            } else if ui.interact(lr.expand(3.0), ui.id().with(("lock", id)), Sense::click()).clicked() {
                toggle = Some((id, 2));
            } else if resp.double_clicked() {
                ui.data_mut(|d| d.insert_temp(rename_key, id));
            } else if resp.clicked() {
                select = Some((id, ui.input(|i| i.modifiers.shift || i.modifiers.command)));
            }
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            for (icon, tip, a) in [
                ("layers-2", "Nueva capa", Action::NewLayer),
                ("image-plus", "Nueva capa de píxeles", Action::NewPixelLayer),
                ("square-dashed", "Añadir máscara", Action::AddMask),
                ("sparkles", "Sombra paralela", Action::DropShadow),
                ("folder-plus", "Agrupar", Action::Group),
                ("arrow-up", "Hacia delante", Action::Arrange(1)),
                ("arrow-down", "Hacia atrás", Action::Arrange(-1)),
                ("trash-2", "Eliminar", Action::Delete),
            ] {
                if icon_button(ui, &pal, icon, 26.0, false, tip).clicked() {
                    act = Some(a);
                }
            }
        });
        if let Some((id, k)) = toggle {
            match k {
                0 => {
                    if let Some(t) = self.tab_mut() {
                        if let Some(n) = t.doc.get_mut(id) {
                            n.expanded = !n.expanded;
                        }
                    }
                }
                _ => self.edit(if k == 1 { "Visibilidad" } else { "Bloqueo" }, |t| {
                    if let Some(n) = t.doc.get_mut(id) {
                        if k == 1 {
                            n.visible = !n.visible;
                        } else {
                            n.locked = !n.locked;
                        }
                    }
                }),
            }
        }
        if let Some((id, add)) = select {
            if let Some(t) = self.tab_mut() {
                t.text = None;
                if add {
                    if let Some(i) = t.sel.iter().position(|x| *x == id) {
                        t.sel.remove(i);
                    } else {
                        t.sel.push(id);
                    }
                } else {
                    t.sel = vec![id];
                }
                // A top-level layer becomes where new objects go.
                if let Some(p) = t.doc.find(id) {
                    if p.idx.len() == 1 {
                        t.layer = Some(id);
                    }
                }
            }
        }
        if let Some(a) = act {
            self.action(a, &ctx);
        }
    }

    pub(crate) fn panel_adjust(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal;
        let ctx = ui.ctx().clone();
        let sel = self.tab().and_then(|t| t.first_selected()).and_then(|n| if let Kind::Adjust(a) = &n.kind { Some((n.id, a.clone())) } else { None });
        if let Some((id, mut adj)) = sel {
            ui.label(RichText::new(adj.name()).font(crate::theme::semibold(13.0)));
            if crate::dialogs::adj_editor(ui, &mut adj) {
                self.live_edit("Ajuste", |t| {
                    if let Some(n) = t.doc.get_mut(id) {
                        n.kind = Kind::Adjust(adj);
                    }
                });
            }
            ui.add_space(8.0);
        }
        small_label(ui, &pal, "Añadir una capa de ajuste (no destructiva):");
        let mut act = None;
        let all = Adj::all();
        for (i, a) in all.iter().enumerate() {
            let (r, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 22.0), Sense::click());
            if resp.hovered() {
                ui.painter().rect_filled(r, CornerRadius::same(5), pal.hover);
            }
            crate::icons::paint(ui, "sliders-horizontal", Rect::from_center_size(egui::pos2(r.left() + 10.0, r.center().y), Vec2::splat(12.0)), pal.muted);
            ui.painter().text(egui::pos2(r.left() + 24.0, r.center().y), egui::Align2::LEFT_CENTER, a.name(), egui::FontId::proportional(12.5), pal.ink);
            if resp.clicked() {
                act = Some(Action::NewAdjustment(i));
            }
        }
        if let Some(a) = act {
            self.action(a, &ctx);
        }
    }

    pub(crate) fn panel_effects(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal;
        let Some((id, mut fx)) = self.tab().and_then(|t| t.first_selected()).map(|n| (n.id, n.effects.clone())) else {
            small_label(ui, &pal, "Selecciona un objeto o una capa para darle efectos.");
            return;
        };
        let before = fx.clone();
        for (name, s) in [("Sombra paralela", &mut fx.drop_shadow), ("Sombra interior", &mut fx.inner_shadow), ("Resplandor exterior", &mut fx.outer_glow)] {
            ui.checkbox(&mut s.on, RichText::new(name).font(crate::theme::semibold(12.5)));
            if s.on {
                ui.horizontal(|ui| {
                    let mut c = crate::theme::to_c32(s.color);
                    if ui.color_edit_button_srgba(&mut c).changed() {
                        s.color = crate::theme::from_c32(c);
                    }
                    let mut o = s.opacity * 100.0;
                    if ui.add(egui::DragValue::new(&mut o).range(0.0..=100.0).suffix(" %")).changed() {
                        s.opacity = o / 100.0;
                    }
                });
                crate::theme::slider64(ui, "Desenfoque", &mut s.blur, 0.0..=100.0, " pt");
                if name != "Resplandor exterior" {
                    crate::theme::slider64(ui, "Desplazamiento X", &mut s.dx, -100.0..=100.0, " pt");
                    crate::theme::slider64(ui, "Desplazamiento Y", &mut s.dy, -100.0..=100.0, " pt");
                }
            }
        }
        let mut outline = fx.outline.is_some();
        if ui.checkbox(&mut outline, RichText::new("Contorno").font(crate::theme::semibold(12.5))).changed() {
            fx.outline = if outline { Some((Rgba::WHITE, 3.0)) } else { None };
        }
        if let Some((c, w)) = &mut fx.outline {
            ui.horizontal(|ui| {
                let mut cc = crate::theme::to_c32(*c);
                if ui.color_edit_button_srgba(&mut cc).changed() {
                    *c = crate::theme::from_c32(cc);
                }
                ui.add(egui::DragValue::new(w).range(0.5..=50.0).suffix(" pt"));
            });
        }
        let mut overlay = fx.color_overlay.is_some();
        if ui.checkbox(&mut overlay, RichText::new("Superposición de color").font(crate::theme::semibold(12.5))).changed() {
            fx.color_overlay = if overlay { Some(Rgba::hex(0x7B5CFF)) } else { None };
        }
        if let Some(c) = &mut fx.color_overlay {
            let mut cc = crate::theme::to_c32(*c);
            if ui.color_edit_button_srgba(&mut cc).changed() {
                *c = crate::theme::from_c32(cc);
            }
        }
        crate::theme::slider64(ui, "Desenfoque gaussiano", &mut fx.gaussian_blur, 0.0..=60.0, " pt");
        if fx != before {
            self.live_edit("Efectos", |t| {
                if let Some(n) = t.doc.get_mut(id) {
                    n.effects = fx;
                }
            });
        }
    }

    pub(crate) fn panel_transform(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal;
        let Some(tab) = self.tab() else { return };
        let Some(b) = tab.sel_bounds() else {
            small_label(ui, &pal, "Selecciona un objeto para ver su posición y tamaño.");
            return;
        };
        let k = tab.doc.unit.pts(tab.doc.dpi);
        let u = format!(" {}", tab.doc.unit.short());
        let (mut x, mut y, mut w, mut h) = (b.x0 / k, b.y0 / k, b.width() / k, b.height() / k);
        let mut changed = false;
        egui::Grid::new("xf").num_columns(4).spacing([8.0, 6.0]).show(ui, |ui| {
            ui.label("X");
            changed |= ui.add(egui::DragValue::new(&mut x).speed(0.5).max_decimals(2).suffix(u.clone())).changed();
            ui.label("Y");
            changed |= ui.add(egui::DragValue::new(&mut y).speed(0.5).max_decimals(2).suffix(u.clone())).changed();
            ui.end_row();
            ui.label("An");
            changed |= ui.add(egui::DragValue::new(&mut w).speed(0.5).max_decimals(2).suffix(u.clone())).changed();
            ui.label("Al");
            changed |= ui.add(egui::DragValue::new(&mut h).speed(0.5).max_decimals(2).suffix(u.clone())).changed();
            ui.end_row();
        });
        if changed && w > 0.0 && h > 0.0 {
            let nb = kurbo::Rect::new(x * k, y * k, x * k + w * k, y * k + h * k);
            let m = kurbo::Affine::translate((nb.x0, nb.y0)) * kurbo::Affine::scale_non_uniform(nb.width() / b.width().max(1e-6), nb.height() / b.height().max(1e-6)) * kurbo::Affine::translate((-b.x0, -b.y0));
            let ids = tab.sel.clone();
            self.live_edit("Transformar", |t| {
                for id in &ids {
                    if let Some(n) = t.doc.get_mut(*id) {
                        crate::tools::resize_node(n, m, true);
                    }
                }
            });
        }
        // Rotation of a single object (from its transform).
        let rot = self.tab().and_then(|t| if t.sel.len() == 1 { t.first_selected().and_then(|n| n.xf()) } else { None }).map(|a| {
            let c = a.as_coeffs();
            c[1].atan2(c[0]).to_degrees()
        });
        if let Some(r0) = rot {
            let mut r = r0;
            ui.horizontal(|ui| {
                ui.label("Rotación");
                if ui.add(egui::DragValue::new(&mut r).range(-360.0..=360.0).speed(0.5).suffix("°")).changed() {
                    let d = (r - r0).to_radians();
                    self.transform_selection("Rotar", &move |c| kurbo::Affine::translate(c.to_vec2()) * kurbo::Affine::rotate(d) * kurbo::Affine::translate(-c.to_vec2()));
                }
            });
        }
        ui.horizontal(|ui| {
            let ctx = ui.ctx().clone();
            for (icon, tip, a) in [("flip-horizontal-2", "Voltear horizontal", Action::FlipH), ("flip-vertical-2", "Voltear vertical", Action::FlipV), ("rotate-ccw", "Rotar 90° a la izquierda", Action::Rotate(-90)), ("rotate-cw", "Rotar 90° a la derecha", Action::Rotate(90))] {
                if icon_button(ui, &pal, icon, 26.0, false, tip).clicked() {
                    self.action(a, &ctx);
                }
            }
        });
    }

    pub(crate) fn panel_align(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal;
        let ctx = ui.ctx().clone();
        small_label(ui, &pal, "Un objeto se alinea a la página; varios, entre sí.");
        let mut act = None;
        ui.horizontal(|ui| {
            for (icon, tip, a) in [("align-start-vertical", "Izquierda", AlignTo::Left), ("align-center-vertical", "Centro horizontal", AlignTo::HCenter), ("align-end-vertical", "Derecha", AlignTo::Right)] {
                if icon_button(ui, &pal, icon, 30.0, false, tip).clicked() {
                    act = Some(a);
                }
            }
            ui.add_space(8.0);
            for (icon, tip, a) in [("align-start-horizontal", "Arriba", AlignTo::Top), ("align-center-horizontal", "Centro vertical", AlignTo::VCenter), ("align-end-horizontal", "Abajo", AlignTo::Bottom)] {
                if icon_button(ui, &pal, icon, 30.0, false, tip).clicked() {
                    act = Some(a);
                }
            }
        });
        ui.horizontal(|ui| {
            if icon_button(ui, &pal, "align-horizontal-distribute-center", 30.0, false, "Distribuir horizontalmente").clicked() {
                act = Some(AlignTo::DistH);
            }
            if icon_button(ui, &pal, "align-vertical-distribute-center", 30.0, false, "Distribuir verticalmente").clicked() {
                act = Some(AlignTo::DistV);
            }
        });
        if let Some(a) = act {
            self.action(Action::AlignObjects(a), &ctx);
        }
    }

    /// Family and style pickers (system fonts, searchable).
    fn font_picker(&mut self, ui: &mut egui::Ui, cf: &CharFmt) -> Option<(String, String)> {
        let mut out = None;
        let fam_text = if self.fonts.has_family(&cf.family) { cf.family.clone() } else { format!("{} (falta)", cf.family) };
        crate::theme::combo("font-family").width(150.0).height(360.0).selected_text(fam_text).show_ui(ui, |ui| {
            ui.add(egui::TextEdit::singleline(&mut self.font_search).hint_text("Buscar fuente").desired_width(180.0));
            let q = self.font_search.to_lowercase();
            for fam in self.fonts.families.keys() {
                if !q.is_empty() && !fam.to_lowercase().contains(&q) {
                    continue;
                }
                if ui.selectable_label(*fam == cf.family, fam).clicked() {
                    let style = self.fonts.styles(fam).into_iter().find(|s| s == "Regular" || s == "Roman" || s == "Book").or_else(|| self.fonts.styles(fam).into_iter().next()).unwrap_or_else(|| "Regular".into());
                    out = Some((fam.clone(), style));
                }
            }
        });
        let styles = self.fonts.styles(&cf.family);
        crate::theme::combo("font-style").width(96.0).selected_text(&cf.style).show_ui(ui, |ui| {
            for s in styles {
                if ui.selectable_label(s == cf.style, &s).clicked() {
                    out = Some((cf.family.clone(), s));
                }
            }
        });
        out
    }

    /// The text tools' context bar.
    pub fn text_bar(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal;
        let cf = self.current_char_fmt();
        if let Some((fam, sty)) = self.font_picker(ui, &cf) {
            self.format_text("Fuente", &move |f| {
                f.family = fam.clone();
                f.style = sty.clone();
            });
        }
        let mut size = cf.size;
        if ui.add(egui::DragValue::new(&mut size).range(1.0..=1296.0).speed(0.2).suffix(" pt")).changed() {
            self.format_text("Tamaño", &move |f| f.size = size);
        }
        let mut c = crate::theme::to_c32(cf.color);
        if ui.color_edit_button_srgba(&mut c).changed() {
            let col = crate::theme::from_c32(c);
            self.format_text("Color de texto", &move |f| f.color = col);
        }
        crate::panels::sep(ui, &pal);
        let al = self.current_para().map(|p| p.0.align);
        for (icon, a) in [("text-align-start", Align::Left), ("text-align-center", Align::Center), ("text-align-end", Align::Right), ("text-align-justify", Align::Justify)] {
            if icon_button(ui, &pal, icon, 26.0, al == Some(a), "Alineación").clicked() {
                self.format_para("Alineación", &move |p| p.align = a);
            }
        }
        crate::panels::sep(ui, &pal);
        for (icon, tip, k) in [("bold", "Negrita (⌘B)", 0), ("italic", "Cursiva (⌘I)", 1), ("underline", "Subrayado (⌘U)", 2), ("strikethrough", "Tachado", 3)] {
            let on = match k {
                0 => cf.style.to_lowercase().contains("bold"),
                1 => cf.style.to_lowercase().contains("italic"),
                2 => cf.underline,
                _ => cf.strike,
            };
            if icon_button(ui, &pal, icon, 26.0, on, tip).clicked() {
                let ctx = ui.ctx().clone();
                self.action([Action::Bold, Action::Italic, Action::Underline, Action::Strike][k].clone(), &ctx);
            }
        }
    }

    pub(crate) fn panel_character(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal;
        let cf = self.current_char_fmt();
        ui.horizontal(|ui| {
            if let Some((fam, sty)) = self.font_picker(ui, &cf) {
                self.format_text("Fuente", &move |f| {
                    f.family = fam.clone();
                    f.style = sty.clone();
                });
            }
        });
        let mut v = cf.clone();
        egui::Grid::new("charfmt").num_columns(4).spacing([8.0, 6.0]).show(ui, |ui| {
            ui.label("Tamaño");
            ui.add(egui::DragValue::new(&mut v.size).range(1.0..=1296.0).speed(0.2).suffix(" pt"));
            ui.label("Espaciado");
            ui.add(egui::DragValue::new(&mut v.tracking).range(-500.0..=2000.0).speed(1.0));
            ui.end_row();
            ui.label("Línea base");
            ui.add(egui::DragValue::new(&mut v.baseline).range(-200.0..=200.0).speed(0.2).suffix(" pt"));
            ui.label("Color");
            let mut c = crate::theme::to_c32(v.color);
            if ui.color_edit_button_srgba(&mut c).changed() {
                v.color = crate::theme::from_c32(c);
            }
            ui.end_row();
        });
        ui.horizontal(|ui| {
            ui.checkbox(&mut v.underline, "Subrayado");
            ui.checkbox(&mut v.strike, "Tachado");
        });
        ui.horizontal(|ui| {
            crate::theme::segmented(ui, &pal, &mut v.caps, &[(Caps::Normal, "Aa"), (Caps::All, "AA"), (Caps::Small, "Versalitas")], 180.0);
            crate::theme::segmented(ui, &pal, &mut v.position, &[(0i8, "x"), (1i8, "x²"), (-1i8, "x₂")], 100.0);
        });
        if v != cf {
            let n = v.clone();
            let f = move |f: &mut CharFmt| {
                f.size = n.size;
                f.tracking = n.tracking;
                f.baseline = n.baseline;
                f.color = n.color;
                f.underline = n.underline;
                f.strike = n.strike;
                f.caps = n.caps;
                f.position = n.position;
            };
            self.format_text("Carácter", &f);
        }
    }

    pub(crate) fn panel_paragraph(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal;
        let Some((pf, _)) = self.current_para() else {
            small_label(ui, &pal, "Haz clic en un texto o selecciona un marco de texto.");
            return;
        };
        let mut v = pf.clone();
        ui.horizontal(|ui| {
            for (icon, a) in [("text-align-start", Align::Left), ("text-align-center", Align::Center), ("text-align-end", Align::Right), ("text-align-justify", Align::Justify)] {
                if icon_button(ui, &pal, icon, 28.0, v.align == a, "Alineación").clicked() {
                    v.align = a;
                }
            }
            if ui.selectable_label(v.align == Align::JustifyAll, "≡ todo").on_hover_text("Justificar todas las líneas").clicked() {
                v.align = Align::JustifyAll;
            }
        });
        egui::Grid::new("parafmt").num_columns(4).spacing([8.0, 6.0]).show(ui, |ui| {
            ui.label("Sangría izq.");
            ui.add(egui::DragValue::new(&mut v.left_indent).range(0.0..=500.0).suffix(" pt"));
            ui.label("Sangría der.");
            ui.add(egui::DragValue::new(&mut v.right_indent).range(0.0..=500.0).suffix(" pt"));
            ui.end_row();
            ui.label("Primera línea");
            ui.add(egui::DragValue::new(&mut v.first_indent).range(-200.0..=500.0).suffix(" pt"));
            ui.label("Interlineado");
            let mut auto = matches!(v.leading, Leading::Auto(_));
            let mut val = match v.leading {
                Leading::Auto(p) => p,
                Leading::Fixed(p) => p,
            };
            ui.horizontal(|ui| {
                ui.add(egui::DragValue::new(&mut val).range(1.0..=1000.0).suffix(if auto { " %" } else { " pt" }));
                if ui.checkbox(&mut auto, "auto").changed() {
                    val = if auto { 120.0 } else { 14.0 };
                }
            });
            v.leading = if auto { Leading::Auto(val) } else { Leading::Fixed(val) };
            ui.end_row();
            ui.label("Espacio antes");
            ui.add(egui::DragValue::new(&mut v.space_before).range(0.0..=500.0).suffix(" pt"));
            ui.label("Espacio después");
            ui.add(egui::DragValue::new(&mut v.space_after).range(0.0..=500.0).suffix(" pt"));
            ui.end_row();
            ui.label("Capitular");
            ui.add(egui::DragValue::new(&mut v.drop_lines).range(0..=10).suffix(" líneas"));
            ui.label("Letras");
            ui.add(egui::DragValue::new(&mut v.drop_chars).range(0..=10));
            ui.end_row();
        });
        ui.horizontal(|ui| {
            ui.label("Lista");
            crate::theme::segmented(ui, &pal, &mut v.list, &[(ListKind::None, "Ninguna"), (ListKind::Bullet, "• Viñetas"), (ListKind::Number, "1. Números")], 230.0);
        });
        ui.checkbox(&mut v.hyphenate, "Separación de sílabas");
        if v != pf {
            let n = v.clone();
            self.format_para("Párrafo", &move |p| *p = n.clone());
        }
    }

    pub(crate) fn panel_styles(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal;
        let Some(tab) = self.tab() else { return };
        let current = self.current_para().map(|p| p.1);
        let paras: Vec<(String, CharFmt)> = tab.doc.para_styles.iter().map(|s| (s.name.clone(), s.char.clone())).collect();
        let chars: Vec<String> = tab.doc.char_styles.iter().map(|s| s.name.clone()).collect();
        crate::studio::section(ui, &pal, "Estilos de párrafo");
        let mut apply_p = None;
        for (name, cf) in &paras {
            let (r, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 24.0), Sense::click());
            let on = current.as_deref() == Some(name.as_str());
            if on {
                ui.painter().rect_filled(r, CornerRadius::same(5), pal.accent_soft);
            } else if resp.hovered() {
                ui.painter().rect_filled(r, CornerRadius::same(5), pal.hover);
            }
            crate::icons::paint(ui, "pilcrow", Rect::from_center_size(egui::pos2(r.left() + 10.0, r.center().y), Vec2::splat(12.0)), pal.muted);
            ui.painter().text(egui::pos2(r.left() + 24.0, r.center().y), egui::Align2::LEFT_CENTER, name, egui::FontId::proportional(12.5), pal.ink);
            ui.painter().text(egui::pos2(r.right() - 6.0, r.center().y), egui::Align2::RIGHT_CENTER, format!("{} {:.0}", cf.family, cf.size), egui::FontId::proportional(10.5), pal.faint);
            if resp.clicked() {
                apply_p = Some(name.clone());
            }
        }
        if ui.button("＋ Nuevo estilo a partir del texto").clicked() {
            let cf = self.current_char_fmt();
            let pf = self.current_para().map(|p| p.0).unwrap_or_default();
            self.edit("Nuevo estilo de párrafo", |t| {
                let n = t.doc.para_styles.len();
                t.doc.para_styles.push(ParaStyle { name: format!("Estilo de párrafo {n}"), based_on: None, next: None, char: cf, para: pf });
            });
        }
        ui.add_space(6.0);
        crate::studio::section(ui, &pal, "Estilos de carácter");
        let mut apply_c = None;
        for name in &chars {
            if ui.selectable_label(false, format!("A  {name}")).clicked() {
                apply_c = Some(name.clone());
            }
        }
        if let Some(n) = apply_p {
            self.apply_para_style(&n);
        }
        if let Some(n) = apply_c {
            self.apply_char_style(&n);
        }
    }

    pub(crate) fn panel_glyphs(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal;
        let fam = self.current_char_fmt().family;
        if fam != self.glyph_family {
            self.glyph_family = fam.clone();
            self.glyph_tex = None;
        }
        small_label(ui, &pal, &format!("{} — clic inserta el carácter en el texto", self.glyph_family));
        let cell = 30.0f32;
        let cols = ((ui.available_width()) / cell).floor().max(1.0) as usize;
        if self.glyph_tex.as_ref().map(|g| g.2 != cols).unwrap_or(true) {
            if let Some(font) = self.fonts.face(&self.glyph_family, "Regular") {
                let chars = font.chars(240);
                let rows = chars.len().div_ceil(cols);
                let ppp = ui.ctx().pixels_per_point();
                let (w, h) = (((cols as f32 * cell) * ppp) as u32, ((rows as f32 * cell) * ppp) as u32);
                if let Some(mut pm) = tiny_skia::Pixmap::new(w.max(1), h.max(1)) {
                    let mut paint = tiny_skia::Paint::default();
                    paint.set_color(tiny_skia::Color::WHITE);
                    paint.anti_alias = true;
                    for (i, ch) in chars.iter().enumerate() {
                        let gs = font.shape(&ch.to_string());
                        let Some(g) = gs.first() else { continue };
                        let Some(path) = font.glyph_path(g.gid) else { continue };
                        let (cx, cy) = ((i % cols) as f32 * cell, (i / cols) as f32 * cell);
                        let size = cell * 0.62;
                        let x = cx + (cell - g.adv as f32 * size) / 2.0;
                        let y = cy + cell * 0.72;
                        let t = tiny_skia::Transform::from_row(size * ppp, 0.0, 0.0, size * ppp, x * ppp, y * ppp);
                        pm.fill_path(&path, &paint, tiny_skia::FillRule::Winding, t, None);
                    }
                    let img = egui::ColorImage::from_rgba_premultiplied([pm.width() as usize, pm.height() as usize], pm.data());
                    let tex = ui.ctx().load_texture("glyphs", img, egui::TextureOptions::LINEAR);
                    self.glyph_tex = Some((tex, chars, cols));
                }
            }
        }
        let Some((tex, chars, cols)) = self.glyph_tex.clone() else { return };
        let rows = chars.len().div_ceil(cols);
        let (r, resp) = ui.allocate_exact_size(Vec2::new(cols as f32 * cell, rows as f32 * cell), Sense::click());
        ui.painter().image(tex.id(), r, Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)), pal.ink);
        if let Some(p) = resp.hover_pos() {
            let (c, rr) = (((p.x - r.left()) / cell) as usize, ((p.y - r.top()) / cell) as usize);
            let i = rr * cols + c;
            if let Some(ch) = chars.get(i) {
                let cr = Rect::from_min_size(egui::pos2(r.left() + c as f32 * cell, r.top() + rr as f32 * cell), Vec2::splat(cell));
                ui.painter().rect_stroke(cr, CornerRadius::same(4), egui::Stroke::new(1.0, pal.accent), egui::StrokeKind::Inside);
                resp.clone().on_hover_text(format!("U+{:04X}", *ch as u32));
                if resp.clicked() {
                    if self.tab().map(|t| t.text.is_some()).unwrap_or(false) {
                        self.type_text(&ch.to_string());
                    } else {
                        ui.ctx().copy_text(ch.to_string());
                        let now = ui.ctx().input(|i| i.time);
                        self.notify(format!("«{ch}» copiado. Haz clic en un texto para insertarlo directamente."), now);
                    }
                }
            }
        }
        let _ = Color32::WHITE;
    }

    pub(crate) fn panel_wrap(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal;
        let Some((id, mode, off)) = self.tab().and_then(|t| t.first_selected()).map(|n| (n.id, n.wrap, n.wrap_offset)) else {
            small_label(ui, &pal, "Selecciona un objeto para que el texto lo rodee.");
            return;
        };
        let (mut m, mut o) = (mode, off);
        crate::theme::segmented(ui, &pal, &mut m, &[(WrapMode::None, "Ninguno"), (WrapMode::Box, "Cuadro"), (WrapMode::Jump, "Saltar")], ui.available_width());
        ui.horizontal(|ui| {
            ui.label("Desplazamiento");
            ui.add(egui::DragValue::new(&mut o).range(0.0..=200.0).suffix(" pt"));
        });
        if m != mode || o != off {
            self.live_edit("Ajuste de texto", |t| {
                if let Some(n) = t.doc.get_mut(id) {
                    n.wrap = m;
                    n.wrap_offset = o;
                }
            });
        }
    }

    pub(crate) fn panel_preflight(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal;
        let Some(tab) = self.tab() else { return };
        let mut issues: Vec<(String, Option<u64>, usize)> = vec![];
        for s in &tab.doc.stories {
            if tab.layouts.get(&s.id).map(|l| l.overset).unwrap_or(false) {
                let f = s.frames.last().copied();
                let page = f.and_then(|f| tab.doc.find(f)).map(|p| p.page).unwrap_or(0);
                issues.push(("Texto desbordado: no cabe en sus marcos".into(), f, page));
            }
            for p in &s.paras {
                for r in &p.runs {
                    if !self.fonts.has_family(&r.fmt.family) && self.fonts.ready {
                        issues.push((format!("Falta la fuente «{}»", r.fmt.family), s.frames.first().copied(), 0));
                    }
                }
            }
        }
        for (pi, p) in tab.doc.pages.iter().enumerate() {
            for l in &p.layers {
                l.walk(&mut |n| {
                    if let Kind::Pixel(px) = &n.kind {
                        let ppi = 72.0 / px.xf.a().determinant().abs().sqrt();
                        if tab.doc.kind == DocKind::Layout && ppi < 150.0 {
                            issues.push((format!("«{}» a {:.0} ppp efectivos (baja para imprenta)", n.name, ppi), Some(n.id), pi));
                        }
                    }
                    if let Kind::Shape(s) = &n.kind {
                        if s.frame && n.children.is_empty() {
                            issues.push(("Marco de imagen vacío".into(), Some(n.id), pi));
                        }
                    }
                });
            }
        }
        issues.dedup_by(|a, b| a.0 == b.0 && a.1 == b.1);
        if issues.is_empty() {
            ui.horizontal(|ui| {
                crate::icons::paint(ui, "circle-check", Rect::from_center_size(ui.cursor().min + Vec2::new(8.0, 9.0), Vec2::splat(16.0)), pal.ok);
                ui.add_space(20.0);
                ui.label(RichText::new("Sin problemas").color(pal.ok));
            });
            return;
        }
        let mut go = None;
        for (msg, id, page) in &issues {
            if ui.selectable_label(false, RichText::new(format!("⚠︎ {msg}")).color(pal.warn)).clicked() {
                go = Some((*id, *page));
            }
        }
        if let Some((id, page)) = go {
            if let Some(t) = self.tab_mut() {
                t.page = page;
                if let Some(id) = id {
                    t.sel = vec![id];
                }
                t.need_fit = true;
            }
        }
    }
}
