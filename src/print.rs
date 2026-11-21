//! Printing, laid out as CorelDRAW's Print window: General (destination, print range, copies,
//! collate), Color (colour, greyscale or CMYK separations, resolution), Layout (image position
//! and size, tiling, imposition, bleed limit), Prepress (paper/film: invert and mirror; crop and
//! registration marks, calibration bars, densitometer scales, file information, page numbers)
//! and Issues, with a preview of each sheet. The sheets become a PDF that goes to the chosen
//! printer (lpr) or is saved to a file.

use crate::app::{App, DocTab};
use crate::model::*;
use eframe::egui::{self, Color32, RichText, Vec2};
use kurbo::Affine;
use tiny_skia::{FillRule, Pixmap, PixmapPaint, Transform};

const MM: f64 = 72.0 / 25.4;
pub const PAPERS: [(&str, f64, f64); 7] = [("Tamaño de la página", 0.0, 0.0), ("A4", 595.28, 841.89), ("A3", 841.89, 1190.55), ("A5", 419.53, 595.28), ("Carta", 612.0, 792.0), ("Oficio", 612.0, 1008.0), ("Tabloide", 792.0, 1224.0)];
pub const TO_FILE: &str = "Imprimir en archivo (PDF)";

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
    /// 0 color, 1 escala de grises, 2 separaciones CMYK.
    pub color: u8,
    pub dpi: f64,
    /// 0 como en el documento, 1 ajustar a la página, 2 cambiar la posición.
    pub position: u8,
    pub anchor: u8,
    pub scale: f64,
    pub tile: bool,
    pub overlap: f64,
    pub tile_marks: bool,
    /// 0 una por hoja, 1 dos por hoja, 2 cuatro por hoja, 3 folleto.
    pub imposition: u8,
    pub bleed: f64,
    pub invert: bool,
    pub mirror: bool,
    pub crop_marks: bool,
    pub reg_marks: bool,
    pub color_bars: bool,
    pub densitometer: bool,
    pub file_info: bool,
    pub page_numbers: bool,
    pub sheet: usize,
    pub preview: Option<(egui::TextureHandle, usize, u64)>,
    pub rev: u64,
    pub message: String,
}

fn printers() -> (Vec<String>, usize) {
    let mut list = vec![];
    let mut default = 0;
    if cfg!(any(target_os = "macos", target_os = "linux")) {
        if let Ok(o) = std::process::Command::new("lpstat").arg("-a").output() {
            for line in String::from_utf8_lossy(&o.stdout).lines() {
                if let Some(name) = line.split_whitespace().next() {
                    list.push(name.to_string());
                }
            }
        }
        if let Ok(o) = std::process::Command::new("lpstat").arg("-d").output() {
            let s = String::from_utf8_lossy(&o.stdout).to_string();
            if let Some(name) = s.split(':').nth(1).map(|x| x.trim().to_string()) {
                default = list.iter().position(|p| *p == name).unwrap_or(0);
            }
        }
    }
    list.push(TO_FILE.to_string());
    (list, default)
}

impl PrintState {
    /// Everything that changes the sheets (the preview is made again when it changes).
    pub fn key(&self) -> String {
        format!(
            "{:?}{:?}",
            (self.paper, self.orientation, self.range, &self.pages, self.parity, self.color, self.position, self.anchor, self.scale, self.tile),
            (self.overlap, self.imposition, self.bleed, self.invert, self.mirror, self.crop_marks, self.reg_marks, self.color_bars, self.densitometer, self.file_info, self.page_numbers)
        )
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
            color: 0,
            dpi: 300.0,
            position: 0,
            anchor: 0,
            scale: 100.0,
            tile: false,
            overlap: 6.0,
            tile_marks: true,
            imposition: 0,
            bleed: (tab.doc.bleed / MM).max(0.0),
            invert: false,
            mirror: false,
            crop_marks: tab.doc.kind == DocKind::Layout,
            reg_marks: false,
            color_bars: false,
            densitometer: false,
            file_info: false,
            page_numbers: false,
            sheet: 0,
            preview: None,
            rev: 1,
            message: String::new(),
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

/// The sheets to print: their size in points and the picture of each, at `dpi`.
pub fn compose(app_fonts: &crate::text::FontDb, tab: &DocTab, st: &PrintState, dpi: f64) -> Vec<(f64, f64, Pixmap, String)> {
    let pages = chosen_pages(st, tab);
    if pages.is_empty() {
        return vec![];
    }
    let k = dpi / 72.0;
    let bleed = st.bleed.max(0.0) * MM;
    let marks = st.crop_marks || st.reg_marks || st.color_bars || st.densitometer || st.file_info || st.page_numbers;
    let margin = if marks { 36.0 } else { 0.0 };
    let first = &tab.doc.pages[pages[0]];
    // Slots per sheet and the order pages take on them (folleto: saddle-stitched order).
    let per = match st.imposition {
        1 | 3 => 2,
        2 => 4,
        _ => 1,
    };
    let order: Vec<Option<usize>> = if st.imposition == 3 {
        let mut p: Vec<Option<usize>> = pages.iter().map(|x| Some(*x)).collect();
        while p.len() % 4 != 0 {
            p.push(None);
        }
        let n = p.len();
        let mut o = vec![];
        for i in 0..n / 4 {
            o.extend([p[n - 1 - 2 * i], p[2 * i], p[2 * i + 1], p[n - 2 - 2 * i]]);
        }
        o
    } else {
        pages.iter().map(|x| Some(*x)).collect()
    };
    let (cols, rows) = match per {
        2 => (2, 1),
        4 => (2, 2),
        _ => (1, 1),
    };
    let need_w = (first.w + 2.0 * bleed) * cols as f64 + 2.0 * margin;
    let need_h = (first.h + 2.0 * bleed) * rows as f64 + 2.0 * margin;
    let (mut pw, mut ph) = if st.paper == 0 { (need_w, need_h) } else { (PAPERS[st.paper].1, PAPERS[st.paper].2) };
    let landscape = match st.orientation {
        1 => false,
        2 => true,
        _ => need_w > need_h,
    };
    if landscape != (pw > ph) {
        std::mem::swap(&mut pw, &mut ph);
    }
    let mut sheets = vec![];
    let ctx = crate::render::Ctx { doc: &tab.doc, fonts: app_fonts, layouts: &tab.layouts, outline: false, draft: false, page_number: std::cell::Cell::new(None) };
    for chunk in order.chunks(per) {
        // Tiling: a page bigger than the paper is split over several sheets.
        let tiles: Vec<(f64, f64)> = if st.tile && per == 1 && st.paper != 0 {
            let p = chunk[0].map(|i| &tab.doc.pages[i]).unwrap_or(first);
            let (aw, ah) = (pw - 2.0 * margin, ph - 2.0 * margin);
            let ov = st.overlap * MM;
            let mut t = vec![];
            let mut y = 0.0;
            while y < p.h {
                let mut x = 0.0;
                while x < p.w {
                    t.push((x, y));
                    x += (aw - ov).max(10.0);
                }
                y += (ah - ov).max(10.0);
            }
            t
        } else {
            vec![(0.0, 0.0)]
        };
        for (tx, ty) in tiles {
            let (w, h) = ((pw * k).round().max(1.0) as u32, (ph * k).round().max(1.0) as u32);
            let Some(mut sheet) = Pixmap::new(w, h) else { continue };
            sheet.fill(tiny_skia::Color::WHITE);
            let slot_w = (pw - 2.0 * margin) / cols as f64;
            let slot_h = (ph - 2.0 * margin) / rows as f64;
            for (si, pi) in chunk.iter().enumerate() {
                let Some(pi) = *pi else { continue };
                let page = &tab.doc.pages[pi];
                let (bw, bh) = (page.w + 2.0 * bleed, page.h + 2.0 * bleed);
                let s = match st.position {
                    1 => (slot_w / bw).min(slot_h / bh),
                    2 => st.scale / 100.0,
                    _ => {
                        if per > 1 {
                            (slot_w / bw).min(slot_h / bh).min(1.0)
                        } else {
                            st.scale / 100.0
                        }
                    }
                };
                let (cx, cy) = (si % cols, si / cols);
                let (sx, sy) = (margin + slot_w * cx as f64, margin + slot_h * cy as f64);
                let (ox, oy) = if st.position == 2 && st.anchor == 1 { (sx, sy) } else { (sx + (slot_w - bw * s) / 2.0, sy + (slot_h - bh * s) / 2.0) };
                let (ox, oy) = if tx > 0.0 || ty > 0.0 || st.tile { (margin - tx * s, margin - ty * s) } else { (ox, oy) };
                // The page with its bleed, then placed on the sheet.
                let (iw, ih) = (((bw * s * k).ceil() as u32).max(1), ((bh * s * k).ceil() as u32).max(1));
                if let Some(mut img) = Pixmap::new(iw, ih) {
                    ctx.page_number.set(Some(tab.doc.page_number(pi)));
                    crate::render::render_page(&ctx, page, &mut img, Affine::scale(s * k) * Affine::translate((bleed, bleed)), false);
                    sheet.draw_pixmap((ox * k).round() as i32, (oy * k).round() as i32, img.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
                }
                let trim = kurbo::Rect::new(ox + bleed * s, oy + bleed * s, ox + (bleed + page.w) * s, oy + (bleed + page.h) * s);
                draw_marks(&mut sheet, app_fonts, st, trim, bleed * s, k, &format!("{} — página {}", tab.title(), tab.doc.page_number(pi)), pi);
            }
            if st.tile && st.tile_marks && tiles_marks_needed(st) {
                let r = kurbo::Rect::new(margin, margin, pw - margin, ph - margin);
                stroke_rect(&mut sheet, r, k, 0.5, [140, 140, 140]);
            }
            let label = chunk.iter().flatten().map(|p| (p + 1).to_string()).collect::<Vec<_>>().join(", ");
            if st.color == 2 {
                for (plate, name) in ["Cian", "Magenta", "Amarillo", "Negro"].iter().enumerate() {
                    let mut sep = sheet.clone();
                    separate(&mut sep, plate);
                    finish(&mut sep, st);
                    sheets.push((pw, ph, sep, format!("Página {label} · {name}")));
                }
            } else {
                if st.color == 1 {
                    for p in sheet.pixels_mut() {
                        let l = (0.299 * p.red() as f32 + 0.587 * p.green() as f32 + 0.114 * p.blue() as f32) as u8;
                        *p = tiny_skia::PremultipliedColorU8::from_rgba(l, l, l, 255).unwrap();
                    }
                }
                finish(&mut sheet, st);
                sheets.push((pw, ph, sheet, format!("Página {label}")));
            }
        }
    }
    sheets
}

fn tiles_marks_needed(st: &PrintState) -> bool {
    st.tile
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
        *p = tiny_skia::PremultipliedColorU8::from_rgba(v, v, v, 255).unwrap();
    }
}

/// Paper or film: negative and mirrored.
fn finish(pm: &mut Pixmap, st: &PrintState) {
    if st.invert {
        for p in pm.pixels_mut() {
            *p = tiny_skia::PremultipliedColorU8::from_rgba(255 - p.red(), 255 - p.green(), 255 - p.blue(), 255).unwrap();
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
        pm.stroke_path(&p, &paint, &tiny_skia::Stroke { width: (w * k) as f32, ..Default::default() }, Transform::identity(), None);
    }
}

fn label(pm: &mut Pixmap, fonts: &crate::text::FontDb, text: &str, x: f64, y: f64, size: f64, k: f64) {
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

/// Crop and registration marks, colour bars, densitometer scale, file information and page
/// number around the trimmed page `trim` (points on the sheet).
fn draw_marks(pm: &mut Pixmap, fonts: &crate::text::FontDb, st: &PrintState, trim: kurbo::Rect, bleed: f64, k: f64, info: &str, page: usize) {
    let off = bleed + 6.0;
    let len = 18.0;
    if st.crop_marks {
        for (x, y, sx, sy) in [(trim.x0, trim.y0, -1.0, -1.0), (trim.x1, trim.y0, 1.0, -1.0), (trim.x0, trim.y1, -1.0, 1.0), (trim.x1, trim.y1, 1.0, 1.0)] {
            line(pm, (x + sx * off, y), (x + sx * (off + len), y), k, 0.3);
            line(pm, (x, y + sy * off), (x, y + sy * (off + len)), k, 0.3);
        }
    }
    if st.reg_marks {
        let c = trim.center();
        for (x, y) in [(c.x, trim.y0 - off - 12.0), (c.x, trim.y1 + off + 12.0), (trim.x0 - off - 12.0, c.y), (trim.x1 + off + 12.0, c.y)] {
            let mut pb = tiny_skia::PathBuilder::new();
            pb.push_circle((x * k) as f32, (y * k) as f32, (5.0 * k) as f32);
            if let Some(p) = pb.finish() {
                let mut paint = tiny_skia::Paint { anti_alias: true, ..Default::default() };
                paint.set_color_rgba8(0, 0, 0, 255);
                pm.stroke_path(&p, &paint, &tiny_skia::Stroke { width: (0.3 * k) as f32, ..Default::default() }, Transform::identity(), None);
            }
            line(pm, (x - 8.0, y), (x + 8.0, y), k, 0.3);
            line(pm, (x, y - 8.0), (x, y + 8.0), k, 0.3);
        }
    }
    let fill = |pm: &mut Pixmap, r: kurbo::Rect, c: [u8; 3]| {
        let mut paint = tiny_skia::Paint::default();
        paint.set_color_rgba8(c[0], c[1], c[2], 255);
        if let Some(rr) = tiny_skia::Rect::from_ltrb((r.x0 * k) as f32, (r.y0 * k) as f32, (r.x1 * k) as f32, (r.y1 * k) as f32) {
            pm.fill_rect(rr, &paint, Transform::identity(), None);
        }
    };
    if st.color_bars {
        let y = trim.y1 + off + 4.0;
        let colors: [[u8; 3]; 7] = [[0, 174, 239], [236, 0, 140], [255, 242, 0], [0, 0, 0], [237, 28, 36], [0, 166, 81], [46, 49, 146]];
        for (i, c) in colors.iter().enumerate() {
            let x = trim.x0 + i as f64 * 12.0;
            fill(pm, kurbo::Rect::new(x, y, x + 11.0, y + 8.0), *c);
        }
    }
    if st.densitometer {
        let x = trim.x1 + off + 4.0;
        for i in 0..10 {
            let v = (255.0 * (1.0 - i as f64 / 9.0)) as u8;
            let y = trim.y0 + i as f64 * 10.0;
            fill(pm, kurbo::Rect::new(x, y, x + 8.0, y + 9.5), [v, v, v]);
        }
    }
    if st.file_info {
        label(pm, fonts, info, trim.x0, trim.y1 + off + 26.0, 6.0, k);
    }
    if st.page_numbers {
        label(pm, fonts, &format!("{}", page + 1), trim.x1 - 8.0, trim.y1 + off + 26.0, 7.0, k);
    }
}

/// What may print differently from what the person expects (CorelDRAW's Issues tab).
pub fn issues(tab: &DocTab, st: &PrintState) -> Vec<String> {
    let mut v = vec![];
    if chosen_pages(st, tab).is_empty() {
        v.push("No hay páginas que imprimir con el intervalo elegido.".into());
    }
    if st.paper != 0 && st.position == 0 && !st.tile {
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
    if st.color == 2 && tab.doc.color_mode != ColorMode::Cmyk {
        v.push("Se imprimen separaciones de un documento RGB: los colores se convierten a CMYK al imprimir.".into());
    }
    if st.bleed > 0.0 && tab.doc.bleed <= 0.0 {
        v.push("Se pide sangrado pero el documento no tiene sangrado definido.".into());
    }
    if st.printers.len() <= 1 && st.printer + 1 == st.printers.len() {
        v.push("No se encontró ninguna impresora: se imprimirá en un archivo PDF.".into());
    }
    v
}

impl App {
    /// The Print window; true when it should close.
    pub fn print_window(&mut self, ctx: &egui::Context, st: &mut PrintState) -> bool {
        let pal = self.pal;
        let mut close = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        let mut go = false;
        let mut preview_app = false;
        let Some(tab_i) = (!self.docs.is_empty()).then_some(self.active) else { return true };
        let before = st.key();
        // The window always fits in PressCraft's window: narrower and shorter when it has to be,
        // with the options scrolling inside.
        let screen = ctx.content_rect();
        let width = (screen.width() - 64.0).clamp(560.0, 860.0);
        let left_w = (width - 360.0).clamp(300.0, 470.0);
        let preview_w = (width - left_w - 30.0).clamp(220.0, 340.0);
        let body_h = (screen.height() - 190.0).clamp(240.0, 440.0);
        egui::Modal::new(egui::Id::new("presscraft-print")).frame(egui::Frame::popup(&ctx.global_style()).inner_margin(egui::Margin::same(18)).corner_radius(14)).show(ctx, |ui| {
            ui.set_width(width);
            ui.label(RichText::new("Imprimir").font(crate::theme::semibold(16.0)).color(pal.ink));
            ui.add_space(6.0);
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(left_w);
                    let mut t = st.tab;
                    crate::theme::segmented(ui, &pal, &mut t, &[(0, "General"), (1, "Color"), (2, "Diseño"), (3, "Preimpresión"), (4, "Problemas")], left_w);
                    st.tab = t;
                    ui.add_space(8.0);
                    egui::ScrollArea::vertical().id_salt("print-options").max_height(body_h - 34.0).auto_shrink([false, true]).show(ui, |ui| {
                    egui::Grid::new("print-grid").num_columns(2).spacing([12.0, 7.0]).show(ui, |ui| match st.tab {
                        0 => {
                            ui.label("Destino");
                            crate::theme::combo("print-dest").width(280.0).selected_text(st.printers.get(st.printer).cloned().unwrap_or_default()).show_ui(ui, |ui| {
                                for (i, p) in st.printers.iter().enumerate() {
                                    ui.selectable_value(&mut st.printer, i, p);
                                }
                            });
                            ui.end_row();
                            ui.label("Papel");
                            crate::theme::combo("print-paper").width(200.0).selected_text(PAPERS[st.paper].0).show_ui(ui, |ui| {
                                for (i, p) in PAPERS.iter().enumerate() {
                                    ui.selectable_value(&mut st.paper, i, p.0);
                                }
                            });
                            ui.end_row();
                            ui.label("Orientación");
                            crate::theme::segmented(ui, &pal, &mut st.orientation, &[(0, "Automática"), (1, "Vertical"), (2, "Horizontal")], 280.0);
                            ui.end_row();
                            ui.label("Intervalo de impresión");
                            ui.vertical(|ui| {
                                ui.radio_value(&mut st.range, 0, "Documento actual");
                                ui.radio_value(&mut st.range, 1, "Página actual");
                                ui.horizontal(|ui| {
                                    ui.radio_value(&mut st.range, 2, "Páginas:");
                                    ui.add_enabled(st.range == 2, egui::TextEdit::singleline(&mut st.pages).desired_width(120.0));
                                });
                                ui.radio_value(&mut st.range, 3, "Selección");
                                crate::theme::segmented(ui, &pal, &mut st.parity, &[(0, "Todas"), (1, "Impares"), (2, "Pares")], 220.0);
                            });
                            ui.end_row();
                            ui.label("Número de copias");
                            ui.horizontal(|ui| {
                                ui.add(egui::DragValue::new(&mut st.copies).range(1..=999));
                                ui.checkbox(&mut st.collate, "Intercalar");
                            });
                            ui.end_row();
                        }
                        1 => {
                            ui.label("Salida de colores como");
                            ui.vertical(|ui| {
                                ui.radio_value(&mut st.color, 0, "Color (compuesto)");
                                ui.radio_value(&mut st.color, 1, "Escala de grises");
                                ui.radio_value(&mut st.color, 2, "Separaciones (cian, magenta, amarillo y negro)");
                            });
                            ui.end_row();
                            ui.label("Resolución");
                            ui.horizontal(|ui| {
                                for v in [150.0, 300.0, 600.0] {
                                    if ui.selectable_label(st.dpi == v, format!("{v:.0} ppp")).clicked() {
                                        st.dpi = v;
                                    }
                                }
                            });
                            ui.end_row();
                            ui.label("Conversiones de color");
                            ui.label(RichText::new("Las realiza PressCraft al preparar las hojas.").color(pal.muted));
                            ui.end_row();
                        }
                        2 => {
                            ui.label("Posición y tamaño");
                            ui.vertical(|ui| {
                                ui.radio_value(&mut st.position, 0, "Como en el documento");
                                ui.radio_value(&mut st.position, 1, "Ajustar a la página");
                                ui.radio_value(&mut st.position, 2, "Cambiar la posición de las imágenes a:");
                                ui.add_enabled_ui(st.position == 2, |ui| {
                                    ui.horizontal(|ui| {
                                        crate::theme::segmented(ui, &pal, &mut st.anchor, &[(0, "Centro"), (1, "Arriba a la izquierda")], 220.0);
                                    });
                                });
                            });
                            ui.end_row();
                            ui.label("Escala");
                            ui.add_enabled(st.position != 1, egui::DragValue::new(&mut st.scale).range(5.0..=800.0).suffix(" %"));
                            ui.end_row();
                            ui.label("Mosaico");
                            ui.vertical(|ui| {
                                ui.checkbox(&mut st.tile, "Imprimir páginas en mosaico");
                                ui.add_enabled_ui(st.tile, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.label("Superposición");
                                        ui.add(egui::DragValue::new(&mut st.overlap).range(0.0..=100.0).suffix(" mm"));
                                    });
                                    ui.checkbox(&mut st.tile_marks, "Marcas de mosaico");
                                });
                            });
                            ui.end_row();
                            ui.label("Diseño de imposición");
                            crate::theme::combo("print-imp").width(200.0).selected_text(["Como en el documento", "2 por hoja", "4 por hoja", "Folleto"][st.imposition as usize]).show_ui(ui, |ui| {
                                for (i, n) in ["Como en el documento", "2 por hoja", "4 por hoja", "Folleto"].iter().enumerate() {
                                    ui.selectable_value(&mut st.imposition, i as u8, *n);
                                }
                            });
                            ui.end_row();
                            ui.label("Límite de sangrado");
                            ui.add(egui::DragValue::new(&mut st.bleed).range(0.0..=30.0).suffix(" mm"));
                            ui.end_row();
                        }
                        3 => {
                            ui.label("Configuración de papel/película");
                            ui.vertical(|ui| {
                                ui.checkbox(&mut st.invert, "Invertir");
                                ui.checkbox(&mut st.mirror, "Reflejar");
                            });
                            ui.end_row();
                            ui.label("Marcas");
                            ui.vertical(|ui| {
                                ui.checkbox(&mut st.crop_marks, "Imprimir marcas de corte");
                                ui.checkbox(&mut st.reg_marks, "Imprimir marcas de registro");
                                ui.checkbox(&mut st.color_bars, "Barras de calibración");
                                ui.checkbox(&mut st.densitometer, "Escalas de densitómetro");
                            });
                            ui.end_row();
                            ui.label("Información");
                            ui.vertical(|ui| {
                                ui.checkbox(&mut st.file_info, "Información de archivo");
                                ui.checkbox(&mut st.page_numbers, "Imprimir números de página");
                            });
                            ui.end_row();
                        }
                        _ => {
                            let list = issues(&self.docs[tab_i], st);
                            ui.label("Problemas");
                            ui.vertical(|ui| {
                                if list.is_empty() {
                                    ui.label(RichText::new("Ningún problema: todo está listo para imprimir.").color(pal.ok));
                                }
                                for i in list {
                                    ui.label(RichText::new(format!("• {i}")).color(pal.warn));
                                }
                            });
                            ui.end_row();
                        }
                    });
                    });
                });
                // A divider as tall as the options (a separator here would take the whole
                // screen's height and push the window off it).
                let (line, _) = ui.allocate_exact_size(Vec2::new(9.0, body_h), egui::Sense::hover());
                ui.painter().line_segment([egui::pos2(line.center().x, line.top()), egui::pos2(line.center().x, line.bottom())], egui::Stroke::new(1.0, pal.line));
                // The preview of the sheets.
                ui.vertical(|ui| {
                    ui.set_width(preview_w);
                    let tab = &self.docs[tab_i];
                    let stale = st.preview.as_ref().map(|p| p.2 != st.rev || p.1 != st.sheet).unwrap_or(true);
                    let sheets_n;
                    if stale {
                        let sheets = compose(&self.fonts, tab, st, 40.0);
                        sheets_n = sheets.len();
                        st.sheet = st.sheet.min(sheets_n.saturating_sub(1));
                        if let Some((_, _, pm, name)) = sheets.get(st.sheet) {
                            let img = egui::ColorImage::from_rgba_premultiplied([pm.width() as usize, pm.height() as usize], pm.data());
                            let tex = ui.ctx().load_texture("print-preview", img, egui::TextureOptions::LINEAR);
                            st.preview = Some((tex, st.sheet, st.rev));
                            st.message = format!("{name} · hoja {} de {}", st.sheet + 1, sheets_n);
                        } else {
                            st.preview = None;
                            st.message = "No hay nada que imprimir.".into();
                        }
                        ui.data_mut(|d| d.insert_temp(egui::Id::new("print-sheets"), sheets_n));
                    } else {
                        sheets_n = ui.data(|d| d.get_temp::<usize>(egui::Id::new("print-sheets"))).unwrap_or(1);
                    }
                    let (area, _) = ui.allocate_exact_size(Vec2::new(preview_w, body_h - 30.0), egui::Sense::hover());
                    ui.painter().rect_filled(area, 8.0, pal.pasteboard);
                    if let Some((tex, _, _)) = &st.preview {
                        let s = tex.size_vec2();
                        let k = ((area.width() - 24.0) / s.x).min((area.height() - 24.0) / s.y);
                        let r = egui::Rect::from_center_size(area.center(), s * k);
                        ui.painter().add(egui::epaint::Shadow { offset: [0, 2], blur: 10, spread: 0, color: Color32::from_black_alpha(80) }.as_shape(r, 0));
                        ui.painter().image(tex.id(), r, egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)), Color32::WHITE);
                    }
                    ui.horizontal(|ui| {
                        if ui.add_enabled(st.sheet > 0, egui::Button::new("◀")).clicked() {
                            st.sheet -= 1;
                        }
                        if ui.add_enabled(st.sheet + 1 < sheets_n, egui::Button::new("▶")).clicked() {
                            st.sheet += 1;
                        }
                        ui.label(RichText::new(&st.message).size(11.5).color(pal.muted));
                    });
                });
            });
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if ui.button("Vista previa de impresión").on_hover_text("Abre las hojas como PDF en el visor del sistema").clicked() {
                    preview_app = true;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if crate::dialogs_ui::primary(ui, &pal, "Imprimir") {
                        go = true;
                    }
                    if crate::dialogs_ui::secondary(ui, "Cancelar") {
                        close = true;
                    }
                });
            });
        });
        let after = st.key();
        if after != before {
            st.rev += 1;
        }
        let now = ctx.input(|i| i.time);
        if go || preview_app {
            let tab = &self.docs[tab_i];
            let sheets = compose(&self.fonts, tab, st, st.dpi);
            let mut imgs = vec![];
            for (w, h, pm, _) in &sheets {
                if let Ok(j) = crate::export::jpeg(pm, 92) {
                    imgs.push((*w, *h, pm.width(), pm.height(), j));
                }
            }
            if imgs.is_empty() {
                self.notify("No hay nada que imprimir.", now);
                return false;
            }
            let bytes = crate::export::pdf(&tab.title(), &imgs, None);
            let to_file = st.printers.get(st.printer).map(|p| p == TO_FILE).unwrap_or(true);
            if go && to_file {
                if let Some(path) = crate::fileio::pick_save(&format!("{} — impresión", tab.title()), "pdf") {
                    match std::fs::write(&path, &bytes) {
                        Ok(()) => self.notify(format!("Impresión guardada: {}", path.display()), now),
                        Err(e) => self.notify(format!("No se pudo guardar: {e}"), now),
                    }
                    return true;
                }
                return false;
            }
            let tmp = std::env::temp_dir().join(format!("PressCraft-impresion-{}.pdf", std::process::id()));
            if let Err(e) = std::fs::write(&tmp, &bytes) {
                self.notify(format!("No se pudo preparar la impresión: {e}"), now);
                return false;
            }
            if preview_app {
                open_with_system(&tmp);
                return false;
            }
            let printer = st.printers[st.printer].clone();
            match send_to_printer(&tmp, &printer, st.copies, st.collate) {
                Ok(()) => self.notify(format!("Enviado a {printer}: {} hoja(s) × {} copia(s).", sheets.len(), st.copies), now),
                Err(e) => self.notify(format!("No se pudo imprimir: {e}"), now),
            }
            return true;
        }
        close
    }
}

/// Sends a PDF to a printer through the system's print service (CUPS on macOS and Linux; the
/// system viewer elsewhere).
pub fn send_to_printer(path: &std::path::Path, printer: &str, copies: u32, collate: bool) -> Result<(), String> {
    if cfg!(any(target_os = "macos", target_os = "linux")) {
        let mut c = std::process::Command::new("lpr");
        c.arg("-P").arg(printer).arg("-#").arg(copies.max(1).to_string());
        if collate {
            c.arg("-o").arg("collate=true");
        }
        let out = c.arg(path).output().map_err(|e| e.to_string())?;
        if out.status.success() {
            Ok(())
        } else {
            Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
        }
    } else {
        open_with_system(path);
        Ok(())
    }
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
