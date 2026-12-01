//! The variable width editor of the Outline options (as Illustrator's width profiles and
//! CorelDRAW's variable outline): a strip standing for the line from its start (left) to its
//! end (right), its shape drawn as the line will swell, and a control point for each width.
//! Drag a point along the strip to move it along the line, up or down to make the line wider or
//! thinner there; click the strip to add a point, double-click a point to remove it (two stay).

use crate::model::{width_at, WidthPoint};
use crate::theme::Pal;
use eframe::egui::{self, Color32, CornerRadius, Pos2, Rect, Sense, Stroke, Vec2};

/// The widest a point can make the line (times its width).
pub const MAX_W: f64 = 3.0;

/// Draws and edits `pts` (kept in order along the line); `sel` is the chosen point. True when
/// something changed.
pub fn width_editor(ui: &mut egui::Ui, pal: &Pal, id: egui::Id, pts: &mut Vec<WidthPoint>, sel: &mut Option<usize>) -> bool {
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 78.0), Sense::click_and_drag());
    let p = ui.painter_at(rect.expand(2.0));
    let fill = if pal.dark { Color32::from_white_alpha(10) } else { Color32::from_black_alpha(8) };
    p.rect_filled(rect, CornerRadius::same(8), fill);
    let inner = rect.shrink2(Vec2::new(10.0, 8.0));
    let mid = inner.center().y;
    let top = (pts.iter().map(|q| q.w).fold(1.0f64, f64::max) * 1.15).clamp(1.2, MAX_W * 1.05);
    let half = inner.height() / 2.0;
    let x_of = |t: f64| inner.left() + inner.width() * t.clamp(0.0, 1.0) as f32;
    let dy_of = |wv: f64| (wv / top) as f32 * half;
    let t_of = |x: f32| ((x - inner.left()) / inner.width()).clamp(0.0, 1.0) as f64;
    let w_of = |y: f32| (((y - mid).abs() / half) as f64 * top).clamp(0.0, MAX_W);
    // The line's shape, as it will swell.
    let n = 72;
    let mut upper = vec![];
    let mut lower = vec![];
    for i in 0..=n {
        let t = i as f64 / n as f64;
        let d = dy_of(width_at(pts, t));
        upper.push(Pos2::new(x_of(t), mid - d));
        lower.push(Pos2::new(x_of(t), mid + d));
    }
    let shape_c = if pal.dark { Color32::from_white_alpha(70) } else { Color32::from_black_alpha(55) };
    for i in 0..n {
        let quad = vec![upper[i], upper[i + 1], lower[i + 1], lower[i]];
        p.add(egui::Shape::convex_polygon(quad, shape_c, Stroke::NONE));
    }
    p.line_segment([Pos2::new(inner.left(), mid), Pos2::new(inner.right(), mid)], Stroke::new(1.0, pal.line));
    p.text(Pos2::new(inner.left(), rect.bottom() - 2.0), egui::Align2::LEFT_BOTTOM, "Inicio", egui::FontId::proportional(9.5), pal.faint);
    p.text(Pos2::new(inner.right(), rect.bottom() - 2.0), egui::Align2::RIGHT_BOTTOM, "Final", egui::FontId::proportional(9.5), pal.faint);
    // The points: a line across the stroke with a handle at each side.
    let drag_key = id.with("drag");
    let mut dragging: Option<usize> = ui.data(|d| d.get_temp(drag_key));
    let mut changed = false;
    let pointer = resp.interact_pointer_pos().or(resp.hover_pos());
    let near = |pts: &[WidthPoint], pos: Pos2| -> Option<usize> {
        pts.iter().enumerate().map(|(i, q)| {
            let x = x_of(q.t);
            let d = dy_of(q.w);
            let dist = [Pos2::new(x, mid - d), Pos2::new(x, mid + d)].iter().map(|h| h.distance(pos)).fold(f32::MAX, f32::min).min(if (pos.x - x).abs() < 4.0 && (pos.y - mid).abs() <= d + 2.0 { 0.0 } else { f32::MAX });
            (i, dist)
        }).filter(|(_, dist)| *dist <= 8.0).min_by(|a, b| a.1.total_cmp(&b.1)).map(|(i, _)| i)
    };
    if resp.double_clicked() {
        if let Some(i) = pointer.and_then(|p| near(pts, p)) {
            if pts.len() > 2 {
                pts.remove(i);
                *sel = None;
                changed = true;
            }
        }
    } else if resp.drag_started() || resp.clicked() {
        let pos = ui.input(|i| i.pointer.press_origin()).or(pointer);
        if let Some(pos) = pos {
            match near(pts, pos) {
                Some(i) => {
                    *sel = Some(i);
                    dragging = Some(i);
                }
                None if resp.clicked() || resp.drag_started() => {
                    // A new point where the strip was clicked, as wide as the line is there.
                    let t = t_of(pos.x);
                    let wv = width_at(pts, t);
                    pts.push(WidthPoint::new(t, wv));
                    let i = pts.len() - 1;
                    *sel = Some(i);
                    dragging = resp.drag_started().then_some(i);
                    changed = true;
                }
                None => {}
            }
        }
    }
    if resp.dragged() {
        if let (Some(i), Some(pos)) = (dragging, pointer) {
            if let Some(q) = pts.get_mut(i) {
                q.t = t_of(pos.x);
                q.w = w_of(pos.y);
                changed = true;
            }
        }
    }
    if resp.drag_stopped() || !ui.input(|i| i.pointer.any_down()) {
        dragging = None;
    }
    // Kept in order along the line, the chosen one followed.
    if changed {
        let chosen = sel.and_then(|i| pts.get(i).copied());
        let dragged = dragging.and_then(|i| pts.get(i).copied());
        pts.sort_by(|a, b| a.t.total_cmp(&b.t));
        *sel = chosen.and_then(|c| pts.iter().position(|q| *q == c));
        dragging = dragged.and_then(|c| pts.iter().position(|q| *q == c));
    }
    ui.data_mut(|d| match dragging {
        Some(i) => {
            d.insert_temp(drag_key, i);
        }
        None => d.remove::<usize>(drag_key),
    });
    for (i, q) in pts.iter().enumerate() {
        let x = x_of(q.t);
        let d = dy_of(q.w);
        let on = *sel == Some(i);
        let c = if on { pal.accent } else { pal.ink };
        p.line_segment([Pos2::new(x, mid - d), Pos2::new(x, mid + d)], Stroke::new(1.0, c.gamma_multiply(0.6)));
        for y in [mid - d, mid + d] {
            p.circle(Pos2::new(x, y), if on { 5.0 } else { 4.0 }, if on { pal.accent } else { Color32::WHITE }, Stroke::new(1.0, if on { Color32::WHITE } else { Color32::from_black_alpha(120) }));
        }
    }
    if let Some(pos) = resp.hover_pos() {
        let tip = if near(pts, pos).is_some() { "Arrástralo: a lo largo lo mueve por la línea; arriba o abajo cambia el grosor. Doble clic lo quita." } else { "Clic para añadir un punto de grosor aquí" };
        resp.on_hover_text(tip);
    }
    changed
}

/// A small picture of a line with this width profile (and calligraphic pen), for lists.
pub fn profile_preview(ui: &mut egui::Ui, pal: &Pal, pts: &[WidthPoint], size: Vec2) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let p = ui.painter_at(rect);
    let mid = rect.center().y;
    let half = rect.height() * 0.36;
    let top = pts.iter().map(|q| q.w).fold(1.0f64, f64::max).max(1.0);
    let n = 40;
    let col = if resp.hovered() { pal.ink } else { pal.muted };
    for i in 0..n {
        let (t0, t1) = (i as f64 / n as f64, (i + 1) as f64 / n as f64);
        let (x0, x1) = (rect.left() + rect.width() * t0 as f32, rect.left() + rect.width() * t1 as f32);
        // A gentle wave, so the swelling reads as a line.
        let (y0, y1) = (mid + (t0 * 6.0).sin() as f32 * 2.0, mid + (t1 * 6.0).sin() as f32 * 2.0);
        let (d0, d1) = ((width_at(pts, t0) / top) as f32 * half, (width_at(pts, t1) / top) as f32 * half);
        p.add(egui::Shape::convex_polygon(vec![Pos2::new(x0, y0 - d0), Pos2::new(x1, y1 - d1), Pos2::new(x1, y1 + d1), Pos2::new(x0, y0 + d0)], col, Stroke::NONE));
    }
    resp
}

/// A small picture of a dash pattern (in line widths) on a line `size` wide.
pub fn dash_preview(ui: &mut egui::Ui, pal: &Pal, dash: &[f64], size: Vec2) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let p = ui.painter_at(rect);
    let y = rect.center().y;
    let lw = 2.5f32;
    let col = if resp.hovered() { pal.ink } else { pal.muted };
    if dash.len() < 2 {
        p.line_segment([Pos2::new(rect.left(), y), Pos2::new(rect.right(), y)], Stroke::new(lw, col));
        return resp;
    }
    let mut x = rect.left();
    let mut i = 0;
    while x < rect.right() {
        let len = (dash[i % dash.len()] as f32 * lw).max(0.5);
        if i % 2 == 0 {
            if dash[i % dash.len()] < 0.05 {
                p.circle_filled(Pos2::new(x + lw / 2.0, y), lw / 2.0, col);
            } else {
                p.line_segment([Pos2::new(x, y), Pos2::new((x + len).min(rect.right()), y)], Stroke::new(lw, col));
            }
        }
        x += len.max(if dash[i % dash.len()] < 0.05 && i % 2 == 0 { lw } else { 0.5 });
        i += 1;
    }
    resp
}

/// A small picture of a line drawn as a pattern (waves, zigzag, saw, diamonds, bars).
pub fn pattern_preview(ui: &mut egui::Ui, pal: &Pal, pat: crate::model::LinePattern, size: Vec2) -> egui::Response {
    use crate::model::LinePattern as P;
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let p = ui.painter_at(rect);
    let col = if resp.hovered() { pal.ink } else { pal.muted };
    let (x0, x1, y) = (rect.left() + 1.0, rect.right() - 1.0, rect.center().y);
    let amp = (rect.height() * 0.32).min(5.0);
    let line = |pts: Vec<Pos2>| {
        p.add(egui::Shape::line(pts, Stroke::new(1.4, col)));
    };
    match pat {
        P::None => {
            p.line_segment([Pos2::new(x0, y), Pos2::new(x1, y)], Stroke::new(2.0, col));
        }
        P::Wave => line(
            (0..=48)
                .map(|i| {
                    let t = i as f32 / 48.0;
                    Pos2::new(x0 + (x1 - x0) * t, y + amp * (t * std::f32::consts::TAU * 4.0).sin())
                })
                .collect(),
        ),
        P::Zigzag => line((0..=12).map(|i| Pos2::new(x0 + (x1 - x0) * i as f32 / 12.0, y + if i % 2 == 0 { -amp } else { amp })).collect()),
        P::Saw => {
            let mut v = vec![Pos2::new(x0, y + amp)];
            for i in 1..=6 {
                let x = x0 + (x1 - x0) * i as f32 / 6.0;
                v.push(Pos2::new(x, y - amp));
                v.push(Pos2::new(x, y + amp));
            }
            line(v)
        }
        P::Scallops => line(
            (0..=60)
                .map(|i| {
                    let t = i as f32 / 60.0;
                    Pos2::new(x0 + (x1 - x0) * t, y + amp * 0.6 - amp * 1.2 * (t * std::f32::consts::PI * 5.0).sin().abs())
                })
                .collect(),
        ),
        P::Diamonds => {
            let n = 6;
            let step = (x1 - x0) / n as f32;
            for i in 0..n {
                let c = Pos2::new(x0 + step * (i as f32 + 0.5), y);
                let (hl, hh) = (step * 0.38, amp * 0.9);
                p.add(egui::Shape::convex_polygon(vec![c - Vec2::new(hl, 0.0), c - Vec2::new(0.0, hh), c + Vec2::new(hl, 0.0), c + Vec2::new(0.0, hh)], col, Stroke::NONE));
            }
        }
        P::SlashRight | P::SlashLeft => {
            let n = 9;
            let lean = if pat == P::SlashRight { 1.0 } else { -1.0 };
            for i in 0..n {
                let x = x0 + (x1 - x0) * (i as f32 + 0.5) / n as f32;
                p.line_segment([Pos2::new(x - 1.8 * lean, y + amp), Pos2::new(x + 1.8 * lean, y - amp)], Stroke::new(1.4, col));
            }
        }
    }
    resp
}

/// A rounded rectangle behind a picked list row.
pub fn row_bg(ui: &egui::Ui, pal: &Pal, r: Rect, on: bool, hovered: bool) {
    if on {
        ui.painter().rect_filled(r, CornerRadius::same(6), pal.sel);
    } else if hovered {
        ui.painter().rect_filled(r, CornerRadius::same(6), pal.hover);
    }
}
