//! «Ajuste avanzado»: the wide print preview, as TraceDraw's (and CorelDRAW's) Print Preview, in
//! Pixelmator Pro's look: PressCraft's whole window shows the sheets as they will print, instead
//! of a PDF in another app. The bar at the top moves between sheets; after a divider come the
//! tools in a capsule (pointer, hand and zoom, which work as TraceDraw's), the zoom in another,
//! and printing in capsules on the right (every sheet, or only the one shown) or saving a PDF.
//! Every print and prepress option sits on the left in cards, all at once (no tabs), with the
//! preview's own: the page picked with the pointer (which page goes in that slot of the
//! imposition and how it's turned, as CorelDRAW's imposition tool), the printer's unprintable
//! margin (drawn over the sheet, and a warning when ink falls in it) and a prepress shift of the
//! whole sheet. The sheet is large in the middle — the slider, a pinch or ⌘ and the wheel zoom
//! it, the hand (or the space bar) moves it — and every sheet waits in the strip at the bottom.
//! Esc or «Volver» go back to the Print window.

use crate::app::App;
use crate::print::*;
use crate::theme::{section, Dir, Pal};
use eframe::egui::{self, Align2, Color32, CornerRadius, FontId, Pos2, Rect, RichText, Sense, Stroke, Vec2};

const BAR_H: f32 = 48.0;
const OPTIONS_W: f32 = 390.0;
const STRIP_H: f32 = 132.0;
const GAP: f32 = crate::sidebar::GAP;
/// The zoom slider's range (points of the screen per point of the sheet).
const ZMIN: f32 = 0.1;
const ZMAX: f32 = 8.0;
/// The advanced view's tools: icon, name and what it does.
const TOOLS: [(&str, &str); 3] = [
    ("mouse-pointer-2", "Puntero (V): elige una página de la hoja para girarla o cambiar la página de esa casilla; arrástrala a otra casilla para cambiarlas de sitio"),
    ("hand", "Mano (H): arrastra para mover la hoja. Con cualquier herramienta, mantén la barra espaciadora"),
    ("zoom-in", "Zoom (Z): clic para acercar, ⌥ clic para alejar, arrastra un rectángulo para encuadrar"),
];

/// A capsule like Pixelmator's around a group of buttons.
fn capsule(pal: &Pal) -> egui::Frame {
    egui::Frame::NONE.fill(if pal.dark { Color32::from_white_alpha(12) } else { Color32::from_black_alpha(10) }).corner_radius(13).inner_margin(egui::Margin::symmetric(4, 2))
}

/// A thin upright divider in the bar.
fn divider(ui: &mut egui::Ui, pal: &Pal) {
    let (r, _) = ui.allocate_exact_size(Vec2::new(13.0, 22.0), Sense::hover());
    ui.painter().line_segment([egui::pos2(r.center().x, r.top()), egui::pos2(r.center().x, r.bottom())], Stroke::new(1.0, pal.line));
}

/// What a quarter turn reads as.
fn turn_name(q: u8) -> &'static str {
    ["Sin girar", "90° a la derecha", "180°", "90° a la izquierda"][q as usize % 4]
}

/// Where a point of the sheet (points) is on the screen, the sheet shown in `r` at `scale`
/// (reflected when it prints emulsion down).
fn to_screen(r: Rect, scale: f32, mirror: bool, x: f64, y: f64) -> Pos2 {
    let px = if mirror { r.right() - x as f32 * scale } else { r.left() + x as f32 * scale };
    egui::pos2(px, r.top() + y as f32 * scale)
}

fn rect_on_screen(r: Rect, scale: f32, mirror: bool, k: kurbo::Rect) -> Rect {
    Rect::from_two_pos(to_screen(r, scale, mirror, k.x0, k.y0), to_screen(r, scale, mirror, k.x1, k.y1))
}

impl App {
    /// The wide preview. True when the sheets went out (or there is nothing to print) and every
    /// print window closes.
    pub fn print_preview(&mut self, ctx: &egui::Context, st: &mut PrintState) -> bool {
        let pal = self.pal;
        let Some(tab_i) = (!self.docs.is_empty()).then_some(self.active) else { return true };
        st.sync_choices();
        let key = st.key();
        if key != st.drawn {
            st.rev += 1;
            st.drawn = key;
        }
        let screen = ctx.content_rect();
        let now = ctx.input(|i| i.time);
        let typing = ctx.egui_wants_keyboard_input();
        let mut back = false;
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            if st.pick.is_some() {
                st.pick = None;
            } else {
                back = true;
            }
        }
        let (mut print_all, mut print_one, mut save_pdf) = (false, false, false);
        // V, H and Z pick the tools; the space bar holds the hand.
        if !typing {
            ctx.input(|i| {
                if !i.modifiers.command {
                    for (key, tool) in [(egui::Key::V, 0u8), (egui::Key::H, 1), (egui::Key::Z, 2)] {
                        if i.key_pressed(key) {
                            st.tool = tool;
                        }
                    }
                }
            });
        }
        let space = !typing && ctx.input(|i| i.key_down(egui::Key::Space));
        let tool = if space { 1 } else { st.tool };

        // Every sheet small, for the strip (and their sizes); made again when a setting changes.
        if st.thumbs.as_ref().map(|t| t.1 != st.rev).unwrap_or(true) {
            let sheets = compose_sheets(&self.fonts, &self.docs[tab_i], st, 18.0, None);
            let list = sheets
                .iter()
                .take(200)
                .enumerate()
                .map(|(i, s)| {
                    let img = egui::ColorImage::from_rgba_premultiplied([s.pm.width() as usize, s.pm.height() as usize], s.pm.data());
                    (ctx.load_texture(format!("print-thumb-{i}"), img, egui::TextureOptions::LINEAR), s.name.clone(), s.w, s.h, s.plan)
                })
                .collect::<Vec<_>>();
            st.thumbs = Some((list, st.rev));
        }
        let n = st.thumbs.as_ref().map(|t| t.0.len()).unwrap_or(0);
        st.sheet = st.sheet.min(n.saturating_sub(1));
        let (sw, sh, plan_i) = st.thumbs.as_ref().and_then(|t| t.0.get(st.sheet)).map(|t| (t.2 as f32, t.3 as f32, Some(t.4))).unwrap_or((595.0, 842.0, None));
        // Where the pages of the sheet shown are (for the pointer).
        let layout = plan(&self.docs[tab_i], st);
        let shown = plan_i.and_then(|i| layout.sheets.get(i)).cloned();
        let group = shown.as_ref().map(|s| s.group);
        if let (Some(p), Some(g)) = (st.pick, group) {
            if p.0 != g {
                st.pick = None;
            }
        }
        let page_count = self.docs[tab_i].doc.pages.len();

        // Where everything goes.
        let bar = Rect::from_min_max(screen.min, egui::pos2(screen.right(), screen.top() + BAR_H));
        let options = Rect::from_min_max(egui::pos2(screen.left() + GAP, bar.bottom() + GAP), egui::pos2(screen.left() + GAP + OPTIONS_W, screen.bottom() - GAP));
        let strip = Rect::from_min_max(egui::pos2(options.right() + GAP, screen.bottom() - STRIP_H), egui::pos2(screen.right() - GAP, screen.bottom() - GAP));
        let view = Rect::from_min_max(egui::pos2(options.right() + GAP, bar.bottom() + GAP), egui::pos2(screen.right() - GAP, strip.top() - GAP));
        let fit = ((view.width() - 48.0) / sw).min((view.height() - 56.0) / sh).max(0.01);
        let scale = if st.zoom > 0.0 { st.zoom } else { fit };
        // The middle the sheet is centred on.
        let vc = view.center() - Vec2::new(0.0, 10.0);

        // The sheet shown large, at a resolution that suits the zoom (in steps, so moving the
        // slider doesn't make it again at every point).
        let ppp = ctx.pixels_per_point();
        let want = (72.0 * scale * ppp).clamp(36.0, 288.0);
        let dpi = [36.0, 54.0, 72.0, 108.0, 144.0, 216.0, 288.0].into_iter().find(|d| *d >= want * 0.9).unwrap_or(288.0) as f64;
        if st.big_tex.as_ref().map(|b| b.1 != st.sheet || b.2 != st.rev || b.3 != dpi).unwrap_or(true) && n > 0 {
            let sheets = compose_upto(&self.fonts, &self.docs[tab_i], st, dpi, Some(st.sheet));
            if let Some((w, _, pm, _)) = sheets.get(st.sheet) {
                st.big_warn = !st.invert && st.unprintable > 0.0 && ink_in_margin(pm, *w, st.unprintable * MM);
                let img = egui::ColorImage::from_rgba_premultiplied([pm.width() as usize, pm.height() as usize], pm.data());
                st.big_tex = Some((ctx.load_texture("print-big", img, egui::TextureOptions::LINEAR), st.sheet, st.rev, dpi));
            }
        }
        let list = issues(&self.docs[tab_i], st);

        egui::Area::new(egui::Id::new("print-preview")).order(egui::Order::Foreground).fixed_pos(screen.min).show(ctx, |ui| {
            ui.set_min_size(screen.size());
            let painter = ui.painter().clone();
            painter.rect_filled(screen, 0.0, pal.pasteboard);

            // The bar: what it is, the sheets, the tools, the zoom, and printing.
            painter.rect_filled(bar, 0.0, pal.panel);
            painter.line_segment([bar.left_bottom(), bar.right_bottom()], Stroke::new(1.0, pal.line));
            let drag = ui.interact(bar, ui.id().with("preview-bar-drag"), Sense::click_and_drag());
            if drag.drag_started() {
                ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
            }
            let mut bar_ui = ui.new_child(egui::UiBuilder::new().max_rect(bar.shrink2(Vec2::new(12.0, 0.0))).layout(egui::Layout::left_to_right(egui::Align::Center)));
            bar_ui.add_space(crate::topbar::leading_inset());
            bar_ui.label(RichText::new("Ajuste avanzado").font(crate::theme::semibold(14.0)).color(pal.ink));
            bar_ui.label(RichText::new(self.docs[tab_i].title()).size(12.0).color(pal.muted));
            bar_ui.add_space(14.0);
            // Sheets, in a capsule with the system's chevrons.
            capsule(&pal).show(&mut bar_ui, |ui| {
                ui.horizontal(|ui| {
                    if crate::print_ui::nav_button(ui, &pal, Dir::Left, st.sheet > 0, "Hoja anterior (←)") {
                        st.sheet -= 1;
                    }
                    ui.label(RichText::new(format!("Hoja {} de {}", st.sheet + 1, n.max(1))).size(12.0).color(pal.ink));
                    if crate::print_ui::nav_button(ui, &pal, Dir::Right, st.sheet + 1 < n, "Hoja siguiente (→)") {
                        st.sheet += 1;
                    }
                });
            });
            divider(&mut bar_ui, &pal);
            // The tools, in a capsule like Pixelmator's.
            capsule(&pal).show(&mut bar_ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    for (i, (icon, tip)) in TOOLS.iter().enumerate() {
                        if crate::theme::icon_button(ui, &pal, icon, 24.0, tool == i as u8, &crate::keys::os(tip)).clicked() {
                            st.tool = i as u8;
                        }
                    }
                });
            });
            bar_ui.add_space(6.0);
            // Zoom: fit, 100 % and a slider on a logarithmic scale.
            capsule(&pal).show(&mut bar_ui, |ui| {
                ui.horizontal(|ui| {
                    if crate::theme::flat_button(ui, &pal, "Encajar", st.zoom == 0.0).on_hover_text("La hoja entera en la vista").clicked() {
                        st.zoom = 0.0;
                        st.pan = Vec2::ZERO;
                    }
                    if crate::theme::flat_button(ui, &pal, "100 %", (st.zoom - 1.0).abs() < 1e-4).on_hover_text("Tamaño real").clicked() {
                        st.zoom = 1.0;
                    }
                    let mut t = ((scale / ZMIN).ln() / (ZMAX / ZMIN).ln()).clamp(0.0, 1.0);
                    if crate::theme::track_slider(ui, &mut t, 110.0).changed() {
                        st.zoom = ZMIN * (ZMAX / ZMIN).powf(t);
                    }
                    ui.label(RichText::new(format!("{:.0} %", scale * 100.0)).size(12.0).color(pal.muted));
                });
            });
            bar_ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if crate::dialogs_ui::primary(ui, &pal, "Imprimir…") {
                    print_all = true;
                }
                ui.add_space(2.0);
                // Right to left: the first one added sits on the right.
                capsule(&pal).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        if crate::theme::flat_button(ui, &pal, "Imprimir esta hoja", false).on_hover_text("Solo la hoja que se ve").clicked() {
                            print_one = true;
                        }
                        if crate::theme::flat_button(ui, &pal, "Guardar PDF…", false).on_hover_text("Las hojas tal como se ven aquí, en un PDF").clicked() {
                            save_pdf = true;
                        }
                    });
                });
                capsule(&pal).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        if crate::theme::flat_button(ui, &pal, "Volver", false).on_hover_text("A la ventana Imprimir (Esc)").clicked() {
                            back = true;
                        }
                    });
                });
            });

            // Every option, in cards, on the left.
            crate::theme::paint_card(ui, options, &pal);
            let mut opts = ui.new_child(egui::UiBuilder::new().max_rect(options.shrink2(Vec2::new(10.0, 10.0))));
            egui::ScrollArea::vertical().id_salt("print-preview-options").auto_shrink(false).show(&mut opts, |ui| {
                ui.spacing_mut().item_spacing = Vec2::new(8.0, 6.0);
                picked_page(ui, &pal, st, shown.as_ref(), page_count);
                crate::print_ui::general(ui, &pal, st);
                crate::print_ui::output(ui, &pal, st);
                crate::print_ui::imposition(ui, &pal, st);
                crate::print_ui::marks(ui, &pal, st);
                section(ui, &pal, "Zona imprimible", None, |ui| {
                    egui::Grid::new("print-preview-out").num_columns(2).spacing([12.0, 7.0]).show(ui, |ui| {
                        ui.label("Margen no imprimible");
                        crate::theme::num_field!(ui, &mut st.unprintable, 0.0..=25.0, ui.add(egui::DragValue::new(&mut st.unprintable).range(0.0..=25.0).speed(0.1).suffix(" mm")));
                        ui.end_row();
                        ui.label("Desplazar la impresión");
                        ui.horizontal(|ui| {
                            crate::theme::num_field!(ui, &mut st.offset_x, -50.0..=50.0, ui.add(egui::DragValue::new(&mut st.offset_x).range(-50.0..=50.0).speed(0.1).prefix("X ").suffix(" mm")));
                            crate::theme::num_field!(ui, &mut st.offset_y, -50.0..=50.0, ui.add(egui::DragValue::new(&mut st.offset_y).range(-50.0..=50.0).speed(0.1).prefix("Y ").suffix(" mm")));
                        });
                        ui.end_row();
                    });
                    ui.checkbox(&mut st.show_unprintable, "Mostrar el margen que la impresora no imprime");
                    ui.label(RichText::new("El margen es el de tu impresora (en su manual o en las preferencias del sistema). El desplazamiento corrige una impresora que no centra la hoja.").size(11.0).color(pal.muted));
                });
                section(ui, &pal, "Problemas", None, |ui| {
                    if list.is_empty() && !st.big_warn {
                        ui.label(RichText::new("Ningún problema: todo está listo para imprimir.").color(pal.ok));
                    }
                    if st.big_warn {
                        ui.label(RichText::new(format!("• La hoja {} tiene tinta en el margen de {:.1} mm que la impresora no imprime.", st.sheet + 1, st.unprintable)).color(pal.warn));
                    }
                    for i in &list {
                        ui.label(RichText::new(format!("• {i}")).color(pal.warn));
                    }
                });
            });

            // The sheet, large.
            let resp = ui.interact(view, ui.id().with("print-preview-view"), Sense::click_and_drag());
            let r = Rect::from_center_size(vc + if st.zoom > 0.0 { st.pan } else { Vec2::ZERO }, Vec2::new(sw, sh) * scale);
            let cells: Vec<Cell> = shown.as_ref().map(|s| s.cells.clone()).unwrap_or_default();
            let mirror = st.mirror;
            let cell_at = |p: Pos2| cells.iter().find(|c| rect_on_screen(r, scale, mirror, c.cell.union(c.trim)).contains(p)).map(|c| c.slot);
            let hover = resp.hover_pos();
            let alt = ctx.input(|i| i.modifiers.alt);
            // Zooming in or out keeps the sheet's point under `at` where it is.
            let zoom_at = |st: &mut PrintState, at: Pos2, to: f32| {
                let to = to.clamp(ZMIN, ZMAX);
                let q = (at - r.min) / scale;
                let min = at - q * to;
                st.zoom = to;
                st.pan = min + Vec2::new(sw, sh) * to / 2.0 - vc;
            };
            if resp.hovered() {
                let (zd, scroll, cmd) = ctx.input(|i| (i.zoom_delta(), i.smooth_scroll_delta, i.modifiers.command));
                let z = if zd != 1.0 { zd } else if cmd && scroll.y != 0.0 { (scroll.y / 200.0).exp() } else { 1.0 };
                if z != 1.0 {
                    if let Some(p) = hover {
                        zoom_at(st, p, scale * z);
                    }
                } else if scroll != Vec2::ZERO {
                    if st.zoom == 0.0 {
                        st.zoom = fit;
                    }
                    st.pan += scroll;
                }
                ctx.set_cursor_icon(match tool {
                    1 => {
                        if resp.dragged() {
                            egui::CursorIcon::Grabbing
                        } else {
                            egui::CursorIcon::Grab
                        }
                    }
                    2 => {
                        if alt {
                            egui::CursorIcon::ZoomOut
                        } else {
                            egui::CursorIcon::ZoomIn
                        }
                    }
                    _ => egui::CursorIcon::Default,
                });
            }
            let drag_id = ui.id().with("print-preview-drag");
            // Where a drag started (screen), and the slot it took with the pointer.
            let mut from: Option<(Pos2, Option<usize>)> = ctx.data(|d| d.get_temp(drag_id));
            if resp.drag_started() {
                let p = resp.interact_pointer_pos().unwrap_or(view.center());
                from = Some((p, if tool == 0 { cell_at(p).filter(|s| cells.iter().any(|c| c.slot == *s && c.page.is_some())) } else { None }));
                ctx.data_mut(|d| d.insert_temp(drag_id, from));
            }
            let dragging_slot = from.and_then(|f| f.1).filter(|_| resp.dragged() || resp.drag_stopped());
            let zoom_box = from.filter(|_| tool == 2 && (resp.dragged() || resp.drag_stopped())).and_then(|(a, _)| resp.interact_pointer_pos().map(|b| Rect::from_two_pos(a, b)));
            if resp.dragged() && dragging_slot.is_none() && tool != 2 {
                if st.zoom == 0.0 {
                    st.zoom = fit;
                }
                st.pan += resp.drag_delta();
            }
            if resp.drag_stopped() {
                if let (Some(a), Some(g), Some(p)) = (dragging_slot, group, resp.interact_pointer_pos()) {
                    // A page dropped on another slot: the two change places.
                    if let Some(b) = cell_at(p).filter(|b| *b != a) {
                        let page = |s: usize| cells.iter().find(|c| c.slot == s).and_then(|c| c.page);
                        let (pa, pb) = (page(a), page(b));
                        st.cell_page.insert((g, a), pb);
                        st.cell_page.insert((g, b), pa);
                        st.pick = Some((g, b));
                    }
                }
                if let Some(zr) = zoom_box {
                    // A rectangle drawn with the zoom: it fills the view.
                    if zr.width() > 6.0 && zr.height() > 6.0 {
                        let to = (scale * (view.width() - 40.0) / zr.width()).min(scale * (view.height() - 40.0) / zr.height()).clamp(ZMIN, ZMAX);
                        let q = (zr.center() - r.min) / scale;
                        st.zoom = to;
                        st.pan = Vec2::new(sw, sh) * to / 2.0 - q * to;
                    }
                }
                ctx.data_mut(|d| d.remove::<Option<(Pos2, Option<usize>)>>(drag_id));
            }
            if resp.clicked() {
                if let Some(p) = resp.interact_pointer_pos() {
                    match tool {
                        2 => zoom_at(st, p, if alt { scale / 2.0 } else { scale * 2.0 }),
                        0 => st.pick = group.and_then(|g| cell_at(p).map(|s| (g, s))),
                        _ => {}
                    }
                }
            }
            if resp.secondary_clicked() {
                if let (Some(p), Some(g)) = (resp.interact_pointer_pos(), group) {
                    if let Some(s) = cell_at(p) {
                        st.pick = Some((g, s));
                    }
                }
            }
            // R turns the picked page a quarter to the right, ⇧R to the left.
            if !typing {
                if let Some((g, s)) = st.pick {
                    let (r_key, shift) = ctx.input(|i| (i.key_pressed(egui::Key::R) && !i.modifiers.command, i.modifiers.shift));
                    if r_key {
                        let q = st.rot_of(g, s);
                        st.set_rot(g, s, if shift { q + 3 } else { q + 1 });
                    }
                }
            }
            if st.pick.is_some() {
                resp.context_menu(|ui| cell_menu(ui, st, page_count));
            }

            let clip = ui.painter().with_clip_rect(view);
            if let Some((tex, ..)) = &st.big_tex {
                clip.add(egui::epaint::Shadow { offset: [0, 4], blur: 18, spread: 0, color: Color32::from_black_alpha(if pal.dark { 140 } else { 60 }) }.as_shape(r, 0));
                clip.image(tex.id(), r, Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)), Color32::WHITE);
                // What the printer leaves out: a red band at the paper's edges, its limit dashed.
                if st.show_unprintable && st.unprintable > 0.0 {
                    let b = (st.unprintable * MM) as f32 * scale;
                    let inner = r.shrink(b);
                    let band = Color32::from_rgba_unmultiplied(230, 70, 60, if pal.dark { 70 } else { 55 });
                    for part in [Rect::from_min_max(r.min, egui::pos2(r.right(), inner.top())), Rect::from_min_max(egui::pos2(r.left(), inner.bottom()), r.max), Rect::from_min_max(egui::pos2(r.left(), inner.top()), egui::pos2(inner.left(), inner.bottom())), Rect::from_min_max(egui::pos2(inner.right(), inner.top()), egui::pos2(r.right(), inner.bottom()))] {
                        clip.rect_filled(part, 0.0, band);
                    }
                    let dash = Stroke::new(1.0, Color32::from_rgb(230, 70, 60));
                    for (a, b2) in [(inner.left_top(), inner.right_top()), (inner.right_top(), inner.right_bottom()), (inner.right_bottom(), inner.left_bottom()), (inner.left_bottom(), inner.left_top())] {
                        clip.extend(egui::Shape::dashed_line(&[a, b2], dash, 6.0, 4.0));
                    }
                }
                // The pointer: the page under it, the one picked (with its page and turn) and,
                // while dragging one, where it would go.
                if tool == 0 {
                    if let Some(s) = hover.and_then(cell_at) {
                        if let Some(c) = cells.iter().find(|c| c.slot == s) {
                            clip.rect_stroke(rect_on_screen(r, scale, st.mirror, c.trim), 0.0, Stroke::new(1.0, pal.accent.gamma_multiply(0.7)), egui::StrokeKind::Outside);
                        }
                    }
                }
                if let Some((_, s)) = st.pick {
                    if let Some(c) = cells.iter().find(|c| c.slot == s) {
                        let sr = rect_on_screen(r, scale, st.mirror, c.trim);
                        clip.rect_filled(sr, 0.0, pal.accent.gamma_multiply(0.10));
                        clip.rect_stroke(sr, 0.0, Stroke::new(2.0, pal.accent), egui::StrokeKind::Outside);
                        let text = format!("{} · {}", c.page.map(|p| format!("Página {}", self.docs[tab_i].doc.page_number(p))).unwrap_or("Vacía".into()), turn_name(c.rot));
                        let galley = clip.layout_no_wrap(text, FontId::proportional(11.5), Color32::WHITE);
                        let pill = Rect::from_center_size(egui::pos2(sr.center().x, sr.top() + 16.0), galley.size() + Vec2::new(16.0, 8.0));
                        clip.rect_filled(pill, CornerRadius::same(10), pal.accent);
                        clip.galley(pill.center() - galley.size() / 2.0, galley, Color32::WHITE);
                        // An arrow at the page's top, so its turn shows at a glance.
                        let top = match c.rot % 4 {
                            1 => (egui::pos2(sr.right() - 10.0, sr.center().y), Vec2::new(1.0, 0.0)),
                            2 => (egui::pos2(sr.center().x, sr.bottom() - 10.0), Vec2::new(0.0, 1.0)),
                            3 => (egui::pos2(sr.left() + 10.0, sr.center().y), Vec2::new(-1.0, 0.0)),
                            _ => (egui::pos2(sr.center().x, sr.top() + 34.0), Vec2::new(0.0, -1.0)),
                        };
                        let (tip, d) = (top.0 + top.1 * 6.0, top.1);
                        let side = Vec2::new(-d.y, d.x) * 6.0;
                        clip.add(egui::Shape::convex_polygon(vec![tip, tip - d * 9.0 + side, tip - d * 9.0 - side], pal.accent, Stroke::NONE));
                    }
                }
                if let (Some(a), Some(p)) = (dragging_slot, resp.interact_pointer_pos()) {
                    if let Some(c) = cells.iter().find(|c| c.slot == a) {
                        let sr = rect_on_screen(r, scale, st.mirror, c.trim);
                        let ghost = sr.translate(p - from.map(|f| f.0).unwrap_or(p));
                        clip.rect_filled(ghost, 0.0, pal.accent.gamma_multiply(0.18));
                        clip.rect_stroke(ghost, 0.0, Stroke::new(1.5, pal.accent), egui::StrokeKind::Outside);
                    }
                    if let Some(b) = cell_at(p).filter(|b| *b != a) {
                        if let Some(c) = cells.iter().find(|c| c.slot == b) {
                            let tr = rect_on_screen(r, scale, st.mirror, c.trim);
                            clip.extend(egui::Shape::dashed_line(&[tr.left_top(), tr.right_top(), tr.right_bottom(), tr.left_bottom(), tr.left_top()], Stroke::new(2.0, pal.accent), 6.0, 4.0));
                        }
                    }
                }
                if let Some(zr) = zoom_box {
                    clip.rect_filled(zr, 0.0, pal.accent.gamma_multiply(0.08));
                    clip.extend(egui::Shape::dashed_line(&[zr.left_top(), zr.right_top(), zr.right_bottom(), zr.left_bottom(), zr.left_top()], Stroke::new(1.0, pal.accent), 5.0, 3.0));
                }
            } else {
                clip.text(view.center(), Align2::CENTER_CENTER, "No hay nada que imprimir con estos ajustes.", FontId::proportional(14.0), pal.muted);
            }
            let name = st.thumbs.as_ref().and_then(|t| t.0.get(st.sheet)).map(|t| t.1.clone()).unwrap_or_default();
            let paper = format!("{name} · {:.0} × {:.0} mm", sw as f64 / MM, sh as f64 / MM);
            painter.text(egui::pos2(view.center().x, view.bottom() - 8.0), Align2::CENTER_BOTTOM, paper, FontId::proportional(12.0), pal.muted);
            if st.big_warn {
                let pill = Rect::from_center_size(egui::pos2(view.center().x, view.top() + 18.0), Vec2::new(430.0, 26.0));
                painter.rect_filled(pill, CornerRadius::same(13), Color32::from_rgb(0x4A, 0x2A, 0x20));
                painter.text(pill.center(), Align2::CENTER_CENTER, "Hay tinta en el margen que la impresora no imprime", FontId::proportional(12.5), pal.warn);
            }

            // Every sheet, in a strip at the bottom.
            crate::theme::paint_card(ui, strip, &pal);
            let mut row = ui.new_child(egui::UiBuilder::new().max_rect(strip.shrink2(Vec2::new(10.0, 8.0))).layout(egui::Layout::left_to_right(egui::Align::Min)));
            egui::ScrollArea::horizontal().id_salt("print-preview-strip").auto_shrink(false).show(&mut row, |ui| {
                ui.spacing_mut().item_spacing = Vec2::new(10.0, 0.0);
                let Some((thumbs, _)) = &st.thumbs else { return };
                for (i, (tex, name, w, h, _)) in thumbs.iter().enumerate() {
                    let tall = STRIP_H - 52.0;
                    let size = Vec2::new((*w as f32 / *h as f32 * tall).clamp(30.0, 160.0), tall);
                    let (cell, resp) = ui.allocate_exact_size(Vec2::new(size.x.max(84.0), STRIP_H - 18.0), Sense::click());
                    let img = Rect::from_center_size(egui::pos2(cell.center().x, cell.top() + 2.0 + tall / 2.0), size);
                    ui.painter().image(tex.id(), img, Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)), Color32::WHITE);
                    let on = i == st.sheet;
                    let edge = if on { Stroke::new(2.0, pal.accent) } else if resp.hovered() { Stroke::new(1.0, pal.ink) } else { Stroke::new(1.0, pal.line) };
                    ui.painter().rect_stroke(img.expand(2.0), CornerRadius::same(3), edge, egui::StrokeKind::Outside);
                    // Two short lines under it: the sheet, then what it carries (cut to fit).
                    let col = if on { pal.ink } else { pal.muted };
                    ui.painter().text(egui::pos2(cell.center().x, cell.bottom() - 14.0), Align2::CENTER_BOTTOM, format!("Hoja {}", i + 1), crate::theme::semibold(10.5), col);
                    let font = FontId::proportional(10.0);
                    let fits = |s: &str| ui.painter().layout_no_wrap(s.to_string(), font.clone(), col).size().x <= cell.width() - 2.0;
                    let mut what = name.replace("Página ", "Pág. ");
                    if !fits(&what) {
                        let mut chars: Vec<char> = what.chars().collect();
                        while !chars.is_empty() && !fits(&(chars.iter().collect::<String>() + "…")) {
                            chars.pop();
                        }
                        what = chars.iter().collect::<String>() + "…";
                    }
                    ui.painter().text(egui::pos2(cell.center().x, cell.bottom() - 1.0), Align2::CENTER_BOTTOM, what, font, col);
                    if resp.clicked() {
                        st.sheet = i;
                    }
                    if on && ctx.input(|i| i.key_pressed(egui::Key::ArrowLeft) || i.key_pressed(egui::Key::ArrowRight)) {
                        ui.scroll_to_rect(cell, None);
                    }
                }
            });
        });

        // ← and → move between sheets.
        if !typing && ctx.input(|i| i.key_pressed(egui::Key::ArrowLeft)) && st.sheet > 0 {
            st.sheet -= 1;
        }
        if !typing && ctx.input(|i| i.key_pressed(egui::Key::ArrowRight)) && st.sheet + 1 < n {
            st.sheet += 1;
        }
        if back {
            st.big = false;
            return false;
        }
        if print_all || print_one || save_pdf {
            let only = if print_one { Some(st.sheet) } else { None };
            return self.print_output(st, only, save_pdf, now);
        }
        false
    }
}

/// The card of the page picked with the pointer: which page goes in that slot of the
/// imposition and how it's turned (CorelDRAW's imposition tool), or how to pick one.
fn picked_page(ui: &mut egui::Ui, pal: &Pal, st: &mut PrintState, shown: Option<&SheetPlan>, pages: usize) {
    section(ui, pal, "Página en la imposición", None, |ui| {
        let Some((g, s)) = st.pick else {
            ui.label(RichText::new("Con el puntero (V), haz clic en una página de la hoja para girarla o elegir qué página va en esa casilla; arrástrala a otra casilla para cambiarlas de sitio.").size(11.0).color(pal.muted));
            return;
        };
        let Some(cell) = shown.and_then(|sp| sp.cells.iter().find(|c| c.slot == s)).cloned() else {
            st.pick = None;
            return;
        };
        ui.label(RichText::new(format!("Hoja {} · casilla {}", g + 1, s + 1)).font(crate::theme::semibold(12.0)).color(pal.ink));
        egui::Grid::new("print-picked").num_columns(2).spacing([12.0, 7.0]).show(ui, |ui| {
            ui.label("Página");
            let text = cell.page.map(|p| format!("Página {}", p + 1)).unwrap_or("Vacía".into());
            crate::theme::combo("print-picked-page").width(200.0).selected_text(text).show_ui(ui, |ui| {
                if ui.selectable_label(cell.page.is_none(), "Vacía").clicked() {
                    st.cell_page.insert((g, s), None);
                }
                for p in 0..pages {
                    if ui.selectable_label(cell.page == Some(p), format!("Página {}", p + 1)).clicked() {
                        st.cell_page.insert((g, s), Some(p));
                    }
                }
            });
            ui.end_row();
            ui.label("Giro");
            let mut q = st.rot_of(g, s);
            let before = q;
            crate::theme::segmented(ui, pal, &mut q, &[(0, "0°"), (1, "90°"), (2, "180°"), (3, "270°")], 200.0);
            if q != before {
                st.set_rot(g, s, q);
            }
            ui.end_row();
        });
        ui.horizontal(|ui| {
            if crate::theme::icon_button(ui, pal, "rotate-ccw", 26.0, false, "Girar 90° a la izquierda (⇧R)").clicked() {
                let q = st.rot_of(g, s);
                st.set_rot(g, s, q + 3);
            }
            if crate::theme::icon_button(ui, pal, "rotate-cw", 26.0, false, "Girar 90° a la derecha (R)").clicked() {
                let q = st.rot_of(g, s);
                st.set_rot(g, s, q + 1);
            }
            ui.checkbox(&mut st.rot_all, "Girar en todas las hojas");
        });
        ui.horizontal(|ui| {
            if ui.button("Restablecer la casilla").clicked() {
                reset_cell(st, g, s);
            }
            if ui.button("Restablecer la imposición").clicked() {
                st.cell_rot.clear();
                st.cell_page.clear();
            }
        });
    });
}

fn reset_cell(st: &mut PrintState, g: usize, s: usize) {
    st.cell_page.remove(&(g, s));
    st.cell_rot.remove(&(g, s));
    if st.rot_all {
        st.cell_rot.remove(&(ALL_SHEETS, s));
    }
}

/// The picked page's menu (right click): turns, the page that goes there, and starting over.
fn cell_menu(ui: &mut egui::Ui, st: &mut PrintState, pages: usize) {
    let Some((g, s)) = st.pick else { return };
    let q = st.rot_of(g, s);
    for (label, to) in [("Girar 90° a la derecha", q + 1), ("Girar 90° a la izquierda", q + 3), ("Girar 180°", q + 2), ("Sin girar", 0)] {
        if ui.button(label).clicked() {
            st.set_rot(g, s, to);
            ui.close();
        }
    }
    ui.checkbox(&mut st.rot_all, "Girar en todas las hojas");
    ui.separator();
    ui.menu_button("Página", |ui| {
        egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
            if ui.button("Vacía").clicked() {
                st.cell_page.insert((g, s), None);
                ui.close();
            }
            for p in 0..pages {
                if ui.button(format!("Página {}", p + 1)).clicked() {
                    st.cell_page.insert((g, s), Some(p));
                    ui.close();
                }
            }
        });
    });
    ui.separator();
    if ui.button("Restablecer la casilla").clicked() {
        reset_cell(st, g, s);
        ui.close();
    }
    if ui.button("Restablecer la imposición").clicked() {
        st.cell_rot.clear();
        st.cell_page.clear();
        ui.close();
    }
}
