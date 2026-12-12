//! Drawing tables: the background, the header rows and alternate row tints, each cell's own
//! fill, its picture or graphic, its text (in its own type, aligned across and down inside its
//! padding, wrapped and clipped to the cell) and the lines along the cells' sides (a cell's own
//! line over the table's, in its style: dashes, dots or two lines). One plan (`plan`) draws the
//! same table on the Lienzo and in PDF (pdfwrite.rs).

use crate::model::*;
use crate::render::{skia_color, skia_xf, to_skia_path, Ctx};
use crate::text::{FontData, FontDb};
use kurbo::{Affine, BezPath, Rect};
use std::sync::Arc;
use tiny_skia::{FillRule, Mask, Pixmap};

/// Lines of a cell's text (greedy word wrap) with their widths, in points at `size`.
pub fn wrap(font: &FontData, text: &str, size: f64, width: f64) -> Vec<(String, f64)> {
    wrap_paras(font, text, size, width).into_iter().map(|(l, w, _)| (l, w)).collect()
}

/// The same, each line also saying whether it ends its paragraph (justified text spreads the
/// others).
pub fn wrap_paras(font: &FontData, text: &str, size: f64, width: f64) -> Vec<(String, f64, bool)> {
    let measure = |s: &str| font.shape(s).iter().map(|g| g.adv).sum::<f64>() * size;
    let mut out = vec![];
    for para in text.split('\n') {
        let mut line = String::new();
        for word in para.split(' ') {
            let cand = if line.is_empty() { word.to_string() } else { format!("{line} {word}") };
            if !line.is_empty() && measure(&cand) > width {
                let w = measure(&line);
                out.push((std::mem::take(&mut line), w, false));
                line = word.to_string();
            } else {
                line = cand;
            }
        }
        let w = measure(&line);
        out.push((line, w, true));
    }
    out
}

/// One cell's text, laid out: its box (the clip), font, size, colour and runs (the text, the x
/// where it starts and its baseline).
pub struct CellText {
    pub clip: Rect,
    pub font: Arc<FontData>,
    pub size: f64,
    pub color: Rgba,
    pub runs: Vec<(String, f64, f64)>,
}

/// A line to stroke along cells: its path, width, colour, dashes and whether its ends are
/// square (unbroken lines, so corners close).
pub struct PlanLine {
    pub path: BezPath,
    pub width: f64,
    pub color: Rgba,
    pub dashes: Vec<f64>,
    pub square: bool,
}

/// What a table draws, back to front: fills, then (the caller's pictures and graphics) texts and
/// lines, in the table's own units.
pub struct TablePlan {
    pub fills: Vec<(Rect, Rgba)>,
    pub texts: Vec<CellText>,
    pub lines: Vec<PlanLine>,
}

/// The face for a cell's type: its family and style, else the family's bold or regular, else
/// the app's default family.
pub fn face_for(fonts: &FontDb, family: &str, style: &str) -> Option<Arc<FontData>> {
    fonts
        .face(family, style)
        .or_else(|| if style.contains("Bold") || style.contains("Negrita") { fonts.face(family, "Bold") } else { None })
        .or_else(|| fonts.face(family, "Regular"))
        .or_else(|| fonts.face(crate::text::DEFAULT_FAMILY, style))
        .or_else(|| fonts.face(crate::text::DEFAULT_FAMILY, "Regular"))
        .or_else(|| fonts.face("Helvetica", "Regular"))
}

/// The table's plan: fills, each cell's text and the lines.
pub fn plan(t: &TableData, fonts: &FontDb) -> TablePlan {
    TablePlan { fills: fills(t), texts: texts(t, fonts), lines: lines(t) }
}

fn fills(t: &TableData) -> Vec<(Rect, Rgba)> {
    let mut out = vec![(Rect::new(0.0, 0.0, t.w, t.h), t.fill)];
    let heads = t.header_count();
    // The header's and the alternate rows' tint, row by row; merged cells that take in several
    // rows are one cell, tinted all over as their first row is.
    let band = |r: usize| -> Option<Rgba> {
        if r < heads {
            Some(t.header_fill)
        } else {
            t.stripe.filter(|_| (r - heads) % 2 == 1)
        }
    };
    for r in 0..t.rows {
        let tint = band(r);
        let mut run: Option<(f64, f64)> = None;
        for c in 0..t.cols {
            match t.merge_of(r, c).filter(|m| m[2] > m[0]) {
                None => {
                    let (x0, x1) = (t.col_x(c), t.col_x(c + 1));
                    run = Some(run.map_or((x0, x1), |(a, _)| (a, x1)));
                }
                Some(m) => {
                    if let (Some((a, b)), Some(s)) = (run.take(), tint) {
                        out.push((Rect::new(a, t.row_y(r), b, t.row_y(r + 1)), s));
                    }
                    if (m[0], m[1]) == (r, c) {
                        if let Some(s) = tint {
                            out.push((t.span_rect(r, c), s));
                        }
                    }
                }
            }
        }
        if let (Some((a, b)), Some(s)) = (run, tint) {
            out.push((Rect::new(a, t.row_y(r), b, t.row_y(r + 1)), s));
        }
    }
    // Cells with a fill of their own.
    for l in &t.cell_looks {
        if let (Some(c), true) = (l.fill, l.row < t.rows && l.col < t.cols && !t.covered(l.row, l.col)) {
            out.push((t.span_rect(l.row, l.col), c));
        }
    }
    out
}

fn texts(t: &TableData, fonts: &FontDb) -> Vec<CellText> {
    let mut out = vec![];
    for r in 0..t.rows {
        for c in 0..t.cols {
            if t.covered(r, c) {
                continue;
            }
            let text = t.display(r, c);
            if text.is_empty() {
                continue;
            }
            let (family, style, size, color) = t.cell_font(r, c);
            let Some(font) = face_for(fonts, &family, &style) else { continue };
            let inner = t.cell_inner(r, c);
            if inner.width() <= 1.0 || inner.height() <= 0.5 {
                continue;
            }
            let (align, valign) = t.cell_align(r, c);
            // Numbers line up on the right in body cells (as spreadsheets do), unless the cell or
            // the table is aligned otherwise.
            let own = t.cell_look(r, c).is_some_and(|l| l.halign.is_some());
            let numeric = !t.is_header(r) && !own && align == Align::Left && crate::chart::parse_number(&text).is_some();
            let lines = wrap_paras(&font, &text, size, inner.width());
            let n = lines.len().max(1);
            let lh = size * 1.2;
            let total = lh * n as f64;
            // Each line's glyphs centred in its slot.
            let (asc, desc) = (font.ascent.clamp(0.5, 1.2), font.descent.abs().min(0.6));
            let first = (lh - size * (asc + desc)) / 2.0 + size * asc;
            let (top, step) = match valign {
                VAlign::Top => (inner.y0, lh),
                VAlign::Bottom => ((inner.y1 - total).max(inner.y0), lh),
                VAlign::Justify if n > 1 && inner.height() > total => (inner.y0, lh + (inner.height() - total) / (n - 1) as f64),
                _ => ((inner.y0 + (inner.height() - total) / 2.0).max(inner.y0), lh),
            };
            let measure = |s: &str| font.shape(s).iter().map(|g| g.adv).sum::<f64>() * size;
            let mut runs = vec![];
            for (i, (line, lw, ends)) in lines.iter().enumerate() {
                let y = top + first + step * i as f64;
                let spread = match align {
                    Align::Justify | Align::JustifyCenter | Align::JustifyRight => !ends,
                    Align::JustifyAll => true,
                    _ => false,
                } && line.trim().contains(' ');
                if spread {
                    let words: Vec<&str> = line.split(' ').filter(|w| !w.is_empty()).collect();
                    let widths: Vec<f64> = words.iter().map(|w| measure(w)).collect();
                    let gaps = (words.len().max(2) - 1) as f64;
                    let extra = ((inner.width() - widths.iter().sum::<f64>()) / gaps).max(0.0);
                    let mut x = inner.x0;
                    for (w, ww) in words.iter().zip(&widths) {
                        runs.push((w.to_string(), x, y));
                        x += ww + extra;
                    }
                    continue;
                }
                let x = match align {
                    Align::Center | Align::JustifyCenter => inner.x0 + (inner.width() - lw) / 2.0,
                    Align::Right | Align::JustifyRight => inner.x1 - lw,
                    _ if numeric => inner.x1 - lw,
                    _ => inner.x0,
                };
                runs.push((line.clone(), x, y));
            }
            out.push(CellText { clip: t.span_rect(r, c), font, size, color, runs });
        }
    }
    out
}

/// The lines along the cells' sides, in runs of the same line, thinnest first (so a wider line
/// shows over a thinner one where they cross).
fn lines(t: &TableData) -> Vec<PlanLine> {
    // (horizontal?, the edge's coordinate, from, to, line)
    let mut runs: Vec<(bool, f64, f64, f64, CellLine)> = vec![];
    for k in 0..=t.rows {
        let y = if k == t.rows { t.h } else { t.row_y(k) };
        let mut cur: Option<(f64, f64, CellLine)> = None;
        for c in 0..t.cols {
            let (x0, x1) = (t.col_x(c), t.col_x(c + 1));
            let e = t.h_edge(k, c);
            match (e, cur.as_mut()) {
                (Some(l), Some(run)) if run.2 == l && (run.1 - x0).abs() < 1e-9 => run.1 = x1,
                _ => {
                    if let Some((a, b, l)) = cur.take() {
                        runs.push((true, y, a, b, l));
                    }
                    cur = e.map(|l| (x0, x1, l));
                }
            }
        }
        if let Some((a, b, l)) = cur.take() {
            runs.push((true, y, a, b, l));
        }
    }
    for k in 0..=t.cols {
        let x = if k == t.cols { t.w } else { t.col_x(k) };
        let mut cur: Option<(f64, f64, CellLine)> = None;
        for r in 0..t.rows {
            let (y0, y1) = (t.row_y(r), t.row_y(r + 1));
            let e = t.v_edge(k, r);
            match (e, cur.as_mut()) {
                (Some(l), Some(run)) if run.2 == l && (run.1 - y0).abs() < 1e-9 => run.1 = y1,
                _ => {
                    if let Some((a, b, l)) = cur.take() {
                        runs.push((false, x, a, b, l));
                    }
                    cur = e.map(|l| (y0, y1, l));
                }
            }
        }
        if let Some((a, b, l)) = cur.take() {
            runs.push((false, x, a, b, l));
        }
    }
    runs.sort_by(|a, b| a.4.width.total_cmp(&b.4.width));
    let mut out = vec![];
    let seg = |horizontal: bool, at: f64, a: f64, b: f64| -> BezPath {
        let mut p = BezPath::new();
        if horizontal {
            p.move_to((a, at));
            p.line_to((b, at));
        } else {
            p.move_to((at, a));
            p.line_to((at, b));
        }
        p
    };
    for (horizontal, at, a, b, l) in runs {
        match l.style.double() {
            Some((s1, _, s2)) => {
                // Two lines inside the line's width, reaching its corners.
                let (w1, w2) = (l.width * s1, l.width * s2);
                let half = l.width / 2.0;
                for (off, w) in [(-half + w1 / 2.0, w1), (half - w2 / 2.0, w2)] {
                    out.push(PlanLine { path: seg(horizontal, at + off, a - half, b + half), width: w.max(0.1), color: l.color, dashes: vec![], square: false });
                }
            }
            None => {
                let dashes = l.style.dashes(l.width);
                let square = dashes.is_empty();
                out.push(PlanLine { path: seg(horizontal, at, a, b), width: l.width, color: l.color, dashes, square });
            }
        }
    }
    out
}

pub fn draw(ctx: &Ctx, target: &mut Pixmap, t: &TableData, a: Affine, clip: Option<&Mask>) {
    let plan = plan(t, ctx.fonts);
    let mut paint = tiny_skia::Paint { anti_alias: true, ..Default::default() };
    for (r, c) in &plan.fills {
        if let Some(sp) = to_skia_path(&kurbo::Shape::to_path(r, 0.1)) {
            paint.set_color(skia_color(*c));
            target.fill_path(&sp, &paint, FillRule::Winding, skia_xf(a), clip);
        }
    }
    // A cell's own clip (its box, merged cells together).
    let cell_mask = |target: &Pixmap, cell: Rect| -> Option<Mask> {
        let mut m = Mask::new(target.width(), target.height())?;
        let sp = to_skia_path(&kurbo::Shape::to_path(&cell, 0.1))?;
        m.fill_path(&sp, FillRule::Winding, false, skia_xf(a));
        if let Some(c0) = clip {
            for (v, c) in m.data_mut().iter_mut().zip(c0.data()) {
                *v = ((*v as u32 * *c as u32) / 255) as u8;
            }
        }
        Some(m)
    };
    // Pictures and graphics, fitted whole into their cells.
    for o in &t.objects {
        if o.row >= t.rows || o.col >= t.cols || t.covered(o.row, o.col) {
            continue;
        }
        let cell = t.span_rect(o.row, o.col);
        let inner = t.cell_inner(o.row, o.col);
        if inner.width() <= 1.0 || inner.height() <= 1.0 {
            continue;
        }
        // Its place in the cell (fitted, then scaled, turned, slanted, flipped and moved) and
        // its mask: the cell, and the part of it that shows.
        let (own, pixels) = match &o.content {
            CellContent::Image(r) => (Rect::new(0.0, 0.0, r.w() as f64, r.h() as f64), true),
            CellContent::Graphic(n) => match n.page_bounds() {
                Some(b) if b.width() > 0.0 && b.height() > 0.0 => (b, false),
                _ => continue,
            },
        };
        let (at, shown) = o.placement(own, inner, pixels);
        let mut m = cell_mask(target, cell);
        if o.crop.iter().any(|v| *v > 0.0) {
            if let (Some(mask), Some(sp)) = (m.as_mut(), to_skia_path(&kurbo::Shape::to_path(&shown, 0.1))) {
                if let Some(mut crop) = Mask::new(target.width(), target.height()) {
                    crop.fill_path(&sp, FillRule::Winding, true, skia_xf(a * at));
                    for (v, c) in mask.data_mut().iter_mut().zip(crop.data()) {
                        *v = ((*v as u32 * *c as u32) / 255) as u8;
                    }
                }
            }
        }
        match &o.content {
            CellContent::Image(r) => {
                target.draw_pixmap(0, 0, r.0.as_ref().as_ref(), &tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Bicubic, ..Default::default() }, skia_xf(a * at), m.as_ref());
            }
            CellContent::Graphic(n) => {
                crate::render::render_node(ctx, n, target, a * at, m.as_ref());
            }
        }
    }
    // Cell text (what formulas compute), each in its cell's type and clipped to it.
    for ct in &plan.texts {
        let cell_clip = cell_mask(target, ct.clip);
        paint.set_color(skia_color(ct.color));
        for (run, x0, y) in &ct.runs {
            let mut x = *x0;
            for g in ct.font.shape(run).iter() {
                if let Some(gp) = ct.font.glyph_path(g.gid) {
                    let ga = a * Affine::translate((x + g.dx * ct.size, y - g.dy * ct.size)) * Affine::scale(ct.size);
                    target.fill_path(&gp, &paint, FillRule::Winding, skia_xf(ga), cell_clip.as_ref());
                }
                x += g.adv * ct.size;
            }
        }
    }
    // The lines along the cells, each in its style.
    for l in &plan.lines {
        let Some(sp) = to_skia_path(&l.path) else { continue };
        paint.set_color(skia_color(l.color));
        let mut st = tiny_skia::Stroke { width: l.width as f32, line_cap: if l.square { tiny_skia::LineCap::Square } else { tiny_skia::LineCap::Butt }, ..Default::default() };
        if !l.dashes.is_empty() {
            st.dash = tiny_skia::StrokeDash::new(l.dashes.iter().map(|d| (*d as f32).max(0.05)).collect(), 0.0);
        }
        target.stroke_path(&sp, &paint, &st, skia_xf(a), clip);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edges_take_the_cells_own_lines() {
        let mut t = TableData::new(300.0, 100.0, 4, 3);
        // The table's lines everywhere.
        assert!(t.h_edge(0, 0).is_some() && t.h_edge(2, 1).is_some() && t.v_edge(1, 0).is_some());
        // No inner lines: only the outline.
        let line = CellLine { width: 1.0, color: Rgba::BLACK, style: LineKind::Dashed };
        t.set_borders(0, 0, 3, 2, true, false, false, false, line);
        assert!(t.h_edge(0, 1).is_some() && t.h_edge(4, 1).is_some() && t.v_edge(0, 2).is_some() && t.v_edge(3, 2).is_some());
        assert!(t.h_edge(2, 1).is_none() && t.v_edge(1, 1).is_none());
        // A range of cells with an outline of its own (LibreOffice's «Solo borde exterior»).
        let thick = CellLine { width: 2.0, color: Rgba::hex(0xFF0000), style: LineKind::Double };
        t.set_borders(1, 1, 2, 2, true, false, false, false, thick);
        assert_eq!(t.h_edge(1, 1), Some(thick));
        assert_eq!(t.v_edge(1, 2), Some(thick));
        assert!(t.h_edge(2, 1).is_none());
        // One side toggled off by hand.
        t.set_border_line(1, 1, 2, 2, 1, CellLine::NONE);
        assert!(t.h_edge(1, 1).is_none() && t.h_edge(1, 2).is_none());
        assert_eq!(t.border_line_shows(1, 1, 2, 2, 3), Some(true));
        // Merged cells have no line inside.
        let mut m = TableData::new(200.0, 100.0, 3, 3);
        m.merge(0, 0, 1, 1);
        assert!(m.h_edge(1, 0).is_none() && m.v_edge(1, 0).is_none() && m.h_edge(2, 0).is_some());
        // Looks follow inserted rows.
        let mut r = TableData::new(200.0, 100.0, 3, 2);
        r.look_mut(1, 0).valign = Some(VAlign::Bottom);
        r.insert_row(1);
        assert_eq!(r.cell_align(2, 0).1, VAlign::Bottom);
        assert_eq!(r.cell_align(1, 0).1, VAlign::Bottom);
        r.delete_row(1);
        assert_eq!(r.cell_align(1, 0).1, VAlign::Bottom);
        assert_eq!(r.cell_align(0, 0).1, VAlign::Center);
    }

    #[test]
    fn merged_cells_draw_as_one() {
        let fonts = crate::text::FontDb::quick();
        let (bad_fills, bad_lines, texts) = merged_block_faults(&fonts);
        assert_eq!(bad_fills, 0, "a fill cuts through the merged cells");
        assert_eq!(bad_lines, 0, "a line runs inside the merged cells");
        assert_eq!(texts, 1, "the merged cells' text once, clipped to all of them");
    }
}

/// A table with alternate rows and cells merged across rows of both tints and two columns, and
/// what its plan does wrong there: fills that cut through the merged cells, lines inside them,
/// and how many texts are clipped to the whole of them (one is right). For the checks.
pub fn merged_block_faults(fonts: &FontDb) -> (usize, usize, usize) {
    let mut t = TableData::new(300.0, 120.0, 6, 3);
    t.stripe = Some(Rgba::hex(0xEEEEEE));
    for r in 0..6 {
        for c in 0..3 {
            t.set_cell(r, c, &format!("{r}{c}"));
        }
    }
    t.merge(1, 0, 3, 1);
    let block = t.span_rect(1, 0);
    let inside = block.inflate(-0.5, -0.5);
    let plan = plan(&t, fonts);
    let holds = |r: &Rect| r.x0 <= block.x0 + 1e-6 && r.y0 <= block.y0 + 1e-6 && r.x1 >= block.x1 - 1e-6 && r.y1 >= block.y1 - 1e-6;
    let bad_fills = plan.fills.iter().filter(|(r, _)| r.intersect(inside).area() > 1e-6 && !holds(r)).count();
    // A line (across or down) inside the merged cells.
    let bad_lines = plan
        .lines
        .iter()
        .filter(|l| {
            let b = kurbo::Shape::bounding_box(&l.path);
            let (across, down) = (b.x1.min(inside.x1) - b.x0.max(inside.x0), b.y1.min(inside.y1) - b.y0.max(inside.y0));
            if b.height() < 1e-9 {
                b.y0 > inside.y0 && b.y0 < inside.y1 && across > 1e-6
            } else {
                b.x0 > inside.x0 && b.x0 < inside.x1 && down > 1e-6
            }
        })
        .count();
    let texts = plan.texts.iter().filter(|c| (c.clip.x0 - block.x0).abs() < 1e-6 && (c.clip.y0 - block.y0).abs() < 1e-6 && (c.clip.x1 - block.x1).abs() < 1e-6 && (c.clip.y1 - block.y1).abs() < 1e-6).count();
    (bad_fills, bad_lines, texts)
}
