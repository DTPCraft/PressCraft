//! The pattern-like fills on the canvas (CorelDRAW's interactive pattern fill, Illustrator's
//! pattern transform), in Pixelmator's look: when one object with a pattern, a texture, dots or a
//! procedural fill is chosen with the selection tool or the Relleno tool, one tile of it shows on
//! the object with
//! three handles: the round one in its corner moves the fill, the square one on the far corner
//! makes it bigger or smaller, and the one at the end of its side turns it (textures don't turn).
//! It edits the fill chosen in Estilo, as the gradient's handles do.

use crate::app::App;
use crate::gradedit::{edited_fill, set_paint, EditedFill};
use crate::model::*;
use crate::tools::Drag;
use eframe::egui::{self, Color32, Pos2, Stroke};
use kurbo::{Point, Vec2};

/// What a press on the fill's handles took.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FillPart {
    Move,
    Size,
    Turn,
}

/// The tile shown: its corner, its two sides (page units, as far as the handles reach) and how
/// much longer than the tile they are drawn (small tiles get handles that can be grabbed).
struct Gizmo {
    ef: EditedFill,
    page: usize,
    corner: Point,
    x: Vec2,
    y: Vec2,
    reach: f64,
    turns: bool,
}

fn tile_of(p: &Paint) -> Option<([f64; 2], f64, Option<f64>, bool)> {
    match p {
        Paint::Pattern(f) => Some((f.offset, f.scale, Some(f.angle), true)),
        Paint::Dots(d) => Some((d.offset, d.spacing, Some(d.angle), true)),
        Paint::Procedural(f) => Some((f.offset, f.scale, Some(f.angle), false)),
        Paint::Texture(t) => Some((t.offset, t.scale, None, false)),
        _ => None,
    }
}

impl App {
    /// The tile of the chosen object's pattern-like fill (with the selection tool, one object).
    fn fill_gizmo(&self) -> Option<Gizmo> {
        if !matches!(self.tool(), crate::tools::Tool::Move | crate::tools::Tool::Gradient) {
            return None;
        }
        let tab = self.tab()?;
        if tab.sel.len() != 1 {
            return None;
        }
        let ef = edited_fill(tab, self.look_sel)?;
        let (offset, size, angle, periodic) = tile_of(&ef.paint)?;
        let page = tab.sel_page()?;
        let size = size.max(0.01);
        let a = angle.unwrap_or(0.0).to_radians();
        let (ux, uy) = (Vec2::new(a.cos(), a.sin()) * size, Vec2::new(-a.sin(), a.cos()) * size);
        // A repeating fill shows the tile nearest the place it was last moved to (anywhere on the
        // object, or off it), at first up and left of the object's middle (clear of the
        // selection's centre point).
        let mut o = Point::new(offset[0], offset[1]);
        if periodic {
            let c = self.fill_anchor.get(&(ef.id, ef.extra)).map(|a| Point::new(a[0], a[1])).unwrap_or_else(|| Point::new(ef.bbox.x0 + ef.bbox.width() * 0.3, ef.bbox.y0 + ef.bbox.height() * 0.3));
            let d = c - o;
            let det = ux.x * uy.y - ux.y * uy.x;
            if det.abs() > 1e-12 {
                let i = ((d.x * uy.y - d.y * uy.x) / det).round();
                let j = ((ux.x * d.y - ux.y * d.x) / det).round();
                o += ux * i + uy * j;
            }
        }
        // In page units, through the object's transform.
        let corner = ef.xf * o;
        let (x, y) = (ef.xf * (o + ux) - corner, ef.xf * (o + uy) - corner);
        // At least 36 screen points to each handle.
        let zoom = tab.zoom.max(1e-6);
        let short = (x.hypot().min(y.hypot()) * zoom).max(1e-6);
        let reach = (36.0 / short).max(1.0);
        Some(Gizmo { ef, page, corner, x, y, reach, turns: angle.is_some() })
    }

    fn gizmo_points(&self, g: &Gizmo) -> [(FillPart, Pos2); 3] {
        let tab = self.tab().unwrap();
        let sc = |p: Point| crate::canvas::page_to_screen(tab, self.canvas_rect, g.page, p);
        [(FillPart::Move, sc(g.corner)), (FillPart::Size, sc(g.corner + (g.x + g.y) * g.reach)), (FillPart::Turn, sc(g.corner + g.x * g.reach * 1.35))]
    }

    /// Draws the tile and its handles.
    pub(crate) fn paint_fill_gizmo(&self, painter: &egui::Painter, hover: Option<Pos2>) {
        if !matches!(self.drag, Drag::None | Drag::FillGizmo { .. }) {
            return;
        }
        let Some(g) = self.fill_gizmo() else { return };
        let Some(tab) = self.tab() else { return };
        let sc = |p: Point| crate::canvas::page_to_screen(tab, self.canvas_rect, g.page, p);
        let dark = Color32::from_rgb(0x1D, 0x1D, 0x1F);
        let accent = self.pal.accent;
        // The tile itself, dashed, and the handles' reach when they are longer.
        let quad = [g.corner, g.corner + g.x, g.corner + g.x + g.y, g.corner + g.y].map(sc);
        for i in 0..4 {
            let (a, b) = (quad[i], quad[(i + 1) % 4]);
            painter.extend(egui::Shape::dashed_line(&[a, b], Stroke::new(1.5, Color32::WHITE), 5.0, 4.0));
            painter.extend(egui::Shape::dashed_line(&[a, b], Stroke::new(1.0, dark), 5.0, 4.0));
        }
        let pts = self.gizmo_points(&g);
        let hot = hover.and_then(|h| pts.iter().find(|(_, p)| p.distance(h) <= 8.0).map(|(k, _)| *k));
        let size_at = pts[1].1;
        let turn_at = pts[2].1;
        painter.line_segment([pts[0].1, size_at], Stroke::new(1.0, accent.gamma_multiply(0.7)));
        if g.turns {
            painter.line_segment([pts[0].1, turn_at], Stroke::new(1.0, accent.gamma_multiply(0.7)));
        }
        for (part, p) in pts {
            if part == FillPart::Turn && !g.turns {
                continue;
            }
            let on = hot == Some(part);
            let r = if on { 6.5 } else { 5.5 };
            match part {
                FillPart::Move => {
                    painter.circle_filled(p, r, Color32::WHITE);
                    painter.circle_stroke(p, r, Stroke::new(1.5, accent));
                    painter.circle_filled(p, 2.0, accent);
                }
                FillPart::Size => {
                    let rect = egui::Rect::from_center_size(p, egui::vec2(r * 1.8, r * 1.8));
                    painter.rect_filled(rect, 2.0, Color32::WHITE);
                    painter.rect_stroke(rect, 2.0, Stroke::new(1.5, accent), egui::StrokeKind::Inside);
                }
                FillPart::Turn => {
                    painter.circle_filled(p, r, accent);
                    painter.circle_stroke(p, r, Stroke::new(1.5, Color32::WHITE));
                }
            }
        }
        if let Some(k) = hot {
            let tip = match k {
                FillPart::Move => "Mover el relleno",
                FillPart::Size => "Tamaño del relleno",
                FillPart::Turn => "Girar el relleno",
            };
            painter.text(pts[0].1 + egui::vec2(10.0, -14.0), egui::Align2::LEFT_BOTTOM, tip, egui::FontId::proportional(11.0), dark);
        }
    }

    /// PRESSCRAFT_TEST=fillgizmo (a pattern chosen) and =gradmove (a gradient chosen): an empty
    /// page with a rectangle filled with a turned pattern and an ellipse with a gradient, with the
    /// selection tool.
    pub(crate) fn test_fill_handles(&mut self, gradient: bool) {
        self.set_persona(crate::app::Persona::Vector);
        self.set_tool(crate::tools::Tool::Move);
        let Some(tab) = self.tab_mut() else { return };
        let page = tab.page;
        if let Some(pg) = tab.pages_mut().get_mut(page) {
            for l in &mut pg.layers {
                l.children.clear();
            }
        }
        let mut pat = PatternFill::new(PatternKind::Checker, Rgba::hex(0x2F5DA8), Rgba::hex(0xE9EEF7));
        pat.scale = 24.0;
        pat.angle = 20.0;
        let rect = tab.doc.new_id();
        tab.insert(page, Node::new(rect, "Patrón", Kind::Shape(ShapeData { geom: Geom::Rect { w: 260.0, h: 200.0, r: 12.0, rc: None, ck: None }, fill: Paint::Pattern(pat), stroke: StrokeStyle::solid(Rgba::hex(0x1C3D6E), 1.0), xf: Xf::translate(250.0, 90.0), frame: false })));
        let mut g = Gradient::linear(Rgba::hex(0xFF9F0A), Rgba::hex(0x7A3FE0));
        g.stops.insert(1, (0.45, Rgba::hex(0xFF375F)));
        g.start = [0.1, 0.2];
        g.end = [0.9, 0.8];
        g.mids = vec![0.3, 0.7];
        let ell = tab.doc.new_id();
        tab.insert(page, Node::new(ell, "Degradado", Kind::Shape(ShapeData { geom: Geom::Ellipse { w: 260.0, h: 200.0 }, fill: Paint::Linear(g), stroke: StrokeStyle::default(), xf: Xf::translate(250.0, 360.0), frame: false })));
        tab.sel = vec![if gradient { ell } else { rect }];
        tab.touch();
        // The middle colour of the gradient chosen, its card open.
        if gradient {
            self.grad_stop = Some((ell, None, 1));
        }
    }

    /// PRESSCRAFT_TEST=effects: one shape with each new effect (bevel, emboss, inner glow,
    /// gradient overlay, motion blur, grain) and, at the bottom, a pattern made from a clipping
    /// mask (a circle holding stripes that spill out of it).
    pub(crate) fn test_new_effects(&mut self, now: f64) {
        self.set_persona(crate::app::Persona::Vector);
        self.set_tool(crate::tools::Tool::Move);
        let Some(tab) = self.tab_mut() else { return };
        let page = tab.page;
        if let Some(pg) = tab.pages_mut().get_mut(page) {
            for l in &mut pg.layers {
                l.children.clear();
            }
        }
        let fx_list: [(&str, Box<dyn Fn(&mut Effects)>); 6] = [
            ("Bisel", Box::new(|e: &mut Effects| e.bevel = BevelFx { on: true, size: 10.0, ..Default::default() })),
            ("Relieve", Box::new(|e: &mut Effects| e.bevel = BevelFx { on: true, size: 8.0, emboss: true, ..Default::default() })),
            ("Resplandor interior", Box::new(|e: &mut Effects| e.inner_glow.on = true)),
            ("Degradado", Box::new(|e: &mut Effects| e.gradient_overlay = Some(GradientOverlay { colors: Gradient::linear(Rgba::hex(0xFF9F0A), Rgba::hex(0x7A3FE0)), angle: 30.0, opacity: 0.9 }))),
            ("Movimiento", Box::new(|e: &mut Effects| e.motion_blur = Some((24.0, 0.0)))),
            ("Grano", Box::new(|e: &mut Effects| e.grain = 0.8)),
        ];
        for (i, (name, f)) in fx_list.iter().enumerate() {
            let id = tab.doc.new_id();
            let (x, y) = (230.0 + (i % 3) as f64 * 120.0, 80.0 + (i / 3) as f64 * 130.0);
            let mut n = Node::new(id, name, Kind::Shape(ShapeData { geom: Geom::Rect { w: 96.0, h: 96.0, r: 18.0, rc: None, ck: None }, fill: Paint::Solid(Rgba::hex(0x3A6FD8)), stroke: StrokeStyle::default(), xf: Xf::translate(x, y), frame: false }));
            f(&mut n.effects);
            tab.insert(page, n);
        }
        // A clipping mask: a circle holding stripes wider than it.
        let mask = tab.doc.new_id();
        let mut m = Node::new(mask, "Máscara", Kind::Shape(ShapeData { geom: Geom::Ellipse { w: 60.0, h: 60.0 }, fill: Paint::None, stroke: StrokeStyle::default(), xf: Xf::translate(20.0, 20.0), frame: true }));
        for k in 0..4 {
            let sid = tab.doc.new_id();
            m.children.push(Node::new(sid, "Raya", Kind::Shape(ShapeData { geom: Geom::Rect { w: 140.0, h: 8.0, r: 0.0, rc: None, ck: None }, fill: Paint::Solid(Rgba::hex([0xE4572E, 0xF3A712, 0x29335C, 0x669BBC][k])), stroke: StrokeStyle::default(), xf: Xf::translate(-20.0, 22.0 + k as f64 * 14.0), frame: false })));
        }
        tab.insert(page, m);
        tab.sel = vec![mask];
        tab.touch();
        self.pattern_from_selection(now);
        let Some(tab) = self.tab_mut() else { return };
        if let Some(tile) = tab.doc.library.patterns.last().cloned() {
            let id = tab.doc.new_id();
            let mut pf = PatternFill::new(PatternKind::Checker, Rgba::BLACK, Rgba::CLEAR);
            pf.tile = Some(tile);
            pf.scale = 40.0;
            tab.insert(page, Node::new(id, "Patrón de máscara", Kind::Shape(ShapeData { geom: Geom::Rect { w: 340.0, h: 180.0, r: 10.0, rc: None, ck: None }, fill: Paint::Pattern(pf), stroke: StrokeStyle::solid(Rgba::hex(0x1C3D6E), 1.0), xf: Xf::translate(230.0, 360.0), frame: false })));
            tab.sel = vec![id];
        }
        tab.touch();
    }

    /// A press on one of the fill's handles starts dragging it.
    pub(crate) fn press_fill_gizmo(&mut self, pos: Pos2) -> bool {
        let Some(g) = self.fill_gizmo() else { return false };
        let pts = self.gizmo_points(&g);
        let Some((part, _)) = pts.iter().filter(|(k, _)| *k != FillPart::Turn || g.turns).find(|(_, p)| p.distance(pos) <= 8.0).copied() else { return false };
        let (orig, id, extra) = (g.ef.paint.clone(), g.ef.id, g.ef.extra);
        if let Some(t) = self.tab_mut() {
            t.snapshot("Ajustar el relleno");
        }
        self.drag = Drag::FillGizmo { node: id, extra, part, page: g.page, start: self.to_page(g.page, pos), corner: g.corner, reach: g.reach, orig };
        true
    }

    /// Dragging a handle of the fill.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn drag_fill_gizmo(&mut self, node: u64, extra: Option<usize>, part: FillPart, page: usize, start: Point, corner: Point, reach: f64, orig: &Paint, pos: Pos2, shift: bool) {
        let p = self.to_page(page, pos);
        let Some(tab) = self.tab() else { return };
        let Some(ef) = edited_fill(tab, self.look_sel).filter(|e| e.id == node && e.extra == extra) else { return };
        let inv = ef.xf.inverse();
        let mut paint = orig.clone();
        let Some((off0, size0, angle0, _)) = tile_of(orig) else { return };
        let _ = reach;
        // The tile's corner shown stays where it is while the fill grows or turns round it.
        let (c, q0, q1) = (inv * corner, inv * start, inv * p);
        let o0 = Point::new(off0[0], off0[1]);
        let set_offset = |paint: &mut Paint, o: Point| {
            if let Some(off) = paint.offset_mut() {
                *off = [o.x, o.y];
            }
        };
        // The tile shown goes where the pointer takes it (and stays there afterwards).
        let anchor = if part == FillPart::Move { c + (q1 - q0) } else { c };
        self.fill_anchor.insert((node, extra), [anchor.x, anchor.y]);
        match part {
            FillPart::Move => set_offset(&mut paint, o0 + (q1 - q0)),
            FillPart::Size => {
                // As far from the corner as the handle is now.
                let (d0, d1) = ((q0 - c).hypot().max(1e-6), (q1 - c).hypot());
                let size = (size0 * d1 / d0).clamp(0.5, 5000.0);
                let f = size / size0.max(1e-6);
                if let Some((s, _)) = paint.tile_mut() {
                    *s = size;
                }
                set_offset(&mut paint, c + (o0 - c) * f);
            }
            FillPart::Turn => {
                let Some(old) = angle0 else { return };
                let mut deg = old + ((q1 - c).atan2() - (q0 - c).atan2()).to_degrees();
                // ⇧ turns in steps of 15°.
                if shift {
                    deg = (deg / 15.0).round() * 15.0;
                }
                let turn = (deg - old).to_radians();
                if let Some((_, Some(angle))) = paint.tile_mut() {
                    *angle = deg.rem_euclid(360.0);
                }
                let v = o0 - c;
                let (s, co) = turn.sin_cos();
                set_offset(&mut paint, c + Vec2::new(v.x * co - v.y * s, v.x * s + v.y * co));
            }
        }
        if let Some(t) = self.tab_mut() {
            set_paint(&mut t.doc, node, extra, paint);
            t.dirty = true;
            t.touch();
        }
    }
}
