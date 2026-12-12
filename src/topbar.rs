//! The slim top bar, Pixelmator Pro's way (inside the title bar on macOS), with every group of
//! controls in a capsule the way Affinity groups its personas and views. From the left: the
//! drawer (shows or hides Layers and fits the page to the room left) with its chevron listing
//! what can be shown or hidden; the modes (Draw, Form, Pixel, and those to come); the zoom
//! slider with its chevron of zoom choices; and the document's name. From the right: the Insert
//! and Image menus, print and export; and the views (vector or pixels) as icons. Dragging its
//! empty space moves the window. Below it, when two or more documents are open, their tabs in
//! Pixelmator's style. Also the info bar, the small overlay the canvas keeps in place of a
//! status bar.

use crate::app::{App, Persona, ViewMode};
use crate::menus::{a, ck, sub, Action, MItem, S};
use crate::model::{Paint, Rgba, ShapeKind};
use crate::theme::{capsule_divider, capsule_knob, capsule_track, chevron, Dir, Pal};
use crate::tools::Tool;
use eframe::egui::{self, Align2, Color32, CornerRadius, FontId, Rect, Sense, Stroke, Vec2};
use crate::theme::Tip;

pub const TOP_H: f32 = 32.0;
/// The tab bar under the top bar (two or more documents).
pub const TABS_H: f32 = 30.0;
/// A capsule's height.
const CH: f32 = 26.0;
/// The zoom slider's range: 2 % to 500 % (the keys and menus go further, to 6400 %).
const ZMIN: f64 = 0.02;
const ZMAX: f64 = 5.0;

/// What the Insert menu adds (Pixelmator Pro's Insert Layer): a ready-made object in the middle
/// of the view, selected.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum InsertKind {
    /// What this drawing tool would draw (text frame, rectangle, ellipse, polygon, star, line,
    /// table, any of the shapes).
    Tool(Tool),
    /// A rectangle with rounded corners.
    RoundedRect,
}

/// Room for the window buttons when the bar sits in the title bar (macOS).
pub fn leading_inset() -> f32 {
    if cfg!(target_os = "macos") {
        78.0
    } else {
        8.0
    }
}

/// A button inside a capsule: an icon (and the system's small chevron when it opens a menu),
/// with a capsule-shaped highlight while hovered or while its menu is open.
fn cap_button(ui: &mut egui::Ui, pal: &Pal, r: Rect, id: &str, icon: &str, tip: &str, menu: bool) -> egui::Response {
    let resp = ui.interact(r, ui.id().with(("cap", id)), Sense::click());
    let open = menu && egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&resp));
    let radius = CornerRadius::same((r.height() / 2.0) as u8);
    if open {
        ui.painter().rect_filled(r, radius, pal.sel);
    } else if resp.hovered() {
        ui.painter().rect_filled(r, radius, pal.hover);
    }
    let c = if open || resp.hovered() { pal.ink } else { pal.muted };
    if menu {
        crate::icons::paint(ui, icon, Rect::from_center_size(r.center() - Vec2::new(4.0, 0.0), Vec2::splat(15.0)), c);
        chevron(ui.painter(), egui::pos2(r.right() - 8.0, r.center().y + 0.5), 6.0, Dir::Down, c);
    } else {
        crate::icons::paint(ui, icon, Rect::from_center_size(r.center(), Vec2::splat(15.0)), c);
    }
    if open || tip.is_empty() {
        resp
    } else {
        resp.tip(tip)
    }
}

/// The magnet's list, Pixelmator's look: snapping on or off, what snaps (the page, the objects)
/// and how precisely, and how near it has to come. Saved as it changes.
fn snap_popover(ui: &mut egui::Ui, pal: &Pal, st: &mut crate::app::Settings) {
    ui.set_width(270.0);
    let before = (st.snap, st.snap_to);
    ui.horizontal(|ui| {
        crate::icons::paint(ui, "magnet", Rect::from_min_size(ui.cursor().min + Vec2::new(0.0, 2.0), Vec2::splat(15.0)), pal.accent);
        ui.add_space(20.0);
        crate::theme::checkbox(ui, &mut st.snap, egui::RichText::new("Ajuste").font(crate::theme::semibold(13.0)).color(pal.ink)).tip(crate::keys::os("Mantén ⌘ mientras arrastras para no ajustar en ese momento."));
    });
    ui.add_enabled_ui(st.snap, |ui| {
        // Sencillo: four groups, each on or off at once; Avanzado: every kind, by group.
        ui.add_space(4.0);
        crate::theme::segmented(ui, pal, &mut st.snap_to.advanced, &[(false, "Sencillo"), (true, "Avanzado")], ui.available_width());
        ui.add_space(2.0);
        let switch_row = |ui: &mut egui::Ui, name: &str, help: &str, on: bool| -> bool {
            let mut v = on;
            crate::theme::checkbox(ui, &mut v, egui::RichText::new(name).size(12.0)).tip(help).clicked()
        };
        if st.snap_to.advanced {
            let items = &crate::tools::SnapOpts::ITEMS;
            egui::ScrollArea::vertical().id_salt("snap-advanced").max_height(ui.ctx().content_rect().height() * 0.62).auto_shrink([false, true]).show(ui, |ui| {
                for (g, title) in crate::tools::SnapOpts::GROUPS.iter().enumerate() {
                    if title.is_empty() {
                        continue;
                    }
                    ui.add_space(4.0);
                    ui.label(egui::RichText::new(*title).font(crate::theme::semibold(11.5)).color(pal.muted));
                    for (i, it) in items.iter().enumerate().filter(|(_, it)| it.group == g) {
                        if switch_row(ui, it.name, it.help, st.snap_to.get(i)) {
                            st.snap_to.flip(i);
                        }
                    }
                }
            });
        } else {
            for (g, (name, help, _)) in crate::tools::SnapOpts::SIMPLE.iter().enumerate() {
                let on = st.snap_to.group_on(g);
                if switch_row(ui, name, help, on) {
                    st.snap_to.set_group(g, !on);
                }
            }
            ui.add_space(2.0);
            for i in [24usize, 25] {
                let it = &crate::tools::SnapOpts::ITEMS[i];
                if switch_row(ui, it.name, it.help, st.snap_to.get(i)) {
                    st.snap_to.flip(i);
                }
            }
        }
        ui.add_space(4.0);
        crate::theme::pslider(ui, "Distancia", &mut st.snap_to.radius, 2.0..=30.0, " pt", 0, false).tip("Lo cerca que tiene que llegar, en puntos de la pantalla");
        ui.add_space(2.0);
        ui.horizontal(|ui| {
            if ui.button("Restablecer").tip("Lo que se ajusta al empezar").clicked() {
                st.snap_to = crate::tools::SnapOpts { pixels: st.snap_to.pixels, radius: st.snap_to.radius, advanced: st.snap_to.advanced, ..Default::default() };
            }
            if ui.button("Solo Lienzo y guías").tip("Solo el Lienzo, sus márgenes, las guías y la cuadrícula: ni objetos ni nodos").clicked() {
                let keep = st.snap_to;
                st.snap_to = crate::tools::SnapOpts { page: true, margins: true, guides: true, grid: true, grid_lines: true, pixels: keep.pixels, show: keep.show, radius: keep.radius, advanced: keep.advanced, ..crate::tools::SnapOpts::none() };
            }
        });
    });
    if (st.snap, st.snap_to) != before {
        st.save();
    }
}

/// What the drawer's chevron lists: the bars and panels, and what the canvas shows.
fn view_items(app: &App) -> Vec<MItem> {
    let st = &app.settings;
    vec![
        ck("Barra de herramientas", Action::ToggleToolsBar, Some("Ctrl+Cmd+T"), st.tools_bar),
        ck("Opciones de herramientas", Action::ToggleStudio, Some("Ctrl+Cmd+O"), st.right_open),
        ck("Capas", Action::ToggleTools, Some("Ctrl+Cmd+S"), st.left_open),
        S(),
        ck("Reglas", Action::ToggleRulers, Some("Cmd+R"), st.rulers),
        ck("Guías, márgenes y columnas", Action::ToggleGuides, Some("Cmd+;"), st.guides),
        ck("Cuadrícula", Action::ToggleGrid, Some("Cmd+'"), st.grid),
        ck("Bordes de marco", Action::ToggleFrameEdges, Some("Ctrl+Cmd+H"), st.frame_edges),
        crate::menus::sub("Ajuste", crate::menus::snap_items(st)),
        S(),
        ck("Vista de contorno", Action::ToggleViewMode(ViewMode::Outline), Some("Cmd+Y"), app.view_mode == ViewMode::Outline),
        ck("Barra de información", Action::ToggleInfoBar, None, st.info_bar),
        ck("Información emergente", Action::ToggleTooltips, None, st.tooltips),
        S(),
        // Shown with its key here only: Tab is not given to the system menu, so it keeps
        // working in text fields.
        a("Ocultar la interfaz (Esc la muestra)", Action::ToggleHideUi, Some("Tab")),
        a("Pantalla completa", Action::Fullscreen, Some("Ctrl+Cmd+F")),
    ]
}

/// The zoom chevron's choices, with their keys.
fn zoom_items(zoom: f64) -> Vec<MItem> {
    vec![
        MItem::Act { label: format!("Zoom actual: {:.0} %", zoom * 100.0), act: Action::FitPage, key: None, checked: None, enabled: false },
        S(),
        a("Acercar", Action::ZoomIn, Some("Cmd+=")),
        a("Alejar", Action::ZoomOut, Some("Cmd+-")),
        S(),
        a("Encajar Lienzo en la ventana", Action::FitPage, Some("Cmd+0")),
        a("Encajar pliego en la ventana", Action::FitSpread, Some("Alt+Cmd+0")),
        S(),
        a("50 %", Action::ZoomTo(50), None),
        a("Tamaño real (100 %)", Action::ActualSize, Some("Cmd+1")),
        a("200 %", Action::ZoomTo(200), Some("Cmd+2")),
        a("400 %", Action::ZoomTo(400), None),
    ]
}

/// The Insert menu: text, shapes, tables, layers and pictures.
fn insert_items() -> Vec<MItem> {
    let t = |t: Tool| Action::Insert(InsertKind::Tool(t));
    // «Formas y figuras» by collection, each a short submenu (one list of 69 shapes ran off the
    // screen). The 3-point rectangle and ellipse are ways of drawing, not shapes to insert.
    let mut figure = vec![
        a("Rectángulo", t(Tool::Rect), None),
        a("Rectángulo redondeado", Action::Insert(InsertKind::RoundedRect), None),
        a("Elipse", t(Tool::Ellipse), None),
        a("Polígono", t(Tool::Polygon), None),
        a("Estrella", t(Tool::Star), None),
        a("Línea", t(Tool::Line), None),
        S(),
    ];
    for c in crate::tools::COLLECTIONS {
        let items: Vec<MItem> = c.tools.iter().filter(|x| !matches!(x, Tool::Rect3 | Tool::Ellipse3)).map(|x| a(crate::tools::info(*x).name, t(*x), None)).collect();
        figure.push(sub(c.name, items));
    }
    vec![
        a("Texto", t(Tool::FrameText), None),
        sub("Formas y figuras", figure),
        a("Tabla…", Action::CreateTable, None),
        a("Envase", Action::InsertPack, None),
        a("Gráfico", t(Tool::Chart), None),
        S(),
        a("Capa vacía", Action::NewLayer, None),
        a("Capa de píxeles", Action::NewPixelLayer, None),
        a("Imagen…", Action::Place, Some("Shift+Cmd+P")),
    ]
}

/// The Image menu (Pixelmator Pro's image actions): size, canvas, rotate and flip.
fn image_items() -> Vec<MItem> {
    vec![
        a("Tamaño de imagen…", Action::ImageSize, Some("Alt+Cmd+I")),
        a("Tamaño del Lienzo…", Action::CanvasSize, Some("Alt+Cmd+C")),
        a("Configuración del documento…", Action::DocSetup, Some("Alt+Cmd+P")),
        S(),
        sub("Rotar", vec![a("90° a la izquierda", Action::RotateCanvas(-90), None), a("90° a la derecha", Action::RotateCanvas(90), None), a("180°", Action::RotateCanvas(180), None)]),
        a("Voltear horizontalmente", Action::FlipCanvas(true), None),
        a("Voltear verticalmente", Action::FlipCanvas(false), None),
        S(),
        a("Recortar a la selección", Action::CropToSelection, None),
        a("Acoplar", Action::Flatten, None),
    ]
}

/// The zoom slider (2 % to 500 %, on a logarithmic scale like Pixelmator's); returns the zoom
/// asked for while it is dragged or clicked.
fn zoom_slider(ui: &mut egui::Ui, pal: &Pal, r: Rect, zoom: f64) -> Option<f64> {
    let resp = ui.interact(r, ui.id().with("zoom-slider"), Sense::click_and_drag());
    let (l, w, cy) = (r.left() + 7.0, r.width() - 14.0, r.center().y);
    let t = ((zoom / ZMIN).ln() / (ZMAX / ZMIN).ln()).clamp(0.0, 1.0) as f32;
    let track = if pal.dark { Color32::from_white_alpha(40) } else { Color32::from_black_alpha(34) };
    ui.painter().rect_filled(Rect::from_min_max(egui::pos2(l, cy - 1.5), egui::pos2(l + w, cy + 1.5)), CornerRadius::same(2), track);
    ui.painter().rect_filled(Rect::from_min_max(egui::pos2(l, cy - 1.5), egui::pos2(l + w * t, cy + 1.5)), CornerRadius::same(2), pal.muted);
    let k = egui::pos2(l + w * t, cy);
    ui.painter().add(egui::epaint::Shadow { offset: [0, 1], blur: 3, spread: 0, color: Color32::from_black_alpha(80) }.as_shape(Rect::from_center_size(k, Vec2::splat(12.0)), CornerRadius::same(6)));
    ui.painter().circle(k, 6.5, Color32::WHITE, Stroke::new(0.5, Color32::from_black_alpha(40)));
    let mut out = None;
    if resp.dragged() || resp.clicked() {
        if let Some(p) = resp.interact_pointer_pos() {
            let t = ((p.x - l) / w).clamp(0.0, 1.0) as f64;
            out = Some(ZMIN * (ZMAX / ZMIN).powf(t));
        }
    }
    if !resp.dragged() {
        resp.tip(format!("Zoom: {:.0} % (el deslizador llega al 500 %; los atajos y el menú, más allá)", zoom * 100.0));
    }
    out
}

/// `text` cut with an ellipsis to fit `max` points in `font`.
fn fit_text(ui: &egui::Ui, text: &str, font: &FontId, max: f32) -> String {
    let wide = |s: &str| ui.painter().layout_no_wrap(s.to_string(), font.clone(), Color32::WHITE).size().x;
    if wide(text) <= max {
        return text.to_string();
    }
    let mut chars: Vec<char> = text.chars().collect();
    while !chars.is_empty() {
        chars.pop();
        let s: String = chars.iter().collect::<String>() + "…";
        if wide(&s) <= max {
            return s;
        }
    }
    String::new()
}

impl App {
    pub fn top_bar(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal;
        let ctx = ui.ctx().clone();
        let full = ui.max_rect();
        // The bar's empty space moves the window (double-click zooms it), as a title bar does.
        let bg = ui.interact(full, ui.id().with("topbar-drag"), Sense::click_and_drag());
        if bg.drag_started() {
            ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }
        if bg.double_clicked() {
            let max = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!max));
        }
        let mut act: Option<Action> = None;
        let cy = full.center().y;
        let capsule = |x: f32, w: f32| Rect::from_min_size(egui::pos2(x, cy - CH / 2.0), Vec2::new(w, CH));
        let inner = |r: Rect| r.shrink(2.0);
        let mut x = full.left() + leading_inset();

        // The drawer and its chevron.
        let drawer = capsule(x, 60.0);
        capsule_track(ui.painter(), drawer, &pal);
        let split = drawer.left() + 33.0;
        let dr = inner(Rect::from_min_max(drawer.min, egui::pos2(split, drawer.bottom())));
        if cap_button(ui, &pal, dr, "drawer", "panel-left", "Mostrar u ocultar los paneles de opciones y capas (⇧⇥); el Lienzo se encaja en la ventana", false).clicked() {
            act = Some(Action::TogglePanels);
        }
        capsule_divider(ui.painter(), split, drawer, &pal);
        let vr = inner(Rect::from_min_max(egui::pos2(split, drawer.top()), drawer.max));
        let vresp = ui.interact(vr, ui.id().with("view-chevron"), Sense::click());
        let vopen = egui::Popup::is_id_open(&ctx, egui::Popup::default_response_id(&vresp));
        if vopen || vresp.hovered() {
            ui.painter().rect_filled(vr, CornerRadius::same((vr.height() / 2.0) as u8), if vopen { pal.sel } else { pal.hover });
        }
        chevron(ui.painter(), vr.center() + Vec2::new(0.0, 0.5), 8.0, Dir::Down, if vopen || vresp.hovered() { pal.ink } else { pal.muted });
        let vresp = if vopen { vresp } else { vresp.tip("Mostrar u ocultar: barra de herramientas, capas, opciones, reglas, guías, cuadrícula…") };
        // Scripted checks (PRESSCRAFT_TEST): open this list, the zoom list, print, a second
        // document.
        let test = std::env::var("PRESSCRAFT_TEST").ok();
        match (test.as_deref(), self.frame_no) {
            (Some("view"), 215) => egui::Popup::open_id(&ctx, egui::Popup::default_response_id(&vresp)),
            (Some("print" | "printscreens" | "printimpose" | "printbig" | "printgrid" | "printgridgap" | "printtools" | "printspots" | "printspotplate" | "printbiginks"), 200) => act = Some(Action::Print),
            // A spot ink in Muestras, on the page's first shapes, before Imprimir opens.
            (Some("printspots" | "printspotplate" | "swatchspot" | "printbiginks"), 190) => self.test_spot_ink(),
            // «Ajuste avanzado» on its Salida tab with the inks and their screens (a check that
            // they fit its column).
            (Some("printbiginks"), 205) => {
                if let Some(crate::dialogs::Dialog::Print(ps)) = &mut self.dialog {
                    ps.big = true;
                    ps.tab = 1;
                    ps.color = 3;
                    ps.halftone = true;
                }
            }
            // Muestras with the spot ink and the card naming a new one.
            (Some("swatchspot"), 195) => self.open_palette(crate::studio::P_SWATCHES),
            (Some("swatchspot"), 198) => {
                let n = self.tab().map(|t| t.doc.swatches.iter().filter(|s| s.spot).count()).unwrap_or(0) + 1;
                let draft = crate::studio::SwatchDraft { open: true, edit: None, name: format!("Tinta plana {n}"), color: [0.13, 0.42, 0.72, 1.0], spot: true };
                ctx.data_mut(|d| d.insert_temp(egui::Id::new(crate::studio::SWATCH_DRAFT), draft));
            }
            // Salida ▸ Tintas planas: the process and spot inks, each with its own screen (the
            // spot ink at 20 lpp); «printspotplate» shows the spot ink's own plate.
            (Some(v @ ("printspots" | "printspotplate")), 205) => {
                if let Some(crate::dialogs::Dialog::Print(ps)) = &mut self.dialog {
                    ps.tab = 1;
                    ps.color = 3;
                    ps.halftone = true;
                    ps.ink_in_color = true;
                    ps.crop_marks = true;
                    ps.reg_marks = true;
                    ps.plate_info = true;
                    ps.lpis = [25.0, 25.0, 25.0, 25.0];
                    if let Some(s) = ps.spots.first_mut() {
                        s.lpi = 20.0;
                        s.angle = 30.0;
                        s.dot = 1;
                    }
                    if v == "printspotplate" {
                        ps.sheet = 4;
                    }
                }
            }
            // «Ajuste avanzado» with a 2 × 2 imposition: one set of sheet marks, crop marks per
            // page (shared with no gutter), a page picked with the pointer and turned 180°.
            (Some(v @ ("printgrid" | "printgridgap" | "printtools")), 205) => {
                if let Some(crate::dialogs::Dialog::Print(ps)) = &mut self.dialog {
                    ps.paper = 2;
                    ps.imposition = 4;
                    ps.cols = 2;
                    ps.rows = 2;
                    let gap = if v == "printgridgap" { 8.0 } else { 0.0 };
                    ps.gap_x = gap;
                    ps.gap_y = gap;
                    ps.bleed = 3.0;
                    ps.crop_marks = true;
                    ps.reg_marks = true;
                    ps.color_bars = true;
                    ps.densitometer = true;
                    ps.file_info = true;
                    ps.page_numbers = true;
                    ps.big = true;
                    ps.sync_choices();
                    if v != "printtools" {
                        ps.cell_rot.insert((crate::print::ALL_SHEETS, 1), 2);
                        ps.pick = Some((0, 1));
                    }
                }
            }
            // The wide preview, on A4 with the sheet's marks and plates in their ink.
            (Some("printbig"), 205) => {
                if let Some(crate::dialogs::Dialog::Print(ps)) = &mut self.dialog {
                    ps.paper = 1;
                    ps.color = 2;
                    ps.ink_in_color = true;
                    ps.crop_marks = true;
                    ps.reg_marks = true;
                    ps.color_bars = true;
                    ps.plate_info = true;
                    ps.big = true;
                }
            }
            (Some("printscreens"), 205) => {
                if let Some(crate::dialogs::Dialog::Print(ps)) = &mut self.dialog {
                    ps.tab = 1;
                    ps.color = 2;
                    ps.halftone = true;
                    ps.ink_in_color = true;
                    ps.crop_marks = true;
                    ps.reg_marks = true;
                    ps.plate_info = true;
                }
            }
            (Some("printimpose"), 205) => {
                if let Some(crate::dialogs::Dialog::Print(ps)) = &mut self.dialog {
                    ps.tab = 2;
                    ps.paper = 2;
                    ps.imposition = 4;
                    ps.cols = 2;
                    ps.rows = 1;
                    ps.gap_x = 6.0;
                    ps.crop_marks = true;
                }
            }
            // The dialogs, for captures at small window sizes.
            (Some("docsetup"), 200) => act = Some(Action::DocSetup),
            (Some("canvassize"), 200) => act = Some(Action::CanvasSize),
            (Some("imagesize"), 200) => act = Some(Action::ImageSize),
            (Some("textframe"), 200) => act = Some(Action::TextFrameOptions),
            (Some("pages"), 150) => self.left_tab = 1,
            // Trace: the curves view, the trace alone, or «Vectorizar» (then Draw, to see it).
            (Some("tracecurves"), 40) => self.trace.view = crate::traceui::TraceView::Curves,
            (Some("traceresult"), 40) => self.trace.view = crate::traceui::TraceView::Result,
            (Some("traceapply"), 120) => self.trace_apply(ctx.input(|i| i.time)),
            (Some("traceapply"), 200) => self.set_persona(Persona::Vector),
            // Trace: a picture placed while tracing (as «Colocar» does, without its window).
            (Some("traceplace"), 60) => {
                let page = self.tab().map(|t| t.page).unwrap_or(0);
                self.add_picture(page, crate::raster::landscape(2400, 1600, true), None, "Colocada.png");
            }
            // Text along a circle, a wave and the inside of a circle, its options in Estilo.
            (Some("textpath"), 60) => self.test_path_texts(),
            (Some("textpath"), 70) => self.open_palette(crate::studio::P_STYLE),
            // Typing in a text frame: the tab ruler on its top edge.
            (Some("tabruler" | "tabdrag" | "tabhover" | "tabcarry" | "tabdrop"), 60) => self.test_tab_ruler(),
            // The handles of a pattern fill and of a gradient with the selection tool.
            (Some("fillgizmo"), 60) => self.test_fill_handles(false),
            (Some("gradmove" | "gradplus"), 60) => self.test_fill_handles(true),
            // The «+» beside a gradient's line, with the pointer near it (a 0.3 of the way).
            (Some("gradplus"), 80) => {
                if let Some((_, s, e, _)) = self.grad_screen() {
                    let at = s + (e - s) * 0.3;
                    let dir = (e - s).normalized();
                    self.pending_events.push(egui::Event::PointerMoved(at + egui::vec2(-dir.y, dir.x) * 14.0));
                }
            }
            // A number field with the pointer over it: its arrows.
            (Some("stepper"), 60) => self.test_corner_lines(),
            (Some("stepper"), 80) => self.pending_events.push(egui::Event::PointerMoved(egui::pos2(160.0, 461.0))),
            // A line with arrowheads and node markers: the arrowhead editor, or Estilo.
            (Some("arrowedit"), 60) => self.test_arrow_line(true),
            (Some("strokepanel"), 60) => self.test_arrow_line(false),
            (Some("dashes"), 60) => self.test_dash_lines(),
            // Arrowheads made from objects: =arrowmade (one made from a leaf and a ring, on a
            // line's ends, Estilo open); the command in the Lienzo's menu (=arrowmenu with vector
            // objects chosen, =arrowmenupic with a picture) and in Objeto (=objmenu, =objmenupic:
            // the window's own menu bar).
            (Some(v @ ("arrowmade" | "arrowmenu" | "arrowmenupic" | "objmenu" | "objmenupic")), 60) => self.test_arrow_objects(v),
            (Some(v @ ("arrowmenu" | "arrowmenupic" | "objmenu" | "objmenupic")), f @ (120 | 122 | 123)) => {
                // A right click on what is chosen, or a click on «Objeto» in the menu bar.
                let menu = v.starts_with("obj");
                let at = if menu {
                    Some(egui::pos2(crate::arrowedit::OBJECT_MENU_X, 13.0))
                } else {
                    self.tab().and_then(|t| {
                        let page = t.sel_page()?;
                        let b = t.selected().iter().filter_map(|n| n.page_bounds()).reduce(|a, b| a.union(b))?;
                        Some(crate::canvas::page_to_screen(t, self.canvas_rect, page, b.center()))
                    })
                };
                if let Some(at) = at {
                    let button = if menu { egui::PointerButton::Primary } else { egui::PointerButton::Secondary };
                    let press = |pressed| egui::Event::PointerButton { pos: at, button, pressed, modifiers: egui::Modifiers::NONE };
                    self.pending_events.push(match f {
                        120 => egui::Event::PointerMoved(at),
                        122 => press(true),
                        _ => press(false),
                    });
                }
            }
            // The corner editor on a rectangle's own corner (=cornereditor); rectangles with the
            // document's own corners, one chosen with its options (=cornercustom).
            (Some(v @ ("cornereditor" | "cornercustom")), 60) => self.test_custom_corners(v == "cornereditor"),
            // «Contornear trazado» and «Crear contornos» on circles, ellipses, a rounded
            // rectangle, S curves, dashes and a text: few nodes, shown with the node tool.
            (Some("outlinefit"), 60) => self.test_outline_fit(false),
            (Some("outlinefit"), 75) => self.test_outline_fit(true),
            (Some("effects" | "scrollstrips"), 60) => self.test_new_effects(ctx.input(|i| i.time)),
            // Graph: an example of every kind of diagram.
            (Some("graphkinds"), 60) => self.test_graph_kinds(),
            // Graph's sample mind map with an idea chosen (=graphtype: a new idea being typed).
            (Some(v @ ("graphedit" | "graphtype")), 60) => self.test_graph_edit(v == "graphtype"),
            (Some(v), 60) if v.starts_with("graphshow:") => self.test_graph_show(v["graphshow:".len()..].parse().unwrap_or(0)),
            // The org chart turned into objects, seen in Draw.
            (Some("graphexpand"), 60) => self.test_graph_show(1),
            (Some("graphline"), 60) => self.test_graph_line(),
            (Some("graphmove"), 60) => self.test_graph_move(),
            (Some("graphexpand"), 70) => {
                if let Some(id) = self.tab().and_then(|t| t.sel.first().copied()) {
                    self.graph_expand(id);
                }
                self.set_persona(crate::app::Persona::Vector);
                self.set_tool(crate::tools::Tool::Move);
            }
            // Chart: an example of every kind of chart; the sample with its data table open or a
            // series picked; a chart turned into objects, seen in Draw.
            (Some("chartkinds"), 60) => self.test_chart_kinds(),
            (Some("tablemode"), 60) => self.test_table_mode(),
            (Some("cornerlines"), 60) => self.test_corner_lines(),
            (Some("linepatterns"), 60) => self.test_line_patterns(),
            (Some("fxwarp"), 60) => self.test_fx_warp(),
            (Some("stylecolor"), 60) => {
                // Estilo with a rectangle chosen (the Color palette for its fill), and the wheel.
                self.test_line_patterns();
                let first = self.tab().and_then(|t| t.pages().first().and_then(|p| p.layers.first()).and_then(|l| l.children.get(1)).map(|n| n.id));
                if let (Some(id), Some(t)) = (first, self.tab_mut()) {
                    t.sel = vec![id];
                }
                self.open_palette(crate::studio::P_STYLE);
                let ctx = ui.ctx().clone();
                self.open_harmony(&ctx);
            }
            (Some("packkinds"), 60) => self.test_pack_kinds(),
            // A chart and a diagram chosen with the selection: their frames hug what they show.
            (Some(v @ ("chartframe" | "graphframe")), 60) => {
                let chart = v == "chartframe";
                self.set_persona(if chart { crate::app::Persona::Chart } else { crate::app::Persona::Graph });
                let tab = if chart { self.chart_sample_tab() } else { self.graph_sample_tab() };
                self.docs.push(tab);
                self.active = self.docs.len() - 1;
                self.graph.sel = None;
                self.set_tool(crate::tools::Tool::Move);
            }
            (Some("pack3d"), 60) => self.test_pack_3d(None),
            (Some(v), 60) if v.starts_with("pack3d:") => self.test_pack_3d(v["pack3d:".len()..].parse().ok()),
            (Some(v @ ("stitchsample" | "stitchsim" | "stitchdesign")), 60) => self.test_stitch(v),
            (Some("stitchkinds"), 60) => self.test_stitch_kinds(),
            (Some("threads"), 60) => self.test_threads(),
            (Some(v @ ("tabledialog" | "tablestyles")), 60) => {
                self.test_table_mode();
                self.dialog = Some(crate::dialogs::Dialog::CreateTable(crate::tablemode::TableDraft { section: if v == "tablestyles" { 2 } else { 0 }, ..Default::default() }));
            }
            (Some(v @ ("chartdata" | "chartsel")), 60) => self.test_chart_data(v == "chartdata"),
            (Some("chartpart"), 60) => self.test_chart_part(),
            (Some("chartexpand"), 60) => self.test_chart_data(false),
            (Some("chartexpand"), 70) => {
                if let Some(id) = self.tab().and_then(|t| t.sel.first().copied()) {
                    self.chart_expand(id);
                }
                self.set_persona(crate::app::Persona::Vector);
                self.set_tool(crate::tools::Tool::Move);
            }
            // Scrolling draws only the uncovered strips: twenty small scrolls right before the
            // picture (PRESSCRAFT_FULLDRAW=1 draws the view whole every time, to compare).
            (Some("scrollstrips"), f) if (238..258).contains(&f) => {
                if let Some(t) = self.tab_mut() {
                    t.pan += egui::vec2(-7.0, -5.0);
                }
            }
            // Advanced repeat: radial, grid, mirror and linear copies; the flower chosen.
            (Some("repeat" | "repeatgrid"), 60) => self.test_repeat(),
            (Some("repeatgrid"), 70) => {
                let id = self.tab().and_then(|t| t.doc.pages.get(t.page)).and_then(|p| p.layers.iter().flat_map(|l| l.children.iter()).find(|n| n.name == "Baldosa").map(|n| n.id));
                if let (Some(id), Some(t)) = (id, self.tab_mut()) {
                    t.sel = vec![id];
                }
            }
            (Some("tabs"), 150) => act = Some(Action::Sample),
            (Some("forms"), 150) => self.set_tool(Tool::Shape(ShapeKind::Sun)),
            (Some("hideui"), 200) => act = Some(Action::ToggleHideUi),
            _ => {}
        }
        let items = view_items(self);
        egui::Popup::menu(&vresp).show(|ui| crate::menus::draw_menu_items(ui, &items, &mut act));
        x = drawer.right() + 10.0;

        // The modes.
        let modes = self.settings.visible_modes();
        let seg = 78.0;
        let track = capsule(x, seg * modes.len() as f32 + 4.0);
        capsule_track(ui.painter(), track, &pal);
        let mut pick = None;
        for (i, m) in modes.iter().enumerate() {
            let r = Rect::from_min_size(egui::pos2(track.left() + 2.0 + seg * i as f32, track.top() + 2.0), Vec2::new(seg, CH - 4.0));
            let key = Persona::ALL.iter().position(|p| p == m).unwrap_or(0) + 1;
            let label = if key <= 9 { format!("{} (⌃{key})", m.name()) } else { m.name().to_string() };
            let resp = ui.interact(r, ui.id().with(("mode", i)), Sense::click()).tip(crate::keys::os(&format!("{label}\n{}", m.description())));
            let on = self.persona == *m;
            if on {
                capsule_knob(ui.painter(), r, &pal, true);
            } else if resp.hovered() {
                ui.painter().rect_filled(r, CornerRadius::same((r.height() / 2.0) as u8), pal.hover);
            }
            let c = if on { Color32::WHITE } else if resp.hovered() { pal.ink } else { pal.muted };
            crate::icons::paint(ui, m.icon(), Rect::from_center_size(egui::pos2(r.left() + 17.0, r.center().y), Vec2::splat(13.0)), c);
            ui.painter().text(egui::pos2(r.left() + 30.0, r.center().y), Align2::LEFT_CENTER, m.name(), crate::theme::semibold(12.0), c);
            if resp.clicked() {
                pick = Some(*m);
            }
        }
        if let Some(m) = pick {
            self.set_persona(m);
        }
        // The modes manager (the modes to come), after the modes as Affinity puts its own.
        let bar = Rect::from_min_size(egui::pos2(track.right() + 3.0, cy - (CH - 4.0) / 2.0), Vec2::new(14.0, CH - 4.0));
        let bresp = ui.interact(bar, ui.id().with("modes-bar"), Sense::click()).tip("Modos: elige cuáles aparecen (y los que vienen)");
        let bon = self.modes_open || bresp.hovered();
        if bon {
            ui.painter().rect_filled(bar, CornerRadius::same(5), pal.hover);
        }
        for k in 0..3 {
            ui.painter().circle_filled(egui::pos2(bar.center().x, cy - 5.0 + 5.0 * k as f32), 1.4, if bon { pal.ink } else { pal.muted });
        }
        if bresp.clicked() {
            self.modes_open = !self.modes_open;
        }
        ui.data_mut(|d| d.insert_temp(egui::Id::new("modes-bar-rect"), bar));
        x = bar.right() + 10.0;

        // The Lienzos: a new one and deleting this one; the first, the previous, which one (typed,
        // or chosen from the list), the next and the last.
        if let Some((cur, n, names)) = self.tab().map(|t| (t.page, t.pages().len(), t.pages().iter().map(|p| p.name.clone()).collect::<Vec<_>>())) {
            let lc = capsule(x, 232.0);
            capsule_track(ui.painter(), lc, &pal);
            let mut go: Option<usize> = None;
            let slot = |i: f32, w: f32| inner(Rect::from_min_size(egui::pos2(lc.left() + 2.0 + i, lc.top()), Vec2::new(w, CH)));
            // A round button: hovered, it lights up; `draw` paints its sign.
            let mut button = |ui: &mut egui::Ui, r: Rect, id: &str, tip: &str, enabled: bool, draw: &dyn Fn(&egui::Painter, Rect, Color32)| -> bool {
                let resp = ui.interact(r, ui.id().with(("lienzo-bar", id)), if enabled { Sense::click() } else { Sense::hover() });
                if enabled && resp.hovered() {
                    ui.painter().rect_filled(r, CornerRadius::same((r.height() / 2.0) as u8), pal.hover);
                }
                let c = if !enabled { pal.faint } else if resp.hovered() { pal.ink } else { pal.muted };
                draw(ui.painter(), r, c);
                enabled && resp.tip(tip).clicked()
            };
            let ctx_i = ctx.clone();
            let icon = |name: &'static str| { let cx = ctx_i.clone(); move |pt: &egui::Painter, r: Rect, c: Color32| crate::icons::paint_with(pt, &cx, name, Rect::from_center_size(r.center(), Vec2::splat(13.0)), c) };
            if button(ui, slot(0.0, 24.0), "add", "Nuevo Lienzo", true, &icon("file-plus")) {
                act = Some(Action::AddPage);
            }
            if button(ui, slot(24.0, 24.0), "del", "Borrar este Lienzo", n > 1, &icon("file-minus")) {
                act = Some(Action::DeletePage);
            }
            capsule_divider(ui.painter(), lc.left() + 52.0, lc, &pal);
            let chev = |dir: Dir, double: bool| move |pt: &egui::Painter, r: Rect, c: Color32| {
                let dx = if double { 3.0 } else { 0.0 };
                chevron(pt, r.center() - Vec2::new(dx, 0.0), 8.0, dir, c);
                if double {
                    chevron(pt, r.center() + Vec2::new(dx, 0.0), 8.0, dir, c);
                }
            };
            if button(ui, slot(54.0, 24.0), "first", "Primer Lienzo", cur > 0, &chev(Dir::Left, true)) {
                go = Some(0);
            }
            if button(ui, slot(78.0, 24.0), "prev", "Lienzo anterior", cur > 0, &chev(Dir::Left, false)) {
                go = Some(cur.saturating_sub(1));
            }
            // Which one: typed (Intro goes there) or chosen from the list.
            let fr = Rect::from_min_size(egui::pos2(lc.left() + 104.0, lc.top() + 3.0), Vec2::new(56.0, CH - 6.0));
            let key = egui::Id::new("lienzo-field");
            let mut text: String = ui.data(|d| d.get_temp::<String>(key)).unwrap_or_else(|| format!("{} / {n}", cur + 1));
            let te = ui.put(fr, egui::TextEdit::singleline(&mut text).horizontal_align(egui::Align::Center).font(egui::FontId::proportional(12.0)).frame(egui::Frame::NONE));
            let te = te.tip("El Lienzo que se ve: escribe su número y pulsa Intro, o elígelo en la lista");
            if te.gained_focus() {
                text = format!("{}", cur + 1);
            }
            if te.has_focus() {
                ui.data_mut(|d| d.insert_temp(key, text.clone()));
            } else {
                if te.lost_focus() {
                    if let Some(k) = text.split(|c: char| !c.is_ascii_digit()).find(|w| !w.is_empty()).and_then(|w| w.parse::<usize>().ok()) {
                        go = Some(k.clamp(1, n) - 1);
                    }
                }
                ui.data_mut(|d| d.remove::<String>(key));
            }
            let lr = slot(160.0, 18.0);
            let lresp = ui.interact(lr, ui.id().with("lienzo-list"), Sense::click());
            let lopen = egui::Popup::is_id_open(&ctx, egui::Popup::default_response_id(&lresp));
            if lopen || lresp.hovered() {
                ui.painter().rect_filled(lr, CornerRadius::same((lr.height() / 2.0) as u8), if lopen { pal.sel } else { pal.hover });
            }
            chevron(ui.painter(), lr.center() + Vec2::new(0.0, 0.5), 7.0, Dir::Down, if lopen || lresp.hovered() { pal.ink } else { pal.muted });
            let lresp = if lopen { lresp } else { lresp.tip("La lista de los Lienzos") };
            egui::Popup::menu(&lresp).show(|ui| {
                egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                    for (i, name) in names.iter().enumerate() {
                        let label = if name.trim().is_empty() { format!("Lienzo {}", i + 1) } else { format!("Lienzo {} · {}", i + 1, name) };
                        if ui.selectable_label(i == cur, label).clicked() {
                            go = Some(i);
                            ui.close();
                        }
                    }
                });
            });
            if button(ui, slot(180.0, 24.0), "next", "Lienzo siguiente", cur + 1 < n, &chev(Dir::Right, false)) {
                go = Some((cur + 1).min(n - 1));
            }
            if button(ui, slot(204.0, 24.0), "last", "Último Lienzo", cur + 1 < n, &chev(Dir::Right, true)) {
                go = Some(n - 1);
            }
            if let Some(i) = go {
                if let Some(t) = self.tab_mut() {
                    t.page = i.min(n.saturating_sub(1));
                    t.need_fit = true;
                }
            }
            x = lc.right() + 10.0;
        }

        // The zoom slider and its chevron.
        if let Some(zoom) = self.tab().map(|t| t.zoom) {
            let zc = capsule(x, 180.0);
            capsule_track(ui.painter(), zc, &pal);
            let minus = inner(Rect::from_min_size(zc.min, Vec2::new(24.0, CH)));
            let slider = Rect::from_min_max(egui::pos2(minus.right(), zc.top()), egui::pos2(zc.right() - 58.0, zc.bottom()));
            let plus = inner(Rect::from_min_max(egui::pos2(slider.right(), zc.top()), egui::pos2(zc.right() - 32.0, zc.bottom())));
            for (r, out, tip) in [(minus, true, "Alejar (⌘−)"), (plus, false, "Acercar (⌘+)")] {
                let resp = ui.interact(r, ui.id().with(("zoom-step", out)), Sense::click());
                if resp.hovered() {
                    ui.painter().rect_filled(r, CornerRadius::same((r.height() / 2.0) as u8), pal.hover);
                }
                let c = if resp.hovered() { pal.ink } else { pal.muted };
                let p = r.center();
                ui.painter().line_segment([p - Vec2::new(4.0, 0.0), p + Vec2::new(4.0, 0.0)], Stroke::new(1.4, c));
                if !out {
                    ui.painter().line_segment([p - Vec2::new(0.0, 4.0), p + Vec2::new(0.0, 4.0)], Stroke::new(1.4, c));
                }
                if resp.tip(crate::keys::os(tip)).clicked() {
                    act = Some(if out { Action::ZoomOut } else { Action::ZoomIn });
                }
            }
            if let Some(z) = zoom_slider(ui, &pal, slider, zoom) {
                if let Some(t) = self.tab_mut() {
                    crate::canvas::set_zoom_center(t, z);
                }
            }
            let split = zc.right() - 30.0;
            capsule_divider(ui.painter(), split, zc, &pal);
            let zr = inner(Rect::from_min_max(egui::pos2(split, zc.top()), zc.max));
            let zresp = ui.interact(zr, ui.id().with("zoom-chevron"), Sense::click());
            let zopen = egui::Popup::is_id_open(&ctx, egui::Popup::default_response_id(&zresp));
            if zopen || zresp.hovered() {
                ui.painter().rect_filled(zr, CornerRadius::same((zr.height() / 2.0) as u8), if zopen { pal.sel } else { pal.hover });
            }
            chevron(ui.painter(), zr.center() + Vec2::new(0.0, 0.5), 8.0, Dir::Down, if zopen || zresp.hovered() { pal.ink } else { pal.muted });
            let zresp = if zopen { zresp } else { zresp.tip("Opciones de zoom y sus atajos") };
            if test.as_deref() == Some("zoom") && self.frame_no == 215 {
                egui::Popup::open_id(&ctx, egui::Popup::default_response_id(&zresp));
            }
            let items = zoom_items(zoom);
            egui::Popup::menu(&zresp).show(|ui| crate::menus::draw_menu_items(ui, &items, &mut act));
            x = zc.right() + 12.0;

            // Snapping, Affinity's way: the magnet turns it on and off, its chevron opens what
            // snaps (Inkscape's and Affinity's choices) and how near it has to come.
            let sc = capsule(x, 60.0);
            capsule_track(ui.painter(), sc, &pal);
            let split = sc.left() + 32.0;
            let mr = inner(Rect::from_min_max(sc.min, egui::pos2(split, sc.bottom())));
            let on = self.settings.snap;
            let mresp = ui.interact(mr, ui.id().with("snap-magnet"), Sense::click());
            if on {
                capsule_knob(ui.painter(), mr, &pal, false);
            } else if mresp.hovered() {
                ui.painter().rect_filled(mr, CornerRadius::same((mr.height() / 2.0) as u8), pal.hover);
            }
            crate::icons::paint(ui, "magnet", Rect::from_center_size(mr.center(), Vec2::splat(15.0)), if on { pal.accent } else if mresp.hovered() { pal.ink } else { pal.muted });
            if mresp.tip(crate::keys::os(if on { "Ajuste activado: los objetos se ajustan a lo que eliges en la lista (⇧⌘;). Mantén ⌘ al arrastrar para no ajustar" } else { "Ajuste desactivado (⇧⌘;)" })).clicked() {
                act = Some(Action::ToggleSnap);
            }
            capsule_divider(ui.painter(), split, sc, &pal);
            let cr = inner(Rect::from_min_max(egui::pos2(split, sc.top()), sc.max));
            let cresp = ui.interact(cr, ui.id().with("snap-chevron"), Sense::click());
            let sopen = egui::Popup::is_id_open(&ctx, egui::Popup::default_response_id(&cresp));
            if sopen || cresp.hovered() {
                ui.painter().rect_filled(cr, CornerRadius::same((cr.height() / 2.0) as u8), if sopen { pal.sel } else { pal.hover });
            }
            chevron(ui.painter(), cr.center() + Vec2::new(0.0, 0.5), 8.0, Dir::Down, if sopen || cresp.hovered() { pal.ink } else { pal.muted });
            let cresp = if sopen { cresp } else { cresp.tip("Qué se ajusta y a qué distancia") };
            if test.as_deref() == Some("snap") && self.frame_no == 215 {
                egui::Popup::open_id(&ctx, egui::Popup::default_response_id(&cresp));
            }
            let settings = &mut self.settings;
            egui::Popup::menu(&cresp).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| snap_popover(ui, &pal, settings));
            x = sc.right() + 12.0;
        }

        // From the right: actions, then the views.
        let mut rx = full.right() - 8.0;
        if self.tab().is_some() {
            let ac = capsule(rx - 140.0, 140.0);
            capsule_track(ui.painter(), ac, &pal);
            let mut bx = ac.left() + 2.0;
            let mut slot = |w: f32| {
                let r = Rect::from_min_size(egui::pos2(bx, ac.top() + 2.0), Vec2::new(w, CH - 4.0));
                bx += w;
                r
            };
            let (ri, rm, rp, re) = (slot(38.0), slot(38.0), slot(30.0), slot(30.0));
            let insert = cap_button(ui, &pal, ri, "insert", "plus", "Insertar: texto, figuras, tablas, capas e imágenes", true);
            // PRESSCRAFT_TEST=insert: adds a star from this menu and leaves the menu open.
            if std::env::var("PRESSCRAFT_TEST").as_deref() == Ok("insert") {
                if self.frame_no == 200 {
                    act = Some(Action::Insert(InsertKind::Tool(Tool::Star)));
                } else if self.frame_no == 215 {
                    egui::Popup::open_id(&ctx, egui::Popup::default_response_id(&insert));
                }
            }
            let items = insert_items();
            egui::Popup::menu(&insert).show(|ui| crate::menus::draw_menu_items(ui, &items, &mut act));
            let image = cap_button(ui, &pal, rm, "image", "image", "Imagen: tamaño, Lienzo, rotar y voltear", true);
            let items = image_items();
            egui::Popup::menu(&image).show(|ui| crate::menus::draw_menu_items(ui, &items, &mut act));
            if cap_button(ui, &pal, rp, "print", "printer", &crate::keys::os("Imprimir (⌘P)"), false).clicked() {
                act = Some(Action::Print);
            }
            if cap_button(ui, &pal, re, "export", "share", &crate::keys::os("Exportar (⌥⇧⌘W)"), false).clicked() {
                act = Some(Action::Export);
            }
            rx = ac.left() - 10.0;
            // The views, as icons; their names are in the pop-up help.
            let vc = capsule(rx - 68.0, 68.0);
            capsule_track(ui.painter(), vc, &pal);
            for (i, (m, icon, tip)) in [
                (ViewMode::Vector, "view-vector", "Vista Vector: curvas y texto nítidos a cualquier zoom"),
                (ViewMode::Pixel, "view-pixel", "Vista Píxeles: los píxeles que tendrá la exportación (⌥⌘Y)"),
            ]
            .iter()
            .enumerate()
            {
                let r = Rect::from_min_size(egui::pos2(vc.left() + 2.0 + 32.0 * i as f32, vc.top() + 2.0), Vec2::new(32.0, CH - 4.0));
                let resp = ui.interact(r, ui.id().with(("vm", i)), Sense::click()).tip(crate::keys::os(tip));
                let on = self.view_mode == *m || (*m == ViewMode::Pixel && self.view_mode == ViewMode::Retina);
                if on {
                    capsule_knob(ui.painter(), r, &pal, false);
                } else if resp.hovered() {
                    ui.painter().rect_filled(r, CornerRadius::same((r.height() / 2.0) as u8), pal.hover);
                }
                crate::icons::paint(ui, icon, Rect::from_center_size(r.center(), Vec2::splat(16.0)), if on || resp.hovered() { pal.ink } else { pal.muted });
                if resp.clicked() && !on {
                    act = Some(Action::SetViewMode(*m));
                }
            }
            rx = vc.left() - 12.0;
        }

        // The document's name, Pixelmator's way.
        if let Some(t) = self.tab() {
            let font = crate::theme::semibold(13.0);
            let name = format!("{}{}", t.title(), if t.dirty { " — editado" } else { "" });
            let room = rx - x - 8.0;
            if room > 40.0 {
                let shown = fit_text(ui, &name, &font, room);
                ui.painter().text(egui::pos2(x, cy), Align2::LEFT_CENTER, shown, font, pal.ink);
            }
        }
        if let Some(a) = act {
            self.action(a, &ctx);
        }
    }

    /// The tabs of the open documents, Pixelmator's way: shown only with two or more documents,
    /// as equal tabs across the window in a capsule, the chosen one raised, its close button on
    /// the left while the pointer is over it, and "+" for a new document.
    pub fn tab_bar(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal;
        let full = ui.max_rect();
        let cy = full.center().y;
        let plus = Rect::from_center_size(egui::pos2(full.right() - 20.0, cy), Vec2::splat(22.0));
        let track = Rect::from_min_max(egui::pos2(full.left() + 8.0, full.top() + 3.0), egui::pos2(plus.left() - 8.0, full.bottom() - 3.0));
        capsule_track(ui.painter(), track, &pal);
        let n = self.docs.len().max(1);
        let w = (track.width() - 4.0) / n as f32;
        let mut close = None;
        let mut activate = None;
        let font = FontId::proportional(12.0);
        for i in 0..self.docs.len() {
            let r = Rect::from_min_size(egui::pos2(track.left() + 2.0 + w * i as f32, track.top() + 2.0), Vec2::new(w, track.height() - 4.0));
            let resp = ui.interact(r, ui.id().with(("doctab", i)), Sense::click());
            let on = i == self.active;
            if on {
                capsule_knob(ui.painter(), r, &pal, false);
            } else if resp.hovered() {
                ui.painter().rect_filled(r, CornerRadius::same((r.height() / 2.0) as u8), pal.hover);
            }
            let t = &self.docs[i];
            let label = format!("{}{}", t.title(), if t.dirty { " •" } else { "" });
            let shown = fit_text(ui, &label, &font, (r.width() - 56.0).max(20.0));
            ui.painter().text(r.center(), Align2::CENTER_CENTER, shown, font.clone(), if on { pal.ink } else { pal.muted });
            let xr = Rect::from_center_size(egui::pos2(r.left() + 14.0, r.center().y), Vec2::splat(16.0));
            let xresp = ui.interact(xr, ui.id().with(("doctab-x", i)), Sense::click());
            if resp.hovered() || xresp.hovered() {
                if xresp.hovered() {
                    ui.painter().circle_filled(xr.center(), 8.0, pal.sel);
                }
                crate::icons::paint(ui, "x", xr.shrink(4.0), if xresp.hovered() { pal.ink } else { pal.muted });
            }
            if xresp.tip(crate::keys::os("Cerrar (⌘W)")).clicked() {
                close = Some(i);
            } else if resp.clicked() {
                activate = Some(i);
            }
        }
        let presp = ui.interact(plus, ui.id().with("doctab-plus"), Sense::click());
        if presp.hovered() {
            ui.painter().circle_filled(plus.center(), 11.0, pal.hover);
        }
        crate::icons::paint(ui, "plus", plus.shrink(5.0), if presp.hovered() { pal.ink } else { pal.muted });
        if presp.tip(crate::keys::os("Nuevo documento (⌘N)")).clicked() {
            self.dialog = Some(crate::dialogs::Dialog::new_document(self.persona));
        }
        if let Some(i) = activate {
            self.finish_pen();
            self.active = i;
        }
        if let Some(i) = close {
            self.close_doc(i);
        }
    }

    /// Adds what the Insert menu asks for in the middle of the view (of the page when the canvas
    /// isn't laid out yet), sized to about a fifth of what is visible, and selects it; text starts
    /// being typed at once.
    pub(crate) fn insert_object(&mut self, kind: InsertKind) {
        let Some(tab) = self.docs.get(self.active) else { return };
        let view = self.canvas_rect;
        let (page, c, side) = if view.is_positive() {
            let (page, c) = self.page_point(tab, view.center());
            (page, c, (view.width().min(view.height()) as f64 / tab.zoom.max(0.01) * 0.22).clamp(24.0, 480.0))
        } else {
            let page = tab.page.min(tab.pages().len().saturating_sub(1));
            let Some(p) = tab.pages().get(page) else { return };
            (page, kurbo::Point::new(p.w / 2.0, p.h / 2.0), (p.w.min(p.h) * 0.25).max(24.0))
        };
        let (tool, radius) = match kind {
            InsertKind::Tool(t) => (t, 0.0),
            InsertKind::RoundedRect => (Tool::Rect, side * 0.16),
        };
        let (w, h) = match tool {
            Tool::FrameText => (side * 1.8, side * 0.45),
            Tool::Chart => (side * 2.1, side * 1.4),
            Tool::Line => (side * 1.4, 0.0),
            _ => (side, side),
        };
        let r = kurbo::Rect::new(c.x - w / 2.0, c.y - h / 2.0, c.x + w / 2.0, c.y + h / 2.0);
        let mut opts = self.shape_opts;
        if tool == Tool::Rect {
            opts.radius = radius;
        }
        // An object with neither fill nor outline would be invisible: give it a soft grey.
        let stroke = self.stroke.clone();
        let fill = if self.fill.is_none() && !stroke.visible() { Paint::Solid(Rgba::rgb(0x8E, 0x8E, 0x93)) } else { self.fill.clone() };
        let tab = &mut self.docs[self.active];
        tab.snapshot(crate::tools::info(tool).name);
        let id = tab.doc.new_id();
        let n = crate::tools::new_shape_node(id, tool, r, &fill, &stroke, &opts, &mut tab.doc);
        tab.insert(page, n);
        if tool == Tool::FrameText {
            self.set_tool(Tool::FrameText);
            self.begin_text_edit(id, None, false);
        } else if !matches!(self.tool(), Tool::Move | Tool::Node) {
            self.set_tool(Tool::Move);
        }
    }

    /// The info bar: the canvas's own overlay in place of a status bar (page and zoom at the
    /// bottom left, the pointer position), and notices.
    pub fn canvas_hud(&self, ui: &egui::Ui) {
        let pal = self.pal;
        let view = self.canvas_rect;
        if !view.is_positive() {
            return;
        }
        let Some(tab) = self.tab() else { return };
        let p = ui.painter();
        if self.settings.info_bar {
            let k = tab.doc.unit.pts(tab.doc.dpi);
            let mut text = if tab.masters_view { "Lienzos maestros".to_string() } else { format!("Lienzo {} de {}", tab.page + 1, tab.pages().len()) };
            text.push_str(&format!("  ·  {:.0} %", tab.zoom * 100.0));
            if let Some((pg, p)) = self.cursor_pt {
                let z = tab.zero_of(pg);
                text.push_str(&format!("  ·  X {:.1}  Y {:.1} {}", (p.x - z.x) / k, (p.y - z.y) / k, tab.doc.unit.short()));
            }
            let g = p.layout_no_wrap(text, FontId::proportional(11.0), pal.muted);
            let r = Rect::from_min_size(egui::pos2(view.left() + 10.0, view.bottom() - 28.0), g.size() + Vec2::new(16.0, 8.0));
            p.rect_filled(r, CornerRadius::same(7), if pal.dark { Color32::from_rgba_unmultiplied(30, 30, 31, 220) } else { Color32::from_rgba_unmultiplied(250, 250, 252, 230) });
            p.rect_stroke(r, CornerRadius::same(7), Stroke::new(1.0, pal.line), egui::StrokeKind::Inside);
            p.galley(r.min + Vec2::new(8.0, 4.0), g, pal.muted);
        }
        if let Some((n, _)) = &self.notice {
            let g = p.layout_no_wrap(n.clone(), FontId::proportional(12.0), pal.ink);
            let r = Rect::from_center_size(egui::pos2(view.center().x, view.bottom() - 34.0), g.size() + Vec2::new(24.0, 12.0));
            p.rect_filled(r, CornerRadius::same(9), pal.card);
            p.rect_stroke(r, CornerRadius::same(9), Stroke::new(1.0, pal.warn), egui::StrokeKind::Inside);
            p.galley(r.min + Vec2::new(12.0, 6.0), g, pal.ink);
        }
    }
}
