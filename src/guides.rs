//! Guides (líneas guía): lines across a Lienzo that never print — horizontal, vertical or
//! inclined (turned about their centre point), free or locked. Each Lienzo's guides show across
//! the part of the board nearest it (past its edges up to halfway to its neighbours), so the
//! guides of Lienzos side by side never lie one on top of another. They are dragged out of the
//! rulers and moved with the selection (an inclined one parallel to itself, as CorelDRAW moves its
//! guidelines); a double click puts one in rotation mode (its centre point, and a rotation handle
//! on each side of it; ⇧ turns it in steps of 15°); a right click opens its own menu; the guides'
//! editor (a tab beside Estilos in the right bar) lists the Lienzo's guides and edits the chosen
//! one; «Crear guías a partir de objetos» lays guides along the chosen objects.

use crate::app::{App, DocTab};
use crate::menus::{Action, MItem};
use crate::model::*;
use crate::theme::Tip;
use crate::tools::{Drag, Tool};
use eframe::egui::{self, Align2, Color32, CornerRadius, FontId, Pos2, Rect, RichText, Sense, Shape, Stroke, Vec2};
use kurbo::{Affine, ParamCurve, Point};

/// Under this many degrees from horizontal or vertical a guide is straight.
const STRAIGHT: f64 = 1e-6;
/// The colour of a guide being edited (turned on the Lienzo, or chosen in the editor), with its
/// centre point and handles.
const EDITING: Color32 = Color32::from_rgb(0xFF, 0x3B, 0x30);
/// How far the rotation handles sit from the centre point (screen points).
const HANDLE_OUT: f32 = 64.0;

/// An angle in degrees brought into 0..180 (a line's angle repeats every half turn).
fn norm_deg(d: f64) -> f64 {
    let a = d.rem_euclid(180.0);
    if 180.0 - a < STRAIGHT {
        0.0
    } else {
        a
    }
}

impl Guide {
    /// A horizontal (y = `pos`) or vertical (x = `pos`) guide.
    pub fn new(vertical: bool, pos: f64) -> Guide {
        Guide { vertical, pos, angle: 0.0, at: 0.0, locked: false }
    }
    /// The guide through `p` (its centre point) at `deg` degrees, counter-clockwise as seen (0
    /// horizontal, 90 vertical): straight at 0 and 90, else turned from the nearer of the two.
    pub fn through(p: Point, deg: f64) -> Guide {
        let a = norm_deg(deg);
        let (vertical, angle) = if a <= 45.0 {
            (false, a)
        } else if a <= 135.0 {
            (true, a - 90.0)
        } else {
            (false, a - 180.0)
        };
        let angle = if angle.abs() < STRAIGHT { 0.0 } else { angle };
        if vertical {
            Guide { vertical, pos: p.x, angle, at: p.y, locked: false }
        } else {
            Guide { vertical, pos: p.y, angle, at: p.x, locked: false }
        }
    }
    pub fn inclined(&self) -> bool {
        self.angle != 0.0
    }
    /// 0 horizontal, 1 vertical, 2 inclined.
    pub fn kind(&self) -> usize {
        if self.inclined() {
            2
        } else {
            self.vertical as usize
        }
    }
    pub fn kind_name(&self) -> &'static str {
        ["Horizontal", "Vertical", "Inclinada"][self.kind()]
    }
    /// Its angle as seen, 0..180 (0 horizontal, 90 vertical).
    pub fn deg(&self) -> f64 {
        norm_deg(if self.vertical { 90.0 } else { 0.0 } + self.angle)
    }
    /// Its centre point on the page.
    pub fn center(&self) -> Point {
        if self.vertical {
            Point::new(self.pos, self.at)
        } else {
            Point::new(self.at, self.pos)
        }
    }
    /// Its direction on the page (y down), of length 1.
    pub fn dir(&self) -> kurbo::Vec2 {
        if !self.inclined() {
            return if self.vertical { kurbo::Vec2::new(0.0, 1.0) } else { kurbo::Vec2::new(1.0, 0.0) };
        }
        let r = self.deg().to_radians();
        kurbo::Vec2::new(r.cos(), -r.sin())
    }
    /// How far `p` is from it.
    pub fn dist(&self, p: Point) -> f64 {
        (p - self.center()).cross(self.dir()).abs()
    }
    /// Its point nearest to `p`.
    pub fn nearest(&self, p: Point) -> Point {
        let (c, d) = (self.center(), self.dir());
        c + d * (p - c).dot(d)
    }
    /// The same guide with its centre point at `p` (moved there, parallel to itself).
    pub fn moved_to(&self, p: Point) -> Guide {
        Guide { locked: self.locked, ..Guide::through(p, self.deg()) }
    }
    /// Whether two guides are one line (wherever their centre points are).
    pub fn same_line(&self, o: &Guide) -> bool {
        let dd = (self.deg() - o.deg()).abs();
        (dd < 1e-6 || 180.0 - dd < 1e-6) && self.dist(o.center()) < 1e-6
    }
    /// The guide where `a` (a change of the whole Lienzo: moved, scaled, cropped) puts it.
    pub fn transformed(&self, a: Affine) -> Guide {
        let c = a * self.center();
        let d = a * (self.center() + self.dir()) - c;
        Guide { locked: self.locked, ..Guide::through(c, (-d.y).atan2(d.x).to_degrees()) }
    }
}

/// The stretch of the line through `c` along `d` (between `t0` and `t1` along it) inside `r`.
fn clip(c: Point, d: kurbo::Vec2, r: kurbo::Rect, t0: f64, t1: f64) -> Option<(Point, Point)> {
    let (mut lo, mut hi) = (t0, t1);
    for (dv, a, b) in [(d.x, r.x0 - c.x, r.x1 - c.x), (d.y, r.y0 - c.y, r.y1 - c.y)] {
        if dv.abs() < 1e-12 {
            if a > 0.0 || b < 0.0 {
                return None;
            }
        } else {
            let (u, v) = (a / dv, b / dv);
            lo = lo.max(u.min(v));
            hi = hi.min(u.max(v));
        }
    }
    (lo < hi).then(|| (c + d * lo, c + d * hi))
}

/// The part of the board (page units) the guides of Lienzo `page` cross: past the Lienzo up to
/// halfway to its neighbours, and on without end where it has none.
pub(crate) fn guide_zone(tab: &DocTab, page: usize) -> kurbo::Rect {
    let o = tab.origins();
    let pages = tab.pages();
    let (Some(p), Some(op)) = (pages.get(page), o.get(page).copied()) else { return kurbo::Rect::ZERO };
    let me = kurbo::Rect::new(op.x, op.y, op.x + p.w, op.y + p.h);
    const FAR: f64 = 1.0e7;
    let (mut x0, mut y0, mut x1, mut y1) = (me.x0 - FAR, me.y0 - FAR, me.x1 + FAR, me.y1 + FAR);
    for (i, q) in pages.iter().enumerate() {
        let Some(oq) = o.get(i).copied().filter(|_| i != page) else { continue };
        let r = kurbo::Rect::new(oq.x, oq.y, oq.x + q.w, oq.y + q.h);
        if r.y0 < me.y1 && r.y1 > me.y0 {
            if r.x0 >= me.x1 - 1e-6 {
                x1 = x1.min((me.x1 + r.x0) / 2.0);
            } else if r.x1 <= me.x0 + 1e-6 {
                x0 = x0.max((r.x1 + me.x0) / 2.0);
            }
        }
        if r.x0 < me.x1 && r.x1 > me.x0 {
            if r.y0 >= me.y1 - 1e-6 {
                y1 = y1.min((me.y1 + r.y0) / 2.0);
            } else if r.y1 <= me.y0 + 1e-6 {
                y0 = y0.max((r.y1 + me.y0) / 2.0);
            }
        }
    }
    kurbo::Rect::new(x0 - op.x, y0 - op.y, x1 - op.x, y1 - op.y)
}

/// Where guide `g` shows on screen: its stretch inside `zone` (page units, see `guide_zone`)
/// through `a` (page to screen), inside `view`.
pub(crate) fn guide_on_screen(a: Affine, g: &Guide, zone: kurbo::Rect, view: Rect) -> Option<(Pos2, Pos2)> {
    let (s, e) = clip(g.center(), g.dir(), zone, f64::NEG_INFINITY, f64::INFINITY)?;
    let (s, e) = (a * s, a * e);
    let len = (e - s).hypot();
    if len < 1e-9 {
        return None;
    }
    let v = kurbo::Rect::new(view.left() as f64 - 4.0, view.top() as f64 - 4.0, view.right() as f64 + 4.0, view.bottom() as f64 + 4.0);
    let (p, q) = clip(s, (e - s) / len, v, 0.0, len)?;
    Some((Pos2::new(p.x as f32, p.y as f32), Pos2::new(q.x as f32, q.y as f32)))
}

/// How far `p` is from the segment `a`–`b` (screen points).
pub(crate) fn seg_dist(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let d = b - a;
    let l2 = d.length_sq();
    let t = if l2 < 1e-9 { 0.0 } else { ((p - a).dot(d) / l2).clamp(0.0, 1.0) };
    p.distance(a + d * t)
}

/// A number for the editor's list: up to two decimals, without trailing zeros.
fn num(v: f64) -> String {
    let s = format!("{v:.2}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" {
        "0".into()
    } else {
        s.to_string()
    }
}

/// The guides a chosen object gives: a straight line its own (through its middle, at its angle);
/// anything else one along each edge of its box (left, right, top, bottom).
pub(crate) fn guides_for(n: &Node) -> Vec<Guide> {
    if let Some((a, b)) = straight_line(n) {
        let d = b - a;
        return vec![Guide::through(a.midpoint(b), (-d.y).atan2(d.x).to_degrees())];
    }
    let Some(r) = n.box_page_bounds() else { return vec![] };
    let (cx, cy) = (r.center().x, r.center().y);
    vec![Guide { at: cy, ..Guide::new(true, r.x0) }, Guide { at: cy, ..Guide::new(true, r.x1) }, Guide { at: cx, ..Guide::new(false, r.y0) }, Guide { at: cx, ..Guide::new(false, r.y1) }]
}

/// A path of one straight stretch (a line), as its two ends on the page in the order drawn.
fn straight_line(n: &Node) -> Option<(Point, Point)> {
    let Kind::Shape(s) = &n.kind else { return None };
    if !matches!(s.geom, Geom::Path(_)) {
        return None;
    }
    let b = s.xf.a() * s.geom.to_bez();
    let moves = b.elements().iter().filter(|el| matches!(el, kurbo::PathEl::MoveTo(_))).count();
    // A closing stretch of no length (a path closed on itself) doesn't count.
    let segs: Vec<kurbo::PathSeg> = b.segments().filter(|sg| sg.start().distance(sg.end()) > 1e-9 || !matches!(sg, kurbo::PathSeg::Line(_))).collect();
    if moves != 1 || segs.len() != 1 {
        return None;
    }
    let (a, z) = (segs[0].start(), segs[0].end());
    let len = a.distance(z);
    if len < 1e-6 {
        return None;
    }
    let dir = (z - a) / len;
    let off = |p: Point| (p - a).cross(dir).abs();
    let tol = 1e-6 * len.max(1.0);
    let straight = match segs[0] {
        kurbo::PathSeg::Line(_) => true,
        kurbo::PathSeg::Quad(q) => off(q.p1) < tol,
        kurbo::PathSeg::Cubic(c) => off(c.p1) < tol && off(c.p2) < tol,
    };
    straight.then_some((a, z))
}

/// What a guide's own menu does (Lienzo, guide).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GuideCmd {
    Edit,
    Delete,
    Lock,
    Unlock,
}

/// A guide in rotation mode: its Lienzo, its place in the Lienzo's list, the guide as it was
/// last seen (the mode ends when the guide changes some other way) and its centre point.
#[derive(Clone, Copy, Debug)]
pub struct Turn {
    pub page: usize,
    pub index: usize,
    pub g: Guide,
    pub pivot: Point,
}

/// The guides' editor and the guide being turned on the Lienzo.
#[derive(Default)]
pub struct GuideUi {
    /// The editor is open: its tab shows beside Estilos.
    pub editor: bool,
    /// The guide chosen in the editor (Lienzo, guide).
    pub chosen: Option<(usize, usize)>,
    pub turn: Option<Turn>,
    /// The guide under the pointer when the Lienzo's menu was asked for.
    pub menu: Option<(usize, usize)>,
}

/// Puts `new` in place of guide `index` of Lienzo `page` (it keeps its lock), and with `all` in
/// place of the same guide (`old`) on the other Lienzos.
fn set_guide(t: &mut DocTab, page: usize, index: usize, old: Guide, new: Guide, all: bool) {
    for (pi, pg) in t.pages_mut().iter_mut().enumerate() {
        if pi == page {
            if let Some(g) = pg.guides.get_mut(index) {
                *g = Guide { locked: g.locked, ..new };
            }
        } else if all {
            for g in pg.guides.iter_mut().filter(|g| !g.locked && g.same_line(&old)) {
                *g = Guide { locked: false, ..new };
            }
        }
    }
}

/// Takes guide `index` of Lienzo `page` away (with `all`, the same guide on every Lienzo).
fn remove_guide(t: &mut DocTab, page: usize, index: usize, all: bool) {
    let Some(old) = t.pages().get(page).and_then(|p| p.guides.get(index)).copied() else { return };
    for (pi, pg) in t.pages_mut().iter_mut().enumerate() {
        if pi == page {
            if index < pg.guides.len() {
                pg.guides.remove(index);
            }
        } else if all {
            pg.guides.retain(|g| !g.same_line(&old));
        }
    }
}

impl App {
    /// The guide of Lienzo `page` at `index`.
    fn guide(&self, page: usize, index: usize) -> Option<Guide> {
        self.tab()?.pages().get(page)?.guides.get(index).copied()
    }

    /// The guide in rotation mode, while it can be turned (with the selection, guides shown,
    /// unlocked and as it was).
    pub(crate) fn turn_active(&self) -> Option<Turn> {
        let t = self.guide_ui.turn?;
        if !self.settings.guides || self.tool() != Tool::Move {
            return None;
        }
        let g = self.guide(t.page, t.index)?;
        (g.same_line(&t.g) && !g.locked).then_some(t)
    }

    /// The guide chosen in the editor while its tab shows.
    fn editor_choice(&self) -> Option<(usize, usize)> {
        (self.guide_ui.editor && self.left_tab == 3 && self.settings.left_open).then_some(self.guide_ui.chosen).flatten()
    }

    /// The guides of every Lienzo (and of their masters) in dashes, each across the part of the
    /// board nearest its Lienzo; the one being edited in its own colour.
    pub(crate) fn paint_guides(&self, painter: &egui::Painter, view: Rect, color: Color32) {
        let Some(tab) = self.tab() else { return };
        let turning = self.turn_active().map(|t| (t.page, t.index));
        let chosen = self.editor_choice();
        let v = kurbo::Rect::new(view.left() as f64, view.top() as f64, view.right() as f64, view.bottom() as f64);
        for (pi, p) in tab.pages().iter().enumerate() {
            let a = crate::canvas::xf_to_screen(tab, view, pi);
            let zone = guide_zone(tab, pi);
            if a.transform_rect_bbox(zone).intersect(v).area() <= 0.0 {
                continue;
            }
            let master = if tab.masters_view { None } else { p.master.and_then(|m| tab.doc.masters.get(m)) };
            let own = p.guides.iter().enumerate().map(|(i, g)| (Some(i), g));
            for (i, g) in own.chain(master.into_iter().flat_map(|m| m.guides.iter()).map(|g| (None, g))) {
                let Some((s, e)) = guide_on_screen(a, g, zone, view) else { continue };
                let hot = i.is_some_and(|i| turning == Some((pi, i)) || chosen == Some((pi, i)));
                // The dashes keep their place on the page while the view scrolls.
                let anchor = a * g.nearest(Point::ZERO);
                let u = (e - s).normalized();
                let along = (s.x - anchor.x as f32) * u.x + (s.y - anchor.y as f32) * u.y;
                let off = (-along).rem_euclid(10.0);
                painter.extend(Shape::dashed_line_with_offset(&[s, e], Stroke::new(if hot { 1.5 } else { 1.0 }, if hot { EDITING } else { color }), &[6.0], &[4.0], off));
            }
        }
    }

    /// The centre point and the two rotation handles of the guide in rotation mode (screen).
    fn turn_points(&self, t: &Turn) -> Option<(Pos2, [Pos2; 2])> {
        let tab = self.tab()?;
        let a = crate::canvas::xf_to_screen(tab, self.canvas_rect, t.page);
        let c = a * t.pivot;
        let d = a * (t.pivot + t.g.dir()) - c;
        let u = d / d.hypot().max(1e-9);
        let cp = Pos2::new(c.x as f32, c.y as f32);
        let uv = Vec2::new(u.x as f32, u.y as f32);
        Some((cp, [cp + uv * HANDLE_OUT, cp - uv * HANDLE_OUT]))
    }

    /// Rotation mode on the Lienzo: the guide's centre point (CorelDRAW's centre of rotation) and
    /// a rotation handle on the guide on each side of it.
    pub(crate) fn paint_guide_turn(&self, painter: &egui::Painter) {
        let Some(t) = self.turn_active() else { return };
        let Some((c, hs)) = self.turn_points(&t) else { return };
        let white = Color32::WHITE;
        painter.circle_filled(c, 6.5, white.gamma_multiply(0.9));
        painter.circle_stroke(c, 5.0, Stroke::new(1.5, EDITING));
        painter.circle_filled(c, 1.6, EDITING);
        let u = (hs[0] - c).normalized();
        let n = Vec2::new(-u.y, u.x);
        for d in [u, n] {
            painter.line_segment([c - d * 9.5, c - d * 5.0], Stroke::new(1.2, EDITING));
            painter.line_segment([c + d * 5.0, c + d * 9.5], Stroke::new(1.2, EDITING));
        }
        for h in hs {
            painter.circle_filled(h, 7.5, white);
            painter.circle_stroke(h, 7.5, Stroke::new(1.5, EDITING));
            turn_glyph(painter, h, n, 4.2, EDITING);
        }
        // Over a handle (or turning) the pointer is a turning arrow; over the centre point, a move.
        let hover = painter.ctx().input(|i| i.pointer.hover_pos());
        if let Some(p) = hover.filter(|p| self.canvas_rect.contains(*p)) {
            if matches!(self.drag, Drag::GuideTurn { .. }) || hs.iter().any(|h| h.distance(p) <= 10.0) {
                painter.ctx().set_cursor_icon(egui::CursorIcon::None);
                let out = (p - c).normalized();
                turn_glyph(painter, p, if out.length() > 0.5 { out } else { n }, 8.5, EDITING);
            } else if c.distance(p) <= 8.0 || matches!(self.drag, Drag::GuidePivot { .. }) {
                painter.ctx().set_cursor_icon(egui::CursorIcon::Move);
            }
        }
    }

    /// A press while a guide is in rotation mode: on its centre point it slides it along the
    /// guide, on a handle it turns the guide; on the guide itself it lets the press move it; any
    /// other press ends the rotation mode. True when the press was taken.
    pub(crate) fn guide_turn_press(&mut self, pos: Pos2, mods: egui::Modifiers) -> bool {
        if self.guide_ui.turn.is_none() {
            return false;
        }
        let Some(t) = self.turn_active() else {
            self.guide_ui.turn = None;
            return false;
        };
        let Some((c, hs)) = self.turn_points(&t) else { return false };
        if c.distance(pos) <= 8.0 {
            self.drag = Drag::GuidePivot { page: t.page, index: t.index };
            return true;
        }
        if hs.iter().any(|h| h.distance(pos) <= 10.0) {
            let p = self.to_page(t.page, pos);
            let start = (-(p.y - t.pivot.y)).atan2(p.x - t.pivot.x).to_degrees();
            let all = mods.alt || self.tab().is_some_and(|tab| tab.doc.look.guides_all);
            self.drag = Drag::GuideTurn { page: t.page, index: t.index, pivot: t.pivot, cur: t.g, from: t.g.deg(), start, all, moved: false };
            return true;
        }
        if self.guide_at(pos) == Some((t.page, t.index)) {
            return false;
        }
        self.guide_ui.turn = None;
        false
    }

    /// A press with the selection on a guide: it is moved (on every Lienzo with ⌥ or when the
    /// page options link them); a locked guide stays (the press goes to what's under it).
    pub(crate) fn guide_press(&mut self, pos: Pos2, mods: egui::Modifiers) -> bool {
        let Some((page, index)) = self.guide_at(pos) else { return false };
        let Some(g) = self.guide(page, index) else { return false };
        if g.locked {
            return false;
        }
        let all = mods.alt || self.tab().is_some_and(|t| t.doc.look.guides_all);
        let grab = self.to_page(page, pos);
        self.guide_ui.chosen = Some((page, index));
        self.drag = Drag::Guide { page, index, cur: g, grab, all, moved: false };
        true
    }

    /// A double click on a guide with the selection: its rotation mode (its centre point where
    /// it was clicked). True when a guide was there.
    pub(crate) fn guide_double_click(&mut self, pos: Pos2) -> bool {
        let Some((page, index)) = self.guide_at(pos) else { return false };
        let Some(g) = self.guide(page, index) else { return false };
        if g.locked {
            let now = self.graph.now;
            self.notify("Esta guía está bloqueada: desbloquéala con su menú (clic derecho) o en el editor de guías.", now);
            return true;
        }
        let p = self.to_page(page, pos);
        self.guide_ui.turn = Some(Turn { page, index, g, pivot: g.nearest(p) });
        self.guide_ui.chosen = Some((page, index));
        true
    }

    /// The drags of guides: moved (parallel), turned by a handle, or the centre point slid along
    /// the guide. True when the drag is one of them.
    pub(crate) fn guide_drag_to(&mut self, pos: Pos2, mods: egui::Modifiers) -> bool {
        let ai = self.active;
        match self.drag {
            Drag::Guide { page, index, cur, grab, all, moved } => {
                let p = self.to_page(page, pos);
                let tab = &self.docs[ai];
                let tol = 6.0 / tab.zoom;
                let new = if cur.inclined() {
                    // Parallel to itself, through the point it was taken by (snapped as the rulers'
                    // zero is).
                    let (q, _) = crate::tools::snap_point(tab, page, p, tol, &[]);
                    cur.moved_to(cur.center() + (q - grab))
                } else {
                    // It snaps to everything else that snaps (not to itself).
                    let (xs, ys) = crate::tools::snap_lines(tab, page, &[]);
                    let raw = if cur.vertical { p.x } else { p.y };
                    let pos = (if cur.vertical { xs } else { ys }).into_iter().filter(|c| (c - cur.pos).abs() > 1e-9 && (c - raw).abs() <= tol).min_by(|a, b| (a - raw).abs().total_cmp(&(b - raw).abs())).unwrap_or(raw);
                    Guide { pos, ..cur }
                };
                let mut moved = moved;
                let mut grab = grab;
                let mut cur = cur;
                if !new.same_line(&cur) {
                    let tab = &mut self.docs[ai];
                    if !moved {
                        tab.snapshot("Mover guía");
                        moved = true;
                    }
                    set_guide(tab, page, index, cur, new, all);
                    tab.touch();
                    if let Some(t) = self.guide_ui.turn.as_mut().filter(|t| t.page == page && t.index == index) {
                        t.pivot = new.nearest(t.pivot);
                        t.g = new;
                    }
                    if cur.inclined() {
                        grab += new.center() - cur.center();
                    }
                    cur = new;
                }
                self.drag = Drag::Guide { page, index, cur, grab, all, moved };
                true
            }
            Drag::GuideTurn { page, index, pivot, cur, from, start, all, moved } => {
                let p = self.to_page(page, pos);
                let ang = (-(p.y - pivot.y)).atan2(p.x - pivot.x).to_degrees();
                let mut deg = from + (ang - start);
                if mods.shift {
                    deg = (deg / 15.0).round() * 15.0;
                }
                let new = Guide::through(pivot, deg);
                let mut moved = moved;
                let mut cur = cur;
                if !new.same_line(&cur) {
                    let tab = &mut self.docs[ai];
                    if !moved {
                        tab.snapshot("Girar guía");
                        moved = true;
                    }
                    set_guide(tab, page, index, cur, new, all);
                    tab.touch();
                    if let Some(t) = self.guide_ui.turn.as_mut().filter(|t| t.page == page && t.index == index) {
                        t.g = new;
                        t.pivot = pivot;
                    }
                    cur = new;
                }
                self.hint = format!("Ángulo {}°", num(cur.deg()));
                self.drag = Drag::GuideTurn { page, index, pivot, cur, from, start, all, moved };
                true
            }
            Drag::GuidePivot { page, index } => {
                let p = self.to_page(page, pos);
                let Some(g) = self.guide(page, index) else { return true };
                let tab = &self.docs[ai];
                // Snapped (objects, guides, the Lienzo's edges and margins), then onto the guide:
                // where the line across or down it snapped to meets the guide, else the guide's
                // point nearest the pointer.
                let (_, lines) = crate::tools::snap_point(tab, page, p, 6.0 / tab.zoom, &[]);
                let (c, d) = (g.center(), g.dir());
                let mut at = g.nearest(p);
                for (across, v) in lines {
                    let dv = if across { d.x } else { d.y };
                    if dv.abs() > 1e-9 {
                        at = c + d * ((v - if across { c.x } else { c.y }) / dv);
                        break;
                    }
                }
                if let Some(t) = self.guide_ui.turn.as_mut() {
                    t.pivot = at;
                }
                true
            }
            _ => false,
        }
    }

    /// The end of a guide's drag: a guide dropped outside the Lienzo's view (on a ruler) goes
    /// away. True when the drag was a guide's.
    pub(crate) fn guide_release(&mut self, pos: Pos2) -> bool {
        match std::mem::replace(&mut self.drag, Drag::None) {
            Drag::Guide { page, index, cur, all, moved, .. } => {
                if !self.canvas_rect.contains(pos) {
                    let tab = &mut self.docs[self.active];
                    if !moved {
                        tab.snapshot("Mover guía");
                    }
                    if tab.pages().get(page).and_then(|p| p.guides.get(index)).is_some_and(|g| g.same_line(&cur)) {
                        remove_guide(tab, page, index, all);
                    }
                    tab.touch();
                    self.guide_removed(page, index);
                }
                true
            }
            Drag::GuideTurn { .. } => {
                self.hint.clear();
                true
            }
            Drag::GuidePivot { .. } => true,
            other => {
                self.drag = other;
                false
            }
        }
    }

    /// After guide `index` of Lienzo `page` went away: the editor's choice follows the guides
    /// after it, and the rotation mode ends.
    fn guide_removed(&mut self, page: usize, index: usize) {
        match self.guide_ui.chosen {
            Some((p, i)) if p == page && i == index => self.guide_ui.chosen = None,
            Some((p, i)) if p == page && i > index => self.guide_ui.chosen = Some((p, i - 1)),
            _ => {}
        }
        if self.guide_ui.turn.is_some_and(|t| t.page == page && t.index >= index) {
            self.guide_ui.turn = None;
        }
    }

    /// A guide's own menu (a right click on it): edit it in the guides' editor, delete it, lock or
    /// unlock it (each dimmed when it can't act). True when the menu was for a guide.
    pub(crate) fn guide_menu(&mut self, ui: &mut egui::Ui) -> bool {
        let Some((page, index)) = self.guide_ui.menu else { return false };
        let Some(g) = self.guide(page, index) else { return false };
        let item = |label: &str, cmd: GuideCmd, enabled: bool| MItem::Act { label: label.into(), act: Action::GuideCmd(page, index, cmd), key: None, checked: None, enabled };
        let items = vec![item("Editar guía", GuideCmd::Edit, true), MItem::Sep, item("Borrar", GuideCmd::Delete, true), item("Bloquear", GuideCmd::Lock, !g.locked), item("Desbloquear", GuideCmd::Unlock, g.locked)];
        let mut chosen = None;
        crate::menus::draw_menu_items(ui, &items, &mut chosen);
        if let Some(act) = chosen {
            let ctx = ui.ctx().clone();
            self.action(act, &ctx);
        }
        true
    }

    /// What a guide's menu (or the editor) asks of guide `index` of Lienzo `page`.
    pub(crate) fn guide_cmd(&mut self, page: usize, index: usize, cmd: GuideCmd) {
        let Some(old) = self.guide(page, index) else { return };
        let all = self.tab().is_some_and(|t| t.doc.look.guides_all);
        match cmd {
            GuideCmd::Edit => {
                if let Some(t) = self.tab_mut() {
                    t.page = page;
                }
                self.open_guide_editor(Some((page, index)));
            }
            GuideCmd::Delete => {
                self.edit("Borrar guía", |t| remove_guide(t, page, index, all));
                self.guide_removed(page, index);
            }
            GuideCmd::Lock | GuideCmd::Unlock => {
                let lock = cmd == GuideCmd::Lock;
                self.edit(if lock { "Bloquear guía" } else { "Desbloquear guía" }, |t| {
                    for (pi, pg) in t.pages_mut().iter_mut().enumerate() {
                        for (i, g) in pg.guides.iter_mut().enumerate() {
                            if (pi == page && i == index) || (all && pi != page && g.same_line(&old)) {
                                g.locked = lock;
                            }
                        }
                    }
                });
            }
        }
    }

    /// «Editar líneas guía»: the guides' editor, in its tab beside Estilos (with `chosen` picked).
    pub(crate) fn open_guide_editor(&mut self, chosen: Option<(usize, usize)>) {
        self.guide_ui.editor = true;
        if chosen.is_some() {
            self.guide_ui.chosen = chosen;
        }
        self.left_tab = 3;
        self.settings.left_open = true;
    }

    /// «Crear guías a partir de objetos»: a straight line gives a guide along it (at its angle);
    /// any other object one along each edge of its box.
    pub(crate) fn guides_from_objects(&mut self, now: f64) {
        let Some(tab) = self.tab() else { return };
        let mut made: Vec<(usize, Guide)> = vec![];
        for n in tab.selected() {
            let Some(page) = tab.page_of(n.id) else { continue };
            for g in guides_for(n) {
                if !made.iter().any(|(p, h)| *p == page && h.same_line(&g)) {
                    made.push((page, g));
                }
            }
        }
        if made.is_empty() {
            self.notify("Elige un objeto: sus guías siguen una línea recta o los bordes de su caja.", now);
            return;
        }
        let all = tab.doc.look.guides_all;
        let mut last = None;
        self.edit("Crear guías a partir de objetos", |t| {
            let n = t.pages().len();
            for (page, g) in &made {
                for pi in (0..n).filter(|pi| all || pi == page) {
                    let pg = &mut t.pages_mut()[pi];
                    if !pg.guides.iter().any(|h| h.same_line(g)) {
                        pg.guides.push(*g);
                        if pi == *page {
                            last = Some((pi, pg.guides.len() - 1));
                        }
                    }
                }
            }
        });
        if last.is_some() {
            self.guide_ui.chosen = last;
        }
    }

    /// The guides' editor (its tab beside Estilos): the Lienzo's guides, the chosen one's place
    /// and angle, adding, deleting and locking them, their colour and whether they go to every
    /// Lienzo.
    pub(crate) fn guide_editor(&mut self, ui: &mut egui::Ui) {
        use crate::theme::section;
        let pal = self.pal;
        let mut close = false;
        ui.horizontal(|ui| {
            ui.label(RichText::new("Líneas guía").font(crate::theme::semibold(13.0)).color(pal.ink));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                // Pixelmator's close button: a small circle with ×.
                let (r, resp) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::click());
                let fill = if resp.hovered() {
                    pal.hover
                } else if pal.dark {
                    Color32::from_white_alpha(18)
                } else {
                    Color32::from_black_alpha(14)
                };
                ui.painter().circle_filled(r.center(), 8.0, fill);
                crate::icons::paint(ui, "x", Rect::from_center_size(r.center(), Vec2::splat(10.0)), if resp.hovered() { pal.ink } else { pal.muted });
                close = resp.tip("Cerrar el editor de guías").clicked();
            });
        });
        if close {
            self.guide_ui.editor = false;
            self.left_tab = 0;
            return;
        }
        let Some(tab) = self.tab() else {
            crate::theme::empty_state(ui, &pal, "Ningún documento abierto", "Abre o crea un documento para ver sus guías");
            return;
        };
        let page = tab.page;
        let Some(pg) = tab.pages().get(page).cloned() else { return };
        let (unit, dpi) = (tab.doc.unit, tab.doc.dpi);
        let k = unit.pts(dpi);
        let z = pg.zero();
        let look0 = tab.doc.look;
        let all = look0.guides_all;
        let n_pages = tab.pages().len();
        let title = if tab.masters_view {
            format!("Guías del maestro «{}»", pg.name)
        } else if n_pages > 1 {
            format!("Guías del Lienzo {}", page + 1)
        } else {
            "Guías del Lienzo".to_string()
        };
        let mut chosen = self.guide_ui.chosen.filter(|(p, i)| *p == page && *i < pg.guides.len()).map(|(_, i)| i);
        let mut toggle_lock: Option<usize> = None;
        let mut add: Option<usize> = None;
        let (mut delete, mut delete_all) = (false, false);
        let mut lock: Option<bool> = None;
        let pos_text = |g: &Guide| {
            let c = g.center();
            let (x, y) = (num((c.x - z.x) / k), num((c.y - z.y) / k));
            match g.kind() {
                0 => format!("Y {y} {}", unit.short()),
                1 => format!("X {x} {}", unit.short()),
                _ => format!("X {x} · Y {y} {}", unit.short()),
            }
        };
        section(ui, &pal, &title, None, |ui| {
            if pg.guides.is_empty() {
                crate::theme::empty_state(ui, &pal, "Este Lienzo no tiene guías", "Arrástralas desde las reglas o añádelas aquí");
            }
            for (i, g) in pg.guides.iter().enumerate() {
                let (r, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 32.0), Sense::click());
                let on = chosen == Some(i);
                if on {
                    ui.painter().rect_filled(r, CornerRadius::same(5), pal.accent_soft);
                } else if resp.hovered() {
                    ui.painter().rect_filled(r, CornerRadius::same(5), pal.hover);
                }
                // Its kind, drawn as a short line at its own angle.
                let c = egui::pos2(r.left() + 11.0, r.center().y);
                let d = g.dir();
                let dv = Vec2::new(d.x as f32, d.y as f32) * 6.5;
                ui.painter().line_segment([c - dv, c + dv], Stroke::new(1.6, if on { pal.ink } else { pal.muted }));
                ui.painter().text(egui::pos2(r.left() + 24.0, r.top() + 10.0), Align2::LEFT_CENTER, g.kind_name(), FontId::proportional(12.5), pal.ink);
                ui.painter().text(egui::pos2(r.left() + 24.0, r.top() + 23.0), Align2::LEFT_CENTER, pos_text(g), FontId::proportional(11.0), pal.muted);
                ui.painter().text(egui::pos2(r.right() - 28.0, r.center().y), Align2::RIGHT_CENTER, format!("{}°", num(g.deg())), FontId::proportional(12.0), pal.muted);
                let lr = Rect::from_center_size(egui::pos2(r.right() - 13.0, r.center().y), Vec2::splat(13.0));
                crate::icons::paint(ui, if g.locked { "lock" } else { "lock-open" }, lr, if g.locked { pal.ink } else { pal.faint });
                let lresp = ui.interact(lr.expand(3.0), ui.id().with(("guide-lock", i)), Sense::click()).tip(if g.locked { "Bloqueada: clic para desbloquearla" } else { "Clic para bloquearla" });
                if lresp.clicked() {
                    toggle_lock = Some(i);
                } else if resp.clicked() {
                    chosen = Some(i);
                }
            }
            ui.add_space(4.0);
            crate::theme::section_title(ui, &pal, "Añadir");
            add = row_buttons(ui, &[("Horizontal", true, "Una guía horizontal por el medio del Lienzo"), ("Vertical", true, "Una guía vertical por el medio del Lienzo"), ("Inclinada", true, "Una guía a 45° por el medio del Lienzo")]);
            ui.add_space(2.0);
            match row_buttons(ui, &[("Eliminar", chosen.is_some(), "Elimina la guía elegida"), ("Eliminar todas", !pg.guides.is_empty(), "Elimina todas las guías de este Lienzo")]) {
                Some(0) => delete = true,
                Some(1) => delete_all = true,
                _ => {}
            }
        });
        let cur = chosen.and_then(|i| pg.guides.get(i).copied());
        section(ui, &pal, "Guía elegida", None, |ui| {
            let c = cur.map(|g| g.center()).unwrap_or(Point::ZERO);
            let (mut x, mut y, mut deg) = ((c.x - z.x) / k, (c.y - z.y) / k, cur.map(|g| g.deg()).unwrap_or(0.0));
            let suffix = format!(" {}", unit.short());
            let none = cur.is_none();
            let field = |ui: &mut egui::Ui, v: &mut f64, sfx: &str, tip: &str| {
                let n = crate::units::Num::new(v).speed(0.5).max_decimals(2).suffix(sfx);
                let n = if none { n.custom_formatter(|_, _| "—".into()) } else { n };
                crate::theme::num_field!(ui, v, ui.add(n)).tip(tip).changed()
            };
            // A locked guide stays where it is until it's unlocked.
            let fixed = cur.is_some_and(|g| g.locked);
            let changed = ui
                .add_enabled_ui(!none && !fixed, |ui| {
                    let place = "Su punto central, medido desde el punto cero de las reglas";
                    let a = ui
                        .horizontal(|ui| {
                            ui.label("X");
                            let a = field(ui, &mut x, &suffix, place);
                            ui.label("Y");
                            a | field(ui, &mut y, &suffix, place)
                        })
                        .inner;
                    let b = ui
                        .horizontal(|ui| {
                            ui.label("Ángulo");
                            field(ui, &mut deg, "°", "En grados, en sentido contrario a las agujas del reloj: 0° horizontal, 90° vertical")
                        })
                        .inner;
                    a | b
                })
                .inner;
            if let (true, Some(g), Some(i)) = (changed, cur, chosen) {
                let p = Point::new(x * k + z.x, y * k + z.y);
                let new = Guide { locked: g.locked, ..Guide::through(p, deg) };
                self.live_edit("Guía", |t| set_guide(t, page, i, g, new, all));
            }
            ui.add_space(2.0);
            match row_buttons(ui, &[("Bloquear", cur.is_some_and(|g| !g.locked), "No se puede mover ni girar"), ("Desbloquear", cur.is_some_and(|g| g.locked), "Se puede mover y girar otra vez")]) {
                Some(0) => lock = Some(true),
                Some(1) => lock = Some(false),
                _ => {}
            }
        });
        let mut look = look0;
        section(ui, &pal, "Opciones", None, |ui| {
            ui.horizontal(|ui| {
                let mut col = Rgba::from_u8(look.guide);
                if crate::colorui::edit(ui, &mut col) {
                    look.guide = col.to_u8();
                }
                ui.add(egui::Label::new("Color de las guías").wrap());
            });
            crate::theme::checkbox(ui, &mut look.guides_all, "Guías a todos los Lienzos").tip(crate::keys::os("Las que crees, muevas o borres en un Lienzo lo hacen en todos (también con ⌥)"));
        });
        if look != look0 {
            self.live_edit(if look.guides_all != look0.guides_all { "Guías a todos los Lienzos" } else { "Color de las guías" }, |t| t.doc.look = look);
        }
        self.guide_ui.chosen = chosen.map(|i| (page, i));
        if let Some(i) = toggle_lock {
            let locked = pg.guides.get(i).is_some_and(|g| g.locked);
            self.guide_cmd(page, i, if locked { GuideCmd::Unlock } else { GuideCmd::Lock });
        }
        if let (Some(l), Some(i)) = (lock, chosen) {
            self.guide_cmd(page, i, if l { GuideCmd::Lock } else { GuideCmd::Unlock });
        }
        if let (true, Some(i)) = (delete, chosen) {
            self.edit("Eliminar guía", |t| remove_guide(t, page, i, all));
            self.guide_removed(page, i);
        }
        if delete_all {
            self.edit("Eliminar todas las guías", |t| {
                for (pi, p) in t.pages_mut().iter_mut().enumerate() {
                    if all || pi == page {
                        p.guides.clear();
                    }
                }
            });
            self.guide_ui.chosen = None;
            self.guide_ui.turn = None;
        }
        if let Some(kind) = add {
            // Through the middle of the Lienzo, a step further on while that place is taken.
            let mid = Point::new(pg.w / 2.0, pg.h / 2.0);
            // A whole number of the document's units, about 10 points.
            let step = (10.0 / k).round().max(1.0) * k;
            let mut g = Guide::through(mid, [0.0, 90.0, 45.0][kind.min(2)]);
            for _ in 0..200 {
                if !pg.guides.iter().any(|h| h.same_line(&g)) {
                    break;
                }
                g = g.moved_to(g.center() + if kind == 1 { kurbo::Vec2::new(step, 0.0) } else { kurbo::Vec2::new(0.0, step) });
            }
            let mut idx = None;
            self.edit("Añadir guía", |t| {
                for (pi, p) in t.pages_mut().iter_mut().enumerate() {
                    if pi == page {
                        p.guides.push(g);
                        idx = Some(p.guides.len() - 1);
                    } else if all && !p.guides.iter().any(|h| h.same_line(&g)) {
                        p.guides.push(g);
                    }
                }
            });
            if let Some(i) = idx {
                self.guide_ui.chosen = Some((page, i));
            }
        }
    }
}

/// Buttons of equal width side by side (label, whether it can act, pop-up help): the one clicked.
fn row_buttons(ui: &mut egui::Ui, items: &[(&str, bool, &str)]) -> Option<usize> {
    let gap = 4.0;
    let n = items.len().max(1) as f32;
    let w = ((ui.available_width() - gap * (n - 1.0)) / n).floor().max(40.0);
    let mut hit = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        for (i, (label, on, tip)) in items.iter().enumerate() {
            let b = egui::Button::new(RichText::new(*label).size(12.0)).min_size(Vec2::new(w, 22.0));
            if ui.add_enabled(*on, b).tip(*tip).clicked() {
                hit = Some(i);
            }
        }
    });
    hit
}

/// The turning arrow (an arc with an arrow at each end) across `n`: a rotation handle's, and the
/// pointer's while it turns a guide.
fn turn_glyph(painter: &egui::Painter, c: Pos2, n: Vec2, r: f32, col: Color32) {
    let a0 = n.y.atan2(n.x);
    let arc: Vec<Pos2> = (0..=12).map(|k| a0 - 0.95 + 1.9 * k as f32 / 12.0).map(|a| c + Vec2::new(a.cos(), a.sin()) * r).collect();
    let s = Stroke::new(1.5, col);
    let k = r / 8.5;
    for (tip, a, dir) in [(arc[0], a0 - 0.95, -1.0f32), (arc[12], a0 + 0.95, 1.0)] {
        // The arrow points along the arc, away from its middle.
        let t = Vec2::new(-a.sin(), a.cos()) * dir;
        let nn = Vec2::new(a.cos(), a.sin());
        painter.add(Shape::line(vec![tip - t * 4.0 * k + nn * 3.0 * k, tip, tip - t * 4.0 * k - nn * 3.0 * k], s));
    }
    painter.add(Shape::line(arc, s));
}

impl App {
    /// Checks shown in pictures: PRESSCRAFT_TEST=guiderot (a guide double-clicked, then turned by
    /// a handle), =guidemenu (a guide's menu), =guideeditor (the editor, an inclined guide chosen),
    /// =guideline (a guide made from a slanted line), =guidefont (Font mode's glyphs side by side
    /// with their guides), =guideobjmenu (the Objeto menu as drawn in the window, nothing chosen)
    /// and =guidectx (the menu of a chosen object).
    pub(crate) fn guide_test_step(&mut self, ctx: &egui::Context) {
        let Ok(test) = std::env::var("PRESSCRAFT_TEST") else { return };
        if !matches!(test.as_str(), "guiderot" | "guidemenu" | "guideeditor" | "guideline" | "guidefont" | "guideobjmenu" | "guidectx") {
            return;
        }
        use egui::{Event, Modifiers, PointerButton};
        let f = self.frame_no;
        let button = |pos: Pos2, button: PointerButton, pressed: bool| Event::PointerButton { pos, button, pressed, modifiers: Modifiers::NONE };
        if test == "guidefont" {
            if f == 10 {
                self.open_sample(crate::app::Persona::Font);
                self.set_persona(crate::app::Persona::Font);
            }
            if f == 30 {
                // A few glyphs side by side, with their guides.
                if let Some(t) = self.tab_mut() {
                    t.page = 7.min(t.pages().len().saturating_sub(1));
                    let (r, p) = (t.view_rect, t.page);
                    crate::canvas::fit_page(t, r, p);
                    let z = t.zoom * 0.42;
                    crate::canvas::set_zoom_center(t, z);
                }
            }
            return;
        }
        if f == 15 {
            self.set_tool(Tool::Move);
            if let Some(t) = self.tab_mut() {
                let page = t.page;
                if let Some(p) = t.pages_mut().get_mut(page) {
                    let (w, h) = (p.w, p.h);
                    p.guides.push(Guide { at: h * 0.5, ..Guide::new(true, w * 0.3) });
                    p.guides.push(Guide { at: w * 0.5, ..Guide::new(false, h * 0.18) });
                    p.guides.push(Guide::through(Point::new(w * 0.55, h * 0.55), 30.0));
                    p.guides.push(Guide { locked: true, at: w * 0.5, ..Guide::new(false, h * 0.9) });
                }
                t.touch();
            }
        }
        let Some(page) = self.tab().map(|t| t.page) else { return };
        let screen = |app: &App, p: Point| app.tab().map(|t| crate::canvas::page_to_screen(t, app.canvas_rect, page, p)).unwrap_or(Pos2::ZERO);
        let slanted = self.tab().and_then(|t| t.pages().get(page)).and_then(|p| p.guides.iter().position(|g| g.inclined()));
        match test.as_str() {
            "guiderot" => {
                // A double click on the inclined guide, then its first handle turned 25° further.
                let Some(g) = slanted.and_then(|i| self.guide(page, i)) else { return };
                let at = screen(self, g.center() + g.dir() * 40.0);
                match f {
                    40 => self.pending_events.push(Event::PointerMoved(at)),
                    42 => self.pending_events.push(button(at, PointerButton::Primary, true)),
                    43 => self.pending_events.extend([button(at, PointerButton::Primary, false), button(at, PointerButton::Primary, true), button(at, PointerButton::Primary, false)]),
                    _ => {}
                }
                let Some((c, hs)) = self.guide_ui.turn.and_then(|t| self.turn_points(&t)) else { return };
                let from = ctx.data(|d| d.get_temp::<Pos2>(egui::Id::new("guide-test-handle"))).unwrap_or(hs[0]);
                let arc = |k: f32| {
                    let a = -(25f32.to_radians()) * k;
                    let v = from - c;
                    c + Vec2::new(v.x * a.cos() - v.y * a.sin(), v.x * a.sin() + v.y * a.cos())
                };
                match f {
                    60 => {
                        ctx.data_mut(|d| d.insert_temp(egui::Id::new("guide-test-handle"), hs[0]));
                        self.pending_events.push(Event::PointerMoved(hs[0]));
                    }
                    62 => self.pending_events.push(button(from, PointerButton::Primary, true)),
                    63..=90 => self.pending_events.push(Event::PointerMoved(arc((f - 62) as f32 / 28.0))),
                    92 => self.pending_events.push(button(arc(1.0), PointerButton::Primary, false)),
                    _ => {}
                }
            }
            "guidemenu" => {
                // A right click on the vertical guide.
                let Some(g) = self.guide(page, 0) else { return };
                let at = screen(self, Point::new(g.pos, g.at * 0.7));
                match f {
                    40 => self.pending_events.push(Event::PointerMoved(at)),
                    42 => self.pending_events.push(button(at, PointerButton::Secondary, true)),
                    43 => self.pending_events.push(button(at, PointerButton::Secondary, false)),
                    _ => {}
                }
            }
            "guideeditor" if f == 20 => self.open_guide_editor(slanted.map(|i| (page, i))),
            "guideobjmenu" => {
                // Nothing chosen: «Crear guías a partir de objetos» dimmed, «Editar líneas guía» last.
                if f == 20 {
                    if let Some(t) = self.tab_mut() {
                        t.sel.clear();
                    }
                }
                if f >= 30 {
                    let model = self.menu_model();
                    if let Some((_, items)) = model.iter().find(|(t, _)| t == "Objeto") {
                        let mut chosen = None;
                        egui::Area::new(egui::Id::new("guide-test-menu")).order(egui::Order::Foreground).fixed_pos(egui::pos2(470.0, 40.0)).show(ctx, |ui| {
                            egui::Frame::menu(ui.style()).show(ui, |ui| {
                                ui.set_width(290.0);
                                crate::menus::draw_menu_items(ui, items, &mut chosen);
                            });
                        });
                    }
                }
            }
            "guidectx" => {
                // A right click on the chosen object (its menu ends with «Crear guías a partir de
                // objetos»).
                let Some(at) = self.tab().and_then(|t| t.selected().first().and_then(|n| n.box_page_bounds())).map(|r| screen(self, r.center())) else { return };
                match f {
                    40 => self.pending_events.push(Event::PointerMoved(at)),
                    42 => self.pending_events.push(button(at, PointerButton::Secondary, true)),
                    43 => self.pending_events.push(button(at, PointerButton::Secondary, false)),
                    _ => {}
                }
            }
            "guideline" if f == 20 => {
                // A straight line drawn at a slant and chosen: «Crear guías a partir de objetos».
                let Some(t) = self.tab_mut() else { return };
                let (w, h) = t.pages().get(page).map(|p| (p.w, p.h)).unwrap_or((595.0, 842.0));
                if let Some(p) = t.pages_mut().get_mut(page) {
                    p.guides.retain(|g| !g.inclined());
                }
                let id = t.doc.new_id();
                let line = VPath { subs: vec![SubPath { nodes: vec![PNode::corner(w * 0.12, h * 0.66), PNode::corner(w * 0.78, h * 0.42)], closed: false }] };
                t.insert(page, Node::new(id, "Línea", Kind::Shape(ShapeData { geom: Geom::Path(line), fill: Paint::None, stroke: StrokeStyle::solid(Rgba::hex(0xE4007C), 3.0), xf: Xf::default(), frame: false })));
                t.sel = vec![id];
                self.action(Action::GuidesFromObjects, ctx);
                let chosen = self.guide_ui.chosen;
                self.open_guide_editor(chosen);
            }
            _ => {}
        }
    }
}

/// The checks of --selftest: inclined guides found and snapped to, older documents' guides,
/// guides made from objects, and each glyph's guides once in Font mode.
pub fn self_checks() -> Vec<(String, bool)> {
    let mut out = vec![];
    // Geometry: a guide at 30° through (100, 100).
    let g = Guide::through(Point::new(100.0, 100.0), 30.0);
    let along = Point::new(100.0, 100.0) + g.dir() * 50.0;
    let off = along + kurbo::Vec2::new(-g.dir().y, g.dir().x) * 5.0;
    let geom = g.inclined() && (g.deg() - 30.0).abs() < 1e-9 && g.dist(along) < 1e-9 && (g.dist(off) - 5.0).abs() < 1e-9 && g.nearest(off).distance(along) < 1e-9;
    let v = Guide::through(Point::new(5.0, 7.0), 90.0);
    let straight = !v.inclined() && v.vertical && v.pos == 5.0 && Guide::through(Point::new(5.0, 7.0), 180.0) == Guide { at: 5.0, ..Guide::new(false, 7.0) } && (Guide::through(Point::ZERO, 135.0).angle - 45.0).abs() < 1e-9;
    let moved = g.transformed(Affine::translate((10.0, -20.0)));
    let kept = (moved.deg() - 30.0).abs() < 1e-9 && moved.dist(Point::new(110.0, 80.0)) < 1e-9 && g.same_line(&g.moved_to(along)) && !g.same_line(&moved);
    // On the Lienzo: a click beside the guide finds it, and a point or a box near it snaps onto it.
    let mut doc = crate::sample::sample_document();
    doc.pages[0].guides = vec![g, Guide::new(true, 50.0)];
    let mut tab = DocTab::new(doc, None);
    tab.zoom = 1.0;
    tab.pan = Vec2::ZERO;
    let view = Rect::from_min_size(Pos2::ZERO, Vec2::new(1200.0, 900.0));
    let a = crate::canvas::xf_to_screen(&tab, view, 0);
    let click = a * off.midpoint(along);
    let hit = guide_on_screen(a, &g, guide_zone(&tab, 0), view).is_some_and(|(s, e)| seg_dist(Pos2::new(click.x as f32, click.y as f32), s, e) <= 3.0);
    let opts = crate::tools::SnapOpts { nodes: false, smooth: false, bounds: false, corners: false, centers: false, paths: false, crossings: false, align: false, page: false, margins: false, ..Default::default() };
    let targets = crate::tools::snap_targets(&tab, 0, &[], &opts, false);
    let snapped = targets.snap(along + kurbo::Vec2::new(0.0, 3.0), 6.0, None);
    let snap_ok = g.dist(snapped.at) < 1e-6 && snapped.kind == Some(crate::snapping::SnapKind::Guide);
    let moving = kurbo::Rect::from_center_size(along + kurbo::Vec2::new(0.0, 4.0), (10.0, 10.0));
    let (dv, _, _, kind) = targets.moved_ex(moving, kurbo::Vec2::ZERO, 6.0);
    let m = moving + dv;
    let box_ok = kind == Some(crate::snapping::SnapKind::Guide) && [Point::new(m.x0, m.y0), Point::new(m.x1, m.y0), Point::new(m.x1, m.y1), Point::new(m.x0, m.y1), m.center()].iter().any(|p| g.dist(*p) < 1e-6);
    out.push((format!("guías inclinadas: ángulo y distancia {geom}, rectas a 0° y 90° {straight}, movidas con el Lienzo {kept}, un clic al lado la encuentra {hit}, un punto cerca se ajusta a ella {snap_ok} y una caja también {box_ok}"), geom && straight && kept && hit && snap_ok && box_ok));
    // Documents saved before: guides of only `vertical` and `pos` open as they were; the new ones
    // keep their angle, centre point and lock; straight ones are written as before.
    let old: Option<Page> = serde_json::from_str(r#"{"id":1,"name":"P","w":100.0,"h":80.0,"layers":[],"master":null,"bg":null,"margins":[0.0,0.0,0.0,0.0],"columns":1,"gutter":0.0,"guides":[{"vertical":true,"pos":150.0},{"vertical":false,"pos":40.0}]}"#).ok();
    let old_ok = old.is_some_and(|p| p.guides == vec![Guide::new(true, 150.0), Guide::new(false, 40.0)]);
    let new = Guide { locked: true, ..g };
    let back: Option<Guide> = serde_json::to_string(&new).ok().and_then(|s| serde_json::from_str(&s).ok());
    let plain = serde_json::to_string(&Guide::new(false, 3.0)).unwrap_or_default();
    let same = back == Some(new) && plain == r#"{"vertical":false,"pos":3.0}"#;
    out.push((format!("guías de documentos anteriores: se abren igual {old_ok}; las inclinadas y bloqueadas se guardan y las rectas como antes {same}"), old_ok && same));
    // Guides from objects: a slanted line gives one along it; a rectangle the edges of its box.
    let line = Node::new(1, "Línea", Kind::Shape(ShapeData { geom: Geom::Path(VPath { subs: vec![SubPath { nodes: vec![PNode::corner(10.0, 110.0), PNode::corner(110.0, 10.0)], closed: false }] }), fill: Paint::None, stroke: StrokeStyle::solid(Rgba::BLACK, 1.0), xf: Xf::default(), frame: false }));
    let lg = guides_for(&line);
    let line_ok = lg.len() == 1 && (lg[0].deg() - 45.0).abs() < 1e-9 && lg[0].dist(Point::new(10.0, 110.0)) < 1e-9;
    let rect = Node::new(2, "R", Kind::Shape(ShapeData { geom: Geom::Rect { w: 40.0, h: 20.0, r: 0.0, rc: None, ck: None }, fill: Paint::Solid(Rgba::BLACK), stroke: StrokeStyle::default(), xf: Xf::translate(10.0, 30.0), frame: false }));
    let rg = guides_for(&rect);
    let xs: Vec<f64> = rg.iter().filter(|g| g.vertical).map(|g| g.pos).collect();
    let ys: Vec<f64> = rg.iter().filter(|g| !g.vertical).map(|g| g.pos).collect();
    let rect_ok = rg.len() == 4 && rg.iter().all(|g| !g.inclined()) && xs == vec![10.0, 50.0] && ys == vec![30.0, 50.0];
    out.push((format!("guías a partir de objetos: una línea da su guía inclinada {line_ok}; un rectángulo, los bordes de su caja {rect_ok} ({xs:?} {ys:?})"), line_ok && rect_ok));
    // Font mode: each glyph's guides once, however often they're put right, with the metrics
    // changed, with copies left over and with two metrics at one height.
    let mut font = crate::fontmode::new_font_document("Prueba", "ABx");
    let count = |d: &Document| d.pages.iter().map(|p| p.guides.len()).collect::<Vec<_>>();
    let first = count(&font);
    for _ in 0..5 {
        crate::fontmode::sync_guides(&mut font, None);
    }
    let steady = count(&font) == first && first.iter().all(|n| *n == 3);
    let before = font.font.as_deref().cloned().unwrap_or_default();
    if let Some(fp) = font.font.as_deref_mut() {
        fp.x_height = 520.0;
    }
    crate::fontmode::sync_guides(&mut font, Some(&before));
    crate::fontmode::sync_guides(&mut font, Some(&before));
    let asc = font.font.as_deref().map(|f| f.ascender).unwrap_or(0.0);
    let moved_ok = count(&font) == first && font.pages[0].guides.iter().any(|g| (g.pos - (asc - 520.0)).abs() < 1e-9) && !font.pages[0].guides.iter().any(|g| (g.pos - (asc - 500.0)).abs() < 1e-9);
    let copy = font.pages[1].guides[0];
    font.pages[1].guides.push(copy);
    font.pages[1].guides.push(Guide::new(false, 77.0));
    crate::fontmode::sync_guides(&mut font, None);
    let copies_ok = font.pages[1].guides.len() == 4 && font.pages[1].guides.iter().filter(|g| g.same_line(&copy)).count() == 1;
    let was = font.font.as_deref().cloned().unwrap_or_default();
    if let Some(f) = font.font.as_deref_mut() {
        f.x_height = 0.0;
    }
    crate::fontmode::sync_guides(&mut font, Some(&was));
    let shared_ok = font.pages[0].guides.len() == 2;
    out.push((format!("Font: las guías de cada glifo una sola vez al ponerlas al día {steady}, al cambiar las métricas {moved_ok}, sin copias {copies_ok} y con dos métricas a la misma altura {shared_ok} ({first:?})"), steady && moved_ok && copies_ok && shared_ok));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guides_turn_and_stay_straight() {
        let g = Guide::through(Point::new(10.0, 20.0), 60.0);
        assert!(g.inclined() && g.vertical);
        assert!((g.deg() - 60.0).abs() < 1e-9);
        assert!(g.dist(Point::new(10.0, 20.0)) < 1e-9);
        let h = Guide::through(g.nearest(Point::new(10.0, 20.0)), 0.0);
        assert!(!h.inclined() && !h.vertical && (h.pos - 20.0).abs() < 1e-9);
        assert!(Guide::new(true, 5.0).same_line(&Guide { at: 99.0, ..Guide::new(true, 5.0) }));
        let z = clip(Point::new(0.0, 5.0), kurbo::Vec2::new(1.0, 0.0), kurbo::Rect::new(-10.0, 0.0, 10.0, 10.0), f64::NEG_INFINITY, f64::INFINITY);
        assert_eq!(z, Some((Point::new(-10.0, 5.0), Point::new(10.0, 5.0))));
    }

    #[test]
    fn checks_pass() {
        for (name, ok) in self_checks() {
            assert!(ok, "{name}");
        }
    }
}
