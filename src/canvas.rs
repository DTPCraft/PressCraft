//! The canvas: the pasteboard with its pages, zoom and scroll, rulers and guides, and what is
//! drawn over the document (margins and columns, frame edges, text ports and overset marks,
//! selection boxes and handles, path nodes, the text caret and highlight, marching ants, the
//! crop box, snapping lines, previews of what is being drawn).

use crate::app::{App, DocTab, Persona};
use crate::model::*;
use crate::tools::{Drag, Tool};
use eframe::egui::{self, Align2, Color32, CornerRadius, FontId, Pos2, Rect, Sense, Shape, Stroke, Vec2};
use kurbo::{Affine, Point};
use crate::theme::Tip;

pub const RULER: f32 = 18.0;

pub fn view_xf(tab: &DocTab, rect: Rect) -> Affine {
    Affine::translate(((rect.min.x + tab.pan.x) as f64, (rect.min.y + tab.pan.y) as f64)) * Affine::scale(tab.zoom)
}

pub fn screen_to_board(tab: &DocTab, rect: Rect, p: Pos2) -> Point {
    view_xf(tab, rect).inverse() * Point::new(p.x as f64, p.y as f64)
}

pub fn board_to_screen(tab: &DocTab, rect: Rect, p: Point) -> Pos2 {
    let q = view_xf(tab, rect) * p;
    Pos2::new(q.x as f32, q.y as f32)
}

pub fn page_to_screen(tab: &DocTab, rect: Rect, page: usize, p: Point) -> Pos2 {
    let o = tab.origins().get(page).copied().unwrap_or(Point::ZERO);
    board_to_screen(tab, rect, Point::new(p.x + o.x, p.y + o.y))
}

/// A colour for the node marks that stands out from the path's colour `c`: the one of green,
/// magenta, orange and blue farthest from it.
fn mark_color(c: Option<crate::model::Rgba>) -> Color32 {
    let options = [Color32::from_rgb(0x1F, 0xB8, 0x5A), Color32::from_rgb(0xE6, 0x19, 0x7F), Color32::from_rgb(0xFF, 0x8A, 0x00), Color32::from_rgb(0x1E, 0x7B, 0xFF)];
    let Some(c) = c else { return options[0] };
    let (r, g, b) = (c.r * 255.0, c.g * 255.0, c.b * 255.0);
    let dist = |o: &Color32| (o.r() as f32 - r).powi(2) + (o.g() as f32 - g).powi(2) + (o.b() as f32 - b).powi(2);
    options.into_iter().max_by(|a, b| dist(a).total_cmp(&dist(b))).unwrap_or(options[0])
}

/// A node mark (arrow, triangle) in `c`, a colour chosen to stand out (no white edge).
fn mark_line(painter: &egui::Painter, pts: Vec<Pos2>, c: Color32) {
    painter.add(Shape::line(pts, Stroke::new(2.0, c)));
}

/// The corner handle (0, 2, 4, 6) nearest to `p`.
fn nearest_corner(hs: &[Pos2; 8], p: Pos2) -> usize {
    [0usize, 2, 4, 6].into_iter().min_by(|a, b| hs[*a].distance(p).total_cmp(&hs[*b].distance(p))).unwrap_or(0)
}

/// A pointer's line, in the selection colour (no white edge).
fn glyph_line(painter: &egui::Painter, pts: Vec<Pos2>, c: Color32) {
    painter.add(Shape::line(pts, Stroke::new(1.6, c)));
}

/// The pointer for turning (Affinity's): an arc with an arrow at each end, round the corner it
/// faces (`out`, away from the box).
fn rotate_glyph(painter: &egui::Painter, c: Pos2, out: Vec2, col: Color32) {
    let a0 = out.y.atan2(out.x);
    let r = 8.5f32;
    let arc: Vec<Pos2> = (0..=12).map(|k| a0 - 0.95 + 1.9 * k as f32 / 12.0).map(|a| c + Vec2::new(a.cos(), a.sin()) * r).collect();
    let ends = [(arc[0], a0 - 0.95, -1.0f32), (arc[12], a0 + 0.95, 1.0)];
    glyph_line(painter, arc, col);
    for (tip, a, dir) in ends {
        // The arrow points along the arc, away from its middle.
        let t = Vec2::new(-a.sin(), a.cos()) * dir;
        let n = Vec2::new(a.cos(), a.sin());
        glyph_line(painter, vec![tip - t * 4.0 + n * 3.0, tip, tip - t * 4.0 - n * 3.0], col);
    }
}

/// The pointer for slanting: two arrows side by side, pointing opposite ways along the side
/// (`along`, the side's direction on screen).
fn skew_glyph(painter: &egui::Painter, c: Pos2, along: Vec2, col: Color32) {
    let across = Vec2::new(-along.y, along.x);
    for s in [-1.0f32, 1.0] {
        let base = c + across * 3.0 * s;
        let (a, b) = (base - along * 7.0, base + along * 7.0);
        let tip = if s < 0.0 { b } else { a };
        let back = if s < 0.0 { -along } else { along };
        glyph_line(painter, vec![a, b], col);
        glyph_line(painter, vec![tip + back * 3.5 + across * 2.5 * s, tip], col);
    }
}

pub fn page_rect_to_screen(tab: &DocTab, rect: Rect, page: usize, r: kurbo::Rect) -> Rect {
    Rect::from_two_pos(page_to_screen(tab, rect, page, Point::new(r.x0, r.y0)), page_to_screen(tab, rect, page, Point::new(r.x1, r.y1)))
}

/// The page under a pasteboard point (or the nearest).
pub fn page_at(tab: &DocTab, b: Point) -> usize {
    let o = tab.origins();
    let mut best = (tab.page.min(o.len().saturating_sub(1)), f64::MAX);
    for (i, p) in tab.pages().iter().enumerate() {
        let r = kurbo::Rect::new(o[i].x, o[i].y, o[i].x + p.w, o[i].y + p.h);
        if r.contains(b) {
            return i;
        }
        let dx = (r.x0 - b.x).max(0.0).max(b.x - r.x1);
        let dy = (r.y0 - b.y).max(0.0).max(b.y - r.y1);
        let d = dx * dx + dy * dy;
        if d < best.1 {
            best = (i, d);
        }
    }
    best.0
}

pub fn zoom_at(tab: &mut DocTab, rect: Rect, pos: Pos2, z: f64) {
    let b = screen_to_board(tab, rect, pos);
    tab.zoom = z.clamp(0.02, 64.0);
    tab.pan = Vec2::new(pos.x - rect.min.x - (b.x * tab.zoom) as f32, pos.y - rect.min.y - (b.y * tab.zoom) as f32);
}

pub fn set_zoom_center(tab: &mut DocTab, z: f64) {
    let rect = tab.view_rect;
    if rect.is_positive() {
        zoom_at(tab, rect, rect.center(), z);
    } else {
        tab.zoom = z;
    }
}

pub fn fit_rect(tab: &mut DocTab, rect: Rect, r: kurbo::Rect) {
    if !rect.is_positive() || r.width() <= 0.0 || r.height() <= 0.0 {
        return;
    }
    let m = 40.0;
    let z = (((rect.width() - m) as f64) / r.width()).min(((rect.height() - m) as f64) / r.height()).clamp(0.02, 64.0);
    tab.zoom = z;
    let c = r.center();
    tab.pan = Vec2::new(rect.width() / 2.0 - (c.x * z) as f32, rect.height() / 2.0 - (c.y * z) as f32);
}

pub fn fit_page(tab: &mut DocTab, rect: Rect, page: usize) {
    let o = tab.origins();
    if let (Some(p), Some(o)) = (tab.pages().get(page), o.get(page)) {
        let r = kurbo::Rect::new(o.x, o.y, o.x + p.w, o.y + p.h);
        fit_rect(tab, rect, r);
        if rect.is_positive() {
            tab.fit_state = Some((false, tab.zoom, tab.pan));
        }
    }
}

/// Keeps the page where the person expects it when the view changes size (full screen, a panel
/// shown or hidden, the window resized): a page still fitted as it was is fitted again; a page
/// that fits in the view at its zoom is centred in it; otherwise the point in the middle of the
/// view stays in the middle.
pub fn follow_view(tab: &mut DocTab, old: Rect, new: Rect) {
    if !old.is_positive() || !new.is_positive() || old.size() == new.size() {
        return;
    }
    let page = tab.page.min(tab.pages().len().saturating_sub(1));
    if let Some((spread, z, pan)) = tab.fit_state {
        if (z - tab.zoom).abs() < 1e-9 && (pan - tab.pan).length() < 0.5 {
            if spread {
                fit_spread(tab, new, page);
            } else {
                fit_page(tab, new, page);
            }
            return;
        }
    }
    let (Some((pw, ph)), Some(o)) = (tab.pages().get(page).map(|p| (p.w, p.h)), tab.origins().get(page).copied()) else { return };
    let z = tab.zoom;
    if pw * z <= new.width() as f64 && ph * z <= new.height() as f64 {
        tab.pan = Vec2::new(new.width() / 2.0 - ((o.x + pw / 2.0) * z) as f32, new.height() / 2.0 - ((o.y + ph / 2.0) * z) as f32);
    } else {
        tab.pan += (new.size() - old.size()) / 2.0;
    }
}

/// Spread of a page (both facing pages).
pub fn fit_spread(tab: &mut DocTab, rect: Rect, page: usize) {
    let o = tab.origins();
    let Some(p) = tab.pages().get(page) else { return };
    let mut r = kurbo::Rect::new(o[page].x, o[page].y, o[page].x + p.w, o[page].y + p.h);
    for (i, q) in tab.pages().iter().enumerate() {
        if (o[i].y - o[page].y).abs() < 1e-6 {
            r = r.union(kurbo::Rect::new(o[i].x, o[i].y, o[i].x + q.w, o[i].y + q.h));
        }
    }
    fit_rect(tab, rect, r);
    if rect.is_positive() {
        tab.fit_state = Some((true, tab.zoom, tab.pan));
    }
}

pub fn xf_to_screen(tab: &DocTab, rect: Rect, page: usize) -> Affine {
    let o = tab.origins().get(page).copied().unwrap_or(Point::ZERO);
    view_xf(tab, rect) * Affine::translate(o.to_vec2())
}

pub fn pt(p: Point) -> Pos2 {
    Pos2::new(p.x as f32, p.y as f32)
}

/// A local box drawn through a transform (its four corners).
fn quad(a: Affine, r: kurbo::Rect) -> Vec<Pos2> {
    [Point::new(r.x0, r.y0), Point::new(r.x1, r.y0), Point::new(r.x1, r.y1), Point::new(r.x0, r.y1)].iter().map(|p| pt(a * *p)).collect()
}

pub(crate) fn bez_to_screen(a: Affine, b: &kurbo::BezPath) -> Vec<Vec<Pos2>> {
    let mut out: Vec<Vec<Pos2>> = vec![];
    let mut cur: Vec<Pos2> = vec![];
    kurbo::flatten(b.elements().iter().cloned(), 0.25, |el| match el {
        kurbo::PathEl::MoveTo(p) => {
            if cur.len() > 1 {
                out.push(std::mem::take(&mut cur));
            }
            cur.clear();
            cur.push(pt(a * p));
        }
        kurbo::PathEl::LineTo(p) => cur.push(pt(a * p)),
        kurbo::PathEl::ClosePath => {
            if let Some(f) = cur.first().copied() {
                cur.push(f);
            }
            if cur.len() > 1 {
                out.push(std::mem::take(&mut cur));
            }
            cur.clear();
        }
        _ => {}
    });
    if cur.len() > 1 {
        out.push(cur);
    }
    out
}

impl App {
    pub fn canvas(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal;
        let full = ui.available_rect_before_wrap();
        ui.allocate_rect(full, Sense::hover());
        // With the interface hidden, only the document: no rulers either.
        let rulers = self.settings.rulers && !self.hide_ui;
        let view = if rulers { Rect::from_min_max(full.min + Vec2::new(RULER, RULER), full.max) } else { full };
        self.canvas_rect = view;
        let ai = self.active;
        if ai >= self.docs.len() {
            return;
        }
        let uv = self.settings.ref_uv();
        if self.docs[ai].ref_uv != uv {
            self.docs[ai].ref_uv = uv;
        }
        {
            let tab = &mut self.docs[ai];
            tab.view_rect = view;
            if tab.need_fit && view.is_positive() {
                let page = tab.page;
                if tab.doc.kind == DocKind::Layout && tab.doc.facing {
                    fit_spread(tab, view, page);
                } else {
                    fit_page(tab, view, page);
                }
                tab.need_fit = false;
            } else if tab.last_view != view {
                let old = tab.last_view;
                follow_view(tab, old, view);
            }
            tab.last_view = view;
        }
        let painter = ui.painter_at(full);
        painter.rect_filled(view, 0.0, pal.pasteboard);
        let resp = ui.interact(view, ui.id().with("canvas"), Sense::click_and_drag());

        // Threading text: the next click links a frame (or makes one).
        if self.threading.is_some() && resp.clicked() {
            if let Some(p) = resp.interact_pointer_pos() {
                self.finish_threading(p);
            }
        } else if !self.port_click(&resp) && !self.trace_divider(ui, &resp) {
            self.canvas_input(ui, &resp);
        }
        // Where the menu was asked for (a locked object there can be unlocked; a guide there has
        // its own menu).
        if resp.secondary_clicked() {
            if let Some(p) = resp.interact_pointer_pos() {
                let at = self.docs.get(self.active).map(|tab| self.page_point(tab, p));
                self.menu_at = at;
                self.guide_ui.menu = self.guide_at(p);
            }
        }
        resp.context_menu(|ui| self.canvas_menu(ui));

        // Draw the document, its text recomposed with this frame's typing and dragging (frames
        // redraw as they change, not a frame later).
        {
            let fonts = &self.fonts;
            self.docs[ai].relayout(fonts);
        }
        let ppp = ui.ctx().pixels_per_point();
        let tab = &self.docs[ai];
        // Page shadows on the pasteboard.
        for (i, p) in tab.pages().iter().enumerate() {
            let r = page_rect_to_screen(tab, view, i, p.rect());
            if r.intersects(view) {
                painter.add(egui::epaint::Shadow { offset: [0, 3], blur: 16, spread: 0, color: Color32::from_black_alpha(if pal.dark { 120 } else { 50 }) }.as_shape(r, CornerRadius::ZERO));
            }
        }
        let draft = !matches!(self.drag, Drag::None);
        let mode = self.view_mode;
        let grid = self.settings.grid;
        let now = ui.ctx().input(|i| i.time);
        let flags = tab.masters_view as u64 | (mode as u64) << 1 | (grid as u64) << 8 | (tab.exposure.to_bits() as u64) << 16;
        let key = (tab.rev, [tab.zoom.to_bits(), (tab.pan.x as f64).to_bits(), (tab.pan.y as f64).to_bits(), (view.width() as u64) << 32 | view.height() as u64, (ppp as f64).to_bits(), flags]);
        // The view is drawn on whole device pixels (the scroll rounded to them, a shift no one
        // can see), so a scroll moves the picture by whole pixels and only the uncovered strips
        // are drawn.
        let dev_pan = ((tab.pan.x as f64 * ppp as f64).round() as i64, (tab.pan.y as f64 * ppp as f64).round() as i64);
        let rest = (tab.rev, [(view.width() as u64) << 32 | view.height() as u64, (ppp as f64).to_bits(), flags, self.docs[ai].doc.pages.len() as u64]);
        let pixel_view = matches!(mode, crate::app::ViewMode::Pixel | crate::app::ViewMode::Retina);
        let (w, h) = (((view.width() * ppp).ceil() as u32).max(1), ((view.height() * ppp).ceil() as u32).max(1));
        #[derive(PartialEq)]
        enum Plan {
            Keep,
            /// A zoom gesture under way: the last picture, scaled, until it rests.
            Scaled,
            /// A scroll: the picture moved by (dx, dy) device pixels, the strips it uncovers drawn.
            Shift(i64, i64),
            Full,
        }
        let plan = {
            let zoom_now = self.docs[ai].zoom;
            let c = &mut self.docs[ai].canvas;
            if c.seen_zoom != zoom_now {
                c.zoom_changed = now;
                c.seen_zoom = zoom_now;
            }
            let c = &self.docs[ai].canvas;
            let have = c.pm.as_ref().is_some_and(|p| p.width() == w && p.height() == h) && c.tex.is_some() && c.key.is_some();
            let same_rest = have && c.rest == Some(rest);
            let same_zoom = c.zoom == self.docs[ai].zoom;
            let (dx, dy) = (dev_pan.0 - c.dev_pan.0, dev_pan.1 - c.dev_pan.1);
            if !view.is_positive() {
                Plan::Keep
            } else if same_rest && same_zoom && dx == 0 && dy == 0 {
                if c.patched && now - c.last_scroll > 0.25 { Plan::Full } else { Plan::Keep }
            } else if same_rest && same_zoom && !pixel_view && dx.abs() < w as i64 / 2 && dy.abs() < h as i64 / 2 && std::env::var_os("PRESSCRAFT_FULLDRAW").is_none() {
                Plan::Shift(dx, dy)
            } else if same_rest && !same_zoom && now - c.zoom_changed < 0.15 && now - c.drawn_at < 0.25 {
                Plan::Scaled
            } else {
                Plan::Full
            }
        };
        let tab = &self.docs[ai];
        if matches!(plan, Plan::Full | Plan::Shift(..)) {
            let outline = mode == crate::app::ViewMode::Outline;
            // The grid goes on the paper, under the page's objects.
            let look = tab.doc.look;
            let grid = grid.then_some(crate::render::GridDraw { size: look.grid_size, kind: look.grid_kind, major: look.grid_major, color: look.grid });
            let stitches = self.persona == crate::app::Persona::Stitch && self.stitch.realistic;
            let ctx = crate::render::Ctx { doc: &tab.doc, fonts: &self.fonts, layouts: &tab.layouts, outline, draft, page_number: std::cell::Cell::new(None), grid, stitches };
            let base = Affine::translate((dev_pan.0 as f64, dev_pan.1 as f64)) * Affine::scale(ppp as f64 * tab.zoom);
            let origins = tab.origins();
            // Pixel views show each page as the document's own pixels (twice as many for
            // Retina), clipped to the page as an export would be.
            let px_per_pt = tab.doc.dpi / 72.0 * if mode == crate::app::ViewMode::Retina { 2.0 } else { 1.0 };
            let clip = tab.doc.kind == DocKind::Pixel || pixel_view;
            // The document's colours as its mode and profile show them (a CMYK document as it
            // will print, an HDR one with the view's exposure).
            let cview = crate::colormgmt::view_for(&tab.doc, tab.exposure);
            let exposure = (cview.hdr && !outline).then_some(tab.exposure);
            // Objects being dragged over another Lienzo, drawn over it (they go to it when let go).
            let over = crate::pagemove::dragged_over(tab, &self.drag);
            // Draws the part of the view at device pixel (ox, oy) the size of `pm`.
            let draw_part = |pm: &mut tiny_skia::Pixmap, ox: i64, oy: i64| {
                let (pw, ph) = (pm.width(), pm.height());
                let part = Rect::from_min_size(view.min + Vec2::new(ox as f32, oy as f32) / ppp, Vec2::new(pw as f32, ph as f32) / ppp);
                let base = Affine::translate((-(ox as f64), -(oy as f64))) * base;
                let was_exposure = crate::colormgmt::swap_exposure(exposure);
                for (i, page) in tab.pages().iter().enumerate() {
                    let o = origins[i];
                    let r = page_rect_to_screen(tab, view, i, page.rect());
                    // Objects can stick out of pages on the pasteboard: draw pages near the view.
                    if !r.expand(400.0).intersects(part) {
                        continue;
                    }
                    ctx.page_number.set(if tab.masters_view { None } else { Some(tab.doc.page_number(i)) });
                    let page_xf = base * Affine::translate(o.to_vec2());
                    if pixel_view && tab.zoom * ppp as f64 > px_per_pt * 1.01 {
                        // Zoomed past the document's resolution: draw the visible part of the page
                        // at that resolution and enlarge it without smoothing.
                        let vis = page_xf.inverse().transform_rect_bbox(kurbo::Rect::new(0.0, 0.0, pw as f64, ph as f64)).intersect(page.rect());
                        if vis.width() <= 0.0 || vis.height() <= 0.0 {
                            continue;
                        }
                        let (px0, py0) = ((vis.x0 * px_per_pt).floor(), (vis.y0 * px_per_pt).floor());
                        let (sw, sh) = (((vis.x1 * px_per_pt).ceil() - px0).max(1.0) as u32, ((vis.y1 * px_per_pt).ceil() - py0).max(1.0) as u32);
                        if let Some(mut small) = tiny_skia::Pixmap::new(sw, sh) {
                            crate::render::render_page(&ctx, page, &mut small, Affine::translate((-px0, -py0)) * Affine::scale(px_per_pt), true);
                            let to_screen = page_xf * Affine::scale(1.0 / px_per_pt) * Affine::translate((px0, py0));
                            pm.draw_pixmap(0, 0, small.as_ref(), &tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Nearest, ..Default::default() }, crate::render::skia_xf(to_screen), None);
                        }
                    } else {
                        crate::render::render_page(&ctx, page, pm, page_xf, clip);
                    }
                }
                for (pi, n) in &over {
                    crate::render::render_node(&ctx, n, pm, base * Affine::translate(origins[*pi].to_vec2()), None);
                }
                crate::colormgmt::swap_exposure(was_exposure);
                if !outline {
                    crate::colormgmt::proof_pixmap(&cview, pm);
                }
            };
            let picture = match plan {
                Plan::Shift(dx, dy) => {
                    // The last picture moved by the scroll; then each uncovered strip, drawn a
                    // little wider (an effect's spread crosses its edge) and copied in.
                    let old = self.docs[ai].canvas.pm.as_ref();
                    tiny_skia::Pixmap::new(w, h).map(|mut pm| {
                        if let Some(old) = old {
                            pm.draw_pixmap(dx as i32, dy as i32, old.as_ref(), &tiny_skia::PixmapPaint { blend_mode: tiny_skia::BlendMode::Source, ..Default::default() }, tiny_skia::Transform::identity(), None);
                        }
                        let (wi, hi) = (w as i64, h as i64);
                        let mut strips: Vec<(i64, i64, i64, i64)> = vec![];
                        if dx > 0 {
                            strips.push((0, 0, dx, hi));
                        } else if dx < 0 {
                            strips.push((wi + dx, 0, -dx, hi));
                        }
                        if dy > 0 {
                            strips.push((0, 0, wi, dy));
                        } else if dy < 0 {
                            strips.push((0, hi + dy, wi, -dy));
                        }
                        const SPREAD: i64 = 48;
                        for (x, y, sw, sh) in strips {
                            let (x0, y0) = ((x - SPREAD).max(0), (y - SPREAD).max(0));
                            let (x1, y1) = ((x + sw + SPREAD).min(wi), (y + sh + SPREAD).min(hi));
                            let Some(mut part) = tiny_skia::Pixmap::new((x1 - x0).max(1) as u32, (y1 - y0).max(1) as u32) else { continue };
                            draw_part(&mut part, x0, y0);
                            // Only the strip itself is copied in, row by row.
                            let (pw, row) = (part.width() as usize, (sw.max(0) as usize) * 4);
                            let src = part.data();
                            let dst = pm.data_mut();
                            for yy in y.max(0)..(y + sh).min(hi) {
                                let s = (((yy - y0) as usize) * pw + (x - x0) as usize) * 4;
                                let d = ((yy as usize) * w as usize + x as usize) * 4;
                                if s + row <= src.len() && d + row <= dst.len() {
                                    dst[d..d + row].copy_from_slice(&src[s..s + row]);
                                }
                            }
                        }
                        pm
                    })
                }
                _ => tiny_skia::Pixmap::new(w, h).map(|mut pm| {
                    draw_part(&mut pm, 0, 0);
                    pm
                }),
            };
            if let Some(pm) = picture {
                let img = egui::ColorImage::from_rgba_premultiplied([w as usize, h as usize], pm.data());
                let zoom = self.docs[ai].zoom;
                let c = &mut self.docs[ai].canvas;
                match &mut c.tex {
                    Some(t) => t.set(img, egui::TextureOptions::NEAREST),
                    None => c.tex = Some(ui.ctx().load_texture("canvas", img, egui::TextureOptions::NEAREST)),
                }
                c.pm = Some(pm);
                c.key = Some(key);
                c.rest = Some(rest);
                c.dev_pan = dev_pan;
                c.zoom = zoom;
                if let Plan::Shift(..) = plan {
                    // Drawn whole again once the scrolling rests.
                    c.patched = true;
                    c.last_scroll = now;
                    ui.ctx().request_repaint_after(std::time::Duration::from_millis(300));
                } else {
                    c.patched = false;
                    c.drawn_at = now;
                }
            }
        } else if plan == Plan::Scaled {
            // Drawn properly as soon as the zoom rests.
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(60));
        }
        let tab = &self.docs[ai];
        if let Some(t) = &tab.canvas.tex {
            let c = &tab.canvas;
            // The picture where the view puts it now: as drawn, or scaled while a zoom gesture
            // is under way.
            let k = if c.zoom > 0.0 { (tab.zoom / c.zoom) as f32 } else { 1.0 };
            let at = Vec2::new(dev_pan.0 as f32 - k * c.dev_pan.0 as f32, dev_pan.1 as f32 - k * c.dev_pan.1 as f32) / ppp;
            let size = t.size_vec2() / ppp * k;
            painter.image(t.id(), Rect::from_min_size(view.min + at, size), Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
        }
        let painter = ui.painter_at(view);
        self.overlays(ui, &painter, view);
        // Trace: the trace over its picture (before and after, the trace, or its curves).
        self.trace_overlay(ui, &painter, view);
        // The chosen object's gradient with the Gradient tool, and with the selection tool when
        // one object is chosen: its line, ends and stops.
        let grad_on_move = self.tool() == Tool::Move && self.docs[ai].sel.len() == 1 && matches!(self.drag, Drag::None | Drag::GradHandle { .. });
        if (self.tool() == Tool::Gradient && !matches!(self.drag, Drag::GradientDrag { .. })) || grad_on_move {
            let hover = ui.ctx().input(|i| i.pointer.hover_pos());
            self.paint_grad_handles(&painter, hover);
        }
        // A pattern, texture, dots or procedural fill: one tile with its move, size and turn
        // handles.
        {
            let hover = ui.ctx().input(|i| i.pointer.hover_pos());
            self.paint_fill_gizmo(&painter, hover);
            // An advanced repeat: its copies' boxes and its handles.
            self.paint_repeat_widgets(&painter, hover);
            // Graph: the chosen node and line, their buttons, and what a drag would do.
            self.paint_graph(&painter, hover);
            self.paint_chart(&painter);
            self.paint_knife(&painter);
            self.paint_cut_trails(&painter);
            self.paint_dim_draft(&painter);
            self.paint_measure(&painter);
            self.paint_blend_drag(&painter);
            self.paint_move_distances(&painter);
            // A gradient colour chosen on the Lienzo: its colour card beside it.
            self.grad_stop_popover(ui.ctx());
        }
        // A colour, fill, stroke, effects or style carried from a panel: the object it would
        // change, and the change when it's let go.
        self.canvas_drop(ui, &resp, &painter);
        // While typing in a text frame: its tab ruler on the frame's top edge.
        self.tab_ruler(ui.ctx(), view);
        // Graph: the field over the node being typed in.
        self.graph_editor(ui.ctx());
        self.harmony_window(ui.ctx());
        self.merge_window(ui.ctx());
        // Tabla: the field over the cell being typed in.
        self.cell_editor(ui.ctx());
        self.chart_data_window(ui.ctx());
        if rulers {
            self.rulers(ui, full, view);
        }
    }

    /// Clicking a selected text frame's out-port starts threading.
    fn port_click(&mut self, resp: &egui::Response) -> bool {
        if self.tool() != Tool::Move || !resp.clicked() {
            return false;
        }
        let Some(pos) = resp.interact_pointer_pos() else { return false };
        let view = self.canvas_rect;
        let tab = &self.docs[self.active];
        for id in &tab.sel {
            let Some(Node { kind: Kind::Text(t), .. }) = tab.doc.get(*id) else { continue };
            if t.kind != TextKind::Frame {
                continue;
            }
            let Some(page) = tab.page_of(*id) else { continue };
            let a = xf_to_screen(tab, view, page) * t.xf.a();
            let port = pt(a * Point::new(t.w, t.h));
            if port.distance(pos) <= 9.0 {
                self.threading = Some(t.story);
                self.hint = "Haz clic en otro marco de texto para enlazarlo, o en un espacio vacío para crear uno. esc cancela.".into();
                return true;
            }
        }
        false
    }

    fn finish_threading(&mut self, pos: Pos2) {
        let Some(sid) = self.threading.take() else { return };
        self.hint.clear();
        let view = self.canvas_rect;
        let tab = &self.docs[self.active];
        let b = screen_to_board(tab, view, pos);
        let page = page_at(tab, b);
        let o = tab.origins()[page];
        let p = Point::new(b.x - o.x, b.y - o.y);
        let hit = tab.pages().get(page).and_then(|pg| crate::tools::hit_test(pg, p, 4.0 / tab.zoom, true));
        let target = hit.filter(|id| matches!(tab.doc.get(*id).map(|n| &n.kind), Some(Kind::Text(TextData { kind: TextKind::Frame, .. }))));
        self.edit("Enlazar marcos de texto", |tab| {
            let id = match target {
                Some(id) => id,
                None => {
                    // A new frame where the click was.
                    let id = tab.doc.new_id();
                    let t = TextData { kind: TextKind::Frame, w: 220.0, h: 220.0, xf: Xf::translate(p.x, p.y), story: sid, columns: 1, gutter: 12.0, inset: 0.0, valign: VAlign::Top, fill: Paint::None, stroke: StrokeStyle::default(), opts: FrameOpts::default() };
                    tab.insert(page, Node::new(id, "Marco de texto", Kind::Text(t)));
                    id
                }
            };
            let old = match tab.doc.get(id).map(|n| &n.kind) {
                Some(Kind::Text(t)) => t.story,
                _ => return,
            };
            if old == sid {
                return;
            }
            // The frame's own text joins the end of the threaded story.
            if let Some(pos) = tab.doc.stories.iter().position(|s| s.id == old) {
                let other = tab.doc.stories.remove(pos);
                if let Some(s) = tab.doc.story_mut(sid) {
                    if other.plain_text().trim().len() > 0 {
                        s.paras.extend(other.paras);
                    }
                    s.frames.push(id);
                }
                // Other frames of the old story follow.
                if let Some(s) = tab.doc.story_mut(sid) {
                    for f in other.frames {
                        if !s.frames.contains(&f) {
                            s.frames.push(f);
                        }
                    }
                }
                for f in tab.doc.story(sid).map(|s| s.frames.clone()).unwrap_or_default() {
                    if let Some(Node { kind: Kind::Text(t), .. }) = tab.doc.get_mut(f) {
                        t.story = sid;
                    }
                }
            }
            tab.sel = vec![id];
        });
    }

    /// The hidden characters of the text in view (InDesign's Show Hidden Characters): · spaces,
    /// ° fixed spaces, » tabs, ¬ line breaks, ↓ column and ⇣ frame breaks, ¶ paragraph ends, # the
    /// story's end.
    fn hidden_chars(&self, painter: &egui::Painter, view: Rect) {
        let tab = &self.docs[self.active];
        let c = Color32::from_rgb(0x3D, 0x8B, 0xFF);
        for (pi, page) in tab.pages().iter().enumerate() {
            let a0 = xf_to_screen(tab, view, pi);
            for l in &page.layers {
                l.walk(&mut |n| {
                    let Kind::Text(t) = &n.kind else { return };
                    let (Some(story), Some(fl)) = (tab.doc.story(t.story), tab.layouts.get(&t.story).and_then(|l| l.frame(n.id))) else { return };
                    let a = a0 * t.xf.a();
                    let last_frame = story.frames.last().copied() == Some(n.id);
                    for (li, line) in fl.lines.iter().enumerate() {
                        let Some(p) = story.paras.get(line.para) else { continue };
                        let chars: Vec<char> = p.text.chars().collect();
                        let px = ((line.bottom - line.top) * tab.zoom * 0.55).clamp(6.0, 18.0) as f32;
                        let font = FontId::proportional(px);
                        let at = |x: f64| pt(a * Point::new(x, line.baseline));
                        for k in line.start..line.end.min(chars.len()) {
                            let x0 = line.carets.get(k - line.start).copied().unwrap_or(0.0);
                            let x1 = line.carets.get(k - line.start + 1).copied().unwrap_or(x0);
                            let mark = match chars[k] {
                                ' ' | '\u{2002}' | '\u{2003}' | '\u{2009}' | '\u{200A}' | '\u{2004}' | '\u{2005}' | '\u{2006}' | '\u{2007}' | '\u{2008}' => Some(("·", (x0 + x1) / 2.0, Align2::CENTER_BOTTOM)),
                                '\u{00A0}' | '\u{202F}' => Some(("°", (x0 + x1) / 2.0, Align2::CENTER_BOTTOM)),
                                '\t' => Some(("»", x0, Align2::LEFT_BOTTOM)),
                                '\u{2028}' => Some(("¬", x0, Align2::LEFT_BOTTOM)),
                                '\u{E000}' => Some(("↓", x0, Align2::LEFT_BOTTOM)),
                                '\u{E001}' => Some(("⇣", x0, Align2::LEFT_BOTTOM)),
                                _ => None,
                            };
                            if let Some((s, x, align)) = mark {
                                painter.text(at(x), align, s, font.clone(), c);
                            }
                        }
                        // The paragraph's end, and the story's.
                        let para_ends = line.end >= chars.len() && fl.lines.get(li + 1).is_none_or(|nx| nx.para != line.para);
                        if para_ends {
                            let x = line.carets.last().copied().unwrap_or(0.0);
                            let story_ends = last_frame && line.para + 1 == story.paras.len();
                            painter.text(at(x + 1.0), Align2::LEFT_BOTTOM, if story_ends { "#" } else { "¶" }, font.clone(), c);
                        }
                    }
                });
            }
        }
    }

    fn overlays(&mut self, ui: &egui::Ui, painter: &egui::Painter, view: Rect) {
        self.overlays_extra(painter, view);
        // Revisión automática: the words not in the dictionary, underlined (only here).
        self.paint_spelling(painter, view);
        if self.settings.hidden_chars {
            self.hidden_chars(painter, view);
        }
        let pal = self.pal;
        let (sel_c, _, _) = crate::app::overlay_colors(&pal);
        let tab = &self.docs[self.active];
        // The colours the page options give guides, margins and columns.
        let c32 = |c: [u8; 4]| Color32::from_rgba_unmultiplied(c[0], c[1], c[2], c[3]);
        let (guide_c, margin_c, column_c) = (c32(tab.doc.look.guide), c32(tab.doc.look.margin), c32(tab.doc.look.column));
        let now = ui.ctx().input(|i| i.time);
        let tool = self.tool();
        let thin = Stroke::new(1.0, sel_c);
        // Margins, columns and guides (the grid is on the paper, drawn with the page).
        for (i, p) in tab.pages().iter().enumerate() {
            let a = xf_to_screen(tab, view, i);
            let pr = page_rect_to_screen(tab, view, i, p.rect());
            if !pr.intersects(view) {
                continue;
            }
            // The baseline grid (InDesign's, Affinity's): thin lines the text can sit on, shown
            // while there's room between them on screen.
            let bg = &tab.doc.baseline_grid;
            if bg.show && bg.every >= 1.0 && !tab.masters_view {
                let k = (a.as_coeffs()[3].abs() + a.as_coeffs()[2].abs()).max(1e-6);
                if bg.every * k >= 4.0 {
                    let top = if bg.from_margin { p.margins[0] } else { 0.0 };
                    let c = bg.color;
                    let col = Color32::from_rgba_unmultiplied((c.r * 255.0) as u8, (c.g * 255.0) as u8, (c.b * 255.0) as u8, 150);
                    let mut y = top + bg.start;
                    let mut n = 0;
                    while y <= p.h && n < 4000 {
                        painter.line_segment([pt(a * Point::new(0.0, y)), pt(a * Point::new(p.w, y))], Stroke::new(0.7, col));
                        y += bg.every;
                        n += 1;
                    }
                }
            }
            if self.settings.guides {
                if tab.doc.kind == DocKind::Layout {
                    let [t, l, b, r] = p.margins;
                    let (l, r) = if tab.doc.is_left_page(i) { (r, l) } else { (l, r) };
                    let m = kurbo::Rect::new(l, t, p.w - r, p.h - b);
                    painter.add(Shape::closed_line(quad(a, m), Stroke::new(1.0, margin_c)));
                    if p.columns > 1 {
                        let n = p.columns as f64;
                        let cw = (m.width() - p.gutter * (n - 1.0)) / n;
                        for c in 1..p.columns {
                            let x0 = m.x0 + c as f64 * (cw + p.gutter) - p.gutter;
                            let x1 = x0 + p.gutter;
                            for x in [x0, x1] {
                                painter.line_segment([pt(a * Point::new(x, m.y0)), pt(a * Point::new(x, m.y1))], Stroke::new(1.0, column_c));
                            }
                        }
                    }
                    if tab.doc.bleed > 0.0 {
                        let bl = p.rect().inflate(tab.doc.bleed, tab.doc.bleed);
                        let q = quad(a, bl);
                        for k in 0..4 {
                            painter.extend(Shape::dashed_line(&[q[k], q[(k + 1) % 4]], Stroke::new(1.0, Color32::from_rgb(0xE5, 0x3E, 0x3E)), 4.0, 3.0));
                        }
                    }
                }
            }
            // Frame edges: text frames and empty picture frames.
            if self.settings.frame_edges && tab.doc.kind != DocKind::Pixel {
                for l in &p.layers {
                    l.walk(&mut |n| {
                        if !n.visible {
                            return;
                        }
                        match &n.kind {
                            Kind::Text(t) if t.kind == TextKind::Frame => {
                                let q = quad(a * t.xf.a(), kurbo::Rect::new(0.0, 0.0, t.w, t.h));
                                painter.add(Shape::closed_line(q, Stroke::new(1.0, Color32::from_gray(if pal.dark { 150 } else { 170 }).gamma_multiply(0.6))));
                            }
                            Kind::Shape(s) if s.frame => {
                                let a2 = a * s.xf.a();
                                for line in bez_to_screen(a2, &s.geom.to_bez()) {
                                    painter.add(Shape::line(line, Stroke::new(1.0, Color32::from_gray(150).gamma_multiply(0.7))));
                                }
                                if n.children.is_empty() {
                                    let r = s.local_bounds();
                                    let q = quad(a2, r);
                                    painter.line_segment([q[0], q[2]], Stroke::new(1.0, Color32::from_gray(150)));
                                    painter.line_segment([q[1], q[3]], Stroke::new(1.0, Color32::from_gray(150)));
                                }
                            }
                            _ => {}
                        }
                    });
                }
            }
        }
        // Guides in dashes (TraceDraw's way), as thin as before, across the part of the board
        // nearest their Lienzo; the master's guides show on its pages too (src/guides.rs).
        if self.settings.guides {
            self.paint_guides(painter, view, guide_c);
        }
        // Tabla: the chosen table's tabs and handles, over the margins and guides (under the
        // selection's handles).
        self.paint_table_tabs(painter, view);
        // The object under the pointer: its handles, faint (no halo round its outline).
        if let Some(h) = self.hover_id {
            if !tab.sel.contains(&h) {
                if let (Some(n), Some(page)) = (tab.doc.get(h), tab.page_of(h)) {
                    if let Some((f, b)) = n.own_box().or_else(|| n.page_bounds().map(|b| (kurbo::Affine::IDENTITY, b))) {
                        let corners = crate::tools::box_corners(xf_to_screen(tab, view, page) * f, b);
                        for hp in crate::tools::quad_handles(&corners) {
                            let hr = Rect::from_center_size(hp, Vec2::splat(6.0));
                            painter.rect_filled(hr, CornerRadius::same(2), Color32::WHITE.gamma_multiply(0.9));
                            painter.rect_stroke(hr, CornerRadius::same(2), Stroke::new(1.0, sel_c), egui::StrokeKind::Inside);
                        }
                    }
                }
            }
        }
        // The selection.
        let pixel_tool = crate::tools::is_pixel_brush(tool) || matches!(tool, Tool::MarqueeRect | Tool::MarqueeEllipse | Tool::Lasso | Tool::PolyLasso | Tool::Wand | Tool::Crop | Tool::Bucket);
        if !pixel_tool && tab.text.is_none() {
            if let (Some((frame, b)), Some(page)) = (tab.sel_box(), tab.sel_page()) {
                // No halo round the chosen objects' outlines: the handles show them. With several
                // chosen, each one's corners are marked.
                if tab.sel.len() > 1 {
                    for id in &tab.sel {
                        let Some(n) = tab.doc.get(*id) else { continue };
                        let Some((f, nb)) = n.own_box() else { continue };
                        let c = crate::tools::box_corners(xf_to_screen(tab, view, page) * f, nb);
                        for i in 0..4 {
                            let (p, a, z) = (c[i], c[(i + 3) % 4], c[(i + 1) % 4]);
                            let toward = |q: Pos2| {
                                let d = q - p;
                                if d.length() > 1e-3 {
                                    d.normalized() * d.length().min(8.0)
                                } else {
                                    Vec2::ZERO
                                }
                            };
                            painter.line_segment([p, p + toward(a)], thin);
                            painter.line_segment([p, p + toward(z)], thin);
                        }
                    }
                }
                // One object's own box (the limits it was made with) turns, slants and scales with
                // it; several share the box round them all.
                let corners = crate::tools::box_corners(xf_to_screen(tab, view, page) * frame, b);
                if crate::tools::shows_handles(tool) {
                    let mut edge = corners.to_vec();
                    edge.push(corners[0]);
                    painter.add(Shape::line(edge, Stroke::new(1.0, sel_c)));
                    let hs = crate::tools::quad_handles(&corners);
                    let mid = crate::tools::quad_center(&corners);
                    // The handles: plain squares in the selection colour, no white edge.
                    for h in hs {
                        let hr = Rect::from_center_size(h, Vec2::splat(7.0));
                        painter.rect_filled(hr, CornerRadius::same(2), sel_c);
                    }
                    // Affinity's way: near a corner its rotation handle shows, near a side's middle
                    // handle its skew handle; the pointer becomes a turning or slanting arrow.
                    let hover = ui.ctx().input(|i| i.pointer.hover_pos());
                    let zone = match &self.drag {
                        Drag::Rotate { .. } => hover.map(|p| crate::tools::HandleZone::Rotate(nearest_corner(&hs, p))),
                        Drag::Skew { handle, .. } => Some(crate::tools::HandleZone::Skew(*handle)),
                        Drag::None => hover.filter(|p| self.table_chrome_at(*p).is_none()).and_then(|p| crate::tools::handle_zone(&corners, p)),
                        _ => None,
                    };
                    if let (Some(z), Some(p)) = (zone, hover) {
                        let out = |i: usize| {
                            let d = hs[i] - mid;
                            if d.length() > 1e-3 {
                                d.normalized()
                            } else {
                                Vec2::new(0.0, -1.0)
                            }
                        };
                        match z {
                            crate::tools::HandleZone::Rotate(i) => {
                                let at = hs[i] + out(i) * crate::tools::ZONE_OUT;
                                painter.circle_filled(at, 4.5, sel_c);
                                ui.ctx().set_cursor_icon(egui::CursorIcon::None);
                                rotate_glyph(painter, p, out(i), sel_c);
                            }
                            crate::tools::HandleZone::Skew(i) => {
                                let at = hs[i] + out(i) * crate::tools::ZONE_OUT;
                                // Along the side it slants (turned with the box).
                                let (a, z) = if matches!(i, 1 | 5) { (corners[0], corners[1]) } else { (corners[1], corners[2]) };
                                let along = if (z - a).length() > 1e-3 { (z - a).normalized() } else { Vec2::new(1.0, 0.0) };
                                let across = Vec2::new(-along.y, along.x);
                                let s = along * 5.0;
                                let t = along * 1.5 - across * 3.5;
                                let quad = vec![at - s + t, at + s + t, at + s - t, at - s - t];
                                painter.add(Shape::convex_polygon(quad, sel_c, Stroke::NONE));
                                ui.ctx().set_cursor_icon(egui::CursorIcon::None);
                                skew_glyph(painter, p, along, sel_c);
                            }
                            crate::tools::HandleZone::Scale(i) => {
                                ui.ctx().set_cursor_icon(crate::tools::resize_cursor(out(i)));
                            }
                        }
                    }
                    // The centre point (Affinity's transform origin): what turning, flipping and
                    // scaling from the centre (⌥) go round. Drag it anywhere; a double click puts
                    // it back in the middle.
                    if let Some(c) = tab.pivot_point() {
                        let c = page_to_screen(tab, view, page, c);
                        painter.circle_stroke(c, 5.0, Stroke::new(1.5, sel_c));
                        painter.circle_filled(c, 1.6, sel_c);
                        for d in [Vec2::new(1.0, 0.0), Vec2::new(0.0, 1.0)] {
                            painter.line_segment([c - d * 9.5, c - d * 5.0], Stroke::new(1.2, sel_c));
                            painter.line_segment([c + d * 5.0, c + d * 9.5], Stroke::new(1.2, sel_c));
                        }
                    }
                }
                // Text frame ports and overset marks.
                for id in &tab.sel {
                    if let Some(Node { kind: Kind::Text(t), .. }) = tab.doc.get(*id) {
                        if t.kind != TextKind::Frame {
                            continue;
                        }
                        let a = xf_to_screen(tab, view, page) * t.xf.a();
                        let story = tab.doc.story(t.story);
                        let last = story.and_then(|s| s.frames.last()).copied() == Some(*id);
                        let first = story.and_then(|s| s.frames.first()).copied() == Some(*id);
                        let overset = tab.layouts.get(&t.story).map(|l| l.overset).unwrap_or(false);
                        for (pos, is_out) in [(Point::new(0.0, 0.0), false), (Point::new(t.w, t.h), true)] {
                            let c = pt(a * pos);
                            let pr = Rect::from_center_size(c, Vec2::splat(10.0));
                            let red = is_out && last && overset;
                            painter.rect_filled(pr, CornerRadius::same(2), if red { Color32::from_rgb(0xE5, 0x3E, 0x3E) } else { Color32::WHITE });
                            painter.rect_stroke(pr, CornerRadius::same(2), Stroke::new(1.0, if red { Color32::from_rgb(0xB0, 0x20, 0x20) } else { sel_c }), egui::StrokeKind::Inside);
                            if red {
                                painter.line_segment([c - Vec2::new(3.0, 0.0), c + Vec2::new(3.0, 0.0)], Stroke::new(1.5, Color32::WHITE));
                                painter.line_segment([c - Vec2::new(0.0, 3.0), c + Vec2::new(0.0, 3.0)], Stroke::new(1.5, Color32::WHITE));
                            } else if (is_out && !last) || (!is_out && !first) {
                                painter.text(c, Align2::CENTER_CENTER, "▸", FontId::proportional(8.0), sel_c);
                            }
                        }
                    }
                }
            }
        }
        // Threaded text frames: a line from each frame's out-port to the next one's in-port
        // (InDesign's text threads), for the stories of the frames chosen.
        {
            let mut stories: Vec<u64> = vec![];
            for id in &tab.sel {
                if let Some(Node { kind: Kind::Text(t), .. }) = tab.doc.get(*id) {
                    if t.kind == TextKind::Frame && !stories.contains(&t.story) {
                        stories.push(t.story);
                    }
                }
            }
            let sel_c = self.pal.accent;
            for sid in stories {
                let Some(story) = tab.doc.story(sid) else { continue };
                if story.frames.len() < 2 {
                    continue;
                }
                let port = |fid: u64, out: bool| -> Option<Pos2> {
                    let Some(Node { kind: Kind::Text(t), .. }) = tab.doc.get(fid) else { return None };
                    let page = tab.page_of(fid)?;
                    let a = xf_to_screen(tab, view, page) * t.xf.a();
                    Some(pt(a * if out { Point::new(t.w, t.h) } else { Point::new(0.0, 0.0) }))
                };
                for w in story.frames.windows(2) {
                    let (Some(a), Some(b)) = (port(w[0], true), port(w[1], false)) else { continue };
                    // A gentle curve, as InDesign's threads, with a dot at each end.
                    let bend = ((b.x - a.x).abs() * 0.35).max(24.0);
                    let curve = egui::epaint::CubicBezierShape::from_points_stroke([a, a + Vec2::new(bend, 0.0), b - Vec2::new(bend, 0.0), b], false, Color32::TRANSPARENT, Stroke::new(1.4, sel_c));
                    painter.add(curve);
                    painter.circle_filled(a, 3.0, sel_c);
                    painter.circle_filled(b, 3.0, sel_c);
                }
            }
        }
        // A live shape's own handles (Affinity's orange ones): a rectangle's corners (filled
        // when chosen with ⇧), a star's inner point, the rounding, the outer point.
        if tool == Tool::Node || (crate::tools::shows_handles(tool) && tool != Tool::Move) {
            for id in &tab.sel {
                let Some(Node { kind: Kind::Shape(s), .. }) = tab.doc.get(*id) else { continue };
                if !crate::tools::has_shape_handles(&s.geom) {
                    continue;
                }
                let Some(page) = tab.page_of(*id) else { continue };
                let a = xf_to_screen(tab, view, page) * s.xf.a();
                let scale = s.xf.a().determinant().abs().sqrt().max(1e-6) * tab.zoom;
                let orange = Color32::from_rgb(0xFF, 0x9F, 0x0A);
                let corners = [Point::new(0.0, 0.0), Point::new(1.0, 0.0), Point::new(1.0, 1.0), Point::new(0.0, 1.0)];
                let size = s.local_bounds();
                for (h, lp) in crate::tools::shape_handles(s, 12.0 / scale) {
                    let c = pt(a * lp);
                    if let crate::tools::ShapeHandle::Corner(i) = h {
                        let k = corners[i];
                        let corner = pt(a * Point::new(size.x0 + k.x * size.width(), size.y0 + k.y * size.height()));
                        painter.line_segment([corner, c], Stroke::new(1.0, orange.gamma_multiply(0.7)));
                    }
                    if let crate::tools::ShapeHandle::CornerShape(_) = h {
                        painter.circle(c, 4.5, orange, Stroke::new(1.0, Color32::from_rgb(0xC8, 0x6E, 0x00)));
                        continue;
                    }
                    let chosen = matches!(h, crate::tools::ShapeHandle::Corner(i) if self.corner_sel.contains(&(*id, i)));
                    let diamond = vec![c + Vec2::new(0.0, -5.5), c + Vec2::new(5.5, 0.0), c + Vec2::new(0.0, 5.5), c + Vec2::new(-5.5, 0.0)];
                    painter.add(Shape::convex_polygon(diamond, if chosen { sel_c } else { orange }, Stroke::new(1.0, if chosen { sel_c } else { Color32::from_rgb(0xC8, 0x6E, 0x00) })));
                }
            }
        }
        // Node editing.
        if tool == Tool::Node || tool == Tool::Pen {
            for id in &tab.sel {
                let Some(n) = tab.doc.get(*id) else { continue };
                let Kind::Shape(s) = &n.kind else { continue };
                if crate::tools::has_shape_handles(&s.geom) {
                    continue;
                }
                let Some(page) = tab.page_of(*id) else { continue };
                let a = xf_to_screen(tab, view, page) * s.xf.a();
                let path = match &s.geom {
                    Geom::Path(p) => p.clone(),
                    g => VPath::from_bez(&g.to_bez()),
                };
                for line in bez_to_screen(a, &path.to_bez()) {
                    painter.add(Shape::line(line, Stroke::new(1.0, sel_c)));
                }
                // The direction arrows, the start's circle and the end's triangle in a colour far
                // from the path's own, so they show on the path and on what's behind it.
                let mark = mark_color(s.stroke.visible().then(|| s.stroke.paint.main_color()).flatten().or_else(|| s.fill.main_color()));
                // The path's direction: a small arrow along each stretch (where it's long
                // enough); "Invertir dirección" turns them round.
                if tool == Tool::Node {
                    use kurbo::{ParamCurve, ParamCurveDeriv};
                    let q = |v: [f64; 2]| Point::new(v[0], v[1]);
                    for sub in &path.subs {
                        let n = sub.nodes.len();
                        let segs = if sub.closed { n } else { n.saturating_sub(1) };
                        for k in 0..segs {
                            let (n0, n1) = (sub.nodes[k], sub.nodes[(k + 1) % n]);
                            let cb = kurbo::CubicBez::new(q(n0.p), q(n0.cout), q(n1.cin), q(n1.p));
                            let (s0, s1) = (pt(a * cb.p0), pt(a * cb.p3));
                            if s0.distance(s1) < 26.0 {
                                continue;
                            }
                            let mid = cb.eval(0.5);
                            let tan = cb.deriv().eval(0.5).to_vec2();
                            let m = pt(a * mid);
                            let ahead = pt(a * (mid + tan * 0.01));
                            let d = ahead - m;
                            if d.length() < 1e-4 {
                                continue;
                            }
                            let d = d.normalized();
                            let side = Vec2::new(-d.y, d.x);
                            let tip = m + d * 4.5;
                            mark_line(painter, vec![tip - d * 5.5 + side * 4.0, tip, tip - d * 5.5 - side * 4.0], mark);
                        }
                    }
                }
                for (si, sub) in path.subs.iter().enumerate() {
                    for (ni, nd) in sub.nodes.iter().enumerate() {
                        let p = pt(a * Point::new(nd.p[0], nd.p[1]));
                        for h in [nd.cin, nd.cout] {
                            if h != nd.p {
                                let hp = pt(a * Point::new(h[0], h[1]));
                                painter.line_segment([p, hp], Stroke::new(1.0, sel_c));
                                painter.circle_filled(hp, 3.5, sel_c);
                            }
                        }
                        // Chosen nodes are filled; a cusp is square, a smooth node round and a
                        // symmetric one round with a dot; the start of each part has a ring.
                        let selected = self.node_sel == Some((*id, si, ni)) || self.node_more.contains(&(*id, si, ni));
                        let fill = if selected { sel_c } else { Color32::WHITE };
                        if tool == Tool::Node {
                            // The start: a circle round its first node.
                            if ni == 0 {
                                painter.circle_stroke(p, 8.5, Stroke::new(2.0, mark));
                            }
                            // The end: a triangle round its last node, pointing the way the path
                            // goes there.
                            if ni + 1 == sub.nodes.len() && sub.nodes.len() > 1 {
                                let back = if nd.cin != nd.p { nd.cin } else { sub.nodes[ni - 1].p };
                                let d = p - pt(a * Point::new(back[0], back[1]));
                                let d = if d.length() > 1e-4 { d.normalized() } else { Vec2::new(1.0, 0.0) };
                                let side = Vec2::new(-d.y, d.x);
                                let tri = vec![p + d * 11.0, p - d * 6.0 + side * 9.5, p - d * 6.0 - side * 9.5, p + d * 11.0];
                                mark_line(painter, tri, mark);
                            }
                        }
                        if nd.connector {
                            // A connector (a curve into a straight stretch): a diamond.
                            let dia = vec![p + Vec2::new(0.0, -5.5), p + Vec2::new(5.5, 0.0), p + Vec2::new(0.0, 5.5), p + Vec2::new(-5.5, 0.0)];
                            painter.add(Shape::convex_polygon(dia, fill, Stroke::new(1.0, sel_c)));
                        } else if nd.smooth {
                            painter.circle_filled(p, 4.5, fill);
                            painter.circle_stroke(p, 4.5, Stroke::new(1.0, sel_c));
                            if nd.sym {
                                painter.circle_filled(p, 1.6, if selected { Color32::WHITE } else { sel_c });
                            }
                        } else {
                            let r = Rect::from_center_size(p, Vec2::splat(8.0));
                            painter.rect_filled(r, 0.0, fill);
                            painter.rect_stroke(r, 0.0, Stroke::new(1.0, sel_c), egui::StrokeKind::Inside);
                        }
                    }
                }
            }
        }
        // The pen's rubber band.
        if tool == Tool::Pen {
            if let (Some(id), Some(hp)) = (tab.pen, ui.ctx().input(|i| i.pointer.hover_pos())) {
                if let (Some(Node { kind: Kind::Shape(ShapeData { geom: Geom::Path(p), xf, .. }), .. }), Some(page)) = (tab.doc.get(id), tab.page_of(id)) {
                    if let Some(last) = p.subs.last().and_then(|s| s.nodes.last()) {
                        let a = xf_to_screen(tab, view, page) * xf.a();
                        let lp = pt(a * Point::new(last.p[0], last.p[1]));
                        let c = pt(a * Point::new(last.cout[0], last.cout[1]));
                        painter.add(egui::epaint::CubicBezierShape::from_points_stroke([lp, c, hp, hp], false, Color32::TRANSPARENT, Stroke::new(1.0, sel_c)));
                    }
                }
            }
        }
        // Drags in progress.
        match &self.drag {
            Drag::Marquee { page, start, cur, .. } | Drag::NodeMarquee { page, start, cur, .. } => {
                let r = page_rect_to_screen(tab, view, *page, kurbo::Rect::from_points(*start, *cur));
                painter.rect_filled(r, 0.0, sel_c.gamma_multiply(0.12));
                painter.rect_stroke(r, 0.0, Stroke::new(1.0, sel_c), egui::StrokeKind::Middle);
            }
            Drag::ZoomRect { start, cur } => {
                painter.rect_stroke(Rect::from_two_pos(*start, *cur), 0.0, Stroke::new(1.0, sel_c), egui::StrokeKind::Middle);
            }
            // A new table's area: its outline and Crear tabla's grid in it.
            Drag::TableArea { page, start, cur } => {
                let r = page_rect_to_screen(tab, view, *page, kurbo::Rect::from_points(*start, *cur));
                painter.rect_filled(r, 0.0, sel_c.gamma_multiply(0.08));
                let d = crate::tablemode::TableDraft::default();
                let faint = Stroke::new(0.8, sel_c.gamma_multiply(0.45));
                for k in 1..d.cols {
                    let x = r.left() + r.width() * k as f32 / d.cols as f32;
                    painter.line_segment([egui::pos2(x, r.top()), egui::pos2(x, r.bottom())], faint);
                }
                for k in 1..d.rows {
                    let y = r.top() + r.height() * k as f32 / d.rows as f32;
                    painter.line_segment([egui::pos2(r.left(), y), egui::pos2(r.right(), y)], faint);
                }
                painter.rect_stroke(r, 0.0, Stroke::new(1.2, sel_c), egui::StrokeKind::Middle);
            }
            Drag::Free { page, pts, tool: t } => {
                let a = xf_to_screen(tab, view, *page);
                let w = if *t == Tool::VBrush { (self.shape_opts.vbrush_width * tab.zoom) as f32 } else { 1.5 };
                painter.add(Shape::line(pts.iter().map(|p| pt(a * *p)).collect(), Stroke::new(w, sel_c.gamma_multiply(0.8))));
            }
            Drag::SelShape { page, tool: t, start, pts, .. } => {
                let a = xf_to_screen(tab, view, *page);
                let end = pts.last().copied().unwrap_or(*start);
                let line: Vec<Pos2> = match t {
                    Tool::MarqueeRect => quad(a, kurbo::Rect::from_points(*start, end)),
                    Tool::MarqueeEllipse => {
                        let e = kurbo::Ellipse::from_rect(kurbo::Rect::from_points(*start, end));
                        bez_to_screen(a, &kurbo::Shape::to_path(&e, 0.5)).into_iter().flatten().collect()
                    }
                    _ => pts.iter().map(|p| pt(a * *p)).collect(),
                };
                if line.len() > 1 {
                    let mut l = line.clone();
                    l.push(line[0]);
                    painter.add(Shape::line(l.clone(), Stroke::new(1.0, Color32::WHITE)));
                    painter.extend(Shape::dashed_line(&l, Stroke::new(1.0, Color32::BLACK), 4.0, 4.0));
                }
            }
            Drag::GradientDrag { page, start, cur } => {
                let (s, e) = (page_to_screen(tab, view, *page, *start), page_to_screen(tab, view, *page, *cur));
                painter.line_segment([s, e], Stroke::new(2.0, Color32::WHITE));
                painter.line_segment([s, e], Stroke::new(1.0, Color32::BLACK));
                painter.circle_filled(s, 4.0, crate::theme::to_c32(self.fg));
                painter.circle_filled(e, 4.0, crate::theme::to_c32(self.bg));
            }
            _ => {}
        }
        // Where it snapped: the lines, and a node it landed on (Inkscape's square marker).
        let snap_c = Color32::from_rgb(0xFF, 0x2D, 0x8A);
        for (vertical, v) in &self.snap_lines {
            if let Some(page) = self.snap_at.or(tab.sel_page()) {
                let (s, e) = if *vertical { (Point::new(*v, -5000.0), Point::new(*v, 5000.0)) } else { (Point::new(-5000.0, *v), Point::new(5000.0, *v)) };
                painter.line_segment([page_to_screen(tab, view, page, s), page_to_screen(tab, view, page, e)], Stroke::new(1.0, snap_c));
            }
        }
        if let Some((page, q)) = self.snap_node {
            let c = page_to_screen(tab, view, page, q);
            painter.rect_stroke(egui::Rect::from_center_size(c, egui::vec2(9.0, 9.0)), 0.0, Stroke::new(1.5, snap_c), egui::StrokeKind::Middle);
            painter.circle_filled(c, 1.8, snap_c);
        }
        // A formula being edited: its caret and its box. Deck: the views.
        self.math_overlay(&painter, view, ui.ctx().input(|i| i.time));
        self.deck_overlay(&painter, view);
        if self.math_edit.is_some() {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(300));
        }
        // What it snapped to, named beside the point (or the pointer), while dragging.
        if let Some(k) = self.snap_kind.filter(|_| !matches!(self.drag, crate::tools::Drag::None) && (self.snap_node.is_some() || !self.snap_lines.is_empty())) {
            let at = self.snap_node.map(|(page, q)| page_to_screen(tab, view, page, q)).or_else(|| ui.ctx().input(|i| i.pointer.hover_pos()));
            if let Some(at) = at {
                let font = egui::FontId::proportional(11.0);
                let galley = painter.layout_no_wrap(k.name().to_string(), font, Color32::WHITE);
                let r = egui::Rect::from_min_size(at + egui::vec2(10.0, 10.0), galley.size() + egui::vec2(12.0, 5.0));
                painter.rect_filled(r, 8.0, snap_c);
                painter.galley(r.min + egui::vec2(6.0, 2.5), galley, Color32::WHITE);
            }
        }
        // Pixel selection: marching ants.
        if let Some(s) = &tab.psel {
            let a = xf_to_screen(tab, view, s.page);
            let off = ((now * 8.0) % 8.0) as f32;
            for (p0, p1) in s.outline() {
                let (a0, a1) = (pt(a * Point::new(p0.0, p0.1)), pt(a * Point::new(p1.0, p1.1)));
                painter.line_segment([a0, a1], Stroke::new(1.0, Color32::WHITE));
                painter.extend(Shape::dashed_line_with_offset(&[a0, a1], Stroke::new(1.0, Color32::BLACK), &[4.0], &[4.0], off));
            }
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(120));
        }
        // Crop box.
        if let Some((page, r)) = self.crop {
            if tool == Tool::Crop {
                let pr = page_rect_to_screen(tab, view, page, r);
                let dim = Color32::from_black_alpha(110);
                for d in [Rect::from_min_max(view.min, Pos2::new(view.max.x, pr.min.y)), Rect::from_min_max(Pos2::new(view.min.x, pr.max.y), view.max), Rect::from_min_max(Pos2::new(view.min.x, pr.min.y), Pos2::new(pr.min.x, pr.max.y)), Rect::from_min_max(Pos2::new(pr.max.x, pr.min.y), Pos2::new(view.max.x, pr.max.y))] {
                    painter.rect_filled(d, 0.0, dim);
                }
                painter.rect_stroke(pr, 0.0, Stroke::new(1.5, Color32::WHITE), egui::StrokeKind::Middle);
                for k in 1..3 {
                    let x = pr.left() + pr.width() * k as f32 / 3.0;
                    let y = pr.top() + pr.height() * k as f32 / 3.0;
                    painter.line_segment([Pos2::new(x, pr.top()), Pos2::new(x, pr.bottom())], Stroke::new(1.0, Color32::from_white_alpha(120)));
                    painter.line_segment([Pos2::new(pr.left(), y), Pos2::new(pr.right(), y)], Stroke::new(1.0, Color32::from_white_alpha(120)));
                }
            }
        }
        // Text: caret and highlight.
        if let Some(te) = &tab.text {
            // Let the system's input method (accents, ñ, dead keys, emoji) work at the caret.
            if let Some(l) = tab.layouts.get(&te.story) {
                if let Some((fid, c0, c1)) = l.caret_line(te.caret.0, te.caret.1) {
                    if let (Some(Node { kind: Kind::Text(t), .. }), Some(page)) = (tab.doc.get(fid), tab.page_of(fid)) {
                        let a = xf_to_screen(tab, view, page) * t.xf.a();
                        let (p0, p1) = (pt(a * c0), pt(a * c1));
                        let cursor_rect = Rect::from_two_pos(p0, p1).expand2(Vec2::new(1.0, 0.0));
                        ui.ctx().output_mut(|o| o.ime = Some(egui::output::IMEOutput { purpose: egui::IMEPurpose::Normal, rect: cursor_rect.expand(40.0), cursor_rect, should_interrupt_composition: false }));
                    }
                }
            }
            if let Some(l) = tab.layouts.get(&te.story) {
                for (fid, q) in l.selection_quads(te.caret, te.anchor) {
                    if let (Some(Node { kind: Kind::Text(t), .. }), Some(page)) = (tab.doc.get(fid), tab.page_of(fid)) {
                        let a = xf_to_screen(tab, view, page) * t.xf.a();
                        painter.add(Shape::convex_polygon(q.iter().map(|p| pt(a * *p)).collect(), sel_c.gamma_multiply(0.35), Stroke::NONE));
                    }
                }
                if (now * 1.6).fract() < 0.6 || te.has_sel() {
                    if let Some((fid, c0, c1)) = l.caret_line(te.caret.0, te.caret.1) {
                        if let (Some(Node { kind: Kind::Text(t), .. }), Some(page)) = (tab.doc.get(fid), tab.page_of(fid)) {
                            let a = xf_to_screen(tab, view, page) * t.xf.a();
                            painter.line_segment([pt(a * c0), pt(a * c1)], Stroke::new(1.5, if pal.dark { Color32::from_rgb(0x30, 0x30, 0x30) } else { Color32::BLACK }));
                        }
                    }
                }
                // The frame being edited.
                if let (Some(Node { kind: Kind::Text(t), .. }), Some(page)) = (tab.doc.get(te.node), tab.page_of(te.node)) {
                    if t.opts.path.is_none() {
                        let a = xf_to_screen(tab, view, page) * t.xf.a();
                        painter.add(Shape::closed_line(quad(a, kurbo::Rect::new(0.0, 0.0, t.w, t.h)), Stroke::new(1.0, sel_c.gamma_multiply(0.7))));
                    }
                }
            }
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(300));
        }
        // Text on a path: its path and the brackets that move it along.
        self.path_text_overlay(painter, view, sel_c);
        // Brush cursor.
        if crate::tools::is_pixel_brush(tool) {
            if let Some(hp) = ui.ctx().input(|i| i.pointer.hover_pos()).filter(|p| view.contains(*p)) {
                let scale = tab.active_pixel().and_then(|id| tab.doc.get(id)).and_then(|n| n.xf()).map(|x| x.determinant().abs().sqrt()).unwrap_or(72.0 / tab.doc.dpi);
                let r = (self.brush.size as f64 / 2.0 * scale * tab.zoom) as f32;
                painter.circle_stroke(hp, r.max(1.0), Stroke::new(1.0, Color32::WHITE));
                painter.circle_stroke(hp, (r - 1.0).max(0.5), Stroke::new(1.0, Color32::BLACK));
            }
        }
        // Threading cursor hint.
        if self.threading.is_some() {
            if let Some(hp) = ui.ctx().input(|i| i.pointer.hover_pos()) {
                painter.text(hp + Vec2::new(14.0, 10.0), Align2::LEFT_TOP, "⧉ enlazar", FontId::proportional(11.0), sel_c);
            }
        }
        if self.guide_drag.is_some() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
        }
        // A guide in rotation mode: its centre point and rotation handles (src/guides.rs).
        self.paint_guide_turn(painter);
        let _ = Persona::Layout;
    }

    fn rulers(&mut self, ui: &mut egui::Ui, full: Rect, view: Rect) {
        let pal = self.pal;
        let painter = ui.painter_at(full);
        let top = Rect::from_min_max(Pos2::new(view.left(), full.top()), Pos2::new(view.right(), view.top()));
        let left = Rect::from_min_max(Pos2::new(full.left(), view.top()), Pos2::new(view.left(), view.bottom()));
        let corner = Rect::from_min_max(full.min, view.min);
        let bg = if pal.dark { Color32::from_rgb(0x26, 0x26, 0x28) } else { Color32::from_rgb(0xEC, 0xEC, 0xEF) };
        for r in [top, left, corner] {
            painter.rect_filled(r, 0.0, bg);
        }
        painter.line_segment([top.left_bottom(), top.right_bottom()], Stroke::new(1.0, pal.line));
        painter.line_segment([left.right_top(), left.right_bottom()], Stroke::new(1.0, pal.line));
        let tab = &self.docs[self.active];
        let unit = tab.doc.unit;
        let k = unit.pts(tab.doc.dpi);
        let page = tab.page.min(tab.pages().len().saturating_sub(1));
        // The rulers count from this page's zero point.
        let origin = page_to_screen(tab, view, page, tab.zero_of(page));
        let px_per_unit = (k * tab.zoom) as f32;
        // A step between labels of at least ~60 px.
        let mut step = 1.0f32;
        for s in [1.0, 2.0, 5.0, 10.0, 20.0, 25.0, 50.0, 100.0, 200.0, 250.0, 500.0, 1000.0, 2000.0, 5000.0] {
            step = s;
            if s * px_per_unit >= 56.0 {
                break;
            }
        }
        // Marks and numbers in strong contrast with the ruler (Pixelmator's rulers read at a
        // glance): the main marks almost as bright as the text, the small ones clearly visible.
        let font = FontId::proportional(10.0);
        let tick = if pal.dark { Color32::from_gray(205) } else { Color32::from_gray(55) };
        let numbers = if pal.dark { Color32::from_gray(235) } else { Color32::from_gray(35) };
        let (x_start, x_end) = (((top.left() - origin.x) / px_per_unit / step).floor() as i64, ((top.right() - origin.x) / px_per_unit / step).ceil() as i64);
        for i in x_start..=x_end {
            let x = origin.x + i as f32 * step * px_per_unit;
            painter.line_segment([Pos2::new(x, top.bottom() - 9.0), Pos2::new(x, top.bottom())], Stroke::new(1.2, tick));
            painter.text(Pos2::new(x + 3.0, top.top() + 1.5), Align2::LEFT_TOP, format!("{}", (i as f32 * step) as i64), font.clone(), numbers);
            for s in 1..10 {
                let xs = x + s as f32 * step * px_per_unit / 10.0;
                let h = if s == 5 { 6.0 } else { 3.5 };
                painter.line_segment([Pos2::new(xs, top.bottom() - h), Pos2::new(xs, top.bottom())], Stroke::new(1.0, tick.gamma_multiply(if s == 5 { 0.9 } else { 0.75 })));
            }
        }
        let (y_start, y_end) = (((left.top() - origin.y) / px_per_unit / step).floor() as i64, ((left.bottom() - origin.y) / px_per_unit / step).ceil() as i64);
        for i in y_start..=y_end {
            let y = origin.y + i as f32 * step * px_per_unit;
            painter.line_segment([Pos2::new(left.right() - 9.0, y), Pos2::new(left.right(), y)], Stroke::new(1.2, tick));
            let label = format!("{}", (i as f32 * step) as i64);
            for (j, ch) in label.chars().enumerate() {
                painter.text(Pos2::new(left.left() + 3.5, y + 2.0 + j as f32 * 9.5), Align2::LEFT_TOP, ch.to_string(), font.clone(), numbers);
            }
            for s in 1..10 {
                let ys = y + s as f32 * step * px_per_unit / 10.0;
                let h = if s == 5 { 6.0 } else { 3.5 };
                painter.line_segment([Pos2::new(left.right() - h, ys), Pos2::new(left.right(), ys)], Stroke::new(1.0, tick.gamma_multiply(if s == 5 { 0.9 } else { 0.75 })));
            }
        }
        // Where the pointer is.
        if let Some(hp) = ui.ctx().input(|i| i.pointer.hover_pos()).filter(|p| view.contains(*p)) {
            painter.line_segment([Pos2::new(hp.x, top.top()), Pos2::new(hp.x, top.bottom())], Stroke::new(1.0, pal.accent));
            painter.line_segment([Pos2::new(left.left(), hp.y), Pos2::new(left.right(), hp.y)], Stroke::new(1.0, pal.accent));
        }
        // The rulers' zero point: dragged out of the corner to anywhere on the page or the
        // pasteboard, snapping to objects, guides, margins and the bleed; a double click puts it
        // back in the page's corner. With ⌥ (or from the corner's menu), on every page.
        let rc = ui.interact(corner, ui.id().with("ruler-corner"), Sense::click_and_drag());
        let cc = corner.center();
        let ccol = if rc.hovered() || rc.dragged() { pal.ink } else { pal.muted };
        painter.line_segment([Pos2::new(cc.x - 6.0, cc.y), Pos2::new(cc.x + 6.0, cc.y)], Stroke::new(1.0, ccol));
        painter.line_segment([Pos2::new(cc.x, cc.y - 6.0), Pos2::new(cc.x, cc.y + 6.0)], Stroke::new(1.0, ccol));
        painter.circle_stroke(cc, 3.5, Stroke::new(1.0, ccol));
        let alt = ui.input(|i| i.modifiers.alt);
        let mut zero_act: Option<(Option<Point>, bool)> = None;
        if rc.double_clicked() {
            zero_act = Some((None, alt));
        }
        if rc.dragged() {
            if let Some(hp) = rc.interact_pointer_pos() {
                let tab = &self.docs[self.active];
                let b = screen_to_board(tab, view, hp);
                let o = tab.origins()[page];
                let (p, lines) = crate::tools::snap_point(tab, page, Point::new(b.x - o.x, b.y - o.y), 6.0 / tab.zoom, &[]);
                self.zero_drag = Some(p);
                let a = page_to_screen(tab, view, page, p);
                let vp = ui.painter_at(view);
                for (s, e) in [(Pos2::new(a.x, view.top()), Pos2::new(a.x, view.bottom())), (Pos2::new(view.left(), a.y), Pos2::new(view.right(), a.y))] {
                    vp.line_segment([s, e], Stroke::new(1.0, pal.accent));
                }
                vp.circle_stroke(a, 5.0, Stroke::new(1.5, pal.accent));
                self.snap_lines = lines;
            }
        }
        if rc.drag_stopped() {
            if let Some(p) = self.zero_drag.take() {
                self.snap_lines.clear();
                if rc.interact_pointer_pos().map(|q| view.contains(q)).unwrap_or(false) {
                    zero_act = Some((Some(p), alt));
                }
            }
        }
        let here = self.docs[self.active].pages().get(page).and_then(|p| p.origin).map(|(x, y)| Point::new(x, y));
        let rc = rc.tip(crate::keys::os("Punto cero de las reglas: arrástralo a cualquier sitio del Lienzo (se ajusta a objetos, guías, márgenes y sangrado). Doble clic lo devuelve a la esquina. Con ⌥, en todos los Lienzos."));
        rc.context_menu(|ui| {
            if ui.button("Devolver el punto cero a la esquina").clicked() {
                zero_act = Some((None, false));
                ui.close();
            }
            if ui.button("Devolverlo en todos los Lienzos").clicked() {
                zero_act = Some((None, true));
                ui.close();
            }
            if ui.add_enabled(here.is_some(), egui::Button::new("Usar este punto cero en todos los Lienzos")).clicked() {
                zero_act = Some((here, true));
                ui.close();
            }
        });
        if let Some((p, all)) = zero_act {
            let label = match (p.is_some(), all) {
                (true, false) => "Punto cero",
                (true, true) => "Punto cero en todos los Lienzos",
                (false, false) => "Restablecer el punto cero",
                (false, true) => "Restablecer el punto cero en todos los Lienzos",
            };
            self.edit(label, |t| {
                let cur = t.page;
                for (i, pg) in t.pages_mut().iter_mut().enumerate() {
                    if all || i == cur {
                        pg.origin = p.map(|p| (p.x, p.y));
                    }
                }
            });
        }
        // Dragging a guide out of a ruler (it snaps like the zero point).
        let rt = ui.interact(top, ui.id().with("ruler-top"), Sense::drag());
        let rl = ui.interact(left, ui.id().with("ruler-left"), Sense::drag());
        for (resp, vertical) in [(rt, false), (rl, true)] {
            if resp.drag_started() {
                self.guide_drag = Some((vertical, 0.0));
            }
            if let (Some((v, _)), true) = (self.guide_drag, resp.dragged()) {
                if v == vertical {
                    if let Some(hp) = resp.interact_pointer_pos() {
                        let tab = &self.docs[self.active];
                        let b = screen_to_board(tab, view, hp);
                        let o = tab.origins()[page];
                        let raw = Point::new(b.x - o.x, b.y - o.y);
                        let (sp, _) = crate::tools::snap_point(tab, page, raw, 6.0 / tab.zoom, &[]);
                        let pos = if vertical { sp.x } else { sp.y };
                        self.guide_drag = Some((vertical, pos));
                        let a = page_to_screen(tab, view, page, if vertical { Point::new(pos, 0.0) } else { Point::new(0.0, pos) });
                        let p = ui.painter_at(view);
                        if vertical {
                            p.line_segment([Pos2::new(a.x, view.top()), Pos2::new(a.x, view.bottom())], Stroke::new(1.0, Color32::from_rgb(0x00, 0xB4, 0xE6)));
                        } else {
                            p.line_segment([Pos2::new(view.left(), a.y), Pos2::new(view.right(), a.y)], Stroke::new(1.0, Color32::from_rgb(0x00, 0xB4, 0xE6)));
                        }
                    }
                }
            }
            if resp.drag_stopped() {
                if let Some((v, pos)) = self.guide_drag.take() {
                    let inside = resp.interact_pointer_pos().map(|p| view.contains(p)).unwrap_or(false);
                    if inside {
                        // On every page with ⌥, or when the page options say so; its centre point
                        // where it was let go.
                        let all = ui.input(|i| i.modifiers.alt) || self.docs[self.active].doc.look.guides_all;
                        let at = resp.interact_pointer_pos().map(|hp| {
                            let tab = &self.docs[self.active];
                            let b = screen_to_board(tab, view, hp);
                            let o = tab.origins()[page];
                            if v { b.y - o.y } else { b.x - o.x }
                        });
                        self.edit(if all { "Nueva guía en todos los Lienzos" } else { "Nueva guía" }, |tab| {
                            let cur = tab.page;
                            for (i, p) in tab.pages_mut().iter_mut().enumerate() {
                                if all || i == cur {
                                    p.guides.push(Guide { at: at.unwrap_or(0.0), ..Guide::new(v, pos) });
                                }
                            }
                        });
                    }
                }
            }
        }
    }
}
