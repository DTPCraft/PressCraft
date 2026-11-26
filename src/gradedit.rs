//! The interactive fill on the canvas, CorelDRAW's way in Pixelmator's look: with the Gradient
//! tool, the chosen object's gradient shows its line, its two ends and its colour stops. The ends
//! and the stops are dragged; a double click on the line adds a stop; a colour dropped on a stop
//! changes it and on the line adds one. It edits the fill chosen in Appearance (the object's own
//! fill or one added over it), so every fill is edited on the canvas as in the palette.

use crate::app::{App, DocTab};
use crate::model::*;
use crate::palettes::LookPick;
use eframe::egui::{self, Color32, Pos2, Stroke};
use kurbo::{Affine, Point, Rect};

/// The fill the interactive fill edits: an object, which of its fills (None: its own), the paint,
/// the box the paint spreads over and where that box is on the page.
#[derive(Clone, Debug)]
pub struct EditedFill {
    pub id: u64,
    pub extra: Option<usize>,
    pub paint: Paint,
    pub bbox: Rect,
    pub xf: Affine,
}

/// A handle of the gradient on the canvas.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum GradPart {
    Start,
    End,
    /// A stop between the ends (its index in the gradient).
    Stop(usize),
    /// The whole line, grabbed at `at` (box units) with its ends where they were.
    Line { at: [f64; 2], s0: [f64; 2], e0: [f64; 2] },
}

impl EditedFill {
    /// A point of the box (0..1 across it) on the page.
    pub fn to_page(&self, q: [f64; 2]) -> Point {
        self.xf * Point::new(self.bbox.x0 + q[0] * self.bbox.width(), self.bbox.y0 + q[1] * self.bbox.height())
    }

    /// A page point in the box's units.
    pub fn from_page(&self, p: Point) -> [f64; 2] {
        let l = self.xf.inverse() * p;
        [(l.x - self.bbox.x0) / self.bbox.width().max(1e-6), (l.y - self.bbox.y0) / self.bbox.height().max(1e-6)]
    }

    /// The gradient's ends on the page and its stops (position, colour, point on the line).
    pub fn handles(&self) -> Option<(Point, Point, Vec<(f64, Rgba, Point)>)> {
        let g = self.paint.gradient()?;
        let (s, e) = (self.to_page(g.start), self.to_page(g.end));
        let stops = g.stops.iter().map(|(t, c)| (*t as f64, *c, s.lerp(e, *t as f64))).collect();
        Some((s, e, stops))
    }
}

/// The fill of the first selected object that the interactive fill edits.
pub fn edited_fill(tab: &DocTab, pick: Option<(u64, LookPick)>) -> Option<EditedFill> {
    let n = tab.first_selected()?;
    let extra = match pick {
        Some((id, LookPick::Extra(k))) if id == n.id && n.appearance.get(k).is_some_and(|a| a.is_fill()) => Some(k),
        _ => None,
    };
    let extra_paint = extra.and_then(|k| match &n.appearance[k] {
        Appearance::Fill(p) => Some(p.clone()),
        _ => None,
    });
    match &n.kind {
        Kind::Shape(s) => {
            if matches!(s.geom, Geom::Table(_) | Geom::Connector(_)) {
                return None;
            }
            let lb = s.local_bounds();
            let bbox = if n.vfx.warps() { n.vfx.warped_box(lb) } else { lb };
            Some(EditedFill { id: n.id, extra, paint: extra_paint.unwrap_or_else(|| s.fill.clone()), bbox, xf: s.xf.a() })
        }
        Kind::Text(t) => {
            let rect = Rect::new(0.0, 0.0, t.w, t.h);
            // A fill added to a text goes on its letters: their box.
            let bbox = match extra {
                Some(_) => tab
                    .layouts
                    .get(&t.story)
                    .and_then(|l| l.frame(n.id))
                    .map(crate::render::glyph_outline)
                    .filter(|b| !b.elements().is_empty())
                    .map(|b| kurbo::Shape::bounding_box(&b))
                    .unwrap_or(rect),
                None => rect,
            };
            Some(EditedFill { id: n.id, extra, paint: extra_paint.unwrap_or_else(|| t.fill.clone()), bbox, xf: t.xf.a() })
        }
        _ => None,
    }
}

/// Gives an object's fill (its own, or one added) a new paint.
pub fn set_paint(doc: &mut Document, id: u64, extra: Option<usize>, p: Paint) {
    let Some(n) = doc.get_mut(id) else { return };
    match extra {
        Some(k) => {
            if let Some(a) = n.appearance.get_mut(k) {
                *a = Appearance::Fill(p);
            }
        }
        None => match &mut n.kind {
            Kind::Shape(s) => s.fill = p,
            Kind::Text(t) => t.fill = p,
            _ => {}
        },
    }
}

/// Where a point falls on the gradient's line: its position (0..1) and how far it is from it, in
/// screen points.
pub fn on_line(s: Pos2, e: Pos2, p: Pos2) -> (f64, f32) {
    let d = e - s;
    let len2 = d.length_sq().max(1e-6);
    let t = ((p - s).dot(d) / len2).clamp(0.0, 1.0);
    let q = s + d * t;
    (t as f64, q.distance(p))
}

impl App {
    /// The gradient the Gradient tool shows on the canvas (in screen points): its ends, stops and
    /// the page it's on.
    fn grad_screen(&self) -> Option<(EditedFill, Pos2, Pos2, Vec<(f64, Rgba, Pos2)>)> {
        let tab = self.docs.get(self.active)?;
        let ef = edited_fill(tab, self.look_sel)?;
        let (s, e, stops) = ef.handles()?;
        let page = tab.sel_page()?;
        let sc = |p: Point| crate::canvas::page_to_screen(tab, self.canvas_rect, page, p);
        let stops = stops.into_iter().map(|(t, c, p)| (t, c, sc(p))).collect();
        Some((ef.clone(), sc(s), sc(e), stops))
    }

    /// The gradient handle under the pointer (stops between the ends first, then the ends).
    pub(crate) fn grad_hit(&self, pos: Pos2) -> Option<GradPart> {
        let (_, s, e, stops) = self.grad_screen()?;
        let last = stops.len().saturating_sub(1);
        for (i, (_, _, p)) in stops.iter().enumerate() {
            if i != 0 && i != last && p.distance(pos) <= 7.0 {
                return Some(GradPart::Stop(i));
            }
        }
        if s.distance(pos) <= 8.0 {
            return Some(GradPart::Start);
        }
        if e.distance(pos) <= 8.0 {
            return Some(GradPart::End);
        }
        None
    }

    /// A stop of the gradient under `pos` (the ends count as its first and last stops), or the
    /// place on its line: what a colour dropped there changes.
    pub(crate) fn grad_drop_at(&self, pos: Pos2) -> Option<(u64, Option<usize>, Result<usize, f64>)> {
        let (ef, s, e, stops) = self.grad_screen()?;
        let last = stops.len().saturating_sub(1);
        let hit = match self.grad_hit(pos)? {
            GradPart::Start => Ok(0),
            GradPart::End => Ok(last),
            GradPart::Stop(i) => Ok(i),
            GradPart::Line { .. } => return None,
        };
        let _ = (s, e);
        Some((ef.id, ef.extra, hit))
    }

    /// The gradient's line under `pos` (for adding a stop): the position on it.
    pub(crate) fn grad_line_at(&self, pos: Pos2) -> Option<(u64, Option<usize>, f64)> {
        let (ef, s, e, _) = self.grad_screen()?;
        let (t, d) = on_line(s, e, pos);
        (d <= 6.0 && t > 0.0 && t < 1.0).then_some((ef.id, ef.extra, t))
    }

    /// Starts dragging a gradient handle (the press of the Gradient tool on one).
    pub(crate) fn press_grad_handle(&mut self, pos: Pos2) -> bool {
        let Some(ef) = self.docs.get(self.active).and_then(|t| edited_fill(t, self.look_sel)) else { return false };
        let Some(page) = self.docs.get(self.active).and_then(|t| t.sel_page()) else { return false };
        // With the Gradient tool the line itself moves the whole gradient (with the selection
        // tool a drag there moves the object, so only the ends and stops are taken).
        let line = || {
            let (_, s, e, _) = self.grad_screen()?;
            let g = ef.paint.gradient()?;
            let (_, d) = on_line(s, e, pos);
            (self.tool() == crate::tools::Tool::Gradient && d <= 5.0).then(|| GradPart::Line { at: ef.from_page(self.to_page(page, pos)), s0: g.start, e0: g.end })
        };
        let Some(part) = self.grad_hit(pos).or_else(line) else { return false };
        self.docs[self.active].snapshot("Degradado");
        self.drag = crate::tools::Drag::GradHandle { page, part, id: ef.id, extra: ef.extra };
        true
    }

    /// Moves a gradient handle to a page point (an end goes there; a stop slides along the line).
    pub(crate) fn drag_grad_handle(&mut self, page: usize, part: GradPart, p: Point) {
        let Some(tab) = self.docs.get(self.active) else { return };
        let Some(ef) = edited_fill(tab, self.look_sel) else { return };
        let mut paint = ef.paint.clone();
        let (s, e) = match ef.handles() {
            Some((s, e, _)) => (s, e),
            None => return,
        };
        let q = ef.from_page(p);
        let Some(g) = paint.gradient_mut() else { return };
        match part {
            GradPart::Start => g.start = q,
            GradPart::End => g.end = q,
            GradPart::Line { at, s0, e0 } => {
                let (dx, dy) = (q[0] - at[0], q[1] - at[1]);
                g.start = [s0[0] + dx, s0[1] + dy];
                g.end = [e0[0] + dx, e0[1] + dy];
            }
            GradPart::Stop(i) => {
                let d = e - s;
                let t = ((p - s).dot(d) / d.hypot2().max(1e-9)).clamp(0.001, 0.999);
                if let Some(st) = g.stops.get_mut(i) {
                    st.0 = t as f32;
                }
            }
        }
        let (id, extra) = (ef.id, ef.extra);
        let _ = page;
        let tab = &mut self.docs[self.active];
        set_paint(&mut tab.doc, id, extra, paint);
        tab.dirty = true;
        tab.touch();
    }

    /// Ends a handle drag: the stops back in order.
    pub(crate) fn release_grad_handle(&mut self) {
        let Some(tab) = self.docs.get(self.active) else { return };
        let Some(ef) = edited_fill(tab, self.look_sel) else { return };
        let mut paint = ef.paint.clone();
        if let Some(g) = paint.gradient_mut() {
            g.stops.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
        }
        if paint != ef.paint {
            let tab = &mut self.docs[self.active];
            set_paint(&mut tab.doc, ef.id, ef.extra, paint);
            tab.touch();
        }
    }

    /// A double click on the gradient's line adds a stop there, with the colour it had.
    pub(crate) fn add_grad_stop(&mut self, pos: Pos2, color: Option<Rgba>) -> bool {
        let Some((id, extra, t)) = self.grad_line_at(pos) else { return false };
        let Some(ef) = self.docs.get(self.active).and_then(|tb| edited_fill(tb, self.look_sel)) else { return false };
        let mut paint = ef.paint.clone();
        let Some(g) = paint.gradient_mut() else { return false };
        let c = color.unwrap_or_else(|| g.color_at(t as f32));
        g.stops.push((t as f32, c));
        g.stops.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
        self.edit("Añadir color al degradado", |tb| set_paint(&mut tb.doc, id, extra, paint));
        true
    }

    /// Gives a stop of the gradient a colour (a colour dropped on it).
    pub(crate) fn set_grad_stop(&mut self, id: u64, extra: Option<usize>, i: usize, c: Rgba) {
        let Some(ef) = self.docs.get(self.active).and_then(|tb| edited_fill(tb, self.look_sel)).filter(|e| e.id == id && e.extra == extra) else { return };
        let mut paint = ef.paint.clone();
        let Some(g) = paint.gradient_mut() else { return };
        if let Some(s) = g.stops.get_mut(i) {
            s.1 = c;
        }
        self.edit("Color del degradado", |tb| set_paint(&mut tb.doc, id, extra, paint));
    }

    /// Draws the gradient's line, ends and stops over the canvas (Gradient tool).
    pub(crate) fn paint_grad_handles(&self, painter: &egui::Painter, hover: Option<Pos2>) {
        let Some((_, s, e, stops)) = self.grad_screen() else { return };
        let hot = hover.and_then(|p| self.grad_hit(p));
        let dark = Color32::from_rgb(0x1D, 0x1D, 0x1F);
        painter.line_segment([s, e], Stroke::new(3.0, Color32::WHITE));
        painter.line_segment([s, e], Stroke::new(1.0, dark));
        let c32 = |c: Rgba| {
            let [r, g, b, _] = c.to_u8();
            Color32::from_rgb(r, g, b)
        };
        let last = stops.len().saturating_sub(1);
        for (i, (_, c, p)) in stops.iter().enumerate() {
            if i == 0 || i == last {
                continue;
            }
            let on = hot == Some(GradPart::Stop(i));
            painter.circle_filled(*p, if on { 6.5 } else { 5.5 }, Color32::WHITE);
            painter.circle_filled(*p, if on { 5.0 } else { 4.0 }, c32(*c));
            painter.circle_stroke(*p, if on { 6.5 } else { 5.5 }, Stroke::new(1.0, dark));
        }
        let first = stops.first().map(|x| x.1).unwrap_or(Rgba::BLACK);
        let lastc = stops.last().map(|x| x.1).unwrap_or(Rgba::WHITE);
        for (p, c, part) in [(s, first, GradPart::Start), (e, lastc, GradPart::End)] {
            let on = hot == Some(part);
            let r = egui::Rect::from_center_size(p, egui::vec2(if on { 13.0 } else { 11.0 }, if on { 13.0 } else { 11.0 }));
            painter.rect_filled(r, 2.0, Color32::WHITE);
            painter.rect_filled(r.shrink(2.0), 1.0, c32(c));
            painter.rect_stroke(r, 2.0, Stroke::new(1.0, dark), egui::StrokeKind::Outside);
        }
    }
}
