//! Board's pointers on a chosen table (Numbers' and Pages' way): a tab over each column and
//! beside each row (a click chooses the column or row, a drag several), the lines between them
//! (dragged, a column grows wider or a row taller and the table with it), and the cells (with the
//! selection, a press on a chosen table chooses cells and a drag sweeps over them; ⌥ drags a
//! cell's picture or graphic inside it).

use crate::app::App;
use crate::tools::{Drag, Tool};
use eframe::egui::{self, Color32, Pos2, Stroke, Vec2};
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
}

/// A tab's thickness and its gap to the table (screen points).
const TAB: f64 = 13.0;
const GAP: f64 = 4.0;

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

    /// What of the chosen table is under a screen point.
    pub(crate) fn table_spot(&self, pos: Pos2) -> Option<(u64, TableSpot)> {
        let (id, xf, page, k) = self.chosen_table()?;
        let (t, _, _) = self.table_of(id)?;
        let q = xf.inverse() * self.to_page(page, pos);
        let tol = 4.0 / k;
        let (th, gap) = (TAB / k, GAP / k);
        let col_of = |x: f64| (0..t.cols).find(|&c| x <= t.col_x(c + 1)).unwrap_or(t.cols - 1);
        let row_of = |y: f64| (0..t.rows).find(|&r| y <= t.row_y(r + 1)).unwrap_or(t.rows - 1);
        let near_col = |x: f64| (0..t.cols).find(|&c| (x - t.col_x(c + 1)).abs() <= tol);
        let near_row = |y: f64| (0..t.rows).find(|&r| (y - t.row_y(r + 1)).abs() <= tol);
        // The column tabs over the table, the row tabs at its left.
        if q.y >= -gap - th && q.y < -gap * 0.5 && q.x >= -tol && q.x <= t.w + tol {
            return Some((id, near_col(q.x).map(TableSpot::ColLine).unwrap_or(TableSpot::ColTab(col_of(q.x)))));
        }
        if q.x >= -gap - th && q.x < -gap * 0.5 && q.y >= -tol && q.y <= t.h + tol {
            return Some((id, near_row(q.y).map(TableSpot::RowLine).unwrap_or(TableSpot::RowTab(row_of(q.y)))));
        }
        if q.x < -tol || q.y < -tol || q.x > t.w + tol || q.y > t.h + tol {
            return None;
        }
        // The lines between cells (the outer left and top edges move the table).
        if let Some(c) = near_col(q.x) {
            if q.y > tol {
                return Some((id, TableSpot::ColLine(c)));
            }
        }
        if let Some(r) = near_row(q.y) {
            if q.x > tol {
                return Some((id, TableSpot::RowLine(r)));
            }
        }
        if q.x > tol && q.y > tol {
            let (r, c) = t.anchor(row_of(q.y), col_of(q.x));
            return Some((id, TableSpot::Cell(r, c)));
        }
        None
    }

    /// A press on the chosen table's tabs, lines or cells (true when it took it).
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
        }
        true
    }

    /// Dragging over the tabs (several columns or rows), a line (a column's width, a row's
    /// height) or a cell's content.
    pub(crate) fn table_pointer_drag(&mut self, pos: Pos2) -> bool {
        enum D {
            Tabs { table: u64, page: usize, cols: bool, from: usize },
            Line { table: u64, page: usize, cols: bool, index: usize, start: f64, sizes: Vec<f64> },
            Obj { table: u64, page: usize, row: usize, col: usize, start: Point, from: (f64, f64) },
        }
        let d = match &self.drag {
            Drag::TableTabs { table, page, cols, from } => D::Tabs { table: *table, page: *page, cols: *cols, from: *from },
            Drag::TableLine { table, page, cols, index, start, sizes } => D::Line { table: *table, page: *page, cols: *cols, index: *index, start: *start, sizes: sizes.clone() },
            Drag::CellObject { table, page, row, col, start, from } => D::Obj { table: *table, page: *page, row: *row, col: *col, start: *start, from: *from },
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
        }
    }

    /// The cursor over the chosen table: a resize cursor on its lines.
    pub(crate) fn table_cursor(&self, pos: Pos2) -> Option<egui::CursorIcon> {
        let (_, spot) = self.table_spot(pos)?;
        Some(match spot {
            TableSpot::ColLine(_) => egui::CursorIcon::ResizeColumn,
            TableSpot::RowLine(_) => egui::CursorIcon::ResizeRow,
            TableSpot::ColTab(_) | TableSpot::RowTab(_) => egui::CursorIcon::PointingHand,
            TableSpot::Cell(..) => egui::CursorIcon::Cell,
        })
    }

    /// The chosen table's tabs (the chosen columns and rows in the accent) and the line under the
    /// pointer.
    pub(crate) fn paint_table_tabs(&self, painter: &egui::Painter, view: egui::Rect) {
        let Some((id, xf, page, k)) = self.chosen_table() else { return };
        let Some((t, _, _)) = self.table_of(id) else { return };
        let Some(tab) = self.tab() else { return };
        let to = |p: Point| crate::canvas::page_to_screen(tab, view, page, xf * p);
        let (th, gap) = (TAB / k, GAP / k);
        let range = self.cell_range().filter(|x| x.0 == id).map(|x| (x.1, x.2, x.3, x.4));
        let pal = self.pal;
        let quad = |a: Point, b: Point| -> Vec<Pos2> { vec![to(Point::new(a.x, a.y)), to(Point::new(b.x, a.y)), to(Point::new(b.x, b.y)), to(Point::new(a.x, b.y))] };
        let base = if pal.dark { Color32::from_gray(70) } else { Color32::from_gray(222) };
        let edge = if pal.dark { Color32::from_gray(110) } else { Color32::from_gray(170) };
        for c in 0..t.cols {
            let on = range.is_some_and(|(r0, c0, r1, c1)| r0 == 0 && r1 == t.rows - 1 && c >= c0 && c <= c1);
            let q = quad(Point::new(t.col_x(c) + 0.5 / k, -gap - th), Point::new(t.col_x(c + 1) - 0.5 / k, -gap));
            painter.add(egui::Shape::convex_polygon(q, if on { pal.accent } else { base }, Stroke::new(0.8, edge)));
        }
        for r in 0..t.rows {
            let on = range.is_some_and(|(r0, c0, r1, c1)| c0 == 0 && c1 == t.cols - 1 && r >= r0 && r <= r1);
            let q = quad(Point::new(-gap - th, t.row_y(r) + 0.5 / k), Point::new(-gap, t.row_y(r + 1) - 0.5 / k));
            painter.add(egui::Shape::convex_polygon(q, if on { pal.accent } else { base }, Stroke::new(0.8, edge)));
        }
        // The line being dragged or under the pointer.
        let line = match &self.drag {
            Drag::TableLine { table, cols, index, .. } if *table == id => Some((*cols, *index)),
            _ => painter.ctx().input(|i| i.pointer.hover_pos()).and_then(|h| self.table_spot(h)).and_then(|(_, s)| match s {
                TableSpot::ColLine(c) => Some((true, c)),
                TableSpot::RowLine(r) => Some((false, r)),
                _ => None,
            }),
        };
        if let Some((cols, i)) = line {
            let (a, b) = if cols { (Point::new(t.col_x(i + 1), -gap - th), Point::new(t.col_x(i + 1), t.h)) } else { (Point::new(-gap - th, t.row_y(i + 1)), Point::new(t.w, t.row_y(i + 1))) };
            painter.line_segment([to(a), to(b)], Stroke::new(2.0, pal.accent));
        }
        let _ = Vec2::ZERO;
    }
}
