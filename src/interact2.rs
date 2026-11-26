//! The tools added for the DTP tools bar, working on the canvas: rectangles and ellipses by three
//! points, tables, connectors between objects, the mesh fill and outline tools, the effect tools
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
        let tab = self.tab()?;
        let n = tab.first_selected()?;
        let Kind::Shape(s) = &n.kind else { return None };
        let points = s.stroke.width_points()?;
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

    /// The Node tool's press on a width point (or, with ⌥, on the line: a new one).
    fn press_width_in_node_mode(&mut self, page: usize, p: Point, mods: egui::Modifiers) -> bool {
        let ai = self.active;
        let zoom = self.docs[ai].zoom;
        let screen = crate::canvas::page_to_screen(&self.docs[ai], self.canvas_rect, page, p);
        if let Some((g, i)) = self.width_handle_at(screen) {
            let a = xf_to_screen(&self.docs[ai], self.canvas_rect, g.page);
            let (c, _) = g.at(g.points[i].t);
            let apart = g.handles(i).is_some_and(|(h1, h2)| pt(a * h1).distance(pt(a * c)).min(pt(a * h2).distance(pt(a * c))) >= 5.0);
            if apart || mods.alt {
                self.docs[ai].snapshot("Punto de grosor");
                self.drag = Drag::Width { node: g.node, idx: i };
                return true;
            }
        }
        if !mods.alt {
            return false;
        }
        // Only on free lines and curves (a live shape's own handles keep ⌥).
        let Some(n) = self.tab().and_then(|t| t.first_selected()).cloned() else { return false };
        let Kind::Shape(s) = &n.kind else { return false };
        if crate::tools::has_shape_handles(&s.geom) || !s.stroke.visible() || self.tab().and_then(|t| t.page_of(n.id)) != Some(page) {
            return false;
        }
        let was_plain = s.stroke.width_points().is_none();
        if was_plain {
            // Uniform first: two points of the line's own width.
            let mut probe = n.clone();
            if let Kind::Shape(ps) = &mut probe.kind {
                ps.stroke.widths = vec![WidthPoint::new(0.0, 1.0), WidthPoint::new(1.0, 1.0)];
            }
            // Measured on the copy, so nothing changes if the press isn't on the line.
            let tab = &mut self.docs[ai];
            let before = tab.doc.get(n.id).cloned();
            crate::tools::replace_node(&mut tab.doc, n.id, probe);
            let near = self.width_geometry().map(|g| {
                let (_, d) = g.nearest(p);
                d * zoom <= 8.0 + g.width * zoom / 2.0
            });
            let tab = &mut self.docs[ai];
            if let Some(b) = before {
                crate::tools::replace_node(&mut tab.doc, n.id, b);
            }
            if near != Some(true) {
                return false;
            }
            self.docs[ai].snapshot("Añadir punto de grosor");
            self.set_width_points(n.id, vec![WidthPoint::new(0.0, 1.0), WidthPoint::new(1.0, 1.0)], false);
        }
        let Some(g) = self.width_geometry().filter(|g| g.page == page) else { return false };
        let (t, d) = g.nearest(p);
        if d * zoom > 8.0 + g.width * zoom / 2.0 {
            return false;
        }
        if !was_plain {
            self.docs[ai].snapshot("Añadir punto de grosor");
        }
        let mut pts = g.points.clone();
        pts.push(WidthPoint::new(t, width_at(&g.points, t)));
        pts.sort_by(|a, b| a.t.total_cmp(&b.t));
        let idx = pts.iter().position(|q| (q.t - t).abs() < 1e-12).unwrap_or(0);
        self.set_width_points(g.node, pts, false);
        self.drag = Drag::Width { node: g.node, idx };
        true
    }

    /// The top-level object under a point of page `page`.
    fn object_at(&self, page: usize, p: Point, tol: f64) -> Option<u64> {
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

    /// The page's resize handles (right, bottom, bottom-right), in page units.
    fn page_handles(&self, page: usize) -> Vec<(usize, Point)> {
        let Some(tab) = self.tab() else { return vec![] };
        let Some(p) = tab.pages().get(page) else { return vec![] };
        vec![(3, Point::new(p.w, p.h / 2.0)), (4, Point::new(p.w, p.h)), (5, Point::new(p.w / 2.0, p.h))]
    }

    pub fn press_extra(&mut self, tool: Tool, page: usize, p: Point, mods: egui::Modifiers) -> bool {
        let ai = self.active;
        let zoom = self.docs[ai].zoom;
        let tol = 4.0 / zoom;
        // A path text's brackets move along its path (with the tools that show them).
        if matches!(tool, Tool::Move | Tool::Node | Tool::ArtText | Tool::FrameText) && self.press_path_bracket(page, p) {
            return true;
        }
        // Node: a variable-width line's width points are dragged along and across it (those
        // right on a thin line are left to the nodes); ⌥ on the line adds one and drags it out,
        // making a line of one width variable.
        if tool == Tool::Node && self.press_width_in_node_mode(page, p, mods) {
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
            Tool::Table => {
                // A click in a selected table picks a cell; otherwise drag out a new table.
                if let Some(id) = self.object_at(page, p, tol) {
                    if let Some(cell) = self.table_cell_at(id, p) {
                        self.docs[ai].sel = vec![id];
                        self.table_cell = Some((id, cell.0, cell.1));
                        return true;
                    }
                }
                self.drag = Drag::Create { page, tool, start: p, node: None };
                true
            }
            Tool::Connector(style) => {
                let from = self.object_at(page, p, tol).filter(|id| !self.is_connector(*id));
                let a = from.and_then(|id| self.docs[ai].doc.get(id)).and_then(|n| n.page_bounds()).map(|b| b.center()).unwrap_or(p);
                self.drag = Drag::Connect { page, style, from, a, cur: p };
                true
            }
            Tool::Mesh => {
                let Some(id) = self.object_at(page, p, tol) else { return true };
                let base = self.fill.main_color().unwrap_or(Rgba::hex(0x7B5CFF));
                let needs = matches!(self.docs[ai].doc.get(id).map(|n| &n.kind), Some(Kind::Shape(s)) if !matches!(s.fill, Paint::Mesh(_)));
                if needs {
                    self.edit("Relleno de malla", |t| {
                        if let Some(Node { kind: Kind::Shape(s), .. }) = t.doc.get_mut(id) {
                            s.fill = Paint::Mesh(Mesh::new(3, 3, base, Rgba::WHITE));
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
                    tab.snapshot("Tamaño de página");
                    self.drag = Drag::PageResize { page, handle, start: p, w0: pg.w, h0: pg.h };
                }
                true
            }
            _ => false,
        }
    }

    pub fn drag_extra(&mut self, pos: Pos2, mods: egui::Modifiers) -> bool {
        let mut drag = std::mem::replace(&mut self.drag, Drag::None);
        let handled = match &mut drag {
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
            Drag::ThreePt { page, p1, phase2: false, .. } => {
                *p1 = self.to_page(*page, pos);
                true
            }
            Drag::Connect { page, cur, .. } => {
                *cur = self.to_page(*page, pos);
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
            Drag::FxHandle { node, kind, idx, orig } => {
                let (node, kind, idx) = (*node, *kind, *idx);
                let tab = &self.docs[self.active];
                let page = tab.page_of(node).unwrap_or(tab.page);
                let p = self.to_page(page, pos);
                let mut n = orig.clone();
                if let Some((bx, own)) = crate::render::node_frame(&n) {
                    let l = own.inverse() * p;
                    let uv = [(l.x - bx.x0) / bx.width().max(1e-9), (l.y - bx.y0) / bx.height().max(1e-9)];
                    if kind == 0 {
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

    pub fn release_extra(&mut self, _tool: Tool, pos: Pos2, mods: egui::Modifiers) -> bool {
        let drag = std::mem::replace(&mut self.drag, Drag::None);
        let ai = self.active;
        match drag {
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
            Drag::Connect { page, style, from, a, .. } => {
                let b0 = self.to_page(page, pos);
                let zoom = self.docs[ai].zoom;
                let to = self.object_at(page, b0, 4.0 / zoom).filter(|id| Some(*id) != from && !self.is_connector(*id));
                if a.distance(b0) < 3.0 / zoom && to.is_none() {
                    return true;
                }
                let mut stroke = if self.stroke.visible() { self.stroke.clone() } else { StrokeStyle::solid(Rgba::hex(0x1D1D1F), 1.25) };
                if stroke.end_arrow == ArrowHead::None && stroke.start_arrow == ArrowHead::None {
                    stroke.end_arrow = ArrowHead::Triangle;
                }
                let tab = &mut self.docs[ai];
                tab.snapshot(style.name());
                let id = tab.doc.new_id();
                let data = ConnectorData { style, a: [a.x, a.y], b: [b0.x, b0.y], from, to };
                let node = Node::new(id, style.name(), Kind::Shape(ShapeData { geom: Geom::Connector(data), fill: Paint::None, stroke, xf: Xf::default(), frame: false }));
                tab.insert(page, node);
                tab.doc.update_connectors();
                tab.touch();
                let _ = mods;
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
            Drag::FxHandle { .. } | Drag::PageResize { .. } | Drag::PathBracket { .. } | Drag::FillGizmo { .. } => true,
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
        let geom = if tool == Tool::Rect3 { Geom::Rect { w, h: h.abs(), r: self.shape_opts.radius, rc: None } } else { Geom::Ellipse { w, h: h.abs() } };
        let name = if tool == Tool::Rect3 { "Rectángulo" } else { "Elipse" };
        let tab = &mut self.docs[self.active];
        tab.snapshot(crate::tools::info(tool).name);
        let id = tab.doc.new_id();
        let mut x = Xf::default();
        x.set(xf);
        tab.insert(page, Node::new(id, name, Kind::Shape(ShapeData { geom, fill, stroke, xf: x, frame: false })));
    }

    fn is_connector(&self, id: u64) -> bool {
        matches!(self.tab().and_then(|t| t.doc.get(id)).map(|n| &n.kind), Some(Kind::Shape(s)) if matches!(s.geom, Geom::Connector(_)))
    }

    /// The table cell under a page point, when `id` is a table.
    pub fn table_cell_at(&self, id: u64, p: Point) -> Option<(usize, usize)> {
        let n = self.tab()?.doc.get(id)?;
        let Kind::Shape(s) = &n.kind else { return None };
        let Geom::Table(t) = &s.geom else { return None };
        t.cell_at(s.xf.a().inverse() * p)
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
                let q = s.xf.a() * Point::new(bx.x0 + bx.width() * c as f64 / (m.cols - 1) as f64, bx.y0 + bx.height() * r as f64 / (m.rows - 1) as f64);
                let d = q.distance(p);
                if d <= tol.max(1e-9) * 3.0 && best.map(|b| d < b.1).unwrap_or(true) {
                    best = Some(((c, r), d));
                }
            }
        }
        best.map(|b| b.0)
    }

    /// What the new tools draw over the canvas: the 3-point preview, the connector being drawn,
    /// mesh nodes, envelope and perspective handles, page handles and the table cell.
    pub fn overlays_extra(&self, painter: &egui::Painter, view: egui::Rect) {
        let Some(tab) = self.tab() else { return };
        let pal = self.pal;
        let accent = pal.accent;
        let line = Stroke::new(1.2, accent);
        let handle = |p: Pos2, on: bool| {
            let r = egui::Rect::from_center_size(p, egui::Vec2::splat(9.0));
            painter.rect_filled(r, 2.0, if on { accent } else { Color32::WHITE });
            painter.rect_stroke(r, 2.0, Stroke::new(1.2, accent), egui::StrokeKind::Inside);
        };
        // The Outline and Node tools show a variable-width line's points: a bar across the line
        // with a round handle at each edge.
        if matches!(self.tool(), Tool::Outline | Tool::Node) {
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
            Drag::Connect { page, style, a, cur, .. } => {
                let xa = xf_to_screen(tab, view, *page);
                let c = ConnectorData { style: *style, a: [a.x, a.y], b: [cur.x, cur.y], from: None, to: None };
                let mut pts = vec![];
                kurbo::flatten(c.path().elements().iter().copied(), 0.5, |el| match el {
                    kurbo::PathEl::MoveTo(q) | kurbo::PathEl::LineTo(q) => pts.push(pt(xa * q)),
                    _ => {}
                });
                painter.add(egui::Shape::line(pts, Stroke::new(1.6, accent)));
                painter.circle_filled(pt(xa * *a), 4.0, accent);
            }
            _ => {}
        }
        let tool = self.tool();
        // Mesh nodes.
        if tool == Tool::Mesh {
            for id in &tab.sel {
                let Some(n) = tab.doc.get(*id) else { continue };
                let Kind::Shape(s) = &n.kind else { continue };
                let Paint::Mesh(m) = &s.fill else { continue };
                let Some(page) = tab.page_of(*id) else { continue };
                let a = xf_to_screen(tab, view, page) * s.xf.a();
                let bx = s.local_bounds();
                let at = |c: usize, r: usize| pt(a * Point::new(bx.x0 + bx.width() * c as f64 / (m.cols - 1) as f64, bx.y0 + bx.height() * r as f64 / (m.rows - 1) as f64));
                for r in 0..m.rows {
                    let row: Vec<Pos2> = (0..m.cols).map(|c| at(c, r)).collect();
                    painter.add(egui::Shape::line(row, Stroke::new(1.0, accent.gamma_multiply(0.7))));
                }
                for c in 0..m.cols {
                    let col: Vec<Pos2> = (0..m.rows).map(|r| at(c, r)).collect();
                    painter.add(egui::Shape::line(col, Stroke::new(1.0, accent.gamma_multiply(0.7))));
                }
                for r in 0..m.rows {
                    for c in 0..m.cols {
                        let on = self.mesh_sel == Some((*id, c, r));
                        let q = at(c, r);
                        painter.circle_filled(q, 5.5, crate::theme::to_c32(m.node(c, r)));
                        painter.circle_stroke(q, 5.5, Stroke::new(if on { 2.5 } else { 1.2 }, if on { accent } else { Color32::WHITE }));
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
        // The table cell being edited.
        if let Some((id, r, c)) = self.table_cell {
            if let Some(Node { kind: Kind::Shape(s), .. }) = tab.doc.get(id) {
                if let (Geom::Table(t), Some(page)) = (&s.geom, tab.page_of(id)) {
                    let a = xf_to_screen(tab, view, page) * s.xf.a();
                    let cell = t.cell_rect(r.min(t.rows - 1), c.min(t.cols - 1));
                    let q: Vec<Pos2> = [Point::new(cell.x0, cell.y0), Point::new(cell.x1, cell.y0), Point::new(cell.x1, cell.y1), Point::new(cell.x0, cell.y1)].iter().map(|p| pt(a * *p)).collect();
                    painter.add(egui::Shape::closed_line(q, Stroke::new(2.0, accent)));
                }
            }
        }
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
