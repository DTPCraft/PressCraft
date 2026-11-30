//! «Formas y figuras»: one tool for every shape, the way Pixelmator Pro presents its shapes and
//! symbols — by collection, with a large picker showing the chosen shape — and Affinity's range
//! of shapes. The same list (collection chips, then each shape one under another with its icon,
//! name and what it is) opens from the tools bar and from the options' picker. The options are set
//! apart in Pixelmator's cards: the shape's own settings, Fill and Outline with their switches,
//! and «Restablecer estilo».

use crate::app::App;
use crate::model::{Geom, Kind, Node, Paint, Rgba, ShapeData, StrokeStyle};
use crate::theme::{chevron, Dir, Pal};
use crate::tools::{collection_of, info, Tool, COLLECTIONS};
use eframe::egui::{self, Align2, Color32, CornerRadius, FontId, Rect, RichText, Sense, Stroke, Vec2};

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
                ui.label(RichText::new("Esta biblioteca no tiene formas todavía: elige una forma en el Lienzo y pulsa «Añadir la selección» en «Mis formas».").size(11.5).color(pal.muted));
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

    /// The options of «Formas y figuras», in Pixelmator Pro's cards.
    pub(crate) fn forms_options(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal;
        let tool = self.tool();
        let inf = info(tool);
        // The shape picker: the chosen shape with its collection; it opens the browser.
        let (r, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 48.0), Sense::click());
        let open = egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&resp));
        let fill = if pal.dark { Color32::from_white_alpha(if resp.hovered() || open { 16 } else { 9 }) } else { Color32::from_black_alpha(if resp.hovered() || open { 14 } else { 7 }) };
        ui.painter().rect_filled(r, CornerRadius::same(10), fill);
        ui.painter().rect_stroke(r, CornerRadius::same(10), Stroke::new(1.0, if pal.dark { Color32::from_white_alpha(16) } else { Color32::from_black_alpha(16) }), egui::StrokeKind::Inside);
        let total: usize = COLLECTIONS.iter().map(|c| c.tools.len()).sum();
        let mine: usize = self.settings.shape_libs.iter().map(|l| l.shapes.len()).sum();
        let count = if mine > 0 { format!("{} formas y figuras", total + mine) } else { format!("{total} formas y figuras") };
        if let (Some(us), Some((l, _))) = (self.user_shape().cloned(), self.shape_opts.user) {
            // One of the person's own shapes.
            crate::shapelib::paint_icon(ui.painter(), Rect::from_center_size(egui::pos2(r.left() + 24.0, r.center().y), Vec2::splat(30.0)), &us, pal.ink);
            ui.painter().text(egui::pos2(r.left() + 48.0, r.top() + 17.0), Align2::LEFT_CENTER, &us.name, crate::theme::semibold(13.0), pal.ink);
            let lib = self.settings.shape_libs.get(l as usize).map(|x| x.name.clone()).unwrap_or_default();
            ui.painter().text(egui::pos2(r.left() + 48.0, r.top() + 33.0), Align2::LEFT_CENTER, format!("{lib} · {count}"), FontId::proportional(11.0), pal.muted);
        } else {
            crate::icons::paint(ui, inf.icon, Rect::from_center_size(egui::pos2(r.left() + 24.0, r.center().y), Vec2::splat(28.0)), pal.ink);
            ui.painter().text(egui::pos2(r.left() + 48.0, r.top() + 17.0), Align2::LEFT_CENTER, inf.name, crate::theme::semibold(13.0), pal.ink);
            let coll = collection_of(tool).map(|i| COLLECTIONS[i].name).unwrap_or("");
            ui.painter().text(egui::pos2(r.left() + 48.0, r.top() + 33.0), Align2::LEFT_CENTER, format!("{coll} · {count}"), FontId::proportional(11.0), pal.muted);
        }
        chevron(ui.painter(), egui::pos2(r.right() - 16.0, r.center().y), 9.0, Dir::Down, pal.muted);
        let resp = if open { resp } else { resp.on_hover_text("Elegir otra forma o figura, por colección (tus bibliotecas al final)") };
        let mut pick = None;
        // As tall as the window allows: a whole collection shows without scrolling.
        let tall = (ui.ctx().content_rect().height() - 150.0).max(300.0);
        let (user, libs) = (self.shape_opts.user, self.settings.shape_libs.clone());
        egui::Popup::menu(&resp).show(|ui| {
            ui.set_width(320.0);
            pick = forms_list(ui, &pal, tool, user, &libs, egui::Id::new("forms-browser"), 320.0, tall);
            if pick.is_some() {
                ui.close();
            }
        });
        if let Some(p) = pick {
            self.apply_form_pick(p);
        }
        // The shape's own settings.
        crate::theme::section(ui, &pal, "Ajustes", None, |ui| self.form_settings(ui, tool));
        // The person's own shapes, kept from the canvas (Pixelmator's «Añadir a las formas»).
        crate::theme::fold_section(ui, &pal, "forms-mine", "Mis formas", true, |ui| self.libraries_card(ui));
        // Fill and outline, each with its switch.
        let mut fill_on = !self.fill.is_none();
        let fill_was = fill_on;
        crate::theme::section(ui, &pal, "Relleno", Some(&mut fill_on), |ui| self.panel_fill(ui));
        if fill_on != fill_was {
            let key = egui::Id::new("forms-last-fill");
            if fill_on {
                self.fill = ui.data(|d| d.get_temp::<Paint>(key)).unwrap_or(Paint::Solid(Rgba::hex(0x7B5CFF)));
            } else {
                let last = self.fill.clone();
                ui.data_mut(|d| d.insert_temp(key, last));
                self.fill = Paint::None;
            }
            self.apply_paint_to_selection(true);
        }
        let mut stroke_on = !self.stroke.paint.is_none();
        let stroke_was = stroke_on;
        crate::theme::section(ui, &pal, "Trazado", Some(&mut stroke_on), |ui| self.panel_outline(ui));
        if stroke_on != stroke_was {
            let key = egui::Id::new("forms-last-stroke");
            if stroke_on {
                self.stroke.paint = ui.data(|d| d.get_temp::<Paint>(key)).unwrap_or(Paint::Solid(Rgba::hex(0x1D1D1F)));
                if self.stroke.width <= 0.0 {
                    self.stroke.width = 1.0;
                }
            } else {
                let last = self.stroke.paint.clone();
                ui.data_mut(|d| d.insert_temp(key, last));
                self.stroke.paint = Paint::None;
            }
            self.apply_paint_to_selection(false);
        }
        ui.add_space(6.0);
        if ui.add_sized(Vec2::new(ui.available_width(), 24.0), egui::Button::new("Restablecer estilo")).on_hover_text("Relleno violeta y trazado negro de 1 pt").clicked() {
            self.fill = Paint::Solid(Rgba::hex(0x7B5CFF));
            self.stroke = StrokeStyle::solid(Rgba::hex(0x1D1D1F), 1.0);
            self.apply_paint_to_selection(true);
            self.apply_paint_to_selection(false);
        }
    }

    /// The chosen shape's own settings, with sliders; they also change the selected shapes of
    /// the same kind.
    fn form_settings(&mut self, ui: &mut egui::Ui, tool: Tool) {
        let pal = self.pal;
        let ids = self.tab().map(|t| t.sel.clone()).unwrap_or_default();
        use crate::theme::pslider;
        match tool {
            Tool::Rect | Tool::Rect3 => {
                // How the corners are cut, for new rectangles and the chosen ones.
                ui.label(egui::RichText::new("Tipo de esquina").size(11.5).color(pal.muted));
                if let Some(k) = crate::palettes::corner_picker(ui, &pal, Some(self.shape_opts.corner)) {
                    self.shape_opts.corner = k;
                    self.live_edit("Tipo de esquina", |t| {
                        for id in &ids {
                            if let Some(Node { kind: Kind::Shape(ShapeData { geom: Geom::Rect { ck, .. }, .. }), .. }) = t.doc.get_mut(*id) {
                                *ck = (k != crate::model::CornerKind::Rounded).then_some([k; 4]);
                            }
                        }
                    });
                }
                let mut r = self.shape_opts.radius;
                if pslider(ui, "Esquinas redondeadas", &mut r, 0.0..=200.0, " pt", 1, false).changed() {
                    self.shape_opts.radius = r;
                    self.live_edit("Esquinas", |t| {
                        for id in &ids {
                            if let Some(Node { kind: Kind::Shape(ShapeData { geom: Geom::Rect { r: rr, rc, .. }, .. }), .. }) = t.doc.get_mut(*id) {
                                *rr = r;
                                *rc = None;
                            }
                        }
                    });
                }
            }
            Tool::Polygon => {
                pslider(ui, "Lados", &mut self.shape_opts.sides, 3..=32, "", 0, false);
            }
            Tool::Star => {
                pslider(ui, "Puntas", &mut self.shape_opts.star_points, 3..=32, "", 0, false);
                pslider(ui, "Radio interior", &mut self.shape_opts.inner, 0.1..=0.95, "", 2, false);
            }
            Tool::Shape(k) => {
                if let Some(p) = k.param() {
                    let mut v = self.shape_opts.preset[k.idx()];
                    if pslider(ui, p.label, &mut v, p.min..=p.max, p.suffix, if p.whole { 0 } else { 1 }, false).changed() {
                        let v = if p.whole { v.round() } else { v };
                        self.shape_opts.preset[k.idx()] = v;
                        self.live_edit(p.label, |t| {
                            for id in &ids {
                                if let Some(Node { kind: Kind::Shape(ShapeData { geom: Geom::Preset { kind, a, .. }, .. }), .. }) = t.doc.get_mut(*id) {
                                    if *kind == k {
                                        *a = v;
                                    }
                                }
                            }
                        });
                    }
                } else {
                    ui.label(RichText::new("Esta figura no tiene ajustes: arrástrala para darle tamaño.").size(11.5).color(pal.muted));
                }
            }
            _ => {
                ui.label(RichText::new("Arrastra para dibujarla; con Mayús guarda las proporciones.").size(11.5).color(pal.muted));
            }
        }
        let mut w = self.stroke.width;
        if pslider(ui, "Grosor del trazado", &mut w, 0.0..=50.0, " pt", 1, false).changed() {
            self.stroke.width = w;
            self.live_edit("Grosor de trazo", |t| {
                for id in &ids {
                    if let Some(Node { kind: Kind::Shape(s), .. }) = t.doc.get_mut(*id) {
                        s.stroke.width = w;
                    }
                }
            });
        }
        ui.label(RichText::new(crate::keys::os("Mayús guarda las proporciones; ⌥ dibuja desde el centro.")).size(11.0).color(pal.muted));
    }
}
