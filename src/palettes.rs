//! The options of the tools sidebar (Pixelmator Pro's way: pick a tool, its settings show below)
//! and the palettes behind them: Fill (uniform, gradients of five kinds, mesh, pattern,
//! texture), Outline (colour, width, dashes, corners, ends, position, arrowheads, calligraphy,
//! variable width), vector effects, node editing, tables and pages.

use crate::app::App;
use crate::model::*;
use crate::tools::Tool;
use eframe::egui::{self, RichText, Vec2};
use crate::theme::Tip;

/// What the Outline options add to or take from the document's library.
#[derive(Clone)]
enum LibOp {
    AddDash(NamedDash),
    AddProfile(NamedProfile),
    AddBrush(BrushPreset),
    RemoveDash(usize),
    RemoveProfile(usize),
    RemoveBrush(usize),
}

/// A button that opens a small pop-up to name what is saved; the name when «Guardar» is
/// pressed (an empty one isn't taken).
pub(crate) fn name_popup(ui: &mut egui::Ui, id: &str, label: &str, suggestion: &str) -> Option<String> {
    let key = egui::Id::new(("name-popup", id));
    let resp = ui.button(label);
    let mut out = None;
    egui::Popup::menu(&resp).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
        let mut name: String = ui.data(|d| d.get_temp(key)).unwrap_or_else(|| suggestion.to_string());
        ui.label("Nombre");
        let edit = ui.add(egui::TextEdit::singleline(&mut name).desired_width(180.0));
        let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        ui.horizontal(|ui| {
            if (ui.button("Guardar").clicked() || enter) && !name.trim().is_empty() {
                out = Some(name.trim().to_string());
                ui.close();
            }
            if ui.button("Cancelar").clicked() {
                ui.close();
            }
        });
        ui.data_mut(|d| d.insert_temp(key, name));
    });
    if out.is_some() {
        ui.data_mut(|d| d.remove::<String>(key));
    }
    out
}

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
    SetStart,
}

impl NodeOp {
    pub const ALL: [(NodeOp, &'static str, &'static str); 12] = [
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
        (NodeOp::Reverse, "Invertir dirección", "El trayecto empieza por el otro extremo (las flechas muestran su dirección)"),
        (NodeOp::SetStart, "Punto inicial", "El trayecto empieza en el nodo elegido (si está cerrado) o por ese extremo (si está abierto)"),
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
/// The type a double click turns a node into, round the three: cúspide → simétrico →
/// suavizado → cúspide (a connector counts as suavizado).
pub fn next_node_type(nd: &PNode) -> NodeOp {
    if !nd.smooth {
        NodeOp::Symmetric
    } else if nd.sym && !nd.connector {
        NodeOp::Smooth
    } else {
        NodeOp::Cusp
    }
}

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
        // A type chosen in the palette (or by a double click) replaces a connector.
        nd.connector = false;
        match op {
            NodeOp::Cusp => {
                nd.smooth = false;
                nd.sym = false;
            }
            NodeOp::Smooth | NodeOp::Symmetric => {
                nd.sym = op == NodeOp::Symmetric;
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
                // Where a curve meets the new straight stretch, its node becomes a connector:
                // the curve's handle turns to the line's direction (keeping its length), so the
                // curve runs into the line smoothly; the handle towards the line stays hidden.
                let dir = b.sub(a);
                if dir.len() > 1e-9 {
                    let d = dir.norm();
                    let (has_prev, has_next) = (k > 0 || sub.closed, j + 1 < n || sub.closed);
                    let nk = &mut sub.nodes[k];
                    let lin = a.sub(v(nk.cin)).len();
                    if has_prev && lin > 1e-9 {
                        nk.cin = a.sub(d.mul(lin)).arr();
                        nk.connector = true;
                        nk.smooth = true;
                        nk.sym = false;
                    }
                    let nj = &mut sub.nodes[j];
                    let lout = v(nj.cout).sub(b).len();
                    if has_next && lout > 1e-9 {
                        nj.cout = b.add(d.mul(lout)).arr();
                        nj.connector = true;
                        nj.smooth = true;
                        nj.sym = false;
                    }
                }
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
            let node = PNode { p: m.arr(), cin: r0.arr(), cout: r1.arr(), smooth: true, sym: false, connector: false };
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
        NodeOp::SetStart => {
            let k = i?.min(n - 1);
            if sub.closed {
                sub.nodes.rotate_left(k);
                Some(0)
            } else if k + 1 == n {
                sub.nodes.reverse();
                for nd in &mut sub.nodes {
                    std::mem::swap(&mut nd.cin, &mut nd.cout);
                }
                Some(0)
            } else {
                i
            }
        }
    }
}

/// The kinds of fill the Fill palette offers, with their names.
const FILL_KINDS: [&str; 12] = ["Ninguno", "Uniforme", "Lineal", "Elíptico", "Cónico", "Cuadrado", "Con forma", "Malla", "Patrón", "Textura", "Puntos", "Procedimental"];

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
        Paint::Dots(_) => 10,
        Paint::Procedural(_) => 11,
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
        7 => Paint::Mesh(Mesh::new(2, 2, a, b)),
        8 => Paint::Pattern(PatternFill::new(PatternKind::Stripes, a, b)),
        9 => Paint::Texture(TextureFill::new(TextureKind::Clouds, a, b)),
        10 => Paint::Dots(DotsFill { fg: a, bg: b, ..Default::default() }),
        _ => Paint::Procedural(ProcFill { colors: Gradient::linear(a, b), ..Default::default() }),
    }
}

/// A colour button: it opens the colour editor (colorui.rs) with the colour model chosen last.
/// The corner types as tiles, each with a little rectangle cut that way (Pixelmator's shape
/// tiles); `current` None when the corners differ. `kinds`: the built-in ones and the document's
/// own (`CornerKind::offered`). Returns the one clicked.
pub(crate) fn corner_picker(ui: &mut egui::Ui, pal: &crate::theme::Pal, current: Option<CornerKind>, kinds: &[CornerKind]) -> Option<CornerKind> {
    let mut out = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);
        let w = ((ui.available_width() - 5.0 * 4.0) / 6.0).clamp(28.0, 40.0);
        for &k in kinds {
            let (r, resp) = ui.allocate_exact_size(Vec2::new(w, 28.0), egui::Sense::click());
            let on = current.is_some_and(|c| c.same(k));
            let fill = if on {
                pal.sel
            } else if resp.hovered() {
                pal.hover
            } else {
                pal.field
            };
            ui.painter().rect_filled(r, 6.0, fill);
            if on {
                ui.painter().rect_stroke(r, 6.0, egui::Stroke::new(1.5, pal.accent), egui::StrokeKind::Inside);
            }
            // A little rectangle with its corners cut this way.
            let g = kurbo::Rect::new(0.0, 0.0, (w - 12.0) as f64, 16.0);
            let path = cornered_rect(g, [5.5; 4], [k; 4]);
            let o = r.center() - Vec2::new((w - 12.0) / 2.0, 8.0);
            let mut pts: Vec<egui::Pos2> = vec![];
            kurbo::flatten(path.elements().iter().copied(), 0.2, |el| match el {
                kurbo::PathEl::MoveTo(p) | kurbo::PathEl::LineTo(p) => pts.push(o + Vec2::new(p.x as f32, p.y as f32)),
                _ => {}
            });
            ui.painter().add(egui::Shape::closed_line(pts, egui::Stroke::new(1.4, if on { pal.accent } else { pal.ink })));
            if resp.tip(k.name()).clicked() {
                out = Some(k);
            }
        }
    });
    out
}

/// An ornamental corner's own setting: how far it reaches out or cuts in ("Forma"), or for the
/// shells and the teeth how many there are ("Repeticiones"). The new shape (0–100) when changed.
pub(crate) fn corner_shape_slider(ui: &mut egui::Ui, k: CornerKind) -> Option<u8> {
    let v = k.shape()?;
    if let Some(n) = k.repeats() {
        let mut f = n as f32;
        let changed = crate::theme::pslider(ui, "Repeticiones", &mut f, 2.0..=10.0, "", 0, false).tip("Cuántas conchas o dientes tiene la esquina (en el Lienzo, su tirador redondo)").changed();
        return changed.then(|| (((f.round() - 2.0) / 8.0) * 100.0).round().clamp(0.0, 100.0) as u8);
    }
    let mut f = v as f32;
    let changed = crate::theme::pslider(ui, "Forma", &mut f, 0.0..=100.0, " %", 0, false).tip("Cuánto sale o entra el adorno de la esquina (en el Lienzo, su tirador redondo)").changed();
    changed.then(|| f.round() as u8)
}

fn color_button(ui: &mut egui::Ui, c: &mut Rgba) -> bool {
    crate::colorui::edit(ui, c)
}

/// Which of an object's fills and strokes the Appearance card edits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LookPick {
    /// Its own fill.
    Fill,
    /// Its own stroke.
    Stroke,
    /// One of the fills and strokes added over them.
    Extra(usize),
}

/// What a fill is, in words (Uniforme, Lineal...).
pub(crate) fn paint_name(p: &Paint) -> &'static str {
    FILL_KINDS[fill_kind(p)]
}

/// A stroke's chip: its paint as a ring, as thick as the stroke (within reason).
pub(crate) fn stroke_chip(p: &egui::Painter, r: egui::Rect, st: &StrokeStyle, bg: egui::Color32) {
    crate::theme::paint_chip(p, r, &st.paint, 4.0);
    if !st.paint.is_none() {
        let t = (st.width as f32).clamp(1.5, 5.0);
        p.rect_filled(r.shrink(t), 2.0, bg);
    }
}

impl App {
    /// The extra fill (or stroke) chosen in Appearance, when it is one of the first selected
    /// object's: (object, entry, what it is).
    pub(crate) fn look_target(&self, fill: bool) -> Option<(u64, usize, Appearance)> {
        let (id, LookPick::Extra(k)) = self.look_sel? else { return None };
        let n = self.tab()?.first_selected()?;
        if n.id != id {
            return None;
        }
        let a = n.appearance.get(k)?;
        (a.is_fill() == fill).then(|| (id, k, a.clone()))
    }

    /// The row Appearance shows chosen for the first selected object (its own fill by default).
    fn look_pick(&self, n: &Node) -> LookPick {
        match self.look_sel {
            Some((id, LookPick::Extra(k))) if id == n.id && k < n.appearance.len() => LookPick::Extra(k),
            Some((id, p @ (LookPick::Fill | LookPick::Stroke))) if id == n.id => p,
            _ => LookPick::Fill,
        }
    }

    /// Affinity's Appearance in Pixelmator's look: the object's fills and strokes, the last one
    /// added first (it is drawn on top), its own stroke and fill at the end; a click chooses the
    /// one to edit below, ＋ adds a fill or a stroke over the others.
    pub(crate) fn panel_appearance(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal;
        let Some(n) = self.tab().and_then(|t| t.first_selected().cloned()) else { return };
        let (fill, stroke) = match &n.kind {
            Kind::Shape(s) => (s.fill.clone(), s.stroke.clone()),
            Kind::Text(t) => (t.fill.clone(), t.stroke.clone()),
            _ => {
                ui.label(RichText::new("Este objeto no tiene relleno ni trazo.").color(pal.muted));
                return;
            }
        };
        let text = matches!(n.kind, Kind::Text(_));
        let pick = self.look_pick(&n);
        let mut chosen = pick;
        let mut remove: Option<usize> = None;
        let mut add: Option<Appearance> = None;
        let bg = if pal.dark { egui::Color32::from_gray(38) } else { egui::Color32::from_gray(246) };
        let mut row = |ui: &mut egui::Ui, which: LookPick, title: String, detail: String, chip: &dyn Fn(&egui::Painter, egui::Rect)| -> egui::Response {
            let w = ui.available_width();
            let (r, resp) = ui.allocate_exact_size(Vec2::new(w, 28.0), egui::Sense::click_and_drag());
            let on = chosen == which;
            if on {
                ui.painter().rect_filled(r, 6.0, pal.sel);
            } else if resp.hovered() {
                ui.painter().rect_filled(r, 6.0, pal.hover);
            }
            let cr = egui::Rect::from_min_size(egui::pos2(r.left() + 6.0, r.center().y - 8.0), Vec2::new(26.0, 16.0));
            chip(ui.painter(), cr);
            ui.painter().text(egui::pos2(cr.right() + 8.0, r.center().y), egui::Align2::LEFT_CENTER, title, crate::theme::semibold(12.0), pal.ink);
            ui.painter().text(egui::pos2(r.right() - if matches!(which, LookPick::Extra(_)) { 30.0 } else { 8.0 }, r.center().y), egui::Align2::RIGHT_CENTER, detail, egui::FontId::proportional(11.0), pal.muted);
            if resp.clicked() {
                chosen = which;
            }
            resp
        };
        // Text: its letters' own fill and stroke first (every kind of fill: gradients, patterns,
        // textures, mesh...; every stroke option: dashes, variable width, calligraphy, rough
        // edge, motifs, several lines), then what's added over them, then the frame's.
        let letter_fill = if text { n.appearance.iter().position(|a| a.is_fill()) } else { None };
        let letter_stroke = if text { n.appearance.iter().position(|a| !a.is_fill()) } else { None };
        if let Kind::Text(t) = &n.kind {
            let ink = self.tab().and_then(|tb| tb.doc.story(t.story)).and_then(|s| s.paras.first()).and_then(|p| p.runs.first()).map(|r| r.fmt.color).unwrap_or(Rgba::BLACK);
            let lf = letter_fill.and_then(|k| match &n.appearance[k] {
                Appearance::Fill(p) => Some(p.clone()),
                _ => None,
            });
            let ls = letter_stroke.and_then(|k| match &n.appearance[k] {
                Appearance::Stroke(s) => Some(s.clone()),
                _ => None,
            });
            let shown_fill = lf.clone().unwrap_or(Paint::Solid(ink));
            let fr = row(ui, LookPick::Extra(letter_fill.unwrap_or(usize::MAX - 1)), "Relleno de las letras".into(), if lf.is_some() { paint_name(&shown_fill).to_string() } else { "Color del texto".into() }, &|p, r| crate::theme::paint_chip(p, r, &shown_fill, 4.0));
            if fr.clicked() && letter_fill.is_none() {
                add = Some(Appearance::Fill(Paint::Solid(ink)));
            }
            let shown_stroke = ls.clone().unwrap_or_default();
            let sr = row(ui, LookPick::Extra(letter_stroke.unwrap_or(usize::MAX - 2)), "Trazado de las letras".into(), if ls.as_ref().is_some_and(|s| s.visible()) { format!("{:.1} pt", shown_stroke.width) } else { "Ninguno".into() }, &|p, r| stroke_chip(p, r, &shown_stroke, bg));
            if sr.clicked() && letter_stroke.is_none() {
                add = Some(Appearance::Stroke(StrokeStyle { paint: Paint::Solid(Rgba::hex(0x1D1D1F)), width: 1.0, join: Join::Round, ..StrokeStyle::default() }));
            }
            ui.add_space(2.0);
        }
        // The names the Relleno and Trazado palettes give them: its own is «Relleno 1» and
        // «Trazado 1», the added ones count up from the bottom (unless they were named).
        let number = |k: usize| 1 + n.appearance[..=k].iter().filter(|a| a.is_fill() == n.appearance[k].is_fill()).count();
        for k in (0..n.appearance.len()).rev() {
            if Some(k) == letter_fill || Some(k) == letter_stroke {
                continue;
            }
            let a = n.appearance[k].clone();
            let (title, detail) = match &a {
                Appearance::Fill(p) => (n.look_name(k).cloned().unwrap_or_else(|| format!("Relleno {}", number(k))), paint_name(p).to_string()),
                Appearance::Stroke(s) => (n.look_name(k).cloned().unwrap_or_else(|| format!("Trazado {}", number(k))), format!("{:.1} pt", s.width)),
            };
            let resp = row(ui, LookPick::Extra(k), title, detail, &|p, r| match &a {
                Appearance::Fill(pt) => crate::theme::paint_chip(p, r, pt, 4.0),
                Appearance::Stroke(s) => stroke_chip(p, r, s, bg),
            });
            // Each fill and stroke can be dragged onto another object.
            crate::dropstyle::source(&resp, match &a {
                Appearance::Fill(pt) => crate::dropstyle::StyleDrop::Fill(pt.clone()),
                Appearance::Stroke(s) => crate::dropstyle::StyleDrop::Stroke(s.clone()),
            });
            let del = egui::Rect::from_center_size(egui::pos2(resp.rect.right() - 15.0, resp.rect.center().y), Vec2::splat(20.0));
            let dr = ui.interact(del, ui.id().with(("look-del", k)), egui::Sense::click()).tip("Quitar");
            crate::icons::paint(ui, "trash-2", del.shrink(3.0), if dr.hovered() { pal.ink } else { pal.muted });
            if dr.clicked() {
                remove = Some(k);
            }
        }
        let on_path = matches!(&n.kind, Kind::Text(t) if t.opts.path.is_some());
        let own = n.stroke_name.clone().unwrap_or_else(|| (if on_path { "Trazado de la curva" } else if text { "Trazado del marco" } else { "Trazado 1" }).to_string());
        let sr = row(ui, LookPick::Stroke, own, if stroke.visible() { format!("{:.1} pt", stroke.width) } else { "Ninguno".into() }, &|p, r| stroke_chip(p, r, &stroke, bg));
        crate::dropstyle::source(&sr, crate::dropstyle::StyleDrop::Stroke(stroke.clone()));
        let own_fill = n.fill_name.clone().unwrap_or_else(|| (if on_path { "Relleno de la curva" } else if text { "Fondo del marco" } else { "Relleno 1" }).to_string());
        let fr = row(ui, LookPick::Fill, own_fill, paint_name(&fill).to_string(), &|p, r| crate::theme::paint_chip(p, r, &fill, 4.0));
        crate::dropstyle::source(&fr, crate::dropstyle::StyleDrop::Fill(fill.clone()));
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            if ui.button("+ Relleno").tip(if text { "Añadir un relleno a las letras" } else { "Añadir un relleno encima de los demás" }).clicked() {
                add = Some(Appearance::Fill(Paint::Solid(Rgba::hex(0x7B5CFF).with_a(0.45))));
            }
            if ui.button("+ Trazo").tip(if text { "Añadir un trazo a las letras" } else { "Añadir un trazo encima de los demás" }).clicked() {
                add = Some(Appearance::Stroke(StrokeStyle { paint: Paint::Solid(Rgba::hex(0xFF9F0A)), width: if text { 1.0 } else { 2.0 }, ..stroke.clone() }));
            }
        });
        let id = n.id;
        if let Some(a) = add {
            let k = n.appearance.len();
            self.edit(if a.is_fill() { "Añadir relleno" } else { "Añadir trazo" }, |t| {
                if let Some(nd) = t.doc.get_mut(id) {
                    nd.appearance.push(a);
                }
            });
            chosen = LookPick::Extra(k);
        }
        if let Some(k) = remove {
            self.edit("Quitar del estilo", |t| {
                if let Some(nd) = t.doc.get_mut(id) {
                    if k < nd.appearance.len() {
                        nd.appearance.remove(k);
                    }
                }
            });
            chosen = match chosen {
                LookPick::Extra(j) if j == k => LookPick::Fill,
                LookPick::Extra(j) if j > k => LookPick::Extra(j - 1),
                c => c,
            };
        }
        self.look_sel = Some((id, chosen));
        ui.add_space(6.0);
        // The object's own fill or stroke chosen: the Color palette itself (its Color and Muestras
        // sections) for it, when it's one colour (or none yet).
        if !text && matches!(chosen, LookPick::Fill | LookPick::Stroke) {
            let stroke_pick = chosen == LookPick::Stroke;
            let uniform = if stroke_pick { matches!(stroke.paint, Paint::Solid(_) | Paint::None) } else { matches!(fill, Paint::Solid(_) | Paint::None) };
            if uniform {
                self.color_target = if stroke_pick { crate::app::ColorTarget::Stroke } else { crate::app::ColorTarget::Fill };
                crate::theme::section_title(ui, &pal, if stroke_pick { "Color del trazado" } else { "Color del relleno" });
                self.color_sections(ui);
                ui.add_space(4.0);
            }
        }
        match chosen {
            // A fill or stroke added over the object's own: its editor alone.
            LookPick::Extra(k) => {
                let is_fill = self.tab().and_then(|t| t.doc.get(id)).and_then(|nd| nd.appearance.get(k).map(|a| a.is_fill())).unwrap_or(true);
                if is_fill {
                    self.panel_fill(ui);
                } else {
                    self.panel_outline(ui);
                }
            }
            // The object's own fill and stroke, both at hand with every option (any kind of fill;
            // width, dashes, arrowheads and markers, variable width, brushes and motifs).
            _ => {
                if crate::theme::fold_header(ui, &pal, "look-fill", if text { "Fondo del marco" } else { "Relleno" }, !text || chosen == LookPick::Fill) {
                    self.panel_fill(ui);
                }
                if crate::theme::fold_header(ui, &pal, "look-stroke", if text { "Trazado del marco" } else { "Trazado" }, !text || chosen == LookPick::Stroke) {
                    self.panel_outline(ui);
                }
            }
        }
    }

    /// The fill being edited: the first selected shape's (or text frame's), or the default.
    fn current_fill(&self) -> (Vec<u64>, Paint) {
        if let Some((id, _, Appearance::Fill(p))) = self.look_target(true) {
            return (vec![id], p);
        }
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
        if let Some((id, k, _)) = self.look_target(true) {
            self.live_edit("Relleno", |t| {
                if let Some(a) = t.doc.get_mut(id).and_then(|n| n.appearance.get_mut(k)) {
                    *a = Appearance::Fill(p.clone());
                }
            });
            return;
        }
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
        let (ids, fill) = self.current_fill();
        let p = self.paint_body(ui, &fill, &ids);
        if p != fill {
            // Malla chosen for the object: it goes to Relleno, which shows the mesh's nodes on it.
            let to_mesh = matches!(p, Paint::Mesh(_)) && !matches!(fill, Paint::Mesh(_)) && !ids.is_empty();
            self.set_fill(&ids, p);
            if to_mesh {
                self.mesh_sel = None;
                if self.tool() == crate::tools::Tool::Move {
                    self.set_tool(crate::tools::Tool::Gradient);
                }
            }
        }
    }

    /// The fill kinds as tiles and the chosen kind's settings: the Fill palette's body, also
    /// used by Graph's nodes and Chart's series. Returns the paint as edited.
    pub(crate) fn paint_body(&mut self, ui: &mut egui::Ui, fill: &Paint, ids: &[u64]) -> Paint {
        let pal = self.pal;
        let fill = fill.clone();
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
                if resp.tip(*name).clicked() && !on {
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
                    if crate::theme::num_field!(ui, &mut a, 0.0..=100.0, ui.add(crate::units::Num::new(&mut a).range(0.0..=100.0).suffix(" %"))).changed() {
                        c.a = a / 100.0;
                    }
                });
            }
            Paint::Mesh(m) => {
                let max = crate::model::MESH_MAX;
                ui.horizontal(|ui| {
                    let (mut c, mut r) = (m.cols, m.rows);
                    ui.label("Nodos");
                    let ch = crate::theme::num_field!(ui, &mut c, 2..=max, ui.add(crate::units::Num::new(&mut c).range(2..=max).prefix("↔ "))).changed() | crate::theme::num_field!(ui, &mut r, 2..=max, ui.add(crate::units::Num::new(&mut r).range(2..=max).prefix("↕ "))).changed();
                    if ch {
                        *m = m.resized(c, r);
                    }
                });
                crate::theme::note(ui, "Con Relleno: clic en un nodo para darle color; arrástralo para curvar el paso de los colores. Doble clic dentro de la malla añade una fila y una columna; Supr quita las del nodo.");
                let sel = self.mesh_sel.filter(|(id, _, _)| ids.contains(id)).map(|(_, c, r)| (c, r));
                // The nodes' colours as fields, while the grid fits the palette.
                if m.cols <= 6 {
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
                } else if let Some((c, r)) = sel.filter(|(c, r)| *c < m.cols && *r < m.rows) {
                    ui.horizontal(|ui| {
                        ui.label("Nodo elegido");
                        let k = r * m.cols + c;
                        let mut col = m.colors[k];
                        if color_button(ui, &mut col) {
                            m.colors[k] = col;
                        }
                    });
                }
            }
            Paint::Pattern(pf) => {
                let tiles = self.tab().map(|t| t.doc.library.patterns.clone()).unwrap_or_default();
                egui::Grid::new("pattern-grid").num_columns(2).spacing([8.0, 6.0]).show(ui, |ui| {
                    ui.label("Motivo");
                    let shown = pf.tile.as_ref().map(|t| t.name.clone()).unwrap_or_else(|| pf.kind.name().to_string());
                    crate::theme::combo("pattern-kind").selected_text(shown).show_ui(ui, |ui| {
                        for k in PatternKind::ALL {
                            if ui.selectable_label(pf.tile.is_none() && pf.kind == k, k.name()).clicked() {
                                pf.kind = k;
                                pf.tile = None;
                            }
                        }
                        if !tiles.is_empty() {
                            ui.separator();
                            ui.label(RichText::new("Patrones del documento").size(11.0).color(pal.muted));
                            for t in &tiles {
                                if ui.selectable_label(pf.tile.as_ref().is_some_and(|x| x.name == t.name), &t.name).clicked() {
                                    pf.tile = Some(t.clone());
                                }
                            }
                        }
                    });
                    ui.end_row();
                    ui.label("Colores");
                    ui.horizontal(|ui| {
                        crate::colorui::edit_or_none(ui, &mut pf.fg);
                        crate::colorui::edit_or_none(ui, &mut pf.bg);
                    });
                    ui.end_row();
                    ui.label("Tamaño");
                    crate::theme::num_field!(ui, &mut pf.scale, 1.0..=1000.0, ui.add(crate::units::Num::new(&mut pf.scale).range(1.0..=1000.0).suffix(" pt")));
                    ui.end_row();
                    ui.label("Ángulo");
                    crate::theme::num_field!(ui, &mut pf.angle, -360.0..=360.0, ui.add(crate::units::Num::new(&mut pf.angle).range(-360.0..=360.0).suffix("°")));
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
                        crate::colorui::edit_or_none(ui, &mut tf.a);
                        crate::colorui::edit_or_none(ui, &mut tf.b);
                    });
                    ui.end_row();
                    ui.label("Grano");
                    crate::theme::num_field!(ui, &mut tf.scale, 2.0..=2000.0, ui.add(crate::units::Num::new(&mut tf.scale).range(2.0..=2000.0).suffix(" pt")));
                    ui.end_row();
                    ui.label("Variante");
                    crate::theme::num_field!(ui, &mut tf.seed, 0..=9999, ui.add(crate::units::Num::new(&mut tf.seed).range(0..=9999)));
                    ui.end_row();
                });
            }
            Paint::Dots(d) => {
                egui::Grid::new("dots-grid").num_columns(2).spacing([8.0, 6.0]).show(ui, |ui| {
                    ui.label("Forma");
                    crate::theme::combo("dots-shape").selected_text(d.shape.name()).show_ui(ui, |ui| {
                        for k in DotShape::ALL {
                            ui.selectable_value(&mut d.shape, k, k.name());
                        }
                    });
                    ui.end_row();
                    ui.label("Colores");
                    ui.horizontal(|ui| {
                        crate::colorui::edit_or_none(ui, &mut d.fg);
                        crate::colorui::edit_or_none(ui, &mut d.bg);
                    });
                    ui.end_row();
                    ui.label("Tamaño");
                    crate::theme::num_field!(ui, &mut d.size, 0.1..=500.0, ui.add(crate::units::Num::new(&mut d.size).range(0.1..=500.0).speed(0.1).suffix(" pt")));
                    ui.end_row();
                    ui.label("Separación");
                    crate::theme::num_field!(ui, &mut d.spacing, 0.5..=500.0, ui.add(crate::units::Num::new(&mut d.spacing).range(0.5..=500.0).speed(0.1).suffix(" pt")));
                    ui.end_row();
                    ui.label("Ángulo");
                    crate::theme::num_field!(ui, &mut d.angle, -360.0..=360.0, ui.add(crate::units::Num::new(&mut d.angle).range(-360.0..=360.0).suffix("°")));
                    ui.end_row();
                });
                crate::theme::checkbox(ui, &mut d.stagger, "Filas alternas (al tresbolillo)");
                let mut fade = d.fade * 100.0;
                if crate::theme::pslider(ui, "Semitono", &mut fade, 0.0..=100.0, " %", 0, false).tip("Los puntos se achican hasta desaparecer a lo largo del objeto, como una trama de imprenta").changed() {
                    d.fade = fade / 100.0;
                }
                if d.fade > 0.0 {
                    ui.horizontal(|ui| {
                        ui.label("Dirección");
                        crate::theme::num_field!(ui, &mut d.fade_angle, -360.0..=360.0, ui.add(crate::units::Num::new(&mut d.fade_angle).range(-360.0..=360.0).suffix("°")));
                    });
                }
            }
            Paint::Procedural(pf) => {
                egui::Grid::new("proc-grid").num_columns(2).spacing([8.0, 6.0]).show(ui, |ui| {
                    ui.label("Tipo");
                    crate::theme::combo("proc-kind").selected_text(pf.kind.name()).show_ui(ui, |ui| {
                        for k in ProcKind::ALL {
                            ui.selectable_value(&mut pf.kind, k, k.name());
                        }
                    });
                    ui.end_row();
                    ui.label("Escala");
                    crate::theme::num_field!(ui, &mut pf.scale, 2.0..=5000.0, ui.add(crate::units::Num::new(&mut pf.scale).range(2.0..=5000.0).speed(0.5).suffix(" pt")));
                    ui.end_row();
                    ui.label("Detalle");
                    crate::theme::num_field!(ui, &mut pf.detail, 1..=8, ui.add(crate::units::Num::new(&mut pf.detail).range(1..=8)));
                    ui.end_row();
                    ui.label("Ángulo");
                    crate::theme::num_field!(ui, &mut pf.angle, -360.0..=360.0, ui.add(crate::units::Num::new(&mut pf.angle).range(-360.0..=360.0).suffix("°")));
                    ui.end_row();
                    ui.label("Variante");
                    crate::theme::num_field!(ui, &mut pf.seed, 0..=99999, ui.add(crate::units::Num::new(&mut pf.seed).range(0..=99999)));
                    ui.end_row();
                });
                let mut c = pf.contrast * 100.0;
                if crate::theme::pslider(ui, "Contraste", &mut c, 0.0..=300.0, " %", 0, false).changed() {
                    pf.contrast = c / 100.0;
                }
                ui.label(RichText::new("Colores").size(11.0).color(pal.muted)).tip("Del más bajo al más alto del motivo");
                let mut del = None;
                let n = pf.colors.stops.len();
                for (i, s) in pf.colors.stops.iter_mut().enumerate() {
                    ui.horizontal(|ui| {
                        crate::colorui::edit_or_none(ui, &mut s.1);
                        let mut t = s.0 * 100.0;
                        let room = (ui.available_width() - 28.0).max(90.0);
                        if crate::theme::pslider_sized(ui, room, "Posición", &mut t, 0.0..=100.0, " %", 0, false).changed() {
                            s.0 = t / 100.0;
                        }
                        if n > 2 && crate::theme::icon_button(ui, &pal, "minus", 20.0, false, "Quitar el color").clicked() {
                            del = Some(i);
                        }
                    });
                }
                if let Some(i) = del {
                    pf.colors.stops.remove(i);
                    pf.colors.mids.clear();
                }
                if ui.button("+ Color").clicked() {
                    let c = pf.colors.color_at(0.5);
                    pf.colors.stops.push((0.5, c));
                    pf.colors.mids.clear();
                }
                pf.colors.stops.sort_by(|a, b| a.0.total_cmp(&b.0));
            }
            other => {
                if let Some(g) = other.gradient_mut() {
                    let mut del = None;
                    let n = g.stops.len();
                    for (i, s) in g.stops.iter_mut().enumerate() {
                        ui.horizontal(|ui| {
                            crate::colorui::edit_or_none(ui, &mut s.1);
                            let mut t = s.0 * 100.0;
                            let room = (ui.available_width() - 28.0).max(90.0);
                            if crate::theme::pslider_sized(ui, room, "Posición", &mut t, 0.0..=100.0, " %", 0, false).changed() {
                                s.0 = t / 100.0;
                            }
                            if n > 2 && crate::theme::icon_button(ui, &pal, "minus", 20.0, false, "Quitar el color").clicked() {
                                del = Some(i);
                            }
                        });
                    }
                    if let Some(i) = del {
                        g.stops.remove(i);
                        g.mids.clear();
                    }
                    ui.horizontal(|ui| {
                        if ui.button("+ Color").clicked() {
                            let c = g.color_at(0.5);
                            g.stops.push((0.5, c));
                            g.mids.clear();
                        }
                        if ui.button("Invertir").clicked() {
                            for s in &mut g.stops {
                                s.0 = 1.0 - s.0;
                            }
                        }
                    });
                    g.stops.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
                    crate::theme::note(ui, "Con Relleno interactivo, arrastra sobre el objeto para colocar el degradado.");
                }
            }
        }
        p
    }

    pub(crate) fn current_stroke(&self) -> (Vec<u64>, StrokeStyle) {
        if let Some((id, _, Appearance::Stroke(s))) = self.look_target(false) {
            return (vec![id], s);
        }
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
        // Stroke lengths show in the document's stroke unit.
        let unit = self.tab().map(|t| t.doc.units.stroke).unwrap_or(crate::model::Unit::Pt);
        crate::units::scope(unit, || self.panel_outline_body(ui))
    }

    fn panel_outline_body(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal;
        let (ids, st0) = self.current_stroke();
        let mut st = st0.clone();
        // The document's own line styles, width profiles and brushes, and what is added to or
        // taken from them here.
        let lib = self.tab().map(|t| t.doc.library.clone()).unwrap_or_default();
        let mut lib_op: Option<LibOp> = None;
        let mut dashes = builtin_dashes();
        let own_dashes = dashes.len();
        dashes.extend(lib.dashes.iter().cloned());
        egui::Grid::new("outline-grid").num_columns(2).min_col_width(64.0).spacing([8.0, 6.0]).show(ui, |ui| {
            ui.label("Color");
            ui.horizontal(|ui| {
                let mut on = !st.paint.is_none();
                if crate::theme::checkbox(ui, &mut on, "").changed() {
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
            crate::theme::num_field!(ui, &mut st.width, 0.0..=500.0, ui.add(crate::units::Num::new(&mut st.width).range(0.0..=500.0).speed(0.1).max_decimals(2).suffix(" pt")));
            ui.end_row();
            ui.label("Estilo");
            // Each style with a picture of it; the document's own ones can be taken away.
            let cur = dashes.iter().find(|d| d.dash == st.dash).map(|d| d.name.clone()).unwrap_or_else(|| "Personalizado".into());
            crate::theme::combo("outline-dash").selected_text(cur).show_ui(ui, |ui| {
                for (i, d) in dashes.iter().enumerate() {
                    ui.horizontal(|ui| {
                        let pic = crate::widths::dash_preview(ui, &pal, &d.dash, Vec2::new(56.0, 16.0));
                        if ui.selectable_label(st.dash == d.dash, &d.name).clicked() || pic.clicked() {
                            st.dash = d.dash.clone();
                            if d.dash.iter().step_by(2).any(|x| *x < 0.05) {
                                st.cap = Cap::Round;
                            }
                        }
                        if i >= own_dashes && ui.small_button("×").tip("Quitar este estilo del documento").clicked() {
                            lib_op = Some(LibOp::RemoveDash(i - own_dashes));
                        }
                    });
                }
            });
            ui.end_row();
            // The line drawn as a pattern (waves, zigzag, saw, diamonds, bars), with pictures.
            ui.label("Dibujo");
            // «Borde rugoso» goes right after «Línea»: a line with a dry-brush edge.
            let rough = st.rough > 0.0 && st.pattern == LinePattern::None;
            let shown = if rough { "Borde rugoso" } else { st.pattern.name() };
            crate::theme::combo("outline-pattern").selected_text(shown).show_ui(ui, |ui| {
                for k in LinePattern::ALL {
                    ui.horizontal(|ui| {
                        let pic = crate::widths::pattern_preview(ui, &pal, k, Vec2::new(56.0, 16.0));
                        if ui.selectable_label(st.pattern == k && !(k == LinePattern::None && rough), k.name()).clicked() || pic.clicked() {
                            st.pattern = k;
                            st.rough = 0.0;
                        }
                    });
                    if k == LinePattern::None {
                        ui.horizontal(|ui| {
                            let pic = crate::widths::pattern_preview(ui, &pal, LinePattern::None, Vec2::new(56.0, 16.0));
                            if ui.selectable_label(rough, "Borde rugoso").tip("Un borde de pincel seco, tiza o carboncillo").clicked() || pic.clicked() {
                                st.pattern = LinePattern::None;
                                if st.rough <= 0.0 {
                                    st.rough = 0.5;
                                }
                            }
                        });
                    }
                }
            });
            ui.end_row();
            if rough {
                ui.label("Rugosidad");
                let mut r = st.rough * 100.0;
                if crate::theme::num_field!(ui, &mut r, 1.0..=100.0, ui.add(crate::units::Num::new(&mut r).range(1.0..=100.0).speed(1.0).max_decimals(0).suffix(" %"))).changed() {
                    st.rough = r / 100.0;
                }
                ui.end_row();
            }
            // How high the drawing swings across the line.
            if st.pattern != LinePattern::None {
                ui.label("Altura");
                let mut hp = if st.pattern_height > 0.0 { st.pattern_height * 100.0 } else { 100.0 };
                if crate::theme::num_field!(ui, &mut hp, 10.0..=500.0, ui.add(crate::units::Num::new(&mut hp).range(10.0..=500.0).speed(1.0).max_decimals(0).suffix(" %"))).tip("Lo alto que suben y bajan las ondas, el zigzag, la sierra, los diamantes o las barras").changed() {
                    st.pattern_height = (hp / 100.0).clamp(0.1, 5.0);
                }
                ui.end_row();
            }
            // How far apart the dashes, dots or pattern repeats are.
            if st.dash.len() >= 2 || st.pattern != LinePattern::None {
                ui.label("Espaciado");
                let mut pc = st.spacing * 100.0;
                if crate::theme::num_field!(ui, &mut pc, 10.0..=1000.0, ui.add(crate::units::Num::new(&mut pc).range(10.0..=1000.0).speed(1.0).max_decimals(0).suffix(" %"))).tip("La distancia entre puntos, guiones, ondas, diamantes o barras").changed() {
                    st.spacing = (pc / 100.0).clamp(0.1, 10.0);
                }
                ui.end_row();
            }
        });
        // Right under the style: its dashes, edited (CorelDRAW's line style editor, Illustrator's
        // dashed line) — only for a dashed style.
        let dashed = st.dash.len() >= 2;
        ui.add_enabled_ui(dashed, |ui| {
            // Dashes: up to three dash-and-gap pairs, in line widths, and the pattern added to the
            // document's styles (CorelDRAW's line style editor, Illustrator's dashed line).
            if crate::theme::fold_header(ui, &pal, "dash-edit", "Editar los guiones", false) && dashed {
                dash_pairs(ui, "dash-pairs", &mut st.dash);
                let w = ui.available_width();
                crate::widths::dash_preview(ui, &pal, &st.dash, Vec2::new(w, 14.0));
                crate::theme::note(ui, "En grosores de línea: «Guion 0» dibuja un punto redondo.");
                if !st.dash.is_empty() {
                    if let Some(name) = name_popup(ui, "dash-save", "Añadir a los estilos del documento…", "Mi estilo") {
                        lib_op = Some(LibOp::AddDash(NamedDash { name, dash: st.dash.clone() }));
                    }
                }
            }
        });
        if !dashed {
            crate::theme::note(ui, "Elige un estilo de guiones para editarlo.");
        }
        egui::Grid::new("outline-grid-2").num_columns(2).min_col_width(64.0).spacing([8.0, 6.0]).show(ui, |ui| {
            ui.label("Esquinas");
            crate::theme::segmented(ui, &pal, &mut st.join, &[(Join::Miter, "Inglete"), (Join::Round, "Redonda"), (Join::Bevel, "Bisel")], 180.0);
            ui.end_row();
            ui.label("Extremos");
            crate::theme::segmented(ui, &pal, &mut st.cap, &[(Cap::Butt, "Planos"), (Cap::Round, "Redondos"), (Cap::Square, "Cuadrados")], 180.0);
            ui.end_row();
            ui.label("Posición");
            crate::theme::segmented(ui, &pal, &mut st.align, &[(StrokeAlign::Inside, "Dentro"), (StrokeAlign::Center, "Centro"), (StrokeAlign::Outside, "Fuera")], 180.0);
            ui.end_row();
        });
        // Several lines side by side (InDesign's striped strokes): up to three more, each with its
        // colour, width, dashes and gap to the next; all together inside, on or outside.
        if crate::theme::fold_header(ui, &pal, "stroke-lines", "Varias líneas", !st.lines.is_empty()) {
            let dash_name = |d: &Vec<f64>| dashes.iter().find(|x| x.dash == *d).map(|x| x.name.clone()).unwrap_or_else(|| "Personalizado".into());
            crate::theme::note(ui, "La primera línea es la del trazado (color, grosor y estilo de arriba).");
            if !st.lines.is_empty() {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Línea 1 · separación").size(12.0));
                    crate::theme::num_field!(ui, &mut st.line_gap, 0.0..=200.0, ui.add(crate::units::Num::new(&mut st.line_gap).range(0.0..=200.0).speed(0.1).max_decimals(2).suffix(" pt")));
                });
            }
            let mut remove: Option<usize> = None;
            // Lines swapped in the order (0 is the stroke's own, 1.. the added ones).
            let mut swap: Option<(usize, usize)> = None;
            let n = st.lines.len();
            for (i, l) in st.lines.iter_mut().enumerate() {
                egui::Frame::new().fill(pal.field).corner_radius(8).inner_margin(egui::Margin::same(6)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(format!("Línea {}", i + 2)).font(crate::theme::semibold(11.5)));
                        color_button(ui, &mut l.color);
                        crate::theme::num_field!(ui, &mut l.width, 0.0..=200.0, ui.add(crate::units::Num::new(&mut l.width).range(0.0..=200.0).speed(0.1).max_decimals(2).suffix(" pt")));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button("×").tip("Quitar esta línea").clicked() {
                                remove = Some(i);
                            }
                            // The order of the lines, from the outer edge in.
                            if i + 1 < n && ui.small_button("↓").tip("Bajar esta línea (más hacia dentro)").clicked() {
                                swap = Some((i + 1, i + 2));
                            }
                            if ui.small_button("↑").tip("Subir esta línea (más hacia fuera)").clicked() {
                                swap = Some((i, i + 1));
                            }
                        });
                    });
                    ui.horizontal(|ui| {
                        crate::theme::combo(("stroke-line-dash", i)).width((ui.available_width() * 0.55).max(90.0)).selected_text(dash_name(&l.dash)).show_ui(ui, |ui| {
                            for d in dashes.iter() {
                                ui.horizontal(|ui| {
                                    let pic = crate::widths::dash_preview(ui, &pal, &d.dash, Vec2::new(48.0, 14.0));
                                    if ui.selectable_label(l.dash == d.dash, &d.name).clicked() || pic.clicked() {
                                        l.dash = d.dash.clone();
                                    }
                                });
                            }
                        });
                        if i + 1 < n {
                            crate::theme::num_field!(ui, &mut l.gap, 0.0..=200.0, ui.add(crate::units::Num::new(&mut l.gap).range(0.0..=200.0).speed(0.1).max_decimals(2).prefix("sep. ").suffix(" pt")));
                        }
                    });
                    // Its own dashes, edited apart from the other lines'.
                    if l.dash.len() >= 2 && crate::theme::fold_header(ui, &pal, &format!("line-dash-edit-{i}"), "Editar los guiones", false) {
                        dash_pairs(ui, &format!("line-dash-pairs-{i}"), &mut l.dash);
                        let w = ui.available_width();
                        crate::widths::dash_preview(ui, &pal, &l.dash, Vec2::new(w, 12.0));
                    }
                });
            }
            if let Some(i) = remove {
                st.lines.remove(i);
            } else if let Some((a, b)) = swap {
                if a == 0 {
                    // The stroke's own line and the first added one change places.
                    if let Some(l) = st.lines.get_mut(b - 1) {
                        let own = (st.paint.main_color().unwrap_or(Rgba::BLACK), st.width, st.dash.clone());
                        st.paint = Paint::Solid(l.color);
                        st.width = l.width;
                        st.dash = std::mem::take(&mut l.dash);
                        l.color = own.0;
                        l.width = own.1;
                        l.dash = own.2;
                    }
                } else if b - 1 < st.lines.len() {
                    st.lines.swap(a - 1, b - 1);
                }
            }
            ui.add_enabled_ui(st.lines.len() < StrokeStyle::MAX_LINES, |ui| {
                if ui.button("+ Añadir línea").tip("Hasta tres líneas más, hacia dentro del objeto (sin pinceles, grosor variable ni plumilla)").clicked() {
                    let c = st.paint.main_color().unwrap_or(Rgba::hex(0x1D1D1F));
                    st.lines.push(StrokeLine { color: c, width: st.width.max(0.5), dash: vec![], gap: 2.0 });
                    st.nib = None;
                    st.widths = vec![];
                    st.profile = None;
                }
            });
            if !st.lines.is_empty() {
                // The lines as they will sit, side by side.
                let w = ui.available_width();
                let (r, _) = ui.allocate_exact_size(Vec2::new(w, 34.0), egui::Sense::hover());
                ui.painter().rect_filled(r, 6.0, pal.field);
                let total = st.band_width().max(1e-6);
                let k = ((r.height() - 8.0) as f64 / total).min(6.0);
                let mut y = r.center().y as f64 - total * k / 2.0;
                for (paint, lw, dash, gap) in st.all_lines() {
                    let h = (lw * k).max(1.0) as f32;
                    let c = paint.main_color().unwrap_or(Rgba::CLEAR);
                    let [cr, cg, cb, ca] = c.to_u8();
                    let col = egui::Color32::from_rgba_unmultiplied(cr, cg, cb, ca);
                    if dash.len() >= 2 {
                        let mut x = r.left() + 8.0;
                        let mut j = 0;
                        while x < r.right() - 8.0 {
                            let seg = (dash[j % dash.len()] * lw * k).max(1.0) as f32;
                            if j % 2 == 0 {
                                ui.painter().rect_filled(egui::Rect::from_min_size(egui::pos2(x, y as f32), Vec2::new(seg.min(r.right() - 8.0 - x), h)), 0.0, col);
                            }
                            x += seg;
                            j += 1;
                        }
                    } else {
                        ui.painter().rect_filled(egui::Rect::from_min_max(egui::pos2(r.left() + 8.0, y as f32), egui::pos2(r.right() - 8.0, y as f32 + h)), 0.0, col);
                    }
                    y += (lw + gap) * k;
                }
            }
        }
        ui.add_space(4.0);
        // Arrowheads and node markers (with their editor), the rough edge and the motifs.
        let ask = self.stroke_more(ui, &mut st, &lib);
        ui.add_space(4.0);
        // Several lines take neither a pen (calligraphy) nor a variable width.
        let several = !st.lines.is_empty();
        ui.add_enabled_ui(!several, |ui| {
            // Brushes and variable width in one list (each with its picture): how the line
            // swells, its pen, ends, corners and dashes; the document can keep its own.
            crate::theme::section_title(ui, &pal, "Pinceles");
            let mut brushes = builtin_brushes();
            let own_brushes = brushes.len();
            brushes.extend(lib.brushes.iter().cloned());
            let mut profiles = builtin_profiles();
            let own_profiles = profiles.len();
            profiles.extend(lib.profiles.iter().cloned());
            let pts_now = st.width_points();
            let shown = if let Some(b) = brushes.iter().find(|b| b.apply(&st) == st && (!b.widths.is_empty() || !b.dash.is_empty() || b.nib.is_some())) {
                b.name.clone()
            } else if st.nib.is_some() {
                "Caligrafía (Plumilla)".into()
            } else if let Some(b) = brushes.iter().find(|b| b.apply(&st) == st && (!b.widths.is_empty() || !b.dash.is_empty())) {
                b.name.clone()
            } else if let Some(p) = pts_now.as_ref().and_then(|pts| profiles.iter().find(|p| p.widths == *pts)) {
                format!("Grosor variable · {}", p.name)
            } else if pts_now.is_some() {
                "Grosor variable · personalizado".into()
            } else {
                "Uniforme".into()
            };
            crate::theme::combo("line-brush").width(ui.available_width()).height(420.0).selected_text(shown).show_ui(ui, |ui| {
                if ui.selectable_label(pts_now.is_none() && st.nib.is_none(), "Uniforme").tip("El mismo grosor de principio a fin").clicked() {
                    st.widths = vec![];
                    st.profile = None;
                    st.nib = None;
                }
                if ui.selectable_label(st.nib.is_some(), "Caligrafía (Plumilla)").tip("El grosor cambia con la dirección del trazo, como una plumilla").clicked() && st.nib.is_none() {
                    st.nib = Some(Nib { angle: 40.0, thin: 0.2 });
                    st.widths = vec![];
                    st.profile = None;
                }
                ui.separator();
                for (i, b) in brushes.iter().enumerate() {
                    ui.horizontal(|ui| {
                        let pic = if !b.dash.is_empty() {
                            crate::widths::dash_preview(ui, &pal, &b.dash, Vec2::new(70.0, 20.0))
                        } else {
                            let pts = if b.widths.is_empty() { vec![WidthPoint::new(0.0, 1.0), WidthPoint::new(1.0, 1.0)] } else { b.widths.clone() };
                            crate::widths::profile_preview(ui, &pal, &pts, Vec2::new(70.0, 20.0))
                        };
                        let on = b.apply(&st) == st;
                        if ui.selectable_label(on, &b.name).clicked() || pic.clicked() {
                            st = b.apply(&st);
                        }
                        if i >= own_brushes && ui.small_button("×").tip("Quitar este pincel del documento").clicked() {
                            lib_op = Some(LibOp::RemoveBrush(i - own_brushes));
                        }
                    });
                }
                ui.separator();
                for (i, p) in profiles.iter().enumerate() {
                    ui.horizontal(|ui| {
                        let pic = crate::widths::profile_preview(ui, &pal, &p.widths, Vec2::new(70.0, 20.0));
                        let on = pts_now.as_ref() == Some(&p.widths);
                        if ui.selectable_label(on, format!("Grosor variable · {}", p.name)).clicked() || pic.clicked() {
                            st.widths = p.widths.clone();
                            st.profile = None;
                            st.nib = None;
                        }
                        if i >= own_profiles && ui.small_button("×").tip("Quitar este perfil del documento").clicked() {
                            lib_op = Some(LibOp::RemoveProfile(i - own_profiles));
                        }
                    });
                }
            });
            // The calligraphy pen: its angle and how thin it is (also on the Lienzo, beside the
            // object: the round handle turns it, the square one stretches it).
            if let Some(nb) = &mut st.nib {
                ui.horizontal(|ui| {
                    crate::icons::paint(ui, "rotate-cw", egui::Rect::from_min_size(ui.cursor().min + Vec2::new(0.0, 2.0), Vec2::splat(16.0)), pal.muted);
                    ui.add_space(20.0);
                    crate::theme::num_field!(ui, &mut nb.angle, -180.0..=180.0, ui.add(crate::units::Num::new(&mut nb.angle).range(-180.0..=180.0).suffix("°"))).tip("Ángulo de la plumilla (en el Lienzo, el tirador redondo la gira; ⇧ de 15° en 15°)");
                    ui.add_space(6.0);
                    crate::icons::paint(ui, "pen-line", egui::Rect::from_min_size(ui.cursor().min + Vec2::new(0.0, 2.0), Vec2::splat(16.0)), pal.muted);
                    ui.add_space(20.0);
                    let mut t = nb.thin * 100.0;
                    if crate::theme::num_field!(ui, &mut t, 2.0..=100.0, ui.add(crate::units::Num::new(&mut t).range(2.0..=100.0).suffix(" %"))).tip("Estiramiento: lo delgada que es la plumilla (en el Lienzo, el tirador cuadrado)").changed() {
                        nb.thin = t / 100.0;
                    }
                });
            }
            // A variable width: its points along the line (Illustrator's width tool, CorelDRAW's
            // variable outline), edited here and on the Lienzo.
            if let Some(mut pts) = st.width_points() {
                let sel_key = egui::Id::new("width-point-sel");
                let mut sel: Option<usize> = ui.data(|d| d.get_temp::<Option<usize>>(sel_key)).flatten();
                let mut edited = crate::widths::width_editor(ui, &pal, egui::Id::new("width-editor"), &mut pts, &mut sel);
                if let Some(i) = sel.filter(|i| *i < pts.len()) {
                    ui.horizontal(|ui| {
                        let mut t = pts[i].t * 100.0;
                        let mut w = pts[i].w * 100.0;
                        ui.label("Punto");
                        if crate::theme::num_field!(ui, &mut t, 0.0..=100.0, ui.add(crate::units::Num::new(&mut t).range(0.0..=100.0).speed(0.2).max_decimals(1).prefix("en ").suffix(" %"))).changed() {
                            pts[i].t = t / 100.0;
                            edited = true;
                        }
                        if crate::theme::num_field!(ui, &mut w, 0.0..=crate::widths::MAX_W * 100.0, ui.add(crate::units::Num::new(&mut w).range(0.0..=crate::widths::MAX_W * 100.0).speed(0.5).max_decimals(0).prefix("grosor ").suffix(" %"))).changed() {
                            pts[i].w = w / 100.0;
                            edited = true;
                        }
                    });
                }
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Añadir punto").tip("En el tramo más largo sin puntos (también con un clic en la franja)").clicked() {
                        let gap = pts.windows(2).enumerate().max_by(|a, b| (a.1[1].t - a.1[0].t).total_cmp(&(b.1[1].t - b.1[0].t))).map(|(i, w)| (i, (w[0].t + w[1].t) / 2.0));
                        if let Some((i, t)) = gap {
                            pts.insert(i + 1, WidthPoint::new(t, width_at(&pts, t)));
                            sel = Some(i + 1);
                            edited = true;
                        }
                    }
                    if ui.add_enabled(sel.is_some() && pts.len() > 2, egui::Button::new("Quitar punto")).tip("El punto elegido (también con doble clic)").clicked() {
                        if let Some(i) = sel.filter(|i| *i < pts.len()) {
                            pts.remove(i);
                            sel = None;
                            edited = true;
                        }
                    }
                    if ui.button("Invertir").tip("El principio de la línea pasa al final").clicked() {
                        for q in pts.iter_mut() {
                            q.t = 1.0 - q.t;
                        }
                        pts.sort_by(|a, b| a.t.total_cmp(&b.t));
                        edited = true;
                    }
                });
                if edited {
                    st.widths = pts.clone();
                    st.profile = None;
                }
                ui.data_mut(|d| d.insert_temp(sel_key, sel));
                if let Some(name) = name_popup(ui, "profile-save", "Guardar el perfil en el documento…", "Mi perfil") {
                    lib_op = Some(LibOp::AddProfile(NamedProfile { name, widths: st.width_points().unwrap_or_default() }));
                }
            }
            if let Some(name) = name_popup(ui, "brush-save", "Guardar esta línea como pincel…", "Mi pincel") {
                lib_op = Some(LibOp::AddBrush(BrushPreset::from_stroke(&name, &st)));
            }
        });
        if several {
            crate::theme::note(ui, "Con varias líneas no se aplican pinceles, grosor variable ni plumilla.");
        }
        if let Some(op) = lib_op {
            let label = match &op {
                LibOp::AddDash(_) | LibOp::AddProfile(_) | LibOp::AddBrush(_) => "Añadir a la biblioteca del documento",
                _ => "Quitar de la biblioteca del documento",
            };
            self.edit(label, |t| {
                let l = &mut t.doc.library;
                match op.clone() {
                    LibOp::AddDash(d) => l.dashes.push(d),
                    LibOp::AddProfile(p) => l.profiles.push(p),
                    LibOp::AddBrush(b) => l.brushes.push(b),
                    LibOp::RemoveDash(i) if i < l.dashes.len() => drop(l.dashes.remove(i)),
                    LibOp::RemoveProfile(i) if i < l.profiles.len() => drop(l.profiles.remove(i)),
                    LibOp::RemoveBrush(i) if i < l.brushes.len() => drop(l.brushes.remove(i)),
                    _ => {}
                }
            });
        }
        // The arrowhead editor, or a motif made from the selection (asked for above).
        match ask {
            Some(crate::strokeui::StrokeAsk::EditArrow(place)) => self.open_arrow_editor(place),
            Some(crate::strokeui::StrokeAsk::MotifFromSelection) => {
                let now = ui.ctx().input(|i| i.time);
                self.motif_from_selection(now);
            }
            Some(crate::strokeui::StrokeAsk::ArrowFromSelection) => {
                let now = ui.ctx().input(|i| i.time);
                self.arrow_from_selection(now);
            }
            None => {}
        }
        if st != st0 {
            if let Some((id, k, _)) = self.look_target(false) {
                self.live_edit("Trazado", |t| {
                    if let Some(a) = t.doc.get_mut(id).and_then(|n| n.appearance.get_mut(k)) {
                        *a = Appearance::Stroke(st.clone());
                    }
                });
                return;
            }
            self.stroke = st.clone();
            if !ids.is_empty() {
                self.live_edit("Trazado", |t| {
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
        self.vfx_parts(ui, true, true);
    }

    /// The effects of the chosen object: its extrusion (`extrude`) and the others (`others`:
    /// transparency, shadow, and its deformation).
    pub(crate) fn vfx_parts(&mut self, ui: &mut egui::Ui, extrude: bool, others: bool) {
        let pal = self.pal;
        let Some(n0) = self.tab().and_then(|t| t.first_selected().cloned()) else {
            ui.label(RichText::new("Sin selección").color(pal.muted)).tip("Elige un objeto para darle transparencia, sombra, extrusión, envoltura o perspectiva.");
            return;
        };
        let mut n = n0.clone();
        // The draggable effects, and the effects turned on last first (kept in place while the
        // pointer is down, so no control moves under it).
        if others {
        ui.horizontal(|ui| {
            let (r, resp) = ui.allocate_exact_size(Vec2::new(26.0, 20.0), egui::Sense::drag());
            ui.painter().rect_filled(r, 5.0, pal.accent_soft);
            crate::icons::paint(ui, "sparkles", egui::Rect::from_center_size(r.center(), Vec2::splat(14.0)), pal.accent);
            crate::dropstyle::source(&resp, crate::dropstyle::StyleDrop::Effects(Box::new((n.effects.clone(), n.vfx.fade.clone(), n.vfx.extrude.clone()))));
            resp.tip("Arrastra los efectos a otro objeto");
        });
        }
        let key = ui.id().with(("vfx-order", n.id));
        let down = ui.input(|i| i.pointer.any_down());
        let kept: Option<Vec<u8>> = if down { ui.data(|d| d.get_temp(key)) } else { None };
        let keys = kept.unwrap_or_else(|| n.effects.listed(&[10, 0, 11, 12], n.opacity, &n.vfx));
        ui.data_mut(|d| d.insert_temp(key, keys.clone()));
        let keys: Vec<u8> = keys.into_iter().filter(|k| if *k == 11 { extrude } else { others }).collect();
        for k in keys {
            match k {
                10 => {
                crate::theme::section_title(ui, &pal, "Transparencia");
                ui.horizontal(|ui| {
                    ui.label("Opacidad");
                    let mut o = n.opacity * 100.0;
                    if crate::theme::num_field!(ui, &mut o, 0.0..=100.0, ui.add(crate::units::Num::new(&mut o).range(0.0..=100.0).suffix(" %"))).changed() {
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
                            if crate::theme::num_field!(ui, &mut t, 0.0..=100.0, ui.add(crate::units::Num::new(&mut t).range(0.0..=100.0).suffix(" %"))).changed() {
                                *val = t / 100.0;
                            }
                        }
                    });
                }
                }
                0 => {
                crate::theme::section_title(ui, &pal, "Sombra");
                ui.horizontal(|ui| {
                    let s = &mut n.effects.drop_shadow;
                    crate::theme::checkbox(ui, &mut s.on, "");
                    color_button(ui, &mut s.color);
                    crate::theme::num_field!(ui, &mut s.blur, 0.0..=200.0, ui.add(crate::units::Num::new(&mut s.blur).range(0.0..=200.0).prefix("Desenf. ").suffix(" pt")));
                });
                ui.horizontal(|ui| {
                    let s = &mut n.effects.drop_shadow;
                    crate::theme::num_field!(ui, &mut s.dx, -500.0..=500.0, ui.add(crate::units::Num::new(&mut s.dx).range(-500.0..=500.0).prefix("X ").suffix(" pt")));
                    crate::theme::num_field!(ui, &mut s.dy, -500.0..=500.0, ui.add(crate::units::Num::new(&mut s.dy).range(-500.0..=500.0).prefix("Y ").suffix(" pt")));
                    let mut o = s.opacity * 100.0;
                    if crate::theme::num_field!(ui, &mut o, 0.0..=100.0, ui.add(crate::units::Num::new(&mut o).range(0.0..=100.0).suffix(" %"))).changed() {
                        s.opacity = o / 100.0;
                    }
                });
                }
                11 => {
                if others {
                    crate::theme::section_title(ui, &pal, "Extrusión");
                }
                crate::vfx::extrude_options(ui, &pal, &mut n.vfx.extrude);
                }
                _ => {
                crate::theme::section_title(ui, &pal, "Deformación");
                crate::vfx::deform_options(ui, &pal, &mut n.vfx);
                }
            }
        }
        if n != n0 {
            let (before, op0, vfx0) = (n0.effects.clone(), n0.opacity, n0.vfx.clone());
            let (op, vfx) = (n.opacity, n.vfx.clone());
            n.effects.note_changes((&before, op0, &vfx0), (op, &vfx));
        }
        if n != n0 {
            let id = n.id;
            self.live_edit("Efectos", |t| crate::tools::replace_node(&mut t.doc, id, n));
        }
    }

    /// A live shape's own settings in the Node tool, Affinity's way: a rectangle's corners (all
    /// together or each one, the chosen ones marked), a polygon's or star's sides, how sharp its
    /// points are, how round its corners and how far its inner points turn.
    fn live_shape_options(&mut self, ui: &mut egui::Ui, id: u64, geom: Geom) {
        use crate::theme::pslider;
        let pal = self.pal;
        let mut g = geom.clone();
        match &mut g {
            Geom::Rect { r, rc, ck, .. } => {
                let radii = geom.rect_radii().unwrap_or([0.0; 4]);
                let mut each = rc.is_some();
                // The corner type: for every corner, or (each one, some chosen) for those.
                let kinds = ck.unwrap_or([CornerKind::Rounded; 4]);
                let chosen_k: Vec<usize> = self.corner_sel.iter().filter(|k| k.0 == id).map(|k| k.1).collect();
                let shown = if each && !chosen_k.is_empty() {
                    Some(kinds[chosen_k[0]]).filter(|k0| chosen_k.iter().all(|i| kinds[*i] == *k0))
                } else {
                    Some(kinds[0]).filter(|k0| kinds.iter().all(|x| x == k0))
                };
                let editor = crate::corneredit::corner_kind_title(ui, &pal);
                let offered = self.tab().map(|t| CornerKind::offered(&t.doc.library)).unwrap_or_else(|| CornerKind::ALL.to_vec());
                if let Some(k) = corner_picker(ui, &pal, shown, &offered) {
                    let mut nk = kinds;
                    if each && !chosen_k.is_empty() {
                        for i in &chosen_k {
                            nk[*i] = k;
                        }
                    } else {
                        nk = [k; 4];
                    }
                    *ck = if nk.iter().all(|x| *x == CornerKind::Rounded) { None } else { Some(nk) };
                }
                // An ornamental corner's shape (also dragged with its round handle on the Lienzo).
                let now = ck.unwrap_or([CornerKind::Rounded; 4]);
                let which: Vec<usize> = if each && !chosen_k.is_empty() { chosen_k.clone() } else { (0..4).collect() };
                if let Some(k) = which.first().map(|i| now[*i]).filter(|k| k.shape().is_some()) {
                    if let Some(v) = corner_shape_slider(ui, k) {
                        let mut nk = now;
                        for i in &which {
                            if nk[*i].same(k) {
                                nk[*i] = nk[*i].with_shape(v);
                            }
                        }
                        *ck = Some(nk);
                    }
                }
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Esquinas").font(crate::theme::semibold(12.0)));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if crate::theme::checkbox(ui, &mut each, RichText::new("Cada una").size(11.0).color(pal.muted)).changed() {
                            *rc = if each { Some(radii) } else { None };
                            *r = radii[0];
                        }
                    });
                });
                if let Some(c) = rc {
                    // The four corners where they are: top left and right, then bottom left and right.
                    let chosen: Vec<usize> = self.corner_sel.iter().filter(|k| k.0 == id).map(|k| k.1).collect();
                    egui::Grid::new("rect-corners").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                        for row in [[0usize, 1], [3, 2]] {
                            for i in row {
                                let name = ["Arriba izq.", "Arriba der.", "Abajo der.", "Abajo izq."][i];
                                let on = chosen.contains(&i);
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new(name).size(11.0).color(if on { pal.accent } else { pal.muted }));
                                    crate::theme::num_field!(ui, &mut c[i], 0.0..=10000.0, ui.add(crate::units::Num::new(&mut c[i]).range(0.0..=10000.0).speed(0.5).max_decimals(1).suffix(" pt")));
                                });
                            }
                            ui.end_row();
                        }
                    });
                } else {
                    pslider(ui, "Radio", r, 0.0..=200.0, " pt", 1, false);
                }
                crate::theme::note(ui, "Arrastra los rombos naranjas de las esquinas; ⇧ clic elige esquinas para cambiar solo esas, ⌥ arrastra solo una.");
                if editor {
                    self.open_corner_editor();
                }
            }
            Geom::Polygon { sides, star, inner, round, twist, .. } => {
                pslider(ui, if *star { "Puntas" } else { "Lados" }, sides, 3..=40, "", 0, false);
                if *star {
                    pslider(ui, "Radio interior (nitidez)", inner, 0.02..=1.5, "", 2, false);
                    let mut t = *twist * 100.0;
                    if pslider(ui, "Desplazamiento de los nodos", &mut t, -100.0..=100.0, " %", 0, false).changed() {
                        *twist = t / 100.0;
                    }
                }
                let mut rd = *round * 200.0;
                if pslider(ui, "Redondeo de las esquinas", &mut rd, 0.0..=100.0, " %", 0, false).changed() {
                    *round = rd / 200.0;
                }
                crate::theme::note(ui, "Arrastra los rombos naranjas: la punta exterior cambia el tamaño, la interior la nitidez y el giro, el del lado el redondeo.");
            }
            _ => {}
        }
        if g != geom {
            self.live_edit("Ajustar la forma", |t| {
                if let Some(Node { kind: Kind::Shape(s), .. }) = t.doc.get_mut(id) {
                    s.geom = g;
                }
            });
        }
        if ui.add_sized(Vec2::new(ui.available_width(), 24.0), egui::Button::new("Crear contornos para editar sus nodos")).clicked() {
            let ctx = ui.ctx().clone();
            self.action(crate::menus::Action::CreateOutlines, &ctx);
        }
    }

    /// Node editing: the node types and path operations, for the Node tool.
    fn node_options(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal;
        let Some(tab) = self.tab() else { return };
        // A rectangle, polygon or star: its own settings, as its handles on the canvas change them.
        let live = tab.selected().iter().find_map(|n| match &n.kind {
            Kind::Shape(s) if crate::tools::has_shape_handles(&s.geom) => Some((n.id, s.geom.clone())),
            _ => None,
        });
        if let Some((id, geom)) = live {
            self.live_shape_options(ui, id, geom);
            return;
        }
        let path_id = tab.selected().iter().find(|n| matches!(&n.kind, Kind::Shape(s) if matches!(s.geom, Geom::Path(_)))).map(|n| n.id);
        let Some(id) = path_id else {
            crate::theme::note(ui, "Elige una curva para editar sus nodos. Las formas y el texto pasan a curvas con «Crear contornos».");
            if ui.button("Crear contornos").clicked() {
                let ctx = ui.ctx().clone();
                self.action(crate::menus::Action::CreateOutlines, &ctx);
            }
            return;
        };
        let sel = self.node_sel.filter(|(nid, _, _)| *nid == id);
        let chosen = self.nodes_chosen(id);
        ui.label(RichText::new(match chosen.len() {
            0 => "Sin nodo elegido: los tipos se aplican a todos. ⇧ clic o un recuadro eligen varios.".to_string(),
            1 => "Nodo elegido (⇧ clic o un recuadro eligen más)".to_string(),
            n => format!("{n} nodos elegidos"),
        }).size(11.0).color(pal.muted));
        let mut op: Option<NodeOp> = None;
        ui.horizontal_wrapped(|ui| {
            for (o, name, tip) in NodeOp::ALL {
                let needs_node = matches!(o, NodeOp::ToLine | NodeOp::ToCurve | NodeOp::Add | NodeOp::Delete | NodeOp::Break | NodeOp::SetStart);
                if ui.add_enabled(!needs_node || sel.is_some(), egui::Button::new(name)).tip(tip).clicked() {
                    op = Some(o);
                }
            }
        });
        if let Some(o) = op {
            let many = chosen.len() > 1 && matches!(o, NodeOp::Cusp | NodeOp::Smooth | NodeOp::Symmetric | NodeOp::ToLine | NodeOp::ToCurve | NodeOp::Delete);
            if many {
                // The same change on every node chosen (from the last, so deleting keeps the
                // others where they are).
                let mut list = chosen.clone();
                list.sort();
                list.reverse();
                self.edit("Editar nodos", |t| {
                    if let Some(Node { kind: Kind::Shape(ShapeData { geom: Geom::Path(p), .. }), .. }) = t.doc.get_mut(id) {
                        for (s, i) in list {
                            node_op(p, s, Some(i), o);
                        }
                    }
                });
                if o == NodeOp::Delete {
                    self.node_sel = None;
                    self.node_more.clear();
                }
            } else {
                let (s, i) = sel.map(|(_, s, i)| (s, Some(i))).unwrap_or((0, None));
                let mut keep = None;
                self.edit("Editar nodos", |t| {
                    if let Some(Node { kind: Kind::Shape(ShapeData { geom: Geom::Path(p), .. }), .. }) = t.doc.get_mut(id) {
                        keep = node_op(p, s, i, o);
                    }
                });
                self.node_sel = keep.map(|k| (id, s, k));
                self.node_more.clear();
            }
        }
        // The chosen node's position.
        if let Some((_, s, i)) = sel {
            let node = self.tab().and_then(|t| t.doc.get(id)).and_then(|n| if let Kind::Shape(ShapeData { geom: Geom::Path(p), xf, .. }) = &n.kind { p.subs.get(s).and_then(|sp| sp.nodes.get(i)).map(|nd| (*nd, xf.a())) } else { None });
            if let Some((nd, xf)) = node {
                let pp = xf * kurbo::Point::new(nd.p[0], nd.p[1]);
                let (mut x, mut y) = (pp.x, pp.y);
                let ch = ui.horizontal(|ui| crate::theme::num_field!(ui, &mut x, ui.add(crate::units::Num::new(&mut x).prefix("X ").suffix(" pt"))).changed() | crate::theme::num_field!(ui, &mut y, ui.add(crate::units::Num::new(&mut y).prefix("Y ").suffix(" pt"))).changed()).inner;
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

    /// The page options: size, the rulers' zero point, guides, the colours of guides, margins and
    /// columns, and the grid (size, kind, stronger lines, colour), each in its card.
    fn page_options(&mut self, ui: &mut egui::Ui) {
        use crate::theme::section;
        let pal = self.pal;
        let ctx = ui.ctx().clone();
        let Some(tab) = self.tab() else { return };
        let page = tab.page;
        let Some(pg) = tab.pages().get(page).cloned() else { return };
        let (unit, dpi) = (tab.doc.unit, tab.doc.dpi);
        let k = unit.pts(dpi);
        let look0 = tab.doc.look;
        let n_pages = tab.pages().len();
        let masters_view = tab.masters_view;
        let master_names: Vec<String> = tab.doc.masters.iter().map(|m| m.name.clone()).collect();
        let users = if masters_view { tab.doc.master_users(page) } else { 0 };
        let has_sel = !tab.sel.is_empty();
        let mut act = None;
        let title = if masters_view { format!("Maestro «{}»", pg.name) } else if n_pages > 1 { format!("Lienzo {}", page + 1) } else { "Lienzo".to_string() };
        let follows = !masters_view && pg.master.is_some() && !pg.own_setup;
        section(ui, &pal, &title, None, |ui| {
            let (mut w, mut h) = (pg.w, pg.h);
            let changed = ui.horizontal(|ui| crate::dialogs_ui::unit_field(ui, &mut w, unit, dpi) | crate::dialogs_ui::unit_field(ui, &mut h, unit, dpi)).inner;
            if changed {
                self.live_edit("Tamaño de Lienzo", |t| {
                    if let Some(p) = t.pages_mut().get_mut(page) {
                        p.w = w.max(8.0);
                        p.h = h.max(8.0);
                        p.keep_own_setup();
                    }
                });
            }
            // The paper: its colour, or none (transparent).
            ui.horizontal(|ui| {
                let mut clear = pg.bg.is_none();
                let mut c = pg.bg.unwrap_or(Rgba::WHITE);
                let mut new_bg = None;
                if color_button(ui, &mut c) {
                    new_bg = Some(Some(c.with_a(1.0)));
                }
                ui.label("Papel");
                if crate::theme::checkbox(ui, &mut clear, "Transparente").changed() {
                    new_bg = Some(if clear { None } else { Some(Rgba::WHITE) });
                }
                if let Some(bg) = new_bg {
                    self.live_edit("Color del papel", |t| {
                        if let Some(p) = t.pages_mut().get_mut(page) {
                            p.bg = bg;
                            p.keep_own_setup();
                        }
                    });
                }
            });
            if follows {
                let name = pg.master.and_then(|m| master_names.get(m)).cloned().unwrap_or_default();
                crate::theme::note(ui, format!("El tamaño, los márgenes, las columnas y el papel vienen de «{name}»; si los cambias aquí, el Lienzo guarda los suyos."));
            }
            ui.horizontal_wrapped(|ui| {
                use crate::menus::Action as A;
                for (label, a) in [("Añadir", A::AddPage), ("Duplicar", A::DuplicatePage), ("Borrar", A::DeletePage), ("Girar 90°", A::RotateCanvas(90)), ("Encajar", A::FitPage)] {
                    if ui.button(label).clicked() {
                        act = Some(a);
                    }
                }
            });
            // Cutting the Lienzo down to what's on it: every object, or the chosen ones.
            ui.horizontal_wrapped(|ui| {
                use crate::menus::Action as A;
                ui.label(RichText::new("Recortar").size(12.0));
                if ui.button("A los objetos").tip("El Lienzo toma el tamaño de todos sus objetos").clicked() {
                    act = Some(A::CropToObjects);
                }
                if ui.add_enabled(has_sel, egui::Button::new("A la selección")).tip("El Lienzo toma el tamaño de los objetos elegidos").clicked() {
                    act = Some(A::CropToSelection);
                }
            });
        });
        // The master: which one the page uses, whether it takes all its setup, and making one.
        section(ui, &pal, "Lienzo maestro", None, |ui| {
            use crate::menus::Action as A;
            if masters_view {
                ui.label(RichText::new(match users {
                    0 => "Ningún Lienzo la usa todavía.".to_string(),
                    1 => "La usa 1 Lienzo.".to_string(),
                    n => format!("La usan {n} Lienzos."),
                }).color(pal.ink));
                crate::theme::note(ui, "Lo que cambies en él (tamaño, márgenes, columnas, papel, guías y objetos) pasa a todos los Lienzos que lo usan.");
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Aplicar a todos los Lienzos").clicked() {
                        act = Some(A::ApplyMasterAll(Some(page)));
                    }
                    if ui.button("Volver a los Lienzos").clicked() {
                        act = Some(A::MasterView);
                    }
                });
                return;
            }
            let current = pg.master.and_then(|m| master_names.get(m)).cloned().unwrap_or("Ninguno".into());
            ui.horizontal(|ui| {
                ui.label("Maestro");
                crate::theme::combo("page-master").width(ui.available_width()).selected_text(current).show_ui(ui, |ui| {
                    if ui.selectable_label(pg.master.is_none(), "Ninguno").clicked() {
                        act = Some(A::ApplyMaster(None));
                    }
                    for (i, m) in master_names.iter().enumerate() {
                        if ui.selectable_label(pg.master == Some(i), m).clicked() {
                            act = Some(A::ApplyMaster(Some(i)));
                        }
                    }
                });
            });
            let mut follow = !pg.own_setup;
            if ui.add_enabled(pg.master.is_some(), crate::theme::Check::new(&mut follow, "Toda la configuración")).tip("Tamaño, márgenes, columnas, medianil y papel; sus guías y objetos se ven siempre").changed() {
                act = Some(A::FollowMaster(follow));
            }
            ui.horizontal_wrapped(|ui| {
                if ui.add_enabled(pg.master.is_some(), egui::Button::new("Aplicar a todos los Lienzos")).clicked() {
                    act = Some(A::ApplyMasterAll(pg.master));
                }
                if ui.add_enabled(pg.master.is_some(), egui::Button::new("Editar el Lienzo Maestro")).clicked() {
                    act = Some(A::EditMaster);
                }
                if ui.button("Tomar como Lienzo Maestro").clicked() {
                    act = Some(A::MasterFromPage);
                }
            });
        });
        // The rulers' zero point of this page (also dragged out of the rulers' corner).
        section(ui, &pal, "Punto cero de las reglas", None, |ui| {
            let z = pg.zero();
            let (mut x, mut y) = (z.x / k, z.y / k);
            let changed = ui.horizontal(|ui| {
                ui.label("X");
                let a = crate::theme::num_field!(ui, &mut x, ui.add(crate::units::Num::new(&mut x).speed(0.5).max_decimals(2).suffix(format!(" {}", unit.short())))).changed();
                ui.label("Y");
                a | crate::theme::num_field!(ui, &mut y, ui.add(crate::units::Num::new(&mut y).speed(0.5).max_decimals(2).suffix(format!(" {}", unit.short())))).changed()
            });
            if changed.inner {
                self.live_edit("Punto cero", |t| {
                    if let Some(p) = t.pages_mut().get_mut(page) {
                        p.origin = Some((x * k, y * k));
                    }
                });
            }
            ui.horizontal_wrapped(|ui| {
                if ui.button("A la esquina").tip("Devuelve el punto cero a la esquina del Lienzo (doble clic en la esquina de las reglas)").clicked() {
                    self.edit("Restablecer el punto cero", |t| {
                        if let Some(p) = t.pages_mut().get_mut(page) {
                            p.origin = None;
                        }
                    });
                }
                if ui.add_enabled(n_pages > 1, egui::Button::new("En todos los Lienzos")).tip("Usa este punto cero en cada Lienzo").clicked() {
                    let o = pg.origin;
                    self.edit("Punto cero en todos los Lienzos", |t| {
                        for p in t.pages_mut().iter_mut() {
                            p.origin = o;
                        }
                    });
                }
            });
            crate::theme::note(ui, "Arrástralo desde la esquina de las reglas a cualquier sitio; se ajusta a objetos, guías, márgenes y sangrado.");
        });
        let mut look = look0;
        let color = |ui: &mut egui::Ui, label: &str, c: &mut [u8; 4]| {
            ui.horizontal(|ui| {
                let mut col = Rgba::from_u8(*c);
                if color_button(ui, &mut col) {
                    *c = col.to_u8();
                }
                // Beside the swatch, wrapping when the card is narrow.
                ui.add(egui::Label::new(label).wrap());
            });
        };
        section(ui, &pal, "Guías", None, |ui| {
            color(ui, "Color de las guías", &mut look.guide);
            crate::theme::checkbox(ui, &mut look.guides_all, "Guías a todos los Lienzos").tip(crate::keys::os("Las que crees, muevas o borres en un Lienzo lo hacen en todos (también con ⌥)"));
            ui.horizontal_wrapped(|ui| {
                if ui.add_enabled(!pg.guides.is_empty() && n_pages > 1, egui::Button::new("Copiar a todos los Lienzos")).clicked() {
                    let guides = pg.guides.clone();
                    self.edit("Copiar guías a todos los Lienzos", |t| {
                        for p in t.pages_mut().iter_mut() {
                            for g in &guides {
                                if !p.guides.iter().any(|h| h.same_line(g)) {
                                    p.guides.push(*g);
                                }
                            }
                        }
                    });
                }
                if ui.add_enabled(!pg.guides.is_empty(), egui::Button::new("Borrar las de este Lienzo")).clicked() {
                    self.edit("Borrar guías", |t| {
                        if let Some(p) = t.pages_mut().get_mut(page) {
                            p.guides.clear();
                        }
                    });
                }
                if ui.button("Borrar todas").clicked() {
                    self.edit("Borrar todas las guías", |t| {
                        for p in t.pages_mut().iter_mut() {
                            p.guides.clear();
                        }
                    });
                }
            });
            crate::theme::note(ui, "Arrástralas desde las reglas; con Mover se desplazan, y soltadas sobre una regla se borran.");
        });
        section(ui, &pal, "Márgenes y columnas", None, |ui| {
            let (mut m, mut cols, mut gut) = (pg.margins.map(|v| v / k), pg.columns, pg.gutter / k);
            let mut changed = false;
            let suffix = format!(" {}", unit.short());
            let facing = self.tab().map(|t| t.doc.facing).unwrap_or(false);
            let names = if facing { ["Superior", "Interior", "Inferior", "Exterior"] } else { ["Superior", "Izquierdo", "Inferior", "Derecho"] };
            let muted = pal.muted;
            ui.columns(2, |c| {
                for (i, name) in names.iter().enumerate() {
                    let ui = &mut c[i % 2];
                    ui.label(RichText::new(*name).size(11.0).color(muted));
                    changed |= crate::theme::num_field!(ui, &mut m[i], 0.0..=10000.0, ui.add(crate::units::Num::new(&mut m[i]).range(0.0..=10000.0).speed(0.5).max_decimals(2).suffix(suffix.clone()))).changed();
                }
                {
                    let ui = &mut c[0];
                    ui.label(RichText::new("Columnas").size(11.0).color(muted));
                    changed |= crate::theme::num_field!(ui, &mut cols, 1..=24, ui.add(crate::units::Num::new(&mut cols).range(1..=24))).changed();
                }
                {
                    let ui = &mut c[1];
                    ui.label(RichText::new("Medianil").size(11.0).color(muted));
                    changed |= crate::theme::num_field!(ui, &mut gut, 0.0..=10000.0, ui.add(crate::units::Num::new(&mut gut).range(0.0..=10000.0).speed(0.2).max_decimals(2).suffix(suffix.clone()))).changed();
                }
            });
            if changed {
                self.live_edit("Márgenes y columnas", |t| {
                    if let Some(p) = t.pages_mut().get_mut(page) {
                        p.margins = m.map(|v| v * k);
                        p.columns = cols.max(1);
                        p.gutter = gut * k;
                        p.keep_own_setup();
                    }
                });
            }
            color(ui, "Color de los márgenes", &mut look.margin);
            color(ui, "Color de las columnas y medianiles", &mut look.column);
        });
        section(ui, &pal, "Cuadrícula", None, |ui| {
            let mut show = self.settings.grid;
            if crate::theme::checkbox(ui, &mut show, "Mostrar la cuadrícula (al fondo del Lienzo)").changed() {
                self.settings.grid = show;
                self.settings.save();
            }
            let w = ui.available_width();
            crate::theme::segmented(ui, &pal, &mut look.grid_kind, &[(0, GRID_KINDS[0]), (1, GRID_KINDS[1]), (2, GRID_KINDS[2])], w);
            egui::Grid::new("grid-opts").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                ui.label("Tamaño");
                let mut s = look.grid_size / k;
                if crate::theme::num_field!(ui, &mut s, 0.01..=10000.0, ui.add(crate::units::Num::new(&mut s).range(0.01..=10000.0).speed(0.1).max_decimals(2).suffix(format!(" {}", unit.short())))).changed() {
                    look.grid_size = (s * k).max(0.5);
                }
                ui.end_row();
                ui.label("Línea principal cada");
                crate::theme::num_field!(ui, &mut look.grid_major, 0..=50, ui.add(crate::units::Num::new(&mut look.grid_major).range(0..=50).custom_formatter(|v, _| if v < 2.0 { "ninguna".into() } else { format!("{v:.0}") })));
                ui.end_row();
            });
            color(ui, "Color de la cuadrícula", &mut look.grid);
        });
        if look != look0 {
            self.live_edit("Guías y cuadrícula", |t| t.doc.look = look);
        }
        if let Some(a) = act {
            self.action(a, &ctx);
        }
    }

    /// The tools sidebar's options: what the chosen tool and the selection call for.
    pub(crate) fn panel_properties(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal;
        let tool = self.tool();
        let inf = crate::tools::info(tool);
        // The tool's description is the pop-up help of its name (#F18), with what the options
        // write outside their sections.
        let head = ui
            .horizontal(|ui| {
                crate::icons::paint(ui, inf.icon, egui::Rect::from_min_size(ui.cursor().min + Vec2::new(0.0, 1.0), Vec2::splat(16.0)), pal.accent);
                ui.add_space(22.0);
                ui.label(RichText::new(inf.name).font(crate::theme::semibold(13.0)).color(pal.ink));
                ui.add_space((ui.available_width() - 4.0).max(0.0));
            })
            .response;
        let notes = head.id.with(("tool-notes", inf.name));
        let mut help = crate::keys::os(crate::tools::tool_hint(tool));
        if let Some(more) = crate::theme::notes_of(ui, notes) {
            help = format!("{help}\n{more}");
        }
        head.tip(help);
        crate::theme::notes_begin(ui, notes);
        ui.add_space(2.0);
        if self.persona == crate::app::Persona::Font {
            self.font_options(ui);
        }
        if self.persona == crate::app::Persona::Deck {
            self.deck_options(ui);
        }
        let Some(tab) = self.tab() else { return };
        let sel: Vec<Node> = tab.selected().into_iter().cloned().collect();
        let editing_text = tab.text.is_some();
        let geom_of = |n: &Node| if let Kind::Shape(s) = &n.kind { Some(s.geom.clone()) } else { None };
        let table = sel.first().filter(|n| matches!(geom_of(n), Some(Geom::Table(_)))).map(|n| n.id);
        let chart = sel.first().filter(|n| matches!(geom_of(n), Some(Geom::Chart(_)))).map(|n| n.id);
        let diagram = sel.first().filter(|n| matches!(geom_of(n), Some(Geom::Diagram(_)))).map(|n| n.id);
        let text_sel = sel.iter().any(|n| matches!(n.kind, Kind::Text(_)));
        // Every group of options is a card as wide as the sidebar, as Pixelmator Pro's sections
        // (Rellenar, Trazo...) are; the style ones fold. No Color palette inside them.
        use crate::theme::{fold_section, section};
        self.options_pass = true;
        match tool {
            // Modo AI: the assistant beside the document.
            _ if self.persona == crate::app::Persona::Ai && !editing_text => {
                self.ai_panel(ui);
            }
            Tool::Node => {
                section(ui, &pal, "Nodos", None, |ui| self.node_options(ui));
            }
            // Relleno: the fills (their stack, each one's settings, opacity and blend) and the
            // Color palette; no stroke settings.
            Tool::Gradient | Tool::Mesh | Tool::Fill => self.fill_tool_options(ui),
            // Trazado: the strokes and the Color palette; no fill settings.
            Tool::Outline => self.stroke_tool_options(ui),
            Tool::Transparency | Tool::Shadow | Tool::Extrude | Tool::Envelope | Tool::Perspective => {
                section(ui, &pal, "Efectos", None, |ui| self.panel_vfx(ui));
            }
            Tool::PageTool => {
                // Its own cards: page, zero point, guides, margins and columns, grid, pages.
                self.page_options(ui);
            }
            Tool::Trace => {
                // Trace's cards: the picture, the trace, its settings, the preview, the colours.
                self.trace_options(ui);
            }
            Tool::Diagram | Tool::GraphLink => {
                // Graph's cards: the diagram, its style, the chosen node, text to diagram.
                self.graph_options(ui);
            }
            Tool::Chart => {
                // Chart's cards: the chart, its style, its kind's settings, axes, numbers,
                // labels and the chosen series.
                self.chart_options(ui);
            }
            // A chart chosen with the selection: its cards first, then its place and look.
            Tool::Move if chart.is_some() && sel.len() == 1 => {
                self.chart_options(ui);
                section(ui, &pal, "Posición y tamaño", None, |ui| self.panel_transform(ui));
                fold_section(ui, &pal, "prop-style", "Fondo y borde", false, |ui| self.panel_appearance(ui));
                fold_section(ui, &pal, "prop-fx", "Efectos", false, |ui| self.panel_vfx(ui));
            }
            // A diagram chosen with the selection: Graph's cards, then its place and look.
            Tool::Move if diagram.is_some() && sel.len() == 1 => {
                self.graph_options(ui);
                section(ui, &pal, "Posición y tamaño", None, |ui| self.panel_transform(ui));
                fold_section(ui, &pal, "prop-fx", "Efectos", false, |ui| self.panel_vfx(ui));
            }
            // Tabla's cells: the table's cards (the table, rows and columns, cells, size, options
            // and style).
            Tool::Cell => self.table_palette(ui),
            // Pack's cards: the kind, measurements, material, dieline, 3D view and export.
            Tool::Pack => self.pack_options(ui),
            // Stitch's cards: the stitches, the design, threads, simulation and files.
            Tool::Stitch => self.stitch_options(ui),
            // A package chosen with the selection: Pack's cards, then its place.
            Tool::Move if sel.len() == 1 && sel.first().is_some_and(|n| matches!(&n.kind, Kind::Shape(s) if matches!(s.geom, Geom::Pack(_)))) => {
                self.pack_options(ui);
                section(ui, &pal, "Posición y tamaño", None, |ui| self.panel_transform(ui));
            }
            // The knife (straight or freehand) and the eraser.
            Tool::Knife => self.knife_options(ui),
            Tool::VEraser => self.eraser_options(ui),
            Tool::Contour => self.contour_options(ui),
            Tool::Blend => self.blend_options(ui),
            Tool::Dimension => self.dim_options(ui),
            Tool::Measure => self.measure_options(ui),
            Tool::Move if self.dim_target().is_some() => {
                self.dim_options(ui);
                section(ui, &pal, "Posición y tamaño", None, |ui| self.panel_transform(ui));
            }
            // Code and Math: a code's or a formula's cards (the one chosen, or the next one).
            Tool::Code => self.code_options(ui),
            Tool::Formula => self.formula_options(ui),
            // A code or a formula chosen with the selection, in any mode: its cards, then its
            // place.
            Tool::Move if self.code_target().is_some() => {
                self.code_options(ui);
                section(ui, &pal, "Posición y tamaño", None, |ui| self.panel_transform(ui));
                fold_section(ui, &pal, "prop-fx", "Efectos", false, |ui| self.panel_vfx(ui));
            }
            Tool::Move if self.formula_target().is_some() => {
                self.formula_options(ui);
                section(ui, &pal, "Posición y tamaño", None, |ui| self.panel_transform(ui));
                fold_section(ui, &pal, "prop-fx", "Efectos", false, |ui| self.panel_vfx(ui));
            }
            // Stitch with the selection: the stitches first, then the objects' place (and a
            // text's font: any installed or active one).
            Tool::Move if self.persona == crate::app::Persona::Stitch => {
                self.stitch_options(ui);
                if !sel.is_empty() {
                    section(ui, &pal, "Posición y tamaño", None, |ui| self.panel_transform(ui));
                }
                if text_sel {
                    fold_section(ui, &pal, "prop-char", "Carácter", true, |ui| self.panel_character(ui));
                }
            }
            // A table chosen with a text tool (a click in its cells): Tabla's cards.
            Tool::ArtText | Tool::FrameText if table.is_some() && sel.len() == 1 && !editing_text => self.table_palette(ui),
            _ if matches!(tool, Tool::ArtText | Tool::FrameText) || editing_text => {
                section(ui, &pal, "Carácter", None, |ui| self.panel_character(ui));
                section(ui, &pal, "Párrafo", None, |ui| self.panel_paragraph(ui));
            }
            // A table chosen with the selection: Tabla's cards, then its place (no effects).
            Tool::Move if table.is_some() && sel.len() == 1 => {
                self.table_palette(ui);
                section(ui, &pal, "Posición y tamaño", None, |ui| self.panel_transform(ui));
            }
            // The selection: place and size, a live shape's settings, duplication, the repeat
            // matrix, organizing, alignment, extrusion and effects (fill and stroke have their
            // own tools).
            Tool::Move => self.selection_options(ui),
            t if crate::tools::is_form_tool(t) => self.forms_options(ui),
            t if crate::tools::is_pixel_brush(t) => {
                section(ui, &pal, "Pincel", None, |ui| self.context_bar(ui));
                fold_section(ui, &pal, "prop-brushes", "Pinceles", true, |ui| self.panel_brushes(ui));
            }
            _ => {
                // The tools whose bar has nothing to show get no empty card.
                if tool != Tool::Calligraphic {
                    section(ui, &pal, "Ajustes", None, |ui| self.context_bar(ui));
                }
                if tool == Tool::Calligraphic {
                    fold_section(ui, &pal, "cal-style", "Trazado", true, |ui| self.panel_outline(ui));
                }
            }
        }
        self.options_pass = false;
    }
}

/// Up to three dash-and-gap pairs (in line widths) of a dash pattern, edited; returns whether it
/// changed. A dash given no gap gets one as long as itself (a dash with no gap is a solid line).
fn dash_pairs(ui: &mut egui::Ui, salt: &str, dash: &mut Vec<f64>) -> bool {
    let mut pairs = [(0.0f64, 0.0f64); 3];
    for (i, v) in dash.chunks(2).take(3).enumerate() {
        pairs[i] = (v[0], v.get(1).copied().unwrap_or(v[0]));
    }
    let mut edited = false;
    egui::Grid::new(salt).num_columns(3).spacing([8.0, 4.0]).show(ui, |ui| {
        for (i, (d, g)) in pairs.iter_mut().enumerate() {
            ui.label(format!("{}", i + 1));
            edited |= crate::theme::num_field!(ui, d, 0.0..=100.0, ui.add(crate::units::Num::new(d).range(0.0..=100.0).speed(0.05).max_decimals(2).prefix("Guion ").suffix(" ×"))).tip("En grosores de línea; «Guion 0» dibuja un punto redondo").changed();
            edited |= crate::theme::num_field!(ui, g, 0.0..=100.0, ui.add(crate::units::Num::new(g).range(0.0..=100.0).speed(0.05).max_decimals(2).prefix("Hueco ").suffix(" ×"))).changed();
            ui.end_row();
        }
    });
    if edited {
        *dash = pairs.iter().filter(|(d, g)| *d > 0.0 || *g > 0.0).flat_map(|(d, g)| [d.max(0.01), if *g <= 0.0 { d.max(1.0) } else { *g }]).collect();
    }
    edited
}
