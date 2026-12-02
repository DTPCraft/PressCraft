//! «Formas y figuras»: one tool for every shape, the way Pixelmator Pro presents its shapes and
//! symbols — by collection, with a large picker showing the chosen shape — and Affinity's range
//! of shapes. The same list (collection chips, then each shape one under another with its icon,
//! name and what it is) opens from the tools bar and from the options' picker. The options are set
//! apart in Pixelmator's cards: the shape's own settings, Fill and Outline with their switches,
//! and «Restablecer estilo».

use crate::app::App;
use crate::model::Kind;
use crate::theme::Pal;
use crate::tools::{collection_of, info, Tool, COLLECTIONS};
use eframe::egui::{self, Align2, Color32, CornerRadius, FontId, Rect, RichText, Sense, Vec2};

/// A collection chip: a small capsule, the chosen one in the accent colour.
fn chip(ui: &mut egui::Ui, pal: &Pal, label: &str, on: bool) -> bool {
    let font = FontId::proportional(11.5);
    let g = ui.painter().layout_no_wrap(label.to_string(), font.clone(), pal.ink);
    let (r, resp) = ui.allocate_exact_size(Vec2::new(g.size().x + 16.0, 20.0), Sense::click());
    let radius = CornerRadius::same(10);
    if on {
        ui.painter().rect_filled(r, radius, pal.accent);
    } else {
        crate::theme::capsule_track(ui.painter(), r, pal);
        if resp.hovered() {
            ui.painter().rect_filled(r, radius, pal.hover);
        }
    }
    let c = if on { Color32::WHITE } else if resp.hovered() { pal.ink } else { pal.muted };
    ui.painter().text(r.center(), Align2::CENTER_CENTER, label, font, c);
    resp.clicked()
}

/// What was picked in the shapes list: one of its shapes, or one of the person's own (library,
/// shape).
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum FormPick {
    Tool(Tool),
    User(u16, u16),
}

/// The shapes by collection: chips to show all or one collection, then each shape on its own row
/// with its icon (drawn from its outline), name and what it is; the person's libraries follow
/// the collections. Returns the shape clicked.
#[allow(clippy::too_many_arguments)]
pub fn forms_list(ui: &mut egui::Ui, pal: &Pal, current: Tool, user: Option<(u16, u16)>, libs: &[crate::shapelib::UserLibrary], key: egui::Id, width: f32, max_h: f32) -> Option<FormPick> {
    forms_list_as(ui, pal, current, user, libs, key, width, max_h, false)
}

/// The shapes list; `grid`: a chosen collection as pictures too (the tool's options).
#[allow(clippy::too_many_arguments)]
pub fn forms_list_as(ui: &mut egui::Ui, pal: &Pal, current: Tool, user: Option<(u16, u16)>, libs: &[crate::shapelib::UserLibrary], key: egui::Id, width: f32, max_h: f32, grid: bool) -> Option<FormPick> {
    let current = if user.is_some() { Tool::Move } else { current };
    let mut filter: Option<usize> = ui.data(|d| d.get_temp::<Option<usize>>(key)).unwrap_or_else(|| user.map(|(l, _)| COLLECTIONS.len() + l as usize).or_else(|| collection_of(current)));
    if filter.is_some_and(|f| f >= COLLECTIONS.len() + libs.len()) {
        filter = None;
    }
    ui.allocate_ui(Vec2::new(width, 0.0), |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);
            if chip(ui, pal, "Todas", filter.is_none()) {
                filter = None;
            }
            for (i, c) in COLLECTIONS.iter().enumerate() {
                if chip(ui, pal, c.name, filter == Some(i)) {
                    filter = Some(i);
                }
            }
            for (i, l) in libs.iter().enumerate() {
                if chip(ui, pal, &l.name, filter == Some(COLLECTIONS.len() + i)) {
                    filter = Some(COLLECTIONS.len() + i);
                }
            }
        });
    });
    ui.data_mut(|d| d.insert_temp(key, filter));
    ui.add_space(4.0);
    let mut pick = None;
    // A pop-up keeps last frame's size and a scroll area never grows past the room it is given:
    // asking for the whole list's height (measured last frame) lets the pop-up grow to it.
    let prev = ui.data(|d| d.get_temp::<f32>(key.with("need"))).unwrap_or(0.0);
    let out = egui::ScrollArea::vertical().id_salt(key.with("scroll")).max_height(max_h).min_scrolled_height(prev.min(max_h).max(64.0)).auto_shrink([true, true]).show(ui, |ui| {
        ui.spacing_mut().item_spacing = Vec2::new(0.0, 1.0);
        if filter.is_none() {
            // «Todas»: every collection as a grid of its icons (the name and what it does show
            // on hover), so all 75 fit without scrolling, as Pixelmator Pro's shape browser.
            let cell = 40.0;
            let per_row = ((width / cell).floor() as usize).max(1);
            // The person's own libraries first, then the collections.
            for (li, lib) in libs.iter().enumerate() {
                if lib.shapes.is_empty() {
                    continue;
                }
                ui.add_space(5.0);
                ui.label(RichText::new(&lib.name).font(crate::theme::semibold(11.0)).color(pal.muted));
                ui.add_space(2.0);
                for (ri, row) in lib.shapes.chunks(per_row).enumerate() {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::ZERO;
                        for (k, s) in row.iter().enumerate() {
                            let si = ri * per_row + k;
                            let (r, resp) = ui.allocate_exact_size(Vec2::splat(cell), Sense::click());
                            let on = user == Some((li as u16, si as u16));
                            if on {
                                ui.painter().rect_filled(r.shrink(2.0), CornerRadius::same(8), pal.sel);
                            } else if resp.hovered() {
                                ui.painter().rect_filled(r.shrink(2.0), CornerRadius::same(8), pal.hover);
                            }
                            crate::shapelib::paint_icon(ui.painter(), Rect::from_center_size(r.center(), Vec2::splat(24.0)), s, if on || resp.hovered() { pal.ink } else { pal.muted });
                            if resp.on_hover_text(&s.name).clicked() {
                                pick = Some(FormPick::User(li as u16, si as u16));
                            }
                        }
                    });
                }
            }
            for c in COLLECTIONS {
                ui.add_space(5.0);
                ui.label(RichText::new(c.name).font(crate::theme::semibold(11.0)).color(pal.muted));
                ui.add_space(2.0);
                for row in c.tools.chunks(per_row) {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::ZERO;
                        for t in row {
                            let inf = info(*t);
                            let (r, resp) = ui.allocate_exact_size(Vec2::splat(cell), Sense::click());
                            let on = current == *t;
                            if on {
                                ui.painter().rect_filled(r.shrink(2.0), CornerRadius::same(8), pal.sel);
                            } else if resp.hovered() {
                                ui.painter().rect_filled(r.shrink(2.0), CornerRadius::same(8), pal.hover);
                            }
                            crate::icons::paint(ui, inf.icon, Rect::from_center_size(r.center(), Vec2::splat(22.0)), if on || resp.hovered() { pal.ink } else { pal.muted });
                            let resp = resp.on_hover_text(format!("{} — {}", inf.name, crate::keys::os(crate::toolstrip::about(*t))));
                            if resp.clicked() {
                                pick = Some(FormPick::Tool(*t));
                            }
                        }
                    });
                }
            }
            return;
        }
        // One of the person's libraries: its shapes, one under another.
        if let Some(li) = filter.and_then(|f| f.checked_sub(COLLECTIONS.len())) {
            let Some(lib) = libs.get(li) else { return };
            if lib.shapes.is_empty() {
                ui.label(RichText::new("Esta biblioteca no tiene formas todavía: elige una forma en el Lienzo y pulsa «Añadir la selección» en «Mis formas».").size(11.0).color(pal.muted));
            }
            for (si, s) in lib.shapes.iter().enumerate() {
                let (r, resp) = ui.allocate_exact_size(Vec2::new(width, 38.0), Sense::click());
                let on = user == Some((li as u16, si as u16));
                if on {
                    ui.painter().rect_filled(r, CornerRadius::same(8), pal.sel);
                } else if resp.hovered() {
                    ui.painter().rect_filled(r, CornerRadius::same(8), pal.hover);
                }
                crate::shapelib::paint_icon(ui.painter(), Rect::from_center_size(egui::pos2(r.left() + 20.0, r.center().y), Vec2::splat(24.0)), s, if on || resp.hovered() { pal.ink } else { pal.muted });
                ui.painter().text(egui::pos2(r.left() + 42.0, r.top() + 12.0), Align2::LEFT_CENTER, &s.name, crate::theme::semibold(12.5), pal.ink);
                ui.painter().text(egui::pos2(r.left() + 42.0, r.top() + 27.0), Align2::LEFT_CENTER, &lib.name, FontId::proportional(11.0), pal.muted);
                if resp.clicked() {
                    pick = Some(FormPick::User(li as u16, si as u16));
                }
            }
            return;
        }
        // One collection as pictures (the options' list): its shapes in rows of icons, the
        // chosen one marked, each one's name and what it is on hover.
        if grid {
            let cell = 40.0;
            let per_row = ((width / cell).floor() as usize).max(1);
            for (i, c) in COLLECTIONS.iter().enumerate() {
                if filter.is_some_and(|f| f != i) {
                    continue;
                }
                for row in c.tools.chunks(per_row) {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::ZERO;
                        for t in row {
                            let inf = info(*t);
                            let (r, resp) = ui.allocate_exact_size(Vec2::splat(cell), Sense::click());
                            let on = current == *t;
                            if on {
                                ui.painter().rect_filled(r.shrink(2.0), CornerRadius::same(8), pal.sel);
                            } else if resp.hovered() {
                                ui.painter().rect_filled(r.shrink(2.0), CornerRadius::same(8), pal.hover);
                            }
                            crate::icons::paint(ui, inf.icon, Rect::from_center_size(r.center(), Vec2::splat(22.0)), if on || resp.hovered() { pal.ink } else { pal.muted });
                            if resp.on_hover_text(format!("{} — {}", inf.name, crate::keys::os(crate::toolstrip::about(*t)))).clicked() {
                                pick = Some(FormPick::Tool(*t));
                            }
                        }
                    });
                }
            }
            return;
        }
        for (i, c) in COLLECTIONS.iter().enumerate() {
            if filter.is_some_and(|f| f != i) {
                continue;
            }
            for t in c.tools {
                let inf = info(*t);
                let (r, resp) = ui.allocate_exact_size(Vec2::new(width, 38.0), Sense::click());
                let on = current == *t;
                if on {
                    ui.painter().rect_filled(r, CornerRadius::same(8), pal.sel);
                } else if resp.hovered() {
                    ui.painter().rect_filled(r, CornerRadius::same(8), pal.hover);
                }
                crate::icons::paint(ui, inf.icon, Rect::from_center_size(egui::pos2(r.left() + 20.0, r.center().y), Vec2::splat(22.0)), if on || resp.hovered() { pal.ink } else { pal.muted });
                ui.painter().text(egui::pos2(r.left() + 42.0, r.top() + 12.0), Align2::LEFT_CENTER, inf.name, crate::theme::semibold(12.5), pal.ink);
                ui.painter().text(egui::pos2(r.left() + 42.0, r.top() + 27.0), Align2::LEFT_CENTER, crate::keys::os(crate::toolstrip::about(*t)), FontId::proportional(11.0), pal.muted);
                if resp.clicked() {
                    pick = Some(FormPick::Tool(*t));
                }
            }
        }
    });
    // How tall the whole list wants to be, so whoever shows it can make room (the tools bar's
    // list moves up as far as it needs).
    let need = out.content_size.y;
    if (need - prev).abs() > 0.5 {
        ui.data_mut(|d| d.insert_temp(key.with("need"), need));
        ui.ctx().request_repaint();
    }
    pick
}

impl App {
    /// A shape picked in the list: one of the collections', or one of the person's own (drawn by
    /// the shapes tool).
    pub(crate) fn apply_form_pick(&mut self, p: FormPick) {
        match p {
            FormPick::Tool(t) => {
                self.shape_opts.user = None;
                self.set_tool(t);
            }
            FormPick::User(l, i) => {
                self.shape_opts.user = Some((l, i));
                if !matches!(self.tool(), Tool::Shape(_)) {
                    self.set_tool(Tool::Shape(crate::model::ShapeKind::ALL[0]));
                }
            }
        }
    }

    /// The options of «Formas y figuras»: the shapes as a list of pictures by collection (all of
    /// them with «Todas»), then the chosen shape's own settings, then the person's own shapes.
    /// Fill, stroke and effects aren't here: the Relleno and Trazado tools and the Selección
    /// have them.
    pub(crate) fn forms_options(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal;
        let tool = self.tool();
        let (user, libs) = (self.shape_opts.user, self.settings.shape_libs.clone());
        let mut pick = None;
        crate::theme::section(ui, &pal, "Formas y figuras", None, |ui| {
            let w = ui.available_width();
            pick = forms_list_as(ui, &pal, tool, user, &libs, egui::Id::new("forms-inline"), w, 100_000.0, true);
        });
        if let Some(p) = pick {
            self.apply_form_pick(p);
        }
        let tool = self.tool();
        let name = if self.shape_opts.user.is_some() { "Ajustes de la forma".to_string() } else { format!("Ajustes · {}", info(tool).name) };
        // A chosen shape of the same kind shows (and takes) its own settings.
        let target = self.tab().and_then(|t| t.first_selected()).and_then(|n| match &n.kind {
            Kind::Shape(s) if crate::figures::tool_for_geom(&s.geom).is_some_and(|t| t == tool || (matches!(t, Tool::Rect) && tool == Tool::Rect3) || (matches!(t, Tool::Ellipse) && tool == Tool::Ellipse3)) => Some((n.id, s.geom.clone())),
            _ => None,
        });
        crate::theme::section(ui, &pal, &name, None, |ui| {
            if self.shape_opts.user.is_some() {
                ui.label(RichText::new("Una forma de tus bibliotecas: arrástrala en el Lienzo para darle tamaño.").size(11.0).color(pal.muted));
            } else {
                self.figure_settings(ui, tool, target);
            }
        });
        // The person's own shapes, kept from the canvas (Pixelmator's «Añadir a las formas»).
        crate::theme::fold_section(ui, &pal, "forms-mine", "Mis formas", false, |ui| self.libraries_card(ui));
    }

}
