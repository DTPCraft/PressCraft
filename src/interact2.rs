//! The tools added for the DTP tools bar, working on the canvas: rectangles and ellipses by three
//! points, tables, the mesh fill and outline tools, the effect tools
//! (transparency, shadow, extrusion, envelope, perspective) and the page tool, with what they
//! draw over the canvas while they work. `interact.rs` hands them the pointer first.

use crate::app::App;
use crate::canvas::{pt, xf_to_screen};
use crate::model::*;
use crate::tools::{hit_test, Drag, Tool};
use eframe::egui::{self, Color32, Pos2, Stroke};
use kurbo::{Affine, Point, Vec2};

/// The handle positions (box units) of an envelope or perspective.
fn fx_points(n: &Node, kind: u8) -> Vec<[f64; 2]> {
    if kind == 0 {
        n.vfx.envelope.unwrap_or(ENVELOPE_IDENTITY).to_vec()
    } else {
        n.vfx.perspective.unwrap_or(PERSPECTIVE_IDENTITY).to_vec()
    }
}

/// The handle of a line's whole width: the object, its page, the point on the line and its normal
/// there, the share of the width the line has there, how its units are scaled, and the handle on
/// the page and on the screen.
pub(crate) struct StrokeWidthHandle {
    pub node: u64,
    pub page: usize,
    pub center: Point,
    pub normal: Vec2,
    pub local: f64,
    pub scale: f64,
    pub handle: Point,
    pub handle_screen: Pos2,
    pub center_screen: Pos2,
}

/// The «+» that adds something on the Lienzo (a width point, a colour of a gradient): a white
/// circle with a plus in the accent colour.
pub(crate) fn plus_button(painter: &egui::Painter, at: Pos2, accent: Color32) {
    painter.circle(at, 6.5, Color32::WHITE, Stroke::new(1.2, accent));
    painter.line_segment([at - egui::vec2(3.5, 0.0), at + egui::vec2(3.5, 0.0)], Stroke::new(1.6, accent));
    painter.line_segment([at - egui::vec2(0.0, 3.5), at + egui::vec2(0.0, 3.5)], Stroke::new(1.6, accent));
}

/// The selected variable-width line as the canvas follows it: the line flattened in page points
/// with the length run at each of its points, the stroke's width there (page points) and its
/// width points.
pub(crate) struct WidthGeo {
    pub node: u64,
    pub page: usize,
    poly: Vec<Point>,
    acc: Vec<f64>,
    pub width: f64,
    pub points: Vec<WidthPoint>,
}

impl WidthGeo {
    /// Where along the line `t` (0..1) falls, and the line's normal there.
    pub fn at(&self, t: f64) -> (Point, Vec2) {
        let total = self.acc.last().copied().unwrap_or(0.0).max(1e-9);
        let s = t.clamp(0.0, 1.0) * total;
        let i = self.acc.iter().position(|a| *a >= s).unwrap_or(self.acc.len() - 1).max(1).min(self.poly.len() - 1);
        let (a, b) = (self.poly[i - 1], self.poly[i]);
        let seg = (self.acc[i] - self.acc[i - 1]).max(1e-9);
        let u = ((s - self.acc[i - 1]) / seg).clamp(0.0, 1.0);
        let d = b - a;
        let d = if d.hypot() < 1e-9 { Vec2::new(1.0, 0.0) } else { d.normalize() };
        (a + (b - a) * u, Vec2::new(-d.y, d.x))
    }
    /// The two handles of width point `i` (at the line's edges there).
    pub fn handles(&self, i: usize) -> Option<(Point, Point)> {
        let q = self.points.get(i)?;
        let (p, n) = self.at(q.t);
        let hw = (q.w * self.width / 2.0).max(1e-3);
        Some((p + n * hw, p - n * hw))
    }
    /// The point of the line nearest to `p`: its position along the line (0..1) and how far.
    pub fn nearest(&self, p: Point) -> (f64, f64) {
        let total = self.acc.last().copied().unwrap_or(0.0).max(1e-9);
        let mut best = (0.0, f64::MAX);
        for i in 1..self.poly.len() {
            let (a, b) = (self.poly[i - 1], self.poly[i]);
            let ab = b - a;
            let len2 = ab.hypot2().max(1e-12);
            let u = ((p - a).dot(ab) / len2).clamp(0.0, 1.0);
            let q = a + ab * u;
            let d = q.distance(p);
            if d < best.1 {
                best = ((self.acc[i - 1] + (self.acc[i] - self.acc[i - 1]) * u) / total, d);
            }
        }
        best
    }
}

impl App {
    /// The selected line with a variable width, ready to be edited on the canvas.
    pub(crate) fn width_geometry(&self) -> Option<WidthGeo> {
        self.width_geo(false)
    }

    /// The same, also for a line of one width when `any` (as if it had a full-width point at
    /// each end), so its first width point can be added.
    pub(crate) fn width_geo(&self, any: bool) -> Option<WidthGeo> {
        let tab = self.tab()?;
        let n = tab.first_selected()?;
        let Kind::Shape(s) = &n.kind else { return None };
        let points = match s.stroke.width_points() {
            Some(p) => p,
            None if any && (s.stroke.visible() || s.stroke.motif.is_some()) => vec![WidthPoint::new(0.0, 1.0), WidthPoint::new(1.0, 1.0)],
            None => return None,
        };
        let page = tab.page_of(n.id)?;
        let xf = s.xf.a();
        let path = xf * s.geom.to_bez();
        let mut poly: Vec<Point> = vec![];
        let mut started = false;
        kurbo::flatten(path.elements().iter().copied(), 0.25 / tab.zoom.max(0.01), |el| match el {
            kurbo::PathEl::MoveTo(p) if !started => {
                poly.push(p);
                started = true;
            }
            kurbo::PathEl::LineTo(p) if poly.len() < 100_000 && !poly.is_empty() => {
                if poly.last().map(|q| q.distance(p) > 1e-9).unwrap_or(true) {
                    poly.push(p);
                }
            }
            kurbo::PathEl::ClosePath => {
                if let Some(f) = poly.first().copied() {
                    poly.push(f);
                }
                started = true;
            }
            kurbo::PathEl::MoveTo(_) => poly.push(Point::new(f64::NAN, f64::NAN)),
            _ => {}
        });
        // Only the first sub-path (as the outline counts its length).
        if let Some(cut) = poly.iter().position(|p| p.x.is_nan()) {
            poly.truncate(cut);
        }
        if poly.len() < 2 {
            return None;
        }
        let mut acc = vec![0.0];
        for i in 1..poly.len() {
            acc.push(acc[i - 1] + poly[i].distance(poly[i - 1]));
        }
        let width = s.stroke.width * xf.determinant().abs().sqrt();
        Some(WidthGeo { node: n.id, page, poly, acc, width, points })
    }

    /// The width point whose handle is within 8 points of the pointer on the screen.
    pub(crate) fn width_handle_at(&self, pos: Pos2) -> Option<(WidthGeo, usize)> {
        let g = self.width_geometry()?;
        let tab = self.tab()?;
        let a = xf_to_screen(tab, self.canvas_rect, g.page);
        let hit = (0..g.points.len()).find(|i| g.handles(*i).map(|(h1, h2)| pt(a * h1).distance(pos) <= 8.0 || pt(a * h2).distance(pos) <= 8.0).unwrap_or(false))?;
        Some((g, hit))
    }

    /// Writes the width points of a line (in order unless `keep_order` while one is dragged).
    fn set_width_points(&mut self, node: u64, pts: Vec<WidthPoint>, keep_order: bool) {
        if let Some(t) = self.tab_mut() {
            if let Some(Node { kind: Kind::Shape(s), .. }) = t.doc.get_mut(node) {
                let mut pts = pts;
                if !keep_order {
                    pts.sort_by(|a, b| a.t.total_cmp(&b.t));
                }
                s.stroke.widths = pts;
                s.stroke.profile = None;
            }
            t.touch();
        }
    }

    /// Double click with the Outline tool on a width handle: the point goes (two stay).
    pub(crate) fn remove_width_point_at(&mut self, pos: Pos2) -> bool {
        let Some((g, i)) = self.width_handle_at(pos) else { return false };
        if g.points.len() <= 2 {
            return true;
        }
        let mut pts = g.points.clone();
        pts.remove(i);
        if let Some(t) = self.tab_mut() {
            t.snapshot("Quitar punto de grosor");
        }
        self.set_width_points(g.node, pts, false);
        true
    }

    /// The selection tool on a line's width (Illustrator's width tool, in Pixelmator's look): a
    /// width point's handles are dragged along and across the line; the «+» that shows beside the
    /// line, where the pointer is near it, adds a width point there (making a line of one width
    /// variable) and drags it out. A double click on a width point takes it away.
    fn press_width_in_move_mode(&mut self, page: usize, p: Point) -> bool {
        let ai = self.active;
        if self.docs[ai].sel.len() != 1 {
            return false;
        }
        let screen = crate::canvas::page_to_screen(&self.docs[ai], self.canvas_rect, page, p);
        if let Some((g, i)) = self.width_handle_at(screen) {
            self.docs[ai].snapshot("Punto de grosor");
            self.drag = Drag::Width { node: g.node, idx: i };
            return true;
        }
        let Some((g, t, ghost)) = self.width_ghost(screen) else { return false };
        if ghost.distance(screen) > 7.0 || g.page != page {
            return false;
        }
        self.docs[ai].snapshot("Añadir punto de grosor");
        let mut pts = g.points.clone();
        pts.push(WidthPoint::new(t, width_at(&g.points, t)));
        pts.sort_by(|a, b| a.t.total_cmp(&b.t));
        let idx = pts.iter().position(|q| (q.t - t).abs() < 1e-12).unwrap_or(0);
        self.set_width_points(g.node, pts, false);
        self.drag = Drag::Width { node: g.node, idx };
        true
    }

    /// Where the «+» that adds a width point shows (screen): beside the chosen line at the point
    /// nearest the pointer, just outside its edge on the pointer's side — so a press on the line
    /// itself still moves it.
    pub(crate) fn width_ghost(&self, pos: Pos2) -> Option<(WidthGeo, f64, Pos2)> {
        if self.tool() != Tool::Move || !matches!(self.drag, Drag::None) {
            return None;
        }
        let tab = self.tab()?;
        if tab.sel.len() != 1 {
            return None;
        }
        let n = tab.first_selected()?;
        let Kind::Shape(s) = &n.kind else { return None };
        if matches!(s.geom, Geom::Table(_)) || s.frame || !s.stroke.visible() || s.stroke.motif.is_some() {
            return None;
        }
        let g = self.width_geo(true)?;
        let a = xf_to_screen(tab, self.canvas_rect, g.page);
        let p = a.inverse() * Point::new(pos.x as f64, pos.y as f64);
        let (t, d) = g.nearest(p);
        let zoom = tab.zoom.max(1e-6);
        let hw = width_at(&g.points, t) * g.width / 2.0;
        // Only off the line (a press on the line itself moves the object), and clear of the
        // handle of the whole width.
        let out = (d - hw) * zoom;
        if !(5.0..=34.0).contains(&out) || self.width_handle_at(pos).is_some() || self.stroke_width_handle().is_some_and(|h| h.handle_screen.distance(pos) <= 16.0) {
            return None;
        }
        let (c, nrm) = g.at(t);
        let side = if (p - c).dot(nrm) >= 0.0 { 1.0 } else { -1.0 };
        let gp = c + nrm * side * (hw + 20.0 / zoom);
        Some((g, t, pt(a * gp)))
    }

    /// The handle of the chosen line's whole width (every kind of stroke: plain, variable,
    /// calligraphic, rough, motifs along it, brushes): a square on the line's edge at its middle
    /// (or beside a width point there); dragged away from the line or towards it, the line is
    /// wider or thinner everywhere.
    pub(crate) fn stroke_width_handle(&self) -> Option<StrokeWidthHandle> {
        if !matches!(self.tool(), Tool::Move | Tool::Outline) {
            return None;
        }
        let tab = self.tab()?;
        if tab.sel.len() != 1 {
            return None;
        }
        let n = tab.first_selected()?;
        let Kind::Shape(s) = &n.kind else { return None };
        if matches!(s.geom, Geom::Table(_) | Geom::Chart(_) | Geom::Diagram(_) | Geom::Pack(_) | Geom::Code(_) | Geom::Math(_) | Geom::Dim(_)) || s.frame || !(s.stroke.visible() || s.stroke.motif.is_some()) || n.locked {
            return None;
        }
        let g = self.width_geo(true)?;
        // At the middle, unless a width point is there.
        let t = [0.5, 0.3, 0.7, 0.15, 0.85].into_iter().find(|t| g.points.iter().all(|q| (q.t - t).abs() > 0.06)).unwrap_or(0.5);
        let local = width_at(&g.points, t).max(0.05);
        let (c, nrm) = g.at(t);
        let hw = local * g.width / 2.0;
        let zoom = tab.zoom.max(1e-6);
        // At least a little off the line's centre, so a hair line's handle can still be taken.
        let h = c + nrm * hw.max(6.0 / zoom);
        let a = xf_to_screen(tab, self.canvas_rect, g.page);
        let scale = match &n.kind {
            Kind::Shape(s) => s.xf.a().determinant().abs().sqrt().max(1e-9),
            _ => 1.0,
        };
        Some(StrokeWidthHandle { node: n.id, page: g.page, center: c, normal: nrm, local, scale, handle: h, handle_screen: pt(a * h), center_screen: pt(a * c) })
    }

    /// A press on the whole-width handle starts dragging it.
    fn press_stroke_width(&mut self, pos: Pos2) -> bool {
        let Some(h) = self.stroke_width_handle() else { return false };
        if h.handle_screen.distance(pos) > 7.5 {
            return false;
        }
        if let Some(t) = self.tab_mut() {
            t.snapshot("Grosor del trazado");
        }
        self.drag = Drag::StrokeWidth { node: h.node, page: h.page, center: h.center, normal: h.normal, local: h.local, scale: h.scale };
        true
    }

    /// The top-level object under a point of page `page`.
    pub(crate) fn object_at(&self, page: usize, p: Point, tol: f64) -> Option<u64> {
        let tab = self.tab()?;
        tab.pages().get(page).and_then(|pg| hit_test(pg, p, tol, false))
    }

    /// Where an envelope (0) or perspective (1) handle of the selected object is, in page units.
    pub(crate) fn fx_handles(&self, kind: u8) -> Vec<(u64, usize, Point)> {
        let Some(tab) = self.tab() else { return vec![] };
        let Some(n) = tab.first_selected() else { return vec![] };
        let Some((bx, own)) = crate::render::node_frame(n) else { return vec![] };
        if matches!(n.kind, Kind::Group | Kind::Pixel(_)) {
            return vec![];
        }
        // A warp's handles: its bend at the top's middle, its distortion across at the right's
        // middle and down at the bottom's middle (where the warped box puts them).
        if kind == 2 {
            let Some(_) = n.vfx.warp else { return vec![] };
            let at = |u: f64, v: f64| {
                let (x, y) = n.vfx.warp_uv(u, v);
                own * Point::new(bx.x0 + x * bx.width(), bx.y0 + y * bx.height())
            };
            return vec![(n.id, 0, at(0.5, 0.0)), (n.id, 1, at(1.0, 0.5)), (n.id, 2, at(0.5, 1.0))];
        }
        // An extrusion's handles: its depth and way (the far face's middle) and its far face's
        // size (its corner).
        if kind == 3 {
            let Some(e) = &n.vfx.extrude else { return vec![] };
            let (s, c) = e.angle.to_radians().sin_cos();
            let d = Vec2::new(c * e.depth, s * e.depth);
            let k = e.base / 100.0;
            let ctr = bx.center();
            let corner = Point::new(bx.x1, bx.y1);
            return vec![(n.id, 0, own * (ctr + d)), (n.id, 1, own * (ctr + (corner - ctr) * k + d))];
        }
        fx_points(n, kind)
            .iter()
            .enumerate()
            .map(|(i, q)| {
                // Handles show where the warped box's points are (with the other warp applied).
                let mut fx = n.vfx.clone();
                if kind == 0 {
                    fx.envelope = None;
                } else {
                    fx.perspective = None;
                    fx.envelope = None;
                }
                let (u, v) = if kind == 0 { fx.warp_uv(q[0], q[1]) } else { (q[0], q[1]) };
                (n.id, i, own * Point::new(bx.x0 + u * bx.width(), bx.y0 + v * bx.height()))
            })
            .collect()
    }

    /// The effects the chosen object has, edited on it with the selection (or the Relleno and
    /// Trazado tools): each handle's object, kind, index and place on the page. A transparency's
    /// two ends (kind 4), a shadow's offset (5), an extrusion's way and far face (3), an
    /// envelope's points (0), a perspective's corners (1), a warp's bend and distortions (2).
    pub(crate) fn live_fx_handles(&self) -> Vec<(u64, u8, usize, Point)> {
        let Some(tab) = self.tab() else { return vec![] };
        if tab.sel.len() != 1 {
            return vec![];
        }
        let Some(n) = tab.first_selected() else { return vec![] };
        let mut out = vec![];
        if let Some((bx, own)) = crate::render::node_frame(n) {
            if let Some(f) = &n.vfx.fade {
                let at = |u: [f64; 2]| own * Point::new(bx.x0 + u[0] * bx.width(), bx.y0 + u[1] * bx.height());
                out.push((n.id, 4, 0, at(f.start)));
                out.push((n.id, 4, 1, at(f.end)));
            }
            if n.effects.drop_shadow.on {
                let c = own * bx.center();
                out.push((n.id, 5, 0, c + Vec2::new(n.effects.drop_shadow.dx, n.effects.drop_shadow.dy)));
            }
        }
        let mut add = |kind: u8| {
            for (id, i, q) in self.fx_handles(kind) {
                out.push((id, kind, i, q));
            }
        };
        if n.vfx.extrude.is_some() {
            add(3);
        }
        if n.vfx.envelope.is_some_and(|e| e != ENVELOPE_IDENTITY) {
            add(0);
        }
        if n.vfx.perspective.is_some_and(|q| q != PERSPECTIVE_IDENTITY) {
            add(1);
        }
        if n.vfx.warp.is_some() {
            add(2);
        }
        out
    }

    /// The page's resize handles (right, bottom, bottom-right), in page units.
    pub(crate) fn page_handles(&self, page: usize) -> Vec<(usize, Point)> {
        let Some(tab) = self.tab() else { return vec![] };
        let Some(p) = tab.pages().get(page) else { return vec![] };
        vec![(3, Point::new(p.w, p.h / 2.0)), (4, Point::new(p.w, p.h)), (5, Point::new(p.w / 2.0, p.h))]
    }

    /// The nib dial of a calligraphic stroke (one object chosen): the object, the dial's centre
    /// on the screen, its size and the nib.
    pub(crate) fn nib_gizmo(&self) -> Option<(u64, Pos2, f32, Nib)> {
        if !matches!(self.tool(), Tool::Move | Tool::Outline | Tool::Calligraphic) {
            return None;
        }
        let tab = self.tab()?;
        if tab.sel.len() != 1 {
            return None;
        }
        let n = tab.first_selected()?;
        let Kind::Shape(s) = &n.kind else { return None };
        let nib = s.stroke.nib?;
        if n.locked {
            return None;
        }
        let page = tab.page_of(n.id)?;
        let b = n.page_bounds()?;
        let a = xf_to_screen(tab, self.canvas_rect, page);
        let tr = pt(a * Point::new(b.x1, b.y0));
        let r = self.canvas_rect;
        let c = Pos2::new((tr.x + 34.0).clamp(r.left() + 40.0, r.right() - 40.0), (tr.y - 34.0).clamp(r.top() + 40.0, r.bottom() - 40.0));
        Some((n.id, c, 18.0, nib))
    }

    /// The nib dial's two handles on the screen: the angle's (at the end of the nib's edge) and
    /// the flatness's (across it).
    fn nib_handles(c: Pos2, major: f32, nib: Nib) -> [Pos2; 2] {
        let a = nib.angle.to_radians() as f32;
        let u = egui::vec2(a.cos(), a.sin());
        let v = egui::vec2(-u.y, u.x);
        [c + u * (major + 6.0), c + v * (major * nib.thin.clamp(0.02, 1.0) as f32 + 7.0)]
    }

    pub fn press_extra(&mut self, tool: Tool, page: usize, p: Point, mods: egui::Modifiers) -> bool {
        // A calligraphic stroke's nib dial: its angle and how flat it is, on the Lienzo.
        if let Some((id, c, major, nib)) = self.nib_gizmo() {
            if let Some(tab) = self.tab() {
                let sp = crate::canvas::page_to_screen(tab, self.canvas_rect, page, p);
                if let Some(part) = Self::nib_handles(c, major, nib).iter().position(|h| h.distance(sp) <= 7.0) {
                    if let Some(t) = self.tab_mut() {
                        t.snapshot("Plumilla");
                    }
                    self.drag = Drag::Nib { node: id, part: part as u8, center: c, major };
                    return true;
                }
            }
        }
        // Graph: diagrams and their nodes (src/graphui.rs).
        if matches!(tool, Tool::Diagram | Tool::GraphLink) {
            return self.graph_press(tool, page, p, mods);
        }
        let ai = self.active;
        let zoom = self.docs[ai].zoom;
        let tol = 4.0 / zoom;
        // A path text's brackets move along its path (with the tools that show them).
        if matches!(tool, Tool::Move | Tool::Node | Tool::ArtText | Tool::FrameText) && self.press_path_bracket(page, p) {
            return true;
        }
        // Selection: a line's width points, and the «+» beside it that adds one.
        if matches!(tool, Tool::Move | Tool::Outline) {
            let screen = crate::canvas::page_to_screen(&self.docs[self.active], self.canvas_rect, page, p);
            if self.press_stroke_width(screen) {
                return true;
            }
        }
        if tool == Tool::Move && self.press_width_in_move_mode(page, p) {
            return true;
        }
        match tool {
            Tool::Rect3 | Tool::Ellipse3 => {
                if matches!(self.drag, Drag::ThreePt { phase2: true, .. }) {
                    self.finish_three_point();
                } else {
                    self.drag = Drag::ThreePt { page, tool, p0: p, p1: p, h: 0.0, phase2: false };
                }
                true
            }
            Tool::Chart => {
                // A click on a chart picks it and its series; elsewhere a new chart is drawn.
                if self.chart_press(page, p) {
                    return true;
                }
                self.drag = Drag::Create { page, tool, start: p, node: None };
                true
            }
            // Tabla: a cell chosen (⇧: the cells up to it); dragging chooses more.
            Tool::Cell => {
                // The chosen table's tabs and lines first, then its cells.
                let pos = self.tab().map(|t| crate::canvas::page_to_screen(t, self.canvas_rect, page, p)).unwrap_or_default();
                if self.table_press(page, p, pos, mods) {
                    true
                } else if self.cell_under(page, p).is_some() {
                    self.cell_press(page, p, mods.shift)
                } else {
                    // On the empty Lienzo: the area a new table will fill, dragged.
                    self.table_cell = None;
                    self.table_cell_end = None;
                    self.cell_typing = None;
                    if let Some(t) = self.tab_mut() {
                        t.sel.clear();
                    }
                    let start = self.snapped(page, p, &[], mods);
                    self.drag = Drag::TableArea { page, start, cur: start };
                    true
                }
            }
            // Pack: a package where clicked (or the one clicked), then the selection tool.
            Tool::Pack => self.pack_press(page, p),
            // Cotas: the points measured, then where the line goes.
            Tool::Dimension => self.dim_press(page, p),
            // Medir: from a point (taken on an object) to where it's dragged.
            Tool::Measure => {
                let (a, _) = self.dim_snap_shown(page, p, None);
                self.measure_last = None;
                self.drag = Drag::Measure { page, a, b: a };
                true
            }
            // Silueta: dragged from an object's edge outward or inward.
            Tool::Contour => self.contour_press(page, p, tol),
            // Mezclar: dragged from one object to another.
            Tool::Blend => self.blend_press(page, p, tol),
            // The eraser: its trail, erased when the button is let go.
            Tool::VEraser => {
                self.drag = Drag::Erase { page, pts: vec![p] };
                true
            }
            // Code and Fórmula: the one clicked is chosen to edit; elsewhere the next is placed.
            Tool::Code | Tool::Formula => self.code_tool_press(tool, page, p, tol),
            Tool::Deck => self.deck_press(page, p),
            // Stitch: the object clicked becomes embroidery (a picture is digitized).
            Tool::Stitch => self.stitch_press(page, p),
            Tool::Mesh => {
                let Some(id) = self.object_at(page, p, tol) else { return true };
                let base = self.fill.main_color().unwrap_or(Rgba::hex(0x7B5CFF));
                let needs = matches!(self.docs[ai].doc.get(id).map(|n| &n.kind), Some(Kind::Shape(s)) if !matches!(s.fill, Paint::Mesh(_)));
                if needs {
                    self.edit("Relleno de malla", |t| {
                        if let Some(Node { kind: Kind::Shape(s), .. }) = t.doc.get_mut(id) {
                            s.fill = Paint::Mesh(Mesh::new(2, 2, base, Rgba::WHITE));
                        }
                        t.sel = vec![id];
                    });
                }
                self.docs[ai].sel = vec![id];
                self.mesh_sel = self.mesh_node_at(id, p, 10.0 / zoom).map(|(c, r)| (id, c, r)).or(Some((id, 0, 0)));
                true
            }
            Tool::Outline => {
                // A variable-width line's points on the canvas: drag one to move it along the
                // line and change the width there; ⌥ click on the line adds one.
                let screen = crate::canvas::page_to_screen(&self.docs[ai], self.canvas_rect, page, p);
                if let Some((g, i)) = self.width_handle_at(screen) {
                    self.docs[ai].snapshot("Punto de grosor");
                    self.drag = Drag::Width { node: g.node, idx: i };
                    return true;
                }
                if mods.alt {
                    if let Some(g) = self.width_geometry().filter(|g| g.page == page) {
                        let (t, d) = g.nearest(p);
                        if d * zoom <= 8.0 + g.width * zoom / 2.0 {
                            let mut pts = g.points.clone();
                            pts.push(WidthPoint::new(t, width_at(&g.points, t)));
                            self.docs[ai].snapshot("Añadir punto de grosor");
                            self.set_width_points(g.node, pts, false);
                            return true;
                        }
                    }
                }
                if let Some(id) = self.object_at(page, p, tol) {
                    let st = if self.stroke.visible() { self.stroke.clone() } else { StrokeStyle::solid(Rgba::BLACK, 1.0) };
                    self.edit("Trazado", |t| {
                        match t.doc.get_mut(id).map(|n| &mut n.kind) {
                            Some(Kind::Shape(s)) => s.stroke = st,
                            Some(Kind::Text(tx)) => tx.stroke = st,
                            _ => {}
                        }
                        t.sel = vec![id];
                    });
                }
                true
            }
            Tool::Transparency | Tool::Shadow | Tool::Extrude => {
                // An extrusion's handles first: its depth and way, its far face's size; a double
                // click on the first puts it in front of the object or behind it.
                if tool == Tool::Extrude {
                    if let Some((id, idx, _)) = self.fx_handles(3).into_iter().find(|(_, _, q)| q.distance(p) <= 8.0 / zoom) {
                        let tab = &mut self.docs[ai];
                        if let Some(orig) = tab.doc.get(id).cloned() {
                            tab.snapshot("Extrusión");
                            self.drag = Drag::FxHandle { node: id, kind: 3, idx, orig };
                        }
                        return true;
                    }
                }
                if let Some(id) = self.object_at(page, p, tol) {
                    let label = crate::tools::info(tool).name;
                    let tab = &mut self.docs[ai];
                    tab.sel = vec![id];
                    if let Some(orig) = tab.doc.get(id).cloned() {
                        tab.snapshot(label);
                        self.drag = Drag::Vector { page, tool, node: id, start: p, cur: p, orig };
                    }
                } else {
                    self.docs[ai].sel.clear();
                }
                let _ = mods;
                true
            }
            Tool::Envelope | Tool::Perspective => {
                let kind = if tool == Tool::Envelope { 0 } else { 1 };
                // A warp's handles come before the envelope's.
                let warp_hit = if tool == Tool::Envelope { self.fx_handles(2).into_iter().find(|(_, _, q)| q.distance(p) <= 8.0 / zoom) } else { None };
                if let Some((id, idx, _)) = warp_hit {
                    let tab = &mut self.docs[ai];
                    if let Some(orig) = tab.doc.get(id).cloned() {
                        tab.snapshot("Deformación");
                        self.drag = Drag::FxHandle { node: id, kind: 2, idx, orig };
                    }
                    return true;
                }
                let hit = self.fx_handles(kind).into_iter().find(|(_, _, q)| q.distance(p) <= 8.0 / zoom);
                if let Some((id, idx, _)) = hit {
                    let tab = &mut self.docs[ai];
                    if let Some(orig) = tab.doc.get(id).cloned() {
                        tab.snapshot(crate::tools::info(tool).name);
                        self.drag = Drag::FxHandle { node: id, kind, idx, orig };
                    }
                } else if let Some(id) = self.object_at(page, p, tol) {
                    self.docs[ai].sel = vec![id];
                } else {
                    self.docs[ai].sel.clear();
                }
                true
            }
            Tool::PageTool => {
                let hit = self.page_handles(page).into_iter().find(|(_, q)| q.distance(p) <= 9.0 / zoom);
                let tab = &mut self.docs[ai];
                tab.page = page;
                tab.sel.clear();
                if let (Some((handle, _)), Some(pg)) = (hit, tab.pages().get(page).cloned()) {
                    tab.snapshot("Tamaño de Lienzo");
                    self.drag = Drag::PageResize { page, handle, start: p, w0: pg.w, h0: pg.h };
                }
                true
            }
            _ => false,
        }
    }

    pub fn drag_extra(&mut self, pos: Pos2, mods: egui::Modifiers) -> bool {
        if self.table_pointer_drag(pos) {
            return true;
        }
        let mut drag = std::mem::replace(&mut self.drag, Drag::None);
        let handled = match &mut drag {
            Drag::DeckNew { page, cur, .. } => {
                *cur = self.to_page(*page, pos);
                true
            }
            Drag::TableArea { page, cur, .. } => {
                let p = self.to_page(*page, pos);
                *cur = self.snapped(*page, p, &[], mods);
                true
            }
            Drag::DeckResize { page, index, anchor, corner } => {
                // In the view's own turn: from the corner that stays to the pointer; the larger
                // of width and height (by the proportions) sets its size.
                let q = self.to_page(*page, pos);
                let (i, anchor, corner) = (*index, *anchor, *corner);
                let aspect = self.tab().and_then(|t| t.doc.deck.as_deref().map(|d| d.aspect)).unwrap_or(16.0 / 9.0).max(0.1);
                self.live_edit("Tamaño de la vista", |t| {
                    if let Some(f) = t.doc.deck.as_deref_mut().and_then(|dk| dk.frames.get_mut(i)) {
                        let turn = kurbo::Affine::rotate(f.angle.to_radians());
                        let local = turn.inverse() * kurbo::Point::new(q.x - anchor.x, q.y - anchor.y);
                        let w = local.x.abs().max(local.y.abs() * aspect).max(8.0);
                        let h = w / aspect;
                        // The corner dragged is on this side of the one that stays.
                        let (sx, sy) = match corner {
                            0 => (-1.0, -1.0),
                            1 => (1.0, -1.0),
                            2 => (1.0, 1.0),
                            _ => (-1.0, 1.0),
                        };
                        let c = turn * kurbo::Point::new(sx * w / 2.0, sy * h / 2.0);
                        f.cx = anchor.x + c.x;
                        f.cy = anchor.y + c.y;
                        f.w = w;
                    }
                });
                true
            }
            Drag::DeckTurn { page, index, from, start } => {
                let q = self.to_page(*page, pos);
                let (i, from, start) = (*index, *from, *start);
                let snap = mods.shift;
                self.live_edit("Girar la vista", |t| {
                    if let Some(f) = t.doc.deck.as_deref_mut().and_then(|dk| dk.frames.get_mut(i)) {
                        let now = (q - kurbo::Point::new(f.cx, f.cy)).atan2().to_degrees();
                        let mut a = from + (now - start);
                        if snap {
                            a = (a / 15.0).round() * 15.0;
                        }
                        while a > 180.0 {
                            a -= 360.0;
                        }
                        while a < -180.0 {
                            a += 360.0;
                        }
                        f.angle = a;
                    }
                });
                true
            }
            Drag::DeckMove { page, index, start } => {
                let q = self.to_page(*page, pos);
                let d = q - *start;
                *start = q;
                let i = *index;
                self.live_edit("Mover la vista", |t| {
                    if let Some(f) = t.doc.deck.as_deref_mut().and_then(|dk| dk.frames.get_mut(i)) {
                        f.cx += d.x;
                        f.cy += d.y;
                    }
                });
                true
            }
            Drag::Width { node, idx } => {
                // Along the line: where it is nearest; away from it: half the new width.
                let (node, idx) = (*node, *idx);
                if let Some(g) = self.width_geometry().filter(|g| g.node == node) {
                    let p = self.to_page(g.page, pos);
                    let (t, d) = g.nearest(p);
                    let mut pts = g.points.clone();
                    if let Some(q) = pts.get_mut(idx) {
                        q.t = t;
                        q.w = (2.0 * d / g.width.max(1e-6)).clamp(0.0, crate::widths::MAX_W);
                    }
                    self.set_width_points(node, pts, true);
                }
                true
            }
            Drag::CellRange { table, page } => {
                let (table, page) = (*table, *page);
                self.cell_drag(table, page, pos);
                true
            }
            Drag::StrokeWidth { node, page, center, normal, local, scale } => {
                // Half the new width where the handle is, and so the width everywhere.
                let p = self.to_page(*page, pos);
                let half = (p - *center).dot(*normal).max(0.02);
                let w = (2.0 * half / local.max(0.05) / scale.max(1e-9)).clamp(0.05, 2000.0);
                let node = *node;
                if let Some(t) = self.tab_mut() {
                    if let Some(Node { kind: Kind::Shape(s), .. }) = t.doc.get_mut(node) {
                        s.stroke.width = w;
                    }
                    t.dirty = true;
                    t.touch();
                }
                let k = self.tab().map(|t| t.doc.unit.pts(t.doc.dpi)).unwrap_or(1.0);
                let unit = self.tab().map(|t| t.doc.unit.short()).unwrap_or("pt");
                self.hint = format!("Grosor del trazado: {:.2} {unit}", w / k.max(1e-9));
                true
            }
            Drag::ThreePt { page, p1, phase2: false, .. } => {
                *p1 = self.to_page(*page, pos);
                true
            }
            Drag::Vector { page, tool, node, start, cur, orig } => {
                *cur = self.to_page(*page, pos);
                let (tool, node, start, cur) = (*tool, *node, *start, *cur);
                let mut n = orig.clone();
                apply_vector_tool(&mut n, tool, start, cur, mods.alt);
                if let Some(t) = self.tab_mut() {
                    crate::tools::replace_node(&mut t.doc, node, n);
                    t.touch();
                }
                true
            }
            Drag::Nib { node, part, center, major } => {
                let (node, part, c, major) = (*node, *part, *center, *major);
                let d = pos - c;
                if let Some(t) = self.tab_mut() {
                    if let Some(Node { kind: Kind::Shape(s), .. }) = t.doc.get_mut(node) {
                        if let Some(nb) = &mut s.stroke.nib {
                            if part == 0 {
                                let mut ang = (d.y as f64).atan2(d.x as f64).to_degrees();
                                if mods.shift {
                                    ang = (ang / 15.0).round() * 15.0;
                                }
                                nb.angle = ang.round();
                            } else {
                                let a = nb.angle.to_radians() as f32;
                                let v = egui::vec2(-a.sin(), a.cos());
                                nb.thin = (((d.dot(v)).abs() - 7.0).max(0.0) / major).clamp(0.02, 1.0) as f64;
                            }
                        }
                    }
                    t.touch();
                }
                self.hint = self.tab().and_then(|t| t.doc.get(node)).and_then(|n| if let Kind::Shape(s) = &n.kind { s.stroke.nib } else { None }).map(|nb| format!("Plumilla: ángulo {:.0}° · estiramiento {:.0} %", nb.angle, nb.thin * 100.0)).unwrap_or_default();
                true
            }
            Drag::FxHandle { node, kind, idx, orig } => {
                let (node, kind, idx) = (*node, *kind, *idx);
                let tab = &self.docs[self.active];
                let page = tab.page_of(node).unwrap_or(tab.page);
                let p = self.to_page(page, pos);
                let mut n = orig.clone();
                if kind == 7 {
                    // Silueta: outward or inward as far as the pointer.
                    self.contour_drag(&mut n, p);
                } else if let Some((bx, own)) = crate::render::node_frame(&n) {
                    let l = own.inverse() * p;
                    let uv = [(l.x - bx.x0) / bx.width().max(1e-9), (l.y - bx.y0) / bx.height().max(1e-9)];
                    if kind == 8 {
                        // A mesh node's handle: the grid lines through the node curve after it.
                        if let Kind::Shape(s) = &mut n.kind {
                            if let Paint::Mesh(m) = &mut s.fill {
                                let (node, dir) = (idx / 4, idx % 4);
                                let (c, r) = (node % m.cols.max(1), node / m.cols.max(1));
                                if r < m.rows {
                                    let p0 = m.pos(c, r);
                                    m.set_handle(c, r, dir, [uv[0] - p0[0], uv[1] - p0[1]]);
                                }
                            }
                        }
                    } else if kind == 6 {
                        // A mesh node: dragged to bend the flow of the colours.
                        if let Kind::Shape(s) = &mut n.kind {
                            if let Paint::Mesh(m) = &mut s.fill {
                                let (c, r) = (idx % m.cols.max(1), idx / m.cols.max(1));
                                if r < m.rows {
                                    m.set_pos(c, r, uv);
                                }
                            }
                        }
                    } else if kind == 4 {
                        // A transparency's ends: where it's opaque and where it fades out.
                        if let Some(f) = &mut n.vfx.fade {
                            if idx == 0 {
                                f.start = uv;
                            } else {
                                f.end = uv;
                            }
                        }
                    } else if kind == 5 {
                        // A shadow's offset from the object's middle.
                        let c = own * bx.center();
                        n.effects.drop_shadow.dx = (p.x - c.x).round();
                        n.effects.drop_shadow.dy = (p.y - c.y).round();
                    } else if kind == 2 {
                        // The warp: the top's middle bends it, the right's middle distorts it
                        // across, the bottom's middle down.
                        let mut w = n.vfx.warp.unwrap_or_default();
                        match idx {
                            0 => w.bend = (-uv[1] / 0.4).clamp(-1.0, 1.0),
                            1 => w.hdist = ((uv[1] - 0.5) * -2.5).clamp(-1.0, 1.0),
                            _ => w.vdist = ((uv[0] - 0.5) * -2.5).clamp(-1.0, 1.0),
                        }
                        n.vfx.warp = Some(w);
                    } else if kind == 3 {
                        // The extrusion: its far face's middle sets its depth and way, its corner
                        // the far face's size.
                        let mut e = n.vfx.extrude.clone().unwrap_or_default();
                        let ctr = bx.center();
                        if idx == 0 {
                            let d = l - ctr;
                            e.depth = d.hypot().round();
                            e.angle = d.y.atan2(d.x).to_degrees().round();
                        } else {
                            let (s, c) = e.angle.to_radians().sin_cos();
                            let d = Vec2::new(c * e.depth, s * e.depth);
                            let corner = Point::new(bx.x1, bx.y1) - ctr;
                            let v = l - d - ctr;
                            e.base = ((v.dot(corner) / corner.hypot2().max(1e-9)) * 100.0).clamp(0.0, 400.0).round();
                        }
                        n.vfx.extrude = Some(e);
                    } else if kind == 0 {
                        let mut e = n.vfx.envelope.unwrap_or(ENVELOPE_IDENTITY);
                        e[idx] = uv;
                        n.vfx.envelope = Some(e);
                    } else {
                        let mut q = n.vfx.perspective.unwrap_or(PERSPECTIVE_IDENTITY);
                        q[idx] = uv;
                        n.vfx.perspective = Some(q);
                    }
                }
                if let Some(t) = self.tab_mut() {
                    crate::tools::replace_node(&mut t.doc, node, n);
                    t.touch();
                }
                true
            }
            Drag::PathBracket { node, end } => {
                let (node, end) = (*node, *end);
                self.drag_path_bracket(node, end, pos);
                true
            }
            Drag::FillGizmo { node, extra, part, page, start, corner, reach, orig } => {
                self.drag_fill_gizmo(*node, *extra, *part, *page, *start, *corner, *reach, orig, pos, mods.shift);
                true
            }
            Drag::Repeat { node, part, page, b, orig } => {
                self.drag_repeat(*node, *part, *page, *b, orig, pos, mods);
                true
            }
            Drag::GraphNode { .. } | Drag::GraphLink { .. } | Drag::GraphNodeSize { .. } | Drag::GraphNodeTurn { .. } => {
                self.drag = std::mem::replace(&mut drag, Drag::None);
                self.graph_drag(pos, mods);
                drag = std::mem::replace(&mut self.drag, Drag::None);
                true
            }
            Drag::ChartPart { .. } => {
                self.drag = std::mem::replace(&mut drag, Drag::None);
                self.chart_part_drag(pos);
                drag = std::mem::replace(&mut self.drag, Drag::None);
                true
            }
            Drag::KnifeLine { page, cur, .. } => {
                *cur = self.to_page(*page, pos);
                true
            }
            Drag::Measure { page, a, b } => {
                let q = self.to_page(*page, pos);
                *b = self.dim_snap_shown(*page, q, Some(*a)).0;
                true
            }
            Drag::BlendDraw { page, cur, .. } => {
                *cur = self.to_page(*page, pos);
                true
            }
            Drag::KnifeFree { page, pts } | Drag::Erase { page, pts } => {
                let q = self.to_page(*page, pos);
                let zoom = self.docs[self.active].zoom;
                if pts.last().is_none_or(|l| l.distance(q) * zoom >= 1.5) {
                    pts.push(q);
                }
                true
            }
            Drag::PageResize { page, handle, start, w0, h0 } => {
                let p = self.to_page(*page, pos);
                let d = p - *start;
                let (w, h) = match *handle {
                    3 => (*w0 + d.x, *h0),
                    5 => (*w0, *h0 + d.y),
                    _ => (*w0 + d.x, *h0 + d.y),
                };
                let page = *page;
                if let Some(t) = self.tab_mut() {
                    if let Some(pg) = t.pages_mut().get_mut(page) {
                        pg.w = w.max(8.0);
                        pg.h = h.max(8.0);
                        pg.keep_own_setup();
                    }
                    t.touch();
                }
                true
            }
            _ => false,
        };
        self.drag = drag;
        handled
    }

    pub fn release_extra(&mut self, _tool: Tool, pos: Pos2, _mods: egui::Modifiers) -> bool {
        let drag = std::mem::replace(&mut self.drag, Drag::None);
        let ai = self.active;
        match drag {
            // A view drawn: it's added (a click, without a drag, adds nothing).
            Drag::DeckNew { page, start, .. } => {
                let end = self.to_page(page, pos);
                let r = kurbo::Rect::from_points(start, end);
                let zoom = self.docs[ai].zoom;
                if r.width() * zoom > 8.0 || r.height() * zoom > 8.0 {
                    self.deck_add(page, Some(r));
                } else {
                    self.deck_sel = None;
                }
                true
            }
            Drag::DeckMove { .. } | Drag::DeckResize { .. } | Drag::DeckTurn { .. } => true,
            // The table's area: «Crear tabla» for it; a click without dragging says how.
            Drag::TableArea { page, start, cur } => {
                let r = kurbo::Rect::from_points(start, cur);
                let zoom = self.docs[ai].zoom;
                if r.width() * zoom > 6.0 && r.height() * zoom > 6.0 {
                    self.dialog = Some(crate::dialogs::Dialog::CreateTable(crate::tablemode::TableDraft { area: Some((page, r)), ..Default::default() }));
                } else {
                    self.table_hint = self.graph.now + 4.0;
                }
                true
            }
            // The dragged width point takes its place in order along the line.
            Drag::Width { node, .. } => {
                if let Some(g) = self.width_geometry().filter(|g| g.node == node) {
                    let pts = g.points.clone();
                    self.set_width_points(node, pts, false);
                }
                true
            }
            Drag::ThreePt { page, tool, p0, p1, phase2: false, .. } => {
                let zoom = self.docs[ai].zoom;
                if p0.distance(p1) > 3.0 / zoom {
                    // Now the height: move the pointer and click.
                    self.drag = Drag::ThreePt { page, tool, p0, p1, h: 0.0, phase2: true };
                    self.hint = "Mueve el puntero para dar la altura y haz clic para terminar.".into();
                }
                true
            }
            Drag::ThreePt { .. } => {
                self.drag = drag;
                true
            }
            Drag::Vector { node, start, cur, .. } => {
                let zoom = self.docs[ai].zoom;
                if start.distance(cur) < 2.0 / zoom {
                    // A click: nothing to change; drop the empty undo step.
                    if let Some(t) = self.tab_mut() {
                        if let Some((_, d)) = t.undo.pop() {
                            t.doc = d;
                        }
                        t.sel = vec![node];
                        t.touch();
                    }
                }
                true
            }
            Drag::StrokeWidth { .. } => {
                self.hint.clear();
                true
            }
            Drag::CellRange { table, .. } => {
                // With a text tool, a click in a cell types into it (as in a text frame).
                if matches!(self.tool(), Tool::ArtText | Tool::FrameText) && self.table_cell_end.is_none() {
                    if let Some(cell) = self.table_cell.filter(|x| x.0 == table) {
                        self.cell_typing = Some(cell);
                        self.cell_focus = 0;
                    }
                }
                true
            }
            Drag::TableTabs { .. } | Drag::CellObject { .. } => true,
            Drag::TableGrow { table, orig, .. } => {
                self.table_grow_done(table, &orig);
                true
            }
            Drag::Nib { .. } => {
                self.hint.clear();
                true
            }
            Drag::TableLine { .. } => {
                self.hint.clear();
                true
            }
            // A click on a mesh node (or a handle) only chooses it: no undo step.
            Drag::FxHandle { node, kind: 6 | 8, orig, .. } => {
                if let Some(t) = self.tab_mut() {
                    if t.doc.get(node) == Some(&orig) && t.undo.last().is_some_and(|u| u.0 == "Nodo de malla" || u.0 == "Manejador de malla") {
                        t.undo.pop();
                    }
                }
                true
            }
            Drag::FxHandle { .. } | Drag::PageResize { .. } | Drag::PathBracket { .. } | Drag::FillGizmo { .. } | Drag::Repeat { .. } => true,
            graph @ (Drag::GraphNode { .. } | Drag::GraphLink { .. } | Drag::GraphNodeSize { .. } | Drag::GraphNodeTurn { .. }) => {
                self.drag = graph;
                self.graph_release(pos);
                true
            }
            Drag::ChartPart { .. } => {
                self.hint.clear();
                true
            }
            Drag::KnifeFree { page, pts } => {
                let zoom = self.tab().map(|t| t.zoom).unwrap_or(1.0);
                let len: f64 = pts.windows(2).map(|w| w[0].distance(w[1])).sum();
                if len * zoom < 4.0 {
                    self.knife_click(page, pts[0]);
                } else {
                    self.knife_free(page, &pts);
                }
                true
            }
            Drag::Erase { page, pts } => {
                self.erase_along(page, &pts);
                true
            }
            // The measure stays shown until the next one.
            Drag::Measure { page, a, b } => {
                self.measure_last = Some((page, a, b));
                true
            }
            Drag::BlendDraw { page, from, start, .. } => {
                let end = self.to_page(page, pos);
                self.blend_release(page, from, start, end);
                true
            }
            Drag::KnifeLine { page, start, .. } => {
                let end = self.to_page(page, pos);
                let zoom = self.tab().map(|t| t.zoom).unwrap_or(1.0);
                if end.distance(start) * zoom < 4.0 {
                    // A click: cut the curve there, as before.
                    self.knife_click(page, start);
                } else {
                    self.knife_line(page, start, end);
                }
                true
            }
            other => {
                self.drag = other;
                false
            }
        }
    }

    /// While a 3-point shape waits for its height, the pointer sets it.
    pub fn hover_extra(&mut self, page: usize, p: Point) {
        if let Drag::ThreePt { page: pg, p0, p1, h, phase2: true, .. } = &mut self.drag {
            if *pg == page {
                let d = *p1 - *p0;
                let len = d.hypot().max(1e-9);
                let n = Vec2::new(-d.y / len, d.x / len);
                *h = (p - *p0).dot(n);
            }
        }
    }

    fn finish_three_point(&mut self) {
        let Drag::ThreePt { page, tool, p0, p1, h, .. } = std::mem::replace(&mut self.drag, Drag::None) else { return };
        self.hint.clear();
        if h.abs() < 0.5 {
            return;
        }
        let d = p1 - p0;
        let w = d.hypot();
        let ang = d.y.atan2(d.x);
        let xf = Affine::translate(p0.to_vec2()) * Affine::rotate(ang) * if h < 0.0 { Affine::translate((0.0, h)) } else { Affine::IDENTITY };
        let (fill, stroke) = (self.fill.clone(), self.stroke.clone());
        let geom = if tool == Tool::Rect3 { Geom::Rect { w, h: h.abs(), r: self.shape_opts.radius, rc: None, ck: None } } else { Geom::Ellipse { w, h: h.abs() } };
        let name = if tool == Tool::Rect3 { "Rectángulo" } else { "Elipse" };
        let tab = &mut self.docs[self.active];
        tab.snapshot(crate::tools::info(tool).name);
        let id = tab.doc.new_id();
        let mut x = Xf::default();
        x.set(xf);
        tab.insert(page, Node::new(id, name, Kind::Shape(ShapeData { geom, fill, stroke, xf: x, frame: false })));
        // Chosen with the selection tool, ready to scale, turn or flip.
        self.set_tool(Tool::Move);
    }

    /// The mesh node nearest a page point (within `tol` page units).
    fn mesh_node_at(&self, id: u64, p: Point, tol: f64) -> Option<(usize, usize)> {
        let n = self.tab()?.doc.get(id)?;
        let Kind::Shape(s) = &n.kind else { return None };
        let Paint::Mesh(m) = &s.fill else { return None };
        let bx = s.local_bounds();
        let mut best: Option<((usize, usize), f64)> = None;
        for r in 0..m.rows {
            for c in 0..m.cols {
                let uv = m.pos(c, r);
                let q = s.xf.a() * Point::new(bx.x0 + bx.width() * uv[0], bx.y0 + bx.height() * uv[1]);
                let d = q.distance(p);
                if d <= tol.max(1e-9) && best.map(|b| d < b.1).unwrap_or(true) {
                    best = Some(((c, r), d));
                }
            }
        }
        best.map(|b| b.0)
    }

    /// Whether the chosen object's mesh nodes are at hand on the Lienzo (with Relleno).
    pub(crate) fn mesh_edit_on(&self) -> bool {
        matches!(self.tool(), Tool::Gradient | Tool::Mesh)
    }

    /// The one chosen object filled with a mesh.
    pub(crate) fn mesh_target(&self) -> Option<u64> {
        let tab = self.tab()?;
        let [id] = tab.sel.as_slice() else { return None };
        match &tab.doc.get(*id)?.kind {
            Kind::Shape(s) if matches!(s.fill, Paint::Mesh(_)) => Some(*id),
            _ => None,
        }
    }

    /// A press with Relleno on the chosen mesh: a node is chosen (for the Color palette) and can
    /// be dragged. Returns whether it took the press.
    pub(crate) fn mesh_press(&mut self, pt: Point) -> bool {
        if !self.mesh_edit_on() {
            return false;
        }
        let Some(id) = self.mesh_target() else { return false };
        let zoom = self.docs[self.active].zoom;
        // The chosen node's handles first: dragged, they curve the grid lines through it.
        if let Some((sid, c, r)) = self.mesh_sel.filter(|s| s.0 == id) {
            if let Some(Kind::Shape(s)) = self.tab().and_then(|t| t.doc.get(sid)).map(|n| &n.kind) {
                if let Paint::Mesh(m) = &s.fill {
                    if c < m.cols && r < m.rows {
                        let bx = s.local_bounds();
                        let a = s.xf.a();
                        let node = m.pos(c, r);
                        let hit = (0..4).filter(|d| m.has_handle(c, r, *d)).find(|d| {
                            let h = m.handle(c, r, *d);
                            let q = a * Point::new(bx.x0 + bx.width() * (node[0] + h[0]), bx.y0 + bx.height() * (node[1] + h[1]));
                            q.distance(pt) <= 7.0 / zoom
                        });
                        if let Some(dir) = hit {
                            let idx = (r * m.cols + c) * 4 + dir;
                            let tab = &mut self.docs[self.active];
                            if let Some(orig) = tab.doc.get(id).cloned() {
                                tab.snapshot("Manejador de malla");
                                self.drag = Drag::FxHandle { node: id, kind: 8, idx, orig };
                            }
                            return true;
                        }
                    }
                }
            }
        }
        let Some((c, r)) = self.mesh_node_at(id, pt, 8.0 / zoom) else { return false };
        let cols = match self.tab().and_then(|t| t.doc.get(id)).map(|n| &n.kind) {
            Some(Kind::Shape(ShapeData { fill: Paint::Mesh(m), .. })) => m.cols,
            _ => return false,
        };
        let tab = &mut self.docs[self.active];
        if let Some(orig) = tab.doc.get(id).cloned() {
            tab.snapshot("Nodo de malla");
            self.drag = Drag::FxHandle { node: id, kind: 6, idx: r * cols + c, orig };
        }
        self.mesh_sel = Some((id, c, r));
        self.mesh_bind = true;
        self.hint = "Nodo elegido: dale un color o una muestra en la paleta Color; arrástralo para curvar el paso de los colores.".into();
        true
    }

    /// A double click with Relleno inside the chosen mesh: a row and a column through that point.
    pub(crate) fn mesh_double_click(&mut self, pt: Point) -> bool {
        if !self.mesh_edit_on() {
            return false;
        }
        let Some(id) = self.mesh_target() else { return false };
        let Some(Kind::Shape(s)) = self.tab().and_then(|t| t.doc.get(id)).map(|n| &n.kind) else { return false };
        let Paint::Mesh(m) = &s.fill else { return false };
        let bx = s.local_bounds();
        let l = s.xf.a().inverse() * pt;
        let (u, v) = ((l.x - bx.x0) / bx.width().max(1e-9), (l.y - bx.y0) / bx.height().max(1e-9));
        if !(0.0..=1.0).contains(&u) || !(0.0..=1.0).contains(&v) {
            return false;
        }
        let mut m = m.clone();
        let Some((c, r)) = m.insert_at(u, v) else {
            self.hint = "Ahí no cabe otra línea de la malla (hay una muy cerca o ya tiene 16).".into();
            return true;
        };
        self.edit("Añadir nodos a la malla", |t| {
            if let Some(Node { kind: Kind::Shape(s), .. }) = t.doc.get_mut(id) {
                s.fill = Paint::Mesh(m);
            }
        });
        self.mesh_sel = Some((id, c, r));
        self.mesh_bind = true;
        true
    }

    /// Supr with Relleno and a mesh node chosen: its row and column go (the edges stay).
    /// Returns whether it took the key.
    pub(crate) fn mesh_delete(&mut self) -> bool {
        if !self.mesh_edit_on() {
            return false;
        }
        let Some(id) = self.mesh_target() else { return false };
        let Some((sid, c, r)) = self.mesh_sel.filter(|s| s.0 == id) else { return false };
        let Some(Kind::Shape(s)) = self.tab().and_then(|t| t.doc.get(sid)).map(|n| &n.kind) else { return false };
        let Paint::Mesh(m) = &s.fill else { return false };
        let mut m = m.clone();
        if !m.remove_lines(c, r) {
            self.hint = "Las líneas del borde de la malla se quedan.".into();
            return true;
        }
        let (c, r) = (c.min(m.cols - 1), r.min(m.rows - 1));
        self.edit("Quitar nodos de la malla", |t| {
            if let Some(Node { kind: Kind::Shape(s), .. }) = t.doc.get_mut(id) {
                s.fill = Paint::Mesh(m);
            }
        });
        self.mesh_sel = Some((id, c, r));
        self.mesh_bind = true;
        true
    }

    /// Every pass: the Color palette edits the chosen mesh node while it's at hand.
    pub(crate) fn mesh_sync(&mut self, ctx: &egui::Context) {
        let Some((nid, c, r)) = self.mesh_sel else { return };
        if !self.mesh_edit_on() || self.mesh_target() != Some(nid) {
            return;
        }
        let col = match self.tab().and_then(|t| t.doc.get(nid)).map(|n| &n.kind) {
            Some(Kind::Shape(ShapeData { fill: Paint::Mesh(m), .. })) if c < m.cols && r < m.rows => m.node(c, r),
            _ => return,
        };
        let key = egui::Id::new(("mesh-node", nid, c, r));
        if std::mem::take(&mut self.mesh_bind) {
            crate::colorui::bind_value(ctx, key, col, true);
            return;
        }
        if let Some(new) = crate::colorui::take_bound_value(ctx, key, col) {
            self.live_edit("Color del nodo de malla", |t| {
                if let Some(Node { kind: Kind::Shape(s), .. }) = t.doc.get_mut(nid) {
                    if let Paint::Mesh(m) = &mut s.fill {
                        let cols = m.cols;
                        if let Some(k) = m.colors.get_mut(r * cols + c) {
                            *k = new;
                        }
                    }
                }
            });
        }
    }

    /// What the new tools draw over the canvas: the 3-point preview, the connector being drawn,
    /// mesh nodes, envelope and perspective handles, page handles and the table cell.
    pub fn overlays_extra(&self, painter: &egui::Painter, view: egui::Rect) {
        let Some(tab) = self.tab() else { return };
        let pal = self.pal;
        let accent = pal.accent;
        // The Text tools: an insertion bar where the text would start (snapped as it will be),
        // as tall as the text, with its baseline — the reference to start the box from.
        if matches!(self.tool(), Tool::ArtText | Tool::FrameText) && matches!(self.drag, Drag::None) && tab.text.is_none() {
            if let Some(h) = painter.ctx().input(|i| i.pointer.hover_pos()).filter(|h| self.canvas_rect.contains(*h)) {
                let (page, p) = self.page_point(tab, h);
                let o = self.settings.snap_to;
                let q = if self.settings.snap && !painter.ctx().input(|i| i.modifiers.command) {
                    crate::tools::snap_targets(tab, page, &[], &o, self.settings.grid).point(p, o.radius as f64 / tab.zoom).0
                } else {
                    p
                };
                let over_text = tab.pages().get(page).and_then(|pg| crate::tools::hit_test(pg, p, 4.0 / tab.zoom, true)).is_some_and(|id| matches!(tab.doc.get(id).map(|n| &n.kind), Some(Kind::Text(_))));
                if !over_text {
                    let s = crate::canvas::page_to_screen(tab, self.canvas_rect, page, q);
                    let size = (self.text_fmt.size * tab.zoom) as f32;
                    let (top, bottom) = (s.y - size * 0.9, s.y + size * 0.25);
                    painter.line_segment([Pos2::new(s.x, top), Pos2::new(s.x, bottom)], Stroke::new(1.5, accent));
                    painter.line_segment([Pos2::new(s.x - 4.0, top), Pos2::new(s.x + 4.0, top)], Stroke::new(1.2, accent));
                    painter.line_segment([Pos2::new(s.x - 4.0, bottom), Pos2::new(s.x + 4.0, bottom)], Stroke::new(1.2, accent));
                    // The baseline the first line sits on.
                    painter.add(egui::Shape::dashed_line(&[Pos2::new(s.x - 10.0, s.y), Pos2::new(s.x + 26.0, s.y)], Stroke::new(1.0, accent.gamma_multiply(0.7)), 3.0, 2.0));
                }
            }
        }
        let line = Stroke::new(1.2, accent);
        let handle = |p: Pos2, on: bool| {
            let r = egui::Rect::from_center_size(p, egui::Vec2::splat(9.0));
            painter.rect_filled(r, 2.0, if on { accent } else { Color32::WHITE });
            painter.rect_stroke(r, 2.0, Stroke::new(1.2, accent), egui::StrokeKind::Inside);
        };
        // The selection and Outline tools show a variable-width line's points: a bar across the
        // line with a round handle at each edge (with the selection tool, for one line chosen).
        let one = tab.sel.len() == 1;
        if self.tool() == Tool::Outline || (self.tool() == Tool::Move && one && matches!(self.drag, Drag::None | Drag::Width { .. })) {
            // The «+» beside the line where a width point would be added.
            if let Some((_, _, ghost)) = painter.ctx().input(|i| i.pointer.hover_pos()).and_then(|h| self.width_ghost(h)) {
                plus_button(painter, ghost, accent);
            }
            if let Some(g) = self.width_geometry() {
                let a = xf_to_screen(tab, view, g.page);
                let dragged = if let Drag::Width { idx, .. } = &self.drag { Some(*idx) } else { None };
                for i in 0..g.points.len() {
                    if let Some((h1, h2)) = g.handles(i) {
                        let (s1, s2) = (pt(a * h1), pt(a * h2));
                        painter.line_segment([s1, s2], Stroke::new(1.0, accent));
                        let on = dragged == Some(i);
                        for s in [s1, s2] {
                            painter.circle(s, if on { 5.0 } else { 4.0 }, if on { accent } else { Color32::WHITE }, Stroke::new(1.2, accent));
                        }
                        let (c, _) = g.at(g.points[i].t);
                        painter.circle_filled(pt(a * c), 2.0, accent);
                    }
                }
            }
        }
        // A calligraphic stroke's nib dial: the nib as its flat edge at its angle, a round
        // handle turning it and a square one making it flatter or rounder.
        if let Some((_, c, major, nib)) = self.nib_gizmo() {
            painter.circle(c, major + 12.0, Color32::from_black_alpha(140), Stroke::new(1.0, Color32::from_white_alpha(90)));
            let a = nib.angle.to_radians() as f32;
            let (u, v) = (egui::vec2(a.cos(), a.sin()), egui::vec2(-a.sin(), a.cos()));
            let minor = (major * nib.thin.clamp(0.02, 1.0) as f32).max(1.5);
            let pts: Vec<Pos2> = (0..32).map(|i| {
                let t = i as f32 / 32.0 * std::f32::consts::TAU;
                c + u * (t.cos() * major) + v * (t.sin() * minor)
            }).collect();
            painter.add(egui::Shape::convex_polygon(pts, Color32::WHITE, Stroke::new(1.2, accent)));
            let [ha, hs] = Self::nib_handles(c, major, nib);
            painter.line_segment([c, ha], Stroke::new(1.0, accent));
            let hot = |h: Pos2| painter.ctx().input(|i| i.pointer.hover_pos()).is_some_and(|p| p.distance(h) <= 7.0);
            painter.circle(ha, if hot(ha) { 6.0 } else { 5.0 }, if hot(ha) { accent } else { Color32::WHITE }, Stroke::new(1.3, accent));
            let r = egui::Rect::from_center_size(hs, egui::Vec2::splat(if hot(hs) { 10.0 } else { 8.5 }));
            painter.rect_filled(r, 2.0, if hot(hs) { accent } else { Color32::WHITE });
            painter.rect_stroke(r, 2.0, Stroke::new(1.3, accent), egui::StrokeKind::Inside);
        }
        // The handle of a line's whole width: a square on its edge, joined to the line's middle.
        if matches!(self.drag, Drag::None | Drag::StrokeWidth { .. }) {
            if let Some(h) = self.stroke_width_handle() {
                let hot = matches!(self.drag, Drag::StrokeWidth { .. }) || painter.ctx().input(|i| i.pointer.hover_pos()).is_some_and(|p| p.distance(h.handle_screen) <= 7.5);
                painter.line_segment([h.center_screen, h.handle_screen], Stroke::new(1.0, accent));
                painter.circle_filled(h.center_screen, 2.0, accent);
                let r = egui::Rect::from_center_size(h.handle_screen, egui::Vec2::splat(if hot { 10.0 } else { 8.5 }));
                painter.rect_filled(r, 2.0, if hot { accent } else { Color32::WHITE });
                painter.rect_stroke(r, 2.0, Stroke::new(1.3, accent), egui::StrokeKind::Inside);
            }
        }
        match &self.drag {
            Drag::ThreePt { page, p0, p1, h, phase2, .. } => {
                let a = xf_to_screen(tab, view, *page);
                let d = *p1 - *p0;
                let len = d.hypot().max(1e-9);
                let n = Vec2::new(-d.y / len, d.x / len) * if *phase2 { *h } else { 0.0 };
                let pts = [*p0, *p1, *p1 + n, *p0 + n];
                let s: Vec<Pos2> = pts.iter().map(|q| pt(a * *q)).collect();
                painter.add(egui::Shape::closed_line(s.clone(), line));
                painter.circle_filled(s[0], 3.0, accent);
                painter.circle_filled(s[1], 3.0, accent);
            }
            _ => {}
        }
        let tool = self.tool();
        // The chosen object's effects, edited on it: a transparency's ends (white where it's
        // opaque, hollow where it fades), a shadow's offset, an extrusion's way and far face, an
        // envelope's or a perspective's points and a warp's handles.
        if matches!(tool, Tool::Move | Tool::Gradient | Tool::Outline) && matches!(self.drag, Drag::None | Drag::FxHandle { .. }) {
            let hs = self.live_fx_handles();
            if let Some((id, _, _, _)) = hs.first() {
                if let (Some(page), Some(n)) = (tab.page_of(*id), tab.doc.get(*id)) {
                    let a = xf_to_screen(tab, view, page);
                    let dragged = match &self.drag {
                        Drag::FxHandle { kind, idx, .. } => Some((*kind, *idx)),
                        _ => None,
                    };
                    let frame = crate::render::node_frame(n);
                    for kind in [0u8, 1, 2, 3, 4, 5] {
                        let mine: Vec<(usize, Pos2)> = hs.iter().filter(|h| h.1 == kind).map(|h| (h.2, pt(a * h.3))).collect();
                        if mine.is_empty() {
                            continue;
                        }
                        match kind {
                            4 if mine.len() == 2 => {
                                painter.add(egui::Shape::dashed_line(&[mine[0].1, mine[1].1], Stroke::new(1.4, accent), 5.0, 3.0));
                                for (i, s) in &mine {
                                    let on = dragged == Some((4, *i));
                                    let r = if on { 7.0 } else { 6.0 };
                                    if *i == 0 {
                                        painter.circle(*s, r, Color32::WHITE, Stroke::new(1.5, accent));
                                    } else {
                                        painter.circle(*s, r, Color32::from_black_alpha(40), Stroke::new(1.5, accent));
                                        painter.circle_stroke(*s, r - 3.0, Stroke::new(1.0, Color32::WHITE));
                                    }
                                }
                            }
                            5 => {
                                if let Some((bx, own)) = frame {
                                    let c = pt(a * (own * bx.center()));
                                    painter.add(egui::Shape::dashed_line(&[c, mine[0].1], Stroke::new(1.2, accent), 4.0, 3.0));
                                    let r = egui::Rect::from_center_size(mine[0].1, egui::Vec2::splat(10.0));
                                    painter.rect_filled(r, 2.0, Color32::from_gray(40));
                                    painter.rect_stroke(r, 2.0, Stroke::new(1.5, if dragged == Some((5, 0)) { accent } else { Color32::WHITE }), egui::StrokeKind::Outside);
                                }
                            }
                            3 => {
                                if let (Some((bx, own)), Some(e)) = (frame, n.vfx.extrude.as_ref()) {
                                    let ctr = pt(a * (own * bx.center()));
                                    painter.add(egui::Shape::dashed_line(&[ctr, mine[0].1], Stroke::new(1.2, accent), 5.0, 3.0));
                                    let (sn, cs) = e.angle.to_radians().sin_cos();
                                    let d = Vec2::new(cs * e.depth, sn * e.depth);
                                    let k = e.base / 100.0;
                                    let c = bx.center();
                                    let corners = [Point::new(bx.x0, bx.y0), Point::new(bx.x1, bx.y0), Point::new(bx.x1, bx.y1), Point::new(bx.x0, bx.y1)];
                                    let s: Vec<Pos2> = corners.iter().map(|p| pt(a * (own * (c + (*p - c) * k + d)))).collect();
                                    painter.add(egui::Shape::closed_line(s, Stroke::new(1.0, accent.gamma_multiply(0.7))));
                                }
                                for (i, s) in &mine {
                                    handle(*s, dragged == Some((3, *i)));
                                }
                            }
                            2 => {
                                for (i, s) in &mine {
                                    let on = dragged == Some((2, *i));
                                    painter.circle(*s, if on { 6.5 } else { 5.5 }, if on { accent } else { Color32::WHITE }, Stroke::new(1.5, accent));
                                }
                            }
                            _ => {
                                let s: Vec<Pos2> = mine.iter().map(|m| m.1).collect();
                                painter.add(egui::Shape::closed_line(s, Stroke::new(1.0, accent.gamma_multiply(0.6))));
                                for (i, s) in &mine {
                                    let r = egui::Rect::from_center_size(*s, egui::Vec2::splat(8.0));
                                    painter.rect_filled(r, 4.0, if dragged == Some((kind, *i)) { accent } else { Color32::WHITE });
                                    painter.rect_stroke(r, 4.0, Stroke::new(1.2, accent), egui::StrokeKind::Inside);
                                }
                            }
                        }
                    }
                }
            }
        }
        // Mesh nodes (Relleno on an object filled with a mesh): its grid lines, and each node as
        // a dot of its colour, the chosen one ringed in the accent.
        if self.mesh_edit_on() {
            for id in &tab.sel {
                let Some(n) = tab.doc.get(*id) else { continue };
                let Kind::Shape(s) = &n.kind else { continue };
                let Paint::Mesh(m) = &s.fill else { continue };
                let Some(page) = tab.page_of(*id) else { continue };
                let a = xf_to_screen(tab, view, page) * s.xf.a();
                let bx = s.local_bounds();
                let at = |c: usize, r: usize| {
                    let uv = m.pos(c, r);
                    pt(a * Point::new(bx.x0 + bx.width() * uv[0], bx.y0 + bx.height() * uv[1]))
                };
                let line = |pts: Vec<Pos2>| {
                    painter.add(egui::Shape::line(pts.clone(), Stroke::new(2.5, Color32::from_black_alpha(70))));
                    painter.add(egui::Shape::line(pts, Stroke::new(1.0, accent)));
                };
                let to_screen = |uv: [f64; 2]| pt(a * Point::new(bx.x0 + bx.width() * uv[0], bx.y0 + bx.height() * uv[1]));
                const STEPS: usize = 12;
                for r in 0..m.rows {
                    let (r0, t) = if r + 1 < m.rows { (r, 0.0) } else { (r - 1, 1.0) };
                    let mut pts = vec![];
                    for c0 in 0..m.cols - 1 {
                        for k in 0..=STEPS {
                            if k == 0 && c0 > 0 {
                                continue;
                            }
                            pts.push(to_screen(m.patch(c0, r0, k as f64 / STEPS as f64, t)));
                        }
                    }
                    line(pts);
                }
                for c in 0..m.cols {
                    let (c0, s) = if c + 1 < m.cols { (c, 0.0) } else { (c - 1, 1.0) };
                    let mut pts = vec![];
                    for r0 in 0..m.rows - 1 {
                        for k in 0..=STEPS {
                            if k == 0 && r0 > 0 {
                                continue;
                            }
                            pts.push(to_screen(m.patch(c0, r0, s, k as f64 / STEPS as f64)));
                        }
                    }
                    line(pts);
                }
                // The chosen node's handles (towards each neighbour).
                if let Some((_, c, r)) = self.mesh_sel.filter(|x| x.0 == *id && x.1 < m.cols && x.2 < m.rows) {
                    let node = m.pos(c, r);
                    for dir in (0..4).filter(|d| m.has_handle(c, r, *d)) {
                        let h = m.handle(c, r, dir);
                        let q = to_screen([node[0] + h[0], node[1] + h[1]]);
                        painter.line_segment([at(c, r), q], Stroke::new(1.0, accent));
                        painter.circle_filled(q, 4.0, Color32::WHITE);
                        painter.circle_stroke(q, 4.0, Stroke::new(1.5, accent));
                    }
                }
                for r in 0..m.rows {
                    for c in 0..m.cols {
                        let on = self.mesh_sel == Some((*id, c, r));
                        let q = at(c, r);
                        let rad = if on { 6.5 } else { 5.0 };
                        painter.circle_filled(q, rad + 1.5, Color32::from_black_alpha(60));
                        painter.circle_filled(q, rad, crate::theme::to_c32(m.node(c, r)));
                        painter.circle_stroke(q, rad, Stroke::new(if on { 2.5 } else { 1.5 }, if on { accent } else { Color32::WHITE }));
                    }
                }
            }
        }
        // A warp's handles (round, in the accent) and an extrusion's (its way and its far face).
        let special = |kind: u8| -> Vec<(u64, usize, Point)> { self.fx_handles(kind) };
        if tool == Tool::Envelope {
            let hs = special(2);
            if let Some((id, _, _)) = hs.first() {
                if let Some(page) = tab.page_of(*id) {
                    let a = xf_to_screen(tab, view, page);
                    for (_, i, q) in &hs {
                        let s = pt(a * *q);
                        let on = matches!(&self.drag, Drag::FxHandle { kind: 2, idx, .. } if idx == i);
                        painter.circle(s, if on { 6.5 } else { 5.5 }, if on { accent } else { Color32::WHITE }, Stroke::new(1.5, accent));
                    }
                }
            }
        }
        if tool == Tool::Extrude {
            let hs = special(3);
            if let (Some((id, _, _)), Some(n)) = (hs.first(), tab.first_selected()) {
                if let (Some(page), Some((bx, own))) = (tab.page_of(*id), crate::render::node_frame(n)) {
                    let a = xf_to_screen(tab, view, page);
                    let ctr = pt(a * (own * bx.center()));
                    let s0 = pt(a * hs[0].2);
                    painter.add(egui::Shape::dashed_line(&[ctr, s0], Stroke::new(1.2, accent), 5.0, 3.0));
                    // The far face's box.
                    if let Some(e) = &n.vfx.extrude {
                        let (sn, cs) = e.angle.to_radians().sin_cos();
                        let d = Vec2::new(cs * e.depth, sn * e.depth);
                        let k = e.base / 100.0;
                        let c = bx.center();
                        let corners = [Point::new(bx.x0, bx.y0), Point::new(bx.x1, bx.y0), Point::new(bx.x1, bx.y1), Point::new(bx.x0, bx.y1)];
                        let s: Vec<Pos2> = corners.iter().map(|p| pt(a * (own * (c + (*p - c) * k + d)))).collect();
                        painter.add(egui::Shape::closed_line(s, Stroke::new(1.0, accent.gamma_multiply(0.7))));
                    }
                    for (_, i, q) in &hs {
                        let on = matches!(&self.drag, Drag::FxHandle { kind: 3, idx, .. } if idx == i);
                        handle(pt(a * *q), on);
                    }
                }
            }
        }
        // Envelope and perspective handles.
        if matches!(tool, Tool::Envelope | Tool::Perspective) {
            let kind = if tool == Tool::Envelope { 0 } else { 1 };
            let hs = self.fx_handles(kind);
            if let Some((id, _, _)) = hs.first() {
                if let Some(page) = tab.page_of(*id) {
                    let a = xf_to_screen(tab, view, page);
                    let s: Vec<Pos2> = hs.iter().map(|(_, _, q)| pt(a * *q)).collect();
                    painter.add(egui::Shape::closed_line(s.clone(), Stroke::new(1.0, accent.gamma_multiply(0.6))));
                    let dragging = match &self.drag {
                        Drag::FxHandle { idx, .. } => Some(*idx),
                        _ => None,
                    };
                    for (i, p) in s.iter().enumerate() {
                        handle(*p, dragging == Some(i));
                    }
                }
            }
        }
        // Page handles and the chosen page's frame.
        if tool == Tool::PageTool {
            let page = tab.page;
            if let Some(pg) = tab.pages().get(page) {
                let a = xf_to_screen(tab, view, page);
                let r = egui::Rect::from_two_pos(pt(a * Point::ZERO), pt(a * Point::new(pg.w, pg.h)));
                painter.rect_stroke(r, 0.0, Stroke::new(2.0, accent), egui::StrokeKind::Outside);
                for (_, q) in self.page_handles(page) {
                    handle(pt(a * q), false);
                }
                let label = format!("{} × {} {}", fmt_len(pg.w / tab.doc.unit.pts(tab.doc.dpi)), fmt_len(pg.h / tab.doc.unit.pts(tab.doc.dpi)), tab.doc.unit.short());
                painter.text(r.left_top() + egui::vec2(0.0, -6.0), egui::Align2::LEFT_BOTTOM, label, egui::FontId::proportional(11.0), accent);
            }
        }
        // Tabla: the chosen cells, tinted and framed (the tabs round the table: canvas.rs).
        self.paint_cells(painter, view);
        // Stitch: the hoop round the page and the simulation's needle.
        self.paint_stitch(painter, view);
    }
}

fn fmt_len(v: f64) -> String {
    let s = format!("{v:.1}");
    s.trim_end_matches(".0").replace('.', ",")
}

/// Transparency, shadow and extrusion from a drag: `start` on the object, `cur` where the
/// pointer is (page units).
pub fn apply_vector_tool(n: &mut Node, tool: Tool, start: Point, cur: Point, alt: bool) {
    let d = cur - start;
    match tool {
        Tool::Transparency => {
            let Some((bx, own)) = crate::render::node_frame(n) else { return };
            let inv = own.inverse();
            let u = |p: Point| {
                let l = inv * p;
                [(l.x - bx.x0) / bx.width().max(1e-9), (l.y - bx.y0) / bx.height().max(1e-9)]
            };
            n.vfx.fade = Some(Fade { radial: alt, from: 1.0, to: 0.0, start: u(start), end: u(cur) });
        }
        Tool::Shadow => {
            let s = &mut n.effects.drop_shadow;
            s.on = true;
            s.dx = d.x;
            s.dy = d.y;
            if s.blur <= 0.0 {
                s.blur = 8.0;
            }
        }
        Tool::Extrude => {
            let mut e = n.vfx.extrude.clone().unwrap_or_default();
            e.depth = d.hypot();
            e.angle = d.y.atan2(d.x).to_degrees();
            n.vfx.extrude = Some(e);
        }
        _ => {}
    }
}
