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
    for r in 0..t.rows {
        let row = Rect::new(0.0, t.row_y(r), t.w, t.row_y(r + 1));
        if t.header && r == 0 {
            fill_rect(target, &mut paint, row, t.header_fill);
        } else if let Some(s) = t.stripe {
            let body = if t.header { r - 1 } else { r };
            if body % 2 == 1 {
                fill_rect(target, &mut paint, row, s);
            }
        }
    }
    // Cell text.
    let face = ctx.fonts.face(&t.family, &t.style).or_else(|| ctx.fonts.face("Helvetica", "Regular"));
    let bold = ctx.fonts.face(&t.family, "Bold").or_else(|| face.clone());
    if let Some(face) = face {
        for r in 0..t.rows {
            for c in 0..t.cols {
                let text = t.cell(r, c);
                if text.is_empty() {
                    continue;
                }
                let head = t.header && r == 0;
                let font = if head { bold.clone().unwrap_or(face.clone()) } else { face.clone() };
                let cell = t.cell_rect(r, c);
                let inner = cell.inset(-t.pad);
                if inner.width() <= 1.0 || inner.height() <= 1.0 {
                    continue;
                }
                let lines = wrap(&font, text, t.size, inner.width());
                let lh = t.size * 1.2;
                let total = lh * lines.len() as f64;
                let mut y = inner.y0 + ((inner.height() - total) / 2.0).max(0.0) + t.size * font.ascent.max(0.6) * 0.95;
                let mut cell_clip = Mask::new(target.width(), target.height());
                if let (Some(m), Some(sp)) = (cell_clip.as_mut(), to_skia_path(&kurbo::Shape::to_path(&cell, 0.1))) {
                    m.fill_path(&sp, FillRule::Winding, false, skia_xf(a));
                    if let Some(c0) = clip {
                        for (v, c) in m.data_mut().iter_mut().zip(c0.data()) {
                            *v = ((*v as u32 * *c as u32) / 255) as u8;
                        }
                    }
                }
                paint.set_color(skia_color(if head { t.header_color } else { t.color }));
                for (line, lw) in &lines {
                    let x0 = match t.align {
                        Align::Center | Align::Justify => inner.x0 + (inner.width() - lw) / 2.0,
                        Align::Right => inner.x1 - lw,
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
    // Rules.
    if t.border_w > 0.0 {
        let mut b = kurbo::BezPath::new();
        for c in 1..t.cols {
            let x = t.col_x(c);
            b.move_to((x, 0.0));
            b.line_to((x, t.h));
        }
        for r in 1..t.rows {
            let y = t.row_y(r);
            b.move_to((0.0, y));
            b.line_to((t.w, y));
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
}
