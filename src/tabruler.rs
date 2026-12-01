//! The tab ruler (InDesign's Tabs panel snapped to the frame, CorelDRAW's ruler while editing
//! text), in Pixelmator's look: while a paragraph is typed in a text frame, a ruler sits on the
//! frame's top edge, as wide as the column the caret is in, with the paragraph's indents and tab
//! stops.
//! - A click on the ruler sets a tab stop of the chosen kind there (left, centred, right or on
//!   the decimal point); dragging moves it, and dragging it off the ruler takes it away.
//! - The top triangle is the first line's indent, the bottom ones the left and right indents.
//! - Above the ruler: the kind of tab, the chosen tab's position and its leader (dots, dashes, a
//!   line, middle dots), and a button that removes it.
//! The changes go to every paragraph in the selection (as the Paragraph panel's).

use crate::app::App;
use crate::model::*;
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, Vec2};

#[derive(Clone, Copy, PartialEq, Debug)]
enum Grab {
    Tab(usize),
    Left,
    First,
    Right,
}

#[derive(Clone, Default, Debug)]
struct RulerState {
    kind: TabAlign,
    sel: Option<usize>,
    grab: Option<Grab>,
    /// The drag under way has its undo step.
    snapped: bool,
    /// Where the mark being dragged started (points from the column's edge): a faint mark stays
    /// there while it moves.
    from: Option<f64>,
    /// A kind of tab carried from its button above the ruler (dropped on the ruler, it's a new
    /// tab there; anywhere else, nothing).
    carry: Option<TabAlign>,
}

/// The leaders a tab can have: (what fills the gap, its name).
const LEADERS: [(&str, &str); 6] = [("", "Ninguno"), (". ", "Puntos"), (".", "Puntos juntos"), ("- ", "Guiones"), ("_", "Línea"), ("· ", "Puntos medios")];

fn leader_name(s: &str) -> String {
    LEADERS.iter().find(|(l, _)| *l == s).map(|(_, n)| n.to_string()).unwrap_or_else(|| if s.is_empty() { "Ninguno".into() } else { format!("«{s}»") })
}

/// A tab stop's mark: a stem with its foot to the side the text goes (both sides when centred),
/// and a point beside the decimal one's.
fn tab_mark(p: &egui::Painter, at: Pos2, kind: TabAlign, c: Color32) {
    let s = Stroke::new(2.2, c);
    let (top, foot) = (at + Vec2::new(0.0, -6.0), at + Vec2::new(0.0, 3.0));
    p.line_segment([top, foot], s);
    match kind {
        TabAlign::Left => {
            p.line_segment([foot, foot + Vec2::new(6.0, 0.0)], s);
        }
        TabAlign::Right => {
            p.line_segment([foot, foot + Vec2::new(-6.0, 0.0)], s);
        }
        TabAlign::Center => {
            p.line_segment([foot + Vec2::new(-5.0, 0.0), foot + Vec2::new(5.0, 0.0)], s);
        }
        TabAlign::Decimal => {
            p.line_segment([foot + Vec2::new(-5.0, 0.0), foot + Vec2::new(5.0, 0.0)], s);
            p.circle_filled(at + Vec2::new(3.5, -2.0), 1.3, c);
        }
    }
}

/// An indent's triangle, solid (no outline): pointing down from the top edge (first line) or up
/// from the bottom.
fn indent_mark(p: &egui::Painter, x: f32, edge: f32, down: bool, fill: Color32) {
    let d = if down { 1.0 } else { -1.0 };
    let pts = vec![Pos2::new(x - 5.5, edge), Pos2::new(x + 5.5, edge), Pos2::new(x, edge + 8.0 * d)];
    p.add(egui::Shape::convex_polygon(pts, fill, Stroke::NONE));
}

impl App {
    /// Changes the paragraphs the paragraph commands work on, without an undo step of its own
    /// (the drag that does it took one when it started).
    fn tweak_paras(&mut self, f: &dyn Fn(&mut ParaFmt)) {
        let targets = self.target_paras();
        if let Some(tab) = self.tab_mut() {
            for (sid, paras) in targets {
                if let Some(s) = tab.doc.story_mut(sid) {
                    for pi in paras {
                        if let Some(p) = s.paras.get_mut(pi) {
                            f(&mut p.fmt);
                        }
                    }
                }
            }
            tab.dirty = true;
            tab.touch();
        }
    }

    /// PRESSCRAFT_TEST=tabruler: typing in the sample's first text frame, its first paragraph
    /// with a first-line indent and three tabs (one with a dotted leader).
    pub(crate) fn test_tab_ruler(&mut self) {
        let Some(tab) = self.tab_mut() else { return };
        let page = tab.page;
        let mut found = None;
        if let Some(pg) = tab.pages().get(page) {
            for l in &pg.layers {
                l.walk(&mut |n| {
                    if found.is_none() {
                        if let Kind::Text(t) = &n.kind {
                            if t.kind == TextKind::Frame && t.opts.path.is_none() {
                                found = Some((n.id, t.story));
                            }
                        }
                    }
                });
            }
        }
        let Some((id, story)) = found else { return };
        if let Some(s) = tab.doc.story_mut(story) {
            if let Some(p) = s.paras.first_mut() {
                p.fmt.first_indent = 14.0;
                p.fmt.tabs = vec![
                    TabStop { pos: 60.0, align: TabAlign::Left, leader: String::new() },
                    TabStop { pos: 120.0, align: TabAlign::Center, leader: String::new() },
                    TabStop { pos: 180.0, align: TabAlign::Right, leader: ". ".into() },
                ];
            }
        }
        tab.sel = vec![id];
        tab.text = Some(crate::app::TextEdit { node: id, story, caret: (0, 0), anchor: (0, 0) });
        tab.touch();
        self.set_tool(crate::tools::Tool::FrameText);
    }

    fn ruler_snapshot(&mut self, label: &str) {
        if let Some(tab) = self.tab_mut() {
            tab.snapshot(label);
        }
    }

    /// The tab ruler over the text frame being typed in (see the module's notes).
    pub(crate) fn tab_ruler(&mut self, ctx: &egui::Context, view: Rect) {
        let pal = self.pal;
        let Some(tab) = self.tab() else { return };
        let Some(te) = tab.text.clone() else { return };
        let Some(Node { kind: Kind::Text(t), .. }) = tab.doc.get(te.node) else { return };
        if t.kind != TextKind::Frame || t.opts.path.is_some() || self.dialog.is_some() {
            return;
        }
        let Some(page) = tab.page_of(te.node) else { return };
        let a = crate::canvas::xf_to_screen(tab, view, page) * t.xf.a();
        let c = a.as_coeffs();
        // Only on frames that aren't turned or slanted (the ruler runs along the screen).
        if c[1].abs() > 1e-6 || c[2].abs() > 1e-6 || c[0] <= 0.0 {
            return;
        }
        let scale = c[0] as f32;
        let cols = crate::compose::frame_columns(t);
        let caret_x = tab.layouts.get(&te.story).and_then(|l| l.caret(te.caret.0, te.caret.1)).filter(|c| c.0 == te.node).map(|c| c.1);
        let Some(col) = caret_x.and_then(|x| cols.iter().find(|c| x >= c.0 - 0.5 && x <= c.1 + 0.5)).or(cols.first()).copied() else { return };
        let frame_bottom = (a * kurbo::Point::new(0.0, t.h)).y as f32;
        let unit = tab.doc.unit;
        let k = unit.pts(tab.doc.dpi) as f32;
        let Some((pf, _)) = self.current_para() else { return };
        let x0 = (a * kurbo::Point::new(col.0, 0.0)).x as f32;
        let x1 = (a * kurbo::Point::new(col.1, 0.0)).x as f32;
        let top = (a * kurbo::Point::new(0.0, 0.0)).y as f32;
        let colw = (col.1 - col.0) as f32;
        let width = (x1 - x0).max(40.0);
        let margin = 6.0;
        let bar_h = 22.0;
        let strip_h = 27.0;
        let total_h = bar_h + 4.0 + strip_h + margin * 2.0;
        // As wide as the text box; it grows upwards from just above the box (its controls wrap
        // when the box is narrow), kept on screen.
        let mut pos = Pos2::new(x0 - margin, top - total_h - 4.0);
        pos.y = pos.y.max(view.top() + 4.0);
        if pos.y > frame_bottom || x1 < view.left() || x0 > view.right() || top > view.bottom() {
            return;
        }
        let id = egui::Id::new(("tab-ruler", te.node));
        let mut st: RulerState = ctx.data(|d| d.get_temp(id)).unwrap_or_default();
        // The tab chosen goes when the paragraph has fewer.
        if st.sel.is_some_and(|i| i >= pf.tabs.len()) {
            st.sel = None;
        }
        let mut tabs = pf.tabs.clone();
        let mut new_pf: Option<ParaFmt> = None;
        let mut snapshot: Option<&'static str> = None;
        let mut guide: Option<f32> = None;
        // The dragged mark's place, shown in a badge under the ruler.
        let mut badge: Option<(Pos2, String)> = None;
        // A kind of tab let go this frame (carried from its button), and one carried away from
        // the ruler (drawn by the pointer).
        let mut dropped: Option<TabAlign> = None;
        let mut floating: Option<(Pos2, TabAlign)> = None;
        let bg = if pal.dark { Color32::from_rgb(0x2C, 0x2C, 0x2F) } else { Color32::from_rgb(0xFB, 0xFB, 0xFC) };
        let strip_bg = if pal.dark { Color32::from_rgb(0x3A, 0x3A, 0x3E) } else { Color32::from_rgb(0xEE, 0xEE, 0xF1) };
        // Over the ruler the pointer is the arrow: the text tool's I-beam is lost on its dark
        // strip (the marks and the fields set theirs below).
        let area_rect = Rect::from_min_size(pos, Vec2::new(width + margin * 2.0, total_h));
        if ctx.input(|i| i.pointer.hover_pos()).is_some_and(|h| area_rect.contains(h)) {
            ctx.set_cursor_icon(egui::CursorIcon::Default);
        }
        let anchor = Pos2::new(pos.x, (top - 4.0).max(view.top() + total_h + 4.0));
        egui::Area::new(id).order(egui::Order::Foreground).pivot(Align2::LEFT_BOTTOM).fixed_pos(anchor).constrain(false).show(ctx, |ui| {
            egui::Frame::new()
                .fill(bg)
                .stroke(Stroke::new(1.0, pal.line))
                .corner_radius(8)
                .inner_margin(margin)
                .shadow(egui::epaint::Shadow { offset: [0, 2], blur: 10, spread: 0, color: Color32::from_black_alpha(if pal.dark { 90 } else { 40 }) })
                .show(ui, |ui| {
                    ui.set_width(width);
                    ui.set_max_width(width);
                    ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);
                    // The kind of tab, the chosen tab's place and leader (wrapping to fit).
                    ui.horizontal_wrapped(|ui| {
                        ui.set_max_width(width);
                        ui.set_min_height(bar_h);
                        for (kind, tip) in [(TabAlign::Left, "Tabulación izquierda"), (TabAlign::Center, "Tabulación centrada"), (TabAlign::Right, "Tabulación derecha"), (TabAlign::Decimal, "Tabulación decimal")] {
                            // A click chooses the kind; dragged onto the ruler, it drops a new tab
                            // of that kind where it's let go (Pages' and Word's tab buttons).
                            let (r, resp) = ui.allocate_exact_size(Vec2::new(22.0, 20.0), Sense::click_and_drag());
                            if resp.drag_started() {
                                st.carry = Some(kind);
                                st.kind = kind;
                            }
                            if resp.drag_stopped() {
                                dropped = st.carry.take();
                            }
                            if resp.hovered() && st.carry.is_none() {
                                ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
                            }
                            let on = st.kind == kind;
                            if on {
                                ui.painter().rect_filled(r, 5.0, pal.sel);
                            } else if resp.hovered() {
                                ui.painter().rect_filled(r, 5.0, pal.hover);
                            }
                            tab_mark(ui.painter(), r.center() + Vec2::new(-1.0, 2.0), kind, if on { pal.accent } else { pal.ink });
                            if resp.on_hover_text(format!("{tip} · arrástrala a la regla")).clicked() {
                                st.kind = kind;
                                if let Some(i) = st.sel {
                                    if let Some(tb) = tabs.get_mut(i) {
                                        tb.align = kind;
                                        snapshot = Some("Tabulaciones");
                                    }
                                }
                            }
                        }
                        ui.separator();
                        match st.sel.and_then(|i| tabs.get(i).cloned().map(|tb| (i, tb))) {
                            Some((i, tb)) => {
                                let mut v = tb.pos as f32 / k;
                                let r = crate::theme::num_field!(ui, &mut v, 0.0..=(colw / k), ui.add(egui::DragValue::new(&mut v).speed(0.1).range(0.0..=(colw / k)).max_decimals(2).suffix(format!(" {}", unit.short())))).on_hover_text("Dónde está la tabulación, desde el borde de la columna");
                                if r.changed() {
                                    tabs[i].pos = (v * k) as f64;
                                    if r.drag_started() || !r.dragged() {
                                        snapshot = Some("Tabulaciones");
                                    }
                                }
                                let mut leader = tb.leader.clone();
                                crate::theme::combo(("tab-leader", te.node)).width((width * 0.32).clamp(56.0, 96.0)).selected_text(leader_name(&leader)).show_ui(ui, |ui| {
                                    for (l, n) in LEADERS {
                                        ui.selectable_value(&mut leader, l.to_string(), n);
                                    }
                                });
                                if leader != tb.leader {
                                    tabs[i].leader = leader;
                                    snapshot = Some("Relleno de tabulación");
                                }
                                if crate::theme::icon_button(ui, &pal, "trash-2", 20.0, false, "Quitar la tabulación").clicked() {
                                    tabs.remove(i);
                                    st.sel = None;
                                    snapshot = Some("Quitar tabulación");
                                }
                            }
                            // What to do is a floating tip, as everywhere else (not a fixed line
                            // that made the ruler wider than its box).
                            None => {
                                let (r, resp) = ui.allocate_exact_size(Vec2::new(18.0, 20.0), Sense::hover());
                                crate::icons::paint(ui, "info", r.shrink(2.0), pal.muted);
                                resp.on_hover_text("Arrastra una tabulación a la regla (o haz clic en ella) · fuera de la regla, se quita");
                            }
                        }
                    });
                    // The ruler.
                    let (r, resp) = ui.allocate_exact_size(Vec2::new(width, strip_h), Sense::click_and_drag());
                    let p = ui.painter();
                    p.rect_filled(r, 4.0, strip_bg);
                    let px_unit = k * scale;
                    let mut step = 1.0f32;
                    for s in [1.0, 2.0, 5.0, 10.0, 20.0, 25.0, 50.0, 100.0, 200.0, 500.0] {
                        step = s;
                        if s * px_unit >= 38.0 {
                            break;
                        }
                    }
                    let n = ((colw / k) / step).ceil() as i32;
                    for i in 0..=n {
                        let x = r.left() + i as f32 * step * px_unit;
                        if x > r.right() + 0.5 {
                            break;
                        }
                        // Marks and numbers in strong contrast with the strip.
                        let tick = if pal.dark { Color32::from_gray(210) } else { Color32::from_gray(50) };
                        p.line_segment([Pos2::new(x, r.bottom() - 9.0), Pos2::new(x, r.bottom())], Stroke::new(1.2, tick));
                        let numbers = if pal.dark { Color32::from_gray(240) } else { Color32::from_gray(30) };
                        p.text(Pos2::new(x + 2.0, r.top() + 1.0), Align2::LEFT_TOP, format!("{}", (i as f32 * step) as i64), FontId::proportional(9.5), numbers);
                        for s in 1..10 {
                            let xs = x + s as f32 * step * px_unit / 10.0;
                            if xs > r.right() {
                                break;
                            }
                            let h = if s == 5 { 6.0 } else { 3.5 };
                            p.line_segment([Pos2::new(xs, r.bottom() - h), Pos2::new(xs, r.bottom())], Stroke::new(1.0, tick.gamma_multiply(if s == 5 { 0.9 } else { 0.7 })));
                        }
                    }
                    let sx = |v: f64| r.left() + v as f32 * scale;
                    let pointer = ui.ctx().input(|i| i.pointer.interact_pos().or(i.pointer.hover_pos()));
                    let hover = ui.ctx().input(|i| i.pointer.hover_pos());
                    let off_ruler = |y: f32| y < r.top() - 22.0 || y > r.bottom() + 22.0;
                    let mut indents = (pf.left_indent, pf.first_indent, pf.right_indent);
                    // What a press takes: the nearest mark (tabs in the middle, indents at the edges).
                    let press = ui.ctx().input(|i| i.pointer.press_origin());
                    let pick = |at: Pos2, tabs: &[TabStop], ind: (f64, f64, f64)| -> Option<Grab> {
                        let mut best: Option<(f32, Grab)> = None;
                        let mut consider = |x: f32, g: Grab, band: bool| {
                            let d = (x - at.x).abs();
                            if band && d <= 7.0 && best.is_none_or(|(bd, _)| d < bd) {
                                best = Some((d, g));
                            }
                        };
                        let upper = at.y < r.center().y;
                        for (i, tb) in tabs.iter().enumerate() {
                            consider(sx(tb.pos), Grab::Tab(i), true);
                        }
                        consider(sx(ind.0 + ind.1), Grab::First, upper);
                        consider(sx(ind.0), Grab::Left, !upper);
                        consider(sx(col.1 - col.0 - ind.2), Grab::Right, !upper);
                        best.map(|b| b.1)
                    };
                    let value_at = |x: f32, fine: bool| -> f64 {
                        let mut v = ((x - r.left()) / scale).clamp(0.0, colw) as f64;
                        // ⇧ snaps to the ruler's marks.
                        if fine {
                            let tick = (step * k / 10.0) as f64;
                            v = (v / tick).round() * tick;
                        }
                        v
                    };
                    let mark_value = |g: Grab, tabs: &[TabStop], ind: (f64, f64, f64)| match g {
                        Grab::Tab(i) => tabs.get(i).map(|t| t.pos).unwrap_or(0.0),
                        Grab::Left => ind.0,
                        Grab::First => ind.0 + ind.1,
                        Grab::Right => col.1 - col.0 - ind.2,
                    };
                    let shift = ui.input(|i| i.modifiers.shift);
                    // A kind of tab carried from its button: over the ruler it shows where it would
                    // go; let go there, it's a new tab of that kind.
                    let near = |q: Pos2| !off_ruler(q.y) && q.x >= r.left() - 12.0 && q.x <= r.right() + 12.0;
                    if let (Some(kind), Some(q)) = (st.carry, pointer) {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                        if near(q) {
                            let v = value_at(q.x, shift);
                            guide = Some(r.left() + v as f32 * scale);
                            badge = Some((Pos2::new(sx(v), r.bottom() + 6.0), format!("{:.2} {}", v as f32 / k, unit.short())));
                            tab_mark(p, Pos2::new(sx(v), r.bottom() - 9.0), kind, pal.accent);
                        } else {
                            floating = Some((q, kind));
                        }
                    }
                    if let (Some(kind), Some(q)) = (dropped, pointer) {
                        if near(q) {
                            let v = value_at(q.x, shift);
                            tabs.push(TabStop { pos: v, align: kind, leader: String::new() });
                            tabs.sort_by(|a, b| a.pos.total_cmp(&b.pos));
                            st.sel = tabs.iter().position(|tb| (tb.pos - v).abs() < 1e-9);
                            snapshot = Some("Nueva tabulación");
                        }
                    }
                    let start = resp.drag_started() || resp.clicked();
                    if start {
                        let at = press.unwrap_or(r.center());
                        match pick(at, &tabs, indents) {
                            Some(g) => {
                                st.grab = Some(g);
                                st.snapped = false;
                                st.from = Some(mark_value(g, &tabs, indents));
                                if let Grab::Tab(i) = g {
                                    st.sel = Some(i);
                                    if let Some(tb) = tabs.get(i) {
                                        st.kind = tb.align;
                                    }
                                }
                            }
                            None => {
                                // A new tab of the chosen kind where the ruler was pressed.
                                let v = value_at(at.x, shift);
                                tabs.push(TabStop { pos: v, align: st.kind, leader: String::new() });
                                tabs.sort_by(|a, b| a.pos.total_cmp(&b.pos));
                                let i = tabs.iter().position(|tb| (tb.pos - v).abs() < 1e-9).unwrap_or(0);
                                st.sel = Some(i);
                                st.grab = Some(Grab::Tab(i));
                                st.from = None;
                                snapshot = Some("Nueva tabulación");
                            }
                        }
                    }
                    // The mark follows the pointer at once: moved before it's drawn, so the tab or
                    // the indent and the text set to it move together with the pointer.
                    let mut moving: Option<(Grab, f64)> = None;
                    if resp.dragged() || (start && st.grab.is_some() && resp.drag_started()) {
                        if let (Some(g), Some(q)) = (st.grab, pointer) {
                            let v = value_at(q.x, shift);
                            match g {
                                Grab::Tab(i) => {
                                    if let Some(tb) = tabs.get_mut(i) {
                                        tb.pos = v;
                                    }
                                }
                                Grab::Left => indents.0 = v,
                                Grab::First => indents.1 = v - indents.0,
                                Grab::Right => indents.2 = (colw as f64 - v).max(0.0),
                            }
                            guide = Some(r.left() + v as f32 * scale);
                            moving = Some((g, v));
                        }
                    }
                    let going_off = |g: Grab| matches!(g, Grab::Tab(_)) && st.grab == Some(g) && resp.dragged() && pointer.is_some_and(|q| off_ruler(q.y));
                    // The pointer: the arrow over the ruler (the text's I-beam is lost on it), the
                    // sideways arrows over a mark it can take and while one is dragged.
                    let hot = hover.filter(|h| r.expand2(Vec2::new(0.0, 2.0)).contains(*h)).and_then(|h| pick(h, &tabs, indents));
                    if let Some(g) = st.grab.filter(|_| resp.dragged()) {
                        ui.ctx().set_cursor_icon(if going_off(g) { egui::CursorIcon::NoDrop } else { egui::CursorIcon::ResizeHorizontal });
                    } else if hot.is_some() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                    }
                    let left_x = sx(indents.0);
                    let first_x = sx(indents.0 + indents.1);
                    let right_x = sx(col.1 - col.0 - indents.2);
                    // The marks in the strongest contrast the ruler allows, solid, with no edge;
                    // the one under the pointer or being dragged in the accent colour.
                    let ink = if pal.dark { Color32::WHITE } else { Color32::from_gray(20) };
                    let lit = |g: Grab| hot == Some(g) || (st.grab == Some(g) && resp.dragged());
                    // Where the dragged mark started, faint.
                    if let (Some(from), Some((g, _))) = (st.from, moving) {
                        let faint = ink.gamma_multiply(0.3);
                        match g {
                            Grab::Tab(i) => {
                                if let Some(tb) = tabs.get(i) {
                                    tab_mark(p, Pos2::new(sx(from), r.bottom() - 9.0), tb.align, faint);
                                }
                            }
                            Grab::First => indent_mark(p, sx(from), r.top(), true, faint),
                            Grab::Left | Grab::Right => indent_mark(p, sx(from), r.bottom(), false, faint),
                        }
                    }
                    indent_mark(p, first_x, r.top(), true, if lit(Grab::First) { pal.accent } else { ink });
                    indent_mark(p, left_x, r.bottom(), false, if lit(Grab::Left) { pal.accent } else { ink });
                    indent_mark(p, right_x, r.bottom(), false, if lit(Grab::Right) { pal.accent } else { ink });
                    for (i, tb) in tabs.iter().enumerate() {
                        let x = sx(tb.pos);
                        let chosen = st.sel == Some(i);
                        let c = if going_off(Grab::Tab(i)) {
                            pal.muted.gamma_multiply(0.5)
                        } else if chosen || lit(Grab::Tab(i)) {
                            pal.accent
                        } else {
                            ink
                        };
                        tab_mark(p, Pos2::new(x, r.bottom() - 9.0), tb.align, c);
                    }
                    if let Some((g, v)) = moving {
                        // Its place, in a badge under the ruler, beside the mark.
                        let name = match g {
                            Grab::Tab(_) if going_off(g) => "Suelta para quitar".to_string(),
                            Grab::Tab(_) => format!("{:.2} {}", v as f32 / k, unit.short()),
                            Grab::First => format!("Primera línea {:.2} {}", (indents.1 as f32) / k, unit.short()),
                            Grab::Left => format!("Izquierda {:.2} {}", v as f32 / k, unit.short()),
                            Grab::Right => format!("Derecha {:.2} {}", indents.2 as f32 / k, unit.short()),
                        };
                        badge = Some((Pos2::new(sx(v), r.bottom() + 6.0), name));
                    }
                    if resp.drag_stopped() || (resp.clicked() && !resp.dragged()) {
                        // A tab dragged off the ruler goes.
                        if let (Some(Grab::Tab(i)), Some(q)) = (st.grab, pointer) {
                            if resp.drag_stopped() && off_ruler(q.y) && i < tabs.len() {
                                tabs.remove(i);
                                st.sel = None;
                            }
                        }
                        st.grab = None;
                        st.from = None;
                    }
                    if indents != (pf.left_indent, pf.first_indent, pf.right_indent) || tabs != pf.tabs {
                        let mut f = pf.clone();
                        f.left_indent = indents.0;
                        f.first_indent = indents.1;
                        f.right_indent = indents.2;
                        f.tabs = tabs.clone();
                        new_pf = Some(f);
                    }
                });
        });
        // While a mark is dragged, a line down the frame shows where it is, and a badge under
        // the ruler its place.
        // A tab carried off the ruler follows the pointer.
        if let Some((q, kind)) = floating {
            let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, id.with("carry")));
            let r = Rect::from_center_size(q + Vec2::new(14.0, 14.0), Vec2::new(22.0, 20.0));
            painter.rect_filled(r, 5.0, bg);
            painter.rect_stroke(r, 5.0, Stroke::new(1.0, pal.accent), egui::StrokeKind::Inside);
            tab_mark(&painter, r.center() + Vec2::new(-1.0, 2.0), kind, pal.accent);
        }
        if let Some(x) = guide {
            let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, id.with("guide")));
            painter.line_segment([Pos2::new(x, top), Pos2::new(x, frame_bottom)], Stroke::new(1.0, pal.accent.gamma_multiply(0.8)));
            if let Some((at, text)) = badge.take() {
                let galley = painter.layout_no_wrap(text, FontId::proportional(10.5), Color32::WHITE);
                let size = galley.size() + Vec2::new(10.0, 4.0);
                let rect = Rect::from_min_size(Pos2::new(at.x - size.x / 2.0, at.y + margin + 3.0), size);
                painter.rect_filled(rect, 4.0, pal.accent);
                painter.galley(rect.min + Vec2::new(5.0, 2.0), galley, Color32::WHITE);
            }
        }
        // One undo step for each drag on the ruler (taken with its first change).
        if new_pf.is_some() && snapshot.is_none() && !st.snapped {
            snapshot = Some("Tabulaciones y sangrías");
        }
        if snapshot.is_some() && st.grab.is_some() {
            st.snapped = true;
        }
        if std::env::var_os("PRESSCRAFT_DEBUG_CURSOR").is_some() {
            eprintln!("PRESSCRAFT_CURSOR {:?} grab {:?}", ctx.output(|o| o.cursor_icon), st.grab);
        }
        ctx.data_mut(|d| d.insert_temp(id, st));
        if let Some(label) = snapshot {
            self.ruler_snapshot(label);
        }
        if let Some(f) = new_pf {
            let (old, new) = (pf, f);
            self.tweak_paras(&move |p| {
                if old.tabs != new.tabs {
                    p.tabs = new.tabs.clone();
                }
                if old.left_indent != new.left_indent {
                    p.left_indent = new.left_indent;
                }
                if old.first_indent != new.first_indent {
                    p.first_indent = new.first_indent;
                }
                if old.right_indent != new.right_indent {
                    p.right_indent = new.right_indent;
                }
            });
        }
    }
}
