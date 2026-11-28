//! The arrowhead editor (CorelDRAW's Edit Arrowhead, in Pixelmator's look): the line's end with
//! its arrowhead, large, whose nodes and handles are dragged; its size, length and thickness, how
//! far it sits from the end, its turn and lean, mirrored or as an outline. It starts from a
//! built-in arrowhead or one the document keeps; the result goes on the line's start, its end or
//! every node between them (Inkscape's markers), and can be kept in the document by name.

use crate::app::App;
use crate::model::*;
use eframe::egui::{self, Color32, Pos2, Rect, RichText, Sense, Stroke, Vec2};
use kurbo::{Affine, BezPath, Point};

/// The editor's state (a dialog).
#[derive(Clone, Debug)]
pub struct ArrowEdit {
    pub marker: Marker,
    /// Where it goes: 0 the start, 1 the end, 2 the nodes between.
    pub place: u8,
    /// The node chosen (sub-path, node).
    pub sel: Option<(usize, usize)>,
    /// The point dragged: node, and 0 its anchor, 1 its incoming handle, 2 its outgoing one.
    pub drag: Option<(usize, usize, u8)>,
    pub name: String,
    /// How far the view was moved by dragging its empty space (screen points), and whether it is
    /// being moved now.
    pub pan: [f32; 2],
    pub panning: bool,
}

/// More arrowheads than the line's own: a concave one, a half one, a feather and a slim one
/// (in line widths, the tip at 0 pointing right).
pub fn extra_arrows() -> Vec<Marker> {
    let mk = |name: &str, d: &str| Marker { name: name.into(), path: VPath::from_bez(&BezPath::from_svg(d).unwrap_or_default()), ..Default::default() };
    vec![
        mk("Flecha cóncava", "M0 0 L-5.5 -3 Q-3.6 0 -5.5 3 Z"),
        mk("Media flecha", "M0 0 L-5 -3 L-4 0 Z"),
        mk("Flecha esbelta", "M0 0 L-7 -1.8 L-6 0 L-7 1.8 Z"),
        mk("Pluma", "M0 0 L-2 -1.6 L-5 -1.6 L-3.4 0 L-5 1.6 L-2 1.6 Z"),
        mk("Punto", "M0 0 C0 -1.66 -1.34 -3 -3 -3 C-4.66 -3 -6 -1.66 -6 0 C-6 1.66 -4.66 3 -3 3 C-1.34 3 0 1.66 0 0 Z"),
    ]
}

/// Every arrowhead to start from: the built-in ones, the extra ones and the document's.
pub fn arrow_choices(lib: &StrokeLibrary) -> Vec<Marker> {
    let mut out: Vec<Marker> = ArrowHead::ALL.iter().filter(|a| **a != ArrowHead::None).map(|a| Marker::from_arrow(*a)).collect();
    out.extend(extra_arrows());
    out.extend(lib.arrows.iter().cloned());
    out
}

/// A marker moved so its middle sits on the point it marks (for the nodes between the ends).
pub fn centred(mut m: Marker) -> Marker {
    let b = m.path.to_bez();
    if !b.elements().is_empty() {
        let c = kurbo::Shape::bounding_box(&b).center();
        m.dx = -c.x * m.size * m.stretch;
        m.dy = -c.y * m.size * m.thick;
    }
    m
}

/// A small picture of a marker on a line's end, for lists.
pub fn marker_preview(ui: &mut egui::Ui, m: &Marker, size: Vec2, ink: Color32) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(size, Sense::click());
    let mut b = m.path.to_bez();
    b.apply_affine(m.transform(Point::ZERO, kurbo::Vec2::new(1.0, 0.0), 1.0));
    let bb = if b.elements().is_empty() { kurbo::Rect::new(-1.0, -1.0, 0.0, 1.0) } else { kurbo::Shape::bounding_box(&b) };
    let bb = bb.union(kurbo::Rect::new(-6.0, -0.5, 0.0, 0.5));
    let s = ((r.width() as f64 - 6.0) / bb.width().max(1e-6)).min((r.height() as f64 - 4.0) / bb.height().max(1e-6)).min(4.0);
    let to = |p: Point| Pos2::new(r.center().x + ((p.x - bb.center().x) * s) as f32, r.center().y + ((p.y - bb.center().y) * s) as f32);
    let p = ui.painter();
    p.line_segment([to(Point::new(bb.x0.max(-6.0), 0.0)), to(Point::ZERO)], Stroke::new(s as f32, ink.gamma_multiply(0.55)));
    let mut cur: Vec<Pos2> = vec![];
    let mut outlines: Vec<Vec<Pos2>> = vec![];
    kurbo::flatten(b.iter(), 0.05, |el| match el {
        kurbo::PathEl::MoveTo(q) => {
            if cur.len() > 1 {
                outlines.push(std::mem::take(&mut cur));
            }
            cur = vec![to(q)];
        }
        kurbo::PathEl::LineTo(q) => cur.push(to(q)),
        kurbo::PathEl::ClosePath => {
            if let Some(f) = cur.first().copied() {
                cur.push(f);
            }
        }
        _ => {}
    });
    if cur.len() > 1 {
        outlines.push(cur);
    }
    for o in outlines {
        p.add(egui::Shape::line(o, Stroke::new(1.4, ink)));
    }
    resp
}

/// The first built-in motif (leaves), for the checks.
fn motif_choices_first() -> Option<Motif> {
    builtin_motifs().into_iter().next()
}

impl ArrowEdit {
    pub fn new(marker: Marker, place: u8) -> ArrowEdit {
        let name = if marker.name.is_empty() { "Mi flecha".into() } else { marker.name.clone() };
        ArrowEdit { marker, place, sel: None, drag: None, name, pan: [0.0; 2], panning: false }
    }
}

impl App {
    /// PRESSCRAFT_TEST=arrowedit (the editor open on the line's end) and =strokepanel (Estilo
    /// with the line's arrowheads, node markers and a leaf motif): a curve with arrows and dots.
    pub(crate) fn test_arrow_line(&mut self, editor: bool) {
        self.set_persona(crate::app::Persona::Vector);
        self.set_tool(crate::tools::Tool::Move);
        let Some(tab) = self.tab_mut() else { return };
        let page = tab.page;
        if let Some(pg) = tab.pages_mut().get_mut(page) {
            for l in &mut pg.layers {
                l.children.clear();
            }
        }
        let path = VPath::from_bez(&BezPath::from_svg("M0 120 C60 20 140 20 200 90 S330 170 380 40").unwrap_or_default());
        let mut st = StrokeStyle::solid(Rgba::hex(0x1C3D6E), 3.0);
        st.start_marker = Some(extra_arrows()[3].clone());
        st.end_marker = Some(extra_arrows()[0].clone());
        st.mid_marker = Some(centred(Marker { size: 0.7, ..Marker::from_arrow(ArrowHead::Circle) }));
        if !editor {
            st.motif = motif_choices_first();
        }
        if !editor {
            // «Flecha dibujada» bent along a curve with tight turns.
            let curve = VPath::from_bez(&BezPath::from_svg("M0 80 C60 -10 150 -10 190 70 S300 170 360 30").unwrap_or_default());
            let mut fs = StrokeStyle::solid(Rgba::hex(0xC2410C), 3.0);
            fs.motif = builtin_motifs().into_iter().find(|m| m.name == "Flecha dibujada");
            let fid = tab.doc.new_id();
            tab.insert(page, Node::new(fid, "Flecha dibujada", Kind::Shape(ShapeData { geom: Geom::Path(curve), fill: Paint::None, stroke: fs, xf: Xf::translate(200.0, 420.0), frame: false })));
        }
        let id = tab.doc.new_id();
        tab.insert(page, Node::new(id, "Línea", Kind::Shape(ShapeData { geom: Geom::Path(path), fill: Paint::None, stroke: st, xf: Xf::translate(200.0, 160.0), frame: false })));
        tab.sel = vec![id];
        tab.touch();
        if editor {
            self.open_arrow_editor(1);
        } else {
            self.open_palette(crate::studio::P_STYLE);
        }
    }

    /// PRESSCRAFT_TEST=dashes: three curves with the built-in dash styles (Guiones, Puntos,
    /// Guion y punto), the first chosen and Estilo open.
    pub(crate) fn test_dash_lines(&mut self) {
        self.set_persona(crate::app::Persona::Vector);
        self.set_tool(crate::tools::Tool::Move);
        let Some(tab) = self.tab_mut() else { return };
        let page = tab.page;
        if let Some(pg) = tab.pages_mut().get_mut(page) {
            for l in &mut pg.layers {
                l.children.clear();
            }
        }
        let dashes = builtin_dashes();
        let mut first = None;
        for (k, name) in ["Guiones", "Puntos", "Guion y punto"].iter().enumerate() {
            let Some(d) = dashes.iter().find(|d| d.name == *name) else { continue };
            let path = VPath::from_bez(&BezPath::from_svg("M0 60 C80 0 160 0 240 60 S400 120 460 40").unwrap_or_default());
            let mut st = StrokeStyle::solid(Rgba::hex(0x1C3D6E), 4.0);
            st.dash = d.dash.clone();
            if d.dash.iter().step_by(2).any(|x| *x < 0.05) {
                st.cap = Cap::Round;
            }
            let id = tab.doc.new_id();
            tab.insert(page, Node::new(id, name, Kind::Shape(ShapeData { geom: Geom::Path(path), fill: Paint::None, stroke: st, xf: Xf::translate(150.0, 120.0 + 150.0 * k as f64), frame: false })));
            first.get_or_insert(id);
        }
        if let Some(id) = first {
            tab.sel = vec![id];
        }
        tab.touch();
        self.open_palette(crate::studio::P_STYLE);
    }

    /// Opens the arrowhead editor on the chosen line's start (0), end (1) or nodes (2).
    pub(crate) fn open_arrow_editor(&mut self, place: u8) {
        let (_, st) = self.current_stroke();
        let current = match place {
            0 => st.start_marker.clone().or_else(|| (st.start_arrow != ArrowHead::None).then(|| Marker::from_arrow(st.start_arrow))),
            1 => st.end_marker.clone().or_else(|| (st.end_arrow != ArrowHead::None).then(|| Marker::from_arrow(st.end_arrow))),
            _ => st.mid_marker.clone(),
        };
        let m = current.unwrap_or_else(|| if place == 2 { centred(Marker::from_arrow(ArrowHead::Circle)) } else { Marker::from_arrow(ArrowHead::Triangle) });
        self.dialog = Some(crate::dialogs::Dialog::Arrowhead(Box::new(ArrowEdit::new(m, place))));
    }

    /// Puts a marker (or none) on the chosen line's start, end or nodes.
    pub(crate) fn set_line_marker(&mut self, place: u8, m: Option<Marker>, arrow: Option<ArrowHead>) {
        let (ids, st0) = self.current_stroke();
        let mut st = st0.clone();
        match place {
            0 => {
                st.start_marker = m;
                st.start_arrow = arrow.unwrap_or(ArrowHead::None);
            }
            1 => {
                st.end_marker = m;
                st.end_arrow = arrow.unwrap_or(ArrowHead::None);
            }
            _ => st.mid_marker = m,
        }
        if st == st0 {
            return;
        }
        if let Some((id, k, _)) = self.look_target(false) {
            self.edit("Punta de flecha", |t| {
                if let Some(a) = t.doc.get_mut(id).and_then(|n| n.appearance.get_mut(k)) {
                    *a = Appearance::Stroke(st.clone());
                }
            });
            return;
        }
        self.stroke = st.clone();
        if !ids.is_empty() {
            self.edit("Punta de flecha", |t| {
                for id in &ids {
                    match t.doc.get_mut(*id).map(|n| &mut n.kind) {
                        Some(Kind::Shape(s)) => s.stroke = st.clone(),
                        Some(Kind::Text(tx)) => tx.stroke = st.clone(),
                        _ => {}
                    }
                }
            });
        }
    }

    /// The editor's window; true when it closes.
    pub(crate) fn dialog_arrowhead(&mut self, ui: &mut egui::Ui, ed: &mut ArrowEdit, escape: bool) -> bool {
        let pal = self.pal;
        let lib = self.tab().map(|t| t.doc.library.clone()).unwrap_or_default();
        let mut close = escape;
        crate::theme::segmented(ui, &pal, &mut ed.place, &[(0, "Inicio de la línea"), (1, "Final de la línea"), (2, "Nodos intermedios")], 420.0);
        ui.add_space(8.0);
        // The options' height (from the frame before): the view sits in the middle of it.
        let col_key = egui::Id::new("arrow-editor-options-h");
        let col_h: f32 = ui.data(|d| d.get_temp(col_key)).unwrap_or(230.0);
        ui.horizontal_top(|ui| {
            // The end of a line, large, with its arrowhead: nodes and handles are dragged, its
            // empty space moves the view.
            ui.vertical(|ui| {
                ui.add_space(((col_h - 230.0) / 2.0).max(0.0));
                let (r, resp) = ui.allocate_exact_size(Vec2::new(300.0, 230.0), Sense::click_and_drag());
                self.arrow_canvas(ui, r, &resp, ed);
            });
            ui.add_space(10.0);
            ui.vertical(|ui| {
                ui.set_width(240.0);
                let top = ui.cursor().top();
                let m = &mut ed.marker;
                ui.label(RichText::new("Empezar desde").size(11.5).color(pal.muted));
                crate::theme::combo("arrow-from").width(220.0).selected_text(if m.name.is_empty() { "Personalizada".to_string() } else { m.name.clone() }).show_ui(ui, |ui| {
                    for c in arrow_choices(&lib) {
                        ui.horizontal(|ui| {
                            let pic = marker_preview(ui, &c, Vec2::new(54.0, 20.0), pal.ink);
                            if ui.selectable_label(c.name == m.name && c.path == m.path, &c.name).clicked() || pic.clicked() {
                                let keep = (m.size, m.dx, m.dy, m.angle, m.stretch, m.thick, m.skew, m.flip, m.outline);
                                *m = if ed.place == 2 { centred(c.clone()) } else { c.clone() };
                                if ed.place != 2 {
                                    (m.size, m.dx, m.dy, m.angle, m.stretch, m.thick, m.skew, m.flip, m.outline) = keep;
                                }
                                ed.sel = None;
                            }
                        });
                    }
                });
                ui.add_space(4.0);
                crate::theme::pslider(ui, "Tamaño", &mut m.size, 0.1..=8.0, "×", 2, false);
                crate::theme::pslider(ui, "Largo", &mut m.stretch, 0.1..=5.0, "×", 2, false);
                crate::theme::pslider(ui, "Ancho", &mut m.thick, 0.1..=5.0, "×", 2, false);
                crate::theme::pslider(ui, "Desplazar a lo largo", &mut m.dx, -20.0..=20.0, "", 1, false);
                crate::theme::pslider(ui, "Desplazar a un lado", &mut m.dy, -20.0..=20.0, "", 1, false);
                crate::theme::pslider(ui, "Rotación", &mut m.angle, -180.0..=180.0, "°", 0, false);
                crate::theme::pslider(ui, "Inclinación", &mut m.skew, -70.0..=70.0, "°", 0, false);
                ui.horizontal(|ui| {
                    crate::theme::toggle(ui, &pal, &mut m.flip);
                    ui.label(RichText::new("Reflejar").size(11.5));
                    ui.add_space(10.0);
                    crate::theme::toggle(ui, &pal, &mut m.outline);
                    ui.label(RichText::new("Solo contorno").size(11.5));
                });
                let h = ui.cursor().top() - top;
                ui.data_mut(|d| d.insert_temp(col_key, h));
            });
        });
        // Nodes: add one after the one chosen, take it away, or start over.
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let sub_len = ed.sel.and_then(|(s, _)| ed.marker.path.subs.get(s)).map(|s| s.nodes.len()).unwrap_or(0);
            if ui.add_enabled(ed.sel.is_some(), egui::Button::new("Añadir nodo")).on_hover_text("Un nodo nuevo entre el elegido y el siguiente").clicked() {
                if let Some((s, i)) = ed.sel {
                    if let Some(sub) = ed.marker.path.subs.get_mut(s) {
                        let n = sub.nodes.len();
                        let j = (i + 1) % n.max(1);
                        let (a, b) = (sub.nodes[i].p, sub.nodes[j].p);
                        let mid = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
                        sub.nodes.insert(i + 1, PNode::corner(mid[0], mid[1]));
                        ed.sel = Some((s, i + 1));
                    }
                }
            }
            if ui.add_enabled(ed.sel.is_some() && sub_len > 3, egui::Button::new("Quitar nodo")).clicked() {
                if let Some((s, i)) = ed.sel {
                    if let Some(sub) = ed.marker.path.subs.get_mut(s) {
                        sub.nodes.remove(i);
                    }
                    ed.sel = None;
                }
            }
            if ui.add_enabled(ed.sel.is_some(), egui::Button::new("Esquina / curva")).on_hover_text("El nodo elegido pasa de esquina a curva suave y al revés").clicked() {
                if let Some((s, i)) = ed.sel {
                    if let Some(sub) = ed.marker.path.subs.get_mut(s) {
                        let n = sub.nodes.len();
                        let prev = sub.nodes[(i + n - 1) % n].p;
                        let next = sub.nodes[(i + 1) % n].p;
                        let nd = &mut sub.nodes[i];
                        if nd.smooth || nd.cin != nd.p || nd.cout != nd.p {
                            nd.cin = nd.p;
                            nd.cout = nd.p;
                            nd.smooth = false;
                        } else {
                            // Handles along the line from the node before to the one after.
                            let d = [(next[0] - prev[0]) / 6.0, (next[1] - prev[1]) / 6.0];
                            nd.cin = [nd.p[0] - d[0], nd.p[1] - d[1]];
                            nd.cout = [nd.p[0] + d[0], nd.p[1] + d[1]];
                            nd.smooth = true;
                        }
                    }
                }
            }
            if ui.button("Restablecer").on_hover_text("Tamaño, posición, giro y forma como al empezar").clicked() {
                ed.marker.size = 1.0;
                ed.marker.stretch = 1.0;
                ed.marker.thick = 1.0;
                ed.marker.angle = 0.0;
                ed.marker.skew = 0.0;
                ed.marker.flip = false;
                if ed.place == 2 {
                    ed.marker = centred(ed.marker.clone());
                } else {
                    ed.marker.dx = 0.0;
                    ed.marker.dy = 0.0;
                }
            }
        });
        ui.label(RichText::new("Arrastra los nodos (cuadrados) y sus manejadores (círculos) en la vista; la punta de la línea es el punto naranja.").size(11.0).color(pal.muted));
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            ui.label("Nombre");
            ui.add(egui::TextEdit::singleline(&mut ed.name).desired_width(150.0));
            if ui.button("Guardar en el documento").on_hover_text("La flecha queda en las listas de puntas de este documento").clicked() {
                let mut m = ed.marker.clone();
                m.name = if ed.name.trim().is_empty() { "Mi flecha".into() } else { ed.name.trim().to_string() };
                ed.marker.name = m.name.clone();
                self.edit("Guardar punta de flecha", |t| {
                    let l = &mut t.doc.library.arrows;
                    match l.iter().position(|a| a.name == m.name) {
                        Some(i) => l[i] = m.clone(),
                        None => l.push(m.clone()),
                    }
                });
            }
        });
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            if ui.button("Cancelar").clicked() {
                close = true;
            }
            let apply = ui.add(egui::Button::new(RichText::new("Aplicar").color(Color32::WHITE)).fill(pal.accent));
            if apply.clicked() {
                let mut m = ed.marker.clone();
                if m.name.is_empty() {
                    m.name = ed.name.clone();
                }
                self.set_line_marker(ed.place, Some(m), None);
                close = true;
            }
        });
        close
    }

    /// The editor's view: the line's end and its arrowhead (as the line draws it), the tip, and
    /// the arrowhead's nodes and handles to drag.
    fn arrow_canvas(&mut self, ui: &mut egui::Ui, r: Rect, resp: &egui::Response, ed: &mut ArrowEdit) {
        let pal = self.pal;
        let p = ui.painter_at(r);
        let bg = if pal.dark { Color32::from_rgb(0x24, 0x24, 0x27) } else { Color32::from_rgb(0xF4, 0xF4, 0xF6) };
        p.rect_filled(r, 10.0, bg);
        let mid = ed.place == 2;
        // The line in line widths: its tip at 0 (or a node at 0 in the middle of it).
        let line: BezPath = if mid {
            let mut b = BezPath::new();
            b.move_to((-9.0, 0.0));
            b.line_to((0.0, 0.0));
            b.line_to((9.0, 0.0));
            b
        } else {
            let mut b = BezPath::new();
            b.move_to((-12.0, 0.0));
            b.line_to((0.0, 0.0));
            b
        };
        let place = ed.marker.transform(Point::ZERO, kurbo::Vec2::new(1.0, 0.0), 1.0);
        let mut shape = ed.marker.path.to_bez();
        shape.apply_affine(place);
        let mut bb = kurbo::Shape::bounding_box(&line).inflate(0.0, 1.0);
        if !shape.elements().is_empty() {
            bb = bb.union(kurbo::Shape::bounding_box(&shape));
        }
        // Handles count too, so none is out of the view.
        for sub in &ed.marker.path.subs {
            for n in &sub.nodes {
                for q in [n.p, n.cin, n.cout] {
                    bb = bb.union_pt(place * Point::new(q[0], q[1]));
                }
            }
        }
        // Keep the view still while a point is dragged (it would run away from the pointer).
        let key = ui.id().with("arrow-view");
        let view: Option<(f64, Point)> = if ed.drag.is_some() { ui.data(|d| d.get_temp(key)) } else { None };
        let (s, c) = view.unwrap_or_else(|| {
            let s = ((r.width() as f64 - 50.0) / bb.width().max(1e-6)).min((r.height() as f64 - 50.0) / bb.height().max(1e-6)).min(30.0);
            (s, bb.center())
        });
        ui.data_mut(|d| d.insert_temp(key, (s, c)));
        // Dragging the empty space moves the view, within its bounds: the drawing never leaves it
        // (or, when larger, never shows empty space beyond its edges).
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
        // The line and its arrowhead drawn as PressCraft draws them.
        let ppp = ui.ctx().pixels_per_point();
        let (w, h) = (((r.width() * ppp).ceil() as u32).max(1), ((r.height() * ppp).ceil() as u32).max(1));
        if let Some(mut pm) = tiny_skia::Pixmap::new(w, h) {
            let ink = if pal.dark { Rgba::hex(0xE8E8EC) } else { Rgba::hex(0x2C2C30) };
            let mut st = StrokeStyle::solid(ink, 1.0);
            if mid {
                st.mid_marker = Some(ed.marker.clone());
            } else {
                st.end_marker = Some(ed.marker.clone());
            }
            let a = Affine::scale(ppp as f64) * Affine::translate((-(r.left() as f64), -(r.top() as f64))) * to_screen;
            crate::strokes::draw(&mut pm, &line, &st, kurbo::Shape::bounding_box(&line), a, None, false);
            let img = egui::ColorImage::from_rgba_premultiplied([w as usize, h as usize], pm.data());
            let tex = ui.ctx().load_texture("arrow-editor", img, egui::TextureOptions::LINEAR);
            p.image(tex.id(), r, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
        }
        // The tip of the line.
        let orange = Color32::from_rgb(0xFF, 0x9F, 0x0A);
        p.circle_filled(sp(Point::ZERO), 4.0, orange);
        // Nodes and handles.
        let accent = pal.accent;
        let mut targets: Vec<(usize, usize, u8, Pos2)> = vec![];
        for (si, sub) in ed.marker.path.subs.iter().enumerate() {
            for (ni, n) in sub.nodes.iter().enumerate() {
                let anchor = sp(place * Point::new(n.p[0], n.p[1]));
                for (k, q) in [(1u8, n.cin), (2u8, n.cout)] {
                    if q != n.p {
                        let hq = sp(place * Point::new(q[0], q[1]));
                        p.line_segment([anchor, hq], Stroke::new(1.0, accent.gamma_multiply(0.7)));
                        p.circle_filled(hq, 3.5, Color32::WHITE);
                        p.circle_stroke(hq, 3.5, Stroke::new(1.2, accent));
                        targets.push((si, ni, k, hq));
                    }
                }
                let on = ed.sel == Some((si, ni));
                let rr = Rect::from_center_size(anchor, Vec2::splat(if on { 9.0 } else { 8.0 }));
                p.rect_filled(rr, 1.5, if on { accent } else { Color32::WHITE });
                p.rect_stroke(rr, 1.5, Stroke::new(1.2, accent), egui::StrokeKind::Inside);
                targets.push((si, ni, 0, anchor));
            }
        }
        // Pressing picks the nearest point; dragging moves it (an anchor takes its handles).
        let press = ui.ctx().input(|i| i.pointer.press_origin());
        if resp.drag_started() || resp.clicked() {
            let at = press.or(resp.interact_pointer_pos());
            let hit = at.and_then(|a| targets.iter().filter(|t| t.3.distance(a) <= 8.0).min_by(|x, y| x.3.distance(a).total_cmp(&y.3.distance(a))).copied());
            match hit {
                Some((si, ni, k, _)) => {
                    ed.sel = Some((si, ni));
                    ed.drag = resp.drag_started().then_some((si, ni, k));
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
            if let (Some((si, ni, k)), Some(at)) = (ed.drag, resp.interact_pointer_pos()) {
                let inv = (to_screen * place).inverse();
                let q = inv * Point::new(at.x as f64, at.y as f64);
                if let Some(n) = ed.marker.path.subs.get_mut(si).and_then(|s| s.nodes.get_mut(ni)) {
                    match k {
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
                ed.marker.name = String::new();
            }
        }
        if resp.drag_stopped() {
            ed.drag = None;
        }
    }
}
