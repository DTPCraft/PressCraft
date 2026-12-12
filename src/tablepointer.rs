//! Board's pointers on a chosen table, Numbers' way: light grey tabs over its columns (A, B, C…)
//! and beside its rows (1, 2, 3…), tinted where cells are chosen — a click chooses the column or
//! row, ⇧ or a drag over them more, and the line between two tabs dragged widens a column or
//! heightens a row; over a tab, its arrow opens a menu that inserts, deletes, sorts and fits. The
//! round handle at the top-left corner chooses the whole table (dragged, it moves it), «=» under
//! it adds or takes away rows and «||» beside it columns. Inside, the lines between cells are
//! dragged too, a press (with the selection, on a chosen table) chooses cells and a drag sweeps
//! over them, and ⌥ drags a cell's picture or graphic inside it. Merged cells are one cell: no
//! line inside them answers, and choosing them chooses all of them. Everything is drawn at its
//! size on screen, whatever the zoom.

use crate::app::App;
use crate::model::TableData;
use crate::tools::{Drag, Tool};
use eframe::egui::{self, emath::GuiRounding, Color32, Pos2, Stroke, Vec2};
use kurbo::{Affine, Point};

/// What the pointer is over on a chosen table.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum TableSpot {
    ColTab(usize),
    RowTab(usize),
    /// The line after column (row) i: dragged, it widens (heightens) it.
    ColLine(usize),
    RowLine(usize),
    Cell(usize, usize),
    /// The round handle at the top-left corner: a click chooses the whole table, a drag moves it.
    Corner,
    /// «=» under the table (rows) and «||» beside it (columns): dragged, they add or take away.
    GrowRows,
    GrowCols,
    /// The arrow of a column's (row's) tab: its menu.
    ColMenu(usize),
    RowMenu(usize),
}

/// Sizes on screen (points): the column tabs' height; the corner handle's radius; the «=» and
/// «||» handles' radius and how far out their middle is; a tab's arrow, its radius and how far
/// in from the tab's end its middle is.
const TAB_H: f64 = 18.0;
const KNOB_R: f32 = 5.0;
const GROW_R: f64 = 7.5;
const GROW_OUT: f64 = 11.0;
const ARROW_R: f64 = 6.0;
const ARROW_IN: f64 = 9.0;

/// The row tabs' width on screen: room for the last row's number and the arrow.
fn row_tab_w(rows: usize) -> f64 {
    (20.0 + 6.0 * rows.max(1).to_string().len() as f64).max(30.0)
}

/// A tab's menu, open: its table, columns or rows, the one whose arrow was clicked, the first and
/// last chosen, and the arrow on screen (the menu opens under it).
#[derive(Clone, Copy, Debug)]
struct TabMenu {
    table: u64,
    cols: bool,
    index: usize,
    from: usize,
    to: usize,
    at: egui::Rect,
}

static TAB_MENU: std::sync::Mutex<Option<TabMenu>> = std::sync::Mutex::new(None);

fn tab_menu() -> Option<TabMenu> {
    TAB_MENU.lock().ok().and_then(|m| *m)
}

fn set_tab_menu(m: Option<TabMenu>) {
    if let Ok(mut g) = TAB_MENU.lock() {
        *g = m;
    }
}

impl App {
    /// The chosen table (alone), with its map to the page, its page and the screen's points per
    /// table unit.
    fn chosen_table(&self) -> Option<(u64, Affine, usize, f64)> {
        let tab = self.tab()?;
        if tab.sel.len() != 1 || !matches!(self.tool(), Tool::Move | Tool::Cell) {
            return None;
        }
        let id = tab.sel[0];
        let (_, xf, page) = self.table_of(id)?;
        let k = tab.zoom * xf.determinant().abs().sqrt().max(1e-9);
        Some((id, xf, page, k))
    }

    /// What of the chosen table is under a screen point, and whether it's round it (its tabs,
    /// corner and handles) rather than on it.
    fn spot_at(&self, pos: Pos2) -> Option<(u64, TableSpot, bool)> {
        let (id, xf, page, k) = self.chosen_table()?;
        let (full, _, _) = self.table_of(id)?;
        let t = full.shown();
        let q = xf.inverse() * self.to_page(page, pos);
        let px = |v: f64| v / k;
        let tol = px(4.0);
        let (th, rw) = (px(TAB_H), px(row_tab_w(t.rows)));
        let (w, h) = (t.w, t.h);
        // How far from a point of the table, in screen points.
        let dist = |c: Point| (q - c).hypot() * k;
        let col_of = |x: f64| (0..t.cols).find(|&c| x <= t.col_x(c + 1)).unwrap_or(t.cols - 1);
        let row_of = |y: f64| (0..t.rows).find(|&r| y <= t.row_y(r + 1)).unwrap_or(t.rows - 1);
        let near_col = |x: f64| (0..t.cols).find(|&c| (x - t.col_x(c + 1)).abs() <= tol);
        let near_row = |y: f64| (0..t.rows).find(|&r| (y - t.row_y(r + 1)).abs() <= tol);
        // «=» under the row tabs, «||» after the column tabs.
        if dist(Point::new(-rw / 2.0, h + px(GROW_OUT))) <= GROW_R + 2.0 {
            return Some((id, TableSpot::GrowRows, true));
        }
        if dist(Point::new(w + px(GROW_OUT), -th / 2.0)) <= GROW_R + 2.0 {
            return Some((id, TableSpot::GrowCols, true));
        }
        // The corner where the tabs meet, with its round handle.
        if q.x >= -rw && q.x < 0.0 && q.y >= -th && q.y < 0.0 {
            return Some((id, TableSpot::Corner, true));
        }
        // The column tabs over the table: the line between two, the arrow of the one under the
        // pointer, the tab.
        if q.y >= -th && q.y < 0.0 && q.x >= -tol && q.x <= w + tol {
            if let Some(c) = near_col(q.x) {
                return Some((id, TableSpot::ColLine(c), true));
            }
            let c = col_of(q.x);
            if dist(Point::new(t.col_x(c + 1) - px(ARROW_IN), -th / 2.0)) <= ARROW_R + 1.5 {
                return Some((id, TableSpot::ColMenu(c), true));
            }
            return Some((id, TableSpot::ColTab(c), true));
        }
        // The row tabs at its left.
        if q.x >= -rw && q.x < 0.0 && q.y >= -tol && q.y <= h + tol {
            if let Some(r) = near_row(q.y) {
                return Some((id, TableSpot::RowLine(r), true));
            }
            let r = row_of(q.y);
            if dist(Point::new(-px(ARROW_IN), (t.row_y(r) + t.row_y(r + 1)) / 2.0)) <= ARROW_R + 1.5 {
                return Some((id, TableSpot::RowMenu(r), true));
            }
            return Some((id, TableSpot::RowTab(r), true));
        }
        if q.x < -tol || q.y < -tol || q.x > w + tol || q.y > h + tol {
            return None;
        }
        // The lines between cells — not inside merged cells, where there's none (the outer left
        // and top edges move the table).
        let (r_at, c_at) = (row_of(q.y.clamp(0.0, h)), col_of(q.x.clamp(0.0, w)));
        if let Some(c) = near_col(q.x) {
            if q.y > tol && (c + 1 >= t.cols || t.anchor(r_at, c) != t.anchor(r_at, c + 1)) {
                return Some((id, TableSpot::ColLine(c), false));
            }
        }
        if let Some(r) = near_row(q.y) {
            if q.x > tol && (r + 1 >= t.rows || t.anchor(r, c_at) != t.anchor(r + 1, c_at)) {
                return Some((id, TableSpot::RowLine(r), false));
            }
        }
        if q.x > tol && q.y > tol {
            let (r, c) = t.anchor(r_at, c_at);
            return Some((id, TableSpot::Cell(r, c), false));
        }
        None
    }

    /// What of the chosen table is under a screen point.
    pub(crate) fn table_spot(&self, pos: Pos2) -> Option<(u64, TableSpot)> {
        self.spot_at(pos).map(|(id, s, _)| (id, s))
    }

    /// The chosen table's tabs, corner and «=» «||» handles under a screen point (round the
    /// table: they come before the selection box's turning and slanting zones, but not before
    /// its handles).
    pub(crate) fn table_chrome_at(&self, pos: Pos2) -> Option<(u64, TableSpot)> {
        let (id, spot, outside) = self.spot_at(pos)?;
        if !outside {
            return None;
        }
        let tab = self.tab()?;
        if crate::tools::shows_handles(self.tool()) {
            if let (Some((frame, b)), Some(sp)) = (tab.sel_box(), tab.sel_page()) {
                let corners = crate::tools::box_corners(crate::canvas::xf_to_screen(tab, self.canvas_rect, sp) * frame, b);
                if matches!(crate::tools::handle_zone(&corners, pos), Some(crate::tools::HandleZone::Scale(_))) {
                    return None;
                }
            }
        }
        Some((id, spot))
    }

    /// The columns (rows) a tab's menu speaks of: the chosen whole columns (rows) when the tab is
    /// one of them, else its own.
    fn tab_run(&self, id: u64, cols: bool, index: usize) -> (usize, usize) {
        let Some((t, _, _)) = self.table_of(id) else { return (index, index) };
        let Some((_, r, c)) = self.table_cell.filter(|x| x.0 == id) else { return (index, index) };
        let (er, ec) = self.table_cell_end.unwrap_or((r, c));
        let (r0, r1, c0, c1) = (r.min(er), r.max(er), c.min(ec), c.max(ec));
        if cols && r0 == 0 && r1 + 1 >= t.rows && (c0..=c1).contains(&index) {
            (c0, c1)
        } else if !cols && c0 == 0 && c1 + 1 >= t.cols && (r0..=r1).contains(&index) {
            (r0, r1)
        } else {
            (index, index)
        }
    }

    /// A press on the chosen table's tabs, corner, handles, lines or cells (true when it took it).
    pub(crate) fn table_press(&mut self, page: usize, pt: Point, pos: Pos2, mods: egui::Modifiers) -> bool {
        let Some((id, spot)) = self.table_spot(pos) else { return false };
        let Some((t, xf, _)) = self.table_of(id) else { return false };
        let (rows, cols) = (t.rows, t.cols);
        let q = xf.inverse() * pt;
        match spot {
            TableSpot::ColTab(c) => {
                let from = if mods.shift { self.table_cell.filter(|x| x.0 == id).map(|x| x.2).unwrap_or(c) } else { c };
                self.table_cell = Some((id, 0, from.min(c)));
                self.table_cell_end = Some((rows - 1, from.max(c)));
                self.drag = Drag::TableTabs { table: id, page, cols: true, from };
            }
            TableSpot::RowTab(r) => {
                let from = if mods.shift { self.table_cell.filter(|x| x.0 == id).map(|x| x.1).unwrap_or(r) } else { r };
                self.table_cell = Some((id, from.min(r), 0));
                self.table_cell_end = Some((from.max(r), cols - 1));
                self.drag = Drag::TableTabs { table: id, page, cols: false, from };
            }
            TableSpot::ColLine(c) => {
                let sizes = t.col_widths();
                if let Some(tb) = self.tab_mut() {
                    tb.snapshot("Ancho de columna");
                }
                self.drag = Drag::TableLine { table: id, page, cols: true, index: c, start: q.x, sizes };
            }
            TableSpot::RowLine(r) => {
                let sizes = t.row_heights();
                if let Some(tb) = self.tab_mut() {
                    tb.snapshot("Altura de fila");
                }
                self.drag = Drag::TableLine { table: id, page, cols: false, index: r, start: q.y, sizes };
            }
            TableSpot::Cell(r, c) => {
                // ⌥ on a cell's picture or graphic moves it inside the cell.
                if mods.alt {
                    if let Some(o) = t.object_at(r, c) {
                        let (dx, dy) = (o.dx, o.dy);
                        if let Some(tb) = self.tab_mut() {
                            tb.snapshot("Mover el contenido de la celda");
                        }
                        self.table_cell = Some((id, r, c));
                        self.table_cell_end = None;
                        self.drag = Drag::CellObject { table: id, page, row: r, col: c, start: q, from: (dx, dy) };
                        return true;
                    }
                }
                self.cell_press(page, pt, mods.shift);
            }
            // The whole table chosen (no cells); dragged, it moves.
            TableSpot::Corner => {
                self.table_cell = None;
                self.table_cell_end = None;
                self.cell_typing = None;
                let Some(tb) = self.tab_mut() else { return true };
                let Some(n) = tb.doc.get(id).cloned() else { return true };
                let was_dirty = tb.dirty;
                tb.sel = vec![id];
                tb.page = page;
                tb.snapshot("Mover");
                let bounds = n.page_bounds().unwrap_or(kurbo::Rect::ZERO);
                self.drag = Drag::MoveSel { page, start: pt, orig: vec![(id, n)], bounds, moved: false, was_dirty };
            }
            TableSpot::GrowRows | TableSpot::GrowCols => {
                let along_cols = spot == TableSpot::GrowCols;
                let orig = Box::new(t.clone());
                if let Some(tb) = self.tab_mut() {
                    tb.snapshot(if along_cols { "Columnas de la tabla" } else { "Filas de la tabla" });
                }
                self.drag = Drag::TableGrow { table: id, page, cols: along_cols, start: if along_cols { q.x } else { q.y }, orig };
            }
            // Its column (row) chosen — or the chosen ones it's among — and its menu open under
            // the arrow.
            TableSpot::ColMenu(i) | TableSpot::RowMenu(i) => {
                let along_cols = matches!(spot, TableSpot::ColMenu(_));
                let (from, to) = self.tab_run(id, along_cols, i);
                if along_cols {
                    self.table_cell = Some((id, 0, from));
                    self.table_cell_end = Some((rows - 1, to));
                } else {
                    self.table_cell = Some((id, from, 0));
                    self.table_cell_end = Some((to, cols - 1));
                }
                self.cell_typing = None;
                if let Some(at) = self.tab_arrow_rect(id, along_cols, i) {
                    set_tab_menu(Some(TabMenu { table: id, cols: along_cols, index: i, from, to, at }));
                }
            }
        }
        true
    }

    /// A tab's arrow on screen.
    fn tab_arrow_rect(&self, id: u64, cols: bool, i: usize) -> Option<egui::Rect> {
        let (cid, xf, page, k) = self.chosen_table()?;
        if cid != id {
            return None;
        }
        let (full, _, _) = self.table_of(id)?;
        let t = full.shown();
        let tab = self.tab()?;
        let c = if cols { Point::new(t.col_x(i + 1) - ARROW_IN / k, -TAB_H / k / 2.0) } else { Point::new(-ARROW_IN / k, (t.row_y(i) + t.row_y(i + 1)) / 2.0) };
        let s = crate::canvas::page_to_screen(tab, self.canvas_rect, page, xf * c);
        Some(egui::Rect::from_center_size(s, Vec2::splat(ARROW_R as f32 * 2.0)))
    }

    /// Dragging over the tabs (several columns or rows), a line (a column's width, a row's
    /// height), «=» or «||» (rows or columns more or fewer) or a cell's content.
    pub(crate) fn table_pointer_drag(&mut self, pos: Pos2) -> bool {
        enum D {
            Tabs { table: u64, page: usize, cols: bool, from: usize },
            Line { table: u64, page: usize, cols: bool, index: usize, start: f64, sizes: Vec<f64> },
            Obj { table: u64, page: usize, row: usize, col: usize, start: Point, from: (f64, f64) },
            Grow { table: u64, page: usize, cols: bool, start: f64, orig: TableData },
        }
        let d = match &self.drag {
            Drag::TableTabs { table, page, cols, from } => D::Tabs { table: *table, page: *page, cols: *cols, from: *from },
            Drag::TableLine { table, page, cols, index, start, sizes } => D::Line { table: *table, page: *page, cols: *cols, index: *index, start: *start, sizes: sizes.clone() },
            Drag::CellObject { table, page, row, col, start, from } => D::Obj { table: *table, page: *page, row: *row, col: *col, start: *start, from: *from },
            Drag::TableGrow { table, page, cols, start, orig } => D::Grow { table: *table, page: *page, cols: *cols, start: *start, orig: (**orig).clone() },
            _ => return false,
        };
        match d {
            D::Tabs { table, page, cols, from } => {
                let Some((t, xf, _)) = self.table_of(table) else { return true };
                let q = xf.inverse() * self.to_page(page, pos);
                if cols {
                    let c = (0..t.cols).find(|&c| q.x <= t.col_x(c + 1)).unwrap_or(t.cols - 1);
                    let rows = t.rows;
                    self.table_cell = Some((table, 0, from.min(c)));
                    self.table_cell_end = Some((rows - 1, from.max(c)));
                } else {
                    let r = (0..t.rows).find(|&r| q.y <= t.row_y(r + 1)).unwrap_or(t.rows - 1);
                    let cols_n = t.cols;
                    self.table_cell = Some((table, from.min(r), 0));
                    self.table_cell_end = Some((from.max(r), cols_n - 1));
                }
                true
            }
            D::Line { table, page, cols, index, start, sizes } => {
                let Some((_, xf, _)) = self.table_of(table) else { return true };
                let q = xf.inverse() * self.to_page(page, pos);
                let d = if cols { q.x - start } else { q.y - start };
                let mut s = sizes.clone();
                if let Some(v) = s.get_mut(index) {
                    *v = (*v + d).max(4.0);
                }
                let size = s.get(index).copied().unwrap_or(0.0);
                if let Some(tb) = self.tab_mut() {
                    if let Some(t) = crate::tablemode::table_mut(tb, table) {
                        if cols {
                            t.set_col_widths(&s);
                        } else {
                            t.set_row_heights(&s);
                        }
                    }
                    tb.touch();
                    let k = tb.doc.unit.pts(tb.doc.dpi);
                    let u = tb.doc.unit.short();
                    self.hint = format!("{} {:.1} {u}", if cols { "Ancho" } else { "Alto" }, size / k);
                }
                true
            }
            D::Obj { table, page, row, col, start, from } => {
                let Some((_, xf, _)) = self.table_of(table) else { return true };
                let q = xf.inverse() * self.to_page(page, pos);
                let (dx, dy) = (from.0 + q.x - start.x, from.1 + q.y - start.y);
                if let Some(tb) = self.tab_mut() {
                    if let Some(t) = crate::tablemode::table_mut(tb, table) {
                        if let Some(o) = t.objects.iter_mut().find(|o| o.row == row && o.col == col) {
                            o.dx = dx;
                            o.dy = dy;
                        }
                    }
                    tb.touch();
                }
                true
            }
            // As many rows (columns) more as the last one's height (width) fits in the drag, or
            // as many fewer (only empty ones, and one stays), from the table as it was.
            D::Grow { table, page, cols, start, orig } => {
                let Some((_, xf, _)) = self.table_of(table) else { return true };
                let q = xf.inverse() * self.to_page(page, pos);
                let d = if cols { q.x - start } else { q.y - start };
                let step = if cols { orig.col_widths().last().copied() } else { orig.row_heights().last().copied() }.unwrap_or(20.0).max(4.0);
                let n = (d / step).round() as i64;
                let mut t = orig;
                if n > 0 {
                    for _ in 0..n.min(200) {
                        if cols {
                            if t.cols >= 50 {
                                break;
                            }
                            t.insert_col(t.cols);
                        } else {
                            if t.rows >= 1000 {
                                break;
                            }
                            t.insert_row(t.rows);
                        }
                    }
                } else {
                    for _ in 0..(-n).min(1000) {
                        if cols {
                            if t.cols <= 1 || !t.col_empty(t.cols - 1) {
                                break;
                            }
                            t.delete_col(t.cols - 1);
                        } else {
                            if t.rows <= 1 || !t.row_empty(t.rows - 1) {
                                break;
                            }
                            t.delete_row(t.rows - 1);
                        }
                    }
                }
                let count = if cols { t.cols } else { t.rows };
                if let Some(tb) = self.tab_mut() {
                    if let Some(x) = crate::tablemode::table_mut(tb, table) {
                        if *x != t {
                            *x = t;
                            tb.touch();
                        }
                    }
                }
                self.hint = format!("{} {count}", if cols { "Columnas:" } else { "Filas:" });
                true
            }
        }
    }

    /// «=» or «||» let go: a click that changed nothing leaves no step in the history; the
    /// chosen cells stay inside the table.
    pub(crate) fn table_grow_done(&mut self, table: u64, orig: &TableData) {
        self.hint.clear();
        let same = self.table_of(table).is_some_and(|(t, _, _)| t == orig);
        let size = self.table_of(table).map(|(t, _, _)| (t.rows, t.cols));
        if same {
            if let Some(tb) = self.tab_mut() {
                if matches!(tb.undo.last(), Some((l, _)) if l == "Filas de la tabla" || l == "Columnas de la tabla") {
                    tb.undo.pop();
                }
            }
        }
        if let (Some((id, r, c)), Some((rows, cols))) = (self.table_cell.filter(|x| x.0 == table), size) {
            if r >= rows || c >= cols {
                self.table_cell = Some((id, r.min(rows - 1), c.min(cols - 1)));
            }
            if let Some((er, ec)) = self.table_cell_end {
                self.table_cell_end = Some((er.min(rows - 1), ec.min(cols - 1)));
            }
        }
    }

    /// The cursor over the chosen table: a resize cursor on its lines and on «=» «||», a hand on
    /// its tabs and arrows, the move cursor on its corner.
    pub(crate) fn table_cursor(&self, pos: Pos2) -> Option<egui::CursorIcon> {
        let (_, spot) = self.table_spot(pos)?;
        Some(match spot {
            TableSpot::ColLine(_) => egui::CursorIcon::ResizeColumn,
            TableSpot::RowLine(_) => egui::CursorIcon::ResizeRow,
            TableSpot::ColTab(_) | TableSpot::RowTab(_) | TableSpot::ColMenu(_) | TableSpot::RowMenu(_) => egui::CursorIcon::PointingHand,
            TableSpot::Corner => egui::CursorIcon::Move,
            TableSpot::GrowRows => egui::CursorIcon::ResizeVertical,
            TableSpot::GrowCols => egui::CursorIcon::ResizeHorizontal,
            TableSpot::Cell(..) => egui::CursorIcon::Cell,
        })
    }

    /// The chosen table's tabs (those of the chosen cells tinted with the accent, whole columns
    /// and rows in it), the arrow of the tab under the pointer, the corner's round handle, «=»
    /// and «||», and the line under the pointer or being dragged.
    pub(crate) fn paint_table_tabs(&self, painter: &egui::Painter, view: egui::Rect) {
        let Some((id, xf, page, k)) = self.chosen_table() else { return };
        let Some((full, _, _)) = self.table_of(id) else { return };
        let t = full.shown();
        let Some(tab) = self.tab() else { return };
        let pal = self.pal;
        // Table units to the screen; on whole pixels when the table isn't turned or slanted.
        let m = crate::canvas::xf_to_screen(tab, view, page) * xf;
        let co = m.as_coeffs();
        let upright = co[1].abs() < 1e-9 && co[2].abs() < 1e-9 && co[0] > 0.0 && co[3] > 0.0;
        let angle = co[1].atan2(co[0]) as f32;
        let ppp = painter.pixels_per_point();
        let to = |p: Point| {
            let s = m * p;
            Pos2::new(s.x as f32, s.y as f32)
        };
        let px = |v: f64| v / k;
        let (th, rw) = (px(TAB_H), px(row_tab_w(t.rows)));
        let quad = |a: Point, b: Point| -> Vec<Pos2> {
            if upright {
                let r = egui::Rect::from_two_pos(to(a), to(b)).round_to_pixels(ppp);
                vec![r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom()]
            } else {
                vec![to(a), to(Point::new(b.x, a.y)), to(b), to(Point::new(a.x, b.y))]
            }
        };
        // A hairline from a to b (on a pixel's middle when upright).
        let hair = |a: Point, b: Point, c: Color32| {
            let (mut p, mut q) = (to(a), to(b));
            if upright {
                if (p.x - q.x).abs() < 0.01 {
                    p.x = p.x.round_to_pixel_center(ppp);
                    q.x = p.x;
                } else {
                    p.y = p.y.round_to_pixel_center(ppp);
                    q.y = p.y;
                }
            }
            painter.line_segment([p, q], Stroke::new(1.0, c));
        };
        let label = |at: Point, s: &str, c: Color32| {
            let font = egui::FontId::proportional(10.0);
            let g = painter.layout_no_wrap(s.to_string(), font, c);
            let center = to(at);
            let pos = center - g.size() / 2.0;
            if upright {
                painter.galley(pos.round_to_pixels(ppp), g, c);
            } else {
                painter.add(egui::epaint::TextShape::new(pos, g, c).with_angle_and_anchor(angle, egui::Align2::CENTER_CENTER));
            }
        };
        // Numbers' light grey in both looks (they sit on the page), the chosen ones in the accent.
        let (base, edge, ink) = if pal.dark {
            (Color32::from_rgb(0xD6, 0xD6, 0xDB), Color32::from_rgb(0xB0, 0xB0, 0xB6), Color32::from_rgb(0x5C, 0x5C, 0x61))
        } else {
            (Color32::from_rgb(0xE8, 0xE8, 0xEC), Color32::from_rgb(0xCF, 0xCF, 0xD4), Color32::from_rgb(0x86, 0x86, 0x8B))
        };
        let mix = |a: Color32, b: Color32, f: f32| {
            let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * f).round() as u8;
            Color32::from_rgb(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()))
        };
        let tint = mix(base, pal.accent, 0.24);
        let tint_ink = mix(pal.accent, Color32::BLACK, 0.15);
        let range = self.cell_range().filter(|x| x.0 == id).map(|x| (x.1, x.2, x.3, x.4));
        let whole_cols = range.is_some_and(|(r0, _, r1, _)| r0 == 0 && r1 + 1 >= full.rows);
        let whole_rows = range.is_some_and(|(_, c0, _, c1)| c0 == 0 && c1 + 1 >= full.cols);
        // What the pointer is over (nothing while dragging), and the menu open on this table.
        let hover = painter.ctx().input(|i| i.pointer.hover_pos());
        let hot = if matches!(self.drag, Drag::None) { hover.and_then(|h| self.table_spot(h)).filter(|s| s.0 == id).map(|s| s.1) } else { None };
        let menu = tab_menu().filter(|m| m.table == id);
        // A tab's arrow: a small disc with a chevron pointing down.
        let arrow = |c: Point, on: bool| {
            let p = to(c);
            painter.circle_filled(p, ARROW_R as f32, if on { pal.accent } else { Color32::from_black_alpha(26) });
            crate::theme::chevron(painter, p + Vec2::new(0.0, 0.5), 5.5, crate::theme::Dir::Down, if on { Color32::WHITE } else { ink });
        };
        // The column tabs.
        for c in 0..t.cols {
            let (x0, x1) = (t.col_x(c), t.col_x(c + 1));
            let chosen = range.is_some_and(|(_, c0, _, c1)| c >= c0 && c <= c1);
            let (fill, text) = match (chosen, whole_cols) {
                (true, true) => (pal.accent, Color32::WHITE),
                (true, false) => (tint, tint_ink),
                _ => (base, ink),
            };
            painter.add(egui::Shape::convex_polygon(quad(Point::new(x0, -th), Point::new(x1, 0.0)), fill, Stroke::NONE));
            let shows_arrow = matches!(hot, Some(TableSpot::ColTab(i) | TableSpot::ColMenu(i)) if i == c) || menu.is_some_and(|m| m.cols && m.index == c);
            let narrow = (x1 - x0) * k < 2.0 * (ARROW_IN + ARROW_R) + 14.0;
            let lx = if shows_arrow && narrow { (x0 + x1 - px(ARROW_IN + ARROW_R)) / 2.0 } else { (x0 + x1) / 2.0 };
            label(Point::new(lx, -th / 2.0), &crate::formulas::col_name(c), text);
            if shows_arrow {
                arrow(Point::new(x1 - px(ARROW_IN), -th / 2.0), matches!(hot, Some(TableSpot::ColMenu(i)) if i == c) || menu.is_some_and(|m| m.cols && m.index == c));
            }
        }
        // The row tabs.
        for r in 0..t.rows {
            let (y0, y1) = (t.row_y(r), t.row_y(r + 1));
            let chosen = range.is_some_and(|(r0, _, r1, _)| r >= r0 && r <= r1);
            let (fill, text) = match (chosen, whole_rows) {
                (true, true) => (pal.accent, Color32::WHITE),
                (true, false) => (tint, tint_ink),
                _ => (base, ink),
            };
            painter.add(egui::Shape::convex_polygon(quad(Point::new(-rw, y0), Point::new(0.0, y1)), fill, Stroke::NONE));
            let shows_arrow = matches!(hot, Some(TableSpot::RowTab(i) | TableSpot::RowMenu(i)) if i == r) || menu.is_some_and(|m| !m.cols && m.index == r);
            let lx = if shows_arrow { (-rw - px(ARROW_IN + ARROW_R)) / 2.0 } else { -rw / 2.0 };
            if (y1 - y0) * k >= 9.0 {
                label(Point::new(lx, (y0 + y1) / 2.0), &(r + 1).to_string(), text);
            }
            if shows_arrow {
                arrow(Point::new(-px(ARROW_IN), (y0 + y1) / 2.0), matches!(hot, Some(TableSpot::RowMenu(i)) if i == r) || menu.is_some_and(|m| !m.cols && m.index == r));
            }
        }
        // The corner where they meet.
        painter.add(egui::Shape::convex_polygon(quad(Point::new(-rw, -th), Point::new(0.0, 0.0)), base, Stroke::NONE));
        // Hairlines between the tabs and round them.
        for c in 1..t.cols {
            hair(Point::new(t.col_x(c), -th), Point::new(t.col_x(c), 0.0), edge);
        }
        for r in 1..t.rows {
            hair(Point::new(-rw, t.row_y(r)), Point::new(0.0, t.row_y(r)), edge);
        }
        hair(Point::new(-rw, -th), Point::new(t.w, -th), edge);
        hair(Point::new(t.w, -th), Point::new(t.w, 0.0), edge);
        hair(Point::new(-rw, -th), Point::new(-rw, t.h), edge);
        hair(Point::new(-rw, t.h), Point::new(0.0, t.h), edge);
        hair(Point::new(-rw, 0.0), Point::new(t.w, 0.0), edge);
        hair(Point::new(0.0, -th), Point::new(0.0, t.h), edge);
        // The round handle: the whole table.
        let knob = to(Point::new(-rw / 2.0, -th / 2.0));
        let knob_hot = hot == Some(TableSpot::Corner) || matches!(&self.drag, Drag::MoveSel { orig, .. } if orig.len() == 1 && orig[0].0 == id && range.is_none());
        painter.circle_filled(knob, KNOB_R, if knob_hot { pal.accent } else { Color32::WHITE });
        painter.circle_stroke(knob, KNOB_R, Stroke::new(1.0, if knob_hot { pal.accent } else { ink }));
        // «=» under the row tabs, «||» after the column tabs.
        let grow = |c: Point, across: bool, on: bool| {
            let p = to(c);
            let col = if on { pal.accent } else { ink };
            painter.circle_filled(p, GROW_R as f32, Color32::WHITE);
            painter.circle_stroke(p, GROW_R as f32, Stroke::new(1.0, if on { pal.accent } else { edge }));
            for d in [-1.6f32, 1.6] {
                let (a, b) = if across { (p + Vec2::new(-3.2, d), p + Vec2::new(3.2, d)) } else { (p + Vec2::new(d, -3.2), p + Vec2::new(d, 3.2)) };
                painter.line_segment([a, b], Stroke::new(1.2, col));
            }
        };
        let growing = |cols: bool| matches!(&self.drag, Drag::TableGrow { table, cols: c, .. } if *table == id && *c == cols);
        grow(Point::new(-rw / 2.0, t.h + px(GROW_OUT)), true, hot == Some(TableSpot::GrowRows) || growing(false));
        grow(Point::new(t.w + px(GROW_OUT), -th / 2.0), false, hot == Some(TableSpot::GrowCols) || growing(true));
        // The line being dragged or under the pointer: along the tab and through the table, but
        // not across merged cells (there's no line there).
        let line = match &self.drag {
            Drag::TableLine { table, cols, index, .. } if *table == id => Some((*cols, *index)),
            _ => hot.and_then(|s| match s {
                TableSpot::ColLine(c) => Some((true, c)),
                TableSpot::RowLine(r) => Some((false, r)),
                _ => None,
            }),
        };
        if let Some((cols, i)) = line {
            let s = Stroke::new(2.0, pal.accent);
            if cols {
                let x = t.col_x(i + 1);
                painter.line_segment([to(Point::new(x, -th)), to(Point::new(x, 0.0))], s);
                for r in 0..t.rows {
                    if i + 1 >= t.cols || t.anchor(r, i) != t.anchor(r, i + 1) {
                        painter.line_segment([to(Point::new(x, t.row_y(r))), to(Point::new(x, t.row_y(r + 1)))], s);
                    }
                }
            } else {
                let y = t.row_y(i + 1);
                painter.line_segment([to(Point::new(-rw, y)), to(Point::new(0.0, y))], s);
                for c in 0..t.cols {
                    if i + 1 >= t.rows || t.anchor(i, c) != t.anchor(i + 1, c) {
                        painter.line_segment([to(Point::new(t.col_x(c), y)), to(Point::new(t.col_x(c + 1), y))], s);
                    }
                }
            }
        }
    }

    /// A tab's menu, while it's open (under its arrow): insert columns (rows) before and after,
    /// delete them, sort the table by the column and fit them to what they hold — what can't act
    /// now is dimmed.
    pub(crate) fn table_tab_menu(&mut self, ctx: &egui::Context) {
        if self.frame_no == 75 && std::env::var("PRESSCRAFT_TEST").as_deref() == Ok("tablemode") {
            self.test_table_extras(ctx);
        }
        let Some(m) = tab_menu() else { return };
        // It goes with its table, or when the table isn't chosen any more.
        let Some(t) = self.table_of(m.table).map(|x| x.0.clone()).filter(|_| self.chosen_table().is_some_and(|c| c.0 == m.table)) else {
            set_tab_menu(None);
            return;
        };
        let id = m.table;
        let count = if m.cols { t.cols } else { t.rows };
        if m.index >= count {
            set_tab_menu(None);
            return;
        }
        let (from, to) = (m.from.min(count - 1), m.to.min(count - 1));
        let n = to - from + 1;
        let mut open = true;
        let mut act: Option<u8> = None;
        egui::Popup::new(egui::Id::new("table-tab-menu"), ctx.clone(), m.at, egui::LayerId::background())
            .kind(egui::PopupKind::Menu)
            .layout(egui::Layout::top_down_justified(egui::Align::Min))
            .style(egui::containers::menu::menu_style)
            .gap(4.0)
            .open_bool(&mut open)
            .show(|ui| {
                ui.set_min_width(200.0);
                let plural = if n > 1 { "s" } else { "" };
                if m.cols {
                    if ui.button(format!("Insertar columna{plural} antes")).clicked() {
                        act = Some(0);
                    }
                    if ui.button(format!("Insertar columna{plural} después")).clicked() {
                        act = Some(1);
                    }
                    if ui.add_enabled(n < t.cols, egui::Button::new(format!("Eliminar columna{plural}"))).clicked() {
                        act = Some(2);
                    }
                    ui.separator();
                    let sortable = t.can_sort();
                    if ui.add_enabled(sortable, egui::Button::new("Ordenar de forma ascendente")).clicked() {
                        act = Some(3);
                    }
                    if ui.add_enabled(sortable, egui::Button::new("Ordenar de forma descendente")).clicked() {
                        act = Some(4);
                    }
                    ui.separator();
                    if ui.button("Ajustar ancho al contenido").clicked() {
                        act = Some(5);
                    }
                } else {
                    if ui.button(format!("Insertar fila{plural} encima")).clicked() {
                        act = Some(0);
                    }
                    if ui.button(format!("Insertar fila{plural} debajo")).clicked() {
                        act = Some(1);
                    }
                    if ui.add_enabled(n < t.rows, egui::Button::new(format!("Eliminar fila{plural}"))).clicked() {
                        act = Some(2);
                    }
                    ui.separator();
                    if ui.button("Ajustar altura al contenido").clicked() {
                        act = Some(5);
                    }
                }
            });
        if act.is_some() || !open {
            set_tab_menu(None);
        }
        let Some(a) = act else { return };
        let (rows, cols) = (t.rows, t.cols);
        match (a, m.cols) {
            (0 | 1, true) => {
                let at = if a == 0 { from } else { to + 1 };
                self.table_edit(id, if n > 1 { "Insertar columnas" } else { "Insertar columna" }, |tb| {
                    for _ in 0..n {
                        tb.insert_col(at);
                    }
                });
                self.table_cell = Some((id, 0, at));
                self.table_cell_end = Some((rows - 1, at + n - 1));
            }
            (0 | 1, false) => {
                let at = if a == 0 { from } else { to + 1 };
                self.table_edit(id, if n > 1 { "Insertar filas" } else { "Insertar fila" }, |tb| {
                    for _ in 0..n {
                        tb.insert_row(at);
                    }
                });
                self.table_cell = Some((id, at, 0));
                self.table_cell_end = Some((at + n - 1, cols - 1));
            }
            (2, along_cols) => {
                self.table_edit(id, if along_cols { "Eliminar columnas" } else { "Eliminar filas" }, |tb| {
                    for _ in 0..n {
                        if along_cols {
                            tb.delete_col(from);
                        } else {
                            tb.delete_row(from);
                        }
                    }
                });
                self.table_cell = None;
                self.table_cell_end = None;
            }
            (3 | 4, _) => {
                let col = m.index;
                self.table_edit(id, "Ordenar", |tb| {
                    tb.sort_rows(col, a == 3);
                });
            }
            (_, along_cols) => {
                if along_cols {
                    let best = self.optimal_widths(&t);
                    let mut ws = t.col_widths();
                    for i in from..=to {
                        ws[i] = best[i];
                    }
                    self.table_edit(id, "Ajustar ancho al contenido", |tb| tb.set_col_widths(&ws));
                } else {
                    let best = self.optimal_heights(&t);
                    let mut hs = t.row_heights();
                    for i in from..=to {
                        hs[i] = best[i];
                    }
                    self.table_edit(id, "Ajustar altura al contenido", |tb| tb.set_row_heights(&hs));
                }
            }
        }
    }

    /// PRESSCRAFT_TEST=tablemode with PRESSCRAFT_TABLE: a section in view («props», «estilo»,
    /// «pos»), a column's menu open («menu») and the Lienzo zoomed («zoom2.4»), once the palette
    /// is drawn.
    fn test_table_extras(&mut self, ctx: &egui::Context) {
        let opts = std::env::var("PRESSCRAFT_TABLE").unwrap_or_default();
        let has = |k: &str| opts.split(',').any(|o| o.trim() == k);
        for (k, title) in [("props", "Propiedades de celda"), ("estilo", "Estilo"), ("pos", "Posición y tamaño")] {
            if has(k) {
                ctx.data_mut(|d| d.insert_temp(egui::Id::new("section-reveal"), title.to_string()));
            }
        }
        // «zoom2.4»: that zoom, round the table's top-left corner.
        if let Some(z) = opts.split(',').find_map(|o| o.trim().strip_prefix("zoom").and_then(|v| v.parse::<f64>().ok())) {
            if let Some((_, xf, page, _)) = self.chosen_table() {
                let rect = self.canvas_rect;
                let at = self.tab().map(|tab| crate::canvas::page_to_screen(tab, rect, page, xf * Point::ZERO));
                if let (Some(at), Some(tab)) = (at, self.tab_mut()) {
                    crate::canvas::zoom_at(tab, rect, at, z);
                }
            }
        }
        if has("menu") {
            if let Some((id, ..)) = self.chosen_table() {
                let i = 1;
                let (from, to) = self.tab_run(id, true, i);
                if let Some(at) = self.tab_arrow_rect(id, true, i) {
                    set_tab_menu(Some(TabMenu { table: id, cols: true, index: i, from, to, at }));
                }
            }
        }
    }
}
