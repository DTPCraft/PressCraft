//! Drawing tables: the background, the header row and alternate row tints, the rules between
//! cells, and each cell's text set in the table's font, wrapped to the cell's width and clipped
//! to it.

use crate::model::*;
use crate::render::{skia_color, skia_xf, to_skia_path, Ctx};
use kurbo::{Affine, Rect};
use tiny_skia::{FillRule, Mask, Pixmap};

/// Lines of a cell's text (greedy word wrap) with their widths, in points at `size`.
pub fn wrap(font: &crate::text::FontData, text: &str, size: f64, width: f64) -> Vec<(String, f64)> {
    let measure = |s: &str| font.shape(s).iter().map(|g| g.adv).sum::<f64>() * size;
    let mut out = vec![];
    for para in text.split('\n') {
        let mut line = String::new();
        for word in para.split(' ') {
            let cand = if line.is_empty() { word.to_string() } else { format!("{line} {word}") };
            if !line.is_empty() && measure(&cand) > width {
                let w = measure(&line);
                out.push((std::mem::take(&mut line), w));
                line = word.to_string();
            } else {
                line = cand;
            }
        }
        let w = measure(&line);
        out.push((line, w));
    }
    out
}

pub fn draw(ctx: &Ctx, target: &mut Pixmap, t: &TableData, a: Affine, clip: Option<&Mask>) {
    let mut paint = tiny_skia::Paint { anti_alias: true, ..Default::default() };
    let fill_rect = |target: &mut Pixmap, paint: &mut tiny_skia::Paint, r: Rect, c: Rgba| {
        if let Some(sp) = to_skia_path(&kurbo::Shape::to_path(&r, 0.1)) {
            paint.set_color(skia_color(c));
            target.fill_path(&sp, paint, FillRule::Winding, skia_xf(a), clip);
        }
    };
    fill_rect(target, &mut paint, Rect::new(0.0, 0.0, t.w, t.h), t.fill);
    let heads = t.header_count();
    for r in 0..t.rows {
        let row = Rect::new(0.0, t.row_y(r), t.w, t.row_y(r + 1));
        if r < heads {
            fill_rect(target, &mut paint, row, t.header_fill);
        } else if let Some(s) = t.stripe {
            if (r - heads) % 2 == 1 {
                fill_rect(target, &mut paint, row, s);
            }
        }
    }
    // Cells with a fill of their own.
    for l in &t.cell_looks {
        if let (Some(c), true) = (l.fill, l.row < t.rows && l.col < t.cols && !t.covered(l.row, l.col)) {
            fill_rect(target, &mut paint, t.span_rect(l.row, l.col), c);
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
        let inner = cell.inset(-t.pad);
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
    // Cell text (what formulas compute).
    let face = ctx.fonts.face(&t.family, &t.style).or_else(|| ctx.fonts.face("Helvetica", "Regular"));
    let bold = ctx.fonts.face(&t.family, "Bold").or_else(|| face.clone());
    if let Some(face) = face {
        for r in 0..t.rows {
            for c in 0..t.cols {
                if t.covered(r, c) {
                    continue;
                }
                let text = t.display(r, c);
                if text.is_empty() {
                    continue;
                }
                let head = r < heads;
                let font = if head { bold.clone().unwrap_or(face.clone()) } else { face.clone() };
                let cell = t.span_rect(r, c);
                let inner = cell.inset(-t.pad);
                if inner.width() <= 1.0 || inner.height() <= 1.0 {
                    continue;
                }
                let lines = wrap(&font, &text, t.size, inner.width());
                let lh = t.size * 1.2;
                let total = lh * lines.len() as f64;
                let mut y = inner.y0 + ((inner.height() - total) / 2.0).max(0.0) + t.size * font.ascent.max(0.6) * 0.95;
                let cell_clip = cell_mask(target, cell);
                paint.set_color(skia_color(if head { t.header_color } else { t.color }));
                // Numbers line up on the right in body cells (as spreadsheets do), unless centred.
                let numeric = !head && t.align == Align::Left && crate::chart::parse_number(&text).is_some();
                for (line, lw) in &lines {
                    let x0 = match t.align {
                        Align::Center | Align::Justify => inner.x0 + (inner.width() - lw) / 2.0,
                        Align::Right => inner.x1 - lw,
                        _ if numeric => inner.x1 - lw,
                        _ => inner.x0,
                    };
                    let mut x = x0;
                    for g in font.shape(line).iter() {
                        if let Some(gp) = font.glyph_path(g.gid) {
                            let ga = a * Affine::translate((x + g.dx * t.size, y - g.dy * t.size)) * Affine::scale(t.size);
                            target.fill_path(&gp, &paint, FillRule::Winding, skia_xf(ga), cell_clip.as_ref());
                        }
                        x += g.adv * t.size;
                    }
                    y += lh;
                }
            }
        }
    }
    // Rules: each cell's right and bottom sides (merged cells as one), and the outline.
    if t.border_w > 0.0 {
        let mut b = kurbo::BezPath::new();
        for r in 0..t.rows {
            for c in 0..t.cols {
                if t.covered(r, c) {
                    continue;
                }
                let cell = t.span_rect(r, c);
                if cell.x1 < t.w - 1e-6 {
                    b.move_to((cell.x1, cell.y0));
                    b.line_to((cell.x1, cell.y1));
                }
                if cell.y1 < t.h - 1e-6 {
                    b.move_to((cell.x0, cell.y1));
                    b.line_to((cell.x1, cell.y1));
                }
            }
        }
        let outer = kurbo::Shape::to_path(&Rect::new(0.0, 0.0, t.w, t.h), 0.1);
        for el in outer.elements() {
            b.push(*el);
        }
        if let Some(sp) = to_skia_path(&b) {
            paint.set_color(skia_color(t.border));
            let st = tiny_skia::Stroke { width: t.border_w as f32, ..Default::default() };
            target.stroke_path(&sp, &paint, &st, skia_xf(a), clip);
        }
    }
    // Cells with an outline of their own, over the table's rules.
    for l in &t.cell_looks {
        let Some((c, w)) = l.border else { continue };
        if w <= 0.0 || l.row >= t.rows || l.col >= t.cols || t.covered(l.row, l.col) {
            continue;
        }
        if let Some(sp) = to_skia_path(&kurbo::Shape::to_path(&t.span_rect(l.row, l.col), 0.1)) {
            paint.set_color(skia_color(c));
            let st = tiny_skia::Stroke { width: w as f32, ..Default::default() };
            target.stroke_path(&sp, &paint, &st, skia_xf(a), clip);
        }
    }
}
