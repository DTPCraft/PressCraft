//! Tabla: the mode for tables (InDesign's, Pages' and Numbers' tables, in Pixelmator's look).
//! Its palette creates and removes tables, inserts and deletes rows and columns, merges and
//! splits cells and sizes rows and columns (a height or width, the best one for what they hold,
//! or all the same). «Crear tabla» asks for the name, columns and rows (General), the header rows
//! and whether the table may be split across pages (Opciones) and a look (Estilos). Each cell
//! holds text, a formula (=SUMA(A1:A3)), a picture or a graphic. The Celdas tool chooses cells
//! (drag for several); a double click types into one on the Lienzo.

use crate::app::{App, DocTab};
use crate::model::*;
use crate::model_ext::{CellFont, CellLine, LineKind};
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
    /// The area dragged on the Lienzo (its page and rectangle): the table fills it.
    pub area: Option<(usize, kurbo::Rect)>,
    /// For the text being typed in: the table goes in it, as wide as its column.
    pub in_text: bool,
}

impl Default for TableDraft {
    fn default() -> Self {
        TableDraft { name: "Tabla".into(), rows: 6, cols: 4, header: true, heads: 1, repeat_header: true, keep_whole: true, style: 0, section: 0, area: None, in_text: false }
    }
}

/// A look for tables: header, alternate rows, background, lines (which of them show: the
/// outline, between rows, between columns) and text.
pub struct TableStyle {
    pub name: &'static str,
    pub header_fill: u32,
    pub header_color: u32,
    pub stripe: Option<u32>,
    pub fill: u32,
    pub border: u32,
    pub border_w: f64,
    pub color: u32,
    pub rules: [bool; 3],
}

const LINES: [bool; 3] = [true; 3];

/// The ready-made looks (Numbers' variety): plain, lines only, minimal and banded; a header in
/// several colours; banded rows in colour; dark.
pub const TABLE_STYLES: [TableStyle; 16] = [
    TableStyle { name: "Básica", header_fill: 0xF2F2F7, header_color: 0x1D1D1F, stripe: None, fill: 0xFFFFFF, border: 0xD1D1D6, border_w: 0.75, color: 0x1D1D1F, rules: LINES },
    TableStyle { name: "Solo líneas", header_fill: 0xFFFFFF, header_color: 0x1D1D1F, stripe: None, fill: 0xFFFFFF, border: 0x1D1D1F, border_w: 0.5, color: 0x1D1D1F, rules: LINES },
    TableStyle { name: "Mínima", header_fill: 0xFFFFFF, header_color: 0x1D1D1F, stripe: None, fill: 0xFFFFFF, border: 0xC7C7CC, border_w: 0.5, color: 0x3A3A3C, rules: [false, true, false] },
    TableStyle { name: "Bandas grises", header_fill: 0xE5E5EA, header_color: 0x1D1D1F, stripe: Some(0xF2F2F7), fill: 0xFFFFFF, border: 0xE5E5EA, border_w: 0.5, color: 0x1D1D1F, rules: [false; 3] },
    TableStyle { name: "Grafito", header_fill: 0x3A3A3C, header_color: 0xFFFFFF, stripe: Some(0xF2F2F7), fill: 0xFFFFFF, border: 0xC7C7CC, border_w: 0.5, color: 0x1D1D1F, rules: LINES },
    TableStyle { name: "Azul", header_fill: 0x007AFF, header_color: 0xFFFFFF, stripe: Some(0xEAF3FF), fill: 0xFFFFFF, border: 0xB7D4F5, border_w: 0.5, color: 0x1D1D1F, rules: LINES },
    TableStyle { name: "Índigo", header_fill: 0x5856D6, header_color: 0xFFFFFF, stripe: Some(0xEEEEFB), fill: 0xFFFFFF, border: 0xC9C8F2, border_w: 0.5, color: 0x1D1D1F, rules: LINES },
    TableStyle { name: "Violeta", header_fill: 0x5A22B8, header_color: 0xFFFFFF, stripe: Some(0xF1ECFB), fill: 0xFFFFFF, border: 0xBDB3D6, border_w: 0.75, color: 0x1D1D1F, rules: LINES },
    TableStyle { name: "Verde", header_fill: 0x2E9E5B, header_color: 0xFFFFFF, stripe: Some(0xE8F6EE), fill: 0xFFFFFF, border: 0xBFE3CC, border_w: 0.5, color: 0x1D1D1F, rules: LINES },
    TableStyle { name: "Turquesa", header_fill: 0x1F93A8, header_color: 0xFFFFFF, stripe: Some(0xE4F4F7), fill: 0xFFFFFF, border: 0xAFDCE5, border_w: 0.5, color: 0x1D1D1F, rules: LINES },
    TableStyle { name: "Naranja", header_fill: 0xF57C00, header_color: 0xFFFFFF, stripe: Some(0xFFF2E0), fill: 0xFFFFFF, border: 0xF5C99A, border_w: 0.5, color: 0x1D1D1F, rules: LINES },
    TableStyle { name: "Rojo", header_fill: 0xD93B30, header_color: 0xFFFFFF, stripe: Some(0xFDECEA), fill: 0xFFFFFF, border: 0xF2B8B3, border_w: 0.5, color: 0x1D1D1F, rules: LINES },
    TableStyle { name: "Bandas azules", header_fill: 0xD6E6FB, header_color: 0x0B3F86, stripe: Some(0xEEF5FE), fill: 0xFFFFFF, border: 0xD6E6FB, border_w: 0.5, color: 0x1D1D1F, rules: [false; 3] },
    TableStyle { name: "Bandas verdes", header_fill: 0xD4EFDD, header_color: 0x14532D, stripe: Some(0xEDF8F1), fill: 0xFFFFFF, border: 0xD4EFDD, border_w: 0.5, color: 0x1D1D1F, rules: [false; 3] },
    TableStyle { name: "Noche", header_fill: 0x1C1C1E, header_color: 0xFFFFFF, stripe: Some(0x2C2C2E), fill: 0x242426, border: 0x48484A, border_w: 0.5, color: 0xF2F2F7, rules: LINES },
    TableStyle { name: "Pizarra", header_fill: 0x1F2937, header_color: 0xF9FAFB, stripe: Some(0x2B3646), fill: 0x243040, border: 0x3D4A5C, border_w: 0.5, color: 0xE5E7EB, rules: LINES },
];

/// The ready-made look named `name` (Básica when there's none).
pub fn table_style(name: &str) -> &'static TableStyle {
    TABLE_STYLES.iter().find(|s| s.name == name).unwrap_or(&TABLE_STYLES[0])
}

impl TableStyle {
    /// As a look: its colours and lines (the table keeps its type, alignment and padding).
    pub fn look(&self) -> TableLook {
        TableLook {
            name: self.name.to_string(),
            header_fill: Rgba::hex(self.header_fill),
            header_color: Rgba::hex(self.header_color),
            stripe: self.stripe.map(Rgba::hex),
            fill: Rgba::hex(self.fill),
            border: Rgba::hex(self.border),
            border_w: self.border_w,
            line_style: LineKind::Solid,
            rules: self.rules,
            color: Rgba::hex(self.color),
            font: None,
            align: None,
            pads: None,
        }
    }
    pub fn apply(&self, t: &mut TableData) {
        self.look().apply(t);
    }
    /// A small picture of the look: the header and three rows.
    fn paint(&self, p: &egui::Painter, r: egui::Rect) {
        paint_look(p, r, &self.look());
    }
}

/// A small picture of a table's look: its header and three rows, the stripe on the second, and
/// the lines it shows (a hairline round it keeps a white or a dark one apart from the palette).
fn paint_look(p: &egui::Painter, r: egui::Rect, l: &TableLook) {
    let c = |v: Rgba| {
        let [r, g, b, _] = v.to_u8();
        Color32::from_rgb(r, g, b)
    };
    p.rect_filled(r, 3.0, c(l.fill));
    let rh = r.height() / 4.0;
    p.rect_filled(egui::Rect::from_min_size(r.min, Vec2::new(r.width(), rh)), egui::CornerRadius { nw: 3, ne: 3, sw: 0, se: 0 }, c(l.header_fill));
    if let Some(s) = l.stripe {
        p.rect_filled(egui::Rect::from_min_size(r.min + Vec2::new(0.0, rh * 2.0), Vec2::new(r.width(), rh)), 0.0, c(s));
    }
    // The header's text, as a short bar.
    p.rect_filled(egui::Rect::from_min_size(r.min + Vec2::new(4.0, rh / 2.0 - 1.0), Vec2::new((r.width() * 0.3).min(16.0), 2.0)), 1.0, c(l.header_color).gamma_multiply(0.85));
    let line = Stroke::new(0.8, c(l.border));
    if l.rules[1] {
        for k in 1..4 {
            let y = r.top() + rh * k as f32;
            p.line_segment([egui::pos2(r.left(), y), egui::pos2(r.right(), y)], line);
        }
    }
    if l.rules[2] {
        for k in 1..3 {
            let x = r.left() + r.width() * k as f32 / 3.0;
            p.line_segment([egui::pos2(x, r.top()), egui::pos2(x, r.bottom())], line);
        }
    }
    if l.rules[0] {
        p.rect_stroke(r, 3.0, line, egui::StrokeKind::Inside);
    }
    let edge = if p.ctx().theme() == egui::Theme::Dark { Color32::from_white_alpha(46) } else { Color32::from_black_alpha(30) };
    p.rect_stroke(r, 3.0, Stroke::new(1.0, edge), egui::StrokeKind::Outside);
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

    pub(crate) fn table_edit(&mut self, id: u64, label: &str, f: impl FnOnce(&mut TableData)) {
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

    /// Dragging over cells: the chosen range runs to the cell under the pointer (merged cells
    /// are one: moving inside them chooses no more).
    pub(crate) fn cell_drag(&mut self, table: u64, page: usize, pos: Pos2) {
        let p = self.to_page(page, pos);
        let Some((t, xf, _)) = self.table_of(table) else { return };
        if let Some((r, c)) = t.cell_at(xf.inverse() * p) {
            let (r, c) = t.anchor(r, c);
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
        // The chosen table's tab menu, while it's open (tablepointer.rs).
        self.table_tab_menu(ctx);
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
        let size = (t.cell_font(r, c).2 as f32 * zoom).clamp(9.0, 40.0);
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
        // Merged cells are one: the next cell is past all of them.
        let [_, _, last_r, last_c] = t.merge_of(r, c).unwrap_or([r, c, r, c]);
        let next = if enter {
            Some(((last_r + 1).min(rows - 1), c))
        } else if fwd {
            Some(if last_c + 1 < cols { (r, last_c + 1) } else { ((last_r + 1).min(rows - 1), 0) })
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
        if self.tab().is_none() {
            return;
        }
        // A text frame being typed in: the table goes in its text, at the caret, as wide as its
        // column (it flows on to the next column and frame).
        let in_frame = d.in_text || (d.area.is_none() && self.typing_in_frame());
        if let (Some((page, r)), false) = (d.area, in_frame) {
            self.create_table_in(d, page, r);
            return;
        }
        let Some(tab) = self.tab() else { return };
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

    /// A table filling the area dragged on the Lienzo (Crear tabla's rows, columns, header and
    /// look); it stays chosen, its first cell ready.
    fn create_table_in(&mut self, d: &TableDraft, page: usize, area: kurbo::Rect) {
        let (rows, cols) = (d.rows.clamp(1, 500), d.cols.clamp(1, 50));
        let heads = if d.header { d.heads.clamp(1, rows) } else { 0 };
        let mut t = TableData::new(area.width().max(12.0), area.height().max(6.0), rows, cols);
        for k in 0..cols {
            t.set_cell(0, k, if heads > 0 { "" } else { "" });
        }
        if heads > 0 {
            for k in 0..cols {
                t.set_cell(0, k, &format!("Columna {}", k + 1));
            }
        }
        t.header = heads > 0;
        t.heads = heads.max(1);
        t.repeat_header = d.repeat_header;
        t.keep_whole = d.keep_whole;
        t.name = d.name.clone();
        TABLE_STYLES[d.style % TABLE_STYLES.len()].apply(&mut t);
        let name = if d.name.trim().is_empty() { "Tabla".to_string() } else { d.name.trim().to_string() };
        let mut made = 0;
        self.edit("Crear tabla", |tb| {
            let id = tb.doc.new_id();
            made = id;
            tb.insert(page, Node::new(id, &name, Kind::Shape(ShapeData { geom: Geom::Table(Box::new(t)), fill: Paint::None, stroke: StrokeStyle::default(), xf: Xf::translate(area.x0, area.y0), frame: false })));
            tb.page = page;
            tb.sel = vec![id];
        });
        self.table_cell = Some((made, 0, 0));
        self.table_cell_end = None;
    }

    /// The best heights for the rows (what their text needs, wrapped, in each cell's own type
    /// and padding) and widths for the columns (their longest line), in points.
    pub(crate) fn optimal_heights(&self, t: &TableData) -> Vec<f64> {
        (0..t.rows)
            .map(|r| {
                let [_, pt, _, pb] = t.table_pads();
                let mut best = t.size * 1.2 + pt + pb;
                for c in 0..t.cols {
                    if t.covered(r, c) || t.merge_of(r, c).is_some_and(|m| m[2] > m[0]) {
                        continue;
                    }
                    let (family, style, size, _) = t.cell_font(r, c);
                    let [pl, pt, pr, pb] = t.cell_pads(r, c);
                    let w = (t.span_rect(r, c).width() - pl - pr).max(4.0);
                    let txt = t.display(r, c);
                    let lines = match crate::tables::face_for(&self.fonts, &family, &style) {
                        Some(f) if !txt.is_empty() => crate::tables::wrap(&f, &txt, size, w).len(),
                        _ => 1,
                    };
                    let mut h = lines as f64 * size * 1.2 + pt + pb;
                    if t.object_at(r, c).is_some() {
                        h = h.max(48.0);
                    }
                    best = best.max(h);
                }
                best.ceil()
            })
            .collect()
    }

    pub(crate) fn optimal_widths(&self, t: &TableData) -> Vec<f64> {
        (0..t.cols)
            .map(|c| {
                let mut best: f64 = 24.0;
                for r in 0..t.rows {
                    if t.covered(r, c) || t.merge_of(r, c).is_some_and(|m| m[3] > m[1]) {
                        continue;
                    }
                    let txt = t.display(r, c);
                    let (family, style, size, _) = t.cell_font(r, c);
                    let [pl, _, pr, _] = t.cell_pads(r, c);
                    let f = crate::tables::face_for(&self.fonts, &family, &style);
                    let w = txt.split('\n').map(|l| f.as_ref().map(|f| f.shape(l).iter().map(|g| g.adv).sum::<f64>() * size).unwrap_or(l.chars().count() as f64 * size * 0.55)).fold(0.0, f64::max);
                    best = best.max(w + pl + pr + 4.0);
                }
                best.ceil()
            })
            .collect()
    }

    /// «Crear tabla»: typing in a text frame, the dialog (the table goes in the text, as wide as
    /// its column); otherwise the Celdas tool, ready to drag the table's area on the Lienzo, with
    /// the tooltip that says so in the tool options.
    pub(crate) fn arm_table(&mut self) {
        if self.typing_in_frame() {
            self.dialog = Some(crate::dialogs::Dialog::CreateTable(TableDraft { in_text: true, ..Default::default() }));
            return;
        }
        self.set_tool(Tool::Cell);
        self.table_hint = self.graph.now + 4.0;
    }

    /// Is a text frame being typed in?
    pub(crate) fn typing_in_frame(&self) -> bool {
        self.tab().is_some_and(|tab| tab.text.as_ref().is_some_and(|te| matches!(tab.doc.get(te.node).map(|n| &n.kind), Some(Kind::Text(t)) if t.kind == TextKind::Frame)))
    }

    /// Tabla's palette: the table (made, removed, its header rows, splitting, alternate rows and
    /// colours), its rows and columns, the chosen cells' properties (fill, alignment, type,
    /// content, merging and size), the lines along them (Trazado de celda) and its style.
    pub(crate) fn table_palette(&mut self, ui: &mut egui::Ui) {
        use crate::theme::{fold_section, section};
        let pal = self.pal;
        let target = self.table_target();
        let now = self.graph.now;
        let table_now = target.and_then(|id| self.table_of(id)).map(|x| x.0.clone());
        let anchored = target.is_some_and(|id| self.tab().is_some_and(|tab| tab.doc.stories.iter().any(|s| s.paras.iter().any(|p| p.anchor == Some(id)))));
        section(ui, &pal, "Tabla", None, |ui| {
            // A click on the Lienzo without dragging: how to make a table, as a tooltip here.
            if self.table_hint > now {
                hint_bubble(ui, &pal, "Defina el área de la tabla, arrastrando el puntero.");
                ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64((self.table_hint - now).clamp(0.05, 5.0)));
            }
            ui.horizontal_wrapped(|ui| {
                if crate::dialogs_ui::primary_tip(ui, &pal, "Crear tabla", "Arrastra en el Lienzo el área que ocupará la tabla") {
                    self.arm_table();
                }
                if ui.add_enabled(target.is_some(), egui::Button::new("Eliminar tabla")).clicked() {
                    if let Some(id) = target {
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
            // Its header rows (and their colours), splitting, alternate rows and background:
            // dimmed with no table chosen.
            let shown = table_now.clone().unwrap_or_else(|| {
                let mut t = TableData::new(100.0, 100.0, 2, 2);
                TABLE_STYLES[0].apply(&mut t);
                t
            });
            let mut t = shown.clone();
            let stripe_key = egui::Id::new(("table-stripe-last", target));
            ui.add_space(2.0);
            ui.add_enabled_ui(target.is_some(), |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    crate::theme::checkbox(ui, &mut t.header, "Filas de cabecera");
                    ui.add_enabled_ui(t.header, |ui| {
                        let mut hs = t.heads.max(1);
                        if crate::theme::num_field!(ui, &mut hs, 1..=20, ui.add(crate::units::Num::new(&mut hs).range(1..=20))).tip("Cuántas filas de arriba son de cabecera").changed() {
                            t.heads = hs;
                        }
                        small_well(ui, &pal, &mut t.header_fill, "Fondo de la cabecera");
                        small_well(ui, &pal, &mut t.header_color, "Color del texto de la cabecera");
                    });
                });
                ui.add_enabled_ui(t.header, |ui| {
                    crate::theme::checkbox(ui, &mut t.repeat_header, "Repetir las filas de cabecera").tip("En cada Lienzo, columna o marco por el que siga la tabla");
                });
                ui.add_enabled_ui(!anchored, |ui| {
                    crate::theme::checkbox(ui, &mut t.keep_whole, "No dividir la tabla en varios Lienzos").tip(if anchored { "Una tabla en un marco de texto sigue fila a fila en la columna o el marco siguiente" } else { "Sin esta opción, una tabla más alta que el Lienzo sigue en los siguientes" });
                });
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    // The alternate rows' colour is kept while they're off, for when they're on again.
                    let last: Rgba = ui.data(|d| d.get_temp(stripe_key)).unwrap_or(Rgba::hex(0xF2F2F7));
                    let mut on = t.stripe.is_some();
                    if crate::theme::checkbox(ui, &mut on, "Filas alternas").changed() {
                        if let Some(s) = t.stripe {
                            ui.data_mut(|d| d.insert_temp(stripe_key, s));
                        }
                        t.stripe = on.then_some(t.stripe.unwrap_or(last));
                    }
                    let mut s = t.stripe.unwrap_or(last);
                    ui.add_enabled_ui(on, |ui| {
                        if small_well(ui, &pal, &mut s, "Color de las filas alternas") {
                            t.stripe = Some(s);
                        }
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        small_well(ui, &pal, &mut t.fill, "Fondo de la tabla");
                        ui.label("Fondo");
                    });
                });
            });
            if let (Some(id), true) = (target, t != shown) {
                self.table_live(id, "Opciones de la tabla", |tb| {
                    tb.header = t.header;
                    tb.heads = t.heads;
                    tb.repeat_header = t.repeat_header;
                    tb.keep_whole = t.keep_whole;
                    tb.header_fill = t.header_fill;
                    tb.header_color = t.header_color;
                    tb.stripe = t.stripe;
                    tb.fill = t.fill;
                });
            }
            crate::theme::note(ui, "Con Celdas, arrastra en el Lienzo para crear una tabla. En una tabla: un clic elige una celda, arrastrar elige varias y doble clic escribe en ella.");
        });
        let Some(id) = target else { return };
        let Some(t0) = table_now else { return };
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
        // The chosen cells' properties: their own fill, alignment and type, merging, what the
        // first one holds and the size of their rows and columns (dimmed with no cell chosen).
        self.cell_props_card(ui, id, &t0, range);
        // The chosen cell's picture or graphic: its fit, size, turn, slant, flips, place and mask.
        if let Some((r, c, _, _)) = range {
            let (r, c) = t0.anchor(r, c);
            if let Some(o) = t0.object_at(r, c).cloned() {
                self.cell_object_card(ui, id, r, c, &o);
            }
        }
        // Lines along the cells, LibreOffice's way: arrangement, style, colour, width, padding.
        self.cell_lines_card(ui, id, &t0, range);
        // The look: the ready-made styles, then the document's own (a right click removes one).
        fold_section(ui, &pal, "table-style", "Estilo", true, |ui| {
            let own: Vec<TableLook> = self.tab().map(|t| t.doc.table_styles.clone()).unwrap_or_default();
            let looks: Vec<(TableLook, bool)> = TABLE_STYLES.iter().map(|s| (s.look(), false)).chain(own.into_iter().map(|l| (l, true))).collect();
            let gap = 5.0;
            let w = ((ui.available_width() - gap * 3.0) / 4.0).floor().max(30.0);
            let h = (w * 0.66).round();
            let mut pick: Option<TableLook> = None;
            let mut remove: Option<usize> = None;
            for (row, chunk) in looks.chunks(4).enumerate() {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    for (j, (look, mine)) in chunk.iter().enumerate() {
                        let (r, resp) = ui.allocate_exact_size(Vec2::new(w, h), egui::Sense::click());
                        paint_look(ui.painter(), r.shrink(2.0), look);
                        if resp.hovered() {
                            ui.painter().rect_stroke(r.expand(1.0), 5.0, Stroke::new(1.5, pal.accent), egui::StrokeKind::Inside);
                        }
                        let resp = resp.tip(look.name.as_str());
                        if resp.clicked() {
                            pick = Some(look.clone());
                        }
                        if *mine {
                            let k = row * 4 + j - TABLE_STYLES.len();
                            resp.context_menu(|ui| {
                                if ui.button("Eliminar estilo").clicked() {
                                    remove = Some(k);
                                    ui.close();
                                }
                            });
                        }
                    }
                });
            }
            if let Some(l) = pick {
                self.table_edit(id, "Estilo de tabla", |tb| l.apply(tb));
            }
            if let Some(k) = remove {
                self.edit("Eliminar estilo de tabla", |t| {
                    if k < t.doc.table_styles.len() {
                        t.doc.table_styles.remove(k);
                    }
                });
            }
            ui.add_space(2.0);
            if ui.button("Agregar estilo").tip("Guarda el aspecto de la tabla elegida como un estilo más").clicked() {
                let n = self.tab().map(|t| t.doc.table_styles.len()).unwrap_or(0);
                let names: Vec<String> = self.tab().map(|t| t.doc.table_styles.iter().map(|l| l.name.clone()).collect()).unwrap_or_default();
                let name = (n + 1..).map(|k| format!("Estilo {k}")).find(|s| !names.contains(s)).unwrap_or_default();
                let look = TableLook::of(&t0, &name);
                self.edit("Agregar estilo de tabla", |t| t.doc.table_styles.push(look));
            }
            // Brought into view when asked to.
            let reveal = egui::Id::new("section-reveal");
            if ui.data(|d| d.get_temp::<String>(reveal)).is_some_and(|t| t == "Estilo") {
                ui.scroll_to_cursor(Some(egui::Align::BOTTOM));
                ui.data_mut(|d| d.remove::<String>(reveal));
            }
        });
    }

    /// The chosen cells' properties, each cell apart from the others: fill, alignment across and
    /// down, and type (family, style, size, colour), which «Como la tabla» takes away again; then
    /// merging and splitting them, what the first one holds (text, a formula, a picture or a
    /// graphic) and the height of their rows and width of their columns. Dimmed with no cell
    /// chosen.
    fn cell_props_card(&mut self, ui: &mut egui::Ui, id: u64, t0: &TableData, range: Option<(usize, usize, usize, usize)>) {
        let pal = self.pal;
        let chosen = range.is_some();
        let (ra, ca, rb, cb) = range.unwrap_or((0, 0, 0, 0));
        let (n_rows, n_cols) = (rb - ra + 1, cb - ca + 1);
        let (ar, ac) = t0.anchor(ra, ca);
        let look = if chosen { t0.cell_look(ar, ac).cloned().unwrap_or_default() } else { CellLook::default() };
        let (align, valign) = if chosen { t0.cell_align(ar, ac) } else { (t0.align, t0.valign) };
        let (family, style, size, color) = if chosen { t0.cell_font(ar, ac) } else { (t0.family.clone(), t0.style.clone(), t0.size, t0.color) };
        // What changes, for every chosen cell.
        enum Set {
            Fill(Option<Rgba>),
            HAlign(Align),
            VAlign(VAlign),
            Font(String, String),
            Size(f64),
            Color(Rgba),
            Plain,
        }
        let mut set: Option<Set> = None;
        crate::theme::section(ui, &pal, "Propiedades de celda", None, |ui| {
            ui.add_enabled_ui(chosen, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Relleno").size(12.0));
                    let mut c = look.fill.unwrap_or(Rgba::CLEAR);
                    if crate::colorui::edit_or_none(ui, &mut c) {
                        set = Some(Set::Fill((c.a > 0.0).then_some(c)));
                    }
                });
                ui.label(RichText::new("Alineación").size(11.0).color(pal.muted));
                let mut a = align;
                let opts = [(Align::Left, "icon:text-align-start"), (Align::Center, "icon:text-align-center"), (Align::Right, "icon:text-align-end"), (Align::Justify, "icon:text-align-justify")];
                if crate::theme::segmented(ui, &pal, &mut a, &opts, ui.available_width()) {
                    set = Some(Set::HAlign(a));
                }
                let mut v = valign;
                let vopts = [(VAlign::Top, "icon:align-start-horizontal"), (VAlign::Center, "icon:align-center-horizontal"), (VAlign::Bottom, "icon:align-end-horizontal")];
                if crate::theme::segmented(ui, &pal, &mut v, &vopts, ui.available_width()) {
                    set = Some(Set::VAlign(v));
                }
                ui.label(RichText::new("Tipografía").size(11.0).color(pal.muted));
                let cf = CharFmt { family: family.clone(), style: style.clone(), size, ..Default::default() };
                let quiet = std::mem::replace(&mut self.no_font_preview, true);
                let picked = ui.push_id("cell-font", |ui| ui.horizontal(|ui| self.font_picker(ui, &cf)).inner).inner;
                self.no_font_preview = quiet;
                if let Some((f, s)) = picked {
                    set = Some(Set::Font(f, s));
                }
                let mut sz = size as f32;
                ui.horizontal(|ui| {
                    let w = (ui.available_width() - 40.0).max(80.0);
                    if crate::theme::pslider_sized(ui, w, "Tamaño", &mut sz, 4.0..=96.0, " pt", 1, false).changed() {
                        set = Some(Set::Size(sz as f64));
                    }
                    let mut col = color;
                    if crate::colorui::edit(ui, &mut col) {
                        set = Some(Set::Color(col));
                    }
                });
                let own = chosen && t0.cell_looks.iter().any(|l| l.row >= ra && l.row <= rb && l.col >= ca && l.col <= cb && (l.fill.is_some() || l.halign.is_some() || l.valign.is_some() || l.font.is_some()));
                ui.add_enabled_ui(own, |ui| {
                    if ui.button("Como la tabla").tip("Las celdas elegidas vuelven a tomar el relleno, la alineación y la tipografía de la tabla").clicked() {
                        set = Some(Set::Plain);
                    }
                });
                // Merged cells: the chosen ones as one, or apart again.
                hairline(ui, &pal);
                let w = ((ui.available_width() - 4.0) / 2.0).floor();
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    let merged_here = t0.merge_of(ra, ca);
                    let one_cell = merged_here == Some([ra, ca, rb, cb]);
                    ui.add_enabled_ui((n_rows > 1 || n_cols > 1) && !one_cell, |ui| {
                        if action_tile(ui, &pal, "table-merge", "Combinar celdas", w).tip("Las celdas elegidas pasan a ser una").clicked() {
                            self.table_edit(id, "Combinar celdas", |tb| tb.merge(ra, ca, rb, cb));
                            self.table_cell = Some((id, ra, ca));
                            self.table_cell_end = None;
                        }
                    });
                    ui.add_enabled_ui(merged_here.is_some(), |ui| {
                        if action_tile(ui, &pal, "table-split", "Dividir celdas", w).tip("Las celdas combinadas vuelven a ser celdas sueltas").clicked() {
                            self.table_edit(id, "Dividir celdas", |tb| {
                                tb.unmerge(ra, ca);
                            });
                        }
                    });
                });
                // What the first chosen cell holds: text or a formula, a picture or a graphic.
                let (r, c) = (ar, ac);
                ui.add_space(4.0);
                let name = if chosen { format!("Celda {}{}", crate::formulas::col_name(c), r + 1) } else { "Celda".to_string() };
                ui.label(RichText::new(name).font(crate::theme::semibold(12.0)).color(pal.ink));
                let mut text = if chosen { t0.cell(r, c).to_string() } else { String::new() };
                let resp = ui.add(egui::TextEdit::multiline(&mut text).desired_rows(2).desired_width(f32::INFINITY).hint_text("Texto, o una fórmula: =SUMA(A1:A3)"));
                if resp.changed() && chosen {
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
                    if ui.add_enabled(chosen && t0.object_at(r, c).is_some(), egui::Button::new("Quitar")).tip("Quita la imagen o el gráfico de la celda").clicked() {
                        self.table_edit(id, "Quitar de la celda", |tb| tb.set_object(r, c, None));
                    }
                });
                crate::theme::note(ui, "Fórmulas: =A1+B2, =SUMA(A1:A5), =PROMEDIO, MIN, MAX, CONTAR, PRODUCTO, REDONDEAR, SI… separadas con «;».");
                // The rows' height and the columns' width.
                hairline(ui, &pal);
                let unit = self.tab().map(|t| t.doc.unit).unwrap_or(Unit::Pt);
                let k = self.tab().map(|t| t.doc.unit.pts(t.doc.dpi)).unwrap_or(1.0);
                let u = format!(" {}", unit.short());
                let hs = t0.row_heights();
                let ws = t0.col_widths();
                let mut h = (hs.get(ra).copied().unwrap_or(20.0) / k) as f32;
                let mut w = (ws.get(ca).copied().unwrap_or(60.0) / k) as f32;
                let hmax = (600.0 / k).max(1.0) as f32;
                let wmax = (1200.0 / k).max(1.0) as f32;
                if crate::theme::pslider(ui, "Altura", &mut h, (1.0 / k as f32)..=hmax, &u, 1, false).tip("La altura de las filas elegidas").changed() {
                    let mut nh = hs.clone();
                    for v in nh.iter_mut().take(rb + 1).skip(ra) {
                        *v = h as f64 * k;
                    }
                    self.table_live(id, "Altura de las filas", |tb| tb.set_row_heights(&nh));
                }
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Altura óptima").tip("Cada fila elegida tan alta como su texto necesita").clicked() {
                        let best = self.optimal_heights(t0);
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
                if crate::theme::pslider(ui, "Ancho", &mut w, (1.0 / k as f32)..=wmax, &u, 1, false).tip("El ancho de las columnas elegidas").changed() {
                    let mut nw = ws.clone();
                    for v in nw.iter_mut().take(cb + 1).skip(ca) {
                        *v = w as f64 * k;
                    }
                    self.table_live(id, "Ancho de las columnas", |tb| tb.set_col_widths(&nw));
                }
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Ancho óptimo").tip("Cada columna elegida tan ancha como su texto más largo").clicked() {
                        let best = self.optimal_widths(t0);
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
        let Some(set) = set else { return };
        let live = matches!(set, Set::Size(_) | Set::Color(_) | Set::Fill(_));
        let apply = move |tb: &mut TableData| {
            for r in ra..=rb.min(tb.rows - 1) {
                for c in ca..=cb.min(tb.cols - 1) {
                    if tb.covered(r, c) {
                        continue;
                    }
                    let l = tb.look_mut(r, c);
                    match &set {
                        Set::Fill(f) => l.fill = *f,
                        Set::HAlign(a) => l.halign = Some(*a),
                        Set::VAlign(v) => l.valign = Some(*v),
                        Set::Font(f, s) => {
                            let font = l.font.get_or_insert_with(CellFont::default);
                            font.family = Some(f.clone());
                            font.style = Some(s.clone());
                        }
                        Set::Size(s) => l.font.get_or_insert_with(CellFont::default).size = Some(*s),
                        Set::Color(col) => l.font.get_or_insert_with(CellFont::default).color = Some(*col),
                        Set::Plain => {
                            l.fill = None;
                            l.halign = None;
                            l.valign = None;
                            l.font = None;
                        }
                    }
                }
            }
            tb.tidy_looks();
        };
        if live {
            self.table_live(id, "Propiedades de celda", apply);
        } else {
            self.table_edit(id, "Propiedades de celda", apply);
        }
    }

    /// «Trazado de celda», as LibreOffice's borders: the arrangement of lines (presets, or each
    /// line of the chosen cells turned on and off in the picture), the line's style, colour and
    /// width, and the padding inside the cells — for the chosen cells or the whole table.
    fn cell_lines_card(&mut self, ui: &mut egui::Ui, id: u64, t0: &TableData, range: Option<(usize, usize, usize, usize)>) {
        let pal = self.pal;
        let scope_id = egui::Id::new(("table-lines-scope", id));
        let mut whole: bool = ui.data(|d| d.get_temp(scope_id)).unwrap_or(range.is_none());
        if range.is_none() {
            whole = true;
        }
        let (r0, c0, r1, c1) = if whole { (0, 0, t0.rows - 1, t0.cols - 1) } else { range.unwrap_or((0, 0, t0.rows - 1, t0.cols - 1)) };
        // The line being laid: the one the person chose last, else the table's.
        let line_id = egui::Id::new(("table-line-tool", id));
        let mut line: CellLine = ui.data(|d| d.get_temp(line_id)).unwrap_or(CellLine { width: t0.border_w.max(0.25), color: t0.border, style: t0.line_style });
        let mut change: Option<Box<dyn FnOnce(&mut TableData)>> = None;
        let mut label = "Trazado de celda";
        crate::theme::fold_section(ui, &pal, "table-lines", "Trazado de celda", true, |ui| {
            if range.is_some() {
                let mut w = whole;
                if crate::theme::segmented(ui, &pal, &mut w, &[(false, "Celdas elegidas"), (true, "Toda la tabla")], ui.available_width()) {
                    whole = w;
                }
            }
            ui.label(RichText::new("Disposición de líneas").size(11.0).color(pal.muted));
            // LibreOffice's five presets.
            let presets: [(&str, bool, bool, bool, bool); 5] = [
                ("Sin bordes", false, false, false, false),
                ("Solo borde exterior", true, false, false, false),
                ("Borde exterior y líneas horizontales", true, true, false, false),
                ("Borde exterior y todas las líneas interiores", true, true, true, false),
                ("Borde exterior sin cambiar las líneas interiores", true, false, false, true),
            ];
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                for (name, outer, ih, iv, keep) in presets {
                    let (r, resp) = ui.allocate_exact_size(Vec2::new(34.0, 30.0), egui::Sense::click());
                    let fill = if resp.hovered() { pal.hover } else { pal.field };
                    ui.painter().rect_filled(r, 6.0, fill);
                    paint_arrangement(ui.painter(), r.shrink(7.0), &pal, outer, ih, iv, keep);
                    if resp.tip(name).clicked() {
                        let l = line;
                        change = Some(Box::new(move |tb: &mut TableData| tb.set_borders(r0, c0, r1, c1, outer, ih, iv, keep, l)));
                        label = "Disposición de líneas";
                    }
                }
            });
            // Each line of the chosen cells (or the table), clicked on and off in the picture.
            ui.add_space(2.0);
            ui.label(RichText::new("Definido por el usuario").size(11.0).color(pal.muted));
            let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width().min(220.0), 74.0), egui::Sense::click());
            let p = ui.painter();
            p.rect_filled(rect, 8.0, pal.field);
            let b = rect.shrink2(Vec2::new(18.0, 12.0));
            let mid = b.center();
            let multi_r = r1 > r0;
            let multi_c = c1 > c0;
            // Where each line sits: left, top, right, bottom, between rows, between columns.
            let segs: [(usize, egui::Pos2, egui::Pos2, bool); 6] = [
                (0, b.left_top(), b.left_bottom(), true),
                (1, b.left_top(), b.right_top(), true),
                (2, b.right_top(), b.right_bottom(), true),
                (3, b.left_bottom(), b.right_bottom(), true),
                (4, egui::pos2(b.left(), mid.y), egui::pos2(b.right(), mid.y), multi_r),
                (5, egui::pos2(mid.x, b.top()), egui::pos2(mid.x, b.bottom()), multi_c),
            ];
            // The cells' corners (LibreOffice's little marks).
            for q in [b.left_top(), b.right_top(), b.left_bottom(), b.right_bottom()] {
                p.circle_filled(q, 1.5, pal.muted);
            }
            let hover = resp.hover_pos();
            let mut clicked_line = None;
            for (which, a, z, there) in segs {
                if !there {
                    continue;
                }
                let state = t0.border_line_shows(r0, c0, r1, c1, which);
                let near = hover.is_some_and(|h| dist_to_seg(h, a, z) < 7.0);
                let stroke = match state {
                    Some(true) => Stroke::new(2.4, if near { pal.accent } else { pal.ink }),
                    None => Stroke::new(2.0, pal.muted),
                    Some(false) => Stroke::new(1.0, if near { pal.accent } else { pal.faint }),
                };
                if state == Some(false) && !near {
                    let n = (a.distance(z) / 6.0).max(1.0) as usize;
                    for k in 0..n {
                        if k % 2 == 0 {
                            let t0p = k as f32 / n as f32;
                            let t1p = ((k + 1) as f32 / n as f32).min(1.0);
                            p.line_segment([a.lerp(z, t0p), a.lerp(z, t1p)], stroke);
                        }
                    }
                } else {
                    p.line_segment([a, z], stroke);
                }
                if resp.clicked() && near && clicked_line.is_none() {
                    clicked_line = Some((which, state));
                }
            }
            let resp = resp.tip("Haz clic en una línea para ponerla o quitarla");
            if let Some((which, state)) = clicked_line {
                let l = if state == Some(true) { CellLine::NONE } else { line };
                change = Some(Box::new(move |tb: &mut TableData| tb.set_border_line(r0, c0, r1, c1, which, l)));
                label = "Línea de celda";
            }
            let _ = resp;
            // The line: style, colour and width; a change also goes to the lines shown.
            ui.add_space(4.0);
            ui.label(RichText::new("Línea").size(11.0).color(pal.muted));
            let mut nl = line;
            ui.horizontal(|ui| {
                egui::ComboBox::from_id_salt(("table-line-style", id))
                    .width((ui.available_width() - 44.0).max(90.0))
                    .selected_text(nl.style.name())
                    .show_ui(ui, |ui| {
                        for k in LineKind::ALL {
                            let (r, resp) = ui.allocate_exact_size(Vec2::new(150.0, 20.0), egui::Sense::click());
                            if resp.hovered() || nl.style == k {
                                ui.painter().rect_filled(r, 4.0, if nl.style == k { pal.sel } else { pal.hover });
                            }
                            paint_line_kind(ui.painter(), egui::Rect::from_min_size(r.min + Vec2::new(6.0, 4.0), Vec2::new(54.0, 12.0)), k, pal.ink);
                            ui.painter().text(r.min + Vec2::new(68.0, 10.0), egui::Align2::LEFT_CENTER, k.name(), egui::FontId::proportional(12.0), pal.ink);
                            if resp.clicked() {
                                nl.style = k;
                            }
                        }
                    });
                crate::colorui::edit(ui, &mut nl.color);
            });
            let mut wv = nl.width as f32;
            if crate::theme::pslider(ui, "Anchura", &mut wv, 0.05..=9.0, " pt", 2, false).tip("El grosor de la línea").changed() {
                nl.width = wv as f64;
            }
            if nl != line {
                line = nl;
                ui.data_mut(|d| d.insert_temp(line_id, line));
                let l = line;
                change = Some(Box::new(move |tb: &mut TableData| {
                    if r0 == 0 && c0 == 0 && r1 + 1 == tb.rows && c1 + 1 == tb.cols {
                        tb.border = l.color;
                        tb.border_w = l.width;
                        tb.line_style = l.style;
                        for look in &mut tb.cell_looks {
                            for s in look.sides.iter_mut().flatten() {
                                if s.shows() {
                                    *s = l;
                                }
                            }
                        }
                    } else {
                        for which in 0..6 {
                            if tb.border_line_shows(r0, c0, r1, c1, which) != Some(false) {
                                tb.set_border_line(r0, c0, r1, c1, which, l);
                            }
                        }
                    }
                }));
                label = "Línea de celda";
            }
            // The padding inside the cells (LibreOffice's «Relleno»), kept equal with Sincronizar.
            ui.add_space(4.0);
            let pads = if whole { t0.table_pads() } else { t0.cell_pads(r0, c0) };
            let sync_id = egui::Id::new("table-pads-sync");
            let mut sync: bool = ui.data(|d| d.get_temp(sync_id)).unwrap_or(pads.iter().all(|v| (v - pads[0]).abs() < 1e-6));
            ui.horizontal(|ui| {
                ui.label(RichText::new("Márgenes internos").size(11.0).color(pal.muted));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if crate::theme::checkbox(ui, &mut sync, RichText::new("Sincronizar").size(11.0)).changed() {
                        ui.data_mut(|d| d.insert_temp(sync_id, sync));
                    }
                });
            });
            let mut np = pads;
            for (k, name) in [(0usize, "Izquierda"), (2, "Derecha"), (1, "Arriba"), (3, "Abajo")] {
                let mut v = np[k] as f32;
                if crate::theme::pslider(ui, name, &mut v, 0.0..=36.0, " pt", 1, false).changed() {
                    if sync {
                        np = [v as f64; 4];
                    } else {
                        np[k] = v as f64;
                    }
                }
            }
            if np != pads {
                change = Some(Box::new(move |tb: &mut TableData| {
                    if whole {
                        tb.pads = Some(np);
                        tb.pad = np[0];
                    } else {
                        for r in r0..=r1.min(tb.rows - 1) {
                            for c in c0..=c1.min(tb.cols - 1) {
                                if !tb.covered(r, c) {
                                    tb.look_mut(r, c).pad = Some(np);
                                }
                            }
                        }
                    }
                }));
                label = "Márgenes internos";
            }
        });
        ui.data_mut(|d| d.insert_temp(scope_id, whole));
        if let Some(f) = change {
            if label == "Márgenes internos" || label == "Línea de celda" {
                self.table_live(id, label, f);
            } else {
                self.table_edit(id, label, f);
            }
        }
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
                    crate::theme::checkbox(ui, &mut d.header, "Filas de cabecera");
                    ui.add_enabled_ui(d.header, |ui| {
                        crate::theme::num_field!(ui, &mut d.heads, 1..=20, ui.add(crate::units::Num::new(&mut d.heads).range(1..=20)));
                    });
                });
                ui.add_enabled_ui(d.header, |ui| {
                    crate::theme::checkbox(ui, &mut d.repeat_header, "Repetir las filas de cabecera").tip("En cada Lienzo por el que siga la tabla");
                });
                ui.add_space(8.0);
                ui.label(RichText::new("Lienzos").font(crate::theme::semibold(12.5)));
                let in_text = d.in_text;
                ui.add_enabled_ui(!in_text && d.area.is_none(), |ui| {
                    crate::theme::checkbox(ui, &mut d.keep_whole, "No dividir la tabla en varios Lienzos").tip(if in_text { "En un marco de texto, la tabla sigue fila a fila en la columna o el marco siguiente" } else { "Sin esta opción, una tabla más alta que el Lienzo sigue en los siguientes (se añaden los que hagan falta)." });
                });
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
                // Made, the table stays chosen with the selection tool (in text, typing goes on
                // after it).
                if !draft.in_text {
                    self.set_tool(Tool::Move);
                }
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
        // PRESSCRAFT_TABLE: «light» or «dark», «sel» (the Selección tool), «nocell» (the table
        // without cells chosen), «notable» (nothing chosen), «merge» (a table with merged cells,
        // its merged cell chosen), «custom» (a style of the document's own); tablepointer.rs
        // does the rest.
        let opts = std::env::var("PRESSCRAFT_TABLE").unwrap_or_default();
        let has = |k: &str| opts.split(',').any(|o| o.trim() == k);
        if has("light") || has("dark") {
            self.settings.dark = Some(has("dark"));
        }
        if has("merge") {
            let mut m = TableData::new(460.0, 5.0 * 24.0, 5, 4);
            for (r, row) in [["Hora", "Lunes", "Martes", "Miércoles"], ["9:00", "Diseño", "Clientes", "Revisión"], ["10:00", "", "Correo", "Imprenta"], ["11:00", "Pruebas", "Reunión de equipo", ""], ["12:00", "Entrega", "", ""]].iter().enumerate() {
                for (c, v) in row.iter().enumerate() {
                    m.set_cell(r, c, v);
                }
            }
            table_style("Azul").apply(&mut m);
            m.merge(1, 1, 2, 1);
            m.merge(3, 2, 4, 3);
            m.name = "Horario".into();
            let mut made = 0;
            if let Some(tab) = self.tab_mut() {
                let id = tab.doc.new_id();
                made = id;
                tab.insert(0, Node::new(id, "Horario", Kind::Shape(ShapeData { geom: Geom::Table(Box::new(m)), fill: Paint::None, stroke: StrokeStyle::default(), xf: Xf::translate(67.0, 520.0), frame: false })));
                tab.sel = vec![id];
                tab.touch();
            }
            self.table_cell = Some((made, 3, 2));
            self.table_cell_end = None;
        }
        if has("custom") {
            if let Some(t) = self.table_target().and_then(|id| self.table_of(id)).map(|x| x.0.clone()) {
                let mut look = TableLook::of(&t, "Estilo 1");
                look.header_fill = Rgba::hex(0xB4235A);
                look.stripe = Some(Rgba::hex(0xFBEAF0));
                look.border = Rgba::hex(0xE7B8C9);
                if let Some(tab) = self.tab_mut() {
                    tab.doc.table_styles.push(look);
                }
            }
        }
        if has("nocell") || has("notable") {
            self.table_cell = None;
            self.table_cell_end = None;
        }
        if has("notable") {
            if let Some(tab) = self.tab_mut() {
                tab.sel.clear();
            }
        }
        if has("sel") {
            self.set_tool(Tool::Move);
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
        table_style("Azul").apply(&mut t);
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

/// The side of a small colour well: Muestras' swatches (studio.rs).
const WELL: f32 = 22.0;

/// A small colour well, as Muestras' swatches: a click chooses it (ringed) and the Color palette
/// edits it there. True when it changed.
fn small_well(ui: &mut egui::Ui, pal: &crate::theme::Pal, c: &mut Rgba, tip: &str) -> bool {
    let (r, resp) = ui.allocate_exact_size(Vec2::splat(WELL), egui::Sense::click());
    let ctx = ui.ctx().clone();
    let mut changed = false;
    if let Some(n) = crate::colorui::take_bound_value(&ctx, resp.id, *c) {
        *c = if n.a <= 0.0 { Rgba { a: 1.0, ..n } } else { n };
        changed = true;
    }
    crate::theme::paint_chip(ui.painter(), r, &Paint::Solid(*c), 4.0);
    if crate::colorui::bound(&ctx).is_some_and(|b| b.id == resp.id) {
        ui.painter().rect_stroke(r.expand(2.0), 5.0, Stroke::new(2.0, pal.accent), egui::StrokeKind::Outside);
    }
    let resp = resp.tip(tip);
    if resp.clicked() {
        crate::colorui::bind_value(&ctx, resp.id, *c, false);
    }
    changed
}

/// A hairline between groups of options inside a section (Pixelmator's).
fn hairline(ui: &mut egui::Ui, pal: &crate::theme::Pal) {
    ui.add_space(3.0);
    let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), egui::Sense::hover());
    ui.painter().line_segment([r.left_center(), r.right_center()], Stroke::new(1.0, pal.line));
    ui.add_space(3.0);
}

/// A tooltip in the tool options (a short message with the accent's edge).
fn hint_bubble(ui: &mut egui::Ui, pal: &crate::theme::Pal, text: &str) {
    egui::Frame::new().fill(pal.card).stroke(Stroke::new(1.0, pal.accent)).corner_radius(8).inner_margin(egui::Margin::symmetric(10, 7)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(Vec2::splat(14.0), egui::Sense::hover());
            crate::icons::paint(ui, "info", r, pal.accent);
            ui.label(RichText::new(text).size(12.0).color(pal.ink));
        });
    });
    ui.add_space(4.0);
}

/// A small picture of one of LibreOffice's line arrangements: a 2 × 2 grid with its outline
/// and inner lines drawn or dotted.
fn paint_arrangement(p: &egui::Painter, r: egui::Rect, pal: &crate::theme::Pal, outer: bool, ih: bool, iv: bool, keep: bool) {
    let on = Stroke::new(1.6, pal.ink);
    let off = Stroke::new(0.8, pal.faint);
    let kept = Stroke::new(1.0, pal.muted);
    let mid = r.center();
    let o = if outer { on } else { off };
    p.line_segment([r.left_top(), r.right_top()], o);
    p.line_segment([r.left_bottom(), r.right_bottom()], o);
    p.line_segment([r.left_top(), r.left_bottom()], o);
    p.line_segment([r.right_top(), r.right_bottom()], o);
    let h = if keep { kept } else if ih { on } else { off };
    let v = if keep { kept } else if iv { on } else { off };
    p.line_segment([egui::pos2(r.left(), mid.y), egui::pos2(r.right(), mid.y)], h);
    p.line_segment([egui::pos2(mid.x, r.top()), egui::pos2(mid.x, r.bottom())], v);
}

/// A line drawn in one of the line styles (Trazado de celda ▸ Estilo).
fn paint_line_kind(p: &egui::Painter, r: egui::Rect, k: LineKind, ink: Color32) {
    let y = r.center().y;
    match k.double() {
        Some((a, _, b)) => {
            let w = 4.0;
            p.line_segment([egui::pos2(r.left(), y - w / 2.0 + a as f32 * w / 2.0), egui::pos2(r.right(), y - w / 2.0 + a as f32 * w / 2.0)], Stroke::new((a as f32 * w).max(0.8), ink));
            p.line_segment([egui::pos2(r.left(), y + w / 2.0 - b as f32 * w / 2.0), egui::pos2(r.right(), y + w / 2.0 - b as f32 * w / 2.0)], Stroke::new((b as f32 * w).max(0.8), ink));
        }
        None => {
            let d = k.dashes(1.5);
            if d.is_empty() {
                p.line_segment([egui::pos2(r.left(), y), egui::pos2(r.right(), y)], Stroke::new(1.5, ink));
                return;
            }
            let mut x = r.left();
            let mut i = 0;
            while x < r.right() {
                let len = d[i % d.len()] as f32;
                if i % 2 == 0 {
                    p.line_segment([egui::pos2(x, y), egui::pos2((x + len).min(r.right()), y)], Stroke::new(1.5, ink));
                }
                x += len;
                i += 1;
            }
        }
    }
}

/// How far a point is from a segment (screen points).
fn dist_to_seg(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let ab = b - a;
    let t = ((p - a).dot(ab) / ab.length_sq().max(1e-6)).clamp(0.0, 1.0);
    p.distance(a + ab * t)
}
