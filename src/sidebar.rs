//! The sidebars, as floating cards in Pixelmator Pro's way. Left of the canvas (after the tools
//! bar), Layers (and Pages in Form), which the top bar's drawer shows and hides. On the right,
//! the options of the tool in use (and of the selection), changing at once with the tool,
//! followed by the palettes kept open there. Other palettes spring open from the icon strip at
//! the bottom of that card and fold away when the pointer leaves them; their pin keeps them in
//! the sidebar.

use crate::app::{App, Persona};
use crate::studio::*;
use eframe::egui::{self, Align2, Color32, CornerRadius, Rect, Sense, Stroke, Vec2};
use crate::theme::Tip;

/// The gap left everywhere between the window's edges, the top bar, the tools bar and the cards
/// (Pixelmator Pro's): the canvas shows through it, so the cards seem to float on it, and the
/// page is fitted to the room between them.
pub const GAP: f32 = 10.0;
/// The options card and the Layers card are the same width, as Pixelmator Pro's two sidebars.
pub const CARD_W: f32 = 272.0;

/// The width of the sidebar holding a card: the card, the gap towards the canvas and, when
/// nothing else sits between it and the window's edge, the gap at that edge too.
pub fn side_w(edge_gap: bool) -> f32 {
    CARD_W + GAP + if edge_gap { GAP } else { 0.0 }
}

/// The palettes that open from the Tools sidebar's strip, per mode.
pub fn palettes(p: Persona) -> Vec<u8> {
    match p {
        // Text, fill and stroke are in Estilo, which shows what the selection has.
        // Color holds Muestras as its second section.
        Persona::Vector => vec![P_COLOR, P_STYLE, P_SYMBOLS, P_EFFECTS, P_TRANSFORM, P_ALIGN, P_GLYPHS, P_NAVIGATOR, P_HISTORY],
        Persona::Layout => vec![P_COLOR, P_STYLE, P_SYMBOLS, P_EFFECTS, P_STYLES, P_WRAP, P_GLYPHS, P_PREFLIGHT, P_HISTORY],
        Persona::Pixel => vec![P_COLOR, P_BRUSHES, P_ADJUST, P_EFFECTS, P_HISTOGRAM, P_NAVIGATOR, P_INFO, P_TRANSFORM, P_HISTORY],
        Persona::Trace => vec![P_COLOR, P_HISTOGRAM, P_NAVIGATOR, P_INFO, P_HISTORY],
        // Graph: a diagram is an object too (its colour, style, effects, place and size).
        Persona::Graph | Persona::Chart | Persona::Table | Persona::Pack => vec![P_COLOR, P_STYLE, P_EFFECTS, P_TRANSFORM, P_ALIGN, P_NAVIGATOR, P_HISTORY],
        // Stitch: Estilo holds a text's Carácter (its font, any installed or active one).
        Persona::Stitch => vec![P_COLOR, P_STYLE, P_TRANSFORM, P_ALIGN, P_NAVIGATOR, P_HISTORY],
        // Code and Math: their objects' colour, place and size.
        Persona::Code | Persona::Math | Persona::Ai | Persona::Font | Persona::Deck => vec![P_COLOR, P_STYLE, P_TRANSFORM, P_ALIGN, P_NAVIGATOR, P_HISTORY],
    }
}

impl App {
    /// The palettes kept open in the Tools sidebar for this mode.
    pub fn docked(&self) -> Vec<u8> {
        palettes(self.persona).into_iter().filter(|id| self.settings.dock.contains(id)).collect()
    }

    pub fn open_palette(&mut self, id: u8) {
        self.settings.right_open = true;
        // Text, fill and stroke live in Estilo (it shows what the selection has).
        let id = if matches!(id, P_CHARACTER | P_PARAGRAPH | P_FILL | P_OUTLINE) && !palettes(self.persona).contains(&id) { P_STYLE } else { id };
        // Muestras is the Color palette's second section.
        let id = if id == P_SWATCHES { P_COLOR } else { id };
        if self.docked().contains(&id) {
            self.dock_focus = Some(id);
        } else {
            self.spring = Some(id);
            self.spring_sticky = true;
            self.spring_left = None;
        }
    }

    pub fn toggle_dock(&mut self, id: u8) {
        if self.settings.dock.contains(&id) {
            self.settings.dock.retain(|x| *x != id);
        } else {
            self.settings.dock.push(id);
            if self.spring == Some(id) {
                self.spring = None;
            }
        }
        self.settings.save();
    }

    /// The Layers sidebar (left).
    pub fn layers_sidebar(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal;
        // The card keeps the gap to the canvas on its left and to the window's edge on its right.
        let m = ui.max_rect();
        let full = Rect::from_min_max(egui::pos2(m.right() - GAP - CARD_W, m.top() + GAP), egui::pos2(m.right() - GAP, m.bottom() - GAP));
        crate::theme::paint_card(ui, full, &pal);
        let full = full.shrink2(Vec2::new(2.0, 2.0));
        // Layers and Pages side by side in every mode (Draw's artboards and Pixel's canvases are
        // pages too).
        // The guides' editor has its tab beside Estilos while it's open (src/guides.rs).
        let guides = self.guide_ui.editor;
        let mut tab = if !guides && self.left_tab == 3 { 0 } else { self.left_tab };
        {
            let r = Rect::from_min_size(full.min + Vec2::new(10.0, 8.0), Vec2::new(full.width() - 20.0, 24.0));
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r));
            let tabs: &[(u8, &str)] = if guides { &[(0u8, "Capas"), (1u8, "Lienzos"), (2u8, "Estilos"), (3u8, "Guías")] } else { &[(0u8, "Capas"), (1u8, "Lienzos"), (2u8, "Estilos")] };
            crate::theme::segmented(&mut child, &pal, &mut tab, tabs, r.width());
            self.left_tab = tab;
        }
        let body = Rect::from_min_max(full.min + Vec2::new(8.0, 40.0), full.max - Vec2::new(8.0, 8.0));
        // A child that can't widen the panel: on the right side, wider content would push the
        // panel past the window's edge.
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(body));
        child.set_clip_rect(body.intersect(ui.clip_rect()));
        if tab == 1 {
            self.pages_panel(&mut child);
        } else if tab == 3 {
            egui::ScrollArea::vertical().id_salt("guides-side").auto_shrink(false).show(&mut child, |ui| {
                ui.spacing_mut().item_spacing = Vec2::new(6.0, 5.0);
                self.guide_editor(ui)
            });
        } else if tab == 2 {
            // The text's paragraph and character styles, to apply, make, update and remove.
            egui::ScrollArea::vertical().id_salt("styles-side").auto_shrink(false).show(&mut child, |ui| self.panel(ui, crate::studio::P_STYLES));
        } else {
            egui::ScrollArea::vertical().id_salt("layers-side").auto_shrink(false).show(&mut child, |ui| self.panel(ui, P_LAYERS));
        }
    }

    /// The options sidebar (right): the options of the tool in use and of the selection — they
    /// change as soon as another tool is chosen — then the palettes kept open, and the palette
    /// strip at the bottom.
    pub fn options_sidebar(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal;
        // The card keeps the gap to the canvas on its right (the tools bar's own gap, or the
        // window's, is on its left).
        let m = ui.max_rect();
        let card = Rect::from_min_max(egui::pos2(m.right() - GAP - CARD_W, m.top() + GAP), egui::pos2(m.right() - GAP, m.bottom() - GAP));
        crate::theme::paint_card(ui, card, &pal);
        let full = card.shrink2(Vec2::new(2.0, 2.0));
        let y = full.top() + 2.0;
        let now = ui.input(|i| i.time);
        // The palette strip at the bottom.
        let strip_h = 40.0;
        let strip = Rect::from_min_max(egui::pos2(full.left(), full.bottom() - strip_h), full.max);
        // Options and the palettes kept open.
        let body = Rect::from_min_max(egui::pos2(full.left() + 10.0, y + 8.0), egui::pos2(full.right() - 8.0, strip.top() - 4.0));
        let docked = self.docked();
        let focus = self.dock_focus.take();
        ui.scope_builder(egui::UiBuilder::new().max_rect(body), |ui| {
            egui::ScrollArea::vertical().id_salt(("tool-options", self.persona.idx())).auto_shrink(false).show(ui, |ui| {
                ui.spacing_mut().item_spacing = Vec2::new(6.0, 5.0);
                // Visualización ▸ Opciones de herramientas hides them, leaving the grid compact.
                {
                    self.panel_properties(ui);
                }
                // The palettes kept here, each in a card as wide as the others.
                for id in &docked {
                    ui.add_space(3.0);
                    crate::theme::section_frame(&pal).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        let (name, icon) = panel_name(*id);
                        let open_key = egui::Id::new(("dock-open", *id));
                        let mut open = ui.data(|d| d.get_temp::<bool>(open_key)).unwrap_or(true) || focus == Some(*id);
                        let (r, row) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 18.0), Sense::click());
                        crate::icons::paint(ui, icon, Rect::from_center_size(egui::pos2(r.left() + 7.0, r.center().y), Vec2::splat(13.0)), pal.muted);
                        ui.painter().text(egui::pos2(r.left() + 19.0, r.center().y), Align2::LEFT_CENTER, name, crate::theme::semibold(12.0), if focus == Some(*id) { pal.accent } else { pal.ink });
                        // The chevron at the far right folds it; the pin just before it.
                        crate::theme::chevron(ui.painter(), egui::pos2(r.right() - 6.0, r.center().y), 8.0, if open { crate::theme::Dir::Down } else { crate::theme::Dir::Right }, if row.hovered() { pal.ink } else { pal.muted });
                        let pin = Rect::from_center_size(egui::pos2(r.right() - 28.0, r.center().y), Vec2::splat(18.0));
                        let pr = ui.interact(pin, ui.id().with(("unpin", *id)), Sense::click()).tip("Quitar de la barra lateral");
                        crate::icons::paint(ui, "pin-off", pin.shrink(3.0), if pr.hovered() { pal.ink } else { pal.accent });
                        if pr.clicked() {
                            self.toggle_dock(*id);
                        } else if row.clicked() {
                            open = !open;
                        }
                        ui.data_mut(|d| d.insert_temp(open_key, open));
                        if focus == Some(*id) {
                            ui.scroll_to_rect(r, Some(egui::Align::TOP));
                        }
                        if open {
                            ui.add_space(5.0);
                            self.panel(ui, *id);
                        }
                        if let Some(t) = crate::theme::notes_of(ui, crate::studio::palette_notes_id(*id)) {
                            row.tip(t);
                        }
                    });
                }
            });
        });
        ui.painter().line_segment([strip.left_top(), strip.right_top()], Stroke::new(1.0, pal.line));
        let list = palettes(self.persona);
        let w = ((strip.width() - 12.0) / list.len() as f32).min(32.0);
        let mut hovered: Option<u8> = None;
        for (i, id) in list.iter().enumerate() {
            let r = Rect::from_center_size(egui::pos2(strip.left() + 6.0 + w * (i as f32 + 0.5), strip.center().y), Vec2::new(w - 2.0, 28.0));
            let (name, icon) = panel_name(*id);
            let resp = ui.interact(r, ui.id().with(("strip", *id)), Sense::click());
            let pinned = docked.contains(id);
            let open = self.spring == Some(*id);
            if open {
                ui.painter().rect_filled(r, CornerRadius::same(6), pal.sel);
            } else if resp.hovered() {
                ui.painter().rect_filled(r, CornerRadius::same(6), pal.hover);
            }
            crate::icons::paint(ui, icon, Rect::from_center_size(r.center(), Vec2::splat(16.0)), if open || resp.hovered() { pal.ink } else { pal.muted });
            if pinned {
                ui.painter().circle_filled(egui::pos2(r.center().x, r.bottom() - 1.0), 2.0, pal.accent);
            }
            let resp = resp.tip(if pinned { format!("{name} (en la barra lateral)") } else { format!("{name}: clic o pausa el puntero para abrirla; el alfiler la deja en la barra lateral") });
            if resp.hovered() {
                hovered = Some(*id);
            }
            if resp.clicked() {
                if pinned {
                    self.dock_focus = Some(*id);
                } else if open && self.spring_sticky {
                    self.spring = None;
                    self.spring_sticky = false;
                } else {
                    // Chosen with a click, it stays open to keep using it (its × closes it).
                    self.spring = Some(*id);
                    self.spring_sticky = true;
                    self.spring_left = None;
                }
            }
        }
        match hovered {
            // A palette kept open stays; hovering others doesn't swap it.
            Some(_) if self.spring_sticky && self.spring.is_some() => self.rail_hover = None,
            Some(id) if !docked.contains(&id) => {
                let since = *self.rail_hover.get_or_insert((id, now));
                if since.0 != id {
                    self.rail_hover = Some((id, now));
                } else if (self.spring.is_some() && self.spring != Some(id)) || (self.spring.is_none() && now - since.1 > 0.55) {
                    self.spring = Some(id);
                    self.spring_left = None;
                }
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(120));
            }
            _ => self.rail_hover = None,
        }
        self.rail_rect = strip;
    }

    /// A palette that springs open next to the options sidebar.
    pub fn spring_palette(&mut self, ctx: &egui::Context) {
        let Some(id) = self.spring else { return };
        if !palettes(self.persona).contains(&id) {
            self.spring = None;
            return;
        }
        let pal = self.pal;
        // As wide as the sidebars' cards and as tall as its content (measured in the last frame),
        // up to the window's height: the whole palette shows, without scrolling when it fits.
        let fit_key = egui::Id::new(("spring-content", id));
        let content_h = ctx.data(|d| d.get_temp::<f32>(fit_key)).unwrap_or(420.0);
        let size = Vec2::new(CARD_W, (content_h + 44.0).min(ctx.content_rect().height() - 80.0).max(160.0));
        // The options card is on the left: its palettes spring open to its right, over the canvas.
        let right_side = self.rail_rect.center().x > ctx.content_rect().center().x;
        let x = if right_side { self.rail_rect.left() - size.x - 10.0 } else { self.rail_rect.right() + 10.0 };
        let pos = egui::pos2(x, (self.rail_rect.bottom() - size.y).max(60.0));
        let mut pin = false;
        let mut close = false;
        let area = egui::Area::new(egui::Id::new("spring-palette")).order(egui::Order::Foreground).fixed_pos(pos).show(ctx, |ui| {
            let card = Rect::from_min_size(ui.max_rect().min, size);
            ui.painter().add(egui::epaint::Shadow { offset: [0, 6], blur: 24, spread: 0, color: Color32::from_black_alpha(if pal.dark { 120 } else { 45 }) }.as_shape(card, CornerRadius::same(crate::theme::CARD_RADIUS)));
            crate::theme::paint_card(ui, card, &pal);
            let (name, icon) = panel_name(id);
            crate::icons::paint(ui, icon, Rect::from_center_size(egui::pos2(card.left() + 18.0, card.top() + 17.0), Vec2::splat(14.0)), pal.muted);
            ui.painter().text(egui::pos2(card.left() + 32.0, card.top() + 17.0), Align2::LEFT_CENTER, name, crate::theme::semibold(12.5), pal.ink);
            let pr = Rect::from_center_size(egui::pos2(card.right() - 18.0, card.top() + 17.0), Vec2::splat(22.0));
            let presp = ui.interact(pr, ui.id().with(("pin", id)), Sense::click()).tip("Dejarla en la barra lateral");
            if presp.hovered() {
                ui.painter().rect_filled(pr, CornerRadius::same(5), pal.hover);
            }
            crate::icons::paint(ui, "pin", pr.shrink(4.0), pal.muted);
            pin = presp.clicked();
            // Pixelmator's close button: a small circle with ×, left of the pin.
            let xr = Rect::from_center_size(egui::pos2(card.right() - 44.0, card.top() + 17.0), Vec2::splat(20.0));
            let xresp = ui.interact(xr, ui.id().with(("spring-close", id)), Sense::click()).tip("Cerrar");
            ui.painter().circle_filled(xr.center(), 8.0, if xresp.hovered() { pal.hover } else { if pal.dark { Color32::from_white_alpha(18) } else { Color32::from_black_alpha(14) } });
            crate::icons::paint(ui, "x", Rect::from_center_size(xr.center(), Vec2::splat(10.0)), if xresp.hovered() { pal.ink } else { pal.muted });
            close = xresp.clicked();
            let body = Rect::from_min_max(egui::pos2(card.left() + 10.0, card.top() + 34.0), egui::pos2(card.right() - 10.0, card.bottom() - 8.0));
            // The title shows what the palette describes outside its sections.
            let title = Rect::from_min_max(egui::pos2(card.left() + 8.0, card.top() + 6.0), egui::pos2(card.right() - 58.0, card.top() + 28.0));
            let title = ui.interact(title, ui.id().with(("spring-title", id)), Sense::hover());
            ui.scope_builder(egui::UiBuilder::new().max_rect(body), |ui| {
                let out = egui::ScrollArea::vertical().id_salt(("spring", id)).auto_shrink(false).show(ui, |ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(6.0, 5.0);
                    self.panel(ui, id);
                });
                if let Some(t) = crate::theme::notes_of(ui, crate::studio::palette_notes_id(id)) {
                    title.tip(t);
                }
                let h = out.content_size.y;
                if (h - content_h).abs() > 1.0 {
                    ui.data_mut(|d| d.insert_temp(fit_key, h));
                    ui.ctx().request_repaint();
                }
            });
            ui.allocate_rect(card, Sense::hover());
        });
        if pin {
            self.spring_sticky = false;
            self.toggle_dock(id);
            return;
        }
        if close {
            self.spring = None;
            self.spring_sticky = false;
            return;
        }
        let now = ctx.input(|i| i.time);
        let inside = ctx.input(|i| i.pointer.hover_pos()).map(|p| area.response.rect.expand(10.0).contains(p) || self.rail_rect.contains(p)).unwrap_or(false);
        let busy = ctx.input(|i| i.pointer.any_down()) || ctx.any_popup_open() || ctx.egui_wants_keyboard_input();
        if inside || busy || self.spring_sticky {
            self.spring_left = None;
        } else {
            let since = *self.spring_left.get_or_insert(now);
            if now - since > 0.7 {
                self.spring = None;
                self.spring_left = None;
            }
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) && !ctx.egui_wants_keyboard_input() {
            self.spring = None;
            self.spring_sticky = false;
        }
    }
}
