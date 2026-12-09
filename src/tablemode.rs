//! Tabla: the mode for tables (InDesign's, Pages' and Numbers' tables, in Pixelmator's look).
//! Its palette creates and removes tables, inserts and deletes rows and columns, merges and
//! splits cells and sizes rows and columns (a height or width, the best one for what they hold,
//! or all the same). «Crear tabla» asks for the name, columns and rows (General), the header rows
//! and whether the table may be split across pages (Opciones) and a look (Estilos). Each cell
//! holds text, a formula (=SUMA(A1:A3)), a picture or a graphic. The Celdas tool chooses cells
//! (drag for several); a double click types into one on the Lienzo.

use crate::app::{App, DocTab};
use crate::model::*;
use crate::tools::{Drag, Tool};
use eframe::egui::{self, Color32, Pos2, RichText, Stroke, Vec2};
use kurbo::{Affine, Point};
use crate::theme::Tip;

/// «Crear tabla»: what the dialog asks.
#[derive(Clone, Debug, PartialEq)]
pub struct TableDraft {
    pub name: String,
    pub rows: usize,
    pub cols: usize,
    pub header: bool,
    pub heads: usize,
    pub repeat_header: bool,
    pub keep_whole: bool,
    pub style: usize,
    /// The section shown: 0 General, 1 Opciones, 2 Estilos.
    pub section: u8,
}

impl Default for TableDraft {
    fn default() -> Self {
        TableDraft { name: "Tabla".into(), rows: 6, cols: 4, header: true, heads: 1, repeat_header: true, keep_whole: true, style: 0, section: 0 }
    }
}

/// A look for tables: header, alternate rows, background, lines and text.
pub struct TableStyle {
    pub name: &'static str,
    pub header_fill: u32,
    pub header_color: u32,
    pub stripe: Option<u32>,
    pub fill: u32,
    pub border: u32,
    pub border_w: f64,
    pub color: u32,
}

pub const TABLE_STYLES: [TableStyle; 8] = [
    TableStyle { name: "Básica", header_fill: 0xF2F2F7, header_color: 0x1D1D1F, stripe: None, fill: 0xFFFFFF, border: 0xD1D1D6, border_w: 0.75, color: 0x1D1D1F },
    TableStyle { name: "Grafito", header_fill: 0x3A3A3C, header_color: 0xFFFFFF, stripe: Some(0xF2F2F7), fill: 0xFFFFFF, border: 0xC7C7CC, border_w: 0.5, color: 0x1D1D1F },
    TableStyle { name: "Azul", header_fill: 0x007AFF, header_color: 0xFFFFFF, stripe: Some(0xEAF3FF), fill: 0xFFFFFF, border: 0xB7D4F5, border_w: 0.5, color: 0x1D1D1F },
    TableStyle { name: "Verde", header_fill: 0x2E9E5B, header_color: 0xFFFFFF, stripe: Some(0xE8F6EE), fill: 0xFFFFFF, border: 0xBFE3CC, border_w: 0.5, color: 0x1D1D1F },
    TableStyle { name: "Violeta", header_fill: 0x5A22B8, header_color: 0xFFFFFF, stripe: Some(0xF1ECFB), fill: 0xFFFFFF, border: 0xBDB3D6, border_w: 0.75, color: 0x1D1D1F },
    TableStyle { name: "Naranja", header_fill: 0xF57C00, header_color: 0xFFFFFF, stripe: Some(0xFFF2E0), fill: 0xFFFFFF, border: 0xF5C99A, border_w: 0.5, color: 0x1D1D1F },
    TableStyle { name: "Solo líneas", header_fill: 0xFFFFFF, header_color: 0x1D1D1F, stripe: None, fill: 0xFFFFFF, border: 0x1D1D1F, border_w: 0.5, color: 0x1D1D1F },
    TableStyle { name: "Noche", header_fill: 0x1C1C1E, header_color: 0xFFFFFF, stripe: Some(0x2C2C2E), fill: 0x242426, border: 0x48484A, border_w: 0.5, color: 0xF2F2F7 },
];

impl TableStyle {
    pub fn apply(&self, t: &mut TableData) {
        t.header_fill = Rgba::hex(self.header_fill);
        t.header_color = Rgba::hex(self.header_color);
        t.stripe = self.stripe.map(Rgba::hex);
        t.fill = Rgba::hex(self.fill);
        t.border = Rgba::hex(self.border);
        t.border_w = self.border_w;
        t.color = Rgba::hex(self.color);
    }
    /// A small picture of the look: the header and three rows.
    fn paint(&self, p: &egui::Painter, r: egui::Rect) {
        let c = |h: u32| Color32::from_rgb((h >> 16) as u8, (h >> 8) as u8, h as u8);
        p.rect_filled(r, 3.0, c(self.fill));
        let rh = r.height() / 4.0;
        p.rect_filled(egui::Rect::from_min_size(r.min, Vec2::new(r.width(), rh)), egui::CornerRadius { nw: 3, ne: 3, sw: 0, se: 0 }, c(self.header_fill));
        if let Some(s) = self.stripe {
            p.rect_filled(egui::Rect::from_min_size(r.min + Vec2::new(0.0, rh * 2.0), Vec2::new(r.width(), rh)), 0.0, c(s));
        }
        let line = Stroke::new(0.8, c(self.border));
        for k in 1..4 {
            let y = r.top() + rh * k as f32;
            p.line_segment([egui::pos2(r.left(), y), egui::pos2(r.right(), y)], line);
        }
        for k in 1..3 {
            let x = r.left() + r.width() * k as f32 / 3.0;
            p.line_segment([egui::pos2(x, r.top()), egui::pos2(x, r.bottom())], line);
        }
        p.rect_stroke(r, 3.0, line, egui::StrokeKind::Inside);
    }
}

/// A table's object, mutable, inside a document tab.
pub(crate) fn table_mut(t: &mut DocTab, id: u64) -> Option<&mut TableData> {
    match t.doc.get_mut(id).map(|n| &mut n.kind) {
        Some(Kind::Shape(ShapeData { geom: Geom::Table(tb), .. })) => Some(tb),
        _ => None,
    }
}

impl App {
    /// A table object, its map from its units to the page, and its page.
    pub(crate) fn table_of(&self, id: u64) -> Option<(&TableData, Affine, usize)> {
        let tab = self.tab()?;
        let n = tab.doc.get(id)?;
        let Kind::Shape(s) = &n.kind else { return None };
        let Geom::Table(t) = &s.geom else { return None };
        Some((t, s.xf.a(), tab.page_of(id)?))
    }

    /// The table the palette speaks of: the chosen one, or the one whose cells are chosen.
    pub(crate) fn table_target(&self) -> Option<u64> {
        let tab = self.tab()?;
        tab.sel.iter().copied().find(|id| self.table_of(*id).is_some()).or_else(|| self.table_cell.map(|c| c.0).filter(|id| self.table_of(*id).is_some() && tab.sel.contains(id)))
    }

    /// The chosen cells: the table, first row and column, last row and column — grown to take in
    /// whole merged cells.
    pub(crate) fn cell_range(&self) -> Option<(u64, usize, usize, usize, usize)> {
        let (id, r, c) = self.table_cell?;
        let (t, _, _) = self.table_of(id)?;
        let (er, ec) = self.table_cell_end.unwrap_or((r, c));
        let (mut a, mut b, mut cc, mut d) = (r.min(er).min(t.rows - 1), c.min(ec).min(t.cols - 1), r.max(er).min(t.rows - 1), c.max(ec).min(t.cols - 1));
        loop {
            let mut grown = false;
            for m in &t.merges {
                let overlaps = m[0] <= cc && m[2] >= a && m[1] <= d && m[3] >= b;
                if overlaps && (m[0] < a || m[1] < b || m[2] > cc || m[3] > d) {
                    a = a.min(m[0]);
                    b = b.min(m[1]);
                    cc = cc.max(m[2]);
                    d = d.max(m[3]);
                    grown = true;
                }
            }
            if !grown {
                break;
            }
        }
        Some((id, a, b, cc, d))
    }

    fn table_edit(&mut self, id: u64, label: &str, f: impl FnOnce(&mut TableData)) {
        self.edit(label, |t| {
            if let Some(tb) = table_mut(t, id) {
                f(tb);
            }
        });
    }

    fn table_live(&mut self, id: u64, label: &str, f: impl FnOnce(&mut TableData)) {
        self.live_edit(label, |t| {
            if let Some(tb) = table_mut(t, id) {
                f(tb);
            }
        });
    }

    /// The tables on a page that answer the pointer (visible, unlocked), bottom to top.
    fn tables_on(&self, page: usize) -> Vec<u64> {
        let Some(tab) = self.tab() else { return vec![] };
        let Some(pg) = tab.pages().get(page) else { return vec![] };
        let mut out = vec![];
        fn walk(n: &Node, out: &mut Vec<u64>) {
            if !n.visible || n.locked {
                return;
            }
            if let Kind::Shape(ShapeData { geom: Geom::Table(_), .. }) = &n.kind {
                out.push(n.id);
            }
            for c in &n.children {
                walk(c, out);
            }
        }
        for l in &pg.layers {
            walk(l, &mut out);
        }
        out
    }

    /// The table cell under a page point: the topmost table and the cell (its merged cells'
    /// first).
    pub(crate) fn cell_under(&self, page: usize, p: Point) -> Option<(u64, usize, usize)> {
        for id in self.tables_on(page).into_iter().rev() {
            let Some((t, xf, _)) = self.table_of(id) else { continue };
            if let Some((r, c)) = t.cell_at(xf.inverse() * p) {
                let (r, c) = t.anchor(r, c);
                return Some((id, r, c));
            }
        }
        None
    }

    /// The Celdas tool's press: a cell chosen (⇧: the cells up to it); a drag chooses more.
    pub(crate) fn cell_press(&mut self, page: usize, p: Point, shift: bool) -> bool {
        self.cell_typing = None;
        match self.cell_under(page, p) {
            Some((id, r, c)) => {
                if shift && self.table_cell.is_some_and(|x| x.0 == id) {
                    self.table_cell_end = Some((r, c));
                } else {
                    self.table_cell = Some((id, r, c));
                    self.table_cell_end = None;
                }
                if let Some(t) = self.tab_mut() {
                    t.sel = vec![id];
                }
                self.drag = Drag::CellRange { table: id, page };
            }
            None => {
                self.table_cell = None;
                self.table_cell_end = None;
                if let Some(t) = self.tab_mut() {
                    t.sel.clear();
                }
            }
        }
        true
    }

    /// Dragging over cells: the chosen range runs to the cell under the pointer.
    pub(crate) fn cell_drag(&mut self, table: u64, page: usize, pos: Pos2) {
        let p = self.to_page(page, pos);
        let Some((t, xf, _)) = self.table_of(table) else { return };
        if let Some((r, c)) = t.cell_at(xf.inverse() * p) {
            if self.table_cell.is_some_and(|x| (x.1, x.2) != (r, c)) || self.table_cell_end.is_some() {
                self.table_cell_end = Some((r, c));
            }
        }
    }

    /// A double click in a table cell types into it, there on the Lienzo.
    pub(crate) fn cell_double_click(&mut self, page: usize, p: Point) -> bool {
        let Some((id, r, c)) = self.cell_under(page, p) else { return false };
        self.table_cell = Some((id, r, c));
        self.table_cell_end = None;
        if let Some(t) = self.tab_mut() {
            t.sel = vec![id];
        }
        self.cell_typing = Some((id, r, c));
        self.cell_focus = 0;
        true
    }

    /// The chosen cells on the Lienzo: tinted, with a frame round them.
    pub(crate) fn paint_cells(&self, painter: &egui::Painter, view: egui::Rect) {
        let Some((id, a, b, c, d)) = self.cell_range() else { return };
        let Some((t, xf, page)) = self.table_of(id) else { return };
        let Some(tab) = self.tab() else { return };
        if !tab.sel.contains(&id) {
            return;
        }
        let r = kurbo::Rect::new(t.col_x(b), t.row_y(a), t.col_x(d + 1), t.row_y(c + 1));
        let q: Vec<Pos2> = [Point::new(r.x0, r.y0), Point::new(r.x1, r.y0), Point::new(r.x1, r.y1), Point::new(r.x0, r.y1)].iter().map(|p| crate::canvas::page_to_screen(tab, view, page, xf * *p)).collect();
        let accent = self.pal.accent;
        painter.add(egui::Shape::convex_polygon(q.clone(), accent.gamma_multiply(0.14), Stroke::NONE));
        painter.add(egui::Shape::closed_line(q, Stroke::new(2.0, accent)));
    }

    /// Typing into a cell on the Lienzo: a field over it, with the cell's text (a formula as
    /// written). ↩ goes to the cell below, ⇥ to the next one (⇧⇥ back), ⇧↩ starts a new line,
    /// Esc or a click elsewhere ends.
    pub(crate) fn cell_editor(&mut self, ctx: &egui::Context) {
        let Some((id, r, c)) = self.cell_typing else { return };
        let Some((t, xf, page)) = self.table_of(id) else {
            self.cell_typing = None;
            return;
        };
        if r >= t.rows || c >= t.cols {
            self.cell_typing = None;
            return;
        }
        let Some(tab) = self.tab() else { return };
        let cell = t.span_rect(r, c);
        let q = [Point::new(cell.x0, cell.y0), Point::new(cell.x1, cell.y1)].map(|p| crate::canvas::page_to_screen(tab, self.canvas_rect, page, xf * p));
        let rect = egui::Rect::from_two_pos(q[0], q[1]);
        let zoom = (tab.zoom * xf.determinant().abs().sqrt()) as f32;
        let mut text = t.cell(r, c).to_string();
        let (rows, cols) = (t.rows, t.cols);
        let size = (t.size as f32 * zoom).clamp(9.0, 40.0);
        // Its keys first, before the field takes them.
        let take = |key: egui::Key, shift: bool| -> bool {
            ctx.input_mut(|i| {
                let at = i.events.iter().position(|e| matches!(e, egui::Event::Key { key: k, pressed: true, modifiers, .. } if *k == key && modifiers.shift == shift && !modifiers.command && !modifiers.alt));
                if let Some(at) = at {
                    i.events.remove(at);
                    i.events.retain(|e| !matches!(e, egui::Event::Key { key: k, pressed: false, .. } if *k == key));
                    true
                } else {
                    false
                }
            })
        };
        let esc = take(egui::Key::Escape, false);
        let enter = take(egui::Key::Enter, false);
        let fwd = take(egui::Key::Tab, false);
        let back = take(egui::Key::Tab, true);
        let next = if enter {
            Some(((r + 1).min(rows - 1), c))
        } else if fwd {
            Some(if c + 1 < cols { (r, c + 1) } else { ((r + 1).min(rows - 1), 0) })
        } else if back {
            Some(if c > 0 { (r, c - 1) } else { (r.saturating_sub(1), cols - 1) })
        } else {
            None
        }
        .map(|(nr, nc)| t.anchor(nr, nc));
        if esc {
            self.cell_typing = None;
            return;
        }
        if let Some((nr, nc)) = next {
            self.table_cell = Some((id, nr, nc));
            self.table_cell_end = None;
            self.cell_typing = Some((id, nr, nc));
            self.cell_focus = 0;
            return;
        }
        let edit_id = egui::Id::new(("cell-typing", id, r, c));
        let accent = self.pal.accent;
        let focus_frames = self.cell_focus;
        let mut stop = false;
        let mut changed = false;
        egui::Area::new(egui::Id::new("cell-editor")).order(egui::Order::Foreground).fixed_pos(rect.min).show(ctx, |ui| {
            egui::Frame::new().fill(Color32::WHITE).stroke(Stroke::new(2.0, accent)).corner_radius(2).show(ui, |ui| {
                let resp = ui.add_sized(
                    rect.size().max(Vec2::new(60.0, 22.0)),
                    egui::TextEdit::multiline(&mut text).id(edit_id).font(egui::FontId::proportional(size)).text_color(Color32::from_gray(25)).frame(egui::Frame::NONE).desired_rows(1),
                );
                if !resp.has_focus() {
                    // It takes the keys as it opens; once it lets them go (a click elsewhere),
                    // typing ends.
                    if focus_frames < 3 {
                        resp.request_focus();
                    } else {
                        stop = true;
                    }
                }
                changed = resp.changed();
            });
        });
        self.cell_focus = self.cell_focus.saturating_add(1);
        if changed {
            self.table_live(id, "Texto de la celda", |tb| tb.set_cell(r, c, &text));
        }
        if stop {
            self.cell_typing = None;
        }
    }

    /// «Crear tabla»: the table on the page, the width of its columns (at most the margins'),
    /// a row 22 points high; when it may be split and doesn't fit, a part on each next page
    /// (with the header rows again, when asked).
    pub(crate) fn create_table(&mut self, d: &TableDraft) {
        let Some(tab) = self.tab() else { return };
        // A text frame being typed in: the table goes in its text, at the caret, as wide as its
        // column (it flows on to the next column and frame).
        let in_frame = tab.text.as_ref().is_some_and(|te| matches!(tab.doc.get(te.node).map(|n| &n.kind), Some(Kind::Text(t)) if t.kind == TextKind::Frame));
        if in_frame {
            let (rows, cols) = (d.rows.clamp(1, 500), d.cols.clamp(1, 50));
            let heads = if d.header { d.heads.clamp(1, rows) } else { 0 };
            let mut t = TableData::new(cols as f64 * 96.0, rows as f64 * 22.0, rows, cols);
            if heads > 0 {
                for k in 0..cols {
                    t.set_cell(0, k, &format!("Columna {}", k + 1));
                }
            }
            t.header = heads > 0;
            t.heads = heads.max(1);
            t.repeat_header = d.repeat_header;
            t.name = d.name.clone();
            TABLE_STYLES[d.style % TABLE_STYLES.len()].apply(&mut t);
            let name = if d.name.trim().is_empty() { "Tabla".to_string() } else { d.name.trim().to_string() };
            self.anchor_table_in_text(t, &name);
            return;
        }
        let page = tab.page;
        let Some(pg) = tab.pages().get(page).cloned() else { return };
        let m = pg.margins;
        let content_w = (pg.w - m[1] - m[3]).max(60.0);
        let (rows, cols) = (d.rows.clamp(1, 500), d.cols.clamp(1, 50));
        let w = (cols as f64 * 96.0).min(content_w);
        let row_h = 22.0;
        let x0 = m[1] + (content_w - w) / 2.0;
        let y0 = m[0];
        let avail = (pg.h - m[0] - m[2]).max(row_h * 2.0);
        let heads = if d.header { d.heads.clamp(1, rows) } else { 0 };
        let style = &TABLE_STYLES[d.style % TABLE_STYLES.len()];
        let fit = ((avail / row_h).floor() as usize).max(heads + 1);
        // Each part: its first body row and how many body rows it has.
        let mut parts: Vec<(usize, usize, bool)> = vec![];
        if d.keep_whole || rows <= fit {
            parts.push((0, rows, true));
        } else {
            let mut next = 0;
            let mut first = true;
            while next < rows {
                let room = if first || !d.repeat_header { fit } else { fit - heads };
                let n = room.min(rows - next);
                parts.push((next, n, first));
                next += n;
                first = false;
            }
        }
        let make = |from: usize, n: usize, first: bool| -> TableData {
            let with_heads = if first { heads.min(n) } else if d.repeat_header { heads } else { 0 };
            let total = if first { n } else { n + with_heads };
            let mut t = TableData::new(w, total as f64 * row_h, total.max(1), cols);
            for k in 0..cols {
                t.set_cell(0, k, "");
            }
            // Header rows: «Columna n» in the first.
            if with_heads > 0 {
                for k in 0..cols {
                    t.set_cell(0, k, &format!("Columna {}", k + 1));
                }
            }
            t.header = with_heads > 0;
            t.heads = with_heads.max(1);
            t.repeat_header = d.repeat_header;
            t.keep_whole = d.keep_whole;
            t.name = d.name.clone();
            let _ = from;
            style.apply(&mut t);
            t
        };
        let tables: Vec<TableData> = parts.iter().map(|(from, n, first)| make(*from, *n, *first)).collect();
        let name = if d.name.trim().is_empty() { "Tabla".to_string() } else { d.name.trim().to_string() };
        let mut made = vec![];
        self.edit("Crear tabla", |t| {
            let count = tables.len();
            for (k, tb) in tables.into_iter().enumerate() {
                let pi = page + k;
                // More pages as the table needs them (like the one it starts on).
                while t.pages().len() <= pi {
                    let id = t.doc.new_id();
                    let mut p = Page::new(id, "", pg.w, pg.h);
                    p.margins = pg.margins;
                    p.columns = pg.columns;
                    p.gutter = pg.gutter;
                    p.master = pg.master;
                    p.bg = pg.bg;
                    let lid = t.doc.new_id();
                    p.layers.push(Node::new(lid, "Capa 1", Kind::Group));
                    let masters = t.masters_view;
                    t.doc.page_list_mut(masters).push(p);
                    crate::ops::renumber(&mut t.doc);
                }
                let id = t.doc.new_id();
                let label = if count > 1 { format!("{name} ({} de {count})", k + 1) } else { name.clone() };
                t.insert(pi, Node::new(id, &label, Kind::Shape(ShapeData { geom: Geom::Table(Box::new(tb)), fill: Paint::None, stroke: StrokeStyle::default(), xf: Xf::translate(x0, y0), frame: false })));
                made.push(id);
            }
            t.page = page;
            t.sel = made.first().copied().into_iter().collect();
        });
        if let Some(id) = made.first() {
            self.table_cell = Some((*id, 0, 0));
            self.table_cell_end = None;
        }
        if made.len() > 1 {
            let now = self.graph.now;
            self.notify(format!("La tabla sigue en {} Lienzos.", made.len()), now);
        }
    }

    /// The best heights for the rows (what their text needs, wrapped) and widths for the
    /// columns (their longest line), in points.
    fn optimal_heights(&self, t: &TableData) -> Vec<f64> {
        let face = self.fonts.face(&t.family, &t.style).or_else(|| self.fonts.face(crate::text::DEFAULT_FAMILY, "Regular"));
        let lh = t.size * 1.2;
        (0..t.rows)
            .map(|r| {
                let mut best = lh + 2.0 * t.pad;
                for c in 0..t.cols {
                    if t.covered(r, c) || t.merge_of(r, c).is_some_and(|m| m[2] > m[0]) {
                        continue;
                    }
                    let w = (t.span_rect(r, c).width() - 2.0 * t.pad).max(4.0);
                    let txt = t.display(r, c);
                    let lines = match &face {
                        Some(f) if !txt.is_empty() => crate::tables::wrap(f, &txt, t.size, w).len(),
                        _ => 1,
                    };
                    let mut h = lines as f64 * lh + 2.0 * t.pad;
                    if t.object_at(r, c).is_some() {
                        h = h.max(48.0);
                    }
                    best = best.max(h);
                }
                best.ceil()
            })
            .collect()
    }

    fn optimal_widths(&self, t: &TableData) -> Vec<f64> {
        let face = self.fonts.face(&t.family, &t.style).or_else(|| self.fonts.face(crate::text::DEFAULT_FAMILY, "Regular"));
        let bold = self.fonts.face(&t.family, "Bold").or_else(|| face.clone());
        (0..t.cols)
            .map(|c| {
                let mut best: f64 = 24.0;
                for r in 0..t.rows {
                    if t.covered(r, c) || t.merge_of(r, c).is_some_and(|m| m[3] > m[1]) {
                        continue;
                    }
                    let txt = t.display(r, c);
                    let f = if t.is_header(r) { &bold } else { &face };
                    let w = txt.split('\n').map(|l| f.as_ref().map(|f| f.shape(l).iter().map(|g| g.adv).sum::<f64>() * t.size).unwrap_or(l.chars().count() as f64 * t.size * 0.55)).fold(0.0, f64::max);
                    best = best.max(w + 2.0 * t.pad + 4.0);
                }
                best.ceil()
            })
            .collect()
    }

    /// Tabla's palette: the table, its rows and columns, its cells, sizes, options and look.
    pub(crate) fn table_palette(&mut self, ui: &mut egui::Ui) {
        use crate::theme::{fold_section, section};
        let pal = self.pal;
        let target = self.table_target();
        section(ui, &pal, "Tabla", None, |ui| {
            ui.horizontal_wrapped(|ui| {
                if crate::dialogs_ui::primary(ui, &pal, "Crear tabla…") {
                    self.dialog = Some(crate::dialogs::Dialog::CreateTable(TableDraft::default()));
                }
                if let Some(id) = target {
                    if ui.button("Eliminar tabla").clicked() {
                        self.edit("Eliminar tabla", |t| {
                            crate::ops::remove_nodes(&mut t.doc, &[id]);
                            t.sel.clear();
                        });
                        self.table_cell = None;
                        self.table_cell_end = None;
                        self.cell_typing = None;
                    }
                }
            });
            if target.is_none() {
                crate::theme::note(ui, "Crea una tabla, o elige una con Selección o Celdas. Con Celdas, un clic elige una celda, arrastrar elige varias y doble clic escribe en ella.");
            }
        });
        let Some(id) = target else { return };
        let Some((t0, _, _)) = self.table_of(id) else { return };
        let t0 = t0.clone();
        let range = self.cell_range().filter(|x| x.0 == id).map(|x| (x.1, x.2, x.3, x.4));
        let (ra, ca, rb, cb) = range.unwrap_or((0, 0, 0, 0));
        let n_rows = rb - ra + 1;
        let n_cols = cb - ca + 1;
        // Rows and columns: as many as are chosen, above or below, left or right.
        section(ui, &pal, "Filas y columnas", None, |ui| {
            if range.is_none() {
                crate::theme::note(ui, "Elige una celda con la herramienta Celdas.");
            }
            ui.add_enabled_ui(range.is_some(), |ui| {
                let mut act: Option<u8> = None;
                let w = ((ui.available_width() - 8.0) / 3.0).floor();
                let tiles: [(&str, &str, &str, u8); 6] = [
                    ("table-row-above", "Filas arriba", "Insertar filas encima de las elegidas", 0),
                    ("table-row-below", "Filas abajo", "Insertar filas debajo de las elegidas", 1),
                    ("table-row-delete", "Eliminar filas", "Quitar las filas elegidas", 2),
                    ("table-col-left", "Columnas izq.", "Insertar columnas a la izquierda de las elegidas", 3),
                    ("table-col-right", "Columnas der.", "Insertar columnas a la derecha de las elegidas", 4),
                    ("table-col-delete", "Eliminar col.", "Quitar las columnas elegidas", 5),
                ];
                for row in tiles.chunks(3) {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        for (icon, label, tip, k) in row {
                            if action_tile(ui, &pal, icon, label, w).tip(*tip).clicked() {
                                act = Some(*k);
                            }
                        }
                    });
                }
                if let Some(k) = act {
                    let label = ["Insertar filas", "Insertar filas", "Eliminar filas", "Insertar columnas", "Insertar columnas", "Eliminar columnas"][k as usize];
                    self.table_edit(id, label, |tb| match k {
                        0 => {
                            for _ in 0..n_rows {
                                tb.insert_row(ra);
                            }
                        }
                        1 => {
                            for _ in 0..n_rows {
                                tb.insert_row(rb + 1);
                            }
                        }
                        2 => {
                            for _ in 0..n_rows.min(tb.rows.saturating_sub(1)) {
                                tb.delete_row(ra);
                            }
                        }
                        3 => {
                            for _ in 0..n_cols {
                                tb.insert_col(ca);
                            }
                        }
                        4 => {
                            for _ in 0..n_cols {
                                tb.insert_col(cb + 1);
                            }
                        }
                        _ => {
                            for _ in 0..n_cols.min(tb.cols.saturating_sub(1)) {
                                tb.delete_col(ca);
                            }
                        }
                    });
                    if matches!(k, 2 | 5) {
                        self.table_cell = Some((id, ra.min(t0.rows.saturating_sub(2)), ca.min(t0.cols.saturating_sub(2))));
                        self.table_cell_end = None;
                    }
                }
            });
        });
        // Cells: merge, split, and what the first chosen one holds.
        section(ui, &pal, "Celdas", None, |ui| {
            ui.add_enabled_ui(range.is_some(), |ui| {
                let w = ((ui.available_width() - 4.0) / 2.0).floor();
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    let merged_here = t0.merge_of(ra, ca).is_some();
                    if action_tile(ui, &pal, "table-merge", "Combinar celdas", w).tip("Las celdas elegidas pasan a ser una").clicked() && (n_rows > 1 || n_cols > 1) {
                        self.table_edit(id, "Combinar celdas", |tb| tb.merge(ra, ca, rb, cb));
                        self.table_cell_end = None;
                    }
                    if action_tile(ui, &pal, "table-split", "Dividir celdas", w).tip("Las celdas combinadas vuelven a ser celdas sueltas").clicked() && merged_here {
                        self.table_edit(id, "Dividir celdas", |tb| {
                            tb.unmerge(ra, ca);
                        });
                    }
                });
            });
            // The chosen cells' own fill and outline.
            if range.is_some() {
                ui.add_space(4.0);
                let (look_fill, look_border) = t0.cell_look(t0.anchor(ra, ca).0, t0.anchor(ra, ca).1).map(|l| (l.fill, l.border)).unwrap_or((None, None));
                let mut new_look: Option<(Option<Rgba>, Option<(Rgba, f64)>)> = None;
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Relleno").size(12.0));
                    let mut c = look_fill.unwrap_or(Rgba::CLEAR);
                    if crate::colorui::edit_or_none(ui, &mut c) {
                        new_look = Some(((c.a > 0.0).then_some(c), look_border));
                    }
                    ui.label(RichText::new("Contorno").size(12.0));
                    let (mut bc, mut bw) = look_border.unwrap_or((Rgba::CLEAR, 1.0));
                    if crate::colorui::edit_or_none(ui, &mut bc) {
                        new_look = Some((look_fill, (bc.a > 0.0).then_some((bc, bw.max(0.25)))));
                    }
                    if look_border.is_some() && crate::theme::num_field!(ui, &mut bw, 0.0..=20.0, ui.add(crate::units::Num::new(&mut bw).range(0.0..=20.0).speed(0.1).max_decimals(2).suffix(" pt"))).changed() {
                        new_look = Some((look_fill, Some((bc, bw))));
                    }
                });
                if (look_fill.is_some() || look_border.is_some()) && ui.small_button("Como la tabla").tip("Quita el relleno y el contorno propios de las celdas elegidas").clicked() {
                    new_look = Some((None, None));
                }
                if let Some((f, b)) = new_look {
                    self.table_edit(id, "Relleno y contorno de celdas", |tb| {
                        for r in ra..=rb {
                            for c in ca..=cb {
                                if !tb.covered(r, c) {
                                    tb.set_cell_look(r, c, f, b);
                                }
                            }
                        }
                    });
                }
            }
            if let Some((r, c, _, _)) = range {
                let (r, c) = t0.anchor(r, c);
                ui.add_space(4.0);
                ui.label(RichText::new(format!("Celda {}{}", crate::formulas::col_name(c), r + 1)).font(crate::theme::semibold(12.0)).color(pal.ink));
                let mut text = t0.cell(r, c).to_string();
                let resp = ui.add(egui::TextEdit::multiline(&mut text).desired_rows(2).desired_width(f32::INFINITY).hint_text("Texto, o una fórmula: =SUMA(A1:A3)"));
                if resp.changed() {
                    self.table_live(id, "Texto de la celda", |tb| tb.set_cell(r, c, &text));
                }
                if text.starts_with('=') {
                    let shown = t0.display(r, c);
                    ui.label(RichText::new(format!("Resultado: {shown}")).size(12.0).color(if shown.starts_with('#') { pal.warn } else { pal.accent }));
                }
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Imagen…").tip("Una imagen dentro de la celda, entera").clicked() {
                        #[cfg(not(any(target_os = "android", target_os = "ios")))]
                        if let Some(path) = crate::fileio::pick_place() {
                            match crate::fileio::load_image(&path) {
                                Ok(pm) => self.table_edit(id, "Imagen en la celda", |tb| tb.set_object(r, c, Some(CellContent::Image(Raster(std::sync::Arc::new(pm)))))),
                                Err(e) => {
                                    let now = self.graph.now;
                                    self.notify(format!("No se pudo abrir la imagen: {e}"), now);
                                }
                            }
                        }
                    }
                    let copied = self.clipboard.clone();
                    if ui.add_enabled(!copied.is_empty(), egui::Button::new("Pegar gráfico")).tip("Lo copiado (formas, textos, un gráfico…) dentro de la celda").clicked() {
                        let mut g = Node::new(0, "Gráfico de la celda", Kind::Group);
                        g.children = copied;
                        self.table_edit(id, "Gráfico en la celda", |tb| tb.set_object(r, c, Some(CellContent::Graphic(Box::new(g)))));
                    }
                    if ui.button("Gráfico de datos").tip("Un gráfico de columnas pequeño dentro de la celda").clicked() {
                        let mut ch = crate::chart::Chart::new(crate::chart::ChartKind::Column);
                        ch.w = 200.0;
                        ch.h = 130.0;
                        ch.legend = crate::chart::LegendPos::None;
                        ch.show_title = false;
                        let node = Node::new(0, "Gráfico", Kind::Shape(ShapeData { geom: Geom::Chart(Box::new(ch)), fill: Paint::None, stroke: StrokeStyle::default(), xf: Xf::default(), frame: false }));
                        self.table_edit(id, "Gráfico en la celda", |tb| tb.set_object(r, c, Some(CellContent::Graphic(Box::new(node)))));
                    }
                    if t0.object_at(r, c).is_some() && ui.button("Quitar").tip("Quita la imagen o el gráfico de la celda").clicked() {
                        self.table_edit(id, "Quitar de la celda", |tb| tb.set_object(r, c, None));
                    }
                });
                crate::theme::note(ui, "Fórmulas: =A1+B2, =SUMA(A1:A5), =PROMEDIO, MIN, MAX, CONTAR, PRODUCTO, REDONDEAR, SI… separadas con «;».");
            }
        });
        // The chosen cell's picture or graphic: its fit, size, turn, slant, flips, place and mask.
        if let Some((r, c, _, _)) = range {
            let (r, c) = t0.anchor(r, c);
            if let Some(o) = t0.object_at(r, c).cloned() {
                self.cell_object_card(ui, id, r, c, &o);
            }
        }
        // Size: rows' height and columns' width.
        section(ui, &pal, "Tamaño", None, |ui| {
            ui.add_enabled_ui(range.is_some(), |ui| {
                let unit = self.tab().map(|t| t.doc.unit).unwrap_or(Unit::Pt);
                let k = self.tab().map(|t| t.doc.unit.pts(t.doc.dpi)).unwrap_or(1.0);
                let u = format!(" {}", unit.short());
                let hs = t0.row_heights();
                let ws = t0.col_widths();
                let mut h = hs.get(ra).copied().unwrap_or(20.0) / k;
                let mut w = ws.get(ca).copied().unwrap_or(60.0) / k;
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Altura").size(12.0));
                    if crate::theme::num_field!(ui, &mut h, 0.1..=10000.0, ui.add(crate::units::Num::new(&mut h).range(0.1..=10000.0).speed(0.2).max_decimals(2).suffix(u.clone()))).changed() {
                        let mut nh = hs.clone();
                        for v in nh.iter_mut().take(rb + 1).skip(ra) {
                            *v = h * k;
                        }
                        self.table_live(id, "Altura de las filas", |tb| tb.set_row_heights(&nh));
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Altura óptima").tip("Cada fila elegida tan alta como su texto necesita").clicked() {
                        let best = self.optimal_heights(&t0);
                        let mut nh = hs.clone();
                        for i in ra..=rb {
                            nh[i] = best[i];
                        }
                        self.table_edit(id, "Altura óptima", |tb| tb.set_row_heights(&nh));
                    }
                    if ui.button("Distribuir filas").tip("Las filas elegidas (o todas) con la misma altura").clicked() {
                        let (a, b) = if n_rows > 1 { (ra, rb) } else { (0, t0.rows - 1) };
                        self.table_edit(id, "Distribuir filas", |tb| tb.distribute_rows(a, b));
                    }
                });
                ui.add_space(2.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Ancho").size(12.0));
                    if crate::theme::num_field!(ui, &mut w, 0.1..=10000.0, ui.add(crate::units::Num::new(&mut w).range(0.1..=10000.0).speed(0.2).max_decimals(2).suffix(u.clone()))).changed() {
                        let mut nw = ws.clone();
                        for v in nw.iter_mut().take(cb + 1).skip(ca) {
                            *v = w * k;
                        }
                        self.table_live(id, "Ancho de las columnas", |tb| tb.set_col_widths(&nw));
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Ancho óptimo").tip("Cada columna elegida tan ancha como su texto más largo").clicked() {
                        let best = self.optimal_widths(&t0);
                        let mut nw = ws.clone();
                        for i in ca..=cb {
                            nw[i] = best[i];
                        }
                        self.table_edit(id, "Ancho óptimo", |tb| tb.set_col_widths(&nw));
                    }
                    if ui.button("Distribuir columnas").tip("Las columnas elegidas (o todas) con el mismo ancho").clicked() {
                        let (a, b) = if n_cols > 1 { (ca, cb) } else { (0, t0.cols - 1) };
                        self.table_edit(id, "Distribuir columnas", |tb| tb.distribute_cols(a, b));
                    }
                });
            });
        });
        // Options: header rows and splitting.
        fold_section(ui, &pal, "table-options", "Opciones", true, |ui| {
            let mut t = t0.clone();
            ui.horizontal(|ui| {
                ui.checkbox(&mut t.header, "Filas de cabecera");
                ui.add_enabled_ui(t.header, |ui| {
                    let mut hs = t.heads.max(1);
                    if crate::theme::num_field!(ui, &mut hs, 1..=20, ui.add(crate::units::Num::new(&mut hs).range(1..=20))).changed() {
                        t.heads = hs;
                    }
                });
            });
            ui.checkbox(&mut t.repeat_header, "Repetir las filas de cabecera").tip("En cada Lienzo por el que siga la tabla");
            ui.checkbox(&mut t.keep_whole, "No dividir la tabla en varios Lienzos");
            if t != t0 {
                self.table_live(id, "Opciones de la tabla", |tb| {
                    tb.header = t.header;
                    tb.heads = t.heads;
                    tb.repeat_header = t.repeat_header;
                    tb.keep_whole = t.keep_whole;
                });
            }
        });
        // The look: ready styles, then each part.
        fold_section(ui, &pal, "table-style", "Estilo", true, |ui| {
            let mut pick = None;
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(5.0, 5.0);
                for (i, s) in TABLE_STYLES.iter().enumerate() {
                    let (r, resp) = ui.allocate_exact_size(Vec2::new(54.0, 36.0), egui::Sense::click());
                    s.paint(ui.painter(), r.shrink(3.0));
                    if resp.hovered() {
                        ui.painter().rect_stroke(r, 5.0, Stroke::new(1.5, pal.accent), egui::StrokeKind::Inside);
                    }
                    if resp.tip(s.name).clicked() {
                        pick = Some(i);
                    }
                }
            });
            if let Some(i) = pick {
                self.table_edit(id, "Estilo de tabla", |tb| TABLE_STYLES[i].apply(tb));
            }
            self.table_look(ui, id, &t0);
        });
    }

    /// A cell's picture or graphic: how it fits, its size, turn, slant, flips, where it sits and
    /// what of it shows (⌥-drag moves it in the cell on the Lienzo).
    fn cell_object_card(&mut self, ui: &mut egui::Ui, id: u64, r: usize, c: usize, o0: &CellObject) {
        let pal = self.pal;
        crate::theme::section(ui, &pal, "Contenido de la celda", None, |ui| {
            let mut o = o0.clone();
            let mut fit = o.fit;
            crate::theme::segmented(ui, &pal, &mut fit, &[(CellFit::Fit, "Encajar"), (CellFit::Fill, "Rellenar"), (CellFit::Original, "Original")], ui.available_width());
            o.fit = fit;
            egui::Grid::new("cell-object").num_columns(2).spacing([8.0, 6.0]).show(ui, |ui| {
                ui.label("Escala");
                let mut pct = o.scale * 100.0;
                if crate::theme::num_field!(ui, &mut pct, 1.0..=2000.0, ui.add(crate::units::Num::new(&mut pct).range(1.0..=2000.0).speed(0.5).suffix(" %"))).changed() {
                    o.scale = pct / 100.0;
                }
                ui.end_row();
                ui.label("Rotación");
                crate::theme::num_field!(ui, &mut o.rotate, -360.0..=360.0, ui.add(crate::units::Num::new(&mut o.rotate).range(-360.0..=360.0).speed(0.5).suffix("°")));
                ui.end_row();
                ui.label("Inclinación");
                crate::theme::num_field!(ui, &mut o.skew, -80.0..=80.0, ui.add(crate::units::Num::new(&mut o.skew).range(-80.0..=80.0).speed(0.5).suffix("°")));
                ui.end_row();
                ui.label("Mover");
                ui.horizontal(|ui| {
                    crate::theme::num_field!(ui, &mut o.dx, ui.add(crate::units::Num::new(&mut o.dx).speed(0.5).max_decimals(1).prefix("X ").suffix(" pt")));
                    crate::theme::num_field!(ui, &mut o.dy, ui.add(crate::units::Num::new(&mut o.dy).speed(0.5).max_decimals(1).prefix("Y ").suffix(" pt")));
                });
                ui.end_row();
                ui.label("Reflejar");
                ui.horizontal(|ui| {
                    ui.toggle_value(&mut o.flip_h, "Horizontal");
                    ui.toggle_value(&mut o.flip_v, "Vertical");
                });
                ui.end_row();
            });
            ui.label(egui::RichText::new("Máscara").size(11.0).color(pal.muted)).tip("Lo que se oculta de cada lado del contenido");
            egui::Grid::new("cell-crop").num_columns(4).spacing([6.0, 6.0]).show(ui, |ui| {
                for (k, name) in ["Izq.", "Arriba", "Der.", "Abajo"].iter().enumerate() {
                    ui.label(*name);
                    let mut pct = o.crop[k] * 100.0;
                    if crate::theme::num_field!(ui, &mut pct, 0.0..=49.0, ui.add(crate::units::Num::new(&mut pct).range(0.0..=49.0).speed(0.3).max_decimals(0).suffix(" %"))).changed() {
                        o.crop[k] = pct / 100.0;
                    }
                    if k % 2 == 1 {
                        ui.end_row();
                    }
                }
            });
            ui.horizontal_wrapped(|ui| {
                if ui.button("Restablecer").tip("Encajado, sin girar, mover ni recortar").clicked() {
                    let content = o.content.clone();
                    o = CellObject::new(r, c, content);
                }
            });
            crate::theme::note(ui, "En el Lienzo, ⌥ y arrastrar mueve el contenido dentro de la celda.");
            if o != *o0 {
                self.table_live(id, "Contenido de la celda", |tb| {
                    if let Some(x) = tb.objects.iter_mut().find(|x| x.row == r && x.col == c) {
                        *x = o;
                    }
                });
            }
        });
    }

    /// Each part of a table's look: text, header, rows, background, lines, inner margin.
    fn table_look(&mut self, ui: &mut egui::Ui, id: u64, t0: &TableData) {
        let pal = self.pal;
        let mut t = t0.clone();
        egui::Grid::new("table-look").num_columns(2).spacing([8.0, 6.0]).show(ui, |ui| {
            ui.label("Tamaño");
            crate::theme::num_field!(ui, &mut t.size, 4.0..=96.0, ui.add(crate::units::Num::new(&mut t.size).range(4.0..=96.0).suffix(" pt")));
            ui.end_row();
            ui.label("Alineación");
            crate::theme::segmented(ui, &pal, &mut t.align, &[(Align::Left, "icon:text-align-start"), (Align::Center, "icon:text-align-center"), (Align::Right, "icon:text-align-end")], 120.0);
            ui.end_row();
            ui.label("Texto");
            crate::colorui::edit(ui, &mut t.color);
            ui.end_row();
            ui.label("Cabecera");
            ui.horizontal(|ui| {
                crate::colorui::edit(ui, &mut t.header_fill);
                crate::colorui::edit(ui, &mut t.header_color);
            });
            ui.end_row();
            ui.label("Filas alternas");
            ui.horizontal(|ui| {
                let mut on = t.stripe.is_some();
                if ui.checkbox(&mut on, "").changed() {
                    t.stripe = on.then_some(Rgba::hex(0xF2F2F7));
                }
                if let Some(s) = &mut t.stripe {
                    crate::colorui::edit(ui, s);
                }
            });
            ui.end_row();
            ui.label("Fondo");
            crate::colorui::edit(ui, &mut t.fill);
            ui.end_row();
            ui.label("Líneas");
            ui.horizontal(|ui| {
                crate::colorui::edit(ui, &mut t.border);
                crate::theme::num_field!(ui, &mut t.border_w, 0.0..=20.0, ui.add(crate::units::Num::new(&mut t.border_w).range(0.0..=20.0).speed(0.05).suffix(" pt")));
            });
            ui.end_row();
            ui.label("Margen interno");
            crate::theme::num_field!(ui, &mut t.pad, 0.0..=60.0, ui.add(crate::units::Num::new(&mut t.pad).range(0.0..=60.0).suffix(" pt")));
            ui.end_row();
        });
        if t != *t0 {
            self.table_live(id, "Estilo de tabla", |tb| *tb = t);
        }
    }

    /// The «Crear tabla» dialog's body: General, Opciones and Estilos; true when it closes.
    pub(crate) fn table_dialog(&mut self, ui: &mut egui::Ui, d: &mut TableDraft, escape: bool) -> bool {
        let pal = self.pal;
        let mut close = escape;
        ui.set_width(440.0);
        let mut sec = d.section;
        crate::theme::segmented(ui, &pal, &mut sec, &[(0, "General"), (1, "Opciones"), (2, "Estilos")], 440.0);
        d.section = sec;
        ui.add_space(10.0);
        match d.section {
            0 => {
                egui::Grid::new("table-dlg-general").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
                    ui.label("Nombre");
                    ui.add(egui::TextEdit::singleline(&mut d.name).desired_width(260.0));
                    ui.end_row();
                    ui.label("Columnas");
                    crate::theme::num_field!(ui, &mut d.cols, 1..=50, ui.add(crate::units::Num::new(&mut d.cols).range(1..=50)));
                    ui.end_row();
                    ui.label("Filas");
                    crate::theme::num_field!(ui, &mut d.rows, 1..=500, ui.add(crate::units::Num::new(&mut d.rows).range(1..=500)));
                    ui.end_row();
                });
            }
            1 => {
                ui.label(RichText::new("Cabecera").font(crate::theme::semibold(12.5)));
                ui.horizontal(|ui| {
                    ui.checkbox(&mut d.header, "Filas de cabecera");
                    ui.add_enabled_ui(d.header, |ui| {
                        crate::theme::num_field!(ui, &mut d.heads, 1..=20, ui.add(crate::units::Num::new(&mut d.heads).range(1..=20)));
                    });
                });
                ui.add_enabled_ui(d.header, |ui| {
                    ui.checkbox(&mut d.repeat_header, "Repetir las filas de cabecera").tip("En cada Lienzo por el que siga la tabla");
                });
                ui.add_space(8.0);
                ui.label(RichText::new("Lienzos").font(crate::theme::semibold(12.5)));
                ui.checkbox(&mut d.keep_whole, "No dividir la tabla en varios Lienzos").tip("Sin esta opción, una tabla más alta que el Lienzo sigue en los siguientes (se añaden los que hagan falta).");
            }
            _ => {
                // Four to a row, each with its name under it, all inside the dialog.
                let gap = 8.0;
                let tile: f32 = ((440.0 - 3.0 * gap) / 4.0_f32).floor();
                for row in TABLE_STYLES.chunks(4).enumerate() {
                    let (k, styles) = row;
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = gap;
                        for (j, s) in styles.iter().enumerate() {
                            let i = k * 4 + j;
                            let (r, resp) = ui.allocate_exact_size(Vec2::new(tile, tile * 0.62 + 18.0), egui::Sense::click());
                            let pic = egui::Rect::from_min_size(r.min, Vec2::new(tile, tile * 0.62));
                            s.paint(ui.painter(), pic.shrink(4.0));
                            if d.style == i {
                                ui.painter().rect_stroke(pic, 6.0, Stroke::new(2.0, pal.accent), egui::StrokeKind::Inside);
                            } else if resp.hovered() {
                                ui.painter().rect_stroke(pic, 6.0, Stroke::new(1.0, pal.line), egui::StrokeKind::Inside);
                            }
                            ui.painter().text(egui::pos2(pic.center().x, pic.bottom() + 9.0), egui::Align2::CENTER_CENTER, s.name, egui::FontId::proportional(11.0), if d.style == i { pal.accent } else { pal.muted });
                            if resp.clicked() {
                                d.style = i;
                            }
                        }
                    });
                    ui.add_space(4.0);
                }
            }
        }
        ui.add_space(14.0);
        ui.horizontal(|ui| {
            if crate::dialogs_ui::secondary(ui, "Cancelar") {
                close = true;
            }
            if crate::dialogs_ui::primary(ui, &pal, "Crear tabla") {
                let draft = d.clone();
                self.create_table(&draft);
                // Made, the table stays chosen with the selection tool.
                self.set_tool(Tool::Move);
                close = true;
            }
        });
        close
    }

    /// PRESSCRAFT_TEST=tablemode: Tabla's sample: a table with a merged header, a formula, a
    /// picture and a graphic in cells, some cells chosen.
    pub(crate) fn test_table_mode(&mut self) {
        self.set_persona(crate::app::Persona::Table);
        let has_table = self.tab().is_some_and(|t| t.sel.first().is_some_and(|id| self.table_of(*id).is_some()));
        if !has_table {
            let tab = self.table_sample_tab();
            self.docs.push(tab);
            self.active = self.docs.len() - 1;
        }
        self.set_tool(Tool::Cell);
        if let Some(id) = self.tab().and_then(|t| t.sel.first().copied()) {
            self.table_cell = Some((id, 2, 1));
            self.table_cell_end = Some((3, 2));
        }
    }

    /// A Form page with an example table (Tabla's sample).
    pub(crate) fn table_sample_tab(&self) -> DocTab {
        let doc = crate::sample::new_document(&crate::sample::NewDoc {
            title: "Tabla".into(),
            kind: DocKind::Layout,
            w: 595.0,
            h: 842.0,
            pages: 1,
            facing: false,
            margins: 48.0,
            columns: 1,
            gutter: 12.0,
            bleed: 0.0,
            dpi: 300.0,
            unit: Unit::Mm,
            color: ColorMode::Cmyk,
            profile: None,
            transparent: false,
        });
        let mut tab = DocTab::new(doc, None);
        let rows = [
            ["Ventas del trimestre", "", "", ""],
            ["Producto", "Unidades", "Precio", "Total"],
            ["Cuadernos", "120", "3,50", "=B3*C3"],
            ["Lápices", "300", "0,80", "=B4*C4"],
            ["Carpetas", "75", "4,20", "=B5*C5"],
            ["Total", "=SUMA(B3:B5)", "", "=SUMA(D3:D5)"],
        ];
        let mut t = TableData::new(460.0, rows.len() as f64 * 24.0, rows.len(), 4);
        for (r, row) in rows.iter().enumerate() {
            for (c, v) in row.iter().enumerate() {
                t.set_cell(r, c, v);
            }
        }
        t.heads = 2;
        TABLE_STYLES[2].apply(&mut t);
        t.merge(0, 0, 0, 3);
        t.align = Align::Left;
        t.name = "Ventas".into();
        let mut ch = crate::chart::Chart::new(crate::chart::ChartKind::Pie);
        ch.w = 160.0;
        ch.h = 120.0;
        ch.legend = crate::chart::LegendPos::None;
        ch.show_title = false;
        let id = tab.doc.new_id();
        let node = Node::new(id, "Ventas", Kind::Shape(ShapeData { geom: Geom::Table(Box::new(t)), fill: Paint::None, stroke: StrokeStyle::default(), xf: Xf::translate(67.0, 80.0), frame: false }));
        tab.insert(0, node);
        // A second table with a picture and a chart in its cells.
        let mut u = TableData::new(460.0, 150.0, 2, 3);
        u.set_cell(0, 0, "Foto");
        u.set_cell(0, 1, "Gráfico");
        u.set_cell(0, 2, "Nota");
        u.set_cell(1, 2, "Cada celda guarda texto, fórmulas, imágenes o gráficos.");
        TABLE_STYLES[0].apply(&mut u);
        let mut hs = u.row_heights();
        hs[0] = 24.0;
        hs[1] = 126.0;
        u.set_row_heights(&hs);
        let photo = crate::raster::landscape(320, 200, false);
        u.set_object(1, 0, Some(CellContent::Image(Raster(std::sync::Arc::new(photo)))));
        u.set_object(1, 1, Some(CellContent::Graphic(Box::new(Node::new(0, "Gráfico", Kind::Shape(ShapeData { geom: Geom::Chart(Box::new(ch)), fill: Paint::None, stroke: StrokeStyle::default(), xf: Xf::default(), frame: false }))))));
        let uid = tab.doc.new_id();
        tab.insert(0, Node::new(uid, "Fotos y gráficos", Kind::Shape(ShapeData { geom: Geom::Table(Box::new(u)), fill: Paint::None, stroke: StrokeStyle::default(), xf: Xf::translate(67.0, 330.0), frame: false })));
        tab.sel = vec![id];
        tab.need_fit = true;
        tab
    }
}

/// A tile of the palette: an icon over a short name (Pixelmator's action tiles).
fn action_tile(ui: &mut egui::Ui, pal: &crate::theme::Pal, icon: &str, label: &str, w: f32) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(Vec2::new(w.max(60.0), 46.0), egui::Sense::click());
    let enabled = ui.is_enabled();
    let fill = if resp.hovered() && enabled { pal.hover } else { pal.field };
    ui.painter().rect_filled(r, 8.0, fill);
    let ink = if enabled { pal.ink } else { pal.muted.gamma_multiply(0.6) };
    crate::icons::paint(ui, icon, egui::Rect::from_center_size(r.center() - Vec2::new(0.0, 8.0), Vec2::splat(18.0)), ink);
    ui.painter().text(r.center() + Vec2::new(0.0, 13.0), egui::Align2::CENTER_CENTER, label, egui::FontId::proportional(9.5), ink);
    resp
}
