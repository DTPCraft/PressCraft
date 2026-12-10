//! Tables anchored in text that go on from frame to frame, split by rows (InDesign's way): the
//! table shows the rows that fit its frame; each frame after it gets a part with the rows that
//! go on there (the header rows again on top when the table repeats them), placed and remade by
//! the layout; what's edited in a part goes back to the table.

use crate::model::*;
use kurbo::{Affine, Point};

/// Every part of a table in the document: its id and the table it continues.
fn parts_of(doc: &Document) -> Vec<(u64, u64)> {
    let mut out = vec![];
    for pg in doc.pages.iter().chain(doc.masters.iter()) {
        for l in &pg.layers {
            l.walk(&mut |n| {
                if let Kind::Shape(ShapeData { geom: Geom::Table(t), .. }) = &n.kind {
                    if let Some(p) = &t.part {
                        out.push((n.id, p.of));
                    }
                }
            });
        }
    }
    out
}

/// Parts edited since they were made: what they hold, back in their tables.
pub fn take_back_parts(doc: &mut Document) {
    let mut edits: Vec<(u64, TableData, usize, usize, u64)> = vec![];
    for pg in doc.pages.iter().chain(doc.masters.iter()) {
        for l in &pg.layers {
            l.walk(&mut |n| {
                if let Kind::Shape(ShapeData { geom: Geom::Table(t), .. }) = &n.kind {
                    if let Some(p) = &t.part {
                        if t.content_hash() != p.hash {
                            edits.push((p.of, (**t).clone(), p.start, p.head, n.id));
                        }
                    }
                }
            });
        }
    }
    for (of, part, start, head, pid) in edits {
        if let Some(Kind::Shape(ShapeData { geom: Geom::Table(t), .. })) = doc.get_mut(of).map(|n| &mut n.kind) {
            t.take_back(&part, start, head);
        }
        // Taken: the part is current again.
        if let Some(Kind::Shape(ShapeData { geom: Geom::Table(t), .. })) = doc.get_mut(pid).map(|n| &mut n.kind) {
            let h = t.content_hash();
            if let Some(p) = &mut t.part {
                p.hash = h;
            }
        }
    }
}

/// Puts node `id` on the page of node `frame` (its first layer), when it's on another one.
fn onto_page_of(doc: &mut Document, id: u64, frame: u64) {
    let (fp, np) = (doc.find(frame).map(|x| (x.page, x.master)), doc.find(id).map(|x| (x.page, x.master)));
    if let (Some(fp), Some(np)) = (fp, np) {
        if fp != np {
            let moved = crate::ops::remove_nodes(doc, &[id]);
            if let Some(l) = doc.page_list_mut(fp.1).get_mut(fp.0).and_then(|pg| pg.layers.first_mut()) {
                l.children.extend(moved);
            }
        }
    }
}

/// The tables' pieces as the text set them (frame, table, top left in the frame, first and end
/// row): each table shows its first piece's rows, and each other piece is a part of it there.
pub fn sync_parts(doc: &mut Document, pieces: &[(u64, u64, Point, usize, usize)]) {
    let mut tables: Vec<u64> = vec![];
    for p in pieces {
        if !tables.contains(&p.1) {
            tables.push(p.1);
        }
    }
    let existing = parts_of(doc);
    let mut keep: Vec<u64> = vec![];
    for &aid in &tables {
        let mine: Vec<(u64, u64, Point, usize, usize)> = pieces.iter().copied().filter(|p| p.1 == aid).collect();
        let Some(orig) = doc.get(aid) else { continue };
        let Kind::Shape(ShapeData { geom: Geom::Table(t), xf, .. }) = &orig.kind else { continue };
        let (t, a, name) = ((**t).clone(), xf.a(), orig.name.clone());
        // The table shows the rows of its first frame.
        let first_end = mine.first().map(|p| p.4).unwrap_or(t.rows);
        let view = (mine.len() > 1 || first_end < t.rows).then_some(first_end);
        if let Some(Kind::Shape(ShapeData { geom: Geom::Table(tt), .. })) = doc.get_mut(aid).map(|n| &mut n.kind) {
            if tt.view != view {
                tt.view = view;
            }
        }
        let heads = if t.header && t.repeat_header { t.header_count().min(t.rows.saturating_sub(1)) } else { 0 };
        let c = a.as_coeffs();
        let linear = Affine::new([c[0], c[1], c[2], c[3], 0.0, 0.0]);
        let mut olds: Vec<u64> = existing.iter().filter(|(_, of)| *of == aid).map(|(id, _)| *id).collect();
        for &(frame, _, p, start, end) in mine.iter().skip(1) {
            let fxf = match doc.get(frame).map(|n| &n.kind) {
                Some(Kind::Text(tt)) => tt.xf.a(),
                _ => continue,
            };
            let at = fxf * p;
            let mut slice = t.slice(heads, start, end);
            let hash = slice.content_hash();
            slice.part = Some(TablePart { of: aid, start, head: heads, hash });
            let place = Xf::from(Affine::translate(at.to_vec2()) * linear);
            let id = if !olds.is_empty() {
                let id = olds.remove(0);
                if let Some(Kind::Shape(s)) = doc.get_mut(id).map(|n| &mut n.kind) {
                    s.geom = Geom::Table(Box::new(slice));
                    s.xf = place;
                }
                id
            } else {
                let id = doc.new_id();
                let label = format!("{} (continúa)", if name.trim().is_empty() { "Tabla" } else { name.trim() });
                let node = Node::new(id, &label, Kind::Shape(ShapeData { geom: Geom::Table(Box::new(slice)), fill: Paint::None, stroke: StrokeStyle::default(), xf: place, frame: false }));
                let Some(loc) = doc.find(frame) else { continue };
                if let Some(l) = doc.page_list_mut(loc.master).get_mut(loc.page).and_then(|pg| pg.layers.first_mut()) {
                    l.children.push(node);
                }
                id
            };
            onto_page_of(doc, id, frame);
            keep.push(id);
        }
    }
    // Parts no table needs now go, and tables no longer split show all their rows.
    let stale: Vec<u64> = existing.iter().map(|(id, _)| *id).filter(|id| !keep.contains(id)).collect();
    if !stale.is_empty() {
        crate::ops::remove_nodes(doc, &stale);
    }
    let mut shown: Vec<u64> = vec![];
    for pg in doc.pages.iter().chain(doc.masters.iter()) {
        for l in &pg.layers {
            l.walk(&mut |n| {
                if let Kind::Shape(ShapeData { geom: Geom::Table(t), .. }) = &n.kind {
                    if t.view.is_some() && !tables.contains(&n.id) {
                        shown.push(n.id);
                    }
                }
            });
        }
    }
    for id in shown {
        if let Some(Kind::Shape(ShapeData { geom: Geom::Table(t), .. })) = doc.get_mut(id).map(|n| &mut n.kind) {
            t.view = None;
        }
    }
}

/// Tables anchored in text never reach past their column: one wider than its frames' column
/// (less its paragraph's indents) is narrowed to it, its columns keeping their proportions.
/// True when one changed.
pub fn fit_text_tables(doc: &mut Document) -> bool {
    let mut fits: Vec<(u64, f64)> = vec![];
    for s in &doc.stories {
        // The narrowest column of the story's frames.
        let mut col_w = f64::MAX;
        for f in &s.frames {
            if let Some(Node { kind: Kind::Text(td), .. }) = doc.get(*f) {
                if td.kind == TextKind::Artistic {
                    continue;
                }
                for c in crate::compose::frame_columns(td) {
                    col_w = col_w.min(c.1 - c.0);
                }
            }
        }
        if col_w == f64::MAX {
            continue;
        }
        for p in &s.paras {
            let Some(aid) = p.anchor else { continue };
            let avail = (col_w - p.fmt.left_indent.max(0.0) - p.fmt.right_indent.max(0.0)).max(24.0);
            if let Some(Node { kind: Kind::Shape(ShapeData { geom: Geom::Table(t), .. }), .. }) = doc.get(aid) {
                if t.part.is_none() && t.w > avail + 0.01 {
                    fits.push((aid, avail));
                }
            }
        }
    }
    for (id, w) in &fits {
        if let Some(Node { kind: Kind::Shape(ShapeData { geom: Geom::Table(t), .. }), .. }) = doc.get_mut(*id) {
            t.w = *w;
        }
    }
    !fits.is_empty()
}
