//! Text on a path (Illustrator's Type on a Path, Affinity's path text, CorelDRAW's Fit Text To
//! Path), in Pixelmator's look:
//! - with the Texto tool, a click on the edge of a shape or a line starts text that runs along
//!   it (the path becomes the text's own, as in Illustrator and Affinity);
//! - Texto › Colocar texto en el trazado puts a chosen text on a chosen path (or new text, when
//!   only the path is chosen), and Separar texto del trazado gives the path back as a shape;
//! - on the Lienzo, the start and end brackets are dragged along the path;
//! - Estilo shows the options: how the letters follow it (Arcoíris, Sesgo, Cinta 3D, Escalera,
//!   Gravedad), which part of them sits on it, how far from it, the spacing, the brackets and the
//!   side.

use crate::app::{App, TextEdit};
use crate::model::*;
use crate::tools::{Drag, Tool};
use eframe::egui::{self, Color32, Pos2, RichText, Stroke, Vec2};
use kurbo::{Affine, BezPath, ParamCurve, ParamCurveArclen, ParamCurveNearest, Point, Shape};

/// A shape's outline on the page (its geometry through its transform); none for tables and
/// picture frames.
pub fn page_outline(n: &Node) -> Option<BezPath> {
    let Kind::Shape(s) = &n.kind else { return None };
    if s.frame || matches!(s.geom, Geom::Table(_)) {
        return None;
    }
    let mut b = s.geom.to_bez();
    if b.elements().is_empty() {
        return None;
    }
    b.apply_affine(s.xf.a());
    Some(b)
}

/// The first sub-path of a path (the one text runs along).
fn first_sub(b: &BezPath) -> BezPath {
    let mut out = BezPath::new();
    for el in b.elements() {
        if matches!(el, kurbo::PathEl::MoveTo(_)) && !out.elements().is_empty() {
            break;
        }
        out.push(*el);
        if matches!(el, kurbo::PathEl::ClosePath) {
            break;
        }
    }
    out
}

/// The distance from `p` to the path's first sub-path, and how far along it (0..1) its nearest
/// point is.
pub fn nearest_on(b: &BezPath, p: Point) -> (f64, f64) {
    let b = first_sub(b);
    let mut total = 0.0;
    let mut best = (f64::MAX, 0.0);
    for seg in b.segments() {
        let len = seg.arclen(0.01);
        let n = seg.nearest(p, 0.01);
        let d = n.distance_sq.sqrt();
        if d < best.0 {
            best = (d, total + seg.subsegment(0.0..n.t).arclen(0.01));
        }
        total += len;
    }
    (best.0, if total > 0.0 { best.1 / total } else { 0.0 })
}

/// The point at fraction `f` (0..1) along the path's first sub-path.
fn point_at(b: &BezPath, f: f64) -> Point {
    let b = first_sub(b);
    let segs: Vec<kurbo::PathSeg> = b.segments().collect();
    let lens: Vec<f64> = segs.iter().map(|s| s.arclen(0.01)).collect();
    let total: f64 = lens.iter().sum();
    let mut want = f.clamp(0.0, 1.0) * total;
    for (s, l) in segs.iter().zip(&lens) {
        if want <= *l || std::ptr::eq(s, segs.last().unwrap()) {
            let t = if *l > 0.0 { s.inv_arclen(want.min(*l), 0.01) } else { 0.0 };
            return s.eval(t);
        }
        want -= l;
    }
    b.elements().first().and_then(|e| e.end_point()).unwrap_or(Point::ZERO)
}

impl App {
    /// Texto › Colocar texto en el trazado: the chosen text runs along the chosen shape or line
    /// (new text when only the path is chosen).
    pub fn text_on_path(&mut self, _now: f64) {
        let Some(tab) = self.tab() else { return };
        let sel: Vec<Node> = tab.selected().into_iter().cloned().collect();
        let Some(shape) = sel.iter().find(|n| page_outline(n).is_some()).map(|n| n.id) else {
            self.hint = "Elige un trazado o una forma (y, si quieres, un texto artístico) para colocar el texto en él.".into();
            return;
        };
        let text = sel.iter().find(|n| matches!(&n.kind, Kind::Text(t) if t.opts.path.is_none())).map(|n| n.id);
        if let Some(tid) = text {
            let threaded = self.tab().and_then(|t| match t.doc.get(tid).map(|n| &n.kind) {
                Some(Kind::Text(td)) => t.doc.story(td.story).map(|s| s.frames.len() > 1),
                _ => None,
            });
            if threaded == Some(true) {
                self.hint = "El texto enlazado entre varios marcos no puede ir en un trazado.".into();
                return;
            }
        }
        self.attach_to_path(text, shape, 0.0, text.is_none());
    }

    /// The text `text` (or new text) put on the outline of shape `shape`, starting `start` (0..1)
    /// along it; the shape becomes the text's own path, where it was in the stack.
    fn attach_to_path(&mut self, text: Option<u64>, shape: u64, start: f64, placeholder: bool) -> Option<u64> {
        let fmt = CharFmt { color: self.fill.main_color().unwrap_or(Rgba::BLACK), ..self.text_fmt.clone() };
        let tab = self.tab_mut()?;
        let outline = tab.doc.get(shape).and_then(page_outline)?;
        tab.snapshot("Texto en trazado");
        let bb = outline.bounding_box();
        let local = Affine::translate((-bb.x0, -bb.y0)) * outline;
        let tp = TextPath { path: VPath::from_bez(&local), start: start.clamp(0.0, 0.98), ..Default::default() };
        let node = match text.and_then(|id| tab.doc.remove(id)) {
            Some(mut n) => {
                if let Kind::Text(t) = &mut n.kind {
                    t.kind = TextKind::Artistic;
                    t.xf = Xf::translate(bb.x0, bb.y0);
                    t.fill = Paint::None;
                    t.stroke = StrokeStyle::default();
                    t.opts.path = Some(tp);
                    t.w = bb.width().max(4.0);
                    t.h = bb.height().max(4.0);
                }
                n
            }
            None => {
                let sid = tab.doc.new_id();
                let id = tab.doc.new_id();
                let words = if placeholder { "Texto en trazado" } else { "" };
                tab.doc.stories.push(Story { id: sid, paras: vec![Para::new(words, "[Párrafo básico]", fmt, ParaFmt::default())], frames: vec![id] });
                let t = TextData { kind: TextKind::Artistic, w: bb.width().max(4.0), h: bb.height().max(4.0), xf: Xf::translate(bb.x0, bb.y0), story: sid, columns: 1, gutter: 0.0, inset: 0.0, valign: VAlign::Top, fill: Paint::None, stroke: StrokeStyle::default(), opts: FrameOpts { path: Some(tp), ..Default::default() } };
                Node::new(id, "Texto en trazado", Kind::Text(t))
            }
        };
        let id = node.id;
        let story = match &node.kind {
            Kind::Text(t) => t.story,
            _ => 0,
        };
        let at = tab.doc.find(shape)?;
        let (list, i) = tab.doc.siblings_mut(&at)?;
        list[i] = node;
        tab.sel = vec![id];
        tab.touch();
        // Typing goes straight onto the path (replacing the placeholder).
        let len = tab.doc.story(story).and_then(|s| s.paras.first()).map(|p| p.len()).unwrap_or(0);
        tab.text = Some(TextEdit { node: id, story, caret: (0, len), anchor: (0, 0) });
        tab.typing_snap = true;
        self.set_tool(Tool::ArtText);
        self.hint = "Escribe: el texto sigue el trazado. Arrastra sus corchetes para moverlo a lo largo de él.".into();
        Some(id)
    }

    /// With the Texto tool, a click on the edge of a shape or line starts text along it.
    pub(crate) fn type_on_outline(&mut self, page: usize, p: Point, tol: f64) -> bool {
        let Some(tab) = self.tab() else { return false };
        let Some(pg) = tab.pages().get(page) else { return false };
        let mut best: Option<(u64, f64, f64)> = None;
        for layer in &pg.layers {
            layer.walk(&mut |n| {
                if !n.visible || n.locked {
                    return;
                }
                let Some(b) = page_outline(n) else { return };
                let reach = tol.max(match &n.kind {
                    Kind::Shape(s) if s.stroke.visible() => s.stroke.width / 2.0 + tol,
                    _ => tol,
                });
                let bb = b.bounding_box().inflate(reach, reach);
                if !bb.contains(p) {
                    return;
                }
                let (d, f) = nearest_on(&b, p);
                if d <= reach && best.is_none_or(|(_, bd, _)| d < bd) {
                    best = Some((n.id, d, f));
                }
            });
        }
        let Some((id, _, f)) = best else { return false };
        self.attach_to_path(None, id, f, false).is_some()
    }

    /// Texto › Separar texto del trazado: the text goes back to a straight line at the path's
    /// start, and the path comes back as a shape under it.
    pub fn text_off_path(&mut self, _now: f64) {
        let Some(tab) = self.tab() else { return };
        let ids: Vec<u64> = tab.selected().iter().filter(|n| matches!(&n.kind, Kind::Text(t) if t.opts.path.is_some())).map(|n| n.id).collect();
        let ids = if ids.is_empty() { tab.text.as_ref().map(|te| vec![te.node]).unwrap_or_default() } else { ids };
        if ids.is_empty() {
            self.hint = "Elige un texto en trazado para separarlo.".into();
            return;
        }
        self.edit("Separar texto del trazado", |t| {
            t.text = None;
            let mut keep = vec![];
            for id in ids {
                let Some(n) = t.doc.get(id).cloned() else { continue };
                let Kind::Text(td) = &n.kind else { continue };
                let Some(tp) = td.opts.path.clone() else { continue };
                let size = t.doc.story(td.story).and_then(|s| s.paras.first()).and_then(|p| p.runs.first()).map(|r| r.fmt.size).unwrap_or(12.0);
                let local = tp.path.to_bez();
                let mut on_page = local.clone();
                on_page.apply_affine(td.xf.a());
                let start = point_at(&if tp.flip { on_page.reverse_subpaths() } else { on_page.clone() }, tp.start);
                let stroke = if td.stroke.visible() || !td.fill.is_none() { td.stroke.clone() } else { StrokeStyle::solid(Rgba::BLACK, 1.0) };
                let sid = t.doc.new_id();
                let shape = Node::new(sid, "Trazado", Kind::Shape(ShapeData { geom: Geom::Path(tp.path.clone()), fill: td.fill.clone(), stroke, xf: td.xf.clone(), frame: false }));
                if let Some(Node { kind: Kind::Text(td), .. }) = t.doc.get_mut(id) {
                    td.opts.path = None;
                    td.fill = Paint::None;
                    td.stroke = StrokeStyle::default();
                    td.xf = Xf::translate(start.x, start.y - size * 0.9);
                }
                if let Some(at) = t.doc.find(id) {
                    if let Some((list, i)) = t.doc.siblings_mut(&at) {
                        list.insert(i, shape);
                    }
                }
                keep.push(id);
                keep.push(sid);
            }
            t.sel = keep;
        });
    }

    /// PRESSCRAFT_TEST=textpath: an empty page with text along a circle (Arcoíris), a wave
    /// (Sesgo) and a second circle (Gravedad, on its inside), the first one chosen.
    pub(crate) fn test_path_texts(&mut self) {
        self.set_persona(crate::app::Persona::Vector);
        let Some(tab) = self.tab_mut() else { return };
        let page = tab.page;
        if let Some(pg) = tab.pages_mut().get_mut(page) {
            for l in &mut pg.layers {
                l.children.clear();
            }
        }
        let wave = VPath {
            subs: vec![SubPath {
                nodes: vec![
                    PNode { p: [0.0, 60.0], cin: [0.0, 60.0], cout: [70.0, -10.0], smooth: true, sym: false, connector: false },
                    PNode { p: [170.0, 60.0], cin: [100.0, 130.0], cout: [240.0, -10.0], smooth: true, sym: false, connector: false },
                    PNode { p: [340.0, 60.0], cin: [270.0, 130.0], cout: [340.0, 60.0], smooth: true, sym: false, connector: false },
                ],
                closed: false,
            }],
        };
        let items = [
            (Geom::Ellipse { w: 280.0, h: 280.0 }, (270.0, 70.0), "Texto en trazado · PressCraft", PathEffect::Rainbow, false, 26.0),
            (Geom::Path(wave), (230.0, 400.0), "Sesgo sobre una onda", PathEffect::Skew, false, 24.0),
            (Geom::Ellipse { w: 240.0, h: 240.0 }, (290.0, 530.0), "Por dentro del círculo", PathEffect::Rainbow, true, 22.0),
        ];
        let mut first = None;
        for (geom, (x, y), words, effect, flip, size) in items {
            let Some(tab) = self.tab_mut() else { return };
            let id = tab.doc.new_id();
            tab.insert(page, Node::new(id, "Trazado", Kind::Shape(ShapeData { geom, fill: Paint::None, stroke: StrokeStyle::solid(Rgba::BLACK, 1.0), xf: Xf::translate(x, y), frame: false })));
            let Some(tid) = self.attach_to_path(None, id, 0.0, true) else { continue };
            first.get_or_insert(tid);
            let fmt = CharFmt { size, color: Rgba::hex(0x1C3D6E), ..self.text_fmt.clone() };
            if let Some(tab) = self.tab_mut() {
                let story = match tab.doc.get(tid).map(|n| &n.kind) {
                    Some(Kind::Text(t)) => t.story,
                    _ => continue,
                };
                // The circles' text centred at their top (outside) and bottom (inside, flipped).
                let circle = !matches!(effect, PathEffect::Skew);
                if let Some(s) = tab.doc.story_mut(story) {
                    s.paras = vec![Para::new(words, "[Párrafo básico]", fmt, ParaFmt { align: if circle { Align::Center } else { Align::Left }, ..ParaFmt::default() })];
                }
                if let Some(Node { kind: Kind::Text(t), .. }) = tab.doc.get_mut(tid) {
                    // The path shows too (its stroke is the text's own).
                    t.stroke = StrokeStyle::solid(Rgba::hex(0xB8BCC6), 0.75);
                    if let Some(tp) = t.opts.path.as_mut() {
                        tp.effect = effect;
                        tp.flip = flip;
                        if circle {
                            tp.start = 0.5;
                            tp.end = 1.0;
                        }
                    }
                }
                tab.text = None;
                tab.touch();
            }
        }
        self.set_tool(Tool::Move);
        if let (Some(tab), Some(id)) = (self.tab_mut(), first) {
            tab.sel = vec![id];
            tab.touch();
        }
    }

    /// The path text's options in Estilo.
    pub(crate) fn path_text_options(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal;
        let Some(tab) = self.tab() else { return };
        let id = tab.text.as_ref().map(|te| te.node).or_else(|| tab.sel.first().copied());
        let Some(id) = id else { return };
        let Some(Kind::Text(td)) = tab.doc.get(id).map(|n| &n.kind) else { return };
        let Some(tp) = td.opts.path.clone() else { return };
        let story = td.story;
        let para_align = tab.doc.story(story).and_then(|s| s.paras.first()).map(|p| p.fmt.align).unwrap_or(Align::Left);
        let path_len = {
            let mut b = tp.path.to_bez();
            if tp.flip {
                b = b.reverse_subpaths();
            }
            crate::compose::PathWarp::new(&b).len()
        };
        let mut v = tp.clone();
        let w = ui.available_width();
        // How the letters stand on the path (CorelDRAW's text orientation, Illustrator's
        // effects).
        ui.label(RichText::new("Orientación de las letras").size(11.0).color(pal.muted));
        crate::theme::combo(("path-fx", id)).width(w.min(240.0)).selected_text(v.effect.name()).show_ui(ui, |ui| {
            for e in PathEffect::ALL {
                ui.selectable_value(&mut v.effect, e, e.name()).on_hover_text(e.hint());
            }
        });
        ui.add_space(4.0);
        // Where the text goes between the brackets (CorelDRAW's text placement): or stretched
        // to fill them.
        ui.label(RichText::new("Colocación a lo largo del trazado").size(11.0).color(pal.muted));
        let mut place = match para_align {
            Align::Center | Align::JustifyCenter => 1u8,
            Align::Right | Align::JustifyRight => 2,
            Align::JustifyAll => 3,
            _ => 0,
        };
        let place0 = place;
        crate::theme::segmented(ui, &pal, &mut place, &[(0, "Inicio"), (1, "Centro"), (2, "Final"), (3, "Ajustar")], w);
        ui.add_space(4.0);
        // Which part of the letters sits on the path (Illustrator's Align to Path, CorelDRAW's
        // vertical placement).
        ui.label(RichText::new("Posición vertical").size(11.0).color(pal.muted));
        crate::theme::segmented(ui, &pal, &mut v.align, &[(PathAlign::Baseline, "Base"), (PathAlign::Ascender, "Arriba"), (PathAlign::Center, "Centro"), (PathAlign::Descender, "Abajo")], w);
        ui.add_space(4.0);
        crate::theme::pslider(ui, "Distancia del trazado", &mut v.offset, -200.0..=200.0, " pt", 1, false).on_hover_text("Lo lejos que van las letras del trazado");
        // CorelDRAW's horizontal offset: where the text starts, in points along the path.
        let mut start_pt = v.start * path_len;
        if crate::theme::pslider(ui, "Desplazamiento horizontal", &mut start_pt, 0.0..=path_len.max(1.0), " pt", 1, false).on_hover_text("Dónde empieza el texto a lo largo del trazado").changed() {
            v.start = (start_pt / path_len.max(1e-6)).clamp(0.0, 1.0);
        }
        let mut e = v.end * 100.0;
        if crate::theme::pslider(ui, "Final del espacio", &mut e, 0.0..=100.0, " %", 1, false).on_hover_text("Hasta dónde llega el espacio para el texto").changed() {
            v.end = (e / 100.0).clamp(0.0, 1.0);
        }
        crate::theme::pslider(ui, "Espaciado", &mut v.spacing, -20.0..=100.0, " pt", 1, false).on_hover_text("Espacio de más entre las letras (en curvas cerradas)");
        ui.add_space(2.0);
        for (on, label, tip) in [
            (&mut v.flip, "Al otro lado del trazado", "Las letras van al otro lado del trazado, en la otra dirección"),
            (&mut v.mirror_h, "Reflejar horizontalmente", "El texto se lee como en un espejo, de un extremo al otro"),
            (&mut v.mirror_v, "Reflejar verticalmente", "Las letras quedan cabeza abajo, al otro lado del trazado"),
        ] {
            ui.horizontal(|ui| {
                crate::theme::toggle(ui, &pal, on).on_hover_text(tip);
                ui.label(RichText::new(label).size(12.0));
            });
        }
        ui.add_space(4.0);
        if ui.button("Separar del trazado").on_hover_text("El texto vuelve a una línea recta y el trazado vuelve a ser una forma").clicked() {
            self.text_off_path(0.0);
            return;
        }
        if place != place0 {
            let align = [Align::Left, Align::Center, Align::Right, Align::JustifyAll][place as usize];
            self.live_edit("Colocación del texto en trazado", |t| {
                if let Some(s) = t.doc.story_mut(story) {
                    for p in &mut s.paras {
                        p.fmt.align = align;
                    }
                }
            });
        }
        if v != tp {
            self.live_edit("Texto en trazado", |t| {
                if let Some(Node { kind: Kind::Text(td), .. }) = t.doc.get_mut(id) {
                    td.opts.path = Some(v);
                }
            });
        }
    }

    /// The start and end brackets of the path texts chosen (or being edited), on the page.
    fn path_brackets(&self) -> Vec<(u64, bool, Point, kurbo::Vec2)> {
        let Some(tab) = self.tab() else { return vec![] };
        let mut ids: Vec<u64> = tab.sel.clone();
        if let Some(te) = &tab.text {
            if !ids.contains(&te.node) {
                ids.push(te.node);
            }
        }
        let mut out = vec![];
        for id in ids {
            let Some(Kind::Text(td)) = tab.doc.get(id).map(|n| &n.kind) else { continue };
            if td.opts.path.is_none() {
                continue;
            }
            let Some(w) = tab.layouts.get(&td.story).and_then(|l| l.frame(id)).and_then(|f| f.warp.clone()) else { continue };
            let a = td.xf.a();
            for (end, s) in [(false, w.from), (true, w.to)] {
                let (q, t) = w.at(s);
                let d = a * (q + t) - a * q;
                out.push((id, end, a * q, if d.hypot() > 1e-9 { d / d.hypot() } else { kurbo::Vec2::new(1.0, 0.0) }));
            }
        }
        out
    }

    /// A press on a bracket of a path text starts dragging it along the path.
    pub(crate) fn press_path_bracket(&mut self, page: usize, p: Point) -> bool {
        let Some(tab) = self.tab() else { return false };
        let zoom = tab.zoom;
        let hit = self.path_brackets().into_iter().filter(|(id, ..)| self.tab().and_then(|t| t.page_of(*id)) == Some(page)).find(|(_, _, q, _)| q.distance(p) <= 8.0 / zoom);
        let Some((id, end, ..)) = hit else { return false };
        if let Some(t) = self.tab_mut() {
            t.snapshot(if end { "Final del texto en trazado" } else { "Inicio del texto en trazado" });
        }
        self.drag = Drag::PathBracket { node: id, end };
        true
    }

    /// Dragging a bracket: it follows the nearest point of the path.
    pub(crate) fn drag_path_bracket(&mut self, node: u64, end: bool, pos: Pos2) {
        let Some(tab) = self.tab() else { return };
        let Some(page) = tab.page_of(node) else { return };
        let p = self.to_page(page, pos);
        let Some(t) = self.tab_mut() else { return };
        let Some(Node { kind: Kind::Text(td), .. }) = t.doc.get_mut(node) else { return };
        let a = td.xf.a();
        let Some(tp) = td.opts.path.as_mut() else { return };
        let mut local = tp.path.to_bez();
        if tp.flip {
            local = local.reverse_subpaths();
        }
        let (_, f) = nearest_on(&local, a.inverse() * p);
        if end {
            tp.end = f.max(tp.start + 0.01).min(1.0);
        } else {
            tp.start = f.min(tp.end - 0.01).max(0.0);
        }
        t.touch();
    }

    /// On the Lienzo: the path of each path text chosen (or being edited), with its brackets.
    pub(crate) fn path_text_overlay(&self, painter: &egui::Painter, view: egui::Rect, sel_c: Color32) {
        let Some(tab) = self.tab() else { return };
        let mut ids: Vec<u64> = tab.sel.clone();
        if let Some(te) = &tab.text {
            if !ids.contains(&te.node) {
                ids.push(te.node);
            }
        }
        for id in &ids {
            let Some(Kind::Text(td)) = tab.doc.get(*id).map(|n| &n.kind) else { continue };
            let Some(tp) = &td.opts.path else { continue };
            let Some(page) = tab.page_of(*id) else { continue };
            let a = crate::canvas::xf_to_screen(tab, view, page) * td.xf.a();
            for line in crate::canvas::bez_to_screen(a, &tp.path.to_bez()) {
                painter.add(egui::Shape::line(line, Stroke::new(1.0, sel_c.gamma_multiply(0.8))));
            }
        }
        let to_screen = |id: u64, p: Point| tab.page_of(id).map(|pg| crate::canvas::page_to_screen(tab, view, pg, p));
        for (id, end, q, t) in self.path_brackets() {
            let Some(c) = to_screen(id, q) else { continue };
            let Some(c2) = to_screen(id, q + t) else { continue };
            let d = (c2 - c).normalized();
            let side = Vec2::new(-d.y, d.x);
            // A bracket across the path, its foot pointing into the text.
            let into = if end { -d } else { d };
            let (a0, a1) = (c - side * 9.0, c + side * 9.0);
            painter.line_segment([a0, a1], Stroke::new(3.0, Color32::WHITE));
            painter.line_segment([a0, a1], Stroke::new(1.5, sel_c));
            for tip in [a0, a1] {
                painter.line_segment([tip, tip + into * 4.0], Stroke::new(1.5, sel_c));
            }
            painter.circle_filled(c, 3.5, Color32::WHITE);
            painter.circle_stroke(c, 3.5, Stroke::new(1.5, sel_c));
        }
    }
}
