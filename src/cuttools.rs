//! The knife drawn freehand and the eraser (TraceDraw's, in Pixelmator's look): a freehand line
//! across objects splits each of them along it; the eraser rubs out the parts of vector objects it
//! crosses (a shape loses that area, a line is cut where it passes), pixels of pictures fade out
//! under it, a click erases one dot and a double click deletes the object.

use crate::app::App;
use crate::model::*;
use crate::theme::{num_field, pslider, section, segmented};
use eframe::egui::{self, RichText};
use kurbo::{BezPath, Point, Rect, Shape as _};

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

/// Where the ray from `p` along `d` leaves the rectangle `r` (p inside it).
fn exit_point(r: Rect, p: Point, d: kurbo::Vec2) -> Point {
    let mut t = f64::INFINITY;
    if d.x > 1e-12 {
        t = t.min((r.x1 - p.x) / d.x);
    } else if d.x < -1e-12 {
        t = t.min((r.x0 - p.x) / d.x);
    }
    if d.y > 1e-12 {
        t = t.min((r.y1 - p.y) / d.y);
    } else if d.y < -1e-12 {
        t = t.min((r.y0 - p.y) / d.y);
    }
    if !t.is_finite() {
        return p;
    }
    p + d * t
}

/// A point's place along the rectangle's edge, clockwise from its top left corner.
fn perimeter_at(r: Rect, p: Point) -> f64 {
    let (w, h) = (r.width(), r.height());
    let e = 1e-6;
    if (p.y - r.y0).abs() < e {
        p.x - r.x0
    } else if (p.x - r.x1).abs() < e {
        w + (p.y - r.y0)
    } else if (p.y - r.y1).abs() < e {
        w + h + (r.x1 - p.x)
    } else {
        2.0 * w + h + (r.y1 - p.y)
    }
}

/// The two sides of a freehand line across the rectangle `r` (which holds the whole line): the
/// line runs on straight past both ends to `r`'s edge, and each side closes along that edge.
fn split_rect(r: Rect, pts: &[Point]) -> Option<[BezPath; 2]> {
    if pts.len() < 2 {
        return None;
    }
    let d0 = (pts[0] - pts[1.min(pts.len() - 1)]).normalize();
    let n = pts.len();
    let d1 = (pts[n - 1] - pts[n - 2]).normalize();
    if !d0.x.is_finite() || !d1.x.is_finite() {
        return None;
    }
    let (e0, e1) = (exit_point(r, pts[0], d0), exit_point(r, pts[n - 1], d1));
    let (t0, t1) = (perimeter_at(r, e0), perimeter_at(r, e1));
    let corners = [(0.0, Point::new(r.x0, r.y0)), (r.width(), Point::new(r.x1, r.y0)), (r.width() + r.height(), Point::new(r.x1, r.y1)), (2.0 * r.width() + r.height(), Point::new(r.x0, r.y1))];
    let per = 2.0 * (r.width() + r.height());
    let mut line = vec![e0];
    line.extend_from_slice(pts);
    line.push(e1);
    // Clockwise from the exit back to the entry, and the other way round.
    let arc = |from: f64, to: f64, clockwise: bool| -> Vec<Point> {
        let span = if clockwise { (to - from).rem_euclid(per) } else { (from - to).rem_euclid(per) };
        let mut cs: Vec<(f64, Point)> = corners
            .iter()
            .filter_map(|(t, c)| {
                let k = if clockwise { (t - from).rem_euclid(per) } else { (from - t).rem_euclid(per) };
                (k > 1e-9 && k < span - 1e-9).then_some((k, *c))
            })
            .collect();
        cs.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
        cs.into_iter().map(|c| c.1).collect()
    };
    let mut a = line.clone();
    a.extend(arc(t1, t0, true));
    let mut b = line;
    b.extend(arc(t1, t0, false));
    Some([polygon(&a), polygon(&b)])
}

/// Each polyline of `b` with fewer points where they lie within `tol` of a straight line
/// (Ramer-Douglas-Peucker).
fn simplify(b: &BezPath, tol: f64) -> BezPath {
    fn rdp(pts: &[Point], tol: f64, out: &mut Vec<Point>) {
        let (a, z) = (pts[0], pts[pts.len() - 1]);
        let mut far = (0, 0.0);
        let d = z - a;
        let len = d.hypot().max(1e-12);
        for (i, p) in pts.iter().enumerate().take(pts.len() - 1).skip(1) {
            let dist = ((*p - a).cross(d) / len).abs();
            if dist > far.1 {
                far = (i, dist);
            }
        }
        if far.1 > tol {
            rdp(&pts[..=far.0], tol, out);
            out.pop();
            rdp(&pts[far.0..], tol, out);
        } else {
            out.push(a);
            out.push(z);
        }
    }
    let mut runs: Vec<Vec<Point>> = vec![];
    for el in b.elements() {
        match el {
            kurbo::PathEl::MoveTo(p) => runs.push(vec![*p]),
            kurbo::PathEl::LineTo(p) => {
                if let Some(r) = runs.last_mut() {
                    r.push(*p);
                }
            }
            _ => {}
        }
    }
    let mut out = BezPath::new();
    for r in runs.into_iter().filter(|r| r.len() >= 2) {
        let mut kept = vec![];
        rdp(&r, tol, &mut kept);
        for (i, p) in kept.iter().enumerate() {
            if i == 0 {
                out.move_to(*p);
            } else {
                out.line_to(*p);
            }
        }
    }
    out
}

/// Even-odd point-in-outline test over flattened contours.
fn inside(cs: &[Vec<[f64; 2]>], p: Point) -> bool {
    let mut odd = false;
    for c in cs {
        let n = c.len();
        for i in 0..n {
            let (a, b) = (c[i], c[(i + 1) % n]);
            if (a[1] > p.y) != (b[1] > p.y) {
                let x = a[0] + (p.y - a[1]) * (b[0] - a[0]) / (b[1] - a[1]);
                if p.x < x {
                    odd = !odd;
                }
            }
        }
    }
    odd
}

impl App {
    /// The freehand knife: each object the line crosses (the chosen ones, or those under it) in
    /// two pieces, one on each side; pictures, texts and groups as two clipping frames.
    pub(crate) fn knife_free(&mut self, page: usize, pts: &[Point]) {
        let Some(tab) = self.tab() else { return };
        let line_box = pts.iter().fold(Rect::from_points(pts[0], pts[0]), |r, p| r.union_pt(*p));
        let ids: Vec<u64> = if tab.sel.is_empty() {
            tab.pages().get(page).map(|pg| pg.layers.iter().filter(|l| l.visible && !l.locked).flat_map(|l| l.children.iter()).filter(|c| c.visible && !c.locked && c.page_bounds().is_some_and(|b| b.intersect(line_box.inflate(1.0, 1.0)).area() > 0.0)).map(|c| c.id).collect()).unwrap_or_default()
        } else {
            tab.sel.clone()
        };
        let mut all = line_box;
        for id in &ids {
            if let Some(b) = tab.doc.get(*id).and_then(|n| n.page_bounds()) {
                all = all.union(b);
            }
        }
        let Some(halves) = split_rect(all.inflate(20.0, 20.0), pts) else { return };
        let cutter: Vec<Vec<[f64; 2]>> = crate::booleans::flatten(&halves[0]);
        let mut cuts: Vec<(u64, Vec<Node>)> = vec![];
        for id in &ids {
            let Some(n) = tab.doc.get(*id) else { continue };
            let Some(bounds) = n.page_bounds() else { continue };
            let shape_like = matches!(&n.kind, Kind::Shape(s) if !s.frame && n.children.is_empty() && !matches!(s.geom, Geom::Table(_) | Geom::Chart(_) | Geom::Diagram(_) | Geom::Pack(_) | Geom::Code(_) | Geom::Math(_)));
            let outline = if shape_like { crate::booleans::node_contours(n) } else { Some(crate::booleans::flatten(&bounds.to_path(0.1))) };
            let Some(c) = outline else { continue };
            let a = crate::booleans::run(crate::booleans::BoolOp::Intersect, &[c.clone(), cutter.clone()]);
            let b = crate::booleans::run(crate::booleans::BoolOp::Subtract, &[c.clone(), cutter.clone()]);
            let (Some(pa), Some(pb)) = (a.into_iter().find(|p| !p.elements().is_empty()), b.into_iter().find(|p| !p.elements().is_empty())) else { continue };
            let pieces = if shape_like {
                [pa, pb]
                    .iter()
                    .map(|p| {
                        let mut piece = n.clone();
                        if let Kind::Shape(s) = &mut piece.kind {
                            s.geom = Geom::Path(VPath::from_bez(p));
                            s.xf = Xf::default();
                        }
                        piece
                    })
                    .collect()
            } else {
                [pa, pb]
                    .iter()
                    .map(|p| {
                        let mut f = Node::new(0, &format!("{} (corte)", n.name), Kind::Shape(ShapeData { geom: Geom::Path(VPath::from_bez(p)), fill: Paint::None, stroke: StrokeStyle::default(), xf: Xf::default(), frame: true }));
                        f.children = vec![n.clone()];
                        f
                    })
                    .collect()
            };
            cuts.push((*id, pieces));
        }
        if cuts.is_empty() {
            let now = self.graph.now;
            self.notify("La línea no cruza ningún objeto.", now);
            return;
        }
        self.edit("Cortar con la cuchilla", |t| {
            let mut chosen = vec![];
            for (id, pieces) in cuts {
                let Some(path) = t.doc.find(id) else { continue };
                let fresh: Vec<Node> = pieces
                    .into_iter()
                    .map(|mut p| {
                        fn renumber(doc: &mut Document, n: &mut Node) {
                            n.id = doc.new_id();
                            for k in &mut n.children {
                                renumber(doc, k);
                            }
                        }
                        renumber(&mut t.doc, &mut p);
                        p
                    })
                    .collect();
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

    /// The eraser's outline along `pts` (page units): the nib moved along the line, or one dot.
    fn eraser_area(&self, pts: &[Point]) -> Option<BezPath> {
        let w = self.eraser_size.max(0.1);
        let single = pts.len() < 2 || pts.windows(2).all(|p| p[0].distance(p[1]) < 1e-6);
        if single {
            let c = *pts.first()?;
            return Some(if self.eraser_square { Rect::from_center_size(c, (w, w)).to_path(0.1) } else { kurbo::Circle::new(c, w / 2.0).to_path(0.05) });
        }
        let mut pb = tiny_skia::PathBuilder::new();
        for (i, p) in pts.iter().enumerate() {
            if i == 0 {
                pb.move_to(p.x as f32, p.y as f32);
            } else {
                pb.line_to(p.x as f32, p.y as f32);
            }
        }
        let path = pb.finish()?;
        let st = tiny_skia::Stroke {
            width: w as f32,
            line_cap: if self.eraser_square { tiny_skia::LineCap::Square } else { tiny_skia::LineCap::Round },
            line_join: if self.eraser_square { tiny_skia::LineJoin::Miter } else { tiny_skia::LineJoin::Round },
            ..Default::default()
        };
        let out = path.stroke(&st, 1.0)?;
        Some(crate::strokes::skia_to_bez(&out))
    }

    /// The eraser dragged along `pts` (or clicked): what it crosses goes.
    pub(crate) fn erase_along(&mut self, page: usize, pts: &[Point]) {
        let Some(area) = self.eraser_area(pts) else { return };
        let ab = area.bounding_box();
        // Flattened and merged into one outline (a stroke's outline overlaps itself).
        let raw = crate::booleans::flatten(&area);
        let merged = crate::booleans::run(crate::booleans::BoolOp::Add, &[raw.clone(), vec![]]);
        let eraser: Vec<Vec<[f64; 2]>> = merged.first().map(crate::booleans::flatten).filter(|c| !c.is_empty()).unwrap_or(raw);
        let Some(tab) = self.tab() else { return };
        let ids: Vec<u64> = if !tab.sel.is_empty() {
            tab.sel.clone()
        } else {
            tab.pages().get(page).map(|pg| pg.layers.iter().filter(|l| l.visible && !l.locked).flat_map(|l| l.children.iter()).filter(|c| c.visible && !c.locked && c.page_bounds().is_some_and(|b| b.intersect(ab).area() > 0.0)).map(|c| c.id).collect()).unwrap_or_default()
        };
        // Groups: the objects inside them.
        let mut ids: Vec<u64> = ids;
        let mut i = 0;
        while i < ids.len() {
            if let Some(n) = tab.doc.get(ids[i]).filter(|n| matches!(n.kind, Kind::Group)) {
                let kids: Vec<u64> = n.children.iter().filter(|c| c.visible && !c.locked).map(|c| c.id).collect();
                ids.remove(i);
                ids.extend(kids);
            } else {
                i += 1;
            }
        }
        // What each object becomes (None: it's all gone).
        let mut changes: Vec<(u64, Option<Node>)> = vec![];
        let (hard, strength) = (self.eraser_hardness.clamp(0.0, 1.0), self.eraser_strength.clamp(0.0, 1.0));
        for id in ids {
            let Some(n) = tab.doc.get(id) else { continue };
            if n.locked || !n.page_bounds().is_some_and(|b| b.intersect(ab).area() > 0.0) {
                continue;
            }
            match &n.kind {
                Kind::Shape(s) if !s.frame && n.children.is_empty() && matches!(s.geom, Geom::Rect { .. } | Geom::Ellipse { .. } | Geom::Polygon { .. } | Geom::Preset { .. } | Geom::Path(_)) => {
                    let mut bez = s.geom.to_bez();
                    bez.apply_affine(s.xf.a());
                    let closed = bez.elements().iter().any(|e| matches!(e, kurbo::PathEl::ClosePath));
                    if closed || !s.fill.is_none() {
                        // A shape loses the area rubbed out.
                        let Some(c) = crate::booleans::node_contours(n) else { continue };
                        let res = crate::booleans::run(crate::booleans::BoolOp::Subtract, &[c, eraser.clone()]);
                        let left = res.into_iter().find(|p| !p.elements().is_empty());
                        changes.push((
                            id,
                            left.map(|p| {
                                let mut m = n.clone();
                                if let Kind::Shape(ms) = &mut m.kind {
                                    ms.geom = Geom::Path(VPath::from_bez(&p));
                                    ms.xf = Xf::default();
                                }
                                m
                            }),
                        ));
                    } else {
                        // A line is cut where the eraser passes: its pieces outside it stay.
                        let mut out = BezPath::new();
                        let mut run: Vec<Point> = vec![];
                        let mut flush = |run: &mut Vec<Point>, out: &mut BezPath| {
                            if run.len() >= 2 {
                                for (i, p) in run.iter().enumerate() {
                                    if i == 0 {
                                        out.move_to(*p);
                                    } else {
                                        out.line_to(*p);
                                    }
                                }
                            }
                            run.clear();
                        };
                        kurbo::flatten(bez.elements().iter().copied(), 0.1, |el| match el {
                            kurbo::PathEl::MoveTo(p) => {
                                flush(&mut run, &mut out);
                                if !inside(&eraser, p) {
                                    run.push(p);
                                }
                            }
                            kurbo::PathEl::LineTo(p) => {
                                // Long steps are walked in short ones, so the cut is where the
                                // eraser's edge is.
                                let from = run.last().copied();
                                let steps = from.map(|f| (f.distance(p) / 0.5).ceil().max(1.0) as usize).unwrap_or(1);
                                for k in 1..=steps {
                                    let q = from.map(|f| f.lerp(p, k as f64 / steps as f64)).unwrap_or(p);
                                    if inside(&eraser, q) {
                                        flush(&mut run, &mut out);
                                    } else {
                                        run.push(q);
                                    }
                                }
                            }
                            _ => {}
                        });
                        flush(&mut run, &mut out);
                        let simplified = simplify(&out, 0.15);
                        changes.push((
                            id,
                            (!simplified.elements().is_empty()).then(|| {
                                let mut m = n.clone();
                                if let Kind::Shape(ms) = &mut m.kind {
                                    ms.geom = Geom::Path(VPath::from_bez(&simplified));
                                    ms.xf = Xf::default();
                                }
                                m
                            }),
                        ));
                    }
                }
                Kind::Pixel(px) => {
                    // A picture: its pixels under the nib fade out (hardness: how much of the
                    // nib erases fully; strength: how much of each pixel goes at most).
                    let inv = px.xf.a().inverse();
                    let scale = px.xf.a().determinant().abs().sqrt().max(1e-9);
                    let r = (self.eraser_size / 2.0 / scale).max(0.5);
                    let mut m = n.clone();
                    let Kind::Pixel(mp) = &mut m.kind else { continue };
                    let pm = std::sync::Arc::make_mut(&mut mp.raster.0);
                    let (w, h) = (pm.width() as i64, pm.height() as i64);
                    let mut cover = vec![0f32; (w * h) as usize];
                    let local: Vec<Point> = pts.iter().map(|p| inv * *p).collect();
                    let seg_pts: Vec<Point> = if local.len() < 2 {
                        local.clone()
                    } else {
                        let mut v = vec![];
                        for s in local.windows(2) {
                            let steps = (s[0].distance(s[1]) / (r * 0.25).max(0.5)).ceil().max(1.0) as usize;
                            for k in 0..steps {
                                v.push(s[0].lerp(s[1], k as f64 / steps as f64));
                            }
                        }
                        v.push(*local.last().unwrap_or(&Point::ZERO));
                        v
                    };
                    for c in seg_pts {
                        let (x0, x1) = (((c.x - r).floor() as i64).max(0), ((c.x + r).ceil() as i64).min(w - 1));
                        let (y0, y1) = (((c.y - r).floor() as i64).max(0), ((c.y + r).ceil() as i64).min(h - 1));
                        for y in y0..=y1 {
                            for x in x0..=x1 {
                                let (dx, dy) = (x as f64 + 0.5 - c.x, y as f64 + 0.5 - c.y);
                                let d = if self.eraser_square { dx.abs().max(dy.abs()) } else { (dx * dx + dy * dy).sqrt() } / r;
                                if d > 1.0 {
                                    continue;
                                }
                                let k = if d <= hard as f64 { 1.0 } else { (1.0 - (d - hard as f64) / (1.0 - hard as f64).max(1e-6)) as f32 };
                                let i = (y * w + x) as usize;
                                cover[i] = cover[i].max(k.clamp(0.0, 1.0));
                            }
                        }
                    }
                    let px_data = pm.pixels_mut();
                    for (i, c) in cover.iter().enumerate() {
                        if *c > 0.0 {
                            let keep = 1.0 - strength * c;
                            let p = px_data[i];
                            let f = |v: u8| ((v as f32) * keep + 0.5) as u8;
                            px_data[i] = tiny_skia::PremultipliedColorU8::from_rgba(f(p.red()), f(p.green()), f(p.blue()), f(p.alpha())).unwrap_or(p);
                        }
                    }
                    changes.push((id, Some(m)));
                }
                _ => {}
            }
        }
        if changes.is_empty() {
            return;
        }
        self.edit("Borrar", |t| {
            for (id, n) in changes {
                match n {
                    Some(n) => crate::tools::replace_node(&mut t.doc, id, n),
                    None => {
                        crate::ops::remove_nodes(&mut t.doc, &[id]);
                        t.sel.retain(|s| *s != id);
                    }
                }
            }
        });
    }

    /// A double click with the eraser: the object under it goes whole.
    pub(crate) fn eraser_delete(&mut self, page: usize, p: Point) {
        let Some(tab) = self.tab() else { return };
        let tol = 4.0 / tab.zoom;
        let Some(id) = tab.pages().get(page).and_then(|pg| crate::tools::hit_test(pg, p, tol, false)) else { return };
        self.edit("Eliminar objeto", |t| {
            crate::ops::remove_nodes(&mut t.doc, &[id]);
            t.sel.retain(|s| *s != id);
        });
    }

    /// The freehand knife's line and the eraser's trail while they're drawn.
    pub(crate) fn paint_cut_trails(&self, painter: &egui::Painter) {
        let Some(tab) = self.tab() else { return };
        match &self.drag {
            crate::tools::Drag::KnifeFree { page, pts } if pts.len() >= 2 => {
                let line: Vec<egui::Pos2> = pts.iter().map(|p| crate::canvas::page_to_screen(tab, self.canvas_rect, *page, *p)).collect();
                painter.add(egui::Shape::line(line.clone(), egui::Stroke::new(2.0, egui::Color32::WHITE)));
                painter.add(egui::Shape::line(line, egui::Stroke::new(1.0, self.pal.accent)));
            }
            crate::tools::Drag::Erase { page, pts } => {
                let w = (self.eraser_size * tab.zoom) as f32;
                let line: Vec<egui::Pos2> = pts.iter().map(|p| crate::canvas::page_to_screen(tab, self.canvas_rect, *page, *p)).collect();
                let c = egui::Color32::from_rgba_unmultiplied(255, 90, 90, 90);
                if line.len() >= 2 {
                    painter.add(egui::Shape::line(line.clone(), egui::Stroke::new(w, c)));
                }
                for p in [line.first(), line.last()].into_iter().flatten() {
                    if self.eraser_square {
                        painter.rect_filled(egui::Rect::from_center_size(*p, egui::Vec2::splat(w)), 0.0, c);
                    } else {
                        painter.circle_filled(*p, w / 2.0, c);
                    }
                }
            }
            _ => {}
        }
        // The eraser's nib under the pointer.
        if self.tool() == crate::tools::Tool::VEraser {
            if let Some((page, p)) = self.cursor_pt {
                let s = crate::canvas::page_to_screen(tab, self.canvas_rect, page, p);
                let w = (self.eraser_size * tab.zoom) as f32;
                let st = egui::Stroke::new(1.0, self.pal.accent);
                if self.eraser_square {
                    painter.rect_stroke(egui::Rect::from_center_size(s, egui::Vec2::splat(w)), 0.0, st, egui::StrokeKind::Middle);
                } else {
                    painter.circle_stroke(s, w / 2.0, st);
                }
            }
        }
    }

    /// The knife's options: a straight line between two points, or freehand.
    pub(crate) fn knife_options(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal;
        section(ui, &pal, "Cuchilla", None, |ui| {
            let w = ui.available_width();
            segmented(ui, &pal, &mut self.knife_free, &[(false, "Recta"), (true, "Libre")], w);
            ui.add(egui::Label::new(RichText::new(if self.knife_free { "Arrastra una línea a mano alzada a través de los objetos para cortarlos a lo largo de ella." } else { "Arrastra una línea recta entre dos puntos a través de los objetos para cortarlos en dos. Un clic sobre una curva la corta ahí." }).size(11.0).color(pal.muted)).wrap());
        });
    }

    /// The eraser's options (TraceDraw's): its thickness and nib, and for pictures its hardness
    /// and strength.
    pub(crate) fn eraser_options(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal;
        section(ui, &pal, "Borrador", None, |ui| {
            let w = ui.available_width();
            ui.horizontal(|ui| {
                ui.label("Grosor");
                num_field!(ui, &mut self.eraser_size, 0.5..=500.0, ui.add(egui::DragValue::new(&mut self.eraser_size).range(0.5..=500.0).speed(0.2).max_decimals(1).suffix(" pt")));
            });
            ui.label(RichText::new("Punta").size(11.5).color(pal.muted));
            segmented(ui, &pal, &mut self.eraser_square, &[(false, "Redonda"), (true, "Cuadrada")], w);
            ui.label(RichText::new("En imágenes").size(11.5).color(pal.muted));
            let mut hd = self.eraser_hardness * 100.0;
            if pslider(ui, "Dureza", &mut hd, 0.0..=100.0, " %", 0, false).on_hover_text("Cuánto de la punta borra del todo antes de que su borde se desvanezca (0 %: todo borde suave)").changed() {
                self.eraser_hardness = hd / 100.0;
            }
            let mut st = self.eraser_strength * 100.0;
            if pslider(ui, "Intensidad", &mut st, 0.0..=100.0, " %", 0, false).on_hover_text("Cuánto de cada píxel se lleva como mucho (100 %: lo deja transparente)").changed() {
                self.eraser_strength = st / 100.0;
            }
            ui.add(egui::Label::new(RichText::new("Arrastra sobre un objeto para borrar lo que cruzas; un clic borra un punto; doble clic elimina el objeto entero.").size(11.0).color(pal.muted)).wrap());
        });
    }
}
