//! The options of the tools sidebar (Pixelmator Pro's way: pick a tool, its settings show below)
//! and the palettes behind them: Fill (uniform, gradients of five kinds, mesh, pattern,
//! texture), Outline (colour, width, dashes, corners, ends, position, arrowheads, calligraphy,
//! variable width), vector effects, node editing, tables, connectors and pages.

use crate::app::App;
use crate::model::*;
use crate::tools::Tool;
use eframe::egui::{self, RichText, Vec2};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum NodeOp {
    Cusp,
    Smooth,
    Symmetric,
    ToLine,
    ToCurve,
    Add,
    Delete,
    Join,
    Break,
    Close,
    Reverse,
}

impl NodeOp {
    pub const ALL: [(NodeOp, &'static str, &'static str); 11] = [
        (NodeOp::Cusp, "Cúspide", "Los manejadores se mueven por separado"),
        (NodeOp::Smooth, "Suavizado", "Manejadores alineados, cada uno con su largo"),
        (NodeOp::Symmetric, "Simétrico", "Manejadores alineados y del mismo largo"),
        (NodeOp::ToLine, "A línea", "El tramo que sale del nodo pasa a ser recto"),
        (NodeOp::ToCurve, "A curva", "El tramo que sale del nodo pasa a ser curvo"),
        (NodeOp::Add, "Añadir nodo", "Un nodo nuevo en medio del tramo que sale del nodo"),
        (NodeOp::Delete, "Borrar nodo", "Quita el nodo"),
        (NodeOp::Join, "Unir nodos", "Une los dos extremos del trayecto en un nodo"),
        (NodeOp::Break, "Separar nodo", "Abre el trayecto en el nodo"),
        (NodeOp::Close, "Cerrar con línea", "Une los extremos con un tramo recto"),
        (NodeOp::Reverse, "Invertir dirección", "El trayecto empieza por el otro extremo"),
    ];
}

fn v(a: [f64; 2]) -> Vec2D {
    Vec2D(a[0], a[1])
}
#[derive(Clone, Copy)]
struct Vec2D(f64, f64);
impl Vec2D {
    fn sub(self, o: Vec2D) -> Vec2D {
        Vec2D(self.0 - o.0, self.1 - o.1)
    }
    fn add(self, o: Vec2D) -> Vec2D {
        Vec2D(self.0 + o.0, self.1 + o.1)
    }
    fn mul(self, k: f64) -> Vec2D {
        Vec2D(self.0 * k, self.1 * k)
    }
    fn len(self) -> f64 {
        self.0.hypot(self.1)
    }
    fn arr(self) -> [f64; 2] {
        [self.0, self.1]
    }
    fn norm(self) -> Vec2D {
        let l = self.len();
        if l < 1e-12 {
            Vec2D(1.0, 0.0)
        } else {
            self.mul(1.0 / l)
        }
    }
}

/// Applies a node operation to node `i` of subpath `s` (all nodes for the type changes when `i`
/// is None). Returns the node to keep selected.
pub fn node_op(path: &mut VPath, s: usize, i: Option<usize>, op: NodeOp) -> Option<usize> {
    let sub = path.subs.get_mut(s)?;
    let n = sub.nodes.len();
    if n == 0 {
        return None;
    }
    let set_type = |sub: &mut SubPath, k: usize, op: NodeOp| {
        let len = sub.nodes.len();
        let prev = if k > 0 { Some(sub.nodes[k - 1].p) } else if sub.closed { Some(sub.nodes[len - 1].p) } else { None };
        let next = if k + 1 < len { Some(sub.nodes[k + 1].p) } else if sub.closed { Some(sub.nodes[0].p) } else { None };
        let nd = &mut sub.nodes[k];
        let p = v(nd.p);
        match op {
            NodeOp::Cusp => nd.smooth = false,
            NodeOp::Smooth | NodeOp::Symmetric => {
                let (mut lin, mut lout) = (p.sub(v(nd.cin)).len(), v(nd.cout).sub(p).len());
                let mut dir = v(nd.cout).sub(v(nd.cin));
                if dir.len() < 1e-9 || lin < 1e-9 || lout < 1e-9 {
                    let (a, b) = (prev.map(v).unwrap_or(p), next.map(v).unwrap_or(p));
                    dir = b.sub(a);
                    lin = p.sub(a).len() / 3.0;
                    lout = b.sub(p).len() / 3.0;
                }
                let d = dir.norm();
                if op == NodeOp::Symmetric {
                    let l = (lin + lout) / 2.0;
                    lin = l;
                    lout = l;
                }
                nd.cin = p.sub(d.mul(lin)).arr();
                nd.cout = p.add(d.mul(lout)).arr();
                nd.smooth = true;
            }
            _ => {}
        }
    };
    match op {
        NodeOp::Cusp | NodeOp::Smooth | NodeOp::Symmetric => {
            match i {
                Some(k) if k < n => set_type(sub, k, op),
                _ => {
                    for k in 0..n {
                        set_type(sub, k, op);
                    }
                }
            }
            i
        }
        NodeOp::ToLine | NodeOp::ToCurve => {
            let k = i.unwrap_or(0).min(n - 1);
            let j = if k + 1 < n { k + 1 } else if sub.closed { 0 } else { return i };
            let (a, b) = (v(sub.nodes[k].p), v(sub.nodes[j].p));
            if op == NodeOp::ToLine {
                sub.nodes[k].cout = a.arr();
                sub.nodes[j].cin = b.arr();
            } else {
                let d = b.sub(a).mul(1.0 / 3.0);
                sub.nodes[k].cout = a.add(d).arr();
                sub.nodes[j].cin = b.sub(d).arr();
            }
            i
        }
        NodeOp::Add => {
            let k = i.unwrap_or(0).min(n - 1);
            let j = if k + 1 < n { k + 1 } else if sub.closed { 0 } else { return i };
            let (p0, p1, p2, p3) = (v(sub.nodes[k].p), v(sub.nodes[k].cout), v(sub.nodes[j].cin), v(sub.nodes[j].p));
            let mid = |a: Vec2D, b: Vec2D| a.add(b).mul(0.5);
            let (q0, q1, q2) = (mid(p0, p1), mid(p1, p2), mid(p2, p3));
            let (r0, r1) = (mid(q0, q1), mid(q1, q2));
            let m = mid(r0, r1);
            sub.nodes[k].cout = q0.arr();
            sub.nodes[j].cin = q2.arr();
            let node = PNode { p: m.arr(), cin: r0.arr(), cout: r1.arr(), smooth: true };
            let at = k + 1;
            sub.nodes.insert(at, node);
            Some(at)
        }
        NodeOp::Delete => {
            let k = i?;
            if n > 2 && k < n {
                sub.nodes.remove(k);
            }
            None
        }
        NodeOp::Join => {
            if !sub.closed && n >= 2 {
                let (a, b) = (v(sub.nodes[0].p), v(sub.nodes[n - 1].p));
                let m = a.add(b).mul(0.5);
                let last = sub.nodes.pop().unwrap();
                let first = &mut sub.nodes[0];
                let shift = m.sub(a);
                first.p = m.arr();
                first.cout = v(first.cout).add(shift).arr();
                first.cin = v(last.cin).add(m.sub(b)).arr();
                sub.closed = true;
            }
            Some(0)
        }
        NodeOp::Break => {
            let k = i?.min(n - 1);
            if sub.closed {
                sub.nodes.rotate_left(k);
                let first = sub.nodes[0];
                sub.nodes.push(PNode { cout: first.p, ..first });
                sub.nodes[0].cin = sub.nodes[0].p;
                sub.closed = false;
                Some(0)
            } else if k > 0 && k + 1 < n {
                let tail: Vec<PNode> = sub.nodes[k..].to_vec();
                sub.nodes.truncate(k + 1);
                sub.nodes[k].cout = sub.nodes[k].p;
                let mut t = tail;
                t[0].cin = t[0].p;
                path.subs.insert(s + 1, SubPath { nodes: t, closed: false });
                Some(k)
            } else {
                i
            }
        }
        NodeOp::Close => {
            let last = n - 1;
            sub.nodes[last].cout = sub.nodes[last].p;
            sub.nodes[0].cin = sub.nodes[0].p;
            sub.closed = true;
            i
        }
        NodeOp::Reverse => {
            sub.nodes.reverse();
            for nd in &mut sub.nodes {
                std::mem::swap(&mut nd.cin, &mut nd.cout);
            }
            i.map(|k| n - 1 - k.min(n - 1))
        }
    }
}

/// The kinds of fill the Fill palette offers, with their names.
const FILL_KINDS: [&str; 10] = ["Ninguno", "Uniforme", "Lineal", "Elíptico", "Cónico", "Cuadrado", "Con forma", "Malla", "Patrón", "Textura"];

fn fill_kind(p: &Paint) -> usize {
    match p {
        Paint::None => 0,
        Paint::Solid(_) => 1,
        Paint::Linear(_) => 2,
        Paint::Radial(_) => 3,
        Paint::Conical(_) => 4,
        Paint::Square(_) => 5,
        Paint::Shaped(_) => 6,
        Paint::Mesh(_) => 7,
        Paint::Pattern(_) => 8,
        Paint::Texture(_) => 9,
    }
}

/// The paint of another kind, keeping its colours.
fn convert(p: &Paint, kind: usize) -> Paint {
    let a = p.main_color().unwrap_or(Rgba::hex(0x7B5CFF));
    let b = p.gradient().and_then(|g| g.stops.last().map(|s| s.1)).unwrap_or(Rgba::WHITE);
    let g = p.gradient().cloned().unwrap_or_else(|| Gradient::linear(a, b));
    let centred = |g: &Gradient| Gradient { start: [0.5, 0.5], end: [1.0, 0.5], ..g.clone() };
    match kind {
        0 => Paint::None,
        1 => Paint::Solid(a),
        2 => Paint::Linear(if matches!(p, Paint::Linear(_)) { g } else { Gradient { start: [0.0, 0.5], end: [1.0, 0.5], ..g } }),
        3 => Paint::Radial(centred(&g)),
        4 => Paint::Conical(centred(&g)),
        5 => Paint::Square(centred(&g)),
        6 => Paint::Shaped(g),
        7 => Paint::Mesh(Mesh::new(3, 3, a, b)),
        8 => Paint::Pattern(PatternFill::new(PatternKind::Stripes, a, b)),
        _ => Paint::Texture(TextureFill::new(TextureKind::Clouds, a, b)),
    }
}

fn color_button(ui: &mut egui::Ui, c: &mut Rgba) -> bool {
    let mut c32 = crate::theme::to_c32(*c);
    let r = ui.color_edit_button_srgba(&mut c32);
    if r.changed() {
        *c = crate::theme::from_c32(c32);
        true
    } else {
        false
    }
}

impl App {
    /// The fill being edited: the first selected shape's (or text frame's), or the default.
    fn current_fill(&self) -> (Vec<u64>, Paint) {
        let Some(tab) = self.tab() else { return (vec![], self.fill.clone()) };
        let ids: Vec<u64> = tab.selected().iter().filter(|n| matches!(n.kind, Kind::Shape(_) | Kind::Text(_))).map(|n| n.id).collect();
        let p = tab.first_selected().and_then(|n| match &n.kind {
            Kind::Shape(s) => Some(s.fill.clone()),
            Kind::Text(t) => Some(t.fill.clone()),
            _ => None,
        });
        (ids, p.unwrap_or_else(|| self.fill.clone()))
    }

    fn set_fill(&mut self, ids: &[u64], p: Paint) {
        self.fill = p.clone();
        if ids.is_empty() {
            return;
        }
        let ids = ids.to_vec();
        self.live_edit("Relleno", |t| {
            for id in &ids {
                match t.doc.get_mut(*id).map(|n| &mut n.kind) {
                    Some(Kind::Shape(s)) => s.fill = p.clone(),
                    Some(Kind::Text(tx)) => tx.fill = p.clone(),
                    _ => {}
                }
            }
        });
    }

    /// Fill: uniform colour, five kinds of gradient, mesh, pattern or texture.
    pub(crate) fn panel_fill(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal;
        let (ids, fill) = self.current_fill();
        let mut p = fill.clone();
        let mut kind = fill_kind(&p);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);
            for (i, name) in FILL_KINDS.iter().enumerate() {
                let preview = convert(&fill, i);
                let (r, resp) = ui.allocate_exact_size(Vec2::new(48.0, 46.0), egui::Sense::click());
                let on = kind == i;
                if on {
                    ui.painter().rect_filled(r, 6.0, pal.sel);
                } else if resp.hovered() {
                    ui.painter().rect_filled(r, 6.0, pal.hover);
                }
                let chip = egui::Rect::from_center_size(egui::pos2(r.center().x, r.top() + 15.0), Vec2::new(26.0, 20.0));
                crate::theme::paint_chip(ui.painter(), chip, &preview, 4.0);
                ui.painter().text(egui::pos2(r.center().x, r.bottom() - 9.0), egui::Align2::CENTER_CENTER, *name, egui::FontId::proportional(9.5), if on { pal.ink } else { pal.muted });
                if resp.on_hover_text(*name).clicked() && !on {
                    kind = i;
                }
            }
        });
        if kind != fill_kind(&fill) {
            p = convert(&fill, kind);
        }
        ui.add_space(4.0);
        match &mut p {
            Paint::None => {
                ui.label(RichText::new("Sin relleno.").color(pal.muted));
            }
            Paint::Solid(c) => {
                ui.horizontal(|ui| {
                    ui.label("Color");
                    color_button(ui, c);
                    let mut a = c.a * 100.0;
                    if ui.add(egui::DragValue::new(&mut a).range(0.0..=100.0).suffix(" %")).changed() {
                        c.a = a / 100.0;
                    }
                });
            }
            Paint::Mesh(m) => {
                ui.horizontal(|ui| {
                    let (mut c, mut r) = (m.cols, m.rows);
                    ui.label("Nodos");
                    let ch = ui.add(egui::DragValue::new(&mut c).range(2..=8).prefix("↔ ")).changed() | ui.add(egui::DragValue::new(&mut r).range(2..=8).prefix("↕ ")).changed();
                    if ch {
                        *m = m.resized(c, r);
                    }
                });
                ui.label(RichText::new("Colores de los nodos (clic en un nodo con la herramienta Malla para elegirlo):").size(11.5).color(pal.muted));
                let sel = self.mesh_sel.filter(|(id, _, _)| ids.contains(id)).map(|(_, c, r)| (c, r));
                egui::Grid::new("mesh-grid").spacing([4.0, 4.0]).show(ui, |ui| {
                    for r in 0..m.rows {
                        for c in 0..m.cols {
                            let k = r * m.cols + c;
                            let mut col = m.colors[k];
                            let resp = ui.scope(|ui| {
                                if sel == Some((c, r)) {
                                    ui.visuals_mut().widgets.inactive.bg_stroke = egui::Stroke::new(2.0, pal.accent);
                                }
                                color_button(ui, &mut col)
                            });
                            if resp.inner {
                                m.colors[k] = col;
                            }
                        }
                        ui.end_row();
                    }
                });
            }
            Paint::Pattern(pf) => {
                egui::Grid::new("pattern-grid").num_columns(2).spacing([8.0, 6.0]).show(ui, |ui| {
                    ui.label("Motivo");
                    crate::theme::combo("pattern-kind").selected_text(pf.kind.name()).show_ui(ui, |ui| {
                        for k in PatternKind::ALL {
                            ui.selectable_value(&mut pf.kind, k, k.name());
                        }
                    });
                    ui.end_row();
                    ui.label("Colores");
                    ui.horizontal(|ui| {
                        color_button(ui, &mut pf.fg);
                        color_button(ui, &mut pf.bg);
                    });
                    ui.end_row();
                    ui.label("Tamaño");
                    ui.add(egui::DragValue::new(&mut pf.scale).range(1.0..=1000.0).suffix(" pt"));
                    ui.end_row();
                    ui.label("Ángulo");
                    ui.add(egui::DragValue::new(&mut pf.angle).range(-360.0..=360.0).suffix("°"));
                    ui.end_row();
                });
            }
            Paint::Texture(tf) => {
                egui::Grid::new("texture-grid").num_columns(2).spacing([8.0, 6.0]).show(ui, |ui| {
                    ui.label("Textura");
                    crate::theme::combo("texture-kind").selected_text(tf.kind.name()).show_ui(ui, |ui| {
                        for k in TextureKind::ALL {
                            ui.selectable_value(&mut tf.kind, k, k.name());
                        }
                    });
                    ui.end_row();
                    ui.label("Colores");
                    ui.horizontal(|ui| {
                        color_button(ui, &mut tf.a);
                        color_button(ui, &mut tf.b);
                    });
                    ui.end_row();
                    ui.label("Grano");
                    ui.add(egui::DragValue::new(&mut tf.scale).range(2.0..=2000.0).suffix(" pt"));
                    ui.end_row();
                    ui.label("Variante");
                    ui.add(egui::DragValue::new(&mut tf.seed).range(0..=9999));
                    ui.end_row();
                });
            }
            other => {
                if let Some(g) = other.gradient_mut() {
                    let mut del = None;
                    let n = g.stops.len();
                    for (i, s) in g.stops.iter_mut().enumerate() {
                        ui.horizontal(|ui| {
                            color_button(ui, &mut s.1);
                            let mut t = s.0 * 100.0;
                            ui.spacing_mut().slider_width = 120.0;
                            if ui.add(egui::Slider::new(&mut t, 0.0..=100.0).suffix(" %")).changed() {
                                s.0 = t / 100.0;
                            }
                            if n > 2 && crate::theme::icon_button(ui, &pal, "minus", 20.0, false, "Quitar el color").clicked() {
                                del = Some(i);
                            }
                        });
                    }
                    if let Some(i) = del {
                        g.stops.remove(i);
                    }
                    ui.horizontal(|ui| {
                        if ui.button("＋ Color").clicked() {
                            let c = g.color_at(0.5);
                            g.stops.push((0.5, c));
                        }
                        if ui.button("Invertir").clicked() {
                            for s in &mut g.stops {
                                s.0 = 1.0 - s.0;
                            }
                        }
                    });
                    g.stops.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
                    ui.label(RichText::new("Con Relleno interactivo, arrastra sobre el objeto para colocar el degradado.").size(11.5).color(pal.muted));
                }
            }
        }
        if p != fill {
            self.set_fill(&ids, p);
        }
    }

    fn current_stroke(&self) -> (Vec<u64>, StrokeStyle) {
        let Some(tab) = self.tab() else { return (vec![], self.stroke.clone()) };
        let ids: Vec<u64> = tab.selected().iter().filter(|n| matches!(n.kind, Kind::Shape(_) | Kind::Text(_))).map(|n| n.id).collect();
        let s = tab.first_selected().and_then(|n| match &n.kind {
            Kind::Shape(s) => Some(s.stroke.clone()),
            Kind::Text(t) => Some(t.stroke.clone()),
            _ => None,
        });
        (ids, s.unwrap_or_else(|| self.stroke.clone()))
    }

    /// Outline: colour, width, style, corners, ends, position, arrowheads, calligraphy and
    /// variable width.
    pub(crate) fn panel_outline(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal;
        let (ids, st0) = self.current_stroke();
        let mut st = st0.clone();
        egui::Grid::new("outline-grid").num_columns(2).spacing([8.0, 6.0]).show(ui, |ui| {
            ui.label("Color");
            ui.horizontal(|ui| {
                let mut on = !st.paint.is_none();
                if ui.checkbox(&mut on, "").changed() {
                    st.paint = if on { Paint::Solid(Rgba::hex(0x1D1D1F)) } else { Paint::None };
                }
                if let Paint::Solid(c) = &mut st.paint {
                    color_button(ui, c);
                } else if !st.paint.is_none() {
                    let (r, _) = ui.allocate_exact_size(Vec2::new(30.0, 18.0), egui::Sense::hover());
                    crate::theme::paint_chip(ui.painter(), r, &st.paint, 3.0);
                }
            });
            ui.end_row();
            ui.label("Grosor");
            ui.add(egui::DragValue::new(&mut st.width).range(0.0..=500.0).speed(0.1).max_decimals(2).suffix(" pt"));
            ui.end_row();
            ui.label("Estilo");
            let dashes: [(&str, Vec<f64>); 6] = [("Continuo", vec![]), ("Guiones", vec![4.0, 2.0]), ("Puntos", vec![0.01, 2.0]), ("Guion y punto", vec![5.0, 2.0, 0.01, 2.0]), ("Guion largo", vec![9.0, 3.0]), ("Puntos espaciados", vec![0.01, 4.0])];
            let cur = dashes.iter().find(|(_, d)| *d == st.dash).map(|(n, _)| *n).unwrap_or("Personalizado");
            crate::theme::combo("outline-dash").selected_text(cur).show_ui(ui, |ui| {
                for (n, d) in &dashes {
                    if ui.selectable_label(st.dash == *d, *n).clicked() {
                        st.dash = d.clone();
                        if d.first() == Some(&0.01) {
                            st.cap = Cap::Round;
                        }
                    }
                }
            });
            ui.end_row();
            ui.label("Esquinas");
            crate::theme::segmented(ui, &pal, &mut st.join, &[(Join::Miter, "Inglete"), (Join::Round, "Redonda"), (Join::Bevel, "Bisel")], 180.0);
            ui.end_row();
            ui.label("Extremos");
            crate::theme::segmented(ui, &pal, &mut st.cap, &[(Cap::Butt, "Planos"), (Cap::Round, "Redondos"), (Cap::Square, "Cuadrados")], 180.0);
            ui.end_row();
            ui.label("Posición");
            crate::theme::segmented(ui, &pal, &mut st.align, &[(StrokeAlign::Inside, "Dentro"), (StrokeAlign::Center, "Centro"), (StrokeAlign::Outside, "Fuera")], 180.0);
            ui.end_row();
            for (label, arrow) in [("Flecha inicial", &mut st.start_arrow), ("Flecha final", &mut st.end_arrow)] {
                ui.label(label);
                crate::theme::combo(("arrow", label)).selected_text(arrow.name()).show_ui(ui, |ui| {
                    for a in ArrowHead::ALL {
                        ui.selectable_value(arrow, a, a.name());
                    }
                });
                ui.end_row();
            }
        });
        ui.add_space(4.0);
        let mut cal = st.nib.is_some();
        if ui.checkbox(&mut cal, "Caligrafía (plumilla)").changed() {
            st.nib = cal.then_some(Nib { angle: 40.0, thin: 0.2 });
        }
        if let Some(nb) = &mut st.nib {
            ui.horizontal(|ui| {
                ui.label("Ángulo");
                ui.add(egui::DragValue::new(&mut nb.angle).range(-180.0..=180.0).suffix("°"));
                ui.label("Estirar");
                let mut t = nb.thin * 100.0;
                if ui.add(egui::DragValue::new(&mut t).range(2.0..=100.0).suffix(" %")).changed() {
                    nb.thin = t / 100.0;
                }
            });
        }
        let mut var = st.profile.is_some();
        if ui.checkbox(&mut var, "Grosor variable").changed() {
            st.profile = var.then_some([0.2, 1.0, 0.2]);
        }
        if let Some(pr) = &mut st.profile {
            ui.horizontal(|ui| {
                for (i, l) in ["Inicio", "Centro", "Final"].iter().enumerate() {
                    ui.label(*l);
                    let mut t = pr[i] * 100.0;
                    if ui.add(egui::DragValue::new(&mut t).range(0.0..=300.0).suffix(" %")).changed() {
                        pr[i] = t / 100.0;
                    }
                }
            });
        }
        if st != st0 {
            self.stroke = st.clone();
            if !ids.is_empty() {
                self.live_edit("Contorno", |t| {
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
    }

    /// The vector effects of the selection: transparency (uniform or fading), shadow,
    /// extrusion, envelope and perspective.
    pub(crate) fn panel_vfx(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal;
        let Some(n0) = self.tab().and_then(|t| t.first_selected().cloned()) else {
            ui.label(RichText::new("Elige un objeto para darle transparencia, sombra, extrusión, envoltura o perspectiva.").color(pal.muted));
            return;
        };
        let mut n = n0.clone();
        crate::theme::section_title(ui, &pal, "Transparencia");
        ui.horizontal(|ui| {
            ui.label("Opacidad");
            let mut o = n.opacity * 100.0;
            if ui.add(egui::DragValue::new(&mut o).range(0.0..=100.0).suffix(" %")).changed() {
                n.opacity = o / 100.0;
            }
        });
        let mut kind = match &n.vfx.fade {
            None => 0,
            Some(f) if f.radial => 2,
            Some(_) => 1,
        };
        let k0 = kind;
        crate::theme::segmented(ui, &pal, &mut kind, &[(0, "Uniforme"), (1, "Lineal"), (2, "Radial")], ui.available_width().min(240.0));
        if kind != k0 {
            n.vfx.fade = match kind {
                0 => None,
                k => Some(Fade { radial: k == 2, start: if k == 2 { [0.5, 0.5] } else { [0.0, 0.5] }, ..Fade::default() }),
            };
        }
        if let Some(f) = &mut n.vfx.fade {
            ui.horizontal(|ui| {
                for (l, val) in [("Desde", &mut f.from), ("Hasta", &mut f.to)] {
                    ui.label(l);
                    let mut t = *val * 100.0;
                    if ui.add(egui::DragValue::new(&mut t).range(0.0..=100.0).suffix(" %")).changed() {
                        *val = t / 100.0;
                    }
                }
            });
        }
        crate::theme::section_title(ui, &pal, "Sombra");
        ui.horizontal(|ui| {
            let s = &mut n.effects.drop_shadow;
            ui.checkbox(&mut s.on, "");
            color_button(ui, &mut s.color);
            ui.add(egui::DragValue::new(&mut s.blur).range(0.0..=200.0).prefix("Desenf. ").suffix(" pt"));
        });
        ui.horizontal(|ui| {
            let s = &mut n.effects.drop_shadow;
            ui.add(egui::DragValue::new(&mut s.dx).range(-500.0..=500.0).prefix("X ").suffix(" pt"));
            ui.add(egui::DragValue::new(&mut s.dy).range(-500.0..=500.0).prefix("Y ").suffix(" pt"));
            let mut o = s.opacity * 100.0;
            if ui.add(egui::DragValue::new(&mut o).range(0.0..=100.0).suffix(" %")).changed() {
                s.opacity = o / 100.0;
            }
        });
        crate::theme::section_title(ui, &pal, "Extrusión");
        let mut ex = n.vfx.extrude.is_some();
        if ui.checkbox(&mut ex, "Extruir").changed() {
            n.vfx.extrude = ex.then(Extrude::default);
        }
        if let Some(e) = &mut n.vfx.extrude {
            ui.horizontal(|ui| {
                ui.add(egui::DragValue::new(&mut e.depth).range(0.0..=1000.0).prefix("Prof. ").suffix(" pt"));
                ui.add(egui::DragValue::new(&mut e.angle).range(-180.0..=180.0).suffix("°"));
                color_button(ui, &mut e.color);
            });
            ui.horizontal(|ui| {
                ui.label("Sombreado");
                let mut s = e.shade * 100.0;
                if ui.add(egui::DragValue::new(&mut s).range(0.0..=100.0).suffix(" %")).changed() {
                    e.shade = s / 100.0;
                }
            });
        }
        crate::theme::section_title(ui, &pal, "Envoltura y perspectiva");
        ui.horizontal_wrapped(|ui| {
            let presets: [(&str, [[f64; 2]; 8]); 5] = [
                ("Arco", [[0.0, 0.0], [0.5, -0.25], [1.0, 0.0], [1.0, 0.5], [1.0, 1.0], [0.5, 0.75], [0.0, 1.0], [0.0, 0.5]]),
                ("Abultar", [[0.0, 0.0], [0.5, -0.2], [1.0, 0.0], [1.2, 0.5], [1.0, 1.0], [0.5, 1.2], [0.0, 1.0], [-0.2, 0.5]]),
                ("Pellizcar", [[0.0, 0.0], [0.5, 0.2], [1.0, 0.0], [0.8, 0.5], [1.0, 1.0], [0.5, 0.8], [0.0, 1.0], [0.2, 0.5]]),
                ("Bandera", [[0.0, 0.0], [0.5, 0.15], [1.0, 0.0], [1.0, 0.5], [1.0, 1.0], [0.5, 1.15], [0.0, 1.0], [0.0, 0.5]]),
                ("Embudo", [[0.0, 0.0], [0.5, 0.0], [1.0, 0.0], [0.85, 0.5], [0.7, 1.0], [0.5, 1.0], [0.3, 1.0], [0.15, 0.5]]),
            ];
            for (name, e) in presets {
                if ui.button(name).clicked() {
                    n.vfx.envelope = Some(e);
                }
            }
            if ui.button("Perspectiva").on_hover_text("Estrecha el lado superior; luego ajusta las esquinas con la herramienta Perspectiva").clicked() {
                n.vfx.perspective = Some([[0.15, 0.0], [0.85, 0.0], [1.0, 1.0], [0.0, 1.0]]);
            }
            if ui.add_enabled(n.vfx.warps(), egui::Button::new("Quitar")).clicked() {
                n.vfx.envelope = None;
                n.vfx.perspective = None;
            }
        });
        if n != n0 {
            let id = n.id;
            self.live_edit("Efectos", |t| crate::tools::replace_node(&mut t.doc, id, n));
        }
    }

    /// Node editing: the node types and path operations, for the Node tool.
    fn node_options(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal;
        let Some(tab) = self.tab() else { return };
        let path_id = tab.selected().iter().find(|n| matches!(&n.kind, Kind::Shape(s) if matches!(s.geom, Geom::Path(_)))).map(|n| n.id);
        let Some(id) = path_id else {
            ui.label(RichText::new("Elige una curva para editar sus nodos. Las formas se convierten en curvas con «Convertir en curvas».").color(pal.muted));
            if ui.button("Convertir en curvas").clicked() {
                let ctx = ui.ctx().clone();
                self.action(crate::menus::Action::ConvertToCurves, &ctx);
            }
            return;
        };
        let sel = self.node_sel.filter(|(nid, _, _)| *nid == id);
        ui.label(RichText::new(if sel.is_some() { "Nodo elegido" } else { "Sin nodo elegido: los tipos se aplican a todos" }).size(11.5).color(pal.muted));
        let mut op: Option<NodeOp> = None;
        ui.horizontal_wrapped(|ui| {
            for (o, name, tip) in NodeOp::ALL {
                let needs_node = matches!(o, NodeOp::ToLine | NodeOp::ToCurve | NodeOp::Add | NodeOp::Delete | NodeOp::Break);
                if ui.add_enabled(!needs_node || sel.is_some(), egui::Button::new(name)).on_hover_text(tip).clicked() {
                    op = Some(o);
                }
            }
        });
        if let Some(o) = op {
            let (s, i) = sel.map(|(_, s, i)| (s, Some(i))).unwrap_or((0, None));
            let mut keep = None;
            self.edit("Editar nodos", |t| {
                if let Some(Node { kind: Kind::Shape(ShapeData { geom: Geom::Path(p), .. }), .. }) = t.doc.get_mut(id) {
                    keep = node_op(p, s, i, o);
                }
            });
            self.node_sel = keep.map(|k| (id, s, k));
        }
        // The chosen node's position.
        if let Some((_, s, i)) = sel {
            let node = self.tab().and_then(|t| t.doc.get(id)).and_then(|n| if let Kind::Shape(ShapeData { geom: Geom::Path(p), xf, .. }) = &n.kind { p.subs.get(s).and_then(|sp| sp.nodes.get(i)).map(|nd| (*nd, xf.a())) } else { None });
            if let Some((nd, xf)) = node {
                let pp = xf * kurbo::Point::new(nd.p[0], nd.p[1]);
                let (mut x, mut y) = (pp.x, pp.y);
                let ch = ui.horizontal(|ui| ui.add(egui::DragValue::new(&mut x).prefix("X ").suffix(" pt")).changed() | ui.add(egui::DragValue::new(&mut y).prefix("Y ").suffix(" pt")).changed()).inner;
                if ch {
                    let l = xf.inverse() * kurbo::Point::new(x, y);
                    let d = [l.x - nd.p[0], l.y - nd.p[1]];
                    self.live_edit("Mover nodo", |t| {
                        if let Some(Node { kind: Kind::Shape(ShapeData { geom: Geom::Path(p), .. }), .. }) = t.doc.get_mut(id) {
                            if let Some(n) = p.subs.get_mut(s).and_then(|sp| sp.nodes.get_mut(i)) {
                                for q in [&mut n.p, &mut n.cin, &mut n.cout] {
                                    q[0] += d[0];
                                    q[1] += d[1];
                                }
                            }
                        }
                    });
                }
            }
        }
    }

    /// Tables: rows, columns, the cell being written, type and colours.
    fn table_options(&mut self, ui: &mut egui::Ui, id: u64) {
        let pal = self.pal;
        let Some(t0) = self.tab().and_then(|t| t.doc.get(id)).and_then(|n| if let Kind::Shape(ShapeData { geom: Geom::Table(t), .. }) = &n.kind { Some((**t).clone()) } else { None }) else { return };
        let mut t = t0.clone();
        let cell = self.table_cell.filter(|(tid, _, _)| *tid == id).map(|(_, r, c)| (r.min(t.rows - 1), c.min(t.cols - 1)));
        ui.horizontal(|ui| {
            let (mut r, mut c) = (t.rows, t.cols);
            ui.label("Filas");
            let a = ui.add(egui::DragValue::new(&mut r).range(1..=200)).changed();
            ui.label("Columnas");
            let b = ui.add(egui::DragValue::new(&mut c).range(1..=50)).changed();
            if a || b {
                t.resize_grid(r, c);
            }
        });
        if let Some((r, c)) = cell {
            ui.label(RichText::new(format!("Celda {} · {}", r + 1, c + 1)).font(crate::theme::semibold(12.0)));
            let mut text = t.cell(r, c).to_string();
            if ui.add(egui::TextEdit::multiline(&mut text).desired_rows(2).desired_width(f32::INFINITY)).changed() {
                t.set_cell(r, c, &text);
            }
            ui.horizontal_wrapped(|ui| {
                if ui.button("Fila encima").clicked() {
                    t.insert_row(r);
                }
                if ui.button("Fila debajo").clicked() {
                    t.insert_row(r + 1);
                }
                if ui.button("Columna antes").clicked() {
                    t.insert_col(c);
                }
                if ui.button("Columna después").clicked() {
                    t.insert_col(c + 1);
                }
                if ui.button("Borrar fila").clicked() {
                    t.delete_row(r);
                }
                if ui.button("Borrar columna").clicked() {
                    t.delete_col(c);
                }
            });
        } else {
            ui.label(RichText::new("Haz clic en una celda con la herramienta Tabla para escribir en ella.").size(11.5).color(pal.muted));
        }
        egui::Grid::new("table-style").num_columns(2).spacing([8.0, 6.0]).show(ui, |ui| {
            ui.label("Tamaño");
            ui.add(egui::DragValue::new(&mut t.size).range(4.0..=96.0).suffix(" pt"));
            ui.end_row();
            ui.label("Alineación");
            crate::theme::segmented(ui, &pal, &mut t.align, &[(Align::Left, "icon:text-align-start"), (Align::Center, "icon:text-align-center"), (Align::Right, "icon:text-align-end")], 120.0);
            ui.end_row();
            ui.label("Texto");
            color_button(ui, &mut t.color);
            ui.end_row();
            ui.label("Encabezado");
            ui.horizontal(|ui| {
                ui.checkbox(&mut t.header, "");
                color_button(ui, &mut t.header_fill);
                color_button(ui, &mut t.header_color);
            });
            ui.end_row();
            ui.label("Filas alternas");
            ui.horizontal(|ui| {
                let mut on = t.stripe.is_some();
                if ui.checkbox(&mut on, "").changed() {
                    t.stripe = on.then_some(Rgba::hex(0xF1ECFB));
                }
                if let Some(s) = &mut t.stripe {
                    color_button(ui, s);
                }
            });
            ui.end_row();
            ui.label("Fondo");
            color_button(ui, &mut t.fill);
            ui.end_row();
            ui.label("Líneas");
            ui.horizontal(|ui| {
                color_button(ui, &mut t.border);
                ui.add(egui::DragValue::new(&mut t.border_w).range(0.0..=20.0).speed(0.05).suffix(" pt"));
            });
            ui.end_row();
            ui.label("Margen interno");
            ui.add(egui::DragValue::new(&mut t.pad).range(0.0..=60.0).suffix(" pt"));
            ui.end_row();
        });
        if t != t0 {
            self.live_edit("Tabla", |tab| {
                if let Some(Node { kind: Kind::Shape(ShapeData { geom: Geom::Table(tt), .. }), .. }) = tab.doc.get_mut(id) {
                    **tt = t;
                }
            });
        }
    }

    fn connector_options(&mut self, ui: &mut egui::Ui, id: u64) {
        let pal = self.pal;
        let Some(c0) = self.tab().and_then(|t| t.doc.get(id)).and_then(|n| if let Kind::Shape(ShapeData { geom: Geom::Connector(c), .. }) = &n.kind { Some(c.clone()) } else { None }) else { return };
        let mut c = c0.clone();
        crate::theme::segmented(ui, &pal, &mut c.style, &[(ConnStyle::Straight, "Recto"), (ConnStyle::Elbow, "En ángulo"), (ConnStyle::Curved, "Curvo")], ui.available_width().min(240.0));
        ui.label(RichText::new(format!("Une: {} → {}", if c.from.is_some() { "objeto" } else { "punto libre" }, if c.to.is_some() { "objeto" } else { "punto libre" })).size(11.5).color(pal.muted));
        if c != c0 {
            self.live_edit("Conector", |t| {
                if let Some(Node { kind: Kind::Shape(ShapeData { geom: Geom::Connector(cc), .. }), .. }) = t.doc.get_mut(id) {
                    *cc = c;
                }
            });
        }
    }

    fn page_options(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let Some(tab) = self.tab() else { return };
        let page = tab.page;
        let Some(pg) = tab.pages().get(page).cloned() else { return };
        let (unit, dpi) = (tab.doc.unit, tab.doc.dpi);
        ui.label(RichText::new(format!("Página {}", page + 1)).font(crate::theme::semibold(12.5)));
        let (mut w, mut h) = (pg.w, pg.h);
        let changed = ui.horizontal(|ui| crate::dialogs_ui::unit_field(ui, &mut w, unit, dpi) | crate::dialogs_ui::unit_field(ui, &mut h, unit, dpi)).inner;
        if changed {
            self.live_edit("Tamaño de página", |t| {
                if let Some(p) = t.pages_mut().get_mut(page) {
                    p.w = w.max(8.0);
                    p.h = h.max(8.0);
                }
            });
        }
        let mut act = None;
        ui.horizontal_wrapped(|ui| {
            use crate::menus::Action as A;
            for (label, a) in [("Añadir", A::AddPage), ("Duplicar", A::DuplicatePage), ("Borrar", A::DeletePage), ("Girar 90°", A::RotateCanvas(90)), ("Encajar", A::FitPage)] {
                if ui.button(label).clicked() {
                    act = Some(a);
                }
            }
        });
        if let Some(a) = act {
            self.action(a, &ctx);
        }
        ui.add_space(4.0);
        self.pages_panel(ui);
    }

    /// The tools sidebar's options: what the chosen tool and the selection call for.
    pub(crate) fn panel_properties(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal;
        let tool = self.tool();
        let inf = crate::tools::info(tool);
        ui.horizontal(|ui| {
            crate::icons::paint(ui, inf.icon, egui::Rect::from_min_size(ui.cursor().min + Vec2::new(0.0, 1.0), Vec2::splat(16.0)), pal.accent);
            ui.add_space(22.0);
            ui.label(RichText::new(inf.name).font(crate::theme::semibold(13.0)).color(pal.ink));
        });
        ui.label(RichText::new(crate::tools::tool_hint(tool)).size(11.0).color(pal.muted));
        ui.add_space(4.0);
        let Some(tab) = self.tab() else { return };
        let sel: Vec<Node> = tab.selected().into_iter().cloned().collect();
        let editing_text = tab.text.is_some();
        let geom_of = |n: &Node| if let Kind::Shape(s) = &n.kind { Some(s.geom.clone()) } else { None };
        let table = sel.first().filter(|n| matches!(geom_of(n), Some(Geom::Table(_)))).map(|n| n.id);
        let connector = sel.first().filter(|n| matches!(geom_of(n), Some(Geom::Connector(_)))).map(|n| n.id);
        let text_sel = sel.iter().any(|n| matches!(n.kind, Kind::Text(_)));
        let fold = |ui: &mut egui::Ui, id: &str, title: &str, open: bool| crate::theme::fold_header(ui, &pal, id, title, open);
        match tool {
            Tool::Node => self.node_options(ui),
            Tool::Gradient | Tool::Mesh | Tool::Fill => self.panel_fill(ui),
            Tool::Outline => self.panel_outline(ui),
            Tool::Transparency | Tool::Shadow | Tool::Extrude | Tool::Envelope | Tool::Perspective => self.panel_vfx(ui),
            Tool::PageTool => self.page_options(ui),
            Tool::Table if table.is_some() => self.table_options(ui, table.unwrap()),
            Tool::ArtText | Tool::FrameText => {
                self.panel_character(ui);
                ui.separator();
                self.panel_paragraph(ui);
            }
            _ if editing_text || (tool == Tool::Move && text_sel) => {
                self.panel_character(ui);
                ui.separator();
                self.panel_paragraph(ui);
            }
            Tool::Move if table.is_some() => self.table_options(ui, table.unwrap()),
            Tool::Move if connector.is_some() => {
                self.connector_options(ui, connector.unwrap());
                if fold(ui, "conn-outline", "Contorno y flechas", true) {
                    self.panel_outline(ui);
                }
            }
            Tool::Move if !sel.is_empty() => {
                // Pixelmator's Arrange, with the style below.
                self.panel_transform(ui);
                self.panel_align(ui);
                if sel.len() >= 2 {
                    ui.horizontal_wrapped(|ui| {
                        use crate::menus::Action as A;
                        let ctx = ui.ctx().clone();
                        let mut act = None;
                        for (label, a) in [("Agrupar", A::Group), ("Combinar", A::CompoundPath), ("Añadir", A::Boolean(crate::booleans::BoolOp::Add)), ("Sustraer", A::Boolean(crate::booleans::BoolOp::Subtract)), ("Intersecar", A::Boolean(crate::booleans::BoolOp::Intersect)), ("Excluir", A::Boolean(crate::booleans::BoolOp::Xor)), ("Dividir", A::Boolean(crate::booleans::BoolOp::Divide))] {
                            if ui.button(label).clicked() {
                                act = Some(a);
                            }
                        }
                        if let Some(a) = act {
                            self.action(a, &ctx);
                        }
                    });
                }
                if fold(ui, "prop-fill", "Relleno", false) {
                    self.panel_fill(ui);
                }
                if fold(ui, "prop-outline", "Contorno", false) {
                    self.panel_outline(ui);
                }
                if fold(ui, "prop-fx", "Efectos", false) {
                    self.panel_vfx(ui);
                }
            }
            t if crate::tools::is_pixel_brush(t) => {
                self.context_bar(ui);
                if fold(ui, "prop-brushes", "Pinceles", true) {
                    self.panel_brushes(ui);
                }
            }
            _ => {
                self.context_bar(ui);
                if matches!(tool, Tool::Rect | Tool::Rect3 | Tool::Ellipse | Tool::Ellipse3 | Tool::Polygon | Tool::Star | Tool::Shape(_)) && fold(ui, "shape-style", "Estilo", true) {
                    self.panel_fill(ui);
                    self.panel_outline(ui);
                }
                if let Tool::Connector(_) = tool {
                    if fold(ui, "conn-style", "Contorno y flechas", true) {
                        self.panel_outline(ui);
                    }
                }
                if tool == Tool::Table {
                    ui.horizontal(|ui| {
                        ui.label("Tablas nuevas");
                        ui.add(egui::DragValue::new(&mut self.shape_opts.table_rows).range(1..=200).suffix(" filas"));
                        ui.add(egui::DragValue::new(&mut self.shape_opts.table_cols).range(1..=50).suffix(" col."));
                    });
                }
            }
        }
    }
}
