//! The corner editor («Editor de esquinas», in the arrowhead editor's look and ways): a
//! rectangle's corner, large, cut by the corner kind being made — the nodes and handles of its
//! profile are dragged, and it can repeat across the corner or be mirrored. It starts from any
//! corner kind (built in or the document's own) or from a path chosen on the Lienzo; the result
//! is kept in the document by name (it shows in every list of corner kinds) and goes on the
//! chosen rectangles.

use crate::app::App;
use crate::model::*;
use crate::theme::Tip;
use eframe::egui::{self, Color32, Pos2, Rect, RichText, Sense, Stroke, Vec2};
use kurbo::{Affine, BezPath, Point};

/// The editor's state (a dialog).
#[derive(Clone, Debug)]
pub struct CornerEdit {
    /// The corner being made: its profile in the corner's frame (from (1, 0) on the side coming
    /// in to (0, 1) on the side going out), how many times it repeats and whether it's mirrored.
    pub corner: CustomCorner,
    /// As it started («Restablecer»).
    pub start: CustomCorner,
    /// What it started from (empty once its nodes have been moved).
    pub from: String,
    /// The node chosen.
    pub sel: Option<usize>,
    /// The point dragged: node, and 0 its anchor, 1 its incoming handle, 2 its outgoing one.
    pub drag: Option<(usize, u8)>,
    pub name: String,
    /// How far the view was moved by dragging its empty space (screen points), and whether it is
    /// being moved now.
    pub pan: [f32; 2],
    pub panning: bool,
}

impl CornerEdit {
    pub fn new(corner: CustomCorner, from: String) -> CornerEdit {
        let name = if corner.name.trim().is_empty() { "Mi esquina".into() } else { corner.name.clone() };
        CornerEdit { start: corner.clone(), corner, from, sel: None, drag: None, name, pan: [0.0; 2], panning: false }
    }
}

/// A corner kind ready to edit: its profile once across the corner (with few nodes) and how many
/// times it repeats; the document's own keep their name and mirroring.
pub fn editable(k: CornerKind) -> CustomCorner {
    if let CornerKind::Custom(id, _) = k {
        if let Some(c) = custom_corner(id) {
            let mut cc = c.corner.clone();
            cc.name = c.name.to_string();
            return cc;
        }
    }
    let (p, n) = corner_period(k);
    // The ornaments drawn through many points: fitted with few curves to drag.
    let fitted = crate::curvefit::fit(&p, 0.001);
    let p = if crate::curvefit::node_count(&fitted) < crate::curvefit::node_count(&p) { fitted } else { p };
    CustomCorner { name: String::new(), path: VPath::from_bez(&p), repeat: n, mirror: false }
}

/// «Tipo de esquina» with the corner editor's button beside it; true when it's clicked.
pub fn corner_kind_title(ui: &mut egui::Ui, pal: &crate::theme::Pal) -> bool {
    let mut open = false;
    ui.horizontal(|ui| {
        ui.label(RichText::new("Tipo de esquina").size(11.0).color(pal.muted));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            open = crate::theme::icon_button(ui, pal, "square-pen", 20.0, false, "Editor de esquinas: tipos de esquina nuevos con trazados del Lienzo, o los que hay, cambiados").clicked();
        });
    });
    open
}

/// The corner's own frame shown as a rectangle's top left corner: `x` (along the side coming
/// in) down its left side, `y` along its top side, in radii.
fn view() -> Affine {
    Affine::new([0.0, 1.0, 1.0, 0.0, 0.0, 0.0])
}

/// Where the profile's nodes show: on its first copy across the corner, mirrored when it is.
fn node_place(c: &CustomCorner) -> Affine {
    let n = if c.repeat >= 2 { c.repeat.min(10) as f64 } else { 1.0 };
    let first = Affine::new([1.0 / n, 0.0, 0.0, 1.0 / n, 1.0 - 1.0 / n, 0.0]);
    let m = if c.mirror { view() } else { Affine::IDENTITY };
    view() * first * m
}

/// How the corner cuts the rectangle, in the view's units (see `view`).
fn shown_profile(c: &CustomCorner) -> BezPath {
    view() * c.profile(c.default_shape()).unwrap_or_else(|| corner_profile(CornerKind::Bevel))
}

/// A rectangle's outline with every corner cut by `prof` (in the corner's frame), `rad` big.
fn rect_with(r: kurbo::Rect, rad: f64, prof: &BezPath) -> BezPath {
    let mut b = BezPath::new();
    for (i, (p, u, v)) in corner_frames(r).iter().enumerate() {
        let a = *p + *u * rad;
        if i == 0 {
            b.move_to(a);
        } else {
            b.line_to(a);
        }
        let at = Affine::new([u.x * rad, u.y * rad, v.x * rad, v.y * rad, p.x, p.y]);
        for el in prof.elements().iter().skip(1) {
            b.push(at * *el);
        }
    }
    b.close_path();
    b
}

/// A rectangle with its corners cut by `prof`, outlined in `r` (as the corner tiles show them).
fn paint_rect_with(p: &egui::Painter, r: Rect, prof: &BezPath, ink: Color32, width: f32) {
    let g = kurbo::Rect::new(0.0, 0.0, r.width() as f64, r.height() as f64);
    let rad = (g.height() * 0.36).min(g.width() * 0.3);
    let path = rect_with(g, rad, prof);
    let mut pts: Vec<Pos2> = vec![];
    kurbo::flatten(path.elements().iter().copied(), 0.2, |el| {
        if let kurbo::PathEl::MoveTo(q) | kurbo::PathEl::LineTo(q) = el {
            pts.push(r.min + Vec2::new(q.x as f32, q.y as f32));
        }
    });
    p.add(egui::Shape::closed_line(pts, Stroke::new(width, ink)));
}

/// A small rectangle with its corners cut by `prof`, for lists.
fn profile_tile(ui: &mut egui::Ui, prof: &BezPath, size: Vec2, ink: Color32) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(size, Sense::click());
    paint_rect_with(ui.painter(), r.shrink2(Vec2::new(4.0, 2.0)), prof, ink, 1.3);
    resp
}

impl App {
    /// A corner from the path chosen on the Lienzo (any figure but a rectangle), as the editor
    /// starts from it.
    fn chosen_path_corner(&self) -> Option<CustomCorner> {
        let tab = self.tab()?;
        tab.selected().iter().find_map(|n| match &n.kind {
            Kind::Shape(s) if !matches!(s.geom, Geom::Rect { .. } | Geom::Table(_) | Geom::Chart(_) | Geom::Diagram(_) | Geom::Pack(_) | Geom::Code(_) | Geom::Math(_) | Geom::Dim(_)) => CustomCorner::from_path("", &(s.xf.a() * s.geom.to_bez())),
            _ => None,
        })
    }

    /// Opens the corner editor: on the path chosen on the Lienzo, else on the chosen rectangle's
    /// corner kind, else on the one the next rectangles get.
    pub(crate) fn open_corner_editor(&mut self) {
        let (corner, from) = match self.chosen_path_corner() {
            Some(c) => (c, "Trazado elegido".to_string()),
            None => {
                let chosen = self.tab().and_then(|t| {
                    t.selected().iter().find_map(|n| match &n.kind {
                        Kind::Shape(ShapeData { geom: Geom::Rect { ck, .. }, .. }) => Some(ck.map(|k| k[0]).unwrap_or(CornerKind::Rounded)),
                        _ => None,
                    })
                });
                let k = chosen.unwrap_or(self.shape_opts.corner);
                (editable(k), k.name().to_string())
            }
        };
        self.dialog = Some(crate::dialogs::Dialog::Corner(Box::new(CornerEdit::new(corner, from))));
    }

    /// Keeps a corner kind in the document by name (one with the same name is replaced, and the
    /// rectangles that had it take the new one); returns its kind for rectangles.
    pub(crate) fn keep_corner(&mut self, c: CustomCorner) -> CornerKind {
        let kind = c.kind();
        let new_id = c.id();
        let counts = c.repeat >= 2;
        let fresh = c.default_shape();
        self.edit("Guardar tipo de esquina", |t| {
            let l = &mut t.doc.library.corners;
            let old = l.iter().position(|x| x.name == c.name).map(|i| std::mem::replace(&mut l[i], c.clone()));
            if old.is_none() {
                l.push(c.clone());
            }
            let Some(old) = old else { return };
            let old_id = old.id();
            if old_id == new_id {
                return;
            }
            let same_way = (old.repeat >= 2) == counts;
            let mut swap = |n: &mut Node| {
                if let Kind::Shape(ShapeData { geom: Geom::Rect { ck: Some(kinds), .. }, .. }) = &mut n.kind {
                    for k in kinds.iter_mut() {
                        if let CornerKind::Custom(id, v) = *k {
                            if id == old_id {
                                *k = CornerKind::Custom(new_id, if same_way { v } else { fresh });
                            }
                        }
                    }
                }
            };
            for p in t.doc.pages.iter_mut().chain(t.doc.masters.iter_mut()) {
                for l in &mut p.layers {
                    l.walk_mut(&mut swap);
                }
            }
            for s in &mut t.doc.symbols {
                for n in &mut s.nodes {
                    n.walk_mut(&mut swap);
                }
            }
        });
        kind
    }

    /// Puts a corner kind on the chosen rectangles (on their chosen corners, when each has its
    /// own and some are chosen) and on the next ones drawn.
    pub(crate) fn put_corner_kind(&mut self, k: CornerKind) {
        self.shape_opts.corner = k;
        let Some(tab) = self.tab() else { return };
        let ids: Vec<u64> = tab.selected().iter().filter(|n| matches!(&n.kind, Kind::Shape(ShapeData { geom: Geom::Rect { .. }, .. }))).map(|n| n.id).collect();
        if ids.is_empty() {
            return;
        }
        let chosen = self.corner_sel.clone();
        self.edit("Tipo de esquina", |t| {
            for id in &ids {
                if let Some(Node { kind: Kind::Shape(ShapeData { geom: Geom::Rect { ck, rc, .. }, .. }), .. }) = t.doc.get_mut(*id) {
                    let mine: Vec<usize> = chosen.iter().filter(|c| c.0 == *id).map(|c| c.1 % 4).collect();
                    let mut nk = ck.unwrap_or([CornerKind::Rounded; 4]);
                    if rc.is_some() && !mine.is_empty() {
                        for i in mine {
                            nk[i] = k;
                        }
                    } else {
                        nk = [k; 4];
                    }
                    *ck = Some(nk);
                }
            }
        });
    }

    /// The editor's window; true when it closes.
    pub(crate) fn dialog_corner(&mut self, ui: &mut egui::Ui, ed: &mut CornerEdit, escape: bool) -> bool {
        let pal = self.pal;
        let lib = self.tab().map(|t| t.doc.library.clone()).unwrap_or_default();
        let mut close = escape;
        // The options' height (from the frame before): the view sits in the middle of it.
        let col_key = egui::Id::new("corner-editor-options-h");
        let col_h: f32 = ui.data(|d| d.get_temp(col_key)).unwrap_or(230.0);
        ui.horizontal_top(|ui| {
            // A rectangle's corner, large: nodes and handles are dragged, its empty space moves
            // the view.
            ui.vertical(|ui| {
                ui.add_space(((col_h - 230.0) / 2.0).max(0.0));
                let (r, resp) = ui.allocate_exact_size(Vec2::new(300.0, 230.0), Sense::click_and_drag());
                self.corner_canvas(ui, r, &resp, ed);
                resp.tip("Arrastra los nodos (cuadrados) y sus manejadores (círculos); el punto naranja es la esquina del rectángulo.");
            });
            ui.add_space(10.0);
            ui.vertical(|ui| {
                ui.set_width(240.0);
                let top = ui.cursor().top();
                ui.label(RichText::new("Empezar desde").size(11.0).color(pal.muted));
                let chosen = self.chosen_path_corner();
                let mut pick: Option<(CustomCorner, String)> = None;
                crate::theme::combo("corner-from").width(220.0).selected_text(if ed.from.is_empty() { "Personalizada".to_string() } else { ed.from.clone() }).show_ui(ui, |ui| {
                    if let Some(c) = &chosen {
                        ui.horizontal(|ui| {
                            let pic = profile_tile(ui, &c.base(), Vec2::new(54.0, 20.0), pal.ink);
                            if ui.selectable_label(ed.from == "Trazado elegido", "Trazado elegido").clicked() || pic.clicked() {
                                pick = Some((c.clone(), "Trazado elegido".into()));
                            }
                        });
                    }
                    for k in CornerKind::offered(&lib) {
                        ui.horizontal(|ui| {
                            let pic = profile_tile(ui, &corner_profile(k), Vec2::new(54.0, 20.0), pal.ink);
                            if ui.selectable_label(ed.from == k.name(), k.name()).clicked() || pic.clicked() {
                                pick = Some((editable(k), k.name().to_string()));
                            }
                        });
                    }
                });
                if let Some((c, from)) = pick {
                    if !c.name.trim().is_empty() {
                        ed.name = c.name.clone();
                    }
                    ed.corner = c;
                    ed.start = ed.corner.clone();
                    ed.from = from;
                    ed.sel = None;
                }
                ui.add_space(4.0);
                let mut n = ed.corner.repeat.max(1) as f32;
                if crate::theme::pslider(ui, "Repeticiones", &mut n, 1.0..=10.0, "", 0, false).tip("Cuántas veces se repite la forma a lo largo de la esquina").changed() {
                    ed.corner.repeat = n.round().clamp(1.0, 10.0) as u8;
                }
                crate::theme::checkbox(ui, &mut ed.corner.mirror, RichText::new("Reflejar").size(12.0)).tip("Los dos lados de la esquina, intercambiados");
                // The whole rectangle with it on its four corners.
                ui.add_space(6.0);
                let (pr, _) = ui.allocate_exact_size(Vec2::new(220.0, 96.0), Sense::hover());
                ui.painter().rect_filled(pr, 8.0, pal.field);
                paint_rect_with(ui.painter(), pr.shrink(14.0), &ed.corner.profile(ed.corner.default_shape()).unwrap_or_default(), pal.ink, 1.5);
                let h = ui.cursor().top() - top;
                ui.data_mut(|d| d.insert_temp(col_key, h));
            });
        });
        // Nodes: add one after the one chosen, take it away, make it a corner or a curve, or
        // start over.
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let count = ed.corner.path.subs.first().map(|s| s.nodes.len()).unwrap_or(0);
            let inner = ed.sel.is_some_and(|i| i > 0 && i + 1 < count);
            if ui.add_enabled(ed.sel.is_some() && count >= 2, egui::Button::new("Añadir nodo")).tip("Un nodo nuevo entre el elegido y el siguiente").clicked() {
                if let (Some(i), Some(sub)) = (ed.sel, ed.corner.path.subs.first_mut()) {
                    let i = i.min(sub.nodes.len() - 2);
                    let (a, b) = (sub.nodes[i], sub.nodes[i + 1]);
                    let pt = |v: [f64; 2]| Point::new(v[0], v[1]);
                    // Halfway along the segment, which keeps its shape.
                    let c = kurbo::CubicBez::new(pt(a.p), pt(a.cout), pt(b.cin), pt(b.p));
                    let (l, r) = kurbo::ParamCurve::subdivide(&c);
                    let arr = |q: Point| [q.x, q.y];
                    let straight = a.cout == a.p && b.cin == b.p;
                    sub.nodes[i].cout = if straight { a.p } else { arr(l.p1) };
                    sub.nodes[i + 1].cin = if straight { b.p } else { arr(r.p2) };
                    let mid = PNode { p: arr(l.p3), cin: if straight { arr(l.p3) } else { arr(l.p2) }, cout: if straight { arr(l.p3) } else { arr(r.p1) }, smooth: !straight, sym: false, connector: false };
                    sub.nodes.insert(i + 1, mid);
                    ed.sel = Some(i + 1);
                    ed.from = String::new();
                }
            }
            if ui.add_enabled(inner && count > 2, egui::Button::new("Quitar nodo")).clicked() {
                if let (Some(i), Some(sub)) = (ed.sel, ed.corner.path.subs.first_mut()) {
                    if i > 0 && i + 1 < sub.nodes.len() {
                        sub.nodes.remove(i);
                    }
                    ed.sel = None;
                    ed.from = String::new();
                }
            }
            if ui.add_enabled(ed.sel.is_some(), egui::Button::new("Esquina / curva")).tip("El nodo elegido pasa de esquina a curva suave y al revés").clicked() {
                if let (Some(i), Some(sub)) = (ed.sel, ed.corner.path.subs.first_mut()) {
                    let n = sub.nodes.len();
                    if i < n {
                        let prev = sub.nodes[i.saturating_sub(1)].p;
                        let next = sub.nodes[(i + 1).min(n - 1)].p;
                        let nd = &mut sub.nodes[i];
                        if nd.smooth || nd.cin != nd.p || nd.cout != nd.p {
                            nd.cin = nd.p;
                            nd.cout = nd.p;
                            nd.smooth = false;
                        } else {
                            // Handles along the line from the node before to the one after (the
                            // ends of the profile only towards the inside).
                            let d = [(next[0] - prev[0]) / 6.0, (next[1] - prev[1]) / 6.0];
                            if i > 0 {
                                nd.cin = [nd.p[0] - d[0], nd.p[1] - d[1]];
                            }
                            if i + 1 < n {
                                nd.cout = [nd.p[0] + d[0], nd.p[1] + d[1]];
                            }
                            nd.smooth = i > 0 && i + 1 < n;
                        }
                        ed.from = String::new();
                    }
                }
            }
            if ui.button("Restablecer").tip("La forma, las repeticiones y el reflejo como al empezar").clicked() {
                ed.corner = ed.start.clone();
                ed.sel = None;
            }
        });
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            ui.label("Nombre");
            ui.add(egui::TextEdit::singleline(&mut ed.name).desired_width(150.0));
            if ui.button("Guardar en el documento").tip("La esquina queda en las listas de tipos de esquina de este documento").clicked() {
                let mut c = ed.corner.clone();
                c.name = if ed.name.trim().is_empty() { "Mi esquina".into() } else { ed.name.trim().to_string() };
                ed.from = c.name.clone();
                self.keep_corner(c);
            }
        });
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            if ui.button("Cancelar").clicked() {
                close = true;
            }
            let apply = ui.add(egui::Button::new(RichText::new("Aplicar").color(Color32::WHITE)).fill(pal.accent)).tip("En los rectángulos elegidos y en los siguientes que dibujes (queda guardada en el documento)");
            if apply.clicked() {
                let mut c = ed.corner.clone();
                c.name = if ed.name.trim().is_empty() { "Mi esquina".into() } else { ed.name.trim().to_string() };
                let k = self.keep_corner(c);
                self.put_corner_kind(k);
                close = true;
            }
        });
        close
    }

    /// The editor's view: a rectangle's corner cut by the profile (as PressCraft draws it), the
    /// square corner it replaces, and the profile's nodes and handles to drag.
    fn corner_canvas(&mut self, ui: &mut egui::Ui, r: Rect, resp: &egui::Response, ed: &mut CornerEdit) {
        let pal = self.pal;
        let p = ui.painter_at(r);
        let bg = if pal.dark { Color32::from_rgb(0x24, 0x24, 0x27) } else { Color32::from_rgb(0xF4, 0xF4, 0xF6) };
        p.rect_filled(r, 10.0, bg);
        if ed.corner.path.subs.is_empty() {
            ed.corner.path.subs.push(SubPath { nodes: vec![PNode::corner(1.0, 0.0), PNode::corner(0.0, 1.0)], closed: false });
        }
        let place = node_place(&ed.corner);
        let prof = shown_profile(&ed.corner);
        // The corner's sides run on far beyond the view.
        const FAR: f64 = 60.0;
        let mut region = BezPath::new();
        region.move_to((0.0, FAR));
        region.line_to((0.0, 1.0));
        for el in prof.elements().iter().skip(1) {
            region.push(*el);
        }
        region.line_to((FAR, 0.0));
        region.line_to((FAR, FAR));
        region.close_path();
        let mut bb = kurbo::Shape::bounding_box(&prof).union_pt(Point::ZERO).union_pt(Point::new(1.25, 1.25));
        // Handles count too, so none is out of the view.
        for n in ed.corner.path.subs.iter().flat_map(|s| s.nodes.iter()) {
            for q in [n.p, n.cin, n.cout] {
                bb = bb.union_pt(place * Point::new(q[0], q[1]));
            }
        }
        // Keep the view still while a point is dragged (it would run away from the pointer).
        let key = ui.id().with("corner-view");
        let view: Option<(f64, Point)> = if ed.drag.is_some() { ui.data(|d| d.get_temp(key)) } else { None };
        let (s, c) = view.unwrap_or_else(|| {
            let s = ((r.width() as f64 - 50.0) / bb.width().max(1e-6)).min((r.height() as f64 - 50.0) / bb.height().max(1e-6));
            (s, bb.center())
        });
        ui.data_mut(|d| d.insert_temp(key, (s, c)));
        // Dragging the empty space moves the view, within its bounds.
        if ed.panning && resp.dragged() {
            let d = resp.drag_delta();
            ed.pan[0] += d.x;
            ed.pan[1] += d.y;
        }
        if resp.drag_stopped() {
            ed.panning = false;
        }
        let base = Affine::translate((r.center().x as f64, r.center().y as f64)) * Affine::scale(s) * Affine::translate(-c.to_vec2());
        let content = base.transform_rect_bbox(bb);
        let limit = |lo: f64, hi: f64, c0: f64, c1: f64| -> (f64, f64) {
            let (a, b) = (lo - c0, hi - c1);
            if a <= b { (a, b) } else { (b, a) }
        };
        let (x0, x1) = limit(r.left() as f64 + 4.0, r.right() as f64 - 4.0, content.x0, content.x1);
        let (y0, y1) = limit(r.top() as f64 + 4.0, r.bottom() as f64 - 4.0, content.y0, content.y1);
        ed.pan[0] = (ed.pan[0] as f64).clamp(x0, x1) as f32;
        ed.pan[1] = (ed.pan[1] as f64).clamp(y0, y1) as f32;
        let to_screen = Affine::translate((ed.pan[0] as f64, ed.pan[1] as f64)) * base;
        let sp = |q: Point| {
            let v = to_screen * q;
            Pos2::new(v.x as f32, v.y as f32)
        };
        // The rectangle's corner drawn as PressCraft draws it: its fill and its line.
        let ppp = ui.ctx().pixels_per_point();
        let (w, h) = (((r.width() * ppp).ceil() as u32).max(1), ((r.height() * ppp).ceil() as u32).max(1));
        if let Some(mut pm) = tiny_skia::Pixmap::new(w, h) {
            let a = Affine::scale(ppp as f64) * Affine::translate((-(r.left() as f64), -(r.top() as f64))) * to_screen;
            let fill = Paint::Solid(if pal.dark { Rgba::hex(0x3F3460) } else { Rgba::hex(0xE6DDFF) });
            let ink = if pal.dark { Rgba::hex(0xE8E8EC) } else { Rgba::hex(0x2C2C30) };
            let rb = kurbo::Shape::bounding_box(&region);
            if let Some(sk) = crate::render::to_skia_path(&region) {
                crate::paints::fill_path(&mut pm, &sk, &region, &fill, rb, a, None);
            }
            crate::strokes::draw(&mut pm, &region, &StrokeStyle::solid(ink, 1.6 / s.max(1e-6)), rb, a, None, true);
            let img = egui::ColorImage::from_rgba_premultiplied([w as usize, h as usize], pm.data());
            let tex = ui.ctx().load_texture("corner-editor", img, egui::TextureOptions::LINEAR);
            p.image(tex.id(), r, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
        }
        // The square corner the cut takes the place of, and the corner itself.
        let guide = Stroke::new(1.0, pal.muted.gamma_multiply(0.8));
        p.add(egui::Shape::dashed_line(&[sp(Point::new(0.0, 1.0)), sp(Point::ZERO), sp(Point::new(1.0, 0.0))], guide, 4.0, 3.0));
        let orange = Color32::from_rgb(0xFF, 0x9F, 0x0A);
        p.circle_filled(sp(Point::ZERO), 4.0, orange);
        // Nodes and handles (the profile's two ends stay on the rectangle's sides).
        let accent = pal.accent;
        let count = ed.corner.path.subs[0].nodes.len();
        let mut targets: Vec<(usize, u8, Pos2)> = vec![];
        for (ni, n) in ed.corner.path.subs[0].nodes.iter().enumerate() {
            let anchor = sp(place * Point::new(n.p[0], n.p[1]));
            for (k, q) in [(1u8, n.cin), (2u8, n.cout)] {
                if q != n.p {
                    let hq = sp(place * Point::new(q[0], q[1]));
                    p.line_segment([anchor, hq], Stroke::new(1.0, accent.gamma_multiply(0.7)));
                    p.circle_filled(hq, 3.5, Color32::WHITE);
                    p.circle_stroke(hq, 3.5, Stroke::new(1.2, accent));
                    targets.push((ni, k, hq));
                }
            }
            let end = ni == 0 || ni + 1 == count;
            let on = ed.sel == Some(ni);
            let rr = Rect::from_center_size(anchor, Vec2::splat(if on { 9.0 } else { 8.0 }));
            p.rect_filled(rr, 1.5, if on { accent } else if end { pal.field } else { Color32::WHITE });
            p.rect_stroke(rr, 1.5, Stroke::new(1.2, accent), egui::StrokeKind::Inside);
            targets.push((ni, 0, anchor));
        }
        // Pressing picks the nearest point; dragging moves it (an anchor takes its handles).
        let press = ui.ctx().input(|i| i.pointer.press_origin());
        if resp.drag_started() || resp.clicked() {
            let at = press.or(resp.interact_pointer_pos());
            let hit = at.and_then(|a| targets.iter().filter(|t| t.2.distance(a) <= 8.0).min_by(|x, y| x.2.distance(a).total_cmp(&y.2.distance(a))).copied());
            match hit {
                Some((ni, k, _)) => {
                    ed.sel = Some(ni);
                    ed.drag = resp.drag_started().then_some((ni, k));
                }
                None => {
                    ed.sel = None;
                    ed.drag = None;
                    // On the empty space, a drag moves the view.
                    ed.panning = resp.drag_started();
                }
            }
        }
        if resp.dragged() && !ed.panning {
            if let (Some((ni, k)), Some(at)) = (ed.drag, resp.interact_pointer_pos()) {
                let inv = (to_screen * place).inverse();
                let q = inv * Point::new(at.x as f64, at.y as f64);
                let end = ni == 0 || ni + 1 == count;
                if let Some(n) = ed.corner.path.subs[0].nodes.get_mut(ni) {
                    match k {
                        // The ends stay where the corner meets the sides.
                        0 if end => {}
                        0 => {
                            let d = [q.x - n.p[0], q.y - n.p[1]];
                            n.p = [q.x, q.y];
                            n.cin = [n.cin[0] + d[0], n.cin[1] + d[1]];
                            n.cout = [n.cout[0] + d[0], n.cout[1] + d[1]];
                        }
                        1 => {
                            n.cin = [q.x, q.y];
                            if n.smooth {
                                n.cout = [2.0 * n.p[0] - q.x, 2.0 * n.p[1] - q.y];
                            }
                        }
                        _ => {
                            n.cout = [q.x, q.y];
                            if n.smooth {
                                n.cin = [2.0 * n.p[0] - q.x, 2.0 * n.p[1] - q.y];
                            }
                        }
                    }
                }
                ed.from = String::new();
            }
        }
        if resp.drag_stopped() {
            ed.drag = None;
        }
    }

    /// PRESSCRAFT_TEST=cornereditor (the corner editor open on a rectangle's own corner) and
    /// =cornercustom (rectangles with the document's own corners, one chosen with its options):
    /// corners made from paths drawn on the Lienzo, which stay beside them.
    pub(crate) fn test_custom_corners(&mut self, editor: bool) {
        self.set_persona(crate::app::Persona::Vector);
        self.set_tool(if editor { crate::tools::Tool::Move } else { crate::tools::Tool::Node });
        let Some(tab) = self.tab_mut() else { return };
        let page = tab.page;
        if let Some(pg) = tab.pages_mut().get_mut(page) {
            for l in &mut pg.layers {
                l.children.clear();
            }
        }
        let svg = |d: &str| BezPath::from_svg(d).unwrap_or_default();
        // A round lobe between two little notches, drawn left to right: what rises above the
        // way from its first end to its last stands out of the corner.
        let lobe_path = svg("M0 0 L7 7 C10 -12 34 -12 37 7 L44 0");
        let wave_path = svg("M0 0 C6 -12 18 -12 22 0 C24 5 28 5 30 0");
        let lobe = CustomCorner::from_path("Lóbulo con muescas", &lobe_path).unwrap_or_default();
        let mut wave = CustomCorner::from_path("Olas", &wave_path).unwrap_or_default();
        wave.repeat = 3;
        tab.doc.library.corners = vec![lobe.clone(), wave.clone()];
        let (k1, k2) = (lobe.kind(), wave.kind());
        let violet = |fill: u32, line: u32| (Paint::Solid(Rgba::hex(fill)), StrokeStyle::solid(Rgba::hex(line), 2.0));
        let mut first = None;
        for (i, (geom, at, colours)) in [
            (Geom::Rect { w: 300.0, h: 200.0, r: 56.0, rc: None, ck: Some([k1; 4]) }, (90.0, 110.0), violet(0xE6DDFF, 0x5A22B8)),
            (Geom::Rect { w: 240.0, h: 170.0, r: 60.0, rc: None, ck: Some([k2; 4]) }, (450.0, 110.0), violet(0xD9F2E6, 0x1E7A4C)),
            (Geom::Rect { w: 240.0, h: 150.0, r: 34.0, rc: None, ck: Some([k1, CornerKind::Rounded, k1, CornerKind::Rounded]) }, (450.0, 330.0), violet(0xFFE8CC, 0xB35C00)),
        ]
        .into_iter()
        .enumerate()
        {
            let id = tab.doc.new_id();
            tab.insert(page, Node::new(id, if i == 1 { "Olas" } else { "Rectángulo" }, Kind::Shape(ShapeData { geom, fill: colours.0, stroke: colours.1, xf: Xf::translate(at.0, at.1), frame: false })));
            first.get_or_insert(id);
        }
        // The paths they were made from.
        for (path, at) in [(lobe_path, (150.0, 420.0)), (wave_path, (150.0, 520.0))] {
            let id = tab.doc.new_id();
            tab.insert(page, Node::new(id, "Trazado", Kind::Shape(ShapeData { geom: Geom::Path(VPath::from_bez(&(Affine::scale(2.5) * path))), fill: Paint::None, stroke: StrokeStyle::solid(Rgba::hex(0x1D1D1F), 2.0), xf: Xf::translate(at.0, at.1), frame: false })));
        }
        tab.sel = first.into_iter().collect();
        tab.touch();
        if editor {
            self.open_corner_editor();
        }
    }
}
