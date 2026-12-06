//! Cutting objects in Draw and Form (the Lienzo stays as it is): «Recortar» keeps what's inside a
//! rectangle of the chosen objects (or of everything under it), as a clipping frame that can be
//! released; the knife («Cuchillo») drawn across objects splits each of them in two along the
//! line — shapes into two shapes with their own outline, pictures, texts and groups into two
//! clipping frames holding a copy each. A click on a curve still cuts the curve there.

use crate::app::App;
use crate::model::*;
use kurbo::{BezPath, Point, Rect, Vec2};

/// The top-level objects of a page a cut works on: the chosen ones, or every visible, unlocked
/// one touching `area` when none is chosen.
fn targets(tab: &crate::app::DocTab, page: usize, area: Rect) -> Vec<u64> {
    if !tab.sel.is_empty() {
        return tab.sel.clone();
    }
    let mut out = vec![];
    if let Some(pg) = tab.pages().get(page) {
        for l in &pg.layers {
            if !l.visible || l.locked {
                continue;
            }
            for c in &l.children {
                if c.visible && !c.locked && c.page_bounds().is_some_and(|b| b.intersect(area).area() > 0.0) {
                    out.push(c.id);
                }
            }
        }
    }
    out
}

/// A copy of a node (and what it holds) with new ids.
fn fresh_copy(doc: &mut Document, n: &Node) -> Node {
    let mut c = n.clone();
    fn renumber(doc: &mut Document, n: &mut Node) {
        n.id = doc.new_id();
        for k in &mut n.children {
            renumber(doc, k);
        }
    }
    renumber(doc, &mut c);
    c
}

/// A closed path of points.
fn polygon(pts: &[Point]) -> BezPath {
    let mut b = BezPath::new();
    for (i, p) in pts.iter().enumerate() {
        if i == 0 {
            b.move_to(*p);
        } else {
            b.line_to(*p);
        }
    }
    b.close_path();
    b
}

/// A clipping frame of `outline` (page units) holding `content`.
fn clip_frame(id: u64, name: &str, outline: &BezPath, content: Vec<Node>) -> Node {
    let mut n = Node::new(id, name, Kind::Shape(ShapeData { geom: Geom::Path(VPath::from_bez(outline)), fill: Paint::None, stroke: StrokeStyle::default(), xf: Xf::default(), frame: true }));
    n.children = content;
    n
}

impl App {
    /// «Recortar» in Draw and Form: the chosen objects (or those under the rectangle) inside a
    /// rectangular clipping frame; the Lienzo keeps its size.
    pub(crate) fn crop_objects(&mut self, page: usize, r: Rect) {
        let Some(tab) = self.tab() else { return };
        let ids = targets(tab, page, r);
        if ids.is_empty() {
            let now = self.graph.now;
            self.notify("No hay objetos bajo el recorte: elige los que quieras recortar o arrastra sobre ellos.", now);
            return;
        }
        self.edit("Recortar objetos", |t| {
            let nodes = crate::ops::remove_nodes(&mut t.doc, &ids);
            let fid = t.doc.new_id();
            let frame = clip_frame(fid, "Recorte", &kurbo::Shape::to_path(&r, 0.1), nodes);
            t.insert(page, frame);
            t.sel = vec![fid];
        });
    }

    /// The knife drawn from `a` to `b` (page units): each object it crosses (the chosen ones, or
    /// any under the line) in two pieces, one on each side of the line.
    pub(crate) fn knife_line(&mut self, page: usize, a: Point, b: Point) {
        let d = b - a;
        if d.hypot() < 1e-6 {
            return;
        }
        let dir = d / d.hypot();
        let left = Vec2::new(dir.y, -dir.x);
        let big = 1.0e5;
        let (p0, p1) = (a - dir * big, b + dir * big);
        let side = |s: f64| polygon(&[p0, p1, p1 + left * big * s, p0 + left * big * s]);
        let halves = [side(1.0), side(-1.0)];
        let line_box = Rect::from_points(a, b).inflate(1.0, 1.0);
        let Some(tab) = self.tab() else { return };
        let ids: Vec<u64> = if tab.sel.is_empty() { targets(tab, page, line_box) } else { tab.sel.clone() };
        // What each object becomes: two shapes, or two frames.
        let mut cuts: Vec<(u64, Vec<Node>)> = vec![];
        let mut fresh_needed = 0usize;
        for id in &ids {
            let Some(n) = tab.doc.get(*id) else { continue };
            let Some(bounds) = n.page_bounds() else { continue };
            // Only what the line actually crosses.
            let crosses = {
                let corners = [Point::new(bounds.x0, bounds.y0), Point::new(bounds.x1, bounds.y0), Point::new(bounds.x1, bounds.y1), Point::new(bounds.x0, bounds.y1)];
                let sides: Vec<bool> = corners.iter().map(|c| (*c - a).dot(left) > 0.0).collect();
                sides.iter().any(|s| *s) && sides.iter().any(|s| !*s)
            };
            if !crosses {
                continue;
            }
            let shape_like = matches!(&n.kind, Kind::Shape(s) if !s.frame && n.children.is_empty() && !matches!(s.geom, Geom::Table(_) | Geom::Chart(_) | Geom::Diagram(_) | Geom::Pack(_) | Geom::Code(_) | Geom::Math(_) | Geom::Dim(_)));
            if shape_like {
                if let Some(c) = crate::booleans::node_contours(n) {
                    let mut pieces = vec![];
                    for h in &halves {
                        let cut = crate::booleans::run(crate::booleans::BoolOp::Intersect, &[c.clone(), crate::booleans::flatten(h)]);
                        if let Some(p) = cut.into_iter().find(|p| !p.elements().is_empty()) {
                            let mut piece = n.clone();
                            if let Kind::Shape(s) = &mut piece.kind {
                                s.geom = Geom::Path(VPath::from_bez(&p));
                                s.xf = Xf::default();
                            }
                            pieces.push(piece);
                        }
                    }
                    if pieces.len() == 2 {
                        fresh_needed += 2;
                        cuts.push((*id, pieces));
                    }
                }
            } else {
                // A picture, a text, a group...: two frames over the halves of its box.
                let boxp = kurbo::Shape::to_path(&bounds.inflate(1.0, 1.0), 0.1);
                let mut frames = vec![];
                for h in &halves {
                    let cut = crate::booleans::run(crate::booleans::BoolOp::Intersect, &[crate::booleans::flatten(&boxp), crate::booleans::flatten(h)]);
                    if let Some(p) = cut.into_iter().find(|p| !p.elements().is_empty()) {
                        frames.push(clip_frame(0, &format!("{} (corte)", n.name), &p, vec![n.clone()]));
                    }
                }
                if frames.len() == 2 {
                    fresh_needed += 2;
                    cuts.push((*id, frames));
                }
            }
        }
        if cuts.is_empty() {
            let now = self.graph.now;
            self.notify("La línea no cruza ningún objeto.", now);
            return;
        }
        let _ = fresh_needed;
        self.edit("Cortar con el cuchillo", |t| {
            let mut chosen = vec![];
            for (id, pieces) in cuts {
                let Some(path) = t.doc.find(id) else { continue };
                // The pieces where the object was, each with new ids (a frame's copy too).
                let fresh: Vec<Node> = pieces.iter().map(|p| fresh_copy(&mut t.doc, p)).collect();
                if let Some((list, i)) = t.doc.siblings_mut(&path) {
                    list.remove(i);
                    for (k, p) in fresh.iter().enumerate() {
                        list.insert(i + k, p.clone());
                    }
                }
                chosen.extend(fresh.iter().map(|p| p.id));
            }
            t.sel = chosen;
        });
    }

    /// A click with the knife on a curve: the curve cut there in two (both pieces chosen).
    pub(crate) fn knife_click(&mut self, page: usize, pt: Point) {
        let Some(tab) = self.tab() else { return };
        let tol = 8.0 / tab.zoom;
        let Some(id) = tab.pages().get(page).and_then(|pg| crate::tools::hit_test(pg, pt, tol, true)) else { return };
        if !matches!(tab.doc.get(id).map(|n| &n.kind), Some(Kind::Shape(_))) {
            return;
        }
        self.edit("Cortar trazado", |t| {
            let Some(mut node) = t.doc.get(id).cloned() else { return };
            let tail = crate::tools::cut_path(&mut node, pt, tol);
            crate::tools::replace_node(&mut t.doc, id, node.clone());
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

    /// The knife's line while it's drawn.
    pub(crate) fn paint_knife(&self, painter: &eframe::egui::Painter) {
        let crate::tools::Drag::KnifeLine { page, start, cur } = &self.drag else { return };
        let Some(tab) = self.tab() else { return };
        let to = |p: Point| crate::canvas::page_to_screen(tab, self.canvas_rect, *page, p);
        let (a, b) = (to(*start), to(*cur));
        painter.line_segment([a, b], eframe::egui::Stroke::new(2.0, eframe::egui::Color32::WHITE));
        painter.line_segment([a, b], eframe::egui::Stroke::new(1.0, self.pal.accent));
        painter.circle_filled(a, 3.0, self.pal.accent);
        painter.circle_filled(b, 3.0, self.pal.accent);
    }
}
