//! The Trace mode in the window: which picture is traced (the one clicked or chosen, else the
//! largest on the page), the trace made in the background whenever an option changes (the newest
//! wins), the preview over the picture — before and after with a divider to drag (Pixelmator's
//! and Vectorize's comparison), the trace alone, or its curves over the picture (TraceDraw's
//! wireframe) — the tool's cards with every option, the Colours list (edit a colour, merge the
//! ticked ones), and «Vectorizar», which places the curves in the document above the picture.

use crate::app::{App, DocTab, Persona};
use crate::model::*;
use crate::trace::{Background, PaletteFix, Preset, TFill, TraceColors, TraceKind, Traced};
use eframe::egui::{self, Align2, Color32, CornerRadius, FontId, Pos2, Rect, RichText, Shape, Stroke, Vec2};
use kurbo::{Affine, Point};
use std::hash::{Hash, Hasher};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};

/// How the preview shows the trace.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TraceView {
    /// The picture on the left of the divider, the trace on its right.
    Split,
    /// The trace alone.
    Result,
    /// The trace's curves over the picture.
    Curves,
}

type Outcome = Option<(Traced, Option<tiny_skia::Pixmap>)>;

struct Running {
    rx: mpsc::Receiver<Outcome>,
    key: u64,
    cancel: Arc<AtomicBool>,
}

/// What the Trace mode keeps between frames.
pub struct TraceState {
    /// The picture traced (a pixel object of the document in front).
    pub source: Option<u64>,
    source_doc: usize,
    /// A picture just vectorized: not picked again by itself.
    skip: Option<u64>,
    pub view: TraceView,
    /// Where the divider is, across the picture (0..1).
    pub split: f32,
    /// How much of the picture shows under the curves (0..1).
    pub overlay: f32,
    /// The next click on the picture takes the background's colour.
    pub picking: bool,
    pub fix: Option<PaletteFix>,
    pub ticked: Vec<bool>,
    pub hide_source: bool,
    pub result: Option<Arc<Traced>>,
    result_key: u64,
    result_source: u64,
    tex: Option<egui::TextureHandle>,
    lines: Arc<Vec<Vec<Point>>>,
    running: Option<Running>,
    changed_at: Option<f64>,
    apply_when_ready: bool,
    dragging_split: bool,
    saved_at: f64,
    started_at: f64,
    /// What the current picture and options make (a result must match it).
    key: u64,
}

impl TraceState {
    /// A trace is being made (or wanted and not started yet).
    pub fn busy(&self) -> bool {
        self.running.is_some() || (self.source.is_some() && self.result_key != self.key) || self.apply_when_ready
    }
}

impl Default for TraceState {
    fn default() -> Self {
        TraceState {
            source: None,
            source_doc: 0,
            skip: None,
            view: TraceView::Split,
            split: 0.5,
            overlay: 0.35,
            picking: false,
            fix: None,
            ticked: vec![],
            hide_source: true,
            result: None,
            result_key: 0,
            result_source: 0,
            tex: None,
            lines: Arc::new(vec![]),
            running: None,
            changed_at: None,
            apply_when_ready: false,
            dragging_split: false,
            saved_at: 0.0,
            started_at: 0.0,
            key: 0,
        }
    }
}

fn rgb8(c: Rgba) -> [u8; 3] {
    [(c.r.clamp(0.0, 1.0) * 255.0).round() as u8, (c.g.clamp(0.0, 1.0) * 255.0).round() as u8, (c.b.clamp(0.0, 1.0) * 255.0).round() as u8]
}

fn rgba_of(c: [u8; 3]) -> Rgba {
    Rgba::rgb(c[0], c[1], c[2])
}

fn hex(c: [u8; 3]) -> String {
    format!("#{:02X}{:02X}{:02X}", c[0], c[1], c[2])
}

/// 12345 → «12.345».
fn thousands(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push('.');
        }
        out.push(ch);
    }
    out
}

/// The picture object a node is, or holds (a picture in a frame).
fn picture_of(n: &Node) -> Option<u64> {
    match &n.kind {
        Kind::Pixel(_) => Some(n.id),
        Kind::Shape(_) => n.children.iter().rev().find(|c| c.visible && matches!(c.kind, Kind::Pixel(_))).map(|c| c.id),
        _ => None,
    }
}

/// The picture to trace when none was clicked: the selected one, else the largest on the page.
fn pick_source(tab: &DocTab, skip: Option<u64>) -> Option<u64> {
    if let Some(id) = tab.selected().iter().find_map(|n| picture_of(n)) {
        return Some(id);
    }
    let page = tab.pages().get(tab.page)?;
    let mut best: Option<(f64, u64)> = None;
    for l in page.layers.iter().filter(|l| l.visible) {
        l.walk(&mut |n| {
            if let Kind::Pixel(p) = &n.kind {
                if n.visible && Some(n.id) != skip {
                    let area = p.raster.w() as f64 * p.raster.h() as f64 * p.xf.a().determinant().abs();
                    if best.map(|b| area > b.0).unwrap_or(true) {
                        best = Some((area, n.id));
                    }
                }
            }
        });
    }
    best.map(|b| b.1)
}

/// The topmost picture under a page point.
fn picture_at(page: &Page, pt: Point) -> Option<u64> {
    let mut found = None;
    for l in page.layers.iter().filter(|l| l.visible) {
        l.walk(&mut |n| {
            if let Kind::Pixel(p) = &n.kind {
                if n.visible {
                    let q = p.xf.a().inverse() * pt;
                    if q.x >= 0.0 && q.y >= 0.0 && q.x < p.raster.w() as f64 && q.y < p.raster.h() as f64 {
                        found = Some(n.id);
                    }
                }
            }
        });
    }
    found
}

/// A number that changes with the picture (its pixels sampled) and every option of the trace.
fn job_key(id: u64, raster: &Raster, opts: &crate::trace::TraceOpts, fix: &Option<PaletteFix>, swatches: &[[u8; 3]]) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    id.hash(&mut h);
    (Arc::as_ptr(&raster.0) as usize).hash(&mut h);
    (raster.w(), raster.h()).hash(&mut h);
    let d = raster.0.data();
    let step = ((d.len() / 4096).max(4)) & !3;
    for i in (0..d.len()).step_by(step.max(4)) {
        d[i..(i + 4).min(d.len())].hash(&mut h);
    }
    opts.key().hash(&mut h);
    serde_json::to_string(fix).unwrap_or_default().hash(&mut h);
    if opts.swatches {
        swatches.hash(&mut h);
    }
    h.finish()
}

/// A textured quad (the preview drawn over the picture, any rotation or slant).
fn quad_mesh(tex: egui::TextureId, corners: [Pos2; 4], uv: [Pos2; 4], tint: Color32) -> egui::Mesh {
    let mut m = egui::Mesh::with_texture(tex);
    for i in 0..4 {
        m.vertices.push(egui::epaint::Vertex { pos: corners[i], uv: uv[i], color: tint });
    }
    m.add_triangle(0, 1, 2);
    m.add_triangle(0, 2, 3);
    m
}

fn pos(p: Point) -> Pos2 {
    Pos2::new(p.x as f32, p.y as f32)
}

fn dist_to_segment(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let ab = b - a;
    let t = if ab.length_sq() > 0.0 { ((p - a).dot(ab) / ab.length_sq()).clamp(0.0, 1.0) } else { 0.0 };
    (a + ab * t - p).length()
}

impl App {
    /// The picture traced, as drawn on screen: its pixels → the screen, its width and height.
    fn trace_geometry(&self, view: Rect) -> Option<(Affine, f64, f64, u64)> {
        let id = self.trace.source?;
        if self.trace.source_doc != self.active {
            return None;
        }
        let tab = self.tab()?;
        let at = tab.doc.find(id)?;
        if at.master != tab.masters_view {
            return None;
        }
        let Kind::Pixel(p) = &tab.doc.get(id)?.kind else { return None };
        let m = crate::canvas::xf_to_screen(tab, view, at.page) * p.xf.a();
        Some((m, p.raster.w() as f64, p.raster.h() as f64, id))
    }

    /// Each frame in Trace: which picture, the background trace (started a moment after the
    /// options settle, the newest replacing the one running) and the finished one installed.
    pub fn trace_step(&mut self, ctx: &egui::Context) {
        if self.persona != Persona::Trace {
            if let Some(r) = self.trace.running.take() {
                r.cancel.store(true, Ordering::Relaxed);
            }
            self.trace.picking = false;
            return;
        }
        let now = ctx.input(|i| i.time);
        let active = self.active;
        let skip = self.trace.skip;
        let found = self.tab().and_then(|tab| {
            let valid = self.trace.source.filter(|id| self.trace.source_doc == active && tab.doc.get(*id).is_some_and(|n| n.visible && matches!(n.kind, Kind::Pixel(_))));
            // The picture chosen (or just placed) is the one traced; else the one being traced,
            // else the largest on the page.
            let chosen = tab.selected().iter().find_map(|n| picture_of(n)).filter(|id| Some(*id) != skip);
            let id = chosen.or(valid).or_else(|| pick_source(tab, skip))?;
            let Some(Node { kind: Kind::Pixel(pd), .. }) = tab.doc.get(id) else { return None };
            let scale = pd.xf.a().determinant().abs().sqrt();
            let px_per_pt = if scale > 1e-9 { 1.0 / scale } else { 1.0 };
            let swatches: Vec<[u8; 3]> = tab.doc.swatches.iter().map(|s| rgb8(s.color)).collect();
            Some((id, pd.raster.clone(), px_per_pt, swatches))
        });
        let Some((id, raster, px_per_pt, swatches)) = found else {
            self.trace.source = None;
            return;
        };
        if self.trace.source != Some(id) || self.trace.source_doc != active {
            self.trace.source = Some(id);
            self.trace.source_doc = active;
            self.trace.fix = None;
            self.trace.ticked.clear();
            self.trace.split = 0.5;
            self.trace.picking = false;
        }
        let opts = self.settings.trace.clone();
        let key = job_key(id, &raster, &opts, &self.trace.fix, &swatches);
        self.trace.key = key;
        // A trace that finished.
        if let Some(run) = &self.trace.running {
            match run.rx.try_recv() {
                Ok(out) => {
                    let k = run.key;
                    self.trace.running = None;
                    if std::env::var_os("PRESSCRAFT_DEBUG").is_some() {
                        eprintln!("trace: {} trazados en {:.2} s", out.as_ref().map(|o| o.0.shapes.len()).unwrap_or(0), now - self.trace.started_at);
                    }
                    if let Some((traced, preview)) = out {
                        if k == key {
                            self.trace_install(ctx, id, k, traced, preview);
                        }
                    }
                }
                Err(mpsc::TryRecvError::Empty) => {}
                Err(mpsc::TryRecvError::Disconnected) => self.trace.running = None,
            }
        }
        let fresh = self.trace.result.is_some() && self.trace.result_key == key;
        let busy = self.trace.running.as_ref().is_some_and(|r| r.key == key);
        if !fresh && !busy {
            let since = *self.trace.changed_at.get_or_insert(now);
            // While a slider moves, the trace starts again once it rests a moment.
            if now - since >= 0.12 || self.trace.result_source != id || self.trace.result.is_none() {
                if let Some(r) = self.trace.running.take() {
                    r.cancel.store(true, Ordering::Relaxed);
                }
                let cancel = Arc::new(AtomicBool::new(false));
                let (tx, rx) = mpsc::channel();
                let job = crate::trace::Job { pic: raster.0.clone(), opts, fix: self.trace.fix.clone(), swatches, px_per_pt };
                let flag = cancel.clone();
                let spawned = std::thread::Builder::new().name("trace".into()).spawn(move || {
                    let out = crate::trace::run(&job, &flag);
                    let _ = tx.send(out);
                });
                if spawned.is_ok() {
                    self.trace.running = Some(Running { rx, key, cancel });
                    self.trace.started_at = now;
                }
                self.trace.changed_at = None;
            } else {
                ctx.request_repaint_after(std::time::Duration::from_millis(40));
            }
        }
        if self.trace.running.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(60));
        }
        if self.trace.apply_when_ready && fresh {
            self.trace_apply(now);
        }
    }

    fn trace_install(&mut self, ctx: &egui::Context, id: u64, key: u64, traced: Traced, preview: Option<tiny_skia::Pixmap>) {
        if let Some(pm) = preview {
            let img = egui::ColorImage::from_rgba_premultiplied([pm.width() as usize, pm.height() as usize], pm.data());
            match &mut self.trace.tex {
                Some(t) => t.set(img, egui::TextureOptions::LINEAR),
                None => self.trace.tex = Some(ctx.load_texture("trace-preview", img, egui::TextureOptions::LINEAR)),
            }
        }
        // The curves for «Curvas», flattened once (up to a budget of points).
        let mut lines: Vec<Vec<Point>> = vec![];
        let mut budget: isize = 400_000;
        for s in &traced.shapes {
            if budget <= 0 {
                break;
            }
            let mut cur: Vec<Point> = vec![];
            kurbo::flatten(s.path.elements().iter().cloned(), 0.35, |el| match el {
                kurbo::PathEl::MoveTo(p) => {
                    if cur.len() > 1 {
                        budget -= cur.len() as isize;
                        lines.push(std::mem::take(&mut cur));
                    }
                    cur.clear();
                    cur.push(p);
                }
                kurbo::PathEl::LineTo(p) => cur.push(p),
                kurbo::PathEl::ClosePath => {
                    if let Some(f) = cur.first().copied() {
                        cur.push(f);
                    }
                    if cur.len() > 1 {
                        budget -= cur.len() as isize;
                        lines.push(std::mem::take(&mut cur));
                    }
                    cur.clear();
                }
                _ => {}
            });
            if cur.len() > 1 {
                budget -= cur.len() as isize;
                lines.push(cur);
            }
        }
        self.trace.lines = Arc::new(lines);
        if self.trace.ticked.len() != traced.palette.len() {
            self.trace.ticked = vec![false; traced.palette.len()];
        }
        self.trace.result = Some(Arc::new(traced));
        self.trace.result_key = key;
        self.trace.result_source = id;
    }

    /// The divider of the before-and-after view: hovered, it shows the resize pointer; dragged,
    /// it moves. True while it has the pointer (the canvas then does nothing else).
    pub fn trace_divider(&mut self, ui: &egui::Ui, resp: &egui::Response) -> bool {
        if self.persona != Persona::Trace || self.trace.view != TraceView::Split || self.trace.result.is_none() || self.space_down {
            self.trace.dragging_split = false;
            return false;
        }
        let Some((m, w, h, id)) = self.trace_geometry(self.canvas_rect) else { return false };
        if self.trace.result_source != id {
            return false;
        }
        let ctx = ui.ctx();
        let x = self.trace.split as f64 * w;
        let (a, b) = (pos(m * Point::new(x, 0.0)), pos(m * Point::new(x, h)));
        let near = |p: Pos2| dist_to_segment(p, a, b) < 8.0;
        if self.trace.dragging_split {
            if let Some(p) = ctx.input(|i| i.pointer.interact_pos()) {
                let q = m.inverse() * Point::new(p.x as f64, p.y as f64);
                self.trace.split = (q.x / w).clamp(0.0, 1.0) as f32;
            }
            ctx.set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
            if !ctx.input(|i| i.pointer.primary_down()) || resp.drag_stopped() {
                self.trace.dragging_split = false;
            }
            return true;
        }
        let hover = resp.hover_pos();
        if hover.is_some_and(near) && !self.trace.picking {
            ctx.set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
            if resp.drag_started_by(egui::PointerButton::Primary) || ctx.input(|i| i.pointer.primary_pressed()) {
                if ctx.input(|i| i.pointer.press_origin()).is_some_and(near) {
                    self.trace.dragging_split = true;
                    return true;
                }
            }
            // Over the divider the canvas still zooms and scrolls, but doesn't pick.
            return resp.clicked();
        }
        false
    }

    /// A press with the Trace tool: the background's colour while picking, else the picture
    /// under the pointer becomes the one traced (and selected).
    pub fn trace_press(&mut self, page: usize, pt: Point, _pos: Pos2) {
        if self.trace.picking {
            let picked = self.trace.source.and_then(|id| {
                let tab = self.tab()?;
                let Kind::Pixel(p) = &tab.doc.get(id)?.kind else { return None };
                let q = p.xf.a().inverse() * pt;
                if q.x < 0.0 || q.y < 0.0 || q.x >= p.raster.w() as f64 || q.y >= p.raster.h() as f64 {
                    return None;
                }
                let c = p.raster.0.pixel(q.x as u32, q.y as u32)?.demultiply();
                Some([c.red(), c.green(), c.blue()])
            });
            if let Some(c) = picked {
                let o = &mut self.settings.trace;
                o.bg_color = Some(c);
                if o.background == Background::Keep {
                    o.background = Background::Edge;
                }
                o.preset = Preset::Custom;
                self.settings.save();
            }
            self.trace.picking = false;
            return;
        }
        let Some(tab) = self.tab_mut() else { return };
        let hit = tab.pages().get(page).and_then(|pg| picture_at(pg, pt));
        if let Some(id) = hit {
            tab.sel = vec![id];
            tab.page = page;
            let active = self.active;
            self.trace.source = Some(id);
            self.trace.source_doc = active;
            self.trace.skip = None;
        }
    }

    /// The trace over its picture.
    pub fn trace_overlay(&self, ui: &egui::Ui, painter: &egui::Painter, view: Rect) {
        if self.persona != Persona::Trace || self.hide_ui {
            return;
        }
        let pal = self.pal;
        let Some((m, w, h, id)) = self.trace_geometry(view) else { return };
        let corner = |x: f64, y: f64| pos(m * Point::new(x, y));
        let quad = [corner(0.0, 0.0), corner(w, 0.0), corner(w, h), corner(0.0, h)];
        let ready = self.trace.result.as_ref().filter(|_| self.trace.result_source == id);
        if let (Some(res), Some(tex)) = (ready, &self.trace.tex) {
            match self.trace.view {
                TraceView::Split => {
                    let s = self.trace.split.clamp(0.0, 1.0);
                    let x = s as f64 * w;
                    let c = [corner(x, 0.0), corner(w, 0.0), corner(w, h), corner(x, h)];
                    let uv = [Pos2::new(s, 0.0), Pos2::new(1.0, 0.0), Pos2::new(1.0, 1.0), Pos2::new(s, 1.0)];
                    // The trace on a white sheet (what is left out shows as paper).
                    let mut paper = egui::Mesh::default();
                    for p in c {
                        paper.colored_vertex(p, Color32::WHITE);
                    }
                    paper.add_triangle(0, 1, 2);
                    paper.add_triangle(0, 2, 3);
                    painter.add(Shape::mesh(paper));
                    painter.add(Shape::mesh(quad_mesh(tex.id(), c, uv, Color32::WHITE)));
                    // The divider, with a knob in the middle.
                    let (a, b) = (corner(x, 0.0), corner(x, h));
                    painter.line_segment([a, b], Stroke::new(3.0, Color32::from_black_alpha(90)));
                    painter.line_segment([a, b], Stroke::new(1.5, Color32::WHITE));
                    let mid = a + (b - a) * 0.5;
                    painter.circle_filled(mid, 13.0, Color32::from_black_alpha(70));
                    painter.circle_filled(mid, 12.0, Color32::WHITE);
                    let ink = Color32::from_gray(40);
                    for dir in [-1.0f32, 1.0] {
                        let tip = mid + Vec2::new(dir * 7.0, 0.0);
                        let back = mid + Vec2::new(dir * 3.0, 0.0);
                        painter.line_segment([tip, back + Vec2::new(0.0, -4.0)], Stroke::new(1.6, ink));
                        painter.line_segment([tip, back + Vec2::new(0.0, 4.0)], Stroke::new(1.6, ink));
                    }
                    // Labels on each side, near the top.
                    let top = corner(x, 0.0) + Vec2::new(0.0, 14.0);
                    let label = |text: &str, at: Pos2, align: Align2| {
                        let g = painter.layout_no_wrap(text.to_string(), FontId::proportional(11.0), Color32::WHITE);
                        let r = align.anchor_size(at, g.size()).expand2(Vec2::new(7.0, 3.0));
                        painter.rect_filled(r, CornerRadius::same(8), Color32::from_black_alpha(150));
                        painter.galley(r.min + Vec2::new(7.0, 3.0), g, Color32::WHITE);
                    };
                    if s > 0.12 {
                        label("Original", top + Vec2::new(-12.0, 0.0), Align2::RIGHT_TOP);
                    }
                    if s < 0.88 {
                        label("Trazado", top + Vec2::new(12.0, 0.0), Align2::LEFT_TOP);
                    }
                }
                TraceView::Result => {
                    let mut paper = egui::Mesh::default();
                    for p in quad {
                        paper.colored_vertex(p, Color32::WHITE);
                    }
                    paper.add_triangle(0, 1, 2);
                    paper.add_triangle(0, 2, 3);
                    painter.add(Shape::mesh(paper));
                    let uv = [Pos2::new(0.0, 0.0), Pos2::new(1.0, 0.0), Pos2::new(1.0, 1.0), Pos2::new(0.0, 1.0)];
                    painter.add(Shape::mesh(quad_mesh(tex.id(), quad, uv, Color32::WHITE)));
                }
                TraceView::Curves => {
                    // The picture dimmed, then every curve in a thin line.
                    let dim = ((1.0 - self.trace.overlay.clamp(0.0, 1.0)) * 255.0) as u8;
                    let mut veil = egui::Mesh::default();
                    for p in quad {
                        veil.colored_vertex(p, Color32::from_rgba_unmultiplied(255, 255, 255, dim));
                    }
                    veil.add_triangle(0, 1, 2);
                    veil.add_triangle(0, 2, 3);
                    painter.add(Shape::mesh(veil));
                    let to_screen = m * Affine::scale(w / res.w.max(1) as f64);
                    let stroke = Stroke::new(1.0, Color32::from_rgb(0x1E, 0x7B, 0xFF));
                    for l in self.trace.lines.iter() {
                        let pts: Vec<Pos2> = l.iter().map(|p| pos(to_screen * *p)).collect();
                        painter.add(Shape::line(pts, stroke));
                    }
                }
            }
        }
        // The picture's edge, in the accent colour.
        let mut edge = quad.to_vec();
        edge.push(quad[0]);
        painter.add(Shape::line(edge, Stroke::new(1.0, pal.accent)));
        // Working: a small badge at the picture's corner.
        if self.trace.running.is_some() {
            let at = quad[0] + Vec2::new(10.0, 10.0);
            let g = painter.layout_no_wrap("Trazando…".to_string(), FontId::proportional(11.5), Color32::WHITE);
            let r = Rect::from_min_size(at, Vec2::new(g.size().x + 34.0, 22.0));
            painter.rect_filled(r, CornerRadius::same(11), Color32::from_black_alpha(170));
            let c = Pos2::new(r.left() + 13.0, r.center().y);
            let t = ui.ctx().input(|i| i.time) as f32 * 6.0;
            let pts: Vec<Pos2> = (0..=16).map(|k| {
                let a = t + k as f32 / 16.0 * 4.5;
                c + Vec2::new(a.cos(), a.sin()) * 5.5
            }).collect();
            painter.add(Shape::line(pts, Stroke::new(1.8, Color32::WHITE)));
            painter.galley(Pos2::new(r.left() + 25.0, r.center().y - g.size().y / 2.0), g, Color32::WHITE);
        }
    }

    /// «Vectorizar»: the trace's curves in the document, grouped above the picture (by colour
    /// when asked), the picture hidden when asked, the group selected. Waits for the trace when
    /// it is still being made.
    pub fn trace_apply(&mut self, now: f64) {
        let fresh = self.trace.result.is_some() && self.trace.result_key == self.trace.key;
        if !fresh {
            self.trace.apply_when_ready = true;
            return;
        }
        self.trace.apply_when_ready = false;
        let (Some(res), Some(id)) = (self.trace.result.clone(), self.trace.source) else { return };
        if res.shapes.is_empty() {
            self.notify("Con estos ajustes no queda nada que vectorizar: prueba con más detalle o sin quitar el fondo.", now);
            return;
        }
        let hide = self.trace.hide_source;
        let lines = self.settings.trace.kind == TraceKind::Centerline;
        let mut placed = None;
        self.edit("Vectorizar", |t| {
            let Some((xf, rw, name)) = t.doc.get(id).and_then(|n| if let Kind::Pixel(p) = &n.kind { Some((p.xf.a(), p.raster.w(), n.name.clone())) } else { None }) else { return };
            let a = xf * Affine::scale(rw as f64 / res.w.max(1) as f64);
            let make = |t: &mut DocTab, s: &crate::trace::TShape| -> Node {
                let mut p = s.path.clone();
                p.apply_affine(a);
                let fill = match &s.fill {
                    None => Paint::None,
                    Some(TFill::Solid(c)) => Paint::Solid(*c),
                    Some(TFill::Linear { a: pa, b: pb, c0, c1 }) => {
                        let bb = kurbo::Shape::bounding_box(&p);
                        let (pa, pb) = (a * *pa, a * *pb);
                        let norm = |q: Point| [(q.x - bb.x0) / bb.width().max(1e-9), (q.y - bb.y0) / bb.height().max(1e-9)];
                        Paint::Linear(Gradient { mids: vec![], stops: vec![(0.0, *c0), (1.0, *c1)], start: norm(pa), end: norm(pb) })
                    }
                    // A gradient found in the picture: the same in the document, linear or radial,
                    // with all its colours (its ends in the path's own box).
                    Some(TFill::Gradient { radial, a: pa, b: pb, stops }) => {
                        let bb = kurbo::Shape::bounding_box(&p);
                        let (pa, pb) = (a * *pa, a * *pb);
                        let norm = |q: Point| [(q.x - bb.x0) / bb.width().max(1e-9), (q.y - bb.y0) / bb.height().max(1e-9)];
                        let g = Gradient { mids: vec![], stops: stops.clone(), start: norm(pa), end: norm(pb) };
                        if *radial {
                            Paint::Radial(g)
                        } else {
                            Paint::Linear(g)
                        }
                    }
                };
                let stroke = match s.stroke {
                    Some((c, w)) => StrokeStyle { paint: Paint::Solid(c), width: w, cap: Cap::Round, join: Join::Round, ..StrokeStyle::default() },
                    None => StrokeStyle::default(),
                };
                let colour = res.palette.get(s.color).map(|e| e.color).unwrap_or([0, 0, 0]);
                let label = if lines { "Línea".to_string() } else { format!("Trazado {}", hex(colour)) };
                Node::new(t.doc.new_id(), &label, Kind::Shape(ShapeData { geom: Geom::Path(VPath::from_bez(&p)), fill, stroke, xf: Xf::default(), frame: false }))
            };
            let gid = t.doc.new_id();
            let mut group = Node::new(gid, &format!("Vectorizado · {name}"), Kind::Group);
            group.expanded = false;
            if res.groups.is_empty() {
                for s in &res.shapes {
                    let n = make(t, s);
                    group.children.push(n);
                }
            } else {
                for (c, range) in &res.groups {
                    let colour = res.palette.get(*c).map(|e| e.color).unwrap_or([0, 0, 0]);
                    let mut sub = Node::new(t.doc.new_id(), &format!("Color {}", hex(colour)), Kind::Group);
                    sub.expanded = false;
                    for s in &res.shapes[range.clone()] {
                        let n = make(t, s);
                        sub.children.push(n);
                    }
                    group.children.push(sub);
                }
            }
            let page = t.doc.find(id).map(|p| p.page).unwrap_or(t.page);
            if !insert_above(&mut t.doc, id, group.clone()) {
                t.insert(page, group);
            }
            if hide {
                if let Some(n) = t.doc.get_mut(id) {
                    n.visible = false;
                }
            }
            t.sel = vec![gid];
            placed = Some(gid);
        });
        if placed.is_some() {
            self.trace.skip = Some(id);
            self.trace.source = None;
            self.settings.save();
            self.notify(format!("Vectorizado: {} trazados con {} nodos, agrupados sobre la imagen. Edítalos en Draw.", thousands(res.shapes.len()), thousands(res.nodes)), now);
        }
    }

    /// The Trace tool's cards: the picture, the trace, its settings, background and objects,
    /// the preview, the colours, and «Vectorizar».
    pub fn trace_options(&mut self, ui: &mut egui::Ui) {
        use crate::theme::{fold_section, pslider, section, segmented};
        let pal = self.pal;
        let now = ui.input(|i| i.time);
        let mut o = self.settings.trace.clone();
        let before = o.clone();
        let source = self.trace.source.and_then(|id| self.tab()?.doc.get(id)).and_then(|n| if let Kind::Pixel(p) = &n.kind { Some((n.name.clone(), p.raster.w(), p.raster.h())) } else { None });
        let mut place = false;
        let w = ui.available_width();
        section(ui, &pal, "Imagen", None, |ui| match &source {
            None => {
                ui.label(RichText::new("Haz clic en una imagen del documento, o coloca una para vectorizarla.").size(11.0).color(pal.muted));
                if ui.button("Colocar imagen…").clicked() {
                    place = true;
                }
            }
            Some((name, pw, ph)) => {
                ui.label(RichText::new(name).size(12.0).color(pal.ink));
                let work = self.trace.result.as_ref().filter(|r| r.w != *pw).map(|r| format!(" · se traza a {} × {} px", r.w, r.h)).unwrap_or_default();
                ui.label(RichText::new(format!("{pw} × {ph} px{work}")).size(11.0).color(pal.muted));
                if (*pw).max(*ph) < 1000 {
                    ui.checkbox(&mut o.enlarge, "Ampliar antes de trazar (bordes más limpios)");
                }
            }
        });
        section(ui, &pal, "Trazado", None, |ui| {
            ui.horizontal(|ui| {
                ui.label("Tipo de imagen");
                let mut preset = o.preset;
                crate::theme::combo("trace-preset").width((ui.available_width() - 4.0).max(100.0)).selected_text(preset.name()).show_ui(ui, |ui| {
                    for p in Preset::ALL {
                        ui.selectable_value(&mut preset, p, p.name()).on_hover_text(p.hint());
                    }
                });
                if preset != o.preset {
                    o.apply_preset(preset);
                }
            });
            ui.label(RichText::new(o.preset.hint()).size(11.0).color(pal.muted));
            ui.add_space(2.0);
            segmented(ui, &pal, &mut o.kind, &[(TraceKind::Outline, "Contorno"), (TraceKind::Centerline, "Línea central")], w);
            if o.kind == TraceKind::Outline {
                segmented(ui, &pal, &mut o.mode, &[(TraceColors::Color, "Color"), (TraceColors::Gray, "Grises"), (TraceColors::Mono, "Blanco y negro")], w);
            }
            if o.kind == TraceKind::Centerline || o.mode == TraceColors::Mono {
                ui.checkbox(&mut o.auto_threshold, "Umbral automático");
                if !o.auto_threshold {
                    let mut t = o.threshold as f32;
                    if pslider(ui, "Umbral", &mut t, 1.0..=254.0, "", 0, false).changed() {
                        o.threshold = t.round() as u8;
                    }
                }
            } else {
                let mut k = o.colors as f32;
                if pslider(ui, if o.mode == TraceColors::Gray { "Niveles de gris" } else { "Colores" }, &mut k, 2.0..=256.0, "", 0, false)
                    .on_hover_text("Hasta 256 colores (o niveles de gris); los degradados encontrados van aparte")
                    .changed()
                {
                    o.colors = k.round() as u32;
                }
                if o.mode == TraceColors::Color {
                    let n = self.tab().map(|t| t.doc.swatches.len()).unwrap_or(0);
                    ui.add_enabled_ui(n > 0, |ui| ui.checkbox(&mut o.swatches, format!("Usar las muestras del documento ({n})")));
                }
            }
        });
        section(ui, &pal, "Ajustes", None, |ui| {
            pslider(ui, "Detalles", &mut o.detail, 0.0..=100.0, "", 0, false).on_hover_text("Menos trazados (más fáciles de editar) ↔ más detalles");
            pslider(ui, "Suavizado de curva", &mut o.smooth, 0.0..=100.0, "", 0, false).on_hover_text("Sin suavizado ↔ curvas suaves");
            pslider(ui, "Esquinas", &mut o.corners, 0.0..=100.0, "", 0, false).on_hover_text("Redondeadas ↔ nítidas: cuánto tiene que girar el borde para ser una esquina");
            pslider(ui, "Ignorar manchas", &mut o.specks, 0.0..=100.0, "", 0, false).on_hover_text("Las manchas más pequeñas que esto se funden con lo que las rodea");
        });
        if o.kind == TraceKind::Outline {
            section(ui, &pal, "Fondo y objetos", None, |ui| {
                ui.label(RichText::new("Quitar el fondo").size(11.0).color(pal.muted));
                segmented(ui, &pal, &mut o.background, &[(Background::Keep, "No"), (Background::Edge, "Alrededor"), (Background::Whole, "Todo ese color")], w);
                if o.background != Background::Keep {
                    ui.horizontal(|ui| {
                        match o.bg_color {
                            Some(c) => {
                                let (r, _) = ui.allocate_exact_size(Vec2::splat(18.0), egui::Sense::hover());
                                ui.painter().rect_filled(r, CornerRadius::same(4), Color32::from_rgb(c[0], c[1], c[2]));
                                ui.painter().rect_stroke(r, CornerRadius::same(4), Stroke::new(1.0, pal.line), egui::StrokeKind::Inside);
                                if ui.small_button("Automático").on_hover_text("El color más común en el borde de la imagen").clicked() {
                                    o.bg_color = None;
                                }
                            }
                            None => {
                                ui.label(RichText::new("Automático: el color del borde").size(11.0).color(pal.muted));
                            }
                        }
                        let label = if self.trace.picking { "Haz clic en la imagen…" } else { "Tomar en la imagen" };
                        if ui.selectable_label(self.trace.picking, label).on_hover_text("El próximo clic en la imagen elige el color del fondo").clicked() {
                            self.trace.picking = !self.trace.picking;
                            if self.tool() != crate::tools::Tool::Trace {
                                self.set_tool(crate::tools::Tool::Trace);
                            }
                        }
                    });
                }
                ui.checkbox(&mut o.stacked, "Superponer trazados").on_hover_text("Cada zona tapa los huecos que cubren las de encima: no quedan rendijas entre colores. Sin esto, cada zona es exacta, con sus huecos.");
                if o.mode != TraceColors::Mono {
                    ui.checkbox(&mut o.subpixel, "Bordes a la décima de píxel").on_hover_text("Lee los píxeles suaves de cada borde de la imagen para colocar la curva donde de verdad pasa el borde: una copia más fiel, sin escalones.");
                }
                ui.checkbox(&mut o.merge, "Fusionar zonas del mismo color").on_hover_text("Todas las zonas de un color forman un solo trazado.");
                ui.checkbox(&mut o.by_color, "Agrupar por color").on_hover_text("Un grupo por color en Capas.");
                ui.checkbox(&mut o.contours, "Contornos de cómic").on_hover_text("Cada trazado con un borde oscuro, como un dibujo entintado.");
                if o.contours {
                    pslider(ui, "Grosor del contorno", &mut o.contour_width, 0.25..=8.0, " pt", 2, false);
                }
            });
            // Gradients: found in the picture (one path with a linear or radial gradient of
            // several colours instead of bands), and the soft shading of each zone.
            if o.mode != TraceColors::Mono {
                section(ui, &pal, "Degradados", Some(&mut o.detect_gradients), |ui| {
                    ui.label(RichText::new("Donde el color pasa poco a poco de un tono a otro, un solo trazado con su degradado en vez de franjas de color.").size(11.0).color(pal.muted));
                    let mut kinds = o.gradient_radial;
                    segmented(ui, &pal, &mut kinds, &[(true, "Lineales y radiales"), (false, "Solo lineales")], w);
                    o.gradient_radial = kinds;
                    pslider(ui, "Sensibilidad", &mut o.gradient_soft, 0.0..=100.0, "", 0, false).on_hover_text("Cuánto puede cambiar el color de un píxel al siguiente dentro de un degradado: más, encuentra degradados más marcados");
                    let mut stops = o.gradient_stops as f32;
                    if pslider(ui, "Colores por degradado", &mut stops, 2.0..=8.0, "", 0, false).on_hover_text("Las paradas de color que puede tener cada degradado").changed() {
                        o.gradient_stops = stops.round() as u32;
                    }
                });
                ui.checkbox(&mut o.gradients, "Sombrear cada zona").on_hover_text("Cada zona de color plano lleva además un degradado lineal suave que sigue a la imagen.");
            }
        } else {
            section(ui, &pal, "Líneas", None, |ui| {
                let mut auto = o.line_width <= 0.0;
                if ui.checkbox(&mut auto, "Grosor medido en la imagen").changed() {
                    o.line_width = if auto { 0.0 } else { self.trace.result.as_ref().map(|r| r.line_width as f32).filter(|w| *w > 0.0).unwrap_or(1.0) };
                }
                if !auto {
                    pslider(ui, "Grosor", &mut o.line_width, 0.1..=12.0, " pt", 2, false);
                } else if let Some(r) = &self.trace.result {
                    if r.line_width > 0.0 {
                        ui.label(RichText::new(format!("Grosor: {:.2} pt", r.line_width)).size(11.0).color(pal.muted));
                    }
                }
            });
        }
        section(ui, &pal, "Vista previa", None, |ui| {
            let mut v = self.trace.view;
            segmented(ui, &pal, &mut v, &[(TraceView::Split, "Antes y después"), (TraceView::Result, "Trazado"), (TraceView::Curves, "Curvas")], w);
            self.trace.view = v;
            if v == TraceView::Curves {
                let mut pct = self.trace.overlay * 100.0;
                if pslider(ui, "Imagen debajo", &mut pct, 0.0..=100.0, " %", 0, false).changed() {
                    self.trace.overlay = pct / 100.0;
                }
            }
            let text = match (&self.trace.result, self.trace.running.is_some()) {
                (_, true) => "Trazando…".to_string(),
                (Some(r), false) => {
                    let colours = r.palette.iter().filter(|e| e.curves > 0 && e.gradient.is_none()).count();
                    let found = r.palette.iter().filter(|e| e.curves > 0 && e.gradient.is_some()).count();
                    let grads = if found > 0 { format!(" · Degradados: {found}") } else { String::new() };
                    let fid = r.fidelity.map(|f| format!(" · Fidelidad: {} %", crate::chart::plain(f as f64, 1, false, false))).unwrap_or_default();
                    format!("Trazados: {} · Nodos: {} · Colores: {}{grads}{fid}", thousands(r.shapes.len()), thousands(r.nodes), colours)
                }
                (None, false) => "Sin imagen".to_string(),
            };
            ui.label(RichText::new(text).size(11.0).color(pal.muted));
        });
        // The colours of the trace: edit one, or merge the ticked ones.
        if o.kind == TraceKind::Outline {
            if let Some(res) = self.trace.result.clone() {
                let mut edit: Option<(usize, [u8; 3])> = None;
                let mut merge = false;
                let mut reset = false;
                fold_section(ui, &pal, "trace-colours", "Colores", false, |ui| {
                    let mut order: Vec<usize> = (0..res.palette.len()).filter(|i| res.palette[*i].curves > 0).collect();
                    order.sort_by(|a, b| res.palette[*b].share.total_cmp(&res.palette[*a].share));
                    if self.trace.ticked.len() != res.palette.len() {
                        self.trace.ticked = vec![false; res.palette.len()];
                    }
                    egui::ScrollArea::vertical().id_salt("trace-colour-list").max_height(220.0).show(ui, |ui| {
                        for i in order {
                            let e = &res.palette[i];
                            let paths = if e.curves == 1 { "1 trazado".to_string() } else { format!("{} trazados", thousands(e.curves)) };
                            ui.horizontal(|ui| {
                                if let Some(TFill::Gradient { radial, stops, .. }) = &e.gradient {
                                    // A gradient found in the picture: its colours, as it was found.
                                    ui.add_enabled(false, egui::Checkbox::without_text(&mut false));
                                    let (r, _) = ui.allocate_exact_size(Vec2::new(36.0, 18.0), egui::Sense::hover());
                                    let g = Gradient { mids: vec![], stops: stops.clone(), start: if *radial { [0.5, 0.5] } else { [0.0, 0.5] }, end: [1.0, 0.5] };
                                    crate::theme::paint_chip(ui.painter(), r, &if *radial { Paint::Radial(g) } else { Paint::Linear(g) }, 4.0);
                                    ui.label(RichText::new(format!("Degradado {} · {} colores · {paths} · {:.0} %", if *radial { "radial" } else { "lineal" }, stops.len(), e.share * 100.0)).size(11.0).color(pal.ink));
                                } else {
                                    ui.checkbox(&mut self.trace.ticked[i], "");
                                    let mut c = rgba_of(e.color);
                                    if crate::colorui::edit(ui, &mut c) {
                                        edit = Some((i, rgb8(c)));
                                    }
                                    ui.label(RichText::new(format!("{} · {paths} · {:.0} %", hex(e.color), e.share * 100.0)).size(11.0).color(pal.ink));
                                }
                            });
                        }
                    });
                    let ticked = self.trace.ticked.iter().filter(|t| **t).count();
                    ui.horizontal(|ui| {
                        if ui.add_enabled(ticked >= 2, egui::Button::new("Fusionar los marcados")).on_hover_text("Los colores marcados se unen en el primero").clicked() {
                            merge = true;
                        }
                        if ui.add_enabled(self.trace.fix.is_some(), egui::Button::new("Restablecer")).clicked() {
                            reset = true;
                        }
                    });
                });
                let base = |res: &Traced| PaletteFix {
                    centres: res.palette.iter().map(|e| e.centre).collect(),
                    colors: res.palette.iter().map(|e| e.color).collect(),
                    map: (0..res.palette.len()).collect(),
                    gradient: res.palette.iter().map(|e| e.gradient.is_some()).collect(),
                };
                if let Some((i, c)) = edit {
                    let fix = self.trace.fix.get_or_insert_with(|| base(&res));
                    if i < fix.colors.len() {
                        fix.colors[i] = c;
                    }
                }
                if merge {
                    let ticked: Vec<usize> = self.trace.ticked.iter().enumerate().filter(|(_, t)| **t).map(|(i, _)| i).collect();
                    let fix = self.trace.fix.get_or_insert_with(|| base(&res));
                    if let Some(&target) = ticked.first() {
                        let to = fix.map.get(target).copied().unwrap_or(target);
                        for &j in &ticked[1..] {
                            let from = fix.map.get(j).copied().unwrap_or(j);
                            for m in fix.map.iter_mut() {
                                if *m == from {
                                    *m = to;
                                }
                            }
                        }
                    }
                    self.trace.ticked.iter_mut().for_each(|t| *t = false);
                }
                if reset {
                    self.trace.fix = None;
                }
            }
        }
        ui.add_space(6.0);
        let can = self.trace.source.is_some();
        let busy = self.trace.apply_when_ready;
        ui.add_enabled_ui(can && !busy, |ui| {
            if crate::dialogs_ui::primary(ui, &pal, if busy { "Vectorizando…" } else { "Vectorizar" }) {
                self.trace_apply(now);
            }
        });
        ui.checkbox(&mut self.trace.hide_source, "Ocultar la imagen original");
        // Anything changed by hand makes the settings «Personalizado»; a new colour count or mode
        // forgets an edited palette.
        if o != before {
            if o.preset == before.preset && o.preset != Preset::Custom {
                o.preset = Preset::Custom;
            }
            if (o.mode, o.colors, o.kind, o.swatches, o.detect_gradients) != (before.mode, before.colors, before.kind, before.swatches, before.detect_gradients) {
                self.trace.fix = None;
            }
            self.settings.trace = o;
            if now - self.trace.saved_at > 1.0 {
                self.trace.saved_at = now;
                self.settings.save();
            }
        }
        if place {
            let ctx = ui.ctx().clone();
            self.action(crate::menus::Action::Place, &ctx);
        }
    }
}

/// Inserts `node` just above the picture `id` (above its frame when it is a picture in a frame).
fn insert_above(doc: &mut Document, id: u64, node: Node) -> bool {
    let Some(mut path) = doc.find(id) else { return false };
    while path.idx.len() > 1 {
        let parent = NodePath { idx: path.idx[..path.idx.len() - 1].to_vec(), ..path.clone() };
        if doc.node(&parent).map(|n| n.is_group()).unwrap_or(true) {
            break;
        }
        path = parent;
    }
    let at = path.idx.last().copied().unwrap_or(0) + 1;
    if path.idx.len() == 1 {
        let pages = doc.page_list_mut(path.master);
        if let Some(p) = pages.get_mut(path.page) {
            let at = at.min(p.layers.len());
            p.layers.insert(at, node);
            return true;
        }
        return false;
    }
    let parent = NodePath { idx: path.idx[..path.idx.len() - 1].to_vec(), ..path.clone() };
    match doc.node_mut(&parent) {
        Some(pn) => {
            let at = at.min(pn.children.len());
            pn.children.insert(at, node);
            true
        }
        None => false,
    }
}
