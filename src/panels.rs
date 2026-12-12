//! The toolbar (studio switcher and frequent commands), the context toolbar (the current tool's
//! options) and the left column (tools, colour chips and, in Layout, the Pages panel).

use crate::app::{App, ColorTarget, Persona};
use crate::menus::Action;
use crate::model::*;
use crate::theme::{icon_button, Pal};
use crate::tools::{info, Tool};
use eframe::egui::{self, Align2, Color32, CornerRadius, FontId, Rect, RichText, Sense, Stroke, Vec2};
use crate::theme::Tip;

impl App {
    /// The current tool's options.
    pub fn context_bar(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal;
        let tool = self.tool();
        let ctx = ui.ctx().clone();
        let mut act: Option<Action> = None;
        // The tool's options wrap inside the Tools sidebar (its name is the sidebar's heading).
        ui.set_max_width(ui.available_width());
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
            let _ = (info(tool), Rect::NOTHING, &pal);
            match tool {
                Tool::Move | Tool::Node => {
                    self.transform_fields(ui);
                    sep(ui, &pal);
                    for (icon, tip, a) in [
                        ("align-start-vertical", "Alinear a la izquierda", Action::AlignObjects(crate::menus::AlignTo::Left)),
                        ("align-center-vertical", "Centrar horizontalmente", Action::AlignObjects(crate::menus::AlignTo::HCenter)),
                        ("align-end-vertical", "Alinear a la derecha", Action::AlignObjects(crate::menus::AlignTo::Right)),
                        ("align-start-horizontal", "Alinear arriba", Action::AlignObjects(crate::menus::AlignTo::Top)),
                        ("align-center-horizontal", "Centrar verticalmente", Action::AlignObjects(crate::menus::AlignTo::VCenter)),
                        ("align-end-horizontal", "Alinear abajo", Action::AlignObjects(crate::menus::AlignTo::Bottom)),
                    ] {
                        if icon_button(ui, &pal, icon, 26.0, false, tip).clicked() {
                            act = Some(a);
                        }
                    }
                    sep(ui, &pal);
                    for (icon, tip, a) in [("flip-horizontal-2", "Voltear horizontal", Action::FlipH), ("flip-vertical-2", "Voltear vertical", Action::FlipV), ("rotate-ccw", "Rotar 90° a la izquierda", Action::Rotate(-90)), ("rotate-cw", "Rotar 90° a la derecha", Action::Rotate(90)), ("bring-to-front", "Traer al frente", Action::Arrange(2)), ("send-to-back", "Enviar detrás", Action::Arrange(-2))] {
                        if icon_button(ui, &pal, icon, 26.0, false, tip).clicked() {
                            act = Some(a);
                        }
                    }
                    let shapes = self.tab().map(|t| t.selected().iter().filter(|n| matches!(n.kind, Kind::Shape(_))).count()).unwrap_or(0);
                    if shapes >= 2 {
                        sep(ui, &pal);
                        use crate::booleans::BoolOp as B;
                        for (icon, tip, a) in [("squares-unite", "Añadir", B::Add), ("squares-subtract", "Sustraer", B::Subtract), ("squares-intersect", "Intersección", B::Intersect), ("squares-exclude", "Excluir", B::Xor)] {
                            if icon_button(ui, &pal, icon, 26.0, false, tip).clicked() {
                                act = Some(Action::Boolean(a));
                            }
                        }
                    }
                    if tool == Tool::Node {
                        sep(ui, &pal);
                        if ui.button("Crear contornos").clicked() {
                            act = Some(Action::CreateOutlines);
                        }
                        if ui.button("Cerrar curva").clicked() {
                            act = Some(Action::ClosePath);
                        }
                    }
                }
                Tool::Pen | Tool::Pencil | Tool::VBrush | Tool::Line | Tool::Rect | Tool::Ellipse | Tool::Polygon | Tool::Star | Tool::Shape(_) | Tool::Fill | Tool::Gradient | Tool::Knife => {
                    self.paint_chips(ui, 22.0);
                    ui.label(RichText::new("Grosor").size(12.0));
                    let mut w = self.stroke.width;
                    if crate::theme::num_field!(ui, &mut w, 0.0..=200.0, ui.add(crate::units::Num::new(&mut w).range(0.0..=200.0).speed(0.1).suffix(" pt"))).changed() {
                        self.stroke.width = w;
                        let ids = self.tab().map(|t| t.sel.clone()).unwrap_or_default();
                        self.live_edit("Grosor de trazo", |t| {
                            for id in &ids {
                                if let Some(Node { kind: Kind::Shape(s), .. }) = t.doc.get_mut(*id) {
                                    s.stroke.width = w;
                                }
                            }
                        });
                    }
                    match tool {
                        Tool::Rect => {
                            let mut kind = self.shape_opts.corner;
                            let offered = self.tab().map(|t| CornerKind::offered(&t.doc.library)).unwrap_or_else(|| CornerKind::ALL.to_vec());
                            crate::theme::combo("bar-corner-kind").width(110.0).selected_text(kind.name()).show_ui(ui, |ui| {
                                for k in offered {
                                    ui.selectable_value(&mut kind, k, k.name());
                                }
                            });
                            // Which corners get it: each one on its own, or all four.
                            let mut mask = self.shape_opts.corners;
                            ui.spacing_mut().item_spacing.x = 2.0;
                            for (i, tip) in [(0usize, "Arriba a la izquierda"), (1, "Arriba a la derecha"), (2, "Abajo a la derecha"), (3, "Abajo a la izquierda")] {
                                let (r, resp) = ui.allocate_exact_size(Vec2::new(18.0, 18.0), egui::Sense::click());
                                let on = mask[i];
                                ui.painter().rect_filled(r, 4.0, if on { pal.sel } else if resp.hovered() { pal.hover } else { pal.field });
                                // A corner mark pointing where that corner is.
                                let c = r.center();
                                let (dx, dy) = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)][i];
                                let corner = c + Vec2::new(dx * 4.5, dy * 4.5);
                                let col = if on { pal.accent } else { pal.muted };
                                ui.painter().line_segment([corner, corner - Vec2::new(dx * 7.0, 0.0)], egui::Stroke::new(1.6, col));
                                ui.painter().line_segment([corner, corner - Vec2::new(0.0, dy * 7.0)], egui::Stroke::new(1.6, col));
                                if resp.tip(format!("{tip}: recibe el tipo de esquina")).clicked() {
                                    mask[i] = !mask[i];
                                    if !mask.iter().any(|m| *m) {
                                        mask = [true; 4];
                                    }
                                }
                            }
                            ui.spacing_mut().item_spacing.x = 6.0;
                            let mask_changed = mask != self.shape_opts.corners;
                            self.shape_opts.corners = mask;
                            if kind != self.shape_opts.corner || mask_changed {
                                self.shape_opts.corner = kind;
                                let ids = self.tab().map(|t| t.sel.clone()).unwrap_or_default();
                                self.live_edit("Tipo de esquina", |t| {
                                    for id in &ids {
                                        if let Some(Node { kind: Kind::Shape(ShapeData { geom: Geom::Rect { ck, .. }, .. }), .. }) = t.doc.get_mut(*id) {
                                            let mut nk = ck.unwrap_or([CornerKind::Rounded; 4]);
                                            for i in 0..4 {
                                                if mask[i] {
                                                    nk[i] = kind;
                                                }
                                            }
                                            *ck = nk.iter().any(|k| *k != CornerKind::Rounded).then_some(nk);
                                        }
                                    }
                                });
                            }
                            ui.label(RichText::new("Esquinas").size(12.0));
                            let mut r = self.shape_opts.radius;
                            if crate::theme::num_field!(ui, &mut r, 0.0..=1000.0, ui.add(crate::units::Num::new(&mut r).range(0.0..=1000.0).suffix(" pt"))).changed() {
                                self.shape_opts.radius = r;
                                let ids = self.tab().map(|t| t.sel.clone()).unwrap_or_default();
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
                            ui.label(RichText::new("Lados").size(12.0));
                            crate::theme::num_field!(ui, &mut self.shape_opts.sides, 3..=64, ui.add(crate::units::Num::new(&mut self.shape_opts.sides).range(3..=64)));
                        }
                        Tool::Star => {
                            ui.label(RichText::new("Puntas").size(12.0));
                            crate::theme::num_field!(ui, &mut self.shape_opts.star_points, 3..=64, ui.add(crate::units::Num::new(&mut self.shape_opts.star_points).range(3..=64)));
                            crate::theme::pslider_sized(ui, 150.0, "Radio interior", &mut self.shape_opts.inner, 0.1..=0.95, "", 2, false);
                        }
                        Tool::Shape(k) => {
                            if let Some(p) = k.param() {
                                ui.label(RichText::new(p.label).size(12.0));
                                let mut v = self.shape_opts.preset[k.idx()];
                                let speed = if p.whole { 0.1 } else { (p.max - p.min) / 200.0 };
                                let dv = crate::units::Num::new(&mut v).range(p.min..=p.max).speed(speed).max_decimals(if p.whole { 0 } else { 1 }).suffix(p.suffix);
                                if ui.add(dv).changed() {
                                    let v = if p.whole { v.round() } else { v };
                                    self.shape_opts.preset[k.idx()] = v;
                                    // Also reshapes the selected shapes of the same kind.
                                    let ids = self.tab().map(|t| t.sel.clone()).unwrap_or_default();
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
                            }
                        }
                        Tool::VBrush => {
                            ui.label(RichText::new("Pincel").size(12.0));
                            crate::theme::num_field!(ui, &mut self.shape_opts.vbrush_width, 0.5..=200.0, ui.add(crate::units::Num::new(&mut self.shape_opts.vbrush_width).range(0.5..=200.0).suffix(" pt")));
                        }
                        Tool::Gradient => {
                        }
                        _ => {}
                    }
                }
                Tool::ArtText | Tool::FrameText => self.text_bar(ui),
                Tool::RectFrame | Tool::EllipseFrame => {
                    if ui.button("Colocar imagen…").clicked() {
                        act = Some(Action::Place);
                    }
                    for (label, f) in [("Llenar", crate::menus::Fit::FillProportional), ("Encajar", crate::menus::Fit::FitProportional), ("Centrar", crate::menus::Fit::Center)] {
                        if ui.button(label).clicked() {
                            act = Some(Action::FitContent(f));
                        }
                    }
                }
                Tool::MarqueeRect | Tool::MarqueeEllipse | Tool::Lasso | Tool::PolyLasso | Tool::Wand => {
                    use crate::raster::SelOp;
                    let mut op = self.sel_opts.op;
                    crate::theme::segmented(ui, &pal, &mut op, &[(SelOp::New, "Nueva"), (SelOp::Add, "Añadir"), (SelOp::Subtract, "Restar"), (SelOp::Intersect, "Intersecar")], 290.0);
                    self.sel_opts.op = op;
                    ui.label(RichText::new("Desvanecer").size(12.0));
                    crate::theme::num_field!(ui, &mut self.sel_opts.feather, 0.0..=250.0, ui.add(crate::units::Num::new(&mut self.sel_opts.feather).range(0.0..=250.0).suffix(" px")));
                    if tool == Tool::Wand {
                        ui.label(RichText::new("Tolerancia").size(12.0));
                        crate::theme::num_field!(ui, &mut self.sel_opts.tolerance, 0.0..=255.0, ui.add(crate::units::Num::new(&mut self.sel_opts.tolerance).range(0.0..=255.0)));
                        crate::theme::checkbox(ui, &mut self.sel_opts.contiguous, "Contiguo");
                    }
                    if ui.button("Invertir").clicked() {
                        act = Some(Action::SelectInverse);
                    }
                    if ui.button("Deseleccionar").clicked() {
                        act = Some(Action::Deselect);
                    }
                }
                Tool::Crop => {
                    let objects = matches!(self.persona, crate::app::Persona::Vector | crate::app::Persona::Layout);
                    if ui.add_enabled(self.crop.is_some(), egui::Button::new("Aplicar")).tip(if objects { "Recorta los objetos al área arrastrada" } else { "Recorta al área arrastrada" }).clicked() {
                        act = Some(Action::ApplyCrop);
                    }
                    if ui.add_enabled(self.crop.is_some(), egui::Button::new("Cancelar")).clicked() {
                        self.crop = None;
                    }
                }
                Tool::Bucket => {
                    self.fg_bg_chips(ui);
                    ui.label(RichText::new("Tolerancia").size(12.0));
                    crate::theme::num_field!(ui, &mut self.sel_opts.tolerance, 0.0..=255.0, ui.add(crate::units::Num::new(&mut self.sel_opts.tolerance).range(0.0..=255.0)));
                    crate::theme::checkbox(ui, &mut self.sel_opts.contiguous, "Contiguo");
                }
                t if crate::tools::is_pixel_brush(t) => {
                    if !matches!(t, Tool::Eraser | Tool::Blur | Tool::Sharpen | Tool::Smudge | Tool::Dodge | Tool::Burn | Tool::Sponge) {
                        self.fg_bg_chips(ui);
                    }
                    let b = &mut self.brush;
                    ui.label(RichText::new("Tamaño").size(12.0));
                    crate::theme::num_field!(ui, &mut b.size, 1.0..=2500.0, ui.add(crate::units::Num::new(&mut b.size).range(1.0..=2500.0).suffix(" px")));
                    if t != Tool::PixelPencil {
                        ui.label(RichText::new("Dureza").size(12.0));
                        let mut h = b.hardness * 100.0;
                        if crate::theme::num_field!(ui, &mut h, 0.0..=100.0, ui.add(crate::units::Num::new(&mut h).range(0.0..=100.0).suffix(" %"))).changed() {
                            b.hardness = h / 100.0;
                        }
                    }
                    if matches!(t, Tool::Blur | Tool::Sharpen | Tool::Smudge | Tool::Dodge | Tool::Burn | Tool::Sponge) {
                        ui.label(RichText::new("Intensidad").size(12.0));
                        let mut s = b.strength * 100.0;
                        if crate::theme::num_field!(ui, &mut s, 1.0..=100.0, ui.add(crate::units::Num::new(&mut s).range(1.0..=100.0).suffix(" %"))).changed() {
                            b.strength = s / 100.0;
                        }
                    } else {
                        ui.label(RichText::new("Opacidad").size(12.0));
                        let mut o = b.opacity * 100.0;
                        if crate::theme::num_field!(ui, &mut o, 1.0..=100.0, ui.add(crate::units::Num::new(&mut o).range(1.0..=100.0).suffix(" %"))).changed() {
                            b.opacity = o / 100.0;
                        }
                        ui.label(RichText::new("Flujo").size(12.0));
                        let mut f = b.flow * 100.0;
                        if crate::theme::num_field!(ui, &mut f, 1.0..=100.0, ui.add(crate::units::Num::new(&mut f).range(1.0..=100.0).suffix(" %"))).changed() {
                            b.flow = f / 100.0;
                        }
                    }
                    if t == Tool::Clone {
                        if self.clone_src.is_some() { ui.label(RichText::new("Origen definido").size(12.0).color(pal.muted)); }
                    }
                }
                Tool::Zoom | Tool::Hand => {
                    for (label, a) in [("Encajar", Action::FitPage), ("Pliego", Action::FitSpread), ("100 %", Action::ActualSize), ("Acercar", Action::ZoomIn), ("Alejar", Action::ZoomOut)] {
                        if ui.button(label).clicked() {
                            act = Some(a);
                        }
                    }
                }
                Tool::Eyedropper => {
                    self.paint_chips(ui, 22.0);
                }
                _ => {}
            }
        });
        if let Some(a) = act {
            self.action(a, &ctx);
        }
    }

    /// X, Y, W, H of the selection in document units: one object's own box (its first corner
    /// and its sides, turned or slanted with it), several objects' box round them.
    pub(crate) fn box_fields(&self) -> Option<[f64; 4]> {
        let tab = self.tab()?;
        let (f, b) = tab.sel_box()?;
        let k = tab.doc.unit.pts(tab.doc.dpi);
        let z = tab.zero_of(tab.sel_page().unwrap_or(tab.page));
        let uv = self.settings.ref_uv();
        let corner = f * kurbo::Point::new(b.x0 + uv.x * b.width(), b.y0 + uv.y * b.height());
        let side = |v: kurbo::Vec2| (f * (kurbo::Point::ZERO + v) - f * kurbo::Point::ZERO).hypot();
        Some([(corner.x - z.x) / k, (corner.y - z.y) / k, side(kurbo::Vec2::new(b.width(), 0.0)) / k, side(kurbo::Vec2::new(0.0, b.height())) / k])
    }

    /// Moves and sizes the selection to new box fields (see `box_fields`).
    pub(crate) fn set_box_fields(&mut self, was: [f64; 4], now: [f64; 4]) {
        let Some(tab) = self.tab() else { return };
        let Some((f, b)) = tab.sel_box() else { return };
        if now[2] <= 0.0 || now[3] <= 0.0 {
            return;
        }
        let k = tab.doc.unit.pts(tab.doc.dpi);
        let (sx, sy) = (if was[2] > 1e-9 { now[2] / was[2] } else { 1.0 }, if was[3] > 1e-9 { now[3] / was[3] } else { 1.0 });
        // The new box keeps the reference point where it is.
        let uv = self.settings.ref_uv();
        let round_ref = |b: kurbo::Rect| {
            let (rx, ry) = (b.x0 + uv.x * b.width(), b.y0 + uv.y * b.height());
            let (nw, nh) = (b.width() * sx, b.height() * sy);
            kurbo::Rect::new(rx - uv.x * nw, ry - uv.y * nh, rx - uv.x * nw + nw, ry - uv.y * nh + nh)
        };
        let nb = round_ref(b);
        let sel = tab.selected();
        // Each object from its own reference point.
        if self.settings.xf_each && sel.len() > 1 {
            let moved = kurbo::Affine::translate(((now[0] - was[0]) * k, (now[1] - was[1]) * k));
            let plans: Vec<(u64, kurbo::Affine)> = sel
                .iter()
                .filter_map(|n| {
                    let (fi, bi) = n.own_box()?;
                    if fi.determinant().abs() < 1e-12 {
                        return None;
                    }
                    let gbi = if fi != kurbo::Affine::IDENTITY { n.local_bounds().map(|lb| n.vfx.warped_box(lb)).unwrap_or(bi) } else { n.geom_page_bounds().unwrap_or(bi) };
                    Some((n.id, moved * fi * crate::tools::outline_resize(gbi, bi, round_ref(bi)) * fi.inverse()))
                })
                .collect();
            self.live_edit("Transformar", |t| {
                for (id, m) in &plans {
                    if let Some(n) = t.doc.get_mut(*id) {
                        crate::tools::resize_node(n, *m, true);
                    }
                }
            });
            return;
        }
        let gb = if sel.len() == 1 && f != kurbo::Affine::IDENTITY {
            sel[0].local_bounds().map(|lb| sel[0].vfx.warped_box(lb)).unwrap_or(b)
        } else {
            sel.iter().filter_map(|n| n.geom_page_bounds()).reduce(|a, c| a.union(c)).unwrap_or(b)
        };
        let moved = kurbo::Affine::translate(((now[0] - was[0]) * k, (now[1] - was[1]) * k));
        let m = moved * f * crate::tools::outline_resize(gb, b, nb) * f.inverse();
        let ids = tab.sel.clone();
        self.live_edit("Transformar", |t| {
            for id in &ids {
                if let Some(n) = t.doc.get_mut(*id) {
                    crate::tools::resize_node(n, m, true);
                }
            }
        });
    }

    /// X, Y, W, H of the selection in document units.
    fn transform_fields(&mut self, ui: &mut egui::Ui) {
        let Some(was) = self.box_fields() else {
            ui.label(RichText::new("Nada seleccionado").size(12.0).color(self.pal.muted));
            return;
        };
        let Some(tab) = self.tab() else { return };
        let suffix = format!(" {}", tab.doc.unit.short());
        let mut now = was;
        let mut changed = false;
        for (label, i) in [("X", 0usize), ("Y", 1), ("An", 2), ("Al", 3)] {
            ui.label(RichText::new(label).size(11.0).color(self.pal.muted));
            changed |= crate::theme::num_field!(ui, &mut now[i], ui.add(crate::units::Num::new(&mut now[i]).speed(0.5).max_decimals(2).suffix(suffix.clone()))).changed();
        }
        if changed {
            self.set_box_fields(was, now);
        }
    }

    /// The fill and stroke chips (click picks which one the Color panel edits).
    pub fn paint_chips(&mut self, ui: &mut egui::Ui, size: f32) {
        let pal = self.pal;
        // The chosen object's fill and stroke when there is one, else the ones new objects get.
        let (shown_fill, shown_stroke) = self
            .tab()
            .and_then(|t| t.first_selected())
            .and_then(|n| match &n.kind {
                Kind::Shape(s) => Some((s.fill.clone(), s.stroke.clone())),
                _ => None,
            })
            .unwrap_or_else(|| (self.fill.clone(), self.stroke.clone()));
        let (rect, _) = ui.allocate_exact_size(Vec2::new(size * 1.7, size * 1.25), Sense::hover());
        let fill_r = Rect::from_min_size(rect.min, Vec2::splat(size));
        let stroke_r = Rect::from_min_size(rect.min + Vec2::new(size * 0.7, size * 0.25), Vec2::splat(size));
        let order = if self.color_target == ColorTarget::Fill { [(stroke_r, false), (fill_r, true)] } else { [(fill_r, true), (stroke_r, false)] };
        for (r, is_fill) in order {
            let resp = ui.interact(r, ui.id().with(("chip", is_fill)), Sense::click_and_drag()).tip(if is_fill { "Relleno (arrástralo a un objeto para aplicarlo)" } else { "Trazo (arrástralo a un objeto para aplicarlo)" });
            // Dragged onto any object of the canvas, it gives it this fill or stroke.
            crate::dropstyle::source(&resp, if is_fill { crate::dropstyle::StyleDrop::Fill(shown_fill.clone()) } else { crate::dropstyle::StyleDrop::Stroke(shown_stroke.clone()) });
            if is_fill {
                crate::theme::paint_chip(ui.painter(), r, &shown_fill, 4.0);
            } else {
                crate::theme::paint_chip(ui.painter(), r, &shown_stroke.paint, 4.0);
                if !shown_stroke.paint.is_none() {
                    ui.painter().rect_filled(r.shrink(size * 0.28), 2.0, pal.card);
                }
            }
            // The one being edited is the one in front (no border round it).
            if resp.clicked() {
                self.color_target = if is_fill { ColorTarget::Fill } else { ColorTarget::Stroke };
                self.show_panel(0);
            }
        }
    }

    /// Main and secondary colour chips (Pixel).
    pub fn fg_bg_chips(&mut self, ui: &mut egui::Ui) {
        let (rect, _) = ui.allocate_exact_size(Vec2::new(36.0, 26.0), Sense::hover());
        let fg_r = Rect::from_min_size(rect.min, Vec2::splat(18.0));
        let bg_r = Rect::from_min_size(rect.min + Vec2::new(12.0, 8.0), Vec2::splat(18.0));
        crate::theme::paint_chip(ui.painter(), bg_r, &Paint::Solid(self.bg), 3.0);
        crate::theme::paint_chip(ui.painter(), fg_r, &Paint::Solid(self.fg), 3.0);
        let resp = ui.interact(rect, ui.id().with("fgbg"), Sense::click()).tip("Color principal y secundario (X los intercambia, D restablece)");
        if resp.clicked() {
            self.show_panel(0);
        }
        if resp.double_clicked() {
            std::mem::swap(&mut self.fg, &mut self.bg);
        }
    }

    /// «Lienzo vertical» / «Lienzo apaisado»: every Lienzo turned that way, in one step.
    pub(crate) fn turn_lienzos(&mut self, landscape: bool) {
        let differs = self.tab().is_some_and(|t| t.doc.pages.iter().chain(t.doc.masters.iter()).any(|p| crate::actions::orientation_of(p) == Some(!landscape)));
        if differs {
            self.edit(if landscape { "Lienzo apaisado" } else { "Lienzo vertical" }, |t| {
                crate::actions::set_orientation(&mut t.doc, landscape);
                t.need_fit = true;
            });
        }
    }

    pub(crate) fn pages_panel(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal;
        let ctx = ui.ctx().clone();
        let mut act: Option<Action> = None;
        // The orientation of every Lienzo: the current Lienzo's shown (none when it's square).
        let now = self.tab().and_then(|t| t.pages().get(t.page)).and_then(crate::actions::orientation_of);
        let mut orient: Option<bool> = None;
        ui.horizontal(|ui| {
            ui.label(RichText::new("Lienzos").font(crate::theme::semibold(13.0)).color(pal.ink));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if icon_button(ui, &pal, "file-minus", 22.0, false, "Borrar este Lienzo").clicked() {
                    act = Some(Action::DeletePage);
                }
                if icon_button(ui, &pal, "copy", 22.0, false, "Duplicar Lienzo").clicked() {
                    act = Some(Action::DuplicatePage);
                }
                if icon_button(ui, &pal, "file-plus", 22.0, false, "Nuevo Lienzo").clicked() {
                    act = Some(Action::AddPage);
                }
                ui.add_space(4.0);
                if icon_button(ui, &pal, "lienzo-apaisado", 22.0, now == Some(true), "Lienzo apaisado\nTodos los Lienzos, más anchos que altos").clicked() {
                    orient = Some(true);
                }
                if icon_button(ui, &pal, "lienzo-vertical", 22.0, now == Some(false), "Lienzo vertical\nTodos los Lienzos, más altos que anchos").clicked() {
                    orient = Some(false);
                }
            });
        });
        if let Some(l) = orient {
            self.turn_lienzos(l);
        }
        let masters_view = self.tab().map(|t| t.masters_view).unwrap_or(false);
        ui.horizontal(|ui| {
            let mut mv = masters_view;
            crate::theme::segmented(ui, &pal, &mut mv, &[(false, "Lienzos"), (true, "Maestros")], ui.available_width());
            if mv != masters_view {
                act = Some(Action::MasterView);
            }
        });
        ui.add_space(4.0);
        egui::ScrollArea::vertical().id_salt("pages-scroll").auto_shrink(false).show(ui, |ui| {
            let Some(ai) = (!self.docs.is_empty()).then_some(self.active) else { return };
            let count = self.docs[ai].pages().len();
            let w = ui.available_width();
            let facing = self.docs[ai].doc.facing && !masters_view;
            let thumb_w = if facing { (w - 6.0) / 2.0 } else { (w * 0.62).min(120.0) };
            let mut i = 0;
            let mut budget = 2;
            while i < count {
                let pair: Vec<usize> = if facing { if i == 0 { vec![0] } else { (i..(i + 2).min(count)).collect() } } else { vec![i] };
                ui.horizontal(|ui| {
                    if facing && i == 0 {
                        ui.add_space(thumb_w + 6.0);
                    } else if !facing {
                        ui.add_space((w - thumb_w) / 2.0 - 4.0);
                    }
                    for &pi in &pair {
                        let tex = self.page_thumb(&ctx, pi, &mut budget);
                        let tab = &self.docs[ai];
                        let pg = &tab.pages()[pi];
                        let h = thumb_w * (pg.h / pg.w) as f32;
                        let (r, resp) = ui.allocate_exact_size(Vec2::new(thumb_w, h + 16.0), Sense::click());
                        let img_r = Rect::from_min_size(r.min, Vec2::new(thumb_w, h));
                        ui.painter().rect_filled(img_r, 0.0, Color32::WHITE);
                        if let Some(t) = tex {
                            ui.painter().image(t.id(), img_r, Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)), Color32::WHITE);
                        }
                        let on = tab.page == pi;
                        ui.painter().rect_stroke(img_r, 0.0, Stroke::new(if on { 2.0 } else { 1.0 }, if on { pal.accent } else { pal.line }), egui::StrokeKind::Outside);
                        let label = if masters_view { pg.name.clone() } else { format!("{}{}", tab.doc.page_number(pi), pg.master.and_then(|m| tab.doc.masters.get(m)).map(|m| format!(" · {}", m.name.chars().next().unwrap_or('A'))).unwrap_or_default()) };
                        ui.painter().text(egui::pos2(img_r.center().x, img_r.bottom() + 8.0), Align2::CENTER_CENTER, label, FontId::proportional(10.5), if on { pal.ink } else { pal.muted });
                        if resp.clicked() {
                            let t = &mut self.docs[ai];
                            t.page = pi;
                            t.need_fit = true;
                            t.sel.clear();
                        }
                        resp.context_menu(|ui| {
                            if ui.button("Duplicar Lienzo").clicked() {
                                self.docs[ai].page = pi;
                                act = Some(Action::DuplicatePage);
                                ui.close();
                            }
                            if ui.button("Eliminar Lienzo").clicked() {
                                self.docs[ai].page = pi;
                                act = Some(Action::DeletePage);
                                ui.close();
                            }
                            ui.separator();
                            let masters: Vec<String> = self.docs[ai].doc.masters.iter().map(|m| m.name.clone()).collect();
                            if ui.button("Aplicar [Ninguna]").clicked() {
                                self.docs[ai].page = pi;
                                act = Some(Action::ApplyMaster(None));
                                ui.close();
                            }
                            for (mi, m) in masters.iter().enumerate() {
                                if ui.button(format!("Aplicar «{m}»")).clicked() {
                                    self.docs[ai].page = pi;
                                    act = Some(Action::ApplyMaster(Some(mi)));
                                    ui.close();
                                }
                            }
                            if !masters.is_empty() {
                                ui.menu_button("Aplicar a todos los Lienzos", |ui| {
                                    for (mi, m) in masters.iter().enumerate() {
                                        if ui.button(format!("«{m}»")).clicked() {
                                            act = Some(Action::ApplyMasterAll(Some(mi)));
                                            ui.close();
                                        }
                                    }
                                });
                            }
                            if !masters_view {
                                ui.separator();
                                if ui.button("Tomar como Lienzo Maestro").clicked() {
                                    self.docs[ai].page = pi;
                                    act = Some(Action::MasterFromPage);
                                    ui.close();
                                }
                            }
                        });
                    }
                });
                ui.add_space(6.0);
                i += pair.len().max(1);
            }
        });
        if let Some(a) = act {
            self.action(a, &ctx);
        }
    }

    /// A page's thumbnail, re-drawn after changes (at most `budget` per frame).
    fn page_thumb(&mut self, ctx: &egui::Context, pi: usize, budget: &mut u32) -> Option<egui::TextureHandle> {
        let ai = self.active;
        let tab = &self.docs[ai];
        let key = (tab.masters_view, pi);
        let rev = tab.rev;
        if let Some((r, t)) = tab.thumbs.get(&key) {
            if *r == rev || *budget == 0 {
                return Some(t.clone());
            }
        }
        if *budget == 0 {
            return None;
        }
        *budget -= 1;
        let pg = tab.pages().get(pi)?;
        let scale = (200.0 / pg.w.max(pg.h)).min(1.0);
        let rctx = crate::render::Ctx { doc: &tab.doc, fonts: &self.fonts, layouts: &tab.layouts, outline: false, draft: true, page_number: std::cell::Cell::new(if tab.masters_view { None } else { Some(tab.doc.page_number(pi)) }), grid: None, stitches: false };
        let pm = crate::render::render_page_image(&rctx, pg, scale, false)?;
        let img = egui::ColorImage::from_rgba_premultiplied([pm.width() as usize, pm.height() as usize], pm.data());
        let tex = ctx.load_texture(format!("thumb-{ai}-{pi}"), img, egui::TextureOptions::LINEAR);
        self.docs[ai].thumbs.insert(key, (rev, tex.clone()));
        Some(tex)
    }

    /// Edits with one undo step for a burst of changes (dragging a value).
    pub fn live_edit(&mut self, label: &str, f: impl FnOnce(&mut crate::app::DocTab)) {
        let now = std::time::Instant::now();
        let same = self.last_live.as_ref().map(|(l, t)| l == label && now.duration_since(*t).as_secs_f32() < 1.2).unwrap_or(false);
        let Some(tab) = self.tab_mut() else { return };
        if !same {
            tab.snapshot(label);
        }
        f(tab);
        tab.dirty = true;
        tab.touch();
        self.last_live = Some((label.to_string(), now));
    }
}

impl App {
    /// The Modes popover of the toolbar's modes bar: which studios the switcher shows.
    pub fn modes_popover(&mut self, ctx: &egui::Context) {
        if !self.modes_open {
            return;
        }
        let bar = ctx.data(|d| d.get_temp::<Rect>(egui::Id::new("modes-bar-rect"))).unwrap_or(Rect::from_min_size(egui::pos2(12.0, 36.0), Vec2::splat(1.0)));
        let pal = self.pal;
        let visible = self.settings.visible_modes();
        let mut toggle: Option<Persona> = None;
        let area = egui::Area::new(egui::Id::new("modes-popover")).order(egui::Order::Foreground).fixed_pos(bar.left_bottom() + Vec2::new(-2.0, 10.0)).show(ctx, |ui| {
            egui::Frame::popup(&ctx.global_style()).corner_radius(12).inner_margin(egui::Margin::same(12)).show(ui, |ui| {
                ui.set_width(340.0);
                ui.label(RichText::new("Modos").font(crate::theme::semibold(14.0)).color(pal.ink)).tip("Elige qué modos muestra la barra; siempre van en este orden.");
                ui.add_space(6.0);
                for p in Persona::ALL {
                    let on = visible.contains(&p);
                    // Each mode's badge, name and switch; what it's for is its pop-up help.
                    let w = ui.available_width();
                    let (r, resp) = ui.allocate_exact_size(Vec2::new(w, 46.0), Sense::click());
                    if resp.hovered() {
                        ui.painter().rect_filled(r, CornerRadius::same(8), pal.hover);
                    }
                    let badge = Rect::from_min_size(r.min + Vec2::new(6.0, 5.0), Vec2::splat(36.0));
                    ui.painter().rect_filled(badge, CornerRadius::same(9), if on { pal.accent_soft } else { pal.field });
                    crate::icons::paint(ui, p.icon(), badge.shrink(8.0), if on { pal.accent } else { pal.muted });
                    ui.painter().text(egui::pos2(badge.right() + 10.0, r.center().y), Align2::LEFT_CENTER, p.name(), crate::theme::semibold(13.0), pal.ink);
                    let sw = Rect::from_center_size(egui::pos2(r.right() - 24.0, r.center().y), Vec2::new(32.0, 18.0));
                    switch(ui.painter(), sw, on, &pal);
                    let key = Persona::ALL.iter().position(|x| *x == p).unwrap_or(0) + 1;
                    let shortcut = if key <= 9 { format!("; ⌃{key} cambia a este modo") } else { String::new() };
                    if resp.tip(crate::keys::os(&format!("{}\n{} con un clic{shortcut}.", p.description(), if on { "Se oculta" } else { "Se muestra" }))).clicked() {
                        toggle = Some(p);
                    }
                }
            });
        });
        if let Some(p) = toggle {
            let mut v = visible.clone();
            if v.contains(&p) {
                if v.len() > 1 {
                    v.retain(|x| *x != p);
                } else {
                    let now = ctx.input(|i| i.time);
                    self.notify("Al menos un modo debe quedar visible", now);
                }
            } else {
                v.push(p);
            }
            self.settings.modes = v.clone();
            let shown = self.settings.visible_modes();
            if !shown.contains(&self.persona) {
                self.set_persona(shown[0]);
            }
            self.settings.save();
        }
        let pressed_outside = ctx.input(|i| i.pointer.any_pressed() && i.pointer.interact_pos().map(|p| !area.response.rect.contains(p) && !bar.contains(p)).unwrap_or(false));
        if pressed_outside || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.modes_open = false;
        }
    }
}

/// A macOS switch (on: accent with the knob on the right).
pub fn switch(p: &egui::Painter, r: Rect, on: bool, pal: &Pal) {
    let track = if on {
        pal.accent
    } else if pal.dark {
        Color32::from_rgb(0x48, 0x48, 0x4D)
    } else {
        Color32::from_rgb(0xD5, 0xD5, 0xDA)
    };
    p.rect_filled(r, CornerRadius::same((r.height() / 2.0) as u8), track);
    let knob_r = r.height() / 2.0 - 2.0;
    let cx = if on { r.right() - knob_r - 2.0 } else { r.left() + knob_r + 2.0 };
    p.circle_filled(egui::pos2(cx, r.center().y + 0.5), knob_r, Color32::from_black_alpha(40));
    p.circle_filled(egui::pos2(cx, r.center().y), knob_r, Color32::WHITE);
}

pub fn sep(ui: &mut egui::Ui, pal: &Pal) {
    ui.add_space(4.0);
    let (r, _) = ui.allocate_exact_size(Vec2::new(1.0, 20.0), Sense::hover());
    ui.painter().rect_filled(r, 0.0, pal.line);
    ui.add_space(4.0);
}
