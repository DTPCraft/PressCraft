//! What the tools do on the canvas: pointer presses, drags and releases for every tool.

use crate::app::{App, DocTab, Persona, TextEdit};
use crate::model::*;
use crate::raster::{BrushMode, BrushParams, SelOp, Selection, StrokeBuf};
use crate::tools::*;
use eframe::egui::{self, Pos2, Rect, Vec2};
use kurbo::{Affine, BezPath, Point, Shape as _};

impl App {
    pub(crate) fn page_point(&self, tab: &DocTab, pos: Pos2) -> (usize, Point) {
        let board = crate::canvas::screen_to_board(tab, self.canvas_rect, pos);
        let page = crate::canvas::page_at(tab, board);
        let o = tab.origins()[page];
        (page, Point::new(board.x - o.x, board.y - o.y))
    }

    pub(crate) fn to_page(&self, page: usize, pos: Pos2) -> Point {
        let tab = &self.docs[self.active];
        let b = crate::canvas::screen_to_board(tab, self.canvas_rect, pos);
        let origins = tab.origins();
        let o = origins[page.min(origins.len().saturating_sub(1))];
        Point::new(b.x - o.x, b.y - o.y)
    }

    /// Pointer work on the canvas for the current tool.
    pub fn canvas_input(&mut self, ui: &mut egui::Ui, resp: &egui::Response) {
        let ctx = ui.ctx().clone();
        let tool = if self.space_down { Tool::Hand } else { self.tool() };
        // Relleno and Trazado keep the chosen object in edit mode on the Lienzo: it moves,
        // scales, turns and has its centre point as with the selection, while the options show
        // only the tool's own.
        let near_page_handle = |app: &App| -> bool {
            let Some(pos) = resp.hover_pos().or_else(|| resp.interact_pointer_pos()) else { return false };
            let Some(tab) = app.docs.get(app.active) else { return false };
            let (page, p) = app.page_point(tab, pos);
            app.page_handles(page).into_iter().any(|(_, q)| q.distance(p) <= 9.0 / tab.zoom)
        };
        // The eyedropper keeps the chosen objects in edit mode too: on their handles, their centre
        // point or on them, the pointer moves, scales, turns, reflects and slants them; anywhere
        // else it takes colours.
        let has_sel = self.docs.get(self.active).is_some_and(|t| !t.sel.is_empty());
        let eyedrop_grab = |app: &App| -> bool {
            let down = ctx.input(|i| i.pointer.any_down());
            let at = if down { ctx.input(|i| i.pointer.press_origin()) } else { resp.hover_pos() };
            at.is_some_and(|p| app.sel_grab_at(p))
        };
        let tool = match tool {
            Tool::Gradient | Tool::Outline if self.persona != Persona::Pixel => Tool::Move,
            Tool::PageTool if has_sel && !matches!(self.drag, Drag::PageResize { .. }) && !near_page_handle(self) => Tool::Move,
            Tool::Eyedropper if self.persona != Persona::Pixel && has_sel && (!matches!(self.drag, Drag::None) || eyedrop_grab(self)) => Tool::Move,
            t => t,
        };
        let mods = ctx.input(|i| i.modifiers);
        self.mods_now = mods;
        let Some(tab) = self.docs.get(self.active) else { return };
        let tol = 4.0 / tab.zoom;
        let hover = resp.hover_pos();
        if let Some(p) = hover {
            let (page, pt) = self.page_point(tab, p);
            self.cursor_pt = Some((page, pt));
            self.hover_id = if matches!(tool, Tool::Move | Tool::Node | Tool::Fill | Tool::Knife) && matches!(self.drag, Drag::None) {
                tab.pages().get(page).and_then(|pg| hit_test(pg, pt, tol, mods.command))
            } else {
                None
            };
        } else {
            self.cursor_pt = None;
            self.hover_id = None;
        }
        if let Some((page, pt)) = self.cursor_pt {
            self.hover_extra(page, pt);
        }
        self.set_cursor(&ctx, tool);
        if resp.hovered() {
            let (scroll, zdelta) = ctx.input(|i| (i.smooth_scroll_delta, i.zoom_delta()));
            let rect = self.canvas_rect;
            let tab = &mut self.docs[self.active];
            if zdelta != 1.0 {
                if let Some(p) = hover {
                    let z = tab.zoom * zdelta as f64;
                    crate::canvas::zoom_at(tab, rect, p, z);
                }
            } else if scroll != Vec2::ZERO {
                tab.pan += scroll;
            }
        }
        if resp.drag_started_by(egui::PointerButton::Middle) {
            let tab = &self.docs[self.active];
            self.drag = Drag::Pan { start_pan: tab.pan, start: resp.interact_pointer_pos().unwrap_or_default() };
        }
        let pos = resp.interact_pointer_pos().or(hover);
        // ⌥ with a mesh node or a gradient colour chosen: the pointer is an eyedropper with a
        // cross (the tool stays), and a click takes the colour under it for that node or colour.
        if mods.alt && self.alt_pick_on() {
            if let Some(h) = hover {
                paint_eyedropper(ui, h, true);
            }
            if resp.clicked() || resp.drag_started_by(egui::PointerButton::Primary) {
                if let Some(p) = ctx.input(|i| i.pointer.press_origin()).or(pos) {
                    let (page, pt) = self.page_point(&self.docs[self.active], p);
                    if let Some(c) = self.sample_color(page, pt) {
                        self.alt_pick_apply(c);
                    }
                }
                return;
            }
            if resp.dragged() {
                return;
            }
        }
        // The eyedropper: the pointer is one. A click takes the colour under it (for the chosen
        // objects, or as the current colour); dragged, the colour it takes goes along, like a
        // colour from the Color palette, to fill (or, on an edge or with ⌥, stroke) any object it
        // is let go on.
        if tool == Tool::Eyedropper {
            if let Some(h) = hover.filter(|_| !egui::DragAndDrop::has_any_payload(&ctx)) {
                paint_eyedropper(ui, h, false);
            }
            if self.persona != Persona::Pixel {
                if resp.drag_started_by(egui::PointerButton::Primary) {
                    if let Some(p) = ctx.input(|i| i.pointer.press_origin()).or(pos) {
                        let (page, pt) = self.page_point(&self.docs[self.active], p);
                        if let Some(c) = self.sample_color(page, pt) {
                            self.fill = Paint::Solid(c);
                            egui::DragAndDrop::set_payload(&ctx, crate::dropstyle::StyleDrop::Color(c));
                        }
                    }
                    return;
                }
                if resp.dragged() || resp.drag_stopped() {
                    return;
                }
            }
        }
        if resp.drag_started_by(egui::PointerButton::Primary) {
            // Where the button went down: egui only calls it a drag once the pointer has moved a
            // few points, and from there small targets (nodes, handles, the page's edges) would
            // be missed.
            if let Some(p) = ctx.input(|i| i.pointer.press_origin()).or(pos) {
                self.press(&ctx, tool, p, mods);
            }
        } else if resp.clicked() {
            if let Some(p) = pos {
                self.press(&ctx, tool, p, mods);
                self.release(tool, p, mods);
            }
        }
        if resp.dragged() {
            if let Some(p) = pos {
                self.drag_to(p, mods);
            }
        }
        if resp.drag_stopped() {
            match pos {
                Some(p) => self.release(tool, p, mods),
                None => self.drag = Drag::None,
            }
        }
        if resp.double_clicked() {
            if let Some(p) = pos {
                self.double_click(tool, p);
            }
        }
    }

    fn set_cursor(&self, ctx: &egui::Context, tool: Tool) {
        use egui::CursorIcon as C;
        // A chosen table's lines and tabs.
        if matches!(self.drag, Drag::None | Drag::TableLine { .. }) {
            if let Some(c) = ctx.input(|i| i.pointer.hover_pos()).filter(|h| self.canvas_rect.contains(*h)).and_then(|h| self.table_cursor(h)) {
                ctx.set_cursor_icon(c);
                return;
            }
        }
        let c = match tool {
            Tool::Hand => {
                if matches!(self.drag, Drag::Pan { .. }) {
                    C::Grabbing
                } else {
                    C::Grab
                }
            }
            Tool::Zoom => C::ZoomIn,
            Tool::ArtText | Tool::FrameText => C::Text,
            Tool::Move if self.hover_id.is_some() => C::Move,
            Tool::Move | Tool::Node => C::Default,
            Tool::Eyedropper | Tool::Fill | Tool::Bucket => C::PointingHand,
            // Trace: a hand over the pictures; the cross while picking the background's colour.
            Tool::Trace if !self.trace.picking => C::PointingHand,
            // Graph: the arrow over diagrams (a click on the Lienzo makes one); the cross links.
            Tool::Diagram => C::Default,
            Tool::GraphLink => C::Crosshair,
            // Chart: a hand over charts (picks a series), the cross to draw a new one.
            Tool::Chart if self.hover_id.is_some() => C::PointingHand,
            _ => C::Crosshair,
        };
        if let Some(p) = ctx.input(|i| i.pointer.hover_pos()) {
            if self.canvas_rect.contains(p) && self.dialog.is_none() {
                ctx.set_cursor_icon(c);
            }
        }
    }

    fn press(&mut self, ctx: &egui::Context, tool: Tool, pos: Pos2, mods: egui::Modifiers) {
        // Another tool on the Lienzo ends the formula being edited.
        if self.math_edit.is_some() && tool != Tool::Formula {
            self.math_end();
        }
        let now = ctx.input(|i| i.time);
        let Some(tab) = self.docs.get(self.active) else { return };
        let (page, pt) = self.page_point(tab, pos);
        let tol = 4.0 / tab.zoom;
        // A press on the Lienzo lets a chosen gradient colour go (a click on a colour chooses it
        // again when it is let go).
        self.grad_stop = None;
        // A click outside the text being edited ends editing (except with the text tools).
        if !matches!(tool, Tool::ArtText | Tool::FrameText) {
            self.docs[self.active].text = None;
        }
        // Graph's and Chart's tools pick any other object under them (chosen with the selection,
        // ready to move, scale or edit), so everything on the page answers in these modes too.
        let tool = if matches!(tool, Tool::Diagram | Tool::GraphLink | Tool::Chart | Tool::Cell | Tool::Pack) {
            let hit = self.docs[self.active].pages().get(page).and_then(|pg| crate::tools::hit_test(pg, pt, tol, false));
            let own = hit.and_then(|id| self.docs[self.active].doc.get(id)).is_some_and(|n| match (&n.kind, tool) {
                (Kind::Shape(s), Tool::Chart) => matches!(s.geom, Geom::Chart(_)),
                (Kind::Shape(s), Tool::Cell) => matches!(s.geom, Geom::Table(_)),
                (Kind::Shape(s), Tool::Pack) => matches!(s.geom, Geom::Pack(_)),
                (Kind::Shape(s), _) => matches!(s.geom, Geom::Diagram(_)),
                _ => false,
            });
            if hit.is_some() && !own {
                self.set_tool(Tool::Move);
                Tool::Move
            } else {
                tool
            }
        } else {
            tool
        };
        // The tools of interact2.rs (3-point shapes, connectors, tables, effects, pages...).
        if self.press_extra(tool, page, pt, mods) {
            return;
        }
        match tool {
            Tool::Hand => {
                let tab = &self.docs[self.active];
                self.drag = Drag::Pan { start_pan: tab.pan, start: pos };
            }
            // Trace: the picture to trace, or (picking) the background's colour on it.
            Tool::Trace => self.trace_press(page, pt, pos),
            Tool::Zoom => self.drag = Drag::ZoomRect { start: pos, cur: pos },
            Tool::Move => self.press_move(page, pt, pos, mods),
            Tool::Node => self.press_node(page, pt, pos, mods),
            Tool::Pen => {
                let pt = self.snapped(page, pt, &[], mods);
                self.press_pen(page, pt, pos)
            }
            Tool::Pencil | Tool::VBrush | Tool::Calligraphic => self.drag = Drag::Free { page, tool, pts: vec![pt] },
            // Every shape of «Formas y figuras» is dragged out like the rectangle (a click makes it
            // 100 points wide).
            Tool::Rect | Tool::Ellipse | Tool::Polygon | Tool::Star | Tool::Shape(_) | Tool::Line | Tool::RectFrame | Tool::EllipseFrame => {
                // What was just drawn keeps its box: its handles resize it, its corners turn it,
                // and its own handles (corners, points) change it.
                if self.press_shape_handle(pt, pos, mods) || self.press_handles(page, pt, pos) {
                    return;
                }
                let pt = self.snapped(page, pt, &[], mods);
                self.drag = Drag::Create { page, tool, start: pt, node: None };
            }
            Tool::FrameText | Tool::ArtText => {
                let tab = &self.docs[self.active];
                let hit = tab.pages().get(page).and_then(|pg| hit_test(pg, pt, tol, true));
                let hit_text = hit.filter(|id| matches!(tab.doc.get(*id).map(|n| &n.kind), Some(Kind::Text(_))));
                let hit_table = hit.is_some_and(|id| matches!(tab.doc.get(id).map(|n| &n.kind), Some(Kind::Shape(s)) if matches!(s.geom, Geom::Table(_))));
                if hit_table {
                    // A table (in a text frame or on its own): its cells, as in Board — a click
                    // types into one, a drag chooses several.
                    self.docs[self.active].text = None;
                    self.cell_press(page, pt, mods.shift);
                } else if let Some(id) = hit_text {
                    self.begin_text_edit(id, Some(pt), mods.shift);
                    self.drag = Drag::TextSelect { node: id };
                } else if self.type_on_outline(page, pt, tol * 1.5) {
                    // On the edge of a shape or a line: text along it (Illustrator's and
                    // Affinity's path text).
                } else {
                    // The Text tool: dragging draws a text frame; a click (let go without moving)
                    // makes artistic text there instead (see release). Where it starts snaps to
                    // guides, the grid and other objects, as shapes do.
                    self.docs[self.active].text = None;
                    let start = self.snapped(page, pt, &[], mods);
                    self.drag = Drag::Create { page, tool: Tool::FrameText, start, node: None };
                }
            }
            // On the chosen object's gradient, its ends and stops are dragged; elsewhere a drag
            // lays a new gradient.
            Tool::Gradient => {
                // A pattern, texture, dots or procedural fill: its tile's handles first.
                if !self.press_grad_handle(pos) && !self.press_fill_gizmo(pos) {
                    self.drag = Drag::GradientDrag { page, start: pt, cur: pt };
                }
            }
            Tool::Fill => {
                let fill = self.fill.clone();
                let tab = &self.docs[self.active];
                if let Some(id) = tab.pages().get(page).and_then(|pg| hit_test(pg, pt, tol, true)) {
                    self.edit("Relleno", |t| {
                        if let Some(n) = t.doc.get_mut(id) {
                            match &mut n.kind {
                                Kind::Shape(s) => s.fill = fill,
                                Kind::Text(tx) => tx.fill = fill,
                                _ => {}
                            }
                        }
                    });
                }
            }
            // Draw and Form: a line across objects splits them (a click on a curve still cuts it).
            Tool::Knife if matches!(self.persona, Persona::Vector | Persona::Layout) => {
                self.drag = if self.knife_free { Drag::KnifeFree { page, pts: vec![pt] } } else { Drag::KnifeLine { page, start: pt, cur: pt } };
            }
            Tool::Knife => {
                let tab = &self.docs[self.active];
                if let Some(id) = tab.pages().get(page).and_then(|pg| hit_test(pg, pt, tol * 2.0, true)) {
                    if matches!(tab.doc.get(id).map(|n| &n.kind), Some(Kind::Shape(_))) {
                        self.edit("Cortar trazado", |t| {
                            let Some(mut node) = t.doc.get(id).cloned() else { return };
                            let tail = cut_path(&mut node, pt, tol * 2.0);
                            replace_node(&mut t.doc, id, node.clone());
                            // Both pieces stay selected, ready for their fill, outline and effects.
                            t.sel = vec![id];
                            if let Some(tail) = tail {
                                let nid = t.doc.new_id();
                                let mut n2 = node.clone();
                                n2.id = nid;
                                n2.name = format!("{} (2)", node.name);
                                if let Kind::Shape(s) = &mut n2.kind {
                                    s.geom = Geom::Path(tail);
                                }
                                if let Some(p) = t.doc.find(id) {
                                    if let Some((list, i)) = t.doc.siblings_mut(&p) {
                                        list.insert(i + 1, n2);
                                    }
                                }
                                t.sel.push(nid);
                            }
                        });
                    }
                }
            }
            Tool::Eyedropper => {
                if let Some(c) = self.sample_color(page, pt) {
                    if self.persona == Persona::Pixel {
                        if mods.alt {
                            self.bg = c;
                        } else {
                            self.fg = c;
                        }
                    } else if mods.alt {
                        self.stroke.paint = Paint::Solid(c);
                        self.apply_paint_to_selection(false);
                    } else {
                        self.fill = Paint::Solid(c);
                        self.apply_paint_to_selection(true);
                    }
                }
            }
            Tool::MarqueeRect | Tool::MarqueeEllipse | Tool::Lasso => {
                let op = sel_op(mods, self.sel_opts.op);
                self.drag = Drag::SelShape { page, tool, start: pt, pts: vec![pt], op };
            }
            Tool::PolyLasso => {
                let op = sel_op(mods, self.sel_opts.op);
                match &mut self.drag {
                    Drag::SelShape { tool: Tool::PolyLasso, pts, .. } => pts.push(pt),
                    _ => self.drag = Drag::SelShape { page, tool, start: pt, pts: vec![pt, pt], op },
                }
            }
            Tool::Wand => {
                let op = sel_op(mods, self.sel_opts.op);
                self.magic_wand(page, pt, op);
            }
            Tool::Crop => {
                self.drag = Drag::CropDrag { page, start: pt };
                self.crop = Some((page, kurbo::Rect::from_points(pt, pt)));
            }
            Tool::Bucket => self.bucket_fill(page, pt, now),
            t if is_pixel_brush(t) => {
                if t == Tool::Clone && mods.alt {
                    if let Some(lid) = self.ensure_pixel_layer(page, false) {
                        if let Some(lp) = self.layer_px(lid, pt) {
                            self.clone_src = Some((lid, lp.0, lp.1));
                            self.notify("Origen del tampón definido", now);
                        }
                    }
                    return;
                }
                self.begin_paint(page, pt, t);
            }
            _ => {}
        }
    }

    /// The page's own guide within 3 points of the pointer (guides shown), as (page, index).
    pub(crate) fn guide_at(&self, pos: Pos2) -> Option<(usize, usize)> {
        if !self.settings.guides {
            return None;
        }
        let tab = self.docs.get(self.active)?;
        let (page, _) = self.page_point(tab, pos);
        let a = crate::canvas::xf_to_screen(tab, self.canvas_rect, page);
        let pg = tab.pages().get(page)?;
        let i = pg.guides.iter().position(|g| {
            let s = a * if g.vertical { Point::new(g.pos, 0.0) } else { Point::new(0.0, g.pos) };
            if g.vertical { (s.x as f32 - pos.x).abs() <= 3.0 } else { (s.y as f32 - pos.y).abs() <= 3.0 }
        })?;
        Some((page, i))
    }

    /// The selection's box under the pointer (Move and the drawing tools show it): its centre
    /// point moves, a handle scales, just outside a corner turns it about the centre point. True
    /// when one was taken.
    fn press_handles(&mut self, page: usize, pt: Point, pos: Pos2) -> bool {
        let rect = self.canvas_rect;
        let tab = &self.docs[self.active];
        let (Some((frame, b)), Some(sp)) = (tab.sel_box(), tab.sel_page()) else { return false };
        if sp != page || tab.text.is_some() {
            return false;
        }
        // The box as it is on screen: one object's turns and slants with it.
        let corners = crate::tools::box_corners(crate::canvas::xf_to_screen(tab, rect, sp) * frame, b);
        let center = tab.pivot_point().unwrap_or(frame * b.center());
        if crate::canvas::page_to_screen(tab, rect, sp, center).distance(pos) <= 7.0 {
            self.drag = Drag::Pivot { page };
            return true;
        }
        let orig: Vec<(u64, Node)> = tab.sel.iter().filter_map(|id| tab.doc.get(*id).map(|n| (*id, n.clone()))).collect();
        match crate::tools::handle_zone(&corners, pos) {
            Some(crate::tools::HandleZone::Scale(i)) => {
                self.docs[self.active].snapshot("Escalar");
                self.drag = Drag::Scale { page, handle: i, frame, bounds: b, orig };
                true
            }
            Some(crate::tools::HandleZone::Rotate(_)) => {
                let a = (pt.y - center.y).atan2(pt.x - center.x);
                self.docs[self.active].snapshot("Rotar");
                self.drag = Drag::Rotate { page, center, start_angle: a, orig };
                true
            }
            Some(crate::tools::HandleZone::Skew(i)) => {
                self.docs[self.active].snapshot("Inclinar");
                self.drag = Drag::Skew { page, handle: i, frame, bounds: b, start: pt, orig };
                true
            }
            None => false,
        }
    }

    fn press_move(&mut self, page: usize, pt: Point, pos: Pos2, mods: egui::Modifiers) {
        // A guide under the pointer is moved (on every page with ⌥ or when the page options link
        // them); dropped on a ruler it goes away.
        if let Some((gp, i)) = self.guide_at(pos) {
            let tab = &mut self.docs[self.active];
            if let Some(g) = tab.pages().get(gp).and_then(|p| p.guides.get(i)).copied() {
                let all = mods.alt || tab.doc.look.guides_all;
                tab.snapshot("Mover guía");
                self.drag = Drag::Guide { page: gp, vertical: g.vertical, pos: g.pos, all };
                return;
            }
        }
        // Relleno on a mesh fill: its nodes come first.
        if self.mesh_press(pt) {
            return;
        }
        // The chosen object's effects show their handles on it (a transparency's ends, a shadow's
        // offset, an extrusion, an envelope, a perspective, a warp): they come first.
        if self.docs[self.active].sel.len() == 1 {
            let zoom = self.docs[self.active].zoom;
            if let Some((id, kind, idx, _)) = self.live_fx_handles().into_iter().find(|h| h.3.distance(pt) <= 8.0 / zoom) {
                let tab = &mut self.docs[self.active];
                if let Some(orig) = tab.doc.get(id).cloned() {
                    tab.snapshot(match kind {
                        4 => "Transparencia",
                        5 => "Sombra",
                        3 => "Extrusión",
                        2 => "Deformación",
                        1 => "Perspectiva",
                        _ => "Envoltura",
                    });
                    self.drag = Drag::FxHandle { node: id, kind, idx, orig };
                }
                return;
            }
        }
        // The chosen object's gradient shows on it: its ends turn and stretch it, its stops slide
        // along it (drawn over the box's handles, they come first).
        if self.docs[self.active].sel.len() == 1 && (self.press_repeat_handle(pos) || self.press_grad_handle(pos) || self.press_fill_gizmo(pos)) {
            return;
        }
        if self.press_handles(page, pt, pos) {
            return;
        }
        // A chosen table: its tabs, the lines between its cells and (pressed again) its cells.
        if self.table_press(page, pt, pos, mods) {
            return;
        }
        // A chosen diagram pressed again on one of its nodes: that node moves on its own.
        if self.graph_press_inside(page, pt, mods) {
            return;
        }
        // A chart: its texts are chosen (and its titles and legend dragged) on their own, its
        // values choose their series; empty space chooses the whole chart.
        if self.chart_press_inside(page, pt, mods) {
            return;
        }
        let tab = &self.docs[self.active];
        let tol = 4.0 / tab.zoom;
        let hit = tab.pages().get(page).and_then(|pg| hit_test(pg, pt, tol, mods.command));
        // A frame or clipping mask already chosen, pressed again on what it holds: that content
        // is chosen, to move, turn, flip, scale or bend it inside the frame.
        let hit = match hit {
            Some(id) if tab.sel == [id] && !mods.shift => tab
                .doc
                .get(id)
                .and_then(|n| match &n.kind {
                    Kind::Shape(_) if !n.children.is_empty() => n.children.iter().rev().find(|c| c.visible && !c.locked && crate::tools::node_hit(c, pt, tol)).map(|c| c.id),
                    _ => None,
                })
                .or(Some(id)),
            h => h,
        };
        let tab = &mut self.docs[self.active];
        match hit {
            Some(id) => {
                if mods.shift {
                    if let Some(i) = tab.sel.iter().position(|x| *x == id) {
                        tab.sel.remove(i);
                        return;
                    }
                    tab.sel.push(id);
                } else if !tab.sel.contains(&id) {
                    tab.sel = vec![id];
                }
                tab.page = page;
                let mut ids = tab.sel.clone();
                ids.retain(|i| tab.page_of(*i) == Some(page));
                let dirty_before = tab.dirty;
                if mods.alt {
                    tab.snapshot("Duplicar");
                    let mut copies = vec![];
                    for id in &ids {
                        if let Some(p) = tab.doc.find(*id) {
                            let mut n = tab.doc.node(&p).unwrap().clone();
                            let mut next = tab.doc.next_id + 1;
                            n.reassign_ids(&mut next);
                            tab.doc.next_id = next;
                            let nid = n.id;
                            if let Some((list, i)) = tab.doc.siblings_mut(&p) {
                                list.insert(i + 1, n);
                            }
                            copies.push(nid);
                        }
                    }
                    duplicate_stories(&mut tab.doc, &copies);
                    tab.sel = copies.clone();
                    ids = copies;
                } else {
                    tab.snapshot("Mover");
                }
                let orig: Vec<(u64, Node)> = ids.iter().filter_map(|id| tab.doc.get(*id).map(|n| (*id, n.clone()))).collect();
                let bounds = orig.iter().filter_map(|(_, n)| n.page_bounds()).reduce(|a, b| a.union(b)).unwrap_or(kurbo::Rect::ZERO);
                self.drag = Drag::MoveSel { page, start: pt, orig, bounds, moved: false, was_dirty: dirty_before };
            }
            None => {
                if !mods.shift {
                    tab.sel.clear();
                }
                tab.page = page;
                self.drag = Drag::Marquee { page, start: pt, cur: pt, add: mods.shift };
            }
        }
    }

    /// The nodes of object `id` chosen with the Node tool (sub-path, node), the last clicked first.
    pub(crate) fn nodes_chosen(&self, id: u64) -> Vec<(usize, usize)> {
        let mut v: Vec<(usize, usize)> = vec![];
        for (n, s, i) in self.node_sel.iter().chain(self.node_more.iter()) {
            if *n == id && !v.contains(&(*s, *i)) {
                v.push((*s, *i));
            }
        }
        v
    }

    fn node_chosen(&self, key: (u64, usize, usize)) -> bool {
        self.node_sel == Some(key) || self.node_more.contains(&key)
    }

    /// A live shape's own handle under the pointer (a rectangle's corner, a star's points): its
    /// drag starts. ⇧ on a corner adds it to the corners chosen (or takes it out).
    pub(crate) fn press_shape_handle(&mut self, pt: Point, pos: Pos2, mods: egui::Modifiers) -> bool {
        let rect = self.canvas_rect;
        let tab = &self.docs[self.active];
        for id in tab.sel.clone() {
            let Some(n) = tab.doc.get(id) else { continue };
            let Kind::Shape(s) = &n.kind else { continue };
            if !crate::tools::has_shape_handles(&s.geom) {
                continue;
            }
            let Some(sp) = tab.page_of(id) else { continue };
            let a = s.xf.a();
            let scale = a.determinant().abs().sqrt().max(1e-6) * tab.zoom;
            for (h, lp) in crate::tools::shape_handles(s, 12.0 / scale) {
                let sq = crate::canvas::page_to_screen(tab, rect, sp, a * lp);
                if sq.distance(pos) > 7.0 {
                    continue;
                }
                if let crate::tools::ShapeHandle::Corner(i) = h {
                    let key = (id, i);
                    self.corner_sel.retain(|k| k.0 == id);
                    if mods.shift {
                        if let Some(k) = self.corner_sel.iter().position(|k| *k == key) {
                            self.corner_sel.remove(k);
                        } else {
                            self.corner_sel.push(key);
                        }
                        return true;
                    } else if !self.corner_sel.contains(&key) {
                        self.corner_sel.clear();
                    }
                }
                let orig = n.clone();
                let tab = &mut self.docs[self.active];
                tab.snapshot("Ajustar la forma");
                self.drag = Drag::ShapeHandle { node: id, handle: h, start: pt, orig };
                return true;
            }
        }
        false
    }

    fn press_node(&mut self, page: usize, pt: Point, pos: Pos2, mods: egui::Modifiers) {
        if self.press_shape_handle(pt, pos, mods) {
            return;
        }
        let rect = self.canvas_rect;
        let tab = &self.docs[self.active];
        let tol = 4.0 / tab.zoom;
        for id in tab.sel.clone() {
            let Some(n) = tab.doc.get(id) else { continue };
            let Kind::Shape(s) = &n.kind else { continue };
            // Rectangles, polygons and stars keep their own handles (convert them to curves for
            // their nodes).
            if crate::tools::has_shape_handles(&s.geom) {
                continue;
            }
            let Some(sp) = tab.page_of(id) else { continue };
            let path = match &s.geom {
                Geom::Path(p) => p.clone(),
                g => VPath::from_bez(&g.to_bez()),
            };
            let xf = s.xf.a();
            for (si, sub) in path.subs.iter().enumerate() {
                for (ni, nd) in sub.nodes.iter().enumerate() {
                    for (part, q) in [(NodePart::In, nd.cin), (NodePart::Out, nd.cout), (NodePart::Anchor, nd.p)] {
                        if part != NodePart::Anchor && q == nd.p {
                            continue;
                        }
                        let sq = crate::canvas::page_to_screen(tab, rect, sp, xf * Point::new(q[0], q[1]));
                        if sq.distance(pos) <= 7.0 {
                            let mut orig = n.clone();
                            if let Kind::Shape(s2) = &mut orig.kind {
                                s2.geom = Geom::Path(path.clone());
                            }
                            let key = (id, si, ni);
                            if part != NodePart::Anchor {
                                self.node_sel = Some(key);
                            } else if mods.shift {
                                // ⇧ adds the node to the ones chosen, or takes it out.
                                if self.node_sel == Some(key) {
                                    self.node_sel = self.node_more.pop();
                                } else if let Some(k) = self.node_more.iter().position(|x| *x == key) {
                                    self.node_more.remove(k);
                                } else {
                                    if let Some(p) = self.node_sel {
                                        self.node_more.push(p);
                                    }
                                    self.node_sel = Some(key);
                                }
                            } else if self.node_chosen(key) {
                                // One of those chosen: they all move together.
                                if let Some(p) = self.node_sel.filter(|p| *p != key) {
                                    self.node_more.push(p);
                                }
                                self.node_more.retain(|x| *x != key);
                                self.node_sel = Some(key);
                            } else {
                                self.node_sel = Some(key);
                                self.node_more.clear();
                            }
                            self.node_more.retain(|x| x.0 == id);
                            if !self.node_chosen(key) && part == NodePart::Anchor {
                                return;
                            }
                            let tab = &mut self.docs[self.active];
                            tab.snapshot("Editar nodos");
                            replace_node(&mut tab.doc, id, orig.clone());
                            self.drag = Drag::NodeEdit { node: id, sub: si, idx: ni, part, start: pt, orig };
                            return;
                        }
                    }
                }
            }
        }
        let hit = tab.pages().get(page).and_then(|pg| hit_test(pg, pt, tol, true));
        // Off the nodes and off any object, with a shape chosen: a box picks nodes.
        let editing = tab.sel.iter().any(|id| matches!(tab.doc.get(*id).map(|n| &n.kind), Some(Kind::Shape(_))));
        if hit.is_none() && editing && tab.sel_page() == Some(page) {
            if !mods.shift {
                self.node_sel = None;
                self.node_more.clear();
            }
            self.drag = Drag::NodeMarquee { page, start: pt, cur: pt, add: mods.shift };
            return;
        }
        self.node_sel = None;
        self.node_more.clear();
        // Another object, or nothing: back to the Selection, which picks it (or nothing), as
        // FreeHand's pointer does after editing a path.
        if hit.is_none_or(|id| !tab.sel.contains(&id)) && !mods.shift {
            self.set_tool(Tool::Move);
            self.press_move(page, pt, pos, mods);
            return;
        }
        let tab = &mut self.docs[self.active];
        match hit {
            Some(id) => {
                if mods.shift {
                    if !tab.sel.contains(&id) {
                        tab.sel.push(id);
                    }
                } else {
                    tab.sel = vec![id];
                }
                tab.page = page;
                let orig: Vec<(u64, Node)> = tab.sel.iter().filter_map(|i| tab.doc.get(*i).map(|n| (*i, n.clone()))).collect();
                let bounds = orig.iter().filter_map(|(_, n)| n.page_bounds()).reduce(|a, b| a.union(b)).unwrap_or(kurbo::Rect::ZERO);
                let was_dirty = tab.dirty;
                tab.snapshot("Mover");
                self.drag = Drag::MoveSel { page, start: pt, orig, bounds, moved: false, was_dirty };
            }
            None => {
                tab.sel.clear();
                self.drag = Drag::Marquee { page, start: pt, cur: pt, add: false };
            }
        }
    }

    fn press_pen(&mut self, page: usize, pt: Point, pos: Pos2) {
        let rect = self.canvas_rect;
        let stroke = if self.stroke.visible() { self.stroke.clone() } else { StrokeStyle::solid(Rgba::BLACK, 1.0) };
        let tab = &mut self.docs[self.active];
        if let Some(id) = tab.pen {
            let first = match tab.doc.get(id).map(|n| &n.kind) {
                Some(Kind::Shape(ShapeData { geom: Geom::Path(p), xf, .. })) => p.subs.last().and_then(|s| s.nodes.first()).map(|n| xf.a() * Point::new(n.p[0], n.p[1])),
                _ => None,
            };
            if let (Some(f), Some(sp)) = (first, tab.page_of(id)) {
                let fs = crate::canvas::page_to_screen(tab, rect, sp, f);
                if fs.distance(pos) <= 8.0 {
                    tab.snapshot("Cerrar curva");
                    if let Some(Node { kind: Kind::Shape(ShapeData { geom: Geom::Path(p), .. }), .. }) = tab.doc.get_mut(id) {
                        if let Some(s) = p.subs.last_mut() {
                            s.closed = true;
                        }
                    }
                    tab.pen = None;
                    tab.touch();
                    // The closed curve stays chosen with the selection tool.
                    self.set_tool(Tool::Move);
                    return;
                }
            }
            tab.snapshot("Pluma");
            if let Some(Node { kind: Kind::Shape(ShapeData { geom: Geom::Path(p), .. }), .. }) = tab.doc.get_mut(id) {
                if let Some(s) = p.subs.last_mut() {
                    s.nodes.push(PNode::corner(pt.x, pt.y));
                }
            }
            tab.touch();
            self.drag = Drag::PenDrag { node: id };
        } else {
            tab.snapshot("Pluma");
            let id = tab.doc.new_id();
            let node = Node::new(id, "Curva", Kind::Shape(ShapeData { geom: Geom::Path(VPath { subs: vec![SubPath { nodes: vec![PNode::corner(pt.x, pt.y)], closed: false }] }), fill: Paint::None, stroke, xf: Xf::default(), frame: false }));
            tab.insert(page, node);
            tab.pen = Some(id);
            self.drag = Drag::PenDrag { node: id };
        }
    }

    /// A point on page `page` snapped with the person's snapping choices (⌘ held turns snapping
    /// off for the moment), the objects in `skip` left out; what it hit is remembered to show.
    pub(crate) fn snapped(&mut self, page: usize, p: Point, skip: &[u64], mods: egui::Modifiers) -> Point {
        self.snapped_from(page, p, None, skip, mods)
    }

    /// `snapped`, for a line drawn from `from`: it may also meet a path square or touch a curve
    /// (perpendicular and tangent snapping).
    pub(crate) fn snapped_from(&mut self, page: usize, p: Point, from: Option<Point>, skip: &[u64], mods: egui::Modifiers) -> Point {
        self.snap_lines.clear();
        self.snap_node = None;
        self.snap_kind = None;
        if !self.settings.snap || mods.command {
            return p;
        }
        let Some(tab) = self.docs.get(self.active) else { return p };
        let o = self.settings.snap_to;
        let t = crate::tools::snap_targets(tab, page, skip, &o, self.settings.grid);
        let hit = t.snap(p, o.radius as f64 / tab.zoom, from);
        if o.show {
            self.snap_lines = hit.lines;
            self.snap_node = hit.node.map(|n| (page, n));
            self.snap_kind = hit.kind;
            self.snap_at = Some(page);
        }
        hit.at
    }

    /// A point snapped to guides, objects (their edges and middles) and their nodes, whatever
    /// else the magnet's list has (for reference points: the repeat's centre and axis).
    pub(crate) fn snapped_to_refs(&mut self, page: usize, p: Point, skip: &[u64], mods: egui::Modifiers) -> Point {
        let saved = self.settings.snap_to;
        let mut o = saved;
        o.guides = true;
        o.bounds = true;
        o.centers = true;
        o.nodes = true;
        o.show = true;
        self.settings.snap_to = o;
        let q = self.snapped(page, p, skip, mods);
        self.settings.snap_to = saved;
        q
    }

    fn drag_to(&mut self, pos: Pos2, mods: egui::Modifiers) {
        if self.drag_extra(pos, mods) {
            return;
        }
        let mut drag = std::mem::replace(&mut self.drag, Drag::None);
        let ai = self.active;
        let zoom = self.docs[ai].zoom;
        match &mut drag {
            Drag::Guide { page, vertical, pos: at, all } => {
                // It snaps to everything else that snaps (not to itself).
                let p = self.to_page(*page, pos);
                let (xs, ys) = snap_lines(&self.docs[ai], *page, &[]);
                let raw = if *vertical { p.x } else { p.y };
                let tol = 6.0 / zoom;
                let new = (if *vertical { xs } else { ys }).into_iter().filter(|c| (c - *at).abs() > 1e-9 && (c - raw).abs() <= tol).min_by(|a, b| (a - raw).abs().total_cmp(&(b - raw).abs())).unwrap_or(raw);
                let (v, from, every, pg_i) = (*vertical, *at, *all, *page);
                let tab = &mut self.docs[ai];
                for (i, pg) in tab.pages_mut().iter_mut().enumerate() {
                    if every || i == pg_i {
                        for g in pg.guides.iter_mut().filter(|g| g.vertical == v && (g.pos - from).abs() < 1e-9) {
                            g.pos = new;
                        }
                    }
                }
                *at = new;
                tab.touch();
            }
            Drag::Pan { start_pan, start } => {
                self.docs[ai].pan = *start_pan + (pos - *start);
            }
            Drag::Skew { page, handle, frame, bounds, start, orig } => {
                // Slanted in the box's own units (a turned object slants along its own sides).
                let inv = frame.inverse();
                let pt = inv * self.to_page(*page, pos);
                let fixed = mods.alt.then(|| inv * self.docs[ai].pivot_in_box(*frame, *bounds));
                let (k, deg) = crate::tools::skew_affine(*bounds, *handle, inv * *start, pt, fixed, mods.shift);
                let m = *frame * k * inv;
                let tab = &mut self.docs[ai];
                for (id, n) in orig.iter() {
                    let mut c = n.clone();
                    c.transform_by(m);
                    replace_node(&mut tab.doc, *id, c);
                }
                tab.touch();
                self.hint = format!("Inclinación {deg:.1}°");
            }
            Drag::ShapeHandle { node, handle, start, orig } => {
                // From the shape as it was when pressed, in its own units.
                let corners: Vec<usize> = if mods.alt {
                    match handle {
                        crate::tools::ShapeHandle::Corner(i) => vec![*i],
                        _ => vec![],
                    }
                } else {
                    self.corner_sel.iter().filter(|k| k.0 == *node).map(|k| k.1).collect()
                };
                if let Some(sp) = self.docs[ai].page_of(*node) {
                    let p = self.to_page(sp, pos);
                    let mut n = orig.clone();
                    if let Kind::Shape(s) = &mut n.kind {
                        let inv = s.xf.a().inverse();
                        let (lp, ls) = (inv * p, inv * *start);
                        let mut xf = s.xf;
                        crate::tools::drag_shape_handle(&mut s.geom, *handle, ls, lp, &corners, &mut xf);
                        s.xf = xf;
                    }
                    let tab = &mut self.docs[ai];
                    replace_node(&mut tab.doc, *node, n);
                    tab.touch();
                }
            }
            Drag::Pivot { page } => {
                // It snaps like everything else, to the selection's own corners, middle and nodes too.
                let page = *page;
                let raw = self.to_page(page, pos);
                let p = self.snapped(page, raw, &[], mods);
                self.docs[ai].set_pivot(p);
            }
            Drag::ZoomRect { cur, .. } => *cur = pos,
            Drag::Marquee { page, cur, .. } => *cur = self.to_page(*page, pos),
            Drag::NodeMarquee { page, cur, .. } => *cur = self.to_page(*page, pos),
            Drag::MoveSel { page, start, orig, bounds, moved, .. } => {
                let pt = self.to_page(*page, pos);
                let mut d = pt - *start;
                if mods.shift {
                    if d.x.abs() > d.y.abs() {
                        d.y = 0.0;
                    } else {
                        d.x = 0.0;
                    }
                }
                let skip: Vec<u64> = orig.iter().map(|(i, _)| *i).collect();
                self.snap_lines.clear();
                self.snap_node = None;
                self.snap_kind = None;
                if self.settings.snap && !mods.command {
                    let o = self.settings.snap_to;
                    let t = crate::tools::snap_targets(&self.docs[ai], *page, &skip, &o, self.settings.grid);
                    let (sd, l, q, k) = t.moved_ex(*bounds, d, o.radius as f64 / zoom);
                    d = sd;
                    if o.show {
                        self.snap_lines = l;
                        self.snap_node = q.map(|q| (*page, q));
                        self.snap_kind = k;
                        self.snap_at = Some(*page);
                    }
                }
                if d.hypot() > 0.0 {
                    *moved = true;
                }
                let tab = &mut self.docs[ai];
                for (id, n) in orig.iter() {
                    let mut m = n.clone();
                    m.transform_by(Affine::translate(d));
                    replace_node(&mut tab.doc, *id, m);
                }
                tab.touch();
            }
            Drag::Scale { page, handle, frame, bounds, orig } => {
                let skip: Vec<u64> = orig.iter().map(|(i, _)| *i).collect();
                let raw = self.to_page(*page, pos);
                // Everything below is in the box's own units: one object scales along its own
                // sides, turned or slanted as it is.
                let (frame, inv) = (*frame, frame.inverse());
                let pt = inv * self.snapped(*page, raw, &skip, mods);
                let b = *bounds;
                let (mut x0, mut y0, mut x1, mut y1) = (b.x0, b.y0, b.x1, b.y1);
                match handle {
                    0 => {
                        x0 = pt.x;
                        y0 = pt.y;
                    }
                    1 => y0 = pt.y,
                    2 => {
                        x1 = pt.x;
                        y0 = pt.y;
                    }
                    3 => x1 = pt.x,
                    4 => {
                        x1 = pt.x;
                        y1 = pt.y;
                    }
                    5 => y1 = pt.y,
                    6 => {
                        x0 = pt.x;
                        y1 = pt.y;
                    }
                    _ => x0 = pt.x,
                }
                let corner = matches!(handle, 0 | 2 | 4 | 6);
                let proportional_default = orig.iter().any(|(_, n)| matches!(n.kind, Kind::Pixel(_)) || n.is_group());
                if corner && (mods.shift || proportional_default) {
                    let (w0, h0) = (b.width().max(1e-6), b.height().max(1e-6));
                    let s = ((x1 - x0) / w0).abs().max(((y1 - y0) / h0).abs());
                    let (ax, ay) = match handle {
                        0 => (b.x1, b.y1),
                        2 => (b.x0, b.y1),
                        4 => (b.x0, b.y0),
                        _ => (b.x1, b.y0),
                    };
                    let dx = if *handle == 0 || *handle == 6 { -1.0 } else { 1.0 };
                    let dy = if *handle == 0 || *handle == 2 { -1.0 } else { 1.0 };
                    let (nx, ny) = (ax + dx * w0 * s, ay + dy * h0 * s);
                    x0 = ax.min(nx);
                    x1 = ax.max(nx);
                    y0 = ay.min(ny);
                    y1 = ay.max(ny);
                }
                if mods.alt {
                    // From the centre point: it stays where it is and the box grows round it.
                    let c = inv * self.docs[ai].pivot_in_box(frame, b);
                    let h = handle_points(Rect::from_min_max(Pos2::new(b.x0 as f32, b.y0 as f32), Pos2::new(b.x1 as f32, b.y1 as f32)))[*handle];
                    let (hx, hy) = (h.x as f64, h.y as f64);
                    let mut sx = if matches!(handle, 1 | 5) || (hx - c.x).abs() < 1e-6 { 1.0 } else { (pt.x - c.x) / (hx - c.x) };
                    let mut sy = if matches!(handle, 3 | 7) || (hy - c.y).abs() < 1e-6 { 1.0 } else { (pt.y - c.y) / (hy - c.y) };
                    if corner && (mods.shift || proportional_default) {
                        let s = sx.abs().max(sy.abs());
                        sx = s * sx.signum();
                        sy = s * sy.signum();
                    }
                    x0 = c.x + (b.x0 - c.x) * sx;
                    x1 = c.x + (b.x1 - c.x) * sx;
                    y0 = c.y + (b.y0 - c.y) * sy;
                    y1 = c.y + (b.y1 - c.y) * sy;
                }
                // The box reaches the outline's outer edge, and the outline keeps its width: the
                // geometry fills the new box less the outline, so the box ends exactly where dragged.
                let one = orig.len() == 1 && orig[0].1.own_box().map(|(f, _)| f == frame).unwrap_or(false);
                let gb = if one {
                    orig[0].1.local_bounds().map(|lb| orig[0].1.vfx.warped_box(lb)).unwrap_or(b)
                } else {
                    orig.iter().filter_map(|(_, n)| n.geom_page_bounds()).reduce(|a, c| a.union(c)).unwrap_or(b)
                };
                // ⇧ on a corner: the whole object grows or shrinks, its strokes, corners, effects
                // and what it holds (groups, masks, frames) in proportion.
                let whole = corner && mods.shift;
                let to = kurbo::Rect { x0, y0, x1, y1 };
                let m = if whole {
                    let (sx, sy) = (to.width() / b.width().max(1e-9), to.height() / b.height().max(1e-9));
                    frame * Affine::translate((to.x0, to.y0)) * Affine::scale_non_uniform(sx, sy) * Affine::translate((-b.x0, -b.y0)) * inv
                } else {
                    frame * crate::tools::outline_resize(gb, b, to) * inv
                };
                let k = m.determinant().abs().sqrt();
                let tab = &mut self.docs[ai];
                for (id, n) in orig.iter() {
                    let mut c = n.clone();
                    resize_node(&mut c, m, true);
                    if whole {
                        crate::tools::scale_whole(&mut c, m, k);
                    }
                    replace_node(&mut tab.doc, *id, c);
                }
                tab.touch();
                // Its sides as long as they are on the page.
                let k = tab.doc.unit.pts(tab.doc.dpi);
                let (wv, hv) = (frame * kurbo::Point::new(x1 - x0, 0.0) - frame * kurbo::Point::ZERO, frame * kurbo::Point::new(0.0, y1 - y0) - frame * kurbo::Point::ZERO);
                self.hint = format!("An {:.1}  Al {:.1} {}", wv.hypot() / k, hv.hypot() / k, tab.doc.unit.short());
            }
            Drag::Rotate { page, center, start_angle, orig } => {
                let pt = self.to_page(*page, pos);
                let mut a = (pt.y - center.y).atan2(pt.x - center.x) - *start_angle;
                if mods.shift {
                    let step = std::f64::consts::PI / 12.0;
                    a = (a / step).round() * step;
                }
                let r = Affine::translate(center.to_vec2()) * Affine::rotate(a) * Affine::translate(-center.to_vec2());
                let tab = &mut self.docs[ai];
                for (id, n) in orig.iter() {
                    let mut c = n.clone();
                    c.transform_by(r);
                    replace_node(&mut tab.doc, *id, c);
                }
                tab.touch();
                self.hint = format!("Rotación {:.1}°", a.to_degrees());
            }
            Drag::Create { page, tool, start, node } => {
                let raw = self.to_page(*page, pos);
                let skip: Vec<u64> = node.iter().copied().collect();
                // A line may also meet a path square or touch a curve.
                let from = (*tool == Tool::Line).then_some(*start);
                let pt = self.snapped_from(*page, raw, from, &skip, mods);
                let (r, end) = if *tool == Tool::Line {
                    let mut e = pt;
                    if mods.shift {
                        let d = pt - *start;
                        let ang = (d.y.atan2(d.x) / (std::f64::consts::PI / 4.0)).round() * std::f64::consts::PI / 4.0;
                        e = *start + kurbo::Vec2::new(ang.cos(), ang.sin()) * d.hypot();
                    }
                    (kurbo::Rect::from_points(*start, e), e)
                } else {
                    (constrain(*start, pt, mods.shift, mods.alt), pt)
                };
                // One of the person's shapes: ⇧ keeps its own proportions.
                let user = if matches!(*tool, Tool::Shape(_)) { self.user_shape().cloned() } else { None };
                let r = match &user {
                    Some(us) if mods.shift => crate::shapelib::keep_aspect(*start, pt, us.aspect, mods.alt),
                    _ => r,
                };
                let (fill, stroke, opts) = (self.fill.clone(), self.stroke.clone(), self.shape_opts);
                let tab = &mut self.docs[ai];
                if node.is_none() && (pt - *start).hypot() * zoom > 3.0 {
                    tab.snapshot(info(*tool).name);
                    let id = tab.doc.new_id();
                    let mut n = new_shape_node(id, *tool, r, &fill, &stroke, &opts, &mut tab.doc);
                    if let Some(us) = &user {
                        n.name = us.name.clone();
                    }
                    tab.insert(*page, n);
                    *node = Some(id);
                }
                if let Some(id) = node {
                    if let Some(n) = tab.doc.get_mut(*id) {
                        update_created(n, *tool, end, r);
                        if let (Some(us), Kind::Shape(s)) = (&user, &mut n.kind) {
                            let (g, xf) = crate::shapelib::shape_geom(us, r);
                            s.geom = g;
                            s.xf = xf;
                        }
                    }
                    tab.touch();
                }
                let k = tab.doc.unit.pts(tab.doc.dpi);
                self.hint = format!("An {:.1}  Al {:.1} {}", r.width() / k, r.height() / k, tab.doc.unit.short());
            }
            Drag::PenDrag { node } => {
                if let Some(sp) = self.docs[ai].page_of(*node) {
                    let pt = self.to_page(sp, pos);
                    let tab = &mut self.docs[ai];
                    if let Some(Node { kind: Kind::Shape(ShapeData { geom: Geom::Path(p), .. }), .. }) = tab.doc.get_mut(*node) {
                        if let Some(last) = p.subs.last_mut().and_then(|s| s.nodes.last_mut()) {
                            last.cout = [pt.x, pt.y];
                            last.cin = [2.0 * last.p[0] - pt.x, 2.0 * last.p[1] - pt.y];
                            last.smooth = true;
                        }
                    }
                    tab.touch();
                }
            }
            Drag::Free { page, pts, .. } => {
                let pt = self.to_page(*page, pos);
                if pts.last().map(|l| (*l - pt).hypot() * zoom > 1.5).unwrap_or(true) {
                    pts.push(pt);
                }
            }
            Drag::NodeEdit { node, sub, idx, part, start, orig } => {
                if let Some(sp) = self.docs[ai].page_of(*node) {
                    let raw = self.to_page(sp, pos);
                    // The anchor lands where it snaps: its offset from the press point is kept.
                    let pt = if *part == NodePart::Anchor {
                        let anchor = if let Kind::Shape(s) = &orig.kind {
                            if let Geom::Path(p) = &s.geom {
                                p.subs.get(*sub).and_then(|s| s.nodes.get(*idx)).map(|n| s.xf.a() * Point::new(n.p[0], n.p[1]))
                            } else {
                                None
                            }
                        } else {
                            None
                        };
                        match anchor {
                            Some(a) => {
                                let off = a - *start;
                                self.snapped(sp, raw + off, &[*node], mods) - off
                            }
                            None => raw,
                        }
                    } else {
                        raw
                    };
                    // The other nodes chosen with it move along.
                    let more: Vec<(usize, usize)> = self.node_more.iter().filter(|k| k.0 == *node && (k.1, k.2) != (*sub, *idx)).map(|k| (k.1, k.2)).collect();
                    let mut n = orig.clone();
                    if let Kind::Shape(s) = &mut n.kind {
                        let inv = s.xf.a().inverse();
                        let lp = inv * pt;
                        let d = lp - inv * *start;
                        if let Geom::Path(p) = &mut s.geom {
                            if *part == NodePart::Anchor {
                                for (si, ni) in more {
                                    if let Some(nd) = p.subs.get_mut(si).and_then(|s| s.nodes.get_mut(ni)) {
                                        for q in [&mut nd.p, &mut nd.cin, &mut nd.cout] {
                                            q[0] += d.x;
                                            q[1] += d.y;
                                        }
                                    }
                                }
                            }
                            if let Some(nd) = p.subs.get_mut(*sub).and_then(|s| s.nodes.get_mut(*idx)) {
                                match part {
                                    NodePart::Anchor => {
                                        for q in [&mut nd.p, &mut nd.cin, &mut nd.cout] {
                                            q[0] += d.x;
                                            q[1] += d.y;
                                        }
                                    }
                                    NodePart::In | NodePart::Out => {
                                        // Smooth: the other handle stays in line (its own length);
                                        // symmetric: it mirrors this one; ⌥ breaks them apart.
                                        let center = nd.p;
                                        let smooth = nd.smooth && !mods.alt;
                                        let sym = nd.sym;
                                        let connector = nd.connector && !mods.alt;
                                        let (mine, other) = if *part == NodePart::In { (&mut nd.cin, &mut nd.cout) } else { (&mut nd.cout, &mut nd.cin) };
                                        if connector {
                                            // A connector's handle keeps the line's direction:
                                            // only its length changes.
                                            let (dx, dy) = (mine[0] - center[0], mine[1] - center[1]);
                                            let l = dx.hypot(dy);
                                            if l > 1e-9 {
                                                let t = ((lp.x - center[0]) * dx + (lp.y - center[1]) * dy) / l;
                                                *mine = [center[0] + dx / l * t.max(0.0), center[1] + dy / l * t.max(0.0)];
                                            }
                                        } else {
                                            *mine = [lp.x, lp.y];
                                        }
                                        if smooth && !connector {
                                            let v = (lp.x - center[0], lp.y - center[1]);
                                            let len = v.0.hypot(v.1).max(1e-9);
                                            let olen = if sym { len } else { (other[0] - center[0]).hypot(other[1] - center[1]) };
                                            *other = [center[0] - v.0 / len * olen, center[1] - v.1 / len * olen];
                                        }
                                        if mods.alt {
                                            nd.smooth = false;
                                            nd.sym = false;
                                            nd.connector = false;
                                        }
                                    }
                                }
                            }
                        }
                    }
                    let tab = &mut self.docs[ai];
                    replace_node(&mut tab.doc, *node, n);
                    tab.touch();
                }
            }
            Drag::Paint { layer } => {
                let lid = *layer;
                if let Some(p) = self.docs[ai].page_of(lid) {
                    let pt = self.to_page(p, pos);
                    let (brush, fg) = (self.brush, self.fg);
                    self.paint_to(lid, pt, brush, fg);
                }
            }
            Drag::SelShape { page, tool, pts, .. } => {
                let pt = self.to_page(*page, pos);
                match tool {
                    Tool::PolyLasso => {
                        if let Some(l) = pts.last_mut() {
                            *l = pt;
                        }
                    }
                    Tool::Lasso => pts.push(pt),
                    _ => {
                        if pts.len() < 2 {
                            pts.push(pt);
                        } else {
                            pts[1] = pt;
                        }
                    }
                }
            }
            Drag::CropDrag { page, start } => {
                let pt = self.to_page(*page, pos);
                self.crop = Some((*page, constrain(*start, pt, mods.shift, false)));
            }
            Drag::GradientDrag { page, cur, .. } => *cur = self.to_page(*page, pos),
            Drag::GradHandle { page, part, .. } => {
                let (page, part) = (*page, *part);
                let p = self.to_page(page, pos);
                self.drag_grad_handle(page, part, p);
            }
            Drag::TextSelect { node } => {
                let node = *node;
                if let Some(sp) = self.docs[ai].page_of(node) {
                    let pt = self.to_page(sp, pos);
                    let tab = &mut self.docs[ai];
                    if let Some(te) = tab.text.clone() {
                        let mut hit = None;
                        let frames = tab.doc.story(te.story).map(|s| s.frames.clone()).unwrap_or_default();
                        for fid in frames {
                            if tab.page_of(fid) != Some(sp) {
                                continue;
                            }
                            if let Some(Kind::Text(ft)) = tab.doc.get(fid).map(|n| &n.kind) {
                                let flp = ft.xf.a().inverse() * pt;
                                if fid == node || kurbo::Rect::new(0.0, 0.0, ft.w, ft.h).contains(flp) {
                                    if let Some(c) = tab.layouts.get(&te.story).and_then(|l| l.hit(fid, flp)) {
                                        hit = Some(c);
                                    }
                                }
                            }
                        }
                        if let (Some(c), Some(t)) = (hit, tab.text.as_mut()) {
                            t.caret = c;
                        }
                    }
                }
            }
            Drag::None => {}
            _ => {}
        }
        if matches!(self.drag, Drag::None) {
            self.drag = drag;
        }
    }

    fn release(&mut self, tool: Tool, pos: Pos2, mods: egui::Modifiers) {
        if self.release_extra(tool, pos, mods) {
            return;
        }
        let drag = std::mem::replace(&mut self.drag, Drag::None);
        self.snap_lines.clear();
        self.snap_node = None;
        if self.docs.get(self.active).is_none() {
            return;
        }
        let rect = self.canvas_rect;
        let ai = self.active;
        match drag {
            // Turned about the centre point, which stays where it was (in the new box).
            Drag::Rotate { center, .. } => {
                self.docs[ai].set_pivot(center);
                self.hint.clear();
                self.docs[ai].touch();
            }
            // The nodes inside the box are chosen; a click off everything lets the shape go.
            Drag::NodeMarquee { start, cur, add, .. } => {
                let tab = &self.docs[ai];
                let r = kurbo::Rect::from_points(start, cur);
                if r.width() * tab.zoom < 3.0 && r.height() * tab.zoom < 3.0 {
                    // A click off everything: nothing chosen, back to the Selection.
                    if !add {
                        self.docs[ai].sel.clear();
                        self.node_sel = None;
                        self.node_more.clear();
                        self.set_tool(Tool::Move);
                    }
                } else {
                    let mut found = vec![];
                    for id in &tab.sel {
                        let Some(Node { kind: Kind::Shape(s), .. }) = tab.doc.get(*id) else { continue };
                        let path = match &s.geom {
                            Geom::Path(p) => p.clone(),
                            g => VPath::from_bez(&g.to_bez()),
                        };
                        let xf = s.xf.a();
                        for (si, sub) in path.subs.iter().enumerate() {
                            for (ni, nd) in sub.nodes.iter().enumerate() {
                                if r.contains(xf * Point::new(nd.p[0], nd.p[1])) {
                                    found.push((*id, si, ni));
                                }
                            }
                        }
                    }
                    // The nodes of one shape at a time (the first that has any).
                    if let Some(first) = found.first().map(|f| f.0) {
                        found.retain(|f| f.0 == first);
                        if !add || self.node_sel.map(|n| n.0 != first).unwrap_or(false) {
                            self.node_sel = None;
                            self.node_more.clear();
                        }
                        for k in found {
                            if !self.node_chosen(k) {
                                if let Some(p) = self.node_sel {
                                    self.node_more.push(p);
                                }
                                self.node_sel = Some(k);
                            }
                        }
                    }
                }
            }
            // A guide dropped outside the canvas (on a ruler) goes away.
            Drag::Guide { page, vertical, pos: at, all } => {
                if !rect.contains(pos) {
                    let tab = &mut self.docs[ai];
                    for (i, pg) in tab.pages_mut().iter_mut().enumerate() {
                        if all || i == page {
                            pg.guides.retain(|g| !(g.vertical == vertical && (g.pos - at).abs() < 1e-9));
                        }
                    }
                    tab.touch();
                }
            }
            Drag::ZoomRect { start, cur } => {
                let tab = &mut self.docs[ai];
                if (cur - start).length() < 4.0 {
                    let z = if mods.alt { tab.zoom / 2.0 } else { tab.zoom * 2.0 };
                    crate::canvas::zoom_at(tab, rect, pos, z);
                } else {
                    let r = Rect::from_two_pos(start, cur);
                    let a = crate::canvas::screen_to_board(tab, rect, r.min);
                    let b = crate::canvas::screen_to_board(tab, rect, r.max);
                    crate::canvas::fit_rect(tab, rect, kurbo::Rect::from_points(a, b));
                }
            }
            Drag::Marquee { page, start, cur, add } => {
                let tab = &mut self.docs[ai];
                let r = kurbo::Rect::from_points(start, cur);
                if r.width() * tab.zoom > 2.0 || r.height() * tab.zoom > 2.0 {
                    if let Some(pg) = tab.pages().get(page) {
                        let mut found = vec![];
                        for l in &pg.layers {
                            if !l.visible || l.locked {
                                continue;
                            }
                            let items: Vec<&Node> = if l.is_group() { l.children.iter().collect() } else { vec![l] };
                            for c in items {
                                if !c.visible || c.locked {
                                    continue;
                                }
                                if let Some(b) = c.page_bounds() {
                                    if r.intersect(b).area() > 0.0 {
                                        found.push(c.id);
                                    }
                                }
                            }
                        }
                        if add {
                            for f in found {
                                if !tab.sel.contains(&f) {
                                    tab.sel.push(f);
                                }
                            }
                        } else {
                            tab.sel = found;
                        }
                    }
                }
            }
            Drag::MoveSel { moved, was_dirty, .. } => {
                let tab = &mut self.docs[ai];
                // A click that only chose: no step in the history, and the document is as it was.
                if !moved {
                    if matches!(tab.undo.last(), Some((l, _)) if l == "Mover") {
                        tab.undo.pop();
                        tab.dirty = was_dirty;
                    }
                }
                tab.touch();
            }
            Drag::Scale { .. } => {
                self.hint.clear();
                self.docs[ai].touch();
            }
            Drag::Create { page, tool: t, start, node: None } if t == Tool::FrameText && self.tool() == Tool::ArtText => {
                // The Text tool, clicked: artistic text where the click was.
                self.hint.clear();
                self.create_art_text(page, start);
            }
            Drag::Create { page, tool: t, start, node } => {
                self.hint.clear();
                let id = match node {
                    Some(id) => Some(id),
                    None if t != Tool::Line => {
                        // One of the person's shapes keeps its proportions (100 points across).
                        let user = if matches!(t, Tool::Shape(_)) { self.user_shape().cloned() } else { None };
                        let size = if t == Tool::FrameText {
                            (240.0, 120.0)
                        } else if t == Tool::Chart {
                            (420.0, 280.0)
                        } else if let Some(us) = &user {
                            if us.aspect >= 1.0 { (100.0, 100.0 / us.aspect.max(1e-6)) } else { (100.0 * us.aspect, 100.0) }
                        } else {
                            (100.0, 100.0)
                        };
                        let r = kurbo::Rect::new(start.x, start.y, start.x + size.0, start.y + size.1);
                        let (fill, stroke, opts) = (self.fill.clone(), self.stroke.clone(), self.shape_opts);
                        let tab = &mut self.docs[ai];
                        tab.snapshot(info(t).name);
                        let id = tab.doc.new_id();
                        let mut n = new_shape_node(id, t, r, &fill, &stroke, &opts, &mut tab.doc);
                        if let (Some(us), Kind::Shape(s)) = (&user, &mut n.kind) {
                            let (g, xf) = crate::shapelib::shape_geom(us, r);
                            s.geom = g;
                            s.xf = xf;
                            n.name = us.name.clone();
                        }
                        tab.insert(page, n);
                        Some(id)
                    }
                    None => None,
                };
                if t == Tool::FrameText {
                    if let Some(id) = id {
                        self.begin_text_edit(id, None, false);
                    }
                } else if id.is_some() {
                    // What was drawn stays chosen with the selection tool: its box to scale,
                    // turn or flip it at once.
                    self.set_tool(Tool::Move);
                }
            }
            Drag::Free { page, tool: t, pts } => {
                if pts.len() >= 2 {
                    let (stroke0, fill0, vw) = (self.stroke.clone(), self.fill.clone(), self.shape_opts.vbrush_width);
                    let tab = &mut self.docs[ai];
                    let acc = (1.2 / tab.zoom).max(0.2);
                    let path = fit_freehand(&pts, acc);
                    tab.snapshot(info(t).name);
                    let id = tab.doc.new_id();
                    let ink = if stroke0.paint.is_none() { fill0 } else { stroke0.paint.clone() };
                    let stroke = if t == Tool::VBrush {
                        // A brush line tapers at both ends (CorelDRAW's artistic media).
                        StrokeStyle { cap: Cap::Round, join: Join::Round, paint: ink, width: vw, widths: vec![WidthPoint::new(0.0, 0.12), WidthPoint::new(0.5, 1.0), WidthPoint::new(1.0, 0.12)], ..Default::default() }
                    } else if t == Tool::Calligraphic {
                        StrokeStyle { cap: Cap::Round, join: Join::Round, paint: ink, width: vw, nib: Some(Nib { angle: 40.0, thin: 0.15 }), ..Default::default() }
                    } else if stroke0.visible() {
                        stroke0
                    } else {
                        StrokeStyle::solid(Rgba::BLACK, 1.0)
                    };
                    let name = match t {
                        Tool::VBrush => "Línea de pincel",
                        Tool::Calligraphic => "Línea caligráfica",
                        _ => "Curva a mano alzada",
                    };
                    tab.insert(page, Node::new(id, name, Kind::Shape(ShapeData { geom: Geom::Path(path), fill: Paint::None, stroke, xf: Xf::default(), frame: false })));
                    self.set_tool(Tool::Move);
                }
            }
            Drag::PenDrag { .. } | Drag::NodeEdit { .. } => self.docs[ai].touch(),
            Drag::Paint { .. } => {
                self.stroke_buf = None;
                self.docs[ai].touch();
            }
            Drag::SelShape { page, tool: t, start, pts, op } => {
                if t == Tool::PolyLasso {
                    self.drag = Drag::SelShape { page, tool: t, start, pts, op };
                    return;
                }
                let end = pts.last().copied().unwrap_or(start);
                if (end - start).hypot() * self.docs[ai].zoom < 2.0 && t != Tool::Lasso {
                    if op == SelOp::New {
                        self.docs[ai].psel = None;
                    }
                    return;
                }
                let path = match t {
                    Tool::MarqueeRect => kurbo::Rect::from_points(start, end).to_path(0.1),
                    Tool::MarqueeEllipse => kurbo::Ellipse::from_rect(kurbo::Rect::from_points(start, end)).to_path(0.05),
                    _ => poly_path(&pts),
                };
                self.select_shape(page, &path, op);
            }
            Drag::GradientDrag { page, start, cur } => {
                if (cur - start).hypot() > 0.5 {
                    self.apply_gradient_drag(page, start, cur, mods.alt);
                }
            }
            Drag::GradHandle { part, id, extra, .. } => self.release_grad_handle(part, id, extra),
            Drag::CropDrag { .. } | Drag::TextSelect { .. } | Drag::Pan { .. } | Drag::None => {}
            _ => {}
        }
        let _ = tool;
    }

    fn double_click(&mut self, tool: Tool, pos: Pos2) {
        // A formula: edited where it is, the caret where it was clicked.
        if matches!(tool, Tool::Move | Tool::Formula) {
            if let Some((page, p)) = self.tab().map(|t| self.page_point(t, pos)) {
                let tol = 4.0 / self.docs[self.active].zoom;
                let hit = self.object_at(page, p, tol).filter(|id| matches!(self.tab().and_then(|t| t.doc.get(*id)).map(|n| &n.kind), Some(Kind::Shape(s)) if matches!(s.geom, Geom::Math(_))));
                if let Some(id) = hit {
                    let local = self.tab().and_then(|t| t.doc.get(id)).and_then(|n| if let Kind::Shape(s) = &n.kind { Some(s.xf.a().inverse() * p) } else { None });
                    self.math_begin(id, local);
                    return;
                }
            }
        }
        // The eraser: a double click deletes the object under it.
        if self.tool() == Tool::VEraser {
            if let Some((page, p)) = self.tab().map(|t| self.page_point(t, pos)) {
                self.eraser_delete(page, p);
            }
            return;
        }
        // Relleno on a mesh: a double click inside it adds a row and a column there.
        if let Some((_, p)) = self.tab().map(|t| self.page_point(t, pos)) {
            if self.mesh_double_click(p) {
                return;
            }
        }
        // Extrusion: a double click on its depth handle puts it in front of the object or behind.
        if tool == Tool::Extrude {
            let zoom = self.tab().map(|t| t.zoom).unwrap_or(1.0);
            if let Some((page, p)) = self.tab().map(|t| self.page_point(t, pos)) {
                let _ = page;
                if let Some((id, 0, _)) = self.fx_handles(3).into_iter().find(|(_, _, q)| q.distance(p) <= 8.0 / zoom) {
                    self.edit("Extrusión delante o detrás", |t| {
                        if let Some(e) = t.doc.get_mut(id).and_then(|n| n.vfx.extrude.as_mut()) {
                            e.front = !e.front;
                        }
                    });
                    return;
                }
            }
        }
        let Some(tab) = self.docs.get(self.active) else { return };
        // A double click on the centre point puts it back in the middle of the selection.
        if crate::tools::shows_handles(tool) {
            if let (Some(c), Some(sp)) = (tab.pivot_point(), tab.sel_page()) {
                if crate::canvas::page_to_screen(tab, self.canvas_rect, sp, c).distance(pos) <= 9.0 {
                    let t = &mut self.docs[self.active];
                    t.pivot = Some((t.sel.clone(), kurbo::Point::new(0.5, 0.5)));
                    return;
                }
            }
        }
        let (page, pt) = self.page_point(tab, pos);
        let tol = 4.0 / tab.zoom;
        // A double click on a width point (selection tool) takes it away.
        if tool == Tool::Move && self.remove_width_point_at(pos) {
            return;
        }
        // Graph: typing into a node, or a line's label.
        if matches!(tool, Tool::Diagram | Tool::GraphLink) {
            self.graph_double_click(pos);
            return;
        }
        // Tabla: a double click in a cell types into it (with Celdas or the selection).
        if matches!(tool, Tool::Move | Tool::Cell) && self.cell_double_click(page, pt) {
            return;
        }
        // Chart: a double click on a chart opens its data table (with any tool that picks it).
        if matches!(tool, Tool::Move | Tool::Chart) && self.chart_double_click(page, pt) {
            return;
        }
        // A diagram's node or line, double clicked with the selection: typed into, as in Graph.
        if tool == Tool::Move && self.graph_double_click_selection(pos) {
            return;
        }
        let tab = &self.docs[self.active];
        match tool {
            Tool::Move => {
                let hit = tab.pages().get(page).and_then(|pg| hit_test(pg, pt, tol, true));
                // Inside a text used as a picture frame: the text itself.
                let hit = hit.map(|id| text_holding(&tab.doc, id).unwrap_or(id));
                if let Some(id) = hit {
                    match tab.doc.get(id).map(|n| &n.kind) {
                        Some(Kind::Text(t)) => {
                            let tt = if t.kind == TextKind::Artistic { Tool::ArtText } else { Tool::FrameText };
                            self.set_tool(tt);
                            self.begin_text_edit(id, Some(pt), false);
                        }
                        // A double click on a shape edits its nodes (and a live shape's own
                        // handles: corners, points, sides), as in Affinity and Illustrator.
                        Some(Kind::Shape(s)) if !matches!(s.geom, Geom::Table(_)) => {
                            self.docs[self.active].sel = vec![id];
                            self.node_sel = None;
                            self.node_more.clear();
                            self.set_tool(Tool::Node);
                        }
                        _ => self.docs[self.active].sel = vec![id],
                    }
                }
            }
            // A double click on a node changes its type, round the three: cúspide → simétrico →
            // suavizado → cúspide (a connector counts as suavizado); the other nodes chosen with
            // it take the same type.
            Tool::Node => {
                if let Some((id, si, ni)) = self.node_sel {
                    let now = match self.docs[self.active].doc.get(id).map(|n| &n.kind) {
                        Some(Kind::Shape(ShapeData { geom: Geom::Path(p), .. })) => p.subs.get(si).and_then(|s| s.nodes.get(ni)).copied(),
                        _ => None,
                    };
                    if let Some(nd) = now {
                        let next = crate::palettes::next_node_type(&nd);
                        let chosen = self.nodes_chosen(id);
                        self.edit("Tipo de nodo", |t| {
                            if let Some(Node { kind: Kind::Shape(ShapeData { geom: Geom::Path(p), .. }), .. }) = t.doc.get_mut(id) {
                                for (s, i) in chosen {
                                    crate::palettes::node_op(p, s, Some(i), next);
                                }
                            }
                        });
                    }
                }
            }
            Tool::FrameText | Tool::ArtText => self.select_word(),
            // A double click on the gradient's line adds a stop with the colour it had there.
            Tool::Gradient => {
                self.add_grad_stop(pos, None);
            }
            Tool::PolyLasso => self.close_poly_lasso(),
            Tool::Outline => {
                self.remove_width_point_at(pos);
            }
            _ => {}
        }
    }

    pub fn close_poly_lasso(&mut self) {
        if let Drag::SelShape { page, pts, op, tool: Tool::PolyLasso, .. } = std::mem::replace(&mut self.drag, Drag::None) {
            if pts.len() >= 3 {
                self.select_shape(page, &poly_path(&pts), op);
            }
        }
    }

    // ------------------------------------------------------------------------------------------
    // Text

    pub(crate) fn create_art_text(&mut self, page: usize, pt: Point) {
        let fmt = CharFmt { color: self.fill.main_color().unwrap_or(Rgba::BLACK), ..self.text_fmt.clone() };
        let tab = &mut self.docs[self.active];
        tab.snapshot("Texto artístico");
        let sid = tab.doc.new_id();
        let id = tab.doc.new_id();
        tab.doc.stories.push(Story::new(sid, vec![Para::new("", "[Párrafo básico]", fmt.clone(), ParaFmt::default())], vec![id]));
        let t = TextData { kind: TextKind::Artistic, w: 10.0, h: fmt.size * 1.2, xf: Xf::translate(pt.x, pt.y - fmt.size * 0.9), story: sid, columns: 1, gutter: 0.0, inset: 0.0, valign: VAlign::Top, fill: Paint::None, stroke: StrokeStyle::default(), opts: FrameOpts::default() };
        tab.insert(page, Node::new(id, "Texto artístico", Kind::Text(t)));
        tab.text = Some(TextEdit { node: id, story: sid, caret: (0, 0), anchor: (0, 0) });
        tab.typing_snap = true;
    }

    pub fn begin_text_edit(&mut self, id: u64, at: Option<Point>, extend: bool) {
        let tab = &mut self.docs[self.active];
        let Some(Kind::Text(t)) = tab.doc.get(id).map(|n| n.kind.clone()) else { return };
        let story = t.story;
        let caret = at
            .and_then(|pt| {
                let lp = t.xf.a().inverse() * pt;
                tab.layouts.get(&story).and_then(|l| l.hit(id, lp))
            })
            .unwrap_or_else(|| {
                let s = tab.doc.story(story);
                let last = s.map(|s| s.paras.len().saturating_sub(1)).unwrap_or(0);
                let len = s.and_then(|s| s.paras.last()).map(|p| p.len()).unwrap_or(0);
                (last, len)
            });
        let anchor = match (&tab.text, extend) {
            (Some(te), true) if te.story == story => te.anchor,
            _ => caret,
        };
        tab.text = Some(TextEdit { node: id, story, caret, anchor });
        tab.sel = vec![id];
        tab.typing_snap = false;
        if let Some(p) = tab.page_of(id) {
            tab.page = p;
        }
    }

    // ------------------------------------------------------------------------------------------
    // Pixels

    /// The pixel layer brushes work on: the selected one; with none selected, the top visible pixel
    /// layer of the page (an opened photo's), which becomes the selected one, as in Pixelmator;
    /// else (when `create`) a new one covering the page.
    pub fn ensure_pixel_layer(&mut self, page: usize, create: bool) -> Option<u64> {
        let tab = &mut self.docs[self.active];
        if let Some(id) = tab.active_pixel() {
            if tab.page_of(id) == Some(page) {
                return Some(id);
            }
        }
        let top = tab.pages().get(page).and_then(|pg| {
            pg.layers.iter().rev().find_map(|l| {
                let usable = |n: &Node| n.visible && !n.locked && matches!(n.kind, Kind::Pixel(_));
                if usable(l) {
                    Some(l.id)
                } else if l.visible && !l.locked {
                    l.children.iter().rev().find(|c| usable(c)).map(|c| c.id)
                } else {
                    None
                }
            })
        });
        if let Some(id) = top {
            tab.sel = vec![id];
            return Some(id);
        }
        if !create {
            return None;
        }
        let pg = tab.pages().get(page)?.clone();
        let s = (tab.doc.dpi / 72.0).min(4096.0 / pg.w.max(pg.h).max(1.0));
        let r = Raster::new((pg.w * s).round() as u32, (pg.h * s).round() as u32);
        let id = tab.doc.new_id();
        let node = Node::new(id, "Capa de píxeles", Kind::Pixel(PixelData { raster: r, xf: Xf::from(Affine::scale(1.0 / s)), source: None }));
        tab.insert(page, node);
        Some(id)
    }

    /// Page point → pixel position in layer `id`.
    pub fn layer_px(&self, id: u64, pt: Point) -> Option<(f32, f32)> {
        let tab = self.tab()?;
        let Kind::Pixel(p) = &tab.doc.get(id)?.kind else { return None };
        let lp = p.xf.a().inverse() * pt;
        Some((lp.x as f32, lp.y as f32))
    }

    fn begin_paint(&mut self, page: usize, pt: Point, t: Tool) {
        self.docs[self.active].snapshot(info(t).name);
        let Some(lid) = self.ensure_pixel_layer(page, true) else { return };
        let tab = &self.docs[self.active];
        let Some(Node { kind: Kind::Pixel(p), .. }) = tab.doc.get(lid) else { return };
        let mut sb = StrokeBuf::new((*p.raster.0).clone());
        if t == Tool::Clone {
            if let (Some((_, sx, sy)), Some((x, y))) = (self.clone_src, self.layer_px(lid, pt)) {
                sb.clone_offset = (sx - x, sy - y);
            }
        }
        self.stroke_buf = Some(sb);
        self.drag = Drag::Paint { layer: lid };
        let (brush, fg) = (self.brush, self.fg);
        self.paint_to(lid, pt, brush, fg);
    }

    fn paint_to(&mut self, lid: u64, pt: Point, b: BrushSettings, fg: Rgba) {
        let tool = self.tool();
        let mode = match tool {
            Tool::Eraser => BrushMode::Erase,
            Tool::Clone => BrushMode::Clone,
            Tool::Blur => BrushMode::Blur,
            Tool::Sharpen => BrushMode::Sharpen,
            Tool::Smudge => BrushMode::Smudge,
            Tool::Dodge => BrushMode::Dodge,
            Tool::Burn => BrushMode::Burn,
            Tool::Sponge => BrushMode::Sponge,
            Tool::Heal => BrushMode::Heal,
            Tool::Solarize => BrushMode::Solarize,
            _ => BrushMode::Paint,
        };
        let Some((x, y)) = self.layer_px(lid, pt) else { return };
        let pencil = tool == Tool::PixelPencil;
        let bp = BrushParams { size: b.size, hardness: if pencil { 1.0 } else { b.hardness }, opacity: b.opacity, flow: if pencil { 1.0 } else { b.flow }, spacing: b.spacing, color: fg, mode, strength: b.strength };
        let tab = &mut self.docs[self.active];
        let sel = tab.psel.clone();
        let Some(n) = tab.doc.get_mut(lid) else { return };
        let Kind::Pixel(p) = &mut n.kind else { return };
        let xf = p.xf.a();
        let cover = move |px: i32, py: i32| -> f32 {
            match &sel {
                None => 1.0,
                Some(s) => {
                    let q = xf * Point::new(px as f64 + 0.5, py as f64 + 0.5);
                    s.at_pt(q.x, q.y)
                }
            }
        };
        if let Some(sb) = self.stroke_buf.as_mut() {
            crate::raster::stroke_to(p.raster.make_mut(), sb, x, y, &bp, &cover);
        }
        tab.touch();
    }

    fn bucket_fill(&mut self, page: usize, pt: Point, now: f64) {
        let Some(lid) = self.ensure_pixel_layer(page, false) else {
            self.notify("Selecciona una capa de píxeles para rellenarla.", now);
            return;
        };
        let Some((x, y)) = self.layer_px(lid, pt) else { return };
        let (tol, cont, fg) = (self.sel_opts.tolerance, self.sel_opts.contiguous, self.fg);
        self.edit("Bote de pintura", |tab| {
            let psel = tab.psel.clone();
            if let Some(Node { kind: Kind::Pixel(p), .. }) = tab.doc.get_mut(lid) {
                let xf = p.xf.a();
                let pm = p.raster.make_mut();
                let mut mask = crate::raster::flood_mask(pm, x as i32, y as i32, tol, cont);
                if let Some(s) = psel {
                    let w = pm.width();
                    for (i, m) in mask.iter_mut().enumerate() {
                        if *m > 0 {
                            let q = xf * Point::new((i as u32 % w) as f64 + 0.5, (i as u32 / w) as f64 + 0.5);
                            *m = (*m as f32 * s.at_pt(q.x, q.y)) as u8;
                        }
                    }
                }
                crate::raster::fill_mask(pm, &mask, fg, 1.0);
            }
        });
    }

    fn magic_wand(&mut self, page: usize, pt: Point, op: SelOp) {
        let Some(tab) = self.docs.get(self.active) else { return };
        let Some(pg) = tab.pages().get(page) else { return };
        let scale = (tab.doc.dpi / 72.0).min(3000.0 / pg.w.max(pg.h).max(1.0));
        let Some(comp) = self.composite(page, scale) else { return };
        let mask = crate::raster::flood_mask(&comp, (pt.x * scale) as i32, (pt.y * scale) as i32, self.sel_opts.tolerance, self.sel_opts.contiguous);
        let feather = self.sel_opts.feather;
        let tab = &mut self.docs[self.active];
        let pg = tab.pages()[page].clone();
        let mut sel = match tab.psel.take() {
            Some(s) if s.page == page && (s.scale - scale).abs() < 1e-9 && op != SelOp::New => s,
            _ => Selection::empty(page, pg.w, pg.h, scale),
        };
        let fit: Vec<u8> = if mask.len() == sel.data.len() { mask } else { vec![0; sel.data.len()] };
        sel.combine(&fit, op);
        if feather > 0.0 {
            sel.feather(feather);
        }
        tab.psel = if sel.is_empty() { None } else { Some(sel) };
    }

    pub fn select_shape(&mut self, page: usize, path: &BezPath, op: SelOp) {
        let feather = self.sel_opts.feather;
        let tab = &mut self.docs[self.active];
        let Some(pg) = tab.pages().get(page).cloned() else { return };
        let scale = (tab.doc.dpi / 72.0).min(3000.0 / pg.w.max(pg.h).max(1.0));
        let mut sel = match tab.psel.take() {
            Some(s) if s.page == page && (s.scale - scale).abs() < 1e-9 && op != SelOp::New => s,
            _ => Selection::empty(page, pg.w, pg.h, scale),
        };
        let shape = sel.rasterize(path);
        sel.combine(&shape, op);
        if feather > 0.0 {
            sel.feather(feather);
        }
        tab.psel = if sel.is_empty() { None } else { Some(sel) };
    }

    /// The page's composite at `scale` pixels per point (kept until the document changes).
    pub fn composite(&mut self, page: usize, scale: f64) -> Option<std::sync::Arc<tiny_skia::Pixmap>> {
        let tab = self.docs.get(self.active)?;
        if let Some((rev, p, pm)) = &self.composite_cache {
            if *rev == tab.rev && *p == page && ((pm.width() as f64) - (tab.pages()[page].w * scale).round()).abs() < 1.0 {
                return Some(pm.clone());
            }
        }
        let ctx = crate::render::Ctx { doc: &tab.doc, fonts: &self.fonts, layouts: &tab.layouts, outline: false, draft: false, page_number: std::cell::Cell::new(None), grid: None, stitches: false };
        let pm = std::sync::Arc::new(crate::render::composite_at(&ctx, &tab.pages()[page], scale)?);
        self.composite_cache = Some((tab.rev, page, pm.clone()));
        Some(pm)
    }

    pub(crate) fn sample_color(&mut self, page: usize, pt: Point) -> Option<Rgba> {
        let comp = self.composite(page, 1.0)?;
        let (x, y) = (pt.x.floor() as i64, pt.y.floor() as i64);
        if x < 0 || y < 0 || x >= comp.width() as i64 || y >= comp.height() as i64 {
            return None;
        }
        let c = crate::raster::unpremul(comp.pixel(x as u32, y as u32)?);
        Some(Rgba { r: c[0], g: c[1], b: c[2], a: 1.0 })
    }

    fn apply_gradient_drag(&mut self, page: usize, start: Point, end: Point, radial: bool) {
        let tab = &self.docs[self.active];
        if self.persona == Persona::Pixel || tab.active_pixel().is_some() {
            let Some(lid) = self.ensure_pixel_layer(page, true) else { return };
            let (fg, bg) = (self.fg, self.bg);
            let (Some(a), Some(b)) = (self.layer_px(lid, start), self.layer_px(lid, end)) else { return };
            self.edit("Degradado", |tab| {
                let psel = tab.psel.clone();
                if let Some(Node { kind: Kind::Pixel(p), .. }) = tab.doc.get_mut(lid) {
                    let xf = p.xf.a();
                    let g = Gradient::linear(fg, bg);
                    let cover = move |px: i32, py: i32| -> f32 {
                        match &psel {
                            None => 1.0,
                            Some(s) => {
                                let q = xf * Point::new(px as f64 + 0.5, py as f64 + 0.5);
                                s.at_pt(q.x, q.y)
                            }
                        }
                    };
                    crate::raster::fill_gradient(p.raster.make_mut(), &g, a, b, radial, 1.0, &cover);
                }
            });
            return;
        }
        // With nothing selected, the object the drag starts on (it becomes the selection).
        let ids = if tab.sel.is_empty() {
            let hit = tab.pages().get(page).and_then(|pg| hit_test(pg, start, 4.0 / tab.zoom, false));
            hit.into_iter().collect::<Vec<_>>()
        } else {
            tab.sel.clone()
        };
        if ids.is_empty() {
            return;
        }
        let cur = self.fill.clone();
        self.edit("Degradado", |tab| {
            tab.sel = ids.clone();
            for id in ids {
                if let Some(Node { kind: Kind::Shape(s), .. }) = tab.doc.get_mut(id) {
                    let bb = s.local_bounds();
                    let inv = s.xf.a().inverse();
                    let (ls, le) = (inv * start, inv * end);
                    let u = |p: Point| [(p.x - bb.x0) / bb.width().max(1e-6), (p.y - bb.y0) / bb.height().max(1e-6)];
                    // Patterns, textures, dots and procedural fills: the drag starts the motif where
                    // it starts, and sets its size (and angle) by its length (and direction).
                    let d = le - ls;
                    let (len, deg) = (d.hypot().max(2.0), d.y.atan2(d.x).to_degrees());
                    match &mut s.fill {
                        Paint::Pattern(p) => {
                            p.offset = [ls.x, ls.y];
                            p.angle = deg;
                            p.scale = len;
                            continue;
                        }
                        Paint::Texture(t) => {
                            t.offset = [ls.x, ls.y];
                            t.scale = len;
                            continue;
                        }
                        Paint::Dots(dt) => {
                            dt.offset = [ls.x, ls.y];
                            dt.angle = deg;
                            dt.spacing = len.max(dt.size * 0.5);
                            continue;
                        }
                        Paint::Procedural(pf) => {
                            pf.offset = [ls.x, ls.y];
                            pf.angle = deg;
                            pf.scale = len;
                            continue;
                        }
                        Paint::Mesh(_) => continue,
                        _ => {}
                    }
                    let stops = match (s.fill.gradient(), cur.gradient(), &s.fill) {
                        (Some(g), _, _) => g.stops.clone(),
                        (_, Some(g), _) => g.stops.clone(),
                        (_, _, Paint::Solid(c)) => vec![(0.0, *c), (1.0, Rgba::WHITE)],
                        _ => vec![(0.0, Rgba::BLACK), (1.0, Rgba::WHITE)],
                    };
                    let g = Gradient { mids: vec![], stops, start: u(ls), end: u(le) };
                    // The interactive fill keeps the gradient's type (linear, radial, conical,
                    // square, shaped); ⌥ makes a new one radial.
                    s.fill = match &s.fill {
                        Paint::Radial(_) => Paint::Radial(g),
                        Paint::Conical(_) => Paint::Conical(g),
                        Paint::Square(_) => Paint::Square(g),
                        Paint::Shaped(_) => Paint::Shaped(g),
                        _ if radial => Paint::Radial(g),
                        _ => Paint::Linear(g),
                    };
                }
            }
        });
    }

    /// Gives the selection the current fill (or stroke) colour.
    pub fn apply_paint_to_selection(&mut self, fill: bool) {
        let (f, s) = (self.fill.clone(), self.stroke.clone());
        let Some(tab) = self.tab() else { return };
        if tab.sel.is_empty() {
            return;
        }
        let editing_text = tab.text.is_some();
        let ids = tab.sel.clone();
        if !editing_text {
            self.edit(if fill { "Relleno" } else { "Trazo" }, |tab| {
                for id in ids {
                    if let Some(n) = tab.doc.get_mut(id) {
                        n.walk_mut(&mut |n| {
                            if let Kind::Shape(sh) = &mut n.kind {
                                if fill {
                                    sh.fill = f.clone();
                                } else {
                                    sh.stroke.paint = s.paint.clone();
                                    if sh.stroke.width <= 0.0 {
                                        sh.stroke.width = s.width.max(1.0);
                                    }
                                }
                            }
                        });
                    }
                }
            });
        }
        // Text gets the fill colour.
        if fill {
            if let Some(c) = self.fill.main_color() {
                self.format_text("Color de texto", &move |cf: &mut CharFmt| cf.color = c);
            }
        }
    }
}

fn poly_path(pts: &[Point]) -> BezPath {
    let mut b = BezPath::new();
    if let Some(f) = pts.first() {
        b.move_to(*f);
        for p in &pts[1..] {
            b.line_to(*p);
        }
        b.close_path();
    }
    b
}

/// The text that holds `id` as its picture (a text used as a picture frame), if any.
fn text_holding(doc: &Document, id: u64) -> Option<u64> {
    fn find(n: &Node, id: u64, text: Option<u64>) -> Option<u64> {
        let here = if matches!(n.kind, Kind::Text(_)) && !n.children.is_empty() { Some(n.id) } else { text };
        for c in &n.children {
            if c.id == id {
                return here;
            }
            if let Some(t) = find(c, id, here) {
                return Some(t);
            }
        }
        None
    }
    for page in doc.pages.iter().chain(doc.masters.iter()) {
        for l in &page.layers {
            if let Some(t) = find(l, id, None) {
                return Some(t);
            }
        }
    }
    None
}

/// The eyedropper pointer at `p`: the pipette with its tip there (a white halo keeps it seen on
/// any colour) and, with `cross`, a small cross marking the exact point it takes the colour from.
pub(crate) fn paint_eyedropper(ui: &egui::Ui, p: Pos2, cross: bool) {
    let ctx = ui.ctx();
    ctx.set_cursor_icon(egui::CursorIcon::None);
    let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::new("eyedropper-pointer")));
    let (white, ink) = (egui::Color32::WHITE, egui::Color32::from_gray(24));
    let s = 20.0;
    // Lucide's pipette has its tip at (2, 22) of its 24: that goes on the point (or just above
    // and to the right of the cross).
    let tip = if cross { p + Vec2::new(5.0, -5.0) } else { p };
    let r = Rect::from_min_size(tip - Vec2::new(2.0 / 24.0 * s, 22.0 / 24.0 * s), Vec2::splat(s));
    for d in [Vec2::new(-1.2, 0.0), Vec2::new(1.2, 0.0), Vec2::new(0.0, -1.2), Vec2::new(0.0, 1.2)] {
        crate::icons::paint_with(&painter, ctx, "pipette", r.translate(d), white);
    }
    crate::icons::paint_with(&painter, ctx, "pipette", r, ink);
    if cross {
        for (a, b) in [(Vec2::new(-7.0, 0.0), Vec2::new(7.0, 0.0)), (Vec2::new(0.0, -7.0), Vec2::new(0.0, 7.0))] {
            painter.line_segment([p + a, p + b], egui::Stroke::new(3.0, white));
            painter.line_segment([p + a, p + b], egui::Stroke::new(1.2, ink));
        }
    }
}

impl App {
    /// Whether a press at `pos` takes hold of the chosen objects: their box's handles, their
    /// centre point, or one of them.
    pub(crate) fn sel_grab_at(&self, pos: Pos2) -> bool {
        let Some(tab) = self.docs.get(self.active) else { return false };
        if tab.sel.is_empty() || tab.text.is_some() {
            return false;
        }
        let (page, pt) = self.page_point(tab, pos);
        let (Some((frame, b)), Some(sp)) = (tab.sel_box(), tab.sel_page()) else { return false };
        if sp != page {
            return false;
        }
        let rect = self.canvas_rect;
        let corners = crate::tools::box_corners(crate::canvas::xf_to_screen(tab, rect, sp) * frame, b);
        let center = tab.pivot_point().unwrap_or(frame * b.center());
        if crate::canvas::page_to_screen(tab, rect, sp, center).distance(pos) <= 7.0 || crate::tools::handle_zone(&corners, pos).is_some() {
            return true;
        }
        let tol = 4.0 / tab.zoom;
        tab.pages().get(page).and_then(|pg| hit_test(pg, pt, tol, false)).is_some_and(|id| tab.sel.contains(&id) || tab.sel.iter().any(|s| tab.doc.find(*s).is_some_and(|f| tab.doc.find(id).is_some_and(|g| f.page == g.page && f.idx.starts_with(&g.idx)))))
    }

    /// Whether ⌥ makes the pointer an eyedropper: a mesh node or a gradient colour is chosen.
    pub(crate) fn alt_pick_on(&self) -> bool {
        let mesh = self.mesh_edit_on() && self.mesh_sel.is_some_and(|s| Some(s.0) == self.mesh_target());
        mesh || self.grad_stop.is_some()
    }

    /// The colour taken with ⌥ goes to the chosen mesh node, or to the chosen gradient colour.
    pub(crate) fn alt_pick_apply(&mut self, c: Rgba) {
        if let Some((nid, cc, rr)) = self.mesh_sel.filter(|s| self.mesh_edit_on() && Some(s.0) == self.mesh_target()) {
            self.live_edit("Color del nodo de malla", |t| {
                if let Some(Node { kind: Kind::Shape(s), .. }) = t.doc.get_mut(nid) {
                    if let Paint::Mesh(m) = &mut s.fill {
                        let cols = m.cols;
                        if let Some(k) = m.colors.get_mut(rr * cols + cc) {
                            *k = c;
                        }
                    }
                }
            });
            self.mesh_bind = true;
        } else if let Some((id, extra, k)) = self.grad_stop {
            self.set_grad_stop(id, extra, k, c);
        }
    }
}
