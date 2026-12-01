//! Printing with the prepress options of CorelDRAW-style print windows (TraceDraw's among them),
//! shown in Pixelmator Pro's look (print_ui.rs): General (destination, paper, pages, copies),
//! Color (composite, greyscale or CMYK separations with the plates to print, empty plates
//! skipped, separations in their ink colour, resolution), Screens (lineature, angle of each ink,
//! dot shape; simulated on the sheets), Imposition (position and size; as in the document, 2 or 4
//! per sheet, saddle-stitched booklet with signatures and creep, grid with order across, down or
//! cut-and-stack, step and repeat; gaps; tiling; bleed limit) and Marks (negative and emulsion
//! down; crop marks with length, offset and weight; fold marks; registration marks, colour bars
//! and densitometer scale; file, page, plate and screen information), with Issues. The sheets
//! become a PDF that goes to the chosen printer (lpr) or is saved to a file.

use crate::app::DocTab;
use crate::model::*;
use eframe::egui;
use kurbo::Affine;
use tiny_skia::{FillRule, Pixmap, PixmapPaint, PremultipliedColorU8, Transform};

pub const MM: f64 = 72.0 / 25.4;
pub const PAPERS: [(&str, f64, f64); 9] = [
    ("Tamaño de la página", 0.0, 0.0),
    ("A4", 595.28, 841.89),
    ("A3", 841.89, 1190.55),
    ("A5", 419.53, 595.28),
    ("SRA3", 907.09, 1275.59),
    ("Carta", 612.0, 792.0),
    ("Oficio", 612.0, 1008.0),
    ("Tabloide", 792.0, 1224.0),
    ("Tabloide extra (12 × 18 in)", 864.0, 1296.0),
];
pub const TO_FILE: &str = "Imprimir en archivo (PDF)";
/// The process inks: name and the colour a plate is shown in.
pub const INKS: [(&str, [u8; 3]); 4] = [("Cian", [0, 174, 239]), ("Magenta", [236, 0, 140]), ("Amarillo", [255, 222, 0]), ("Negro", [35, 31, 32])];
pub const LAYOUTS: [&str; 6] = ["Como en el documento", "2 por hoja", "4 por hoja", "Folleto (a caballete)", "Cuadrícula", "Repetir (paso y repetición)"];
pub const ORDERS: [&str; 3] = ["Por filas", "Por columnas", "Cortar y apilar"];
pub const DOTS: [&str; 5] = ["Redondo", "Elíptico", "Cuadrado", "Rombo", "Línea"];
/// Lineatures offered (any from 1 to 300 lpp can be typed): coarse ones for posters, screen
/// printing and effects, down to 5 lpp.
pub const LPIS: [f64; 14] = [5.0, 10.0, 15.0, 20.0, 30.0, 45.0, 65.0, 85.0, 100.0, 120.0, 133.0, 150.0, 175.0, 200.0];
/// The usual screen angles: cyan 15°, magenta 75°, yellow 0°, black 45°.
pub const STD_ANGLES: [f64; 4] = [15.0, 75.0, 0.0, 45.0];
/// The output choices (Salida): what the sheets carry.
pub const OUTPUTS: [&str; 4] = ["Color compuesto", "Escala de grises", "Proceso (CMYK)", "Tintas planas (CMYK y planas)"];

/// A spot ink of the document as it prints: its plate (whether it prints) and its screen.
#[derive(Clone, Debug, PartialEq)]
pub struct SpotInk {
    pub name: String,
    pub color: Rgba,
    pub print: bool,
    pub lpi: f64,
    pub angle: f64,
    pub dot: u8,
}

impl SpotInk {
    /// The colour its plate is shown in.
    pub fn rgb(&self) -> [u8; 3] {
        let [r, g, b, _] = self.color.to_u8();
        [r, g, b]
    }
}

pub struct PrintState {
    pub tab: u8,
    pub printers: Vec<String>,
    pub printer: usize,
    pub paper: usize,
    /// 0 automática, 1 vertical, 2 horizontal.
    pub orientation: u8,
    /// 0 documento actual, 1 página actual, 2 páginas, 3 selección.
    pub range: u8,
    pub pages: String,
    /// 0 todas, 1 impares, 2 pares.
    pub parity: u8,
    pub copies: u32,
    pub collate: bool,
    /// The last sheet first (for printers that stack face up).
    pub reverse: bool,
    /// The output (OUTPUTS): 0 color compuesto, 1 escala de grises, 2 proceso (CMYK
    /// separations), 3 tintas planas (CMYK separations and a plate per spot ink).
    pub color: u8,
    pub dpi: f64,
    /// Separations: which plates (cyan, magenta, yellow, black).
    pub plates: [bool; 4],
    pub skip_empty: bool,
    /// Separations shown in their ink's colour instead of black.
    pub ink_in_color: bool,
    /// Screens: simulate the halftone dots on the sheets.
    pub halftone: bool,
    /// Lineature in lines per inch.
    pub lpi: f64,
    /// Index into DOTS.
    pub dot: u8,
    /// Screen angle of each ink (cyan, magenta, yellow, black).
    pub angles: [f64; 4],
    /// Lineature and dot shape of each process ink (cyan, magenta, yellow, black).
    pub lpis: [f64; 4],
    pub dots: [u8; 4],
    /// The document's spot inks, each with its plate and screen.
    pub spots: Vec<SpotInk>,
    /// 0 como en el documento, 1 ajustar a la página, 2 cambiar la posición.
    pub position: u8,
    pub anchor: u8,
    pub scale: f64,
    pub tile: bool,
    pub overlap: f64,
    pub tile_marks: bool,
    /// Index into LAYOUTS.
    pub imposition: u8,
    /// Grid and step-and-repeat: columns and rows.
    pub cols: u32,
    pub rows: u32,
    /// Gaps between the pages on the sheet, across and down (mm).
    pub gap_x: f64,
    pub gap_y: f64,
    /// Index into ORDERS (grid).
    pub order: u8,
    /// Booklet: sheets per signature (0: all in one), creep per sheet (mm), fold marks.
    pub signature: u32,
    pub creep: f64,
    pub fold_marks: bool,
    pub bleed: f64,
    /// Paper or film: negative, emulsion down (mirrored).
    pub invert: bool,
    pub mirror: bool,
    pub crop_marks: bool,
    /// Crop marks: length and offset from the trim (mm), line weight (pt).
    pub crop_len: f64,
    pub crop_off: f64,
    pub crop_w: f64,
    pub reg_marks: bool,
    pub color_bars: bool,
    pub densitometer: bool,
    pub file_info: bool,
    pub page_numbers: bool,
    /// The plate's ink and screen next to the page.
    pub plate_info: bool,
    /// Prepress shift of everything on the sheet (mm), for a printer that doesn't centre.
    pub offset_x: f64,
    pub offset_y: f64,
    /// The printer's unprintable margin at the paper's edges (mm), shown in the wide preview and
    /// checked against what the sheet carries.
    pub unprintable: f64,
    /// The wide preview (print_preview.rs) instead of the window, and whether it shows the
    /// unprintable margin.
    pub big: bool,
    pub show_unprintable: bool,
    /// Its zoom (0: the sheet fitted) and the sheet's shift when moved by hand.
    pub zoom: f32,
    pub pan: egui::Vec2,
    /// The sheet shown large (texture, sheet, settings revision, pixels per point of the sheet)
    /// and whether it carries ink in the unprintable margin.
    pub big_tex: Option<(egui::TextureHandle, usize, u64, f64)>,
    pub big_warn: bool,
    /// Every sheet small, with its name, size in points and sheet of the plan, for the strip
    /// (settings revision).
    pub thumbs: Option<(Vec<(egui::TextureHandle, String, f64, f64, usize)>, u64)>,
    pub sheet: usize,
    pub preview: Option<(egui::TextureHandle, usize, u64)>,
    pub rev: u64,
    /// The settings the preview was last drawn with (`key()`): any change, from the window or
    /// elsewhere, draws it again.
    pub drawn: String,
    pub message: String,
    /// The advanced view's tool: 0 the pointer (picks a page of the imposition), 1 the hand, 2
    /// the zoom.
    pub tool: u8,
    /// Each slot's quarter turns clockwise, by (sheet of the plan, slot); `ALL_SHEETS` as the
    /// sheet turns that slot on every sheet.
    pub cell_rot: std::collections::BTreeMap<(usize, usize), u8>,
    /// The page the person put in a slot (None: the slot left empty), by (sheet, slot).
    pub cell_page: std::collections::BTreeMap<(usize, usize), Option<usize>>,
    /// The slot picked with the pointer (sheet of the plan, slot).
    pub pick: Option<(usize, usize)>,
    /// Turning a slot turns it on every sheet.
    pub rot_all: bool,
    /// The layout the choices above were made for; they're forgotten when it changes.
    pub cells_for: String,
}

/// The sheet of `PrintState::cell_rot` that stands for every sheet.
pub const ALL_SHEETS: usize = usize::MAX;

/// One page's place on a sheet of the plan.
#[derive(Clone, Debug)]
pub struct Cell {
    /// Its slot on the sheet (the grid's reading order).
    pub slot: usize,
    pub page: Option<usize>,
    /// Quarter turns clockwise.
    pub rot: u8,
    /// The slot on the sheet, in points: its column's width and its row's height.
    pub cell: kurbo::Rect,
    /// The page's trim box on the sheet (turned).
    pub trim: kurbo::Rect,
    /// What prints of the page with its bleed: its bleed box, cut halfway into a gutter narrower
    /// than two bleeds (with no gutter the pages meet at their trim).
    pub show: kurbo::Rect,
}

/// One sheet of the plan (a tile of a page too big for the paper is a sheet of its own).
#[derive(Clone, Debug)]
pub struct SheetPlan {
    pub cells: Vec<Cell>,
    /// Which group of pages it carries (tiles of one page share it).
    pub group: usize,
}

/// Where every page goes on every sheet, before anything is drawn: the print and the advanced
/// view (which picks and turns the pages in it) use the same one.
#[derive(Clone, Debug)]
pub struct Plan {
    pub pw: f64,
    pub ph: f64,
    pub margin: f64,
    /// The pages' scale on the sheets.
    pub s: f64,
    /// The bleed in page points.
    pub bleed: f64,
    pub sheets: Vec<SheetPlan>,
}

/// The system's printers (printsys.rs: CUPS or Windows' spooler), the default one chosen, and
/// printing to a PDF file last.
fn printers() -> (Vec<String>, usize) {
    let (mut list, default) = crate::printsys::printers();
    let default = default.unwrap_or(0);
    list.push(TO_FILE.to_string());
    (list, default)
}

impl PrintState {
    /// Everything that changes the sheets (the preview is made again when it changes).
    pub fn key(&self) -> String {
        format!(
            "{:?}{:?}{:?}{:?}{:?}",
            (self.paper, self.orientation, self.range, &self.pages, self.parity, self.color, self.position, self.anchor, self.scale, self.tile),
            (self.overlap, self.imposition, self.bleed, self.invert, self.mirror, self.crop_marks, self.reg_marks, self.color_bars, self.densitometer, self.file_info, self.page_numbers),
            (self.reverse, self.plates, self.skip_empty, self.ink_in_color, self.halftone, self.lpi, self.dot, self.angles, self.cols, self.rows, self.gap_x),
            (self.gap_y, self.order, self.signature, self.creep, self.fold_marks, self.crop_len, self.crop_off, self.crop_w, self.plate_info, self.offset_x, self.offset_y),
            (self.unprintable, &self.cell_rot, &self.cell_page, self.lpis, self.dots, &self.spots),
        )
    }
    /// Ink `i`'s screen: process inks 0..4 (cyan, magenta, yellow, black), then the spot inks.
    pub fn ink_screen(&self, i: usize) -> (f64, f64, u8) {
        if i < 4 {
            (self.lpis[i], self.angles[i], self.dots[i])
        } else {
            self.spots.get(i - 4).map(|s| (s.lpi, s.angle, s.dot)).unwrap_or((self.lpi, 45.0, self.dot))
        }
    }
    /// What the slots are counted in: the pages picked and turned in the advanced view belong to it.
    fn layout_key(&self) -> String {
        format!("{:?}", (self.imposition, self.cols, self.rows, self.order, self.range, &self.pages, self.parity, self.signature, self.tile))
    }
    /// Forgets the pages picked and turned by hand when the imposition changes under them.
    pub fn sync_choices(&mut self) {
        let k = self.layout_key();
        if k != self.cells_for {
            if !self.cells_for.is_empty() {
                self.cell_rot.clear();
                self.cell_page.clear();
                self.pick = None;
            }
            self.cells_for = k;
        }
    }
    /// The quarter turns of a slot on a sheet.
    pub fn rot_of(&self, sheet: usize, slot: usize) -> u8 {
        self.cell_rot.get(&(sheet, slot)).or_else(|| self.cell_rot.get(&(ALL_SHEETS, slot))).copied().unwrap_or(0) % 4
    }
    /// Turns a slot to `q` quarter turns: on every sheet when `rot_all`.
    pub fn set_rot(&mut self, sheet: usize, slot: usize, q: u8) {
        if self.rot_all {
            self.cell_rot.retain(|(_, s), _| *s != slot);
            self.cell_rot.insert((ALL_SHEETS, slot), q % 4);
        } else {
            self.cell_rot.insert((sheet, slot), q % 4);
        }
    }
    pub fn new(tab: &DocTab) -> PrintState {
        let (printers, printer) = printers();
        PrintState {
            tab: 0,
            printers,
            printer,
            paper: 0,
            orientation: 0,
            range: 0,
            pages: format!("1-{}", tab.doc.pages.len()),
            parity: 0,
            copies: 1,
            collate: true,
            reverse: false,
            color: 0,
            dpi: 300.0,
            plates: [true; 4],
            skip_empty: false,
            ink_in_color: false,
            halftone: false,
            lpi: 150.0,
            dot: 0,
            angles: STD_ANGLES,
            lpis: [150.0; 4],
            dots: [0; 4],
            spots: crate::spot::inks(&tab.doc).into_iter().map(|(name, color)| SpotInk { name, color, print: true, lpi: 150.0, angle: 45.0, dot: 0 }).collect(),
            position: 0,
            anchor: 0,
            scale: 100.0,
            tile: false,
            overlap: 6.0,
            tile_marks: true,
            imposition: 0,
            cols: 2,
            rows: 2,
            gap_x: 0.0,
            gap_y: 0.0,
            order: 0,
            signature: 0,
            creep: 0.0,
            fold_marks: true,
            bleed: (tab.doc.bleed / MM).max(0.0),
            invert: false,
            mirror: false,
            crop_marks: tab.doc.kind == DocKind::Layout,
            crop_len: 5.0,
            crop_off: 3.0,
            crop_w: 0.3,
            reg_marks: false,
            color_bars: false,
            densitometer: false,
            file_info: false,
            page_numbers: false,
            plate_info: false,
            offset_x: 0.0,
            offset_y: 0.0,
            unprintable: 4.0,
            big: false,
            show_unprintable: true,
            zoom: 0.0,
            pan: egui::Vec2::ZERO,
            big_tex: None,
            big_warn: false,
            thumbs: None,
            sheet: 0,
            preview: None,
            rev: 1,
            drawn: String::new(),
            message: String::new(),
            tool: 0,
            cell_rot: Default::default(),
            cell_page: Default::default(),
            pick: None,
            rot_all: true,
            cells_for: String::new(),
        }
    }
    /// Columns and rows of pages on each sheet.
    pub fn grid(&self) -> (usize, usize) {
        match self.imposition {
            1 | 3 => (2, 1),
            2 => (2, 2),
            4 | 5 => (self.cols.clamp(1, 12) as usize, self.rows.clamp(1, 12) as usize),
            _ => (1, 1),
        }
    }
}

/// The pages to print, by the range and the odd/even choice (0-based).
pub fn chosen_pages(st: &PrintState, tab: &DocTab) -> Vec<usize> {
    let n = tab.doc.pages.len();
    let mut v: Vec<usize> = match st.range {
        1 => vec![tab.page.min(n.saturating_sub(1))],
        2 => {
            let mut out = vec![];
            for part in st.pages.split(',') {
                let part = part.trim();
                if let Some((a, b)) = part.split_once('-') {
                    if let (Ok(a), Ok(b)) = (a.trim().parse::<usize>(), b.trim().parse::<usize>()) {
                        for p in a.min(b)..=a.max(b) {
                            if p >= 1 && p <= n {
                                out.push(p - 1);
                            }
                        }
                    }
                } else if let Ok(p) = part.parse::<usize>() {
                    if p >= 1 && p <= n {
                        out.push(p - 1);
                    }
                }
            }
            out
        }
        3 => tab.sel_page().map(|p| vec![p]).unwrap_or_default(),
        _ => (0..n).collect(),
    };
    v.retain(|p| match st.parity {
        1 => p % 2 == 0,
        2 => p % 2 == 1,
        _ => true,
    });
    v
}

/// Saddle-stitched order, signature by signature: each sheet side holds two pages; returns the
/// pages in slot order and, for each sheet side, its sheet's place from the outside of its
/// signature (for creep).
fn booklet_order(pages: &[usize], sheets_per_signature: u32) -> (Vec<Option<usize>>, Vec<usize>) {
    let group = if sheets_per_signature == 0 { pages.len().max(1) } else { sheets_per_signature as usize * 4 };
    let mut order = vec![];
    let mut place = vec![];
    for chunk in pages.chunks(group.max(1)) {
        let mut p: Vec<Option<usize>> = chunk.iter().map(|x| Some(*x)).collect();
        while p.len() % 4 != 0 {
            p.push(None);
        }
        let n = p.len();
        for i in 0..n / 4 {
            order.extend([p[n - 1 - 2 * i], p[2 * i], p[2 * i + 1], p[n - 2 - 2 * i]]);
            place.extend([i, i]);
        }
    }
    (order, place)
}

/// Cut-and-stack order: cut the printed stack into piles and lay one pile on the next, and the
/// pages come out in order.
fn cut_and_stack(pages: &[usize], per: usize) -> Vec<Option<usize>> {
    let sheets = pages.len().div_ceil(per.max(1)).max(1);
    let mut out = vec![None; sheets * per];
    for (i, p) in pages.iter().enumerate() {
        out[(i % sheets) * per + i / sheets] = Some(*p);
    }
    out
}

/// A page turned `q` quarter turns clockwise, in its own units: the turned page's top-left at 0.
fn turn(q: u8, w: f64, h: f64) -> Affine {
    match q % 4 {
        1 => Affine::new([0.0, 1.0, -1.0, 0.0, h, 0.0]),
        2 => Affine::new([-1.0, 0.0, 0.0, -1.0, w, h]),
        3 => Affine::new([0.0, -1.0, 1.0, 0.0, 0.0, w]),
        _ => Affine::IDENTITY,
    }
}

/// Where every page goes on every sheet (TraceDraw's imposition): the pages of a sheet make one
/// block centred on the paper, each column as wide and each row as tall as the biggest (turned)
/// page in it on any sheet, so every sheet is cut alike; the gutters are between the trims, and
/// the bleed goes all round the block and into the gutters only as far as half of each.
pub fn plan(tab: &DocTab, st: &PrintState) -> Plan {
    let pages = chosen_pages(st, tab);
    let bleed = st.bleed.max(0.0) * MM;
    let marks = st.crop_marks || st.reg_marks || st.color_bars || st.densitometer || st.file_info || st.page_numbers || st.plate_info || (st.imposition == 3 && st.fold_marks);
    let margin = if marks { 36.0f64.max(bleed + (st.crop_off + st.crop_len) * MM + 26.0) } else { 0.0 };
    if pages.is_empty() || tab.doc.pages.is_empty() {
        return Plan { pw: 595.28, ph: 841.89, margin, s: 1.0, bleed, sheets: vec![] };
    }
    let first = &tab.doc.pages[pages[0]];
    let (cols, rows) = st.grid();
    let per = cols * rows;
    let (gap_x, gap_y) = if per > 1 { (st.gap_x.max(0.0) * MM, st.gap_y.max(0.0) * MM) } else { (0.0, 0.0) };
    let booklet = st.imposition == 3;
    let (order, place): (Vec<Option<usize>>, Vec<usize>) = match st.imposition {
        3 => booklet_order(&pages, st.signature),
        5 => (pages.iter().flat_map(|p| std::iter::repeat_n(Some(*p), per)).collect(), vec![]),
        4 if st.order == 2 => (cut_and_stack(&pages, per), vec![]),
        _ => (pages.iter().map(|x| Some(*x)).collect(), vec![]),
    };
    // Each slot's page and turn, with what the person chose in the advanced view.
    let groups = order.len().div_ceil(per).max(1);
    let n = tab.doc.pages.len();
    let slots: Vec<Vec<(Option<usize>, u8)>> = (0..groups)
        .map(|ci| {
            (0..per)
                .map(|si| {
                    let auto = order.get(ci * per + si).copied().flatten();
                    let page = st.cell_page.get(&(ci, si)).copied().unwrap_or(auto).filter(|p| *p < n);
                    (page, st.rot_of(ci, si))
                })
                .collect()
        })
        .collect();
    let pos = |si: usize| if st.imposition == 4 && st.order == 1 { (si / rows, si % rows) } else { (si % cols, si / cols) };
    let size_of = |page: Option<usize>, rot: u8| {
        let p = page.map(|i| &tab.doc.pages[i]).unwrap_or(first);
        if rot % 2 == 1 {
            (p.h, p.w)
        } else {
            (p.w, p.h)
        }
    };
    let mut col_w = vec![0.0f64; cols];
    let mut row_h = vec![0.0f64; rows];
    for group in &slots {
        for (si, (page, rot)) in group.iter().enumerate() {
            let (w, h) = size_of(*page, *rot);
            let (cx, cy) = pos(si);
            col_w[cx] = col_w[cx].max(w);
            row_h[cy] = row_h[cy].max(h);
        }
    }
    let (sum_w, sum_h): (f64, f64) = (col_w.iter().sum(), row_h.iter().sum());
    let (gaps_w, gaps_h) = (gap_x * (cols as f64 - 1.0), gap_y * (rows as f64 - 1.0));
    let s0 = if st.position == 2 { st.scale / 100.0 } else { 1.0 };
    let need_w = s0 * (sum_w + 2.0 * bleed) + gaps_w + 2.0 * margin;
    let need_h = s0 * (sum_h + 2.0 * bleed) + gaps_h + 2.0 * margin;
    let (mut pw, mut ph) = if st.paper == 0 { (need_w, need_h) } else { (PAPERS[st.paper].1, PAPERS[st.paper].2) };
    let landscape = match st.orientation {
        1 => false,
        2 => true,
        _ => need_w > need_h,
    };
    if landscape != (pw > ph) {
        std::mem::swap(&mut pw, &mut ph);
    }
    let fit = ((pw - 2.0 * margin - gaps_w) / (sum_w + 2.0 * bleed)).min((ph - 2.0 * margin - gaps_h) / (sum_h + 2.0 * bleed)).max(0.01);
    let s = match st.position {
        1 => fit,
        2 => st.scale / 100.0,
        _ => {
            if per > 1 {
                fit.min(1.0)
            } else {
                st.scale / 100.0
            }
        }
    };
    let tiled = st.tile && per == 1 && st.paper != 0;
    let block_w = s * (sum_w + 2.0 * bleed) + gaps_w;
    let block_h = s * (sum_h + 2.0 * bleed) + gaps_h;
    let (bx, by) = if (st.position == 2 && st.anchor == 1) || tiled { (margin, margin) } else { ((pw - block_w) / 2.0, (ph - block_h) / 2.0) };
    // The prepress shift moves everything the sheet carries.
    let (bx, by) = (bx + st.offset_x * MM, by + st.offset_y * MM);
    let mut xs = vec![];
    let mut x = bx + s * bleed;
    for w in &col_w {
        xs.push(x);
        x += s * w + gap_x;
    }
    let mut ys = vec![];
    let mut y = by + s * bleed;
    for h in &row_h {
        ys.push(y);
        y += s * h + gap_y;
    }
    let mut sheets = vec![];
    for (ci, group) in slots.iter().enumerate() {
        // Tiling: a page bigger than the paper is split over several sheets.
        let tiles: Vec<(f64, f64)> = if tiled {
            let (w, h) = size_of(group[0].0, group[0].1);
            let (aw, ah) = (pw - 2.0 * margin, ph - 2.0 * margin);
            let ov = st.overlap * MM;
            let step = |a: f64| ((a - ov) / s.max(1e-6)).max(10.0);
            let mut t = vec![];
            let mut ty = 0.0;
            while ty < h {
                let mut tx = 0.0;
                while tx < w {
                    t.push((tx, ty));
                    tx += step(aw);
                }
                ty += step(ah);
            }
            t
        } else {
            vec![(0.0, 0.0)]
        };
        for (tx, ty) in tiles {
            let mut cells = vec![];
            for (si, &(page, rot)) in group.iter().enumerate() {
                let (cx, cy) = pos(si);
                let cell = kurbo::Rect::new(xs[cx], ys[cy], xs[cx] + s * col_w[cx], ys[cy] + s * row_h[cy]);
                let (w, h) = size_of(page, rot);
                let mut trim = kurbo::Rect::from_center_size(cell.center(), (w * s, h * s));
                if tiled {
                    let o = kurbo::Point::new(bx + s * bleed - tx * s, by + s * bleed - ty * s);
                    trim = kurbo::Rect::from_origin_size(o, (w * s, h * s));
                }
                // Booklet creep: inner sheets move their pages towards the spine.
                if booklet {
                    let shift = st.creep.max(0.0) * MM * place.get(ci).copied().unwrap_or(0) as f64;
                    trim = trim + kurbo::Vec2::new(if cx == 0 { shift } else { -shift }, 0.0);
                }
                // The bleed: all of it towards the outside, half the gutter between two pages.
                let room = kurbo::Rect::new(
                    if cx > 0 { cell.x0 - gap_x / 2.0 } else { f64::MIN },
                    if cy > 0 { cell.y0 - gap_y / 2.0 } else { f64::MIN },
                    if cx + 1 < cols { cell.x1 + gap_x / 2.0 } else { f64::MAX },
                    if cy + 1 < rows { cell.y1 + gap_y / 2.0 } else { f64::MAX },
                );
                let show = trim.inflate(s * bleed, s * bleed).intersect(room);
                cells.push(Cell { slot: si, page, rot, cell, trim, show });
            }
            sheets.push(SheetPlan { cells, group: ci });
        }
    }
    Plan { pw, ph, margin, s, bleed, sheets }
}

/// One sheet ready to print: its size in points, its picture, its name and the sheet of the
/// plan it comes from (separations make several of each).
pub struct Sheet {
    pub w: f64,
    pub h: f64,
    pub pm: Pixmap,
    pub name: String,
    pub plan: usize,
}

/// The sheets to print: their size in points and the picture of each, at `dpi`.
pub fn compose(app_fonts: &crate::text::FontDb, tab: &DocTab, st: &PrintState, dpi: f64) -> Vec<(f64, f64, Pixmap, String)> {
    compose_upto(app_fonts, tab, st, dpi, None)
}

/// The sheets up to sheet `upto` (all of them with None, or when the last sheet prints first):
/// the wide preview draws one sheet large without making the ones after it.
pub fn compose_upto(app_fonts: &crate::text::FontDb, tab: &DocTab, st: &PrintState, dpi: f64, upto: Option<usize>) -> Vec<(f64, f64, Pixmap, String)> {
    compose_sheets(app_fonts, tab, st, dpi, upto).into_iter().map(|s| (s.w, s.h, s.pm, s.name)).collect()
}

/// The cut lines' marks of a sheet: each page's own, left out where one would fall on another
/// page (its trim or bleed) and drawn once where two pages share a cut, so with no gutter the
/// pages meet and share their marks.
pub fn crop_segments(cells: &[Cell], off: f64, len: f64) -> Vec<(kurbo::Point, kurbo::Point)> {
    const EPS: f64 = 0.01;
    // Whether an upright or level mark runs along a stretch of `r` (a point of contact is fine).
    let runs_into = |a: kurbo::Point, b: kurbo::Point, r: kurbo::Rect| {
        if (a.y - b.y).abs() < EPS {
            let (x0, x1) = (a.x.min(b.x), a.x.max(b.x));
            a.y >= r.y0 - EPS && a.y <= r.y1 + EPS && x1.min(r.x1) - x0.max(r.x0) > EPS
        } else {
            let (y0, y1) = (a.y.min(b.y), a.y.max(b.y));
            a.x >= r.x0 - EPS && a.x <= r.x1 + EPS && y1.min(r.y1) - y0.max(r.y0) > EPS
        }
    };
    let same = |p: &(kurbo::Point, kurbo::Point), q: &(kurbo::Point, kurbo::Point)| p.0.distance(q.0) < 0.05 && p.1.distance(q.1) < 0.05;
    let mut out: Vec<(kurbo::Point, kurbo::Point)> = vec![];
    for (i, c) in cells.iter().enumerate() {
        let t = c.trim;
        for (x, y, sx, sy) in [(t.x0, t.y0, -1.0, -1.0), (t.x1, t.y0, 1.0, -1.0), (t.x0, t.y1, -1.0, 1.0), (t.x1, t.y1, 1.0, 1.0)] {
            for seg in [(kurbo::Point::new(x + sx * off, y), kurbo::Point::new(x + sx * (off + len), y)), (kurbo::Point::new(x, y + sy * off), kurbo::Point::new(x, y + sy * (off + len)))] {
                if cells.iter().enumerate().any(|(j, o)| j != i && runs_into(seg.0, seg.1, o.show.union(o.trim))) {
                    continue;
                }
                if !out.iter().any(|q| same(q, &seg)) {
                    out.push(seg);
                }
            }
        }
    }
    out
}

/// The block a sheet's pages make (their trims together).
fn block_of(cells: &[Cell]) -> Option<kurbo::Rect> {
    cells.iter().map(|c| c.trim).reduce(|a, b| a.union(b))
}

/// The sheets, each with the sheet of the plan it comes from.
pub fn compose_sheets(app_fonts: &crate::text::FontDb, tab: &DocTab, st: &PrintState, dpi: f64, upto: Option<usize>) -> Vec<Sheet> {
    let upto = if st.reverse { None } else { upto };
    let done = |n: usize| upto.is_some_and(|u| n > u);
    let plan = plan(tab, st);
    let (pw, ph, margin, s) = (plan.pw, plan.ph, plan.margin, plan.s);
    let k = dpi / 72.0;
    let booklet = st.imposition == 3;
    let bleed_s = plan.bleed * s;
    let mut sheets: Vec<Sheet> = vec![];
    let ctx = crate::render::Ctx { doc: &tab.doc, fonts: app_fonts, layouts: &tab.layouts, outline: false, draft: false, page_number: std::cell::Cell::new(None), grid: None, stitches: false };
    let proof = crate::colormgmt::view_for(&tab.doc, 0.0);
    for (pi_plan, sp) in plan.sheets.iter().enumerate() {
        if done(sheets.len()) {
            break;
        }
        let (w, h) = ((pw * k).round().max(1.0) as u32, (ph * k).round().max(1.0) as u32);
        // The sheet's pages drawn as one plate sees them (none: as they are).
        let render_sheet = |plate: Option<crate::spot::Plate>| -> Option<Pixmap> {
            crate::spot::with_plate(plate, || {
                let mut sheet = Pixmap::new(w, h)?;
                sheet.fill(tiny_skia::Color::WHITE);
                for c in &sp.cells {
                    let Some(pi) = c.page else { continue };
                    let page = &tab.doc.pages[pi];
                    // The page with its bleed, turned and placed on the sheet, as far as it shows.
                    let (ix, iy) = ((c.show.x0 * k).round(), (c.show.y0 * k).round());
                    let (iw, ih) = (((c.show.x1 * k).round() - ix).max(1.0) as u32, ((c.show.y1 * k).round() - iy).max(1.0) as u32);
                    if let Some(mut img) = Pixmap::new(iw, ih) {
                        if let Some(bg) = page.bg {
                            // The bleed carries the page's colour too.
                            img.fill(crate::render::skia_color(bg));
                        }
                        let xf = Affine::translate((-ix, -iy)) * Affine::scale(k) * Affine::translate(c.trim.origin().to_vec2()) * Affine::scale(s) * turn(c.rot, page.w, page.h);
                        ctx.page_number.set(Some(tab.doc.page_number(pi)));
                        crate::render::render_page(&ctx, page, &mut img, xf, false);
                        // Composite and grey prints show the colours as the canvas does (the
                        // document's profile simulated); separations take the document's own
                        // colours apart.
                        if st.color <= 1 {
                            crate::colormgmt::proof_pixmap(&proof, &mut img);
                        }
                        sheet.draw_pixmap(ix as i32, iy as i32, img.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
                    }
                }
                Some(sheet)
            })
        };
        // With spot plates, the process plates leave the spot inks out.
        let spot_colors: Vec<Rgba> = st.spots.iter().map(|s| s.color).collect();
        let process = if st.color == 3 && !spot_colors.is_empty() { Some(crate::spot::Plate::Process(spot_colors)) } else { None };
        let Some(mut sheet) = render_sheet(process) else { continue };
        let block = block_of(&sp.cells);
        // Colour bars and the densitometer scale, once for the whole sheet, are printed in ink,
        // so they go on before the colours are separated.
        if let Some(b) = block {
            draw_ink_marks(&mut sheet, st, b, bleed_s, k);
        }
        if st.tile && st.tile_marks {
            let r = kurbo::Rect::new(margin, margin, pw - margin, ph - margin);
            stroke_rect(&mut sheet, r, k, 0.5, [140, 140, 140]);
        }
        let numbers: Vec<String> = sp.cells.iter().filter_map(|c| c.page).map(|p| tab.doc.page_number(p).to_string()).collect();
        let label = numbers.join(", ");
        let info = if numbers.len() == 1 { format!("{} — página {label}", tab.title()) } else { format!("{} — hoja {} · páginas {label}", tab.title(), sp.group + 1) };
        let cuts = if st.crop_marks { crop_segments(&sp.cells, bleed_s + st.crop_off.max(0.0) * MM, st.crop_len.max(1.0) * MM) } else { vec![] };
        // Crop, fold and registration marks and the slug text print on every plate.
        let registration = |pm: &mut Pixmap, plate: Option<usize>| {
            let wt = st.crop_w.clamp(0.05, 2.0);
            for (a, b) in &cuts {
                line(pm, (a.x, a.y), (b.x, b.y), k, wt);
            }
            if let Some(b) = block {
                draw_sheet_marks(pm, app_fonts, st, b, bleed_s, k, &info, &label);
            }
            if booklet && st.fold_marks {
                let x = match (sp.cells.first(), sp.cells.get(1)) {
                    (Some(a), Some(b)) => (a.cell.x1 + b.cell.x0) / 2.0,
                    _ => pw / 2.0 + st.offset_x * MM,
                };
                for (y0, y1) in [(4.0, margin - 8.0), (ph - margin + 8.0, ph - 4.0)] {
                    let mut y = y0;
                    while y < y1 {
                        line(pm, (x, y), (x, (y + 4.0).min(y1)), k, st.crop_w.max(0.1));
                        y += 7.0;
                    }
                }
            }
            if st.plate_info && margin > 0.0 {
                // The plate's ink (process 0..4, then the spot inks) and its screen.
                let ink = match plate {
                    Some(i) if i < 4 => INKS[i].0.to_string(),
                    Some(i) => st.spots.get(i - 4).map(|s| s.name.clone()).unwrap_or_default(),
                    None => (if st.color == 1 { "Escala de grises" } else { "Compuesto" }).to_string(),
                };
                let screen = if st.halftone {
                    let (lpi, ang, dot) = st.ink_screen(plate.unwrap_or(3));
                    format!(" · {lpi:.0} lpp · {}{}", DOTS[dot as usize % DOTS.len()], plate.map(|_| format!(" · {ang:.1}°")).unwrap_or_default())
                } else {
                    String::new()
                };
                label_text(pm, app_fonts, &format!("{} · {ink}{screen}", tab.title()), margin, ph - margin / 3.0, 6.5, k);
            }
        };
        if st.color >= 2 {
            for (plate, (name, rgb)) in INKS.iter().enumerate() {
                if !st.plates[plate] {
                    continue;
                }
                let mut sep = sheet.clone();
                separate(&mut sep, plate);
                if st.skip_empty && is_blank(&sep) {
                    continue;
                }
                if st.halftone {
                    let (lpi, ang, dot) = st.ink_screen(plate);
                    screen(&mut sep, dpi, lpi, ang, dot);
                }
                registration(&mut sep, Some(plate));
                if st.ink_in_color {
                    tint(&mut sep, *rgb);
                }
                finish(&mut sep, st);
                sheets.push(Sheet { w: pw, h: ph, pm: sep, name: format!("Página {label} · {name}"), plan: pi_plan });
            }
            // Each spot ink on a plate of its own, with its own screen.
            if st.color == 3 {
                for (si, spot) in st.spots.iter().enumerate() {
                    if !spot.print {
                        continue;
                    }
                    let Some(mut sep) = render_sheet(Some(crate::spot::Plate::Spot(spot.color))) else { continue };
                    grayscale(&mut sep);
                    if st.skip_empty && is_blank(&sep) {
                        continue;
                    }
                    if st.halftone {
                        screen(&mut sep, dpi, spot.lpi, spot.angle, spot.dot);
                    }
                    registration(&mut sep, Some(4 + si));
                    if st.ink_in_color {
                        tint(&mut sep, spot.rgb());
                    }
                    finish(&mut sep, st);
                    sheets.push(Sheet { w: pw, h: ph, pm: sep, name: format!("Página {label} · {}", spot.name), plan: pi_plan });
                }
            }
        } else {
            if st.color == 1 {
                grayscale(&mut sheet);
                if st.halftone {
                    let (lpi, ang, dot) = st.ink_screen(3);
                    screen(&mut sheet, dpi, lpi, ang, dot);
                }
            } else if st.halftone {
                screened_composite(&mut sheet, dpi, st);
            }
            registration(&mut sheet, None);
            finish(&mut sheet, st);
            sheets.push(Sheet { w: pw, h: ph, pm: sheet, name: format!("Página {label}"), plan: pi_plan });
        }
    }
    if st.reverse {
        sheets.reverse();
    }
    sheets
}

/// Whether a sheet (`sheet_w` points wide) carries ink within `band` points of its edges: what
/// a printer with that unprintable margin would leave out.
pub fn ink_in_margin(pm: &Pixmap, sheet_w: f64, band: f64) -> bool {
    let k = pm.width() as f64 / sheet_w.max(1.0);
    let b = (band * k).round() as u32;
    if b == 0 {
        return false;
    }
    let (w, h) = (pm.width(), pm.height());
    let px = pm.pixels();
    let inked = |x: u32, y: u32| {
        let p = px[(y * w + x) as usize];
        p.alpha() > 0 && (p.red() as u32 + p.green() as u32 + p.blue() as u32) < 3 * 245
    };
    for y in 0..h {
        if y < b || y + b >= h {
            if (0..w).any(|x| inked(x, y)) {
                return true;
            }
        } else if (0..b.min(w)).any(|x| inked(x, y) || inked(w - 1 - x, y)) {
            return true;
        }
    }
    false
}

fn grayscale(pm: &mut Pixmap) {
    for p in pm.pixels_mut() {
        let l = (0.299 * p.red() as f32 + 0.587 * p.green() as f32 + 0.114 * p.blue() as f32) as u8;
        *p = PremultipliedColorU8::from_rgba(l, l, l, 255).unwrap();
    }
}

/// A CMYK plate as ink on white (dark where the ink goes).
fn separate(pm: &mut Pixmap, plate: usize) {
    for p in pm.pixels_mut() {
        let (r, g, b) = (p.red() as f32 / 255.0, p.green() as f32 / 255.0, p.blue() as f32 / 255.0);
        let k = 1.0 - r.max(g).max(b);
        let ink = if plate == 3 {
            k
        } else {
            let c = [1.0 - r, 1.0 - g, 1.0 - b][plate];
            if k >= 0.999 {
                0.0
            } else {
                (c - k) / (1.0 - k)
            }
        };
        let v = ((1.0 - ink.clamp(0.0, 1.0)) * 255.0) as u8;
        *p = PremultipliedColorU8::from_rgba(v, v, v, 255).unwrap();
    }
}

/// No ink at all on this plate.
fn is_blank(pm: &Pixmap) -> bool {
    pm.pixels().iter().all(|p| p.red() > 250)
}

/// A plate shown in its ink's colour.
fn tint(pm: &mut Pixmap, rgb: [u8; 3]) {
    for p in pm.pixels_mut() {
        let ink = 1.0 - p.red() as f32 / 255.0;
        let ch = |c: u8| (255.0 - ink * (255.0 - c as f32)).round() as u8;
        *p = PremultipliedColorU8::from_rgba(ch(rgb[0]), ch(rgb[1]), ch(rgb[2]), 255).unwrap();
    }
}

/// Turns a plate (grey: ink coverage) into halftone dots: `lpi` lines per inch at `angle`, with
/// the dot shape `dot` (round dots that become round holes past 50 %, elliptical, square,
/// diamond or line). On a sheet of `dpi` dots per inch a screen cell needs at least six of them,
/// so finer screens are simulated at dpi / 6.
pub fn screen(pm: &mut Pixmap, dpi: f64, lpi: f64, angle: f64, dot: u8) {
    use std::f64::consts::PI;
    let lpi = lpi.min(dpi / 6.0).max(1.0);
    let cell = dpi / lpi;
    let (s, c) = angle.to_radians().sin_cos();
    let w = pm.width() as usize;
    for (i, p) in pm.pixels_mut().iter_mut().enumerate() {
        let ink = 1.0 - p.red() as f64 / 255.0;
        let on = if ink <= 0.002 {
            false
        } else if ink >= 0.998 {
            true
        } else {
            let (x, y) = ((i % w) as f64 + 0.5, (i / w) as f64 + 0.5);
            let (u, v) = ((x * c + y * s) / cell, (-x * s + y * c) / cell);
            let (fu, fv) = (u - u.floor() - 0.5, v - v.floor() - 0.5);
            match dot {
                1 => {
                    let (a, b) = (fu, fv / 0.72);
                    PI * 0.72 * (a * a + b * b) < ink
                }
                2 => (2.0 * fu.abs().max(fv.abs())).powi(2) < ink,
                3 => 2.0 * (fu.abs() + fv.abs()).powi(2) < ink,
                4 => 2.0 * fv.abs() < ink,
                _ => {
                    if ink <= 0.5 {
                        PI * (fu * fu + fv * fv) < ink
                    } else {
                        let (cu, cv) = (0.5 - fu.abs(), 0.5 - fv.abs());
                        PI * (cu * cu + cv * cv) >= 1.0 - ink
                    }
                }
            }
        };
        let v = if on { 0 } else { 255 };
        *p = PremultipliedColorU8::from_rgba(v, v, v, 255).unwrap();
    }
}

/// A colour sheet as the four screened inks would print it.
fn screened_composite(pm: &mut Pixmap, dpi: f64, st: &PrintState) {
    let mut plates = vec![];
    for plate in 0..4 {
        let mut sep = pm.clone();
        separate(&mut sep, plate);
        let (lpi, ang, dot) = st.ink_screen(plate);
        screen(&mut sep, dpi, lpi, ang, dot);
        plates.push(sep);
    }
    let (c, m, y, k) = (plates[0].pixels(), plates[1].pixels(), plates[2].pixels(), plates[3].pixels());
    let out: Vec<PremultipliedColorU8> = (0..c.len())
        .map(|i| {
            let ink = |p: &PremultipliedColorU8| p.red() < 128;
            if ink(&k[i]) {
                PremultipliedColorU8::from_rgba(INKS[3].1[0], INKS[3].1[1], INKS[3].1[2], 255).unwrap()
            } else {
                let ch = |on: bool| if on { 0u8 } else { 255u8 };
                PremultipliedColorU8::from_rgba(ch(ink(&c[i])), ch(ink(&m[i])), ch(ink(&y[i])), 255).unwrap()
            }
        })
        .collect();
    pm.pixels_mut().copy_from_slice(&out);
}

/// Paper or film: negative and mirrored (emulsion down).
fn finish(pm: &mut Pixmap, st: &PrintState) {
    if st.invert {
        for p in pm.pixels_mut() {
            *p = PremultipliedColorU8::from_rgba(255 - p.red(), 255 - p.green(), 255 - p.blue(), 255).unwrap();
        }
    }
    if st.mirror {
        let w = pm.width() as usize;
        for row in pm.pixels_mut().chunks_mut(w) {
            row.reverse();
        }
    }
}

fn stroke_rect(pm: &mut Pixmap, r: kurbo::Rect, k: f64, w: f64, c: [u8; 3]) {
    let mut paint = tiny_skia::Paint { anti_alias: true, ..Default::default() };
    paint.set_color_rgba8(c[0], c[1], c[2], 255);
    if let Some(rr) = tiny_skia::Rect::from_ltrb((r.x0 * k) as f32, (r.y0 * k) as f32, (r.x1 * k) as f32, (r.y1 * k) as f32) {
        let path = tiny_skia::PathBuilder::from_rect(rr);
        pm.stroke_path(&path, &paint, &tiny_skia::Stroke { width: (w * k) as f32, ..Default::default() }, Transform::identity(), None);
    }
}

fn line(pm: &mut Pixmap, a: (f64, f64), b: (f64, f64), k: f64, w: f64) {
    let mut pb = tiny_skia::PathBuilder::new();
    pb.move_to((a.0 * k) as f32, (a.1 * k) as f32);
    pb.line_to((b.0 * k) as f32, (b.1 * k) as f32);
    if let Some(p) = pb.finish() {
        let mut paint = tiny_skia::Paint { anti_alias: true, ..Default::default() };
        paint.set_color_rgba8(0, 0, 0, 255);
        pm.stroke_path(&p, &paint, &tiny_skia::Stroke { width: (w * k).max(0.5) as f32, ..Default::default() }, Transform::identity(), None);
    }
}

fn label_text(pm: &mut Pixmap, fonts: &crate::text::FontDb, text: &str, x: f64, y: f64, size: f64, k: f64) {
    let Some(font) = fonts.face("Helvetica", "Regular").or_else(|| fonts.face("Avenir Next", "Regular")) else { return };
    let mut paint = tiny_skia::Paint { anti_alias: true, ..Default::default() };
    paint.set_color_rgba8(0, 0, 0, 255);
    let mut cx = x;
    for g in font.shape(text).iter() {
        if let Some(gp) = font.glyph_path(g.gid) {
            let a = Affine::scale(k) * Affine::translate((cx + g.dx * size, y)) * Affine::scale(size);
            pm.fill_path(&gp, &paint, FillRule::Winding, crate::render::skia_xf(a), None);
        }
        cx += g.adv * size;
    }
}

/// Where the sheet's own marks go: beyond the crop marks (`off` to `off + len` from the trim),
/// so a registration target never sits on the cut marks of a gutter.
fn mark_band(st: &PrintState, bleed: f64) -> f64 {
    bleed + st.crop_off.max(0.0) * MM + st.crop_len.max(1.0) * MM + 4.0
}

/// Colour bars (above the block, on the left) and the densitometer scale (on the right, in the
/// upper half), once for the whole sheet around the block its pages make (printed in ink).
fn draw_ink_marks(pm: &mut Pixmap, st: &PrintState, trim: kurbo::Rect, bleed: f64, k: f64) {
    let band = mark_band(st, bleed);
    let fill = |pm: &mut Pixmap, r: kurbo::Rect, c: [u8; 3]| {
        let mut paint = tiny_skia::Paint::default();
        paint.set_color_rgba8(c[0], c[1], c[2], 255);
        if let Some(rr) = tiny_skia::Rect::from_ltrb((r.x0 * k) as f32, (r.y0 * k) as f32, (r.x1 * k) as f32, (r.y1 * k) as f32) {
            pm.fill_rect(rr, &paint, Transform::identity(), None);
        }
    };
    if st.color_bars {
        // Up to the registration target in the middle, never past it.
        let colors: [[u8; 3]; 7] = [[0, 174, 239], [236, 0, 140], [255, 242, 0], [0, 0, 0], [237, 28, 36], [0, 166, 81], [46, 49, 146]];
        let step = ((trim.width() / 2.0 - 20.0) / 7.0).clamp(3.0, 12.0);
        let y = trim.y0 - band - 8.0;
        for (i, c) in colors.iter().enumerate() {
            let x = trim.x0 + i as f64 * step;
            fill(pm, kurbo::Rect::new(x, y, x + step - 1.0, y + 8.0), *c);
        }
    }
    if st.densitometer {
        let x = trim.x1 + band;
        let step = ((trim.height() / 2.0 - 20.0) / 10.0).clamp(3.0, 10.0);
        for i in 0..10 {
            let v = (255.0 * (1.0 - i as f64 / 9.0)) as u8;
            let y = trim.y0 + i as f64 * step;
            fill(pm, kurbo::Rect::new(x, y, x + 8.0, y + step - 0.5), [v, v, v]);
        }
    }
}

/// Registration marks (in the middle of each side), file information and page numbers, once
/// for the whole sheet around the block its pages make (`trim`, points on the sheet), as
/// TraceDraw does; they print on every plate.
fn draw_sheet_marks(pm: &mut Pixmap, fonts: &crate::text::FontDb, st: &PrintState, trim: kurbo::Rect, bleed: f64, k: f64, info: &str, pages: &str) {
    let band = mark_band(st, bleed);
    let w = st.crop_w.clamp(0.05, 2.0);
    if st.reg_marks {
        let c = trim.center();
        let d = band + 8.0;
        for (x, y) in [(c.x, trim.y0 - d), (c.x, trim.y1 + d), (trim.x0 - d, c.y), (trim.x1 + d, c.y)] {
            let mut pb = tiny_skia::PathBuilder::new();
            pb.push_circle((x * k) as f32, (y * k) as f32, (5.0 * k) as f32);
            if let Some(p) = pb.finish() {
                let mut paint = tiny_skia::Paint { anti_alias: true, ..Default::default() };
                paint.set_color_rgba8(0, 0, 0, 255);
                pm.stroke_path(&p, &paint, &tiny_skia::Stroke { width: (w * k).max(0.5) as f32, ..Default::default() }, Transform::identity(), None);
            }
            line(pm, (x - 8.0, y), (x + 8.0, y), k, w);
            line(pm, (x, y - 8.0), (x, y + 8.0), k, w);
        }
    }
    let text_y = trim.y1 + band + 6.0;
    if st.file_info {
        label_text(pm, fonts, info, trim.x0, text_y, 6.0, k);
    }
    if st.page_numbers && !pages.is_empty() {
        let text = if pages.contains(',') { format!("Págs. {pages}") } else { pages.to_string() };
        let width = text_width(fonts, &text, 7.0);
        label_text(pm, fonts, &text, trim.x1 - width, text_y, 7.0, k);
    }
}

/// How wide `text` is at `size` points in the marks' font.
fn text_width(fonts: &crate::text::FontDb, text: &str, size: f64) -> f64 {
    let Some(font) = fonts.face("Helvetica", "Regular").or_else(|| fonts.face("Avenir Next", "Regular")) else { return 0.0 };
    font.shape(text).iter().map(|g| g.adv * size).sum()
}

/// What may print differently from what the person expects (the Issues tab).
pub fn issues(tab: &DocTab, st: &PrintState) -> Vec<String> {
    let mut v = vec![];
    if chosen_pages(st, tab).is_empty() {
        v.push("No hay páginas que imprimir con el intervalo elegido.".into());
    }
    if st.paper != 0 && st.position == 0 && !st.tile && st.imposition == 0 {
        let (pw, ph) = (PAPERS[st.paper].1, PAPERS[st.paper].2);
        let p = &tab.doc.pages[tab.page.min(tab.doc.pages.len() - 1)];
        if (p.w > pw.max(ph) || p.h > pw.max(ph)) && st.scale >= 100.0 {
            v.push("La página es más grande que el papel: elige «Ajustar a la página» o «Imprimir en mosaico».".into());
        }
    }
    let mut low = 0;
    tab.doc.all_nodes(&mut |n| {
        if let Kind::Pixel(p) = &n.kind {
            let ppi = 72.0 / p.xf.a().determinant().abs().sqrt().max(1e-9);
            if ppi < 150.0 && tab.doc.kind != DocKind::Pixel {
                low += 1;
            }
        }
    });
    if low > 0 {
        v.push(format!("{low} imagen(es) tienen menos de 150 ppp efectivos y pueden verse pixeladas."));
    }
    if st.color >= 2 && tab.doc.color_mode != ColorMode::Cmyk {
        v.push("Se imprimen separaciones de un documento RGB: los colores se convierten a CMYK al imprimir.".into());
    }
    if st.color >= 2 && !st.plates.iter().any(|p| *p) && !(st.color == 3 && st.spots.iter().any(|s| s.print)) {
        v.push("No hay ninguna plancha elegida: no se imprimirá nada.".into());
    }
    if st.color == 3 && st.spots.is_empty() {
        v.push("El documento no tiene tintas planas: crea una en Muestras ▸ «+ Tinta plana» y aplícala a los objetos.".into());
    }
    if st.color == 2 && !st.spots.is_empty() {
        v.push("Con «Proceso» las tintas planas se imprimen convertidas a CMYK; elige «Tintas planas» para darles su propia plancha.".into());
    }
    let finest = (0..4 + st.spots.len()).map(|i| st.ink_screen(i).0).fold(0.0, f64::max);
    if st.halftone && finest > st.dpi / 6.0 {
        v.push(format!("A {:.0} ppp la trama se simula con {:.0} lpp: para {:.0} lpp sube la resolución o deja que la impresora haga la trama.", st.dpi, st.dpi / 6.0, finest));
    }
    if st.imposition == 3 && st.creep > 0.0 && st.signature == 1 {
        v.push("Con firmas de una hoja el deslizamiento no cambia nada.".into());
    }
    if st.bleed > 0.0 && tab.doc.bleed <= 0.0 {
        v.push("Se pide sangrado pero el documento no tiene sangrado definido.".into());
    }
    if st.printers.len() <= 1 && st.printer + 1 == st.printers.len() {
        v.push("No se encontró ninguna impresora: se imprimirá en un archivo PDF.".into());
    }
    v
}

pub fn open_with_system(path: &std::path::Path) {
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open").arg(path).status();
    #[cfg(target_os = "windows")]
    let _ = std::process::Command::new("cmd").args(["/C", "start", ""]).arg(path).status();
    #[cfg(target_os = "linux")]
    let _ = std::process::Command::new("xdg-open").arg(path).status();
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    let _ = path;
}
