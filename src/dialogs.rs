//! The windows PressCraft opens over the workspace (sheets, Apple style): their state and the
//! editors for adjustment and filter settings. How each one looks and what it does is in
//! `dialogs_ui.rs` and `dialogs_ui2.rs`; the start window (new document) is in `start.rs`.

use crate::app::{DocTab, Persona};
use crate::filters::Filter;
use crate::menus::{ExportKind, FilterKind};
use crate::model::*;
use eframe::egui::{self, RichText, Vec2};

/// The start window's state: its section (new, recent, samples) and the document to create.
pub struct NewDocState {
    pub title: String,
    pub kind: DocKind,
    /// 0 Nuevo, 1 Recientes, 2 Muestras.
    pub section: u8,
    /// The chosen format's name (empty: a custom size).
    pub preset: String,
    pub category: usize,
    pub w: f64,
    pub h: f64,
    pub unit: Unit,
    /// The units of strokes and text (`unit` is the general one).
    pub units: crate::model::DocUnits,
    /// Form: a text frame on every Lienzo, linked, that adds Lienzos while its text overflows.
    pub auto_frame: Option<crate::autoframe::AutoFrame>,
    pub dpi: f64,
    pub pages: usize,
    pub facing: bool,
    pub margins: f64,
    pub columns: u32,
    pub gutter: f64,
    pub bleed: f64,
    pub color: ColorMode,
    /// The CMYK printing condition (a colour profile installed on the computer).
    pub profile: Option<String>,
    pub transparent: bool,
}

#[derive(Clone)]
pub struct ExportState {
    pub kind: ExportKind,
    pub dpi: f64,
    pub all_pages: bool,
    pub quality: u8,
    pub transparent: bool,
    pub page: usize,
    /// PDF: also carry the editable document, so PressCraft can open it again.
    pub keep_editing: bool,
    /// Each picture format's own options (the export window shows the chosen format's).
    pub img: crate::imgformats::ImgOptions,
    /// The vector formats' options (EPS, PS, CDR, CMX, WMF, EMF, DXF, PLT).
    pub vec: crate::vecexport::VecOptions,
}

impl ExportState {
    pub fn new(tab: &DocTab) -> ExportState {
        let kind = match tab.doc.kind {
            DocKind::Layout => ExportKind::Pdf,
            DocKind::Pixel => ExportKind::Jpeg,
            DocKind::Vector => ExportKind::Png,
        };
        ExportState { kind, dpi: if tab.doc.kind == DocKind::Pixel { tab.doc.dpi } else { 300.0 }, all_pages: true, quality: 90, transparent: false, page: tab.page, keep_editing: false, img: Default::default(), vec: Default::default() }
    }
}

pub enum Dialog {
    NewDocument(NewDocState),
    About,
    Settings,
    Help,
    Shortcuts,
    ConfirmClose(usize),
    ConfirmCloseAll,
    ConfirmQuit,
    Export(ExportState),
    /// `scale`: the content scales with the page; otherwise it stays at `anchor` (column, row).
    DocSetup { unit: Unit, units: crate::model::DocUnits, dpi: f64, w: f64, h: f64, facing: bool, bleed: f64, color: ColorMode, profile: Option<String>, scale: bool, anchor: (u8, u8), mgmt: ColorSettings },
    ImageSize { w: f64, h: f64, dpi: f64, keep: bool, resample: bool, w0: f64, h0: f64 },
    CanvasSize { w: f64, h: f64, anchor: (u8, u8) },
    StepRepeat { count: u32, dx: f64, dy: f64 },
    /// `grep`: the text to find is a pattern (InDesign's GREP; $1… in the change).
    FindReplace { find: String, replace: String, case: bool, grep: bool, found: Option<(u64, usize, usize)> },
    InsertPages { count: usize },
    GoToPage { page: usize },
    Margins { m: [f64; 4], columns: u32, gutter: f64, all: bool },
    CreateGuides { rows: u32, cols: u32, gutter: f64, margins: bool },
    Numbering { start: u32 },
    TextFrame { columns: u32, gutter: f64, inset: f64, valign: VAlign, opts: FrameOpts },
    Transform { dx: f64, dy: f64, scale: f64, angle: f64 },
    SelModify { kind: u8, amount: f32 },
    Adjust { layer: u64, adj: Adj, orig: Raster },
    /// Printing, as CorelDRAW lays it out.
    Print(Box<crate::print::PrintState>),
    Filter { layer: u64, filter: Filter, orig: Raster, preview: bool },
    /// The arrowhead editor (src/arrowedit.rs).
    Arrowhead(Box<crate::arrowedit::ArrowEdit>),
    /// The corner editor (src/corneredit.rs).
    Corner(Box<crate::corneredit::CornerEdit>),
    /// «Crear tabla» (src/tablemode.rs): General, Opciones and Estilos.
    CreateTable(crate::tablemode::TableDraft),
    /// «Guardar como»: the kind of PDF (PDF/X-4 first) before where to save it.
    SavePdf { kind: crate::model::PdfKind },
    /// Texto ▸ Revisión's windows (src/review.rs).
    Review(Box<crate::review::ReviewDialog>),
    /// Text windows (src/textdialogs.rs): styles' options, notes, baseline grid, contents,
    /// fonts and importing text.
    Text(Box<crate::textdialogs::TextDialog>),
}

impl Dialog {
    /// The start window for a mode, with that mode's first format chosen.
    pub fn new_document(p: Persona) -> Dialog {
        let mut st = NewDocState {
            title: "Sin título".into(),
            kind: p.doc_kind(),
            section: 0,
            preset: String::new(),
            category: 0,
            w: 595.0,
            h: 842.0,
            unit: Unit::Mm,
            units: Default::default(),
            auto_frame: None,
            dpi: 300.0,
            pages: 1,
            facing: false,
            margins: 0.0,
            columns: 1,
            gutter: 0.0,
            bleed: 0.0,
            color: ColorMode::Cmyk,
            profile: None,
            transparent: false,
        };
        crate::start::apply_mode(&mut st, p);
        Dialog::NewDocument(st)
    }
    pub fn doc_setup(t: &DocTab) -> Dialog {
        let p = t.pages().get(t.page);
        Dialog::DocSetup {
            unit: t.doc.unit,
            units: t.doc.units,
            dpi: t.doc.dpi,
            w: p.map(|p| p.w).unwrap_or(595.0),
            h: p.map(|p| p.h).unwrap_or(842.0),
            facing: t.doc.facing,
            bleed: t.doc.bleed,
            color: t.doc.color_mode,
            profile: t.doc.profile.clone().or_else(|| crate::icc::default_for(t.doc.color_mode)),
            scale: false,
            anchor: (1, 1),
            mgmt: {
                // The working spaces start from the document's own profile where it is one.
                let mut m = t.doc.color_mgmt.clone();
                let own = t.doc.profile.clone().or_else(|| crate::icc::default_for(t.doc.color_mode));
                match t.doc.color_mode {
                    ColorMode::Rgb => m.rgb = m.rgb.or(own),
                    ColorMode::Cmyk => m.cmyk = m.cmyk.or(own),
                    ColorMode::Gray => m.gray = m.gray.or(own),
                    _ => {}
                }
                m.rgb = m.rgb.or_else(|| crate::icc::default_for(ColorMode::Rgb));
                m.cmyk = m.cmyk.or_else(|| crate::icc::default_for(ColorMode::Cmyk));
                m.gray = m.gray.or_else(|| crate::icc::default_for(ColorMode::Gray));
                m
            },
        }
    }
    pub fn image_size(t: &DocTab) -> Dialog {
        let p = t.pages().get(t.page);
        let (w, h) = p.map(|p| (p.w * t.doc.dpi / 72.0, p.h * t.doc.dpi / 72.0)).unwrap_or((1000.0, 1000.0));
        Dialog::ImageSize { w: w.round(), h: h.round(), dpi: t.doc.dpi, keep: true, resample: true, w0: w.round(), h0: h.round() }
    }
    pub fn canvas_size(t: &DocTab) -> Dialog {
        let p = t.pages().get(t.page);
        Dialog::CanvasSize { w: p.map(|p| p.w).unwrap_or(595.0), h: p.map(|p| p.h).unwrap_or(842.0), anchor: (1, 1) }
    }
    pub fn title(&self) -> String {
        match self {
            Dialog::NewDocument(_) => "Nuevo documento".into(),
            Dialog::Settings => "Ajustes de PressCraft".into(),
            Dialog::Help => "Ayuda de PressCraft".into(),
            Dialog::Shortcuts => "Atajos de teclado".into(),
            Dialog::Export(_) => "Exportar".into(),
            Dialog::DocSetup { .. } => "Configuración del documento".into(),
            Dialog::ImageSize { .. } => "Tamaño de imagen".into(),
            Dialog::CanvasSize { .. } => "Tamaño del Lienzo".into(),
            Dialog::StepRepeat { .. } => "Duplicar con parámetros".into(),
            Dialog::FindReplace { .. } => "Buscar y reemplazar".into(),
            Dialog::InsertPages { .. } => "Insertar Lienzos".into(),
            Dialog::GoToPage { .. } => "Ir a Lienzo".into(),
            Dialog::Margins { .. } => "Márgenes y columnas".into(),
            Dialog::CreateGuides { .. } => "Crear guías".into(),
            Dialog::Numbering { .. } => "Numeración de Lienzos".into(),
            Dialog::TextFrame { .. } => "Opciones de marco de texto".into(),
            Dialog::Transform { .. } => "Transformar".into(),
            Dialog::SelModify { kind, .. } => ["Desvanecer selección", "Expandir selección", "Contraer selección"][*kind as usize % 3].into(),
            Dialog::Adjust { adj, .. } => adj.name().into(),
            Dialog::Filter { filter, .. } => filter.name().into(),
            Dialog::Arrowhead(_) => "Editar punta de flecha".into(),
            Dialog::Corner(_) => "Editor de esquinas".into(),
            Dialog::CreateTable(_) => "Crear tabla".into(),
            Dialog::SavePdf { .. } => "Guardar como".into(),
            Dialog::Review(r) => r.title(),
            Dialog::Text(t) => t.title(),
            _ => String::new(),
        }
    }
}

pub fn default_filter(k: FilterKind) -> Filter {
    match k {
        FilterKind::Gaussian => Filter::GaussianBlur(6.0),
        FilterKind::BoxBlur => Filter::BoxBlur(4.0),
        FilterKind::Motion => Filter::MotionBlur { angle: 0.0, distance: 20.0 },
        FilterKind::Radial => Filter::RadialBlur(30.0),
        FilterKind::Sharpen => Filter::Sharpen(60.0),
        FilterKind::Unsharp => Filter::UnsharpMask { amount: 80.0, radius: 2.0 },
        FilterKind::HighPass => Filter::HighPass(6.0),
        FilterKind::Noise => Filter::AddNoise { amount: 10.0, mono: true },
        FilterKind::Median => Filter::Median(1),
        FilterKind::Mosaic => Filter::Mosaic(12),
        FilterKind::Emboss => Filter::Emboss(100.0),
        FilterKind::Edges => Filter::FindEdges,
        FilterKind::Solarize => Filter::Solarize,
        FilterKind::Twirl => Filter::Twirl(120.0),
        FilterKind::Pinch => Filter::Pinch(50.0),
        FilterKind::Spherize => Filter::Spherize(50.0),
        FilterKind::Ripple => Filter::Ripple { amount: 60.0, size: 8.0 },
        FilterKind::Wave => Filter::Wave { amplitude: 8.0, wavelength: 80.0 },
        FilterKind::Offset => Filter::Offset { dx: 40, dy: 40 },
        FilterKind::Clouds => Filter::Clouds,
        FilterKind::Vignette => Filter::Vignette(50.0),
        FilterKind::Maximum => Filter::Maximum(2),
        FilterKind::Minimum => Filter::Minimum(2),
        FilterKind::OilPaint => Filter::OilPaint(3),
        FilterKind::Halftone => Filter::Halftone(8.0),
    }
}

/// Controls for a filter's settings; true when one changed.
pub fn filter_editor(ui: &mut egui::Ui, f: &mut Filter) -> bool {
    use crate::theme::slider;
    let mut c = false;
    match f {
        Filter::GaussianBlur(r) | Filter::BoxBlur(r) | Filter::HighPass(r) => c |= slider(ui, "Radio", r, 0.5..=100.0, " px").changed(),
        Filter::MotionBlur { angle, distance } => {
            c |= slider(ui, "Ángulo", angle, -180.0..=180.0, "°").changed();
            c |= slider(ui, "Distancia", distance, 1.0..=200.0, " px").changed();
        }
        Filter::RadialBlur(a) | Filter::Sharpen(a) | Filter::Emboss(a) | Filter::Vignette(a) => c |= slider(ui, "Cantidad", a, 1.0..=200.0, " %").changed(),
        Filter::UnsharpMask { amount, radius } => {
            c |= slider(ui, "Cantidad", amount, 1.0..=500.0, " %").changed();
            c |= slider(ui, "Radio", radius, 0.3..=60.0, " px").changed();
        }
        Filter::AddNoise { amount, mono } => {
            c |= slider(ui, "Cantidad", amount, 0.0..=100.0, " %").changed();
            c |= crate::theme::checkbox(ui, mono, "Monocromático").changed();
        }
        Filter::Median(r) | Filter::Maximum(r) | Filter::Minimum(r) | Filter::OilPaint(r) => {
            let mut v = *r as f32;
            if slider(ui, "Radio", &mut v, 1.0..=8.0, " px").changed() {
                *r = v.round() as u32;
                c = true;
            }
        }
        Filter::Mosaic(s) => {
            let mut v = *s as f32;
            if slider(ui, "Tamaño de celda", &mut v, 2.0..=200.0, " px").changed() {
                *s = v.round() as u32;
                c = true;
            }
        }
        Filter::Twirl(a) => c |= slider(ui, "Ángulo", a, -999.0..=999.0, "°").changed(),
        Filter::Pinch(a) | Filter::Spherize(a) => c |= slider(ui, "Cantidad", a, -100.0..=100.0, " %").changed(),
        Filter::Ripple { amount, size } => {
            c |= slider(ui, "Cantidad", amount, 0.0..=999.0, " %").changed();
            c |= slider(ui, "Tamaño", size, 2.0..=60.0, "").changed();
        }
        Filter::Wave { amplitude, wavelength } => {
            c |= slider(ui, "Amplitud", amplitude, 0.0..=100.0, " px").changed();
            c |= slider(ui, "Longitud", wavelength, 4.0..=600.0, " px").changed();
        }
        Filter::Offset { dx, dy } => {
            let (mut a, mut b) = (*dx as f32, *dy as f32);
            c |= slider(ui, "Horizontal", &mut a, -2000.0..=2000.0, " px").changed();
            c |= slider(ui, "Vertical", &mut b, -2000.0..=2000.0, " px").changed();
            *dx = a as i32;
            *dy = b as i32;
        }
        Filter::Halftone(r) => c |= slider(ui, "Radio de punto", r, 3.0..=60.0, " px").changed(),
        Filter::FindEdges | Filter::Solarize | Filter::Clouds => {
            ui.label(RichText::new("Este filtro no tiene opciones.").color(ui.visuals().weak_text_color()));
        }
    }
    c
}

/// Controls for an adjustment's settings; true when one changed.
pub fn adj_editor(ui: &mut egui::Ui, adj: &mut Adj) -> bool {
    use crate::theme::slider;
    let mut c = false;
    match adj {
        Adj::BrightnessContrast { brightness, contrast } => {
            c |= slider(ui, "Brillo", brightness, -150.0..=150.0, "").changed();
            c |= slider(ui, "Contraste", contrast, -100.0..=100.0, "").changed();
        }
        Adj::Levels { in_black, in_white, gamma, out_black, out_white } => {
            c |= slider(ui, "Negro entrada", in_black, 0.0..=1.0, "").changed();
            c |= slider(ui, "Gamma", gamma, 0.1..=4.0, "").changed();
            c |= slider(ui, "Blanco entrada", in_white, 0.0..=1.0, "").changed();
            c |= slider(ui, "Negro salida", out_black, 0.0..=1.0, "").changed();
            c |= slider(ui, "Blanco salida", out_white, 0.0..=1.0, "").changed();
        }
        Adj::Curves { points } => c |= curve_editor(ui, points),
        Adj::Exposure { exposure, offset, gamma } => {
            c |= slider(ui, "Exposición", exposure, -5.0..=5.0, " EV").changed();
            c |= slider(ui, "Desplazamiento", offset, -0.5..=0.5, "").changed();
            c |= slider(ui, "Gamma", gamma, 0.1..=4.0, "").changed();
        }
        Adj::Vibrance { vibrance, saturation } => {
            c |= slider(ui, "Intensidad", vibrance, -100.0..=100.0, "").changed();
            c |= slider(ui, "Saturación", saturation, -100.0..=100.0, "").changed();
        }
        Adj::HueSaturation { hue, saturation, lightness, colorize } => {
            c |= slider(ui, "Tono", hue, -180.0..=180.0, "°").changed();
            c |= slider(ui, "Saturación", saturation, -100.0..=100.0, "").changed();
            c |= slider(ui, "Luminosidad", lightness, -100.0..=100.0, "").changed();
            c |= crate::theme::checkbox(ui, colorize, "Colorear").changed();
        }
        Adj::ColorBalance { shadows, midtones, highlights } => {
            for (name, v) in [("Sombras", shadows), ("Medios tonos", midtones), ("Iluminaciones", highlights)] {
                ui.label(RichText::new(name).strong());
                for (i, ch) in ["Cian ↔ Rojo", "Magenta ↔ Verde", "Amarillo ↔ Azul"].iter().enumerate() {
                    c |= slider(ui, ch, &mut v[i], -100.0..=100.0, "").changed();
                }
            }
        }
        Adj::BlackWhite { reds, yellows, greens, cyans, blues, magentas } => {
            for (name, v) in [("Rojos", reds), ("Amarillos", yellows), ("Verdes", greens), ("Cianes", cyans), ("Azules", blues), ("Magentas", magentas)] {
                c |= slider(ui, name, v, -200.0..=300.0, " %").changed();
            }
        }
        Adj::PhotoFilter { color, density } => {
            ui.horizontal(|ui| {
                ui.label("Color");
                if crate::colorui::edit(ui, color) {
                    c = true;
                }
            });
            c |= slider(ui, "Densidad", density, 0.0..=100.0, " %").changed();
        }
        Adj::ChannelMixer { r, g, b } => {
            for (name, v) in [("Salida roja", r), ("Salida verde", g), ("Salida azul", b)] {
                ui.label(RichText::new(name).strong());
                for (i, ch) in ["Rojo", "Verde", "Azul"].iter().enumerate() {
                    c |= slider(ui, ch, &mut v[i], -200.0..=200.0, " %").changed();
                }
            }
        }
        Adj::Invert => {
            ui.label("Invierte los colores de lo que está debajo.");
        }
        Adj::Posterize { levels } => {
            let mut v = *levels as f32;
            if slider(ui, "Niveles", &mut v, 2.0..=64.0, "").changed() {
                *levels = v.round() as u32;
                c = true;
            }
        }
        Adj::Threshold { level } => c |= slider(ui, "Umbral", level, 1.0..=255.0, "").changed(),
        Adj::GradientMap { gradient } => {
            for (i, s) in gradient.stops.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    ui.label(if i == 0 { "Sombras" } else { "Luces" });
                    if crate::colorui::edit(ui, &mut s.1) {
                        c = true;
                    }
                });
            }
        }
        Adj::ShadowsHighlights { shadows, highlights } => {
            c |= slider(ui, "Sombras", shadows, 0.0..=100.0, " %").changed();
            c |= slider(ui, "Iluminaciones", highlights, 0.0..=100.0, " %").changed();
        }
        Adj::SelectiveColor { reds, greens, blues, neutrals } => {
            for (name, v) in [("Rojos", reds), ("Verdes", greens), ("Azules", blues), ("Neutros", neutrals)] {
                ui.label(RichText::new(name).strong());
                for (i, ch) in ["Cian", "Magenta", "Amarillo", "Negro"].iter().enumerate() {
                    c |= slider(ui, ch, &mut v[i], -100.0..=100.0, " %").changed();
                }
            }
        }
    }
    c
}

/// A small curves graph: drag points; double click adds one.
fn curve_editor(ui: &mut egui::Ui, points: &mut Vec<[f32; 2]>) -> bool {
    let size = Vec2::new(ui.available_width().min(240.0), 170.0);
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click_and_drag());
    let p = ui.painter();
    p.rect_filled(rect, 4.0, ui.visuals().extreme_bg_color);
    let grid = ui.visuals().weak_text_color().gamma_multiply(0.3);
    for k in 1..4 {
        let x = rect.left() + rect.width() * k as f32 / 4.0;
        let y = rect.top() + rect.height() * k as f32 / 4.0;
        p.line_segment([egui::pos2(x, rect.top()), egui::pos2(x, rect.bottom())], egui::Stroke::new(1.0, grid));
        p.line_segment([egui::pos2(rect.left(), y), egui::pos2(rect.right(), y)], egui::Stroke::new(1.0, grid));
    }
    let to = |q: [f32; 2]| egui::pos2(rect.left() + q[0] * rect.width(), rect.bottom() - q[1] * rect.height());
    let from = |p: egui::Pos2| [((p.x - rect.left()) / rect.width()).clamp(0.0, 1.0), ((rect.bottom() - p.y) / rect.height()).clamp(0.0, 1.0)];
    let lut = crate::filters::curve_lut(points);
    let line: Vec<egui::Pos2> = (0..64).map(|i| to([i as f32 / 63.0, lut[i * 255 / 63]])).collect();
    p.add(egui::Shape::line(line, egui::Stroke::new(1.5, ui.visuals().text_color())));
    for q in points.iter() {
        p.circle_filled(to(*q), 4.0, ui.visuals().selection.bg_fill);
    }
    let mut changed = false;
    let id = ui.id().with("curve-drag");
    if resp.drag_started() {
        if let Some(pos) = resp.interact_pointer_pos() {
            let best = points.iter().enumerate().map(|(i, q)| (i, to(*q).distance(pos))).min_by(|a, b| a.1.partial_cmp(&b.1).unwrap());
            if let Some((i, d)) = best {
                if d < 12.0 {
                    ui.data_mut(|m| m.insert_temp(id, i));
                }
            }
        }
    }
    if resp.dragged() {
        if let (Some(i), Some(pos)) = (ui.data(|m| m.get_temp::<usize>(id)), resp.interact_pointer_pos()) {
            if let Some(q) = points.get_mut(i) {
                *q = from(pos);
                changed = true;
            }
        }
    }
    if resp.drag_stopped() {
        ui.data_mut(|m| m.remove::<usize>(id));
        points.sort_by(|a, b| a[0].partial_cmp(&b[0]).unwrap());
    }
    if resp.double_clicked() {
        if let Some(pos) = resp.interact_pointer_pos() {
            points.push(from(pos));
            points.sort_by(|a, b| a[0].partial_cmp(&b[0]).unwrap());
            changed = true;
        }
    }
    changed
}
