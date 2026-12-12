//! Studio panels (second part): layers, adjustments, effects, transform, align, character,
//! paragraph, styles, glyphs, text wrap, preflight; and the text tools' context bar.

use crate::app::App;
use crate::menus::{Action, AlignTo};
use crate::model::*;
use crate::studio::small_label;
use crate::theme::icon_button;
use eframe::egui::{self, Color32, CornerRadius, Rect, RichText, Sense, Vec2};
use crate::theme::Tip;

/// The Glyphs palette's sets of characters: Unicode blocks by what they hold.
const GLYPH_SUBSETS: [(&str, &[(u32, u32)]); 14] = [
    ("Todos", &[(0, 0x10FFFF)]),
    ("Latino básico", &[(0x20, 0x7F)]),
    ("Latín-1 (acentos)", &[(0xA0, 0xFF)]),
    ("Latín extendido", &[(0x100, 0x24F), (0x1E00, 0x1EFF)]),
    ("Griego", &[(0x370, 0x3FF), (0x1F00, 0x1FFF)]),
    ("Cirílico", &[(0x400, 0x52F)]),
    ("Puntuación", &[(0x2000, 0x206F), (0x2E00, 0x2E7F), (0x3000, 0x303F)]),
    ("Monedas", &[(0x20A0, 0x20CF)]),
    ("Números y fracciones", &[(0x2070, 0x209F), (0x2150, 0x218F), (0x2460, 0x24FF)]),
    ("Flechas", &[(0x2190, 0x21FF), (0x27F0, 0x27FF), (0x2900, 0x297F), (0x2B00, 0x2B2F)]),
    ("Matemáticas", &[(0x2200, 0x22FF), (0x27C0, 0x27EF), (0x2980, 0x2AFF)]),
    ("Formas geométricas", &[(0x25A0, 0x25FF), (0x2B30, 0x2BFF)]),
    ("Símbolos y dingbats", &[(0x2600, 0x27BF), (0x1F300, 0x1FAFF)]),
    ("Ligaduras y formas", &[(0xFB00, 0xFB4F), (0xE000, 0xF8FF)]),
];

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
                let r = crate::theme::num_field!(ui, &mut o, 0.0..=100.0, ui.add(crate::units::Num::new(&mut o).range(0.0..=100.0).suffix(" %")));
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
            // A shape's fill and stroke blend on their own too.
            if matches!(n.kind, Kind::Shape(_)) {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    let half = ((ui.available_width() - 84.0) / 2.0).max(48.0);
                    let (mut fb, mut sb) = (n.fill_blend, n.stroke_blend);
                    ui.label(RichText::new("Relleno").size(11.0).color(pal.muted));
                    crate::theme::combo("blend-fill").width(half).selected_text(fb.name()).show_ui(ui, |ui| {
                        for m in Blend::ALL {
                            ui.selectable_value(&mut fb, m, m.name());
                        }
                    });
                    ui.label(RichText::new("Trazo").size(11.0).color(pal.muted));
                    crate::theme::combo("blend-stroke").width(half).selected_text(sb.name()).show_ui(ui, |ui| {
                        for m in Blend::ALL {
                            ui.selectable_value(&mut sb, m, m.name());
                        }
                    });
                    if fb != n.fill_blend || sb != n.stroke_blend {
                        let id = n.id;
                        self.live_edit("Modo de fusión", |t| {
                            if let Some(x) = t.doc.get_mut(id) {
                                x.fill_blend = fb;
                                x.stroke_blend = sb;
                            }
                        });
                    }
                });
            }
        }
        let Some(tab) = self.tab() else { return };
        let page = tab.page;
        let Some(pg) = tab.pages().get(page) else { return };
        let mut rows: Vec<(u64, usize, String, &'static str, bool, bool, bool, bool, bool)> = vec![];
        fn walk(n: &Node, depth: usize, rows: &mut Vec<(u64, usize, String, &'static str, bool, bool, bool, bool, bool)>) {
            // A blend lists its two ends (its steps are made from them).
            let made: &[u64] = n.blend_spec.as_deref().map(|s| s.made.as_slice()).unwrap_or(&[]);
            let icon = match &n.kind {
                Kind::Group if n.blend_spec.is_some() => "blend-tool",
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
            let has_kids = n.children.iter().any(|c| !made.contains(&c.id));
            rows.push((n.id, depth, n.name.clone(), icon, n.visible, n.locked, has_kids, n.expanded, n.mask.is_some()));
            if has_kids && n.expanded {
                for c in n.children.iter().rev().filter(|c| !made.contains(&c.id)) {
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
        // The eight buttons share the card's width.
        let gap = 2.0;
        let size = ((ui.available_width() - gap * 7.0) / 8.0).floor().clamp(18.0, 26.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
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
                if icon_button(ui, &pal, icon, size, false, tip).clicked() {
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
        small_label(ui, &pal, "Añadir una capa de ajuste");
        crate::theme::note(ui, "Las capas de ajuste no cambian los píxeles: se pueden editar o quitar cuando quieras.");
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
        let Some((id, mut fx, opacity, vfx)) = self.tab().and_then(|t| t.first_selected()).map(|n| (n.id, n.effects.clone(), n.opacity, n.vfx.clone())) else {
            crate::theme::empty_state(ui, &pal, "Sin selección", "Selecciona un objeto o una capa para darle efectos.");
            return;
        };
        // The object's effects, to drag onto another one (chosen or not).
        ui.horizontal(|ui| {
            let (r, resp) = ui.allocate_exact_size(Vec2::new(26.0, 20.0), Sense::drag());
            ui.painter().rect_filled(r, CornerRadius::same(5), pal.accent_soft);
            crate::icons::paint(ui, "sparkles", Rect::from_center_size(r.center(), Vec2::splat(14.0)), pal.accent);
            crate::dropstyle::source(&resp, crate::dropstyle::StyleDrop::Effects(Box::new((fx.clone(), vfx.fade.clone(), vfx.extrude.clone()))));
            resp.tip("Arrastra los efectos a otro objeto");
            crate::theme::note(ui, "Arrastra para copiar estos efectos a otro objeto.");
        });
        ui.add_space(2.0);
        let before = fx.clone();
        // The effects turned on last come first; while the pointer is down the list keeps its
        // order (a control never moves under it).
        let key = ui.id().with(("fx-order", id));
        let down = ui.input(|i| i.pointer.any_down());
        let kept: Option<Vec<u8>> = if down { ui.data(|d| d.get_temp(key)) } else { None };
        let keys = kept.unwrap_or_else(|| fx.listed(&[0, 1, 2, 6, 7, 3, 4, 8, 5, 9, 13], opacity, &vfx));
        ui.data_mut(|d| d.insert_temp(key, keys.clone()));
        let title = |t: &str| RichText::new(t.to_string()).font(crate::theme::semibold(12.5));
        for k in keys {
            match k {
                6 => {
                    let s = &mut fx.inner_glow;
                    crate::theme::checkbox(ui, &mut s.on, title("Resplandor interior"));
                    if s.on {
                        ui.horizontal(|ui| {
                            crate::colorui::edit(ui, &mut s.color);
                            let mut o = s.opacity * 100.0;
                            if crate::theme::num_field!(ui, &mut o, 0.0..=100.0, ui.add(crate::units::Num::new(&mut o).range(0.0..=100.0).suffix(" %"))).changed() {
                                s.opacity = o / 100.0;
                            }
                        });
                        crate::theme::slider64(ui, "Tamaño", &mut s.blur, 0.5..=100.0, " pt");
                    }
                }
                7 => {
                    let b = &mut fx.bevel;
                    crate::theme::checkbox(ui, &mut b.on, title("Bisel y relieve"));
                    if b.on {
                        crate::theme::segmented(ui, &pal, &mut b.emboss, &[(false, "Bisel interior"), (true, "Relieve")], ui.available_width());
                        crate::theme::slider64(ui, "Tamaño", &mut b.size, 0.5..=60.0, " pt");
                        crate::theme::slider64(ui, "Ángulo de la luz", &mut b.angle, -180.0..=180.0, "°");
                        let mut d = b.depth * 100.0;
                        if crate::theme::pslider(ui, "Intensidad", &mut d, 0.0..=100.0, " %", 0, false).changed() {
                            b.depth = d / 100.0;
                        }
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("Luz").size(12.0));
                            crate::colorui::edit(ui, &mut b.highlight);
                            ui.label(RichText::new("Sombra").size(12.0));
                            crate::colorui::edit(ui, &mut b.shadow);
                        });
                    }
                }
                8 => {
                    let mut on = fx.gradient_overlay.is_some();
                    if crate::theme::checkbox(ui, &mut on, title("Superposición de degradado")).changed() {
                        fx.gradient_overlay = on.then(|| GradientOverlay { colors: Gradient::linear(Rgba::hex(0xFF9F0A), Rgba::hex(0x7A3FE0)), angle: 0.0, opacity: 0.8 });
                    }
                    if let Some(g) = &mut fx.gradient_overlay {
                        ui.horizontal(|ui| {
                            let n = g.colors.stops.len();
                            for i in 0..n {
                                crate::colorui::edit_or_none(ui, &mut g.colors.stops[i].1);
                            }
                        });
                        crate::theme::slider64(ui, "Ángulo", &mut g.angle, -180.0..=180.0, "°");
                        let mut o = g.opacity * 100.0;
                        if crate::theme::pslider(ui, "Opacidad", &mut o, 0.0..=100.0, " %", 0, false).changed() {
                            g.opacity = o / 100.0;
                        }
                    }
                }
                9 => {
                    let mut on = fx.motion_blur.is_some();
                    if crate::theme::checkbox(ui, &mut on, title("Desenfoque de movimiento")).changed() {
                        fx.motion_blur = on.then_some((12.0, 0.0));
                    }
                    if let Some((d, a)) = &mut fx.motion_blur {
                        crate::theme::slider64(ui, "Distancia", d, 0.0..=200.0, " pt");
                        crate::theme::slider64(ui, "Ángulo", a, -180.0..=180.0, "°");
                    }
                }
                13 => {
                    let mut g = fx.grain * 100.0;
                    if crate::theme::pslider(ui, "Grano", &mut g, 0.0..=100.0, " %", 0, false).tip("Motas claras y oscuras, como el grano de una película").changed() {
                        fx.grain = g / 100.0;
                    }
                }
                0..=2 => {
                    let (name, s) = match k {
                        0 => ("Sombra paralela", &mut fx.drop_shadow),
                        1 => ("Sombra interior", &mut fx.inner_shadow),
                        _ => ("Resplandor exterior", &mut fx.outer_glow),
                    };
                    crate::theme::checkbox(ui, &mut s.on, RichText::new(name).font(crate::theme::semibold(12.5)));
                    if s.on {
                        ui.horizontal(|ui| {
                            crate::colorui::edit(ui, &mut s.color);
                            let mut o = s.opacity * 100.0;
                            if crate::theme::num_field!(ui, &mut o, 0.0..=100.0, ui.add(crate::units::Num::new(&mut o).range(0.0..=100.0).suffix(" %"))).changed() {
                                s.opacity = o / 100.0;
                            }
                        });
                        crate::theme::slider64(ui, "Desenfoque", &mut s.blur, 0.0..=100.0, " pt");
                        if k != 2 {
                            crate::theme::slider64(ui, "Desplazamiento X", &mut s.dx, -100.0..=100.0, " pt");
                            crate::theme::slider64(ui, "Desplazamiento Y", &mut s.dy, -100.0..=100.0, " pt");
                        }
                    }
                }
                3 => {
                    let mut outline = fx.outline.is_some();
                    if crate::theme::checkbox(ui, &mut outline, RichText::new("Trazado").font(crate::theme::semibold(12.5))).changed() {
                        fx.outline = if outline { Some((Rgba::WHITE, 3.0)) } else { None };
                    }
                    if let Some((c, w)) = &mut fx.outline {
                        ui.horizontal(|ui| {
                            crate::colorui::edit(ui, c);
                            crate::theme::num_field!(ui, w, 0.5..=50.0, ui.add(crate::units::Num::new(w).range(0.5..=50.0).suffix(" pt")));
                        });
                    }
                }
                4 => {
                    let mut overlay = fx.color_overlay.is_some();
                    if crate::theme::checkbox(ui, &mut overlay, RichText::new("Superposición de color").font(crate::theme::semibold(12.5))).changed() {
                        fx.color_overlay = if overlay { Some(Rgba::hex(0x7B5CFF)) } else { None };
                    }
                    if let Some(c) = &mut fx.color_overlay {
                        crate::colorui::edit(ui, c);
                    }
                }
                _ => {
                    crate::theme::slider64(ui, "Desenfoque gaussiano", &mut fx.gaussian_blur, 0.0..=60.0, " pt");
                }
            }
        }
        if fx != before {
            fx.note_changes((&before, opacity, &vfx), (opacity, &vfx));
            self.live_edit("Efectos", |t| {
                if let Some(n) = t.doc.get_mut(id) {
                    n.effects = fx;
                }
            });
        }
    }

    pub(crate) fn panel_transform(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal;
        let Some(was) = self.box_fields() else {
            crate::theme::empty_state(ui, &pal, "Sin selección", "Selecciona un objeto para ver su posición y tamaño.");
            return;
        };
        let Some(tab) = self.tab() else { return };
        let u = format!(" {}", tab.doc.unit.short());
        let (mut x, mut y, mut w, mut h) = (was[0], was[1], was[2], was[3]);
        let mut changed = false;
        // The four fields share the card's width (labels in a narrow column), so the card never
        // grows past the sidebar.
        let (lw, gap) = (20.0, 6.0);
        let fw = ((ui.available_width() - 2.0 * lw - 3.0 * gap) / 2.0).max(56.0);
        egui::Grid::new("xf").num_columns(4).spacing([gap, 6.0]).min_col_width(0.0).show(ui, |ui| {
            let mut row = |ui: &mut egui::Ui, a: &str, va: &mut f64, b: &str, vb: &mut f64| {
                ui.add_sized([lw, 20.0], egui::Label::new(a));
                changed |= ui.add_sized([fw, 20.0], crate::units::Num::new(va).speed(0.5).max_decimals(2).suffix(u.clone())).changed();
                ui.add_sized([lw, 20.0], egui::Label::new(b));
                changed |= ui.add_sized([fw, 20.0], crate::units::Num::new(vb).speed(0.5).max_decimals(2).suffix(u.clone())).changed();
                ui.end_row();
            };
            row(ui, "X", &mut x, "Y", &mut y);
            row(ui, "An", &mut w, "Al", &mut h);
        });
        if changed {
            self.set_box_fields(was, [x, y, w, h]);
        }
        // The reference point (InDesign's proxy, in Pixelmator's look): the corner, side or
        // centre the fields measure from and that turning, flipping and scaling go round.
        ui.add_space(2.0);
        ui.horizontal(|ui| {
            if let Some(k) = ref_proxy(ui, &pal, self.settings.xf_ref) {
                self.settings.xf_ref = k;
                self.settings.save();
                let uv = self.settings.ref_uv();
                for d in &mut self.docs {
                    d.ref_uv = uv;
                    // A centre point moved by hand gives way to the one chosen here.
                    d.pivot = None;
                }
            }
            ui.vertical(|ui| {
                ui.label(RichText::new("Punto de referencia").size(11.0).color(pal.muted));
                ui.label(RichText::new(REF_NAMES[self.settings.xf_ref.min(8) as usize]).size(12.0).color(pal.ink));
                let mut each = self.settings.xf_each;
                let w = ui.available_width().min(170.0);
                if crate::theme::segmented(ui, &pal, &mut each, &[(false, "Selección"), (true, "Cada objeto")], w) {
                    self.settings.xf_each = each;
                    self.settings.save();
                }
            });
        });
        crate::theme::note(
            ui,
            if self.settings.xf_each {
                "Cada objeto gira, se voltea y cambia de tamaño desde su propio punto."
            } else {
                "La selección gira, se voltea y cambia de tamaño desde este punto."
            },
        );

        // Its rotation and its slant (one object: as they are; several: a change for all).
        let one = self.tab().and_then(|t| if t.sel.len() == 1 { t.first_selected().and_then(|n| n.xf()) } else { None });
        let (r0, k0) = one.map(|a| {
            let c = a.as_coeffs();
            let theta = c[1].atan2(c[0]);
            // The slant once the turn is taken off: x' = sx·x + k·y, y' = sy·y.
            let (cs, sn) = (theta.cos(), theta.sin());
            let k = cs * c[2] + sn * c[3];
            let sy = -sn * c[2] + cs * c[3];
            (theta.to_degrees(), if sy.abs() > 1e-9 { (k / sy).atan().to_degrees() } else { 0.0 })
        }).unwrap_or((0.0, 0.0));
        let (mut r, mut k) = (r0, k0);
        egui::Grid::new("xf-turn").num_columns(4).spacing([6.0, 6.0]).show(ui, |ui| {
            ui.label(RichText::new("Ángulo").size(12.0));
            if crate::theme::num_field!(ui, &mut r, -360.0..=360.0, ui.add(crate::units::Num::new(&mut r).range(-360.0..=360.0).speed(0.5).max_decimals(1).suffix("°"))).changed() {
                let d = (r - r0).to_radians();
                self.transform_selection("Rotar", &move |c| kurbo::Affine::translate(c.to_vec2()) * kurbo::Affine::rotate(d) * kurbo::Affine::translate(-c.to_vec2()));
            }
            ui.label(RichText::new("Inclinación").size(12.0)).tip("Deformación horizontal (el lado de arriba se desplaza respecto al de abajo)");
            if crate::theme::num_field!(ui, &mut k, -80.0..=80.0, ui.add(crate::units::Num::new(&mut k).range(-80.0..=80.0).speed(0.5).max_decimals(1).suffix("°"))).changed() {
                // The slant changed by itself, in the object's own frame (its turn kept).
                let theta = r0.to_radians();
                let dk = k.to_radians().tan() - k0.to_radians().tan();
                self.transform_selection("Inclinar", &move |c| {
                    let shear = kurbo::Affine::new([1.0, 0.0, dk, 1.0, 0.0, 0.0]);
                    kurbo::Affine::translate(c.to_vec2()) * kurbo::Affine::rotate(theta) * shear * kurbo::Affine::rotate(-theta) * kurbo::Affine::translate(-c.to_vec2())
                });
            }
            ui.end_row();
        });
        ui.horizontal(|ui| {
            let ctx = ui.ctx().clone();
            ui.label(RichText::new("Reflejar").size(12.0));
            for (icon, tip, a) in [("flip-horizontal-2", "Reflejo horizontal", Action::FlipH), ("flip-vertical-2", "Reflejo vertical", Action::FlipV), ("rotate-ccw", "Girar 90° a la izquierda", Action::Rotate(-90)), ("rotate-cw", "Girar 90° a la derecha", Action::Rotate(90))] {
                if icon_button(ui, &pal, icon, 26.0, false, tip).clicked() {
                    self.action(a, &ctx);
                }
            }
        });
    }

    pub(crate) fn panel_align(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal;
        let ctx = ui.ctx().clone();
        crate::theme::note(ui, "Un objeto se alinea al Lienzo; varios, entre sí.");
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
    /// A family's usual style (Regular, Roman or Book, else its first).
    pub(crate) fn plain_style(&self, fam: &str) -> String {
        let styles = self.fonts.styles(fam);
        styles.iter().find(|s| *s == "Regular" || *s == "Roman" || *s == "Book").cloned().or_else(|| styles.first().cloned()).unwrap_or_else(|| "Regular".into())
    }

    /// A family's name drawn in its own type (white, tinted when shown), made `budget` at a time.
    fn font_sample(&mut self, ctx: &egui::Context, fam: &str, budget: &mut usize) -> Option<egui::TextureHandle> {
        if let Some(t) = self.font_samples.get(fam) {
            return t.clone();
        }
        if *budget == 0 {
            return None;
        }
        *budget -= 1;
        let style = self.plain_style(fam);
        // Drawn from the font file read for it and let go (text.rs): the list never keeps
        // hundreds of fonts in memory, and a font that can't be drawn shows its name plainly.
        let tex = crate::text::sample_image(&self.fonts, fam, &style, 15.0 * ctx.pixels_per_point() as f64).map(|pm| {
            let img = egui::ColorImage::from_rgba_premultiplied([pm.width() as usize, pm.height() as usize], pm.data());
            ctx.load_texture(format!("font-sample-{fam}"), img, egui::TextureOptions::LINEAR)
        });
        self.font_samples.insert(fam.to_string(), tex.clone());
        tex
    }

    /// The families that answer what was typed: those starting with it first, then those with a
    /// word starting with it, then those whose initials it is (`tnr`: Times New Roman), then
    /// those holding it.
    fn find_fonts(&self, q: &str) -> Vec<String> {
        let q = q.trim().to_lowercase();
        let fams: Vec<&String> = self.fonts.families.keys().collect();
        if q.is_empty() {
            return fams.into_iter().cloned().collect();
        }
        let initials = |f: &str| f.split(|c: char| c.is_whitespace() || c == '-').filter_map(|w| w.chars().next()).collect::<String>().to_lowercase();
        let mut out: Vec<String> = vec![];
        let mut add = |f: &String| {
            if !out.contains(f) {
                out.push(f.clone());
            }
        };
        for f in &fams {
            if f.to_lowercase().starts_with(&q) {
                add(f);
            }
        }
        for f in &fams {
            if f.to_lowercase().split_whitespace().any(|w| w.starts_with(&q)) {
                add(f);
            }
        }
        for f in &fams {
            if q.chars().count() >= 2 && initials(f).starts_with(&q) {
                add(f);
            }
        }
        for f in &fams {
            if f.to_lowercase().contains(&q) {
                add(f);
            }
        }
        out
    }

    /// The fonts, Affinity's way: the family is a field to type in (a few letters or the
    /// initials find it at once; ↑ ↓ move, ↩ chooses, Esc leaves it as it was), its list shows
    /// each family in its own type, and the text shows the family under the pointer before it's
    /// chosen; then the styles.
    pub(crate) fn font_picker(&mut self, ui: &mut egui::Ui, cf: &CharFmt) -> Option<(String, String)> {
        let mut out = None;
        // The two pickers share the row's width; the family list is as tall as the window allows.
        let row = ui.available_width() - ui.spacing().item_spacing.x - 8.0;
        let (fw, sw) = ((row * 0.6).max(100.0), (row * 0.4).max(70.0));
        let tall = (ui.ctx().content_rect().height() - 220.0).clamp(200.0, 560.0);
        let id = ui.id().with("font-field");
        let (typed_id, open_id, hi_id, rect_id, orig_id) = (id.with("typed"), id.with("open"), id.with("hi"), id.with("list-rect"), id.with("orig"));
        let mut typed: Option<String> = ui.data(|d| d.get_temp(typed_id));
        let mut open: bool = ui.data(|d| d.get_temp(open_id)).unwrap_or(false);
        let mut hi: usize = ui.data(|d| d.get_temp(hi_id)).unwrap_or(0);
        // While the list is open it keeps to the family it opened with: the text shows each
        // family under the pointer, and following that would turn the name in the field into a
        // search (the list then shrank under the pointer and the click missed the font).
        let orig: Option<String> = ui.data(|d| d.get_temp(orig_id));
        let base = if open { orig.unwrap_or_else(|| cf.family.clone()) } else { cf.family.clone() };
        let shown = if self.fonts.has_family(&base) { base.clone() } else { format!("{base} (falta)") };
        let mut text = typed.clone().unwrap_or_else(|| shown.clone());
        let resp = ui.add(egui::TextEdit::singleline(&mut text).id(id).desired_width(fw).hint_text("Fuente"));
        let mut just_opened = false;
        if resp.gained_focus() {
            // The whole name chosen: typing replaces it.
            open = true;
            just_opened = true;
            typed = Some(text.clone());
            ui.data_mut(|d| d.insert_temp(orig_id, cf.family.clone()));
            if let Some(mut st) = egui::TextEdit::load_state(ui.ctx(), id) {
                let n = text.chars().count();
                st.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(n))));
                st.store(ui.ctx(), id);
            }
        }
        if resp.changed() {
            typed = Some(text.clone());
            open = true;
            hi = 0;
        }
        let q = typed.as_deref().filter(|t| *t != shown).unwrap_or("");
        let found = self.find_fonts(q);
        if found.is_empty() {
            hi = 0;
        } else {
            hi = hi.min(found.len() - 1);
        }
        let (down, up, enter, esc) = ui.input(|i| (i.key_pressed(egui::Key::ArrowDown), i.key_pressed(egui::Key::ArrowUp), i.key_pressed(egui::Key::Enter), i.key_pressed(egui::Key::Escape)));
        let mut moved_by_keys = false;
        if open && (resp.has_focus() || resp.lost_focus()) {
            if down && hi + 1 < found.len() {
                hi += 1;
                moved_by_keys = true;
            }
            if up && hi > 0 {
                hi -= 1;
                moved_by_keys = true;
            }
        }
        // With nothing typed the list opens at the family in use.
        if just_opened && q.is_empty() {
            hi = found.iter().position(|f| *f == base).unwrap_or(0);
        }
        let mut pick: Option<String> = None;
        let mut close = false;
        if open && resp.lost_focus() && enter {
            pick = found.get(hi).cloned();
        }
        if open && esc {
            close = true;
        }
        let mut hovered: Option<String> = None;
        if open && !found.is_empty() {
            let row_h = 26.0;
            let ctx = ui.ctx().clone();
            let (ink, muted, sel, hover) = (self.pal.ink, self.pal.muted, self.pal.sel, self.pal.hover);
            let list = egui::Popup::from_response(&resp).id(id.with("list")).open(true).width(fw.max(250.0)).show(|ui| {
                ui.set_min_width(fw.max(250.0));
                let mut area = egui::ScrollArea::vertical().id_salt(id.with("scroll")).max_height(tall).auto_shrink([false, true]);
                if just_opened || moved_by_keys {
                    // Keep the chosen row in sight.
                    let vis = (tall / row_h).floor().max(1.0) as usize;
                    let first: usize = ui.data(|d| d.get_temp(id.with("first"))).unwrap_or(0);
                    let top = if just_opened { hi.saturating_sub(vis / 2) } else if hi < first { hi } else if hi >= first + vis { hi + 1 - vis } else { first };
                    area = area.vertical_scroll_offset(top as f32 * (row_h + ui.spacing().item_spacing.y));
                }
                let mut budget = 6usize;
                area.show_rows(ui, row_h, found.len(), |ui, range| {
                    ui.data_mut(|d| d.insert_temp(id.with("first"), range.start));
                    for i in range {
                        let fam = &found[i];
                        let (r, rr) = ui.allocate_exact_size(egui::vec2(ui.available_width(), row_h), egui::Sense::click());
                        let on = i == hi || *fam == base;
                        if i == hi {
                            ui.painter().rect_filled(r, 6.0, sel);
                        } else if rr.hovered() {
                            ui.painter().rect_filled(r, 6.0, hover);
                        }
                        match self.font_sample(&ctx, fam, &mut budget) {
                            Some(tex) => {
                                let s = tex.size_vec2() / ctx.pixels_per_point();
                                let k = ((row_h - 4.0) / s.y).min((r.width() - 16.0) / s.x).min(1.0);
                                let img = egui::Rect::from_min_size(egui::pos2(r.left() + 8.0, r.center().y - s.y * k / 2.0), s * k);
                                ui.painter().image(tex.id(), img, egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)), if on { ink } else { ink.gamma_multiply(0.9) });
                            }
                            None => {
                                ui.painter().text(egui::pos2(r.left() + 8.0, r.center().y), egui::Align2::LEFT_CENTER, fam, egui::FontId::proportional(13.0), if on { ink } else { muted });
                                if !self.font_samples.contains_key(fam) {
                                    ctx.request_repaint();
                                }
                            }
                        }
                        let rr = rr.tip(fam);
                        if rr.hovered() {
                            hovered = Some(fam.clone());
                        }
                        if rr.clicked() {
                            pick = Some(fam.clone());
                        }
                    }
                });
            });
            if let Some(l) = list {
                ui.data_mut(|d| d.insert_temp(rect_id, l.response.rect));
            }
            // A press outside the field and the list closes it.
            // (The list's place is read first: asking egui for it while reading the pointer locked
            // it up — clicking a font froze PressCraft.)
            let list_rect: Option<egui::Rect> = ui.data(|d| d.get_temp(rect_id));
            let outside = ui.input(|i| i.pointer.any_pressed() && i.pointer.interact_pos().map(|p| !resp.rect.contains(p) && !list_rect.map(|r| r.contains(p)).unwrap_or(false)).unwrap_or(false));
            if outside && pick.is_none() {
                close = true;
            }
        }
        // The text shows the family under the pointer (or reached with the arrows).
        let preview = hovered.or_else(|| moved_by_keys.then(|| found.get(hi).cloned()).flatten());
        if let (Some(fam), true) = (preview, open && pick.is_none() && !close && !self.no_font_preview) {
            let style = self.plain_style(&fam);
            self.preview_font(&fam, &style);
        }
        if let Some(fam) = pick {
            self.end_font_preview();
            let style = self.plain_style(&fam);
            out = Some((fam, style));
            close = true;
        }
        if close {
            self.end_font_preview();
            // The fonts shown while choosing go (the one chosen stays).
            let chosen = out.as_ref().map(|(f, _)| f.clone());
            self.release_unused_fonts(chosen.as_deref());
            open = false;
            typed = None;
            ui.data_mut(|d| d.remove::<String>(orig_id));
            ui.memory_mut(|m| m.surrender_focus(id));
        }
        ui.data_mut(|d| {
            d.insert_temp(open_id, open);
            d.insert_temp(hi_id, hi);
            match &typed {
                Some(t) => {
                    d.insert_temp(typed_id, t.clone());
                }
                None => d.remove::<String>(typed_id),
            }
        });
        let styles = self.fonts.styles(&cf.family);
        // An entry pressed through Accessibility (FontCraft chooses a style this way) is taken
        // first: when the menu is pressed again in the same moment to close it, egui closes the
        // list before its entries answer, and the choice was lost. The entries' ids are the
        // previous frame's, as the request names them.
        let ids_key = ui.id().with("font-style-entries");
        #[cfg(not(target_os = "android"))]
        {
            let before: Vec<(egui::Id, String)> = ui.data(|d| d.get_temp(ids_key)).unwrap_or_default();
            if let Some((_, s)) = before.iter().find(|(id, _)| ui.input(|i| i.has_accesskit_action_request(*id, egui::accesskit::Action::Click))) {
                out = Some((cf.family.clone(), s.clone()));
            }
        }
        let mut entries: Vec<(egui::Id, String)> = vec![];
        crate::theme::combo("font-style").width(sw).selected_text(&cf.style).show_ui(ui, |ui| {
            for s in styles {
                let r = ui.selectable_label(s == cf.style, &s);
                entries.push((r.id, s.clone()));
                if r.clicked() && out.is_none() {
                    out = Some((cf.family.clone(), s));
                }
            }
        });
        if !entries.is_empty() {
            ui.data_mut(|d| d.insert_temp(ids_key, entries));
        }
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
        if crate::theme::num_field!(ui, &mut size, 1.0..=1296.0, ui.add(crate::units::Num::new(&mut size).range(1.0..=1296.0).speed(0.2).suffix(" pt"))).changed() {
            self.format_text("Tamaño", &move |f| f.size = size);
        }
        let mut col = cf.color;
        if crate::colorui::edit(ui, &mut col) {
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
            if icon_button(ui, &pal, icon, 26.0, on, &crate::keys::os(tip)).clicked() {
                let ctx = ui.ctx().clone();
                self.action([Action::Bold, Action::Italic, Action::Underline, Action::Strike][k].clone(), &ctx);
            }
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
        let mut edit_p: Option<String> = None;
        let mut edit_c: Option<(Option<String>, bool)> = None;
        for (name, cf) in &paras {
            let (r, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 24.0), Sense::click_and_drag());
            // Dragged onto a text (chosen or not), it gives its paragraphs this style.
            crate::dropstyle::source(&resp, crate::dropstyle::StyleDrop::ParaStyle(name.clone()));
            let on = current.as_deref() == Some(name.as_str());
            if on {
                ui.painter().rect_filled(r, CornerRadius::same(5), pal.accent_soft);
            } else if resp.hovered() {
                ui.painter().rect_filled(r, CornerRadius::same(5), pal.hover);
            }
            crate::icons::paint(ui, "pilcrow", Rect::from_center_size(egui::pos2(r.left() + 10.0, r.center().y), Vec2::splat(12.0)), pal.muted);
            ui.painter().text(egui::pos2(r.left() + 24.0, r.center().y), egui::Align2::LEFT_CENTER, name, egui::FontId::proportional(12.5), pal.ink);
            ui.painter().text(egui::pos2(r.right() - 6.0, r.center().y), egui::Align2::RIGHT_CENTER, format!("{} {:.0}", cf.family, cf.size), egui::FontId::proportional(10.5), pal.faint);
            if resp.double_clicked() {
                edit_p = Some(name.clone());
            } else if resp.clicked() {
                apply_p = Some(name.clone());
            }
        }
        // The styles' actions on the text at the caret or selected (Pixelmator's buttons under
        // a list; dimmed without a text).
        let now = ui.input(|i| i.time);
        let has_text = current.is_some();
        ui.add_space(2.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            ui.add_enabled_ui(has_text, |ui| {
                for (icon, k, tip) in [("plus", 0u8, "Nuevo estilo de párrafo"), ("square-pen", 1, "Actualizar estilo de párrafo"), ("trash-2", 2, "Eliminar estilo de párrafo"), ("eraser", 3, "Borrar modificaciones")] {
                    if crate::theme::icon_button(ui, &pal, icon, 24.0, false, tip).clicked() {
                        self.text_style_action(k, now);
                    }
                }
            });
            if crate::theme::icon_button(ui, &pal, "settings-2", 24.0, false, "Opciones de estilo de párrafo…").clicked() {
                edit_p = Some(current.clone().unwrap_or_else(|| "[Párrafo básico]".into()));
            }
        });
        ui.add_space(6.0);
        crate::studio::section(ui, &pal, "Estilos de carácter");
        let mut apply_c = None;
        for name in &chars {
            let r = ui.selectable_label(false, format!("A  {name}")).interact(Sense::drag());
            crate::dropstyle::source(&r, crate::dropstyle::StyleDrop::CharStyle(name.clone()));
            if r.double_clicked() {
                edit_c = Some((Some(name.clone()), false));
            } else if r.clicked() {
                apply_c = Some(name.clone());
            }
        }
        let char_now = has_text && self.current_char_fmt().char_style.is_some();
        ui.add_space(2.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            ui.add_enabled_ui(has_text, |ui| {
                if crate::theme::icon_button(ui, &pal, "plus", 24.0, false, "Nuevo estilo de carácter").clicked() {
                    self.text_style_action(4, now);
                }
            });
            ui.add_enabled_ui(char_now, |ui| {
                if crate::theme::icon_button(ui, &pal, "square-pen", 24.0, false, "Actualizar estilo de carácter").clicked() {
                    self.text_style_action(5, now);
                }
                if crate::theme::icon_button(ui, &pal, "trash-2", 24.0, false, "Eliminar estilo de carácter").clicked() {
                    self.text_style_action(6, now);
                }
            });
            if crate::theme::icon_button(ui, &pal, "type", 24.0, false, "Estilo de carácter vacío: solo cambia lo que marques").clicked() {
                edit_c = Some((None, true));
            }
            if crate::theme::icon_button(ui, &pal, "settings-2", 24.0, false, "Opciones de estilo de carácter…").clicked() {
                edit_c = Some((None, false));
            }
        });
        crate::theme::note(ui, "Arrastra un estilo a un texto para aplicárselo.");
        if let Some(n) = apply_p {
            self.apply_para_style(&n);
        }
        if let Some(n) = apply_c {
            self.apply_char_style(&n);
        }
        if let Some(n) = edit_p {
            self.open_para_style_editor(Some(n), false);
        }
        if let Some((n, new)) = edit_c {
            self.open_char_style_editor(n, new);
        }
    }

    pub(crate) fn panel_glyphs(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal;
        // Its own font (or the text's) and a set of characters (Unicode blocks).
        let key_font = egui::Id::new("glyphs-font");
        let key_sub = egui::Id::new("glyphs-subset");
        let chosen: Option<String> = ui.data(|d| d.get_temp::<Option<String>>(key_font)).flatten();
        let old_sub: usize = ui.data(|d| d.get_temp(key_sub)).unwrap_or(0);
        let mut subset = old_sub;
        let mut pick = chosen.clone();
        let text_fam = self.current_char_fmt().family;
        let families = self.fonts.family_names();
        let w = ui.available_width();
        egui::Grid::new("glyphs-pick").num_columns(2).spacing([6.0, 4.0]).show(ui, |ui| {
            ui.label(RichText::new("Fuente").size(12.0));
            let shown = pick.clone().unwrap_or_else(|| format!("{text_fam} (la del texto)"));
            crate::theme::combo("glyphs-font").width((w - 80.0).max(100.0)).selected_text(shown).show_ui(ui, |ui| {
                if ui.selectable_label(pick.is_none(), "La del texto").clicked() {
                    pick = None;
                }
                for f in &families {
                    if ui.selectable_label(pick.as_deref() == Some(f.as_str()), f).clicked() {
                        pick = Some(f.clone());
                    }
                }
            });
            ui.end_row();
            ui.label(RichText::new("Subconjunto").size(12.0));
            crate::theme::combo("glyphs-subset").width((w - 80.0).max(100.0)).selected_text(GLYPH_SUBSETS[subset.min(GLYPH_SUBSETS.len() - 1)].0).show_ui(ui, |ui| {
                for (i, (name, _)) in GLYPH_SUBSETS.iter().enumerate() {
                    ui.selectable_value(&mut subset, i, *name);
                }
            });
            ui.end_row();
        });
        if pick != chosen {
            ui.data_mut(|d| d.insert_temp::<Option<String>>(key_font, pick.clone()));
        }
        if subset != old_sub {
            ui.data_mut(|d| d.insert_temp(key_sub, subset));
            self.glyph_tex = None;
        }
        let fam = pick.unwrap_or(text_fam);
        if fam != self.glyph_family {
            self.glyph_family = fam.clone();
            self.glyph_tex = None;
        }
        small_label(ui, &pal, &self.glyph_family);
        crate::theme::note(ui, "Un clic escribe el glifo en el texto que editas o, si no editas ninguno, lo pone en el Lienzo.");
        let cell = 30.0f32;
        let cols = ((ui.available_width()) / cell).floor().max(1.0) as usize;
        if self.glyph_tex.as_ref().map(|g| g.2 != cols).unwrap_or(true) {
            if let Some(font) = self.fonts.face(&self.glyph_family, "Regular") {
                let ranges = GLYPH_SUBSETS[subset.min(GLYPH_SUBSETS.len() - 1)].1;
                let chars: Vec<char> = font.chars(20_000).into_iter().filter(|c| ranges.iter().any(|(a, b)| (*a..=*b).contains(&(*c as u32)))).take(if subset == 0 { 400 } else { 900 }).collect();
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
                // The glyph under the pointer, large, at once (FontCraft's preview): beside the
                // palette, with the font's lines.
                if !resp.is_pointer_button_down_on() {
                    self.glyph_hover_preview(ui, *ch, cr);
                }
                if resp.clicked() {
                    if self.tab().map(|t| t.text.is_some()).unwrap_or(false) {
                        self.type_text(&ch.to_string());
                    } else if let Some(tab) = self.tab() {
                        // No text being edited: the symbol goes on the page, as a new artistic
                        // text in the middle of the view (more clicks add to it; Esc ends it).
                        let (page, pt) = self.page_point(tab, self.canvas_rect.center());
                        self.create_art_text(page, pt);
                        self.type_text(&ch.to_string());
                    }
                }
            }
        }
        let _ = Color32::WHITE;
    }

    /// The glyph `ch` of the palette's font at 150 points with its lines (ascender, cap height,
    /// x-height, baseline, descender) and its code, in a card beside the palette (left of it),
    /// level with the cell `cell`. Drawn in its own layer, on top, not taking the pointer.
    fn glyph_hover_preview(&mut self, ui: &egui::Ui, ch: char, cell: Rect) {
        let pal = self.pal;
        let Some(font) = self.fonts.face(&self.glyph_family, "Regular") else { return };
        let side = 190.0f32;
        let ctx = ui.ctx().clone();
        let ppp = ctx.pixels_per_point();
        // The picture, made once per glyph (kept while the pointer stays on it).
        let key = egui::Id::new(("glyph-hover", self.glyph_family.clone(), ch as u32, pal.dark));
        let tex: Option<egui::TextureHandle> = ctx.data(|d| d.get_temp(key));
        let em = side * 0.58;
        let base = side * 0.70;
        let tex = tex.or_else(|| {
            let px = (side * ppp).ceil() as u32;
            let mut pm = tiny_skia::Pixmap::new(px, px)?;
            let gs = font.shape(&ch.to_string());
            let g = gs.first()?;
            let path = font.glyph_path(g.gid)?;
            let mut paint = tiny_skia::Paint { anti_alias: true, ..Default::default() };
            paint.set_color(tiny_skia::Color::WHITE);
            let x = (side - g.adv as f32 * em) / 2.0;
            let t = tiny_skia::Transform::from_row(em * ppp, 0.0, 0.0, em * ppp, x * ppp, base * ppp);
            pm.fill_path(&path, &paint, tiny_skia::FillRule::Winding, t, None);
            let img = egui::ColorImage::from_rgba_premultiplied([px as usize, px as usize], pm.data());
            let tex = ctx.load_texture(format!("glyph-hover-{}", ch as u32), img, egui::TextureOptions::LINEAR);
            ctx.data_mut(|d| d.insert_temp(key, tex.clone()));
            Some(tex)
        });
        let Some(tex) = tex else { return };
        let pad = 12.0f32;
        let outer = Vec2::new(side + 2.0 * pad, side + 2.0 * pad + 38.0);
        let panel = ui.max_rect();
        let screen = ctx.content_rect();
        // Beside the palette on the side with room (over the Lienzo, never over the panels).
        let right = panel.right() + 18.0 + outer.x <= screen.right() && panel.center().x < screen.center().x;
        let x = if right { panel.right() + 18.0 } else { panel.left() - outer.x - 18.0 };
        let pos = egui::pos2(x, (cell.center().y - outer.y / 2.0).clamp(screen.top() + 4.0, screen.bottom() - outer.y - 4.0));
        let (cap, xh, asc, desc) = (font.cap as f32, font.xheight as f32, font.ascent as f32, font.descent as f32);
        let family = self.glyph_family.clone();
        egui::Area::new(egui::Id::new("glyph-hover-preview")).order(egui::Order::Tooltip).fixed_pos(pos).interactable(false).show(&ctx, |ui| {
            egui::Frame::new()
                .fill(pal.card)
                .stroke(egui::Stroke::new(1.0, pal.line))
                .corner_radius(12)
                .inner_margin(pad)
                .shadow(ui.style().visuals.popup_shadow)
                .show(ui, |ui| {
                    let (r, _) = ui.allocate_exact_size(Vec2::splat(side), Sense::hover());
                    let p = ui.painter();
                    // The font's lines, faint, with their names.
                    for (y_em, name) in [(asc, "Ascendente"), (cap, "Mayúsculas"), (xh, "Altura x"), (0.0, "Línea base"), (-desc, "Descendente")] {
                        let y = r.top() + base - y_em * em;
                        if y < r.top() || y > r.bottom() {
                            continue;
                        }
                        let strong = y_em == 0.0;
                        p.line_segment([egui::pos2(r.left(), y), egui::pos2(r.right(), y)], egui::Stroke::new(1.0, if strong { pal.accent.gamma_multiply(0.8) } else { pal.line }));
                        p.text(egui::pos2(r.right() - 2.0, y - 1.0), egui::Align2::RIGHT_BOTTOM, name, egui::FontId::proportional(8.5), pal.muted);
                    }
                    p.image(tex.id(), r, Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)), pal.ink);
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new(ch.to_string()).size(18.0).color(pal.ink));
                        ui.vertical(|ui| {
                            ui.label(egui::RichText::new(format!("U+{:04X}", ch as u32)).font(crate::theme::semibold(12.0)).color(pal.ink));
                            ui.label(egui::RichText::new(family).size(11.0).color(pal.muted));
                        });
                    });
                });
        });
    }

    pub(crate) fn panel_wrap(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal;
        let Some((id, mode, off)) = self.tab().and_then(|t| t.first_selected()).map(|n| (n.id, n.wrap, n.wrap_offset)) else {
            crate::theme::empty_state(ui, &pal, "Sin selección", "Selecciona un objeto para que el texto lo rodee.");
            return;
        };
        let (mut m, mut o) = (mode, off);
        crate::theme::segmented(ui, &pal, &mut m, &[(WrapMode::None, "Ninguno"), (WrapMode::Box, "Cuadro"), (WrapMode::Jump, "Saltar")], ui.available_width());
        ui.horizontal(|ui| {
            ui.label("Desplazamiento");
            crate::theme::num_field!(ui, &mut o, 0.0..=200.0, ui.add(crate::units::Num::new(&mut o).range(0.0..=200.0).suffix(" pt")));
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

/// The names of Transformar's reference points, across and down.
pub const REF_NAMES: [&str; 9] = ["Arriba a la izquierda", "Arriba al centro", "Arriba a la derecha", "Centro a la izquierda", "Centro", "Centro a la derecha", "Abajo a la izquierda", "Abajo al centro", "Abajo a la derecha"];

/// The reference point picker: a box with its corners, the middles of its sides and its centre
/// (InDesign's proxy, drawn as Pixelmator's controls); the chosen one filled. Returns a new one.
pub fn ref_proxy(ui: &mut egui::Ui, pal: &crate::theme::Pal, current: u8) -> Option<u8> {
    let size = 56.0;
    let (r, resp) = ui.allocate_exact_size(egui::Vec2::splat(size), egui::Sense::click());
    let p = ui.painter();
    p.rect_filled(r, 8.0, pal.field);
    let inner = r.shrink(11.0);
    p.rect_stroke(inner, 2.0, egui::Stroke::new(1.0, pal.line), egui::StrokeKind::Middle);
    p.line_segment([egui::pos2(inner.center().x, inner.top()), egui::pos2(inner.center().x, inner.bottom())], egui::Stroke::new(0.6, pal.line));
    p.line_segment([egui::pos2(inner.left(), inner.center().y), egui::pos2(inner.right(), inner.center().y)], egui::Stroke::new(0.6, pal.line));
    let at = |k: u8| egui::pos2(inner.left() + (k % 3) as f32 * inner.width() / 2.0, inner.top() + (k / 3) as f32 * inner.height() / 2.0);
    let hover = resp.hover_pos();
    let mut picked = None;
    for k in 0..9u8 {
        let c = at(k);
        let hot = hover.is_some_and(|h| h.distance(c) <= 8.0);
        if k == current {
            p.circle_filled(c, 5.0, pal.accent);
            p.circle_filled(c, 1.8, egui::Color32::WHITE);
        } else {
            p.circle(c, if hot { 4.5 } else { 3.5 }, pal.card, egui::Stroke::new(1.2, if hot { pal.accent } else { pal.muted }));
        }
        if resp.clicked() && hover.is_some_and(|h| h.distance(c) <= 9.0) {
            picked = Some(k);
        }
    }
    resp.tip("Elige desde qué esquina, lado o centro se miden la posición y el tamaño, y alrededor de qué punto se gira y se voltea");
    picked.filter(|k| *k != current)
}
