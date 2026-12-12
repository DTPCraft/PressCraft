//! The start window, shown when PressCraft opens and by File › New (like the welcome windows of
//! Affinity and CorelDRAW): choose a mode, then a kind of document and a format among every preset
//! that mode has, adjust its properties and create it — or open a recent document or a sample.

use crate::app::{App, DocTab, Persona};
use crate::dialogs::NewDocState;
use crate::model::*;
use crate::sample::NewDoc;
use crate::theme::Pal;
use eframe::egui::{self, Align2, Color32, CornerRadius, FontId, Rect, RichText, Sense, Stroke, Vec2};
use crate::theme::Tip;

pub struct Preset {
    pub name: &'static str,
    pub w: f64,
    pub h: f64,
    pub unit: Unit,
    pub dpi: f64,
}

const MM: f64 = 72.0 / 25.4;
const IN: f64 = 72.0;

/// The kinds of document each mode offers ("Todos" lists all of them).
pub fn categories(p: Persona) -> &'static [&'static str] {
    match p {
        Persona::Vector | Persona::Trace | Persona::Graph | Persona::Chart | Persona::Stitch | Persona::Code | Persona::Math | Persona::Ai | Persona::Font | Persona::Deck => &["Todos", "Impresión", "Pantalla y web", "Redes sociales", "Dispositivos", "Iconos y logotipos", "Ilustración"],
        Persona::Layout | Persona::Table | Persona::Pack => &["Todos", "Impresión", "Libros", "Revistas", "Folletos y papelería", "Carteles", "Presentaciones"],
        Persona::Pixel => &["Todos", "Fotografía", "Pantalla", "Redes sociales", "Dispositivos", "Arte digital", "Texturas"],
    }
}

fn mk(name: &'static str, w: f64, h: f64, unit: Unit, dpi: f64) -> Preset {
    Preset { name, w, h, unit, dpi }
}
fn mm(name: &'static str, w: f64, h: f64) -> Preset {
    mk(name, w * MM, h * MM, Unit::Mm, 300.0)
}
fn cm(name: &'static str, w: f64, h: f64) -> Preset {
    mk(name, w * 10.0 * MM, h * 10.0 * MM, Unit::Cm, 150.0)
}
fn inch(name: &'static str, w: f64, h: f64) -> Preset {
    mk(name, w * IN, h * IN, Unit::In, 300.0)
}
/// A screen size in pixels.
fn screen(name: &'static str, w: f64, h: f64) -> Preset {
    mk(name, w, h, Unit::Px, 72.0)
}
/// A picture of `w` × `h` pixels at `dpi`.
fn photo(name: &'static str, w: f64, h: f64, dpi: f64) -> Preset {
    mk(name, w * 72.0 / dpi, h * 72.0 / dpi, Unit::Px, dpi)
}
/// A print size in millimetres, as whole pixels at 300 ppp.
fn print_px(name: &'static str, w: f64, h: f64) -> Preset {
    photo(name, (w / 25.4 * 300.0).round(), (h / 25.4 * 300.0).round(), 300.0)
}
fn social() -> Vec<Preset> {
    vec![
        screen("Publicación cuadrada", 1080.0, 1080.0),
        screen("Publicación vertical", 1080.0, 1350.0),
        screen("Historia", 1080.0, 1920.0),
        screen("Portada", 1500.0, 500.0),
        screen("Enlace compartido", 1200.0, 630.0),
        screen("Miniatura de vídeo", 1280.0, 720.0),
    ]
}

/// The presets of one category of a mode (category 0: all of them).
pub fn presets(p: Persona, cat: usize) -> Vec<Preset> {
    if cat == 0 {
        return (1..categories(p).len()).flat_map(|c| presets(p, c)).collect();
    }
    // Trace's and Graph's new documents are Draw's.
    let p = match p {
        Persona::Trace | Persona::Graph | Persona::Chart | Persona::Stitch => Persona::Vector,
        // Board's and Pack's new documents are Form's.
        Persona::Table | Persona::Pack => Persona::Layout,
        p => p,
    };
    match (p, cat) {
        (Persona::Vector, 1) => vec![mm("A4", 210.0, 297.0), mm("A5", 148.0, 210.0), mm("A3", 297.0, 420.0), inch("Carta", 8.5, 11.0), inch("Tabloide", 11.0, 17.0), mm("Tarjeta de visita", 85.0, 55.0), mm("Postal", 148.0, 105.0), cm("Cartel 50 × 70 cm", 50.0, 70.0)],
        (Persona::Vector, 2) => vec![screen("Escritorio Full HD", 1920.0, 1080.0), screen("Web 1440", 1440.0, 900.0), screen("Web 1280", 1280.0, 800.0), screen("4K", 3840.0, 2160.0), screen("Banner horizontal", 728.0, 90.0), screen("Anuncio rectangular", 300.0, 250.0)],
        (Persona::Vector, 3) | (Persona::Pixel, 3) => social(),
        (Persona::Vector, 4) => vec![screen("iPhone", 393.0, 852.0), screen("iPhone Pro Max", 430.0, 932.0), screen("iPad", 820.0, 1180.0), screen("iPad Pro", 1024.0, 1366.0), screen("Mac", 1512.0, 982.0), screen("Apple Watch", 205.0, 251.0), screen("Android", 360.0, 800.0)],
        (Persona::Vector, 5) => vec![screen("Icono de app", 1024.0, 1024.0), screen("Icono 512", 512.0, 512.0), screen("Icono 64", 64.0, 64.0), screen("Favicon", 32.0, 32.0), screen("Logotipo", 800.0, 600.0), screen("Logotipo horizontal", 1200.0, 400.0)],
        (Persona::Vector, _) => vec![mm("Ilustración A4", 210.0, 297.0), photo("Cuadrado 3000 px", 3000.0, 3000.0, 300.0), inch("Cartel 24 × 36 in", 24.0, 36.0), inch("Cómic", 6.625, 10.25), mm("Lámina A3", 297.0, 420.0)],
        (Persona::Layout, 1) => vec![mm("A4", 210.0, 297.0), mm("A5", 148.0, 210.0), mm("A3", 297.0, 420.0), inch("Carta", 8.5, 11.0), inch("Oficio", 8.5, 14.0), inch("Tabloide", 11.0, 17.0)],
        (Persona::Layout, 2) => vec![mm("Bolsillo 11 × 18 cm", 110.0, 180.0), mm("Novela 15 × 23 cm", 150.0, 230.0), mm("Libro 17 × 24 cm", 170.0, 240.0), inch("Trade 6 × 9 in", 6.0, 9.0), inch("Digest 5,5 × 8,5 in", 5.5, 8.5), mm("Libro cuadrado", 210.0, 210.0)],
        (Persona::Layout, 3) => vec![mm("Revista 21 × 28 cm", 210.0, 280.0), mm("Revista A4", 210.0, 297.0), inch("Revista carta", 8.375, 10.875), mm("Fanzine A5", 148.0, 210.0)],
        (Persona::Layout, 4) => vec![mm("Tríptico A4", 297.0, 210.0), mm("Díptico A3", 420.0, 297.0), mm("Tarjeta de visita", 85.0, 55.0), mm("Sobre DL", 220.0, 110.0), mm("Postal", 148.0, 105.0), mm("Papel con membrete", 210.0, 297.0), inch("Invitación 5 × 7 in", 5.0, 7.0)],
        (Persona::Layout, 5) => vec![mm("A2", 420.0, 594.0), mm("A1", 594.0, 841.0), cm("Cartel 50 × 70 cm", 50.0, 70.0), inch("Cartel 24 × 36 in", 24.0, 36.0), cm("Enrollable 85 × 200 cm", 85.0, 200.0)],
        (Persona::Layout, _) => vec![screen("Presentación 16:9", 1920.0, 1080.0), screen("Presentación 4:3", 1024.0, 768.0), screen("Libro electrónico", 1600.0, 2560.0)],
        (Persona::Pixel, 1) => vec![print_px("Foto 15 × 10 cm", 150.0, 100.0), print_px("Foto 18 × 13 cm", 180.0, 130.0), print_px("Foto 25 × 20 cm", 250.0, 200.0), photo("Foto 6 × 4 in", 1800.0, 1200.0, 300.0), photo("Foto 7 × 5 in", 2100.0, 1500.0, 300.0), photo("Foto 10 × 8 in", 3000.0, 2400.0, 300.0), print_px("A4 a 300 ppp", 210.0, 297.0)],
        (Persona::Pixel, 2) => vec![screen("Full HD", 1920.0, 1080.0), screen("QHD", 2560.0, 1440.0), screen("4K UHD", 3840.0, 2160.0), screen("5K", 5120.0, 2880.0), screen("HD", 1280.0, 720.0)],
        (Persona::Pixel, 4) => vec![screen("iPhone", 1179.0, 2556.0), screen("iPhone Pro Max", 1290.0, 2796.0), screen("iPad Pro", 2048.0, 2732.0), screen("MacBook Pro", 3024.0, 1964.0), screen("Apple Watch", 410.0, 502.0)],
        (Persona::Pixel, 5) => vec![photo("Lienzo 3000 × 2000", 3000.0, 2000.0, 300.0), photo("Cuadrado 4096", 4096.0, 4096.0, 300.0), print_px("A3 a 300 ppp", 297.0, 420.0), photo("Panorámico", 6000.0, 2500.0, 300.0)],
        (Persona::Pixel, _) => vec![screen("Textura 512", 512.0, 512.0), screen("Textura 1024", 1024.0, 1024.0), screen("Textura 2048", 2048.0, 2048.0), screen("Textura 4096", 4096.0, 4096.0)],
        (Persona::Trace | Persona::Graph | Persona::Chart | Persona::Table | Persona::Pack | Persona::Stitch | Persona::Code | Persona::Math | Persona::Ai | Persona::Font | Persona::Deck, _) => vec![],
    }
}

/// "210 × 297 mm", "1920 × 1080 px".
pub fn size_text(w: f64, h: f64, unit: Unit, dpi: f64) -> String {
    let k = unit.pts(dpi);
    let f = |v: f64| {
        let x = v / k;
        if (x - x.round()).abs() < 0.01 {
            format!("{:.0}", x.round())
        } else {
            format!("{x:.2}").trim_end_matches('0').trim_end_matches('.').replace('.', ",")
        }
    };
    format!("{} × {} {}", f(w), f(h), unit.short())
}

fn apply_preset(st: &mut NewDocState, p: &Preset) {
    st.w = p.w;
    st.h = p.h;
    st.unit = p.unit;
    st.dpi = p.dpi;
    st.preset = p.name.to_string();
}

/// Sets a window's mode with that mode's defaults and its first format.
pub fn apply_mode(st: &mut NewDocState, p: Persona) {
    st.kind = p.doc_kind();
    st.category = 0;
    let layout = matches!(p, Persona::Layout | Persona::Table | Persona::Pack);
    st.pages = if layout { 2 } else { 1 };
    st.facing = layout;
    st.margins = if layout { 12.7 * MM } else { 0.0 };
    st.columns = if layout { 2 } else { 1 };
    st.gutter = 4.2 * MM;
    st.bleed = if layout { 3.0 * MM } else { 0.0 };
    // Print first: every mode's new documents start in CMYK (the person chooses otherwise).
    let _ = layout;
    st.color = ColorMode::Cmyk;
    st.transparent = false;
    if let Some(first) = presets(p, 0).first() {
        apply_preset(st, first);
    }
}

/// A page outline at the right proportions in `area` (with its margins and columns for Layout).
fn paint_page_thumb(p: &egui::Painter, area: Rect, w: f64, h: f64, layout: bool, pal: &Pal) {
    let max = area.width().min(area.height());
    let (tw, th) = if w >= h { (max, (max * (h / w) as f32).max(5.0)) } else { ((max * (w / h) as f32).max(5.0), max) };
    let r = Rect::from_center_size(area.center(), Vec2::new(tw, th));
    p.add(egui::epaint::Shadow { offset: [0, 1], blur: 5, spread: 0, color: Color32::from_black_alpha(if pal.dark { 110 } else { 40 }) }.as_shape(r, CornerRadius::same(2)));
    p.rect_filled(r, CornerRadius::same(2), Color32::WHITE);
    p.rect_stroke(r, CornerRadius::same(2), Stroke::new(1.0, Color32::from_black_alpha(30)), egui::StrokeKind::Inside);
    if layout && tw > 20.0 && th > 20.0 {
        let m = r.shrink(r.width().min(r.height()) * 0.12);
        let guide = Color32::from_rgba_unmultiplied(0xC0, 0x4B, 0xD6, 110);
        p.rect_stroke(m, 0.0, Stroke::new(1.0, guide), egui::StrokeKind::Inside);
        let gx = m.center().x;
        p.line_segment([egui::pos2(gx - 2.0, m.top()), egui::pos2(gx - 2.0, m.bottom())], Stroke::new(1.0, guide));
        p.line_segment([egui::pos2(gx + 2.0, m.top()), egui::pos2(gx + 2.0, m.bottom())], Stroke::new(1.0, guide));
    }
}

impl App {
    /// The start window; true when it should close.
    pub fn start_window(&mut self, ctx: &egui::Context, st: &mut NewDocState) -> bool {
        let pal = self.pal;
        let mut close = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        let mut create = false;
        let screen = ctx.content_rect();
        let size = Vec2::new((screen.width() - 80.0).clamp(760.0, 1060.0), (screen.height() - 90.0).clamp(520.0, 660.0));
        let mut mode = Persona::for_kind(st.kind);
        let mut open_recent: Option<std::path::PathBuf> = None;
        let mut sample: Option<Persona> = None;
        let mut open_dialog = false;
        let frame = egui::Frame::popup(&ctx.global_style()).inner_margin(egui::Margin::ZERO).corner_radius(14).fill(pal.card);
        egui::Modal::new(egui::Id::new("presscraft-start")).frame(frame).show(ctx, |ui| {
            let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
            let p = ui.painter().clone();
            // Header: the app and the mode switcher.
            let header = Rect::from_min_size(rect.min, Vec2::new(rect.width(), 68.0));
            if let Some(t) = crate::icons::app_icon(ui.ctx(), 96) {
                p.image(t.id(), Rect::from_min_size(header.min + Vec2::new(20.0, 14.0), Vec2::splat(40.0)), Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)), Color32::WHITE);
            }
            p.text(header.min + Vec2::new(70.0, 22.0), Align2::LEFT_CENTER, "PressCraft", crate::theme::semibold(17.0), pal.ink);
            p.text(header.min + Vec2::new(70.0, 44.0), Align2::LEFT_CENTER, "Elige un modo y el formato con el que quieres empezar", FontId::proportional(12.0), pal.muted);
            let modes = self.settings.visible_modes();
            let seg = 112.0;
            let sw = Rect::from_min_size(egui::pos2(header.right() - 20.0 - seg * modes.len() as f32, header.top() + 18.0), Vec2::new(seg * modes.len() as f32, 32.0));
            // The modes in a capsule, as the top bar shows them (Affinity's grouping).
            crate::theme::capsule_track(&p, sw, &pal);
            for (i, m) in modes.iter().enumerate() {
                let r = Rect::from_min_size(egui::pos2(sw.left() + seg * i as f32, sw.top()), Vec2::new(seg, sw.height())).shrink(2.0);
                let resp = ui.interact(r, ui.id().with(("start-mode", i)), Sense::click()).tip(m.description());
                let on = mode == *m;
                if on {
                    crate::theme::capsule_knob(&p, r, &pal, true);
                } else if resp.hovered() {
                    p.rect_filled(r, CornerRadius::same((r.height() / 2.0) as u8), pal.hover);
                }
                let c = if on { Color32::WHITE } else if resp.hovered() { pal.ink } else { pal.muted };
                crate::icons::paint(ui, m.icon(), Rect::from_center_size(egui::pos2(r.left() + 24.0, r.center().y), Vec2::splat(16.0)), c);
                p.text(egui::pos2(r.left() + 40.0, r.center().y), Align2::LEFT_CENTER, m.name(), crate::theme::semibold(13.0), c);
                if resp.clicked() && !on {
                    mode = *m;
                }
            }
            p.line_segment([egui::pos2(rect.left(), header.bottom()), egui::pos2(rect.right(), header.bottom())], Stroke::new(1.0, pal.line));

            // Sidebar: what to do.
            let body = Rect::from_min_max(egui::pos2(rect.left(), header.bottom()), rect.max);
            let side = Rect::from_min_size(body.min, Vec2::new(176.0, body.height()));
            p.rect_filled(side, CornerRadius { sw: 14, ..Default::default() }, pal.panel);
            p.line_segment([side.right_top(), side.right_bottom()], Stroke::new(1.0, pal.line));
            for (i, (icon, label)) in [("file-plus", "Nuevo"), ("files", "Recientes"), ("gallery-vertical", "Muestras")].iter().enumerate() {
                let r = Rect::from_min_size(side.min + Vec2::new(10.0, 14.0 + 34.0 * i as f32), Vec2::new(side.width() - 20.0, 30.0));
                let resp = ui.interact(r, ui.id().with(("start-section", i)), Sense::click());
                let on = st.section == i as u8;
                if on {
                    p.rect_filled(r, CornerRadius::same(7), pal.sel);
                } else if resp.hovered() {
                    p.rect_filled(r, CornerRadius::same(7), pal.hover);
                }
                crate::icons::paint(ui, icon, Rect::from_center_size(egui::pos2(r.left() + 16.0, r.center().y), Vec2::splat(16.0)), if on { pal.accent } else { pal.muted });
                p.text(egui::pos2(r.left() + 32.0, r.center().y), Align2::LEFT_CENTER, *label, FontId::proportional(13.0), pal.ink);
                if resp.clicked() {
                    st.section = i as u8;
                }
            }
            let foot = Rect::from_min_max(egui::pos2(side.left() + 10.0, side.bottom() - 74.0), egui::pos2(side.right() - 10.0, side.bottom() - 10.0));
            ui.scope_builder(egui::UiBuilder::new().max_rect(foot), |ui| {
                if ui.add(egui::Button::new(RichText::new("Abrir…")).min_size(Vec2::new(foot.width(), 26.0))).tip(crate::keys::os("Abre un PDF de PressCraft, una imagen o un SVG (⌘O)")).clicked() {
                    open_dialog = true;
                }
                ui.add_space(6.0);
                let mut show = self.settings.show_start;
                if crate::theme::checkbox(ui, &mut show, RichText::new("Mostrar al abrir").size(12.0)).changed() {
                    self.settings.show_start = show;
                    self.settings.save();
                }
            });

            let main = Rect::from_min_max(egui::pos2(side.right(), body.top()), body.max);
            match st.section {
                1 => {
                    let area = main.shrink2(Vec2::new(22.0, 18.0));
                    ui.scope_builder(egui::UiBuilder::new().max_rect(area), |ui| {
                        ui.label(RichText::new("Documentos recientes").font(crate::theme::semibold(14.0)).color(pal.ink));
                        ui.add_space(6.0);
                        if self.settings.recent.is_empty() {
                            ui.label(RichText::new("Aún no has abierto ni guardado documentos.").color(pal.muted));
                        }
                        egui::ScrollArea::vertical().id_salt("start-recent").show(ui, |ui| {
                            for path in self.settings.recent.clone() {
                                let (r, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 42.0), Sense::click());
                                if resp.hovered() {
                                    ui.painter().rect_filled(r, CornerRadius::same(8), pal.hover);
                                }
                                let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
                                let icon = if ext == "pdf" || ext == "presscraft" { "file-text" } else { "file-image" };
                                crate::icons::paint(ui, icon, Rect::from_center_size(egui::pos2(r.left() + 20.0, r.center().y), Vec2::splat(20.0)), pal.muted);
                                let name = path.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
                                ui.painter().text(egui::pos2(r.left() + 42.0, r.top() + 14.0), Align2::LEFT_CENTER, name, FontId::proportional(13.0), pal.ink);
                                let dir = path.parent().map(|d| d.display().to_string()).unwrap_or_default();
                                ui.painter().text(egui::pos2(r.left() + 42.0, r.top() + 30.0), Align2::LEFT_CENTER, dir, FontId::proportional(11.0), pal.muted);
                                if resp.clicked() {
                                    open_recent = Some(path.clone());
                                }
                            }
                        });
                    });
                }
                2 => {
                    let area = main.shrink2(Vec2::new(22.0, 18.0));
                    ui.scope_builder(egui::UiBuilder::new().max_rect(area), |ui| {
                        ui.label(RichText::new("Muestras").font(crate::theme::semibold(14.0)).color(pal.ink)).tip("Documentos hechos con PressCraft para explorar cada modo");
                        ui.add_space(10.0);
                        ui.horizontal_wrapped(|ui| {
                            for (which, title, sub) in [
                                (Persona::Vector, "Logotipo", "Formas, curvas y un grupo vectorial"),
                                (Persona::Layout, "Revista", "Dos Lienzos con maestro, estilos y texto enlazado"),
                                (Persona::Pixel, "Atardecer", "Una foto pintada con pinceles y filtros"),
                            ] {
                                if !modes.contains(&which) {
                                    continue;
                                }
                                let (r, resp) = ui.allocate_exact_size(Vec2::new(200.0, 150.0), Sense::click());
                                ui.painter().rect_filled(r, CornerRadius::same(10), if resp.hovered() { pal.hover } else { pal.panel });
                                ui.painter().rect_stroke(r, CornerRadius::same(10), Stroke::new(1.0, pal.line), egui::StrokeKind::Inside);
                                crate::icons::paint(ui, which.icon(), Rect::from_center_size(egui::pos2(r.center().x, r.top() + 44.0), Vec2::splat(34.0)), pal.accent);
                                ui.painter().text(egui::pos2(r.center().x, r.top() + 88.0), Align2::CENTER_CENTER, title, crate::theme::semibold(13.0), pal.ink);
                                ui.painter().text(egui::pos2(r.center().x, r.top() + 108.0), Align2::CENTER_CENTER, which.name(), FontId::proportional(11.5), pal.accent);
                                let g = ui.painter().layout(sub.to_string(), FontId::proportional(11.0), pal.muted, r.width() - 24.0);
                                let gw = g.size().x;
                                ui.painter().galley(egui::pos2(r.center().x - gw / 2.0, r.top() + 120.0), g, pal.muted);
                                if resp.clicked() {
                                    sample = Some(which);
                                }
                            }
                        });
                    });
                }
                _ => {
                    // Formats: the mode's kinds of document and their presets.
                    let props_w = 290.0;
                    let center = Rect::from_min_max(main.min, egui::pos2(main.right() - props_w, main.bottom()));
                    let cats = categories(mode);
                    let chips = Rect::from_min_size(center.min + Vec2::new(18.0, 14.0), Vec2::new(center.width() - 36.0, 28.0));
                    let mut x = chips.left();
                    let mut y = chips.top();
                    for (i, c) in cats.iter().enumerate() {
                        let g = p.layout_no_wrap(c.to_string(), FontId::proportional(12.0), pal.ink);
                        let w = g.size().x + 22.0;
                        if x + w > chips.right() {
                            x = chips.left();
                            y += 30.0;
                        }
                        let r = Rect::from_min_size(egui::pos2(x, y), Vec2::new(w, 24.0));
                        let resp = ui.interact(r, ui.id().with(("start-cat", i)), Sense::click());
                        let on = st.category == i;
                        p.rect_filled(r, CornerRadius::same(12), if on { pal.accent } else if resp.hovered() { pal.hover } else { pal.field });
                        if !on {
                            p.rect_stroke(r, CornerRadius::same(12), Stroke::new(1.0, pal.line), egui::StrokeKind::Inside);
                        }
                        p.text(r.center(), Align2::CENTER_CENTER, *c, FontId::proportional(12.0), if on { Color32::WHITE } else { pal.ink });
                        if resp.clicked() {
                            st.category = i;
                        }
                        x += w + 6.0;
                    }
                    let list = presets(mode, st.category.min(cats.len() - 1));
                    let grid = Rect::from_min_max(egui::pos2(center.left() + 12.0, y + 36.0), egui::pos2(center.right() - 8.0, center.bottom() - 10.0));
                    ui.scope_builder(egui::UiBuilder::new().max_rect(grid), |ui| {
                        egui::ScrollArea::vertical().id_salt(("start-presets", mode.idx(), st.category)).auto_shrink(false).show(ui, |ui| {
                            ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);
                            let card = Vec2::new(122.0, 128.0);
                            let per_row = ((ui.available_width() + 8.0) / (card.x + 8.0)).floor().max(1.0) as usize;
                            for row in list.chunks(per_row) {
                                ui.horizontal(|ui| {
                                    for pr in row {
                                        let (r, resp) = ui.allocate_exact_size(card, Sense::click());
                                        // The chosen format stays chosen when it's turned (Orientación);
                                        // its card shows it as it will be made.
                                        let same = |w: f64, h: f64| (w - pr.w).abs() < 0.5 && (h - pr.h).abs() < 0.5;
                                        let on = st.preset == pr.name && (same(st.w, st.h) || same(st.h, st.w));
                                        let (pw, ph) = if on { (st.w, st.h) } else { (pr.w, pr.h) };
                                        let fill = if on { pal.accent_soft } else if resp.hovered() { pal.hover } else { Color32::TRANSPARENT };
                                        ui.painter().rect_filled(r, CornerRadius::same(10), fill);
                                        if on {
                                            ui.painter().rect_stroke(r, CornerRadius::same(10), Stroke::new(1.5, pal.accent), egui::StrokeKind::Inside);
                                        }
                                        let thumb = Rect::from_min_size(r.min + Vec2::new(14.0, 10.0), Vec2::new(r.width() - 28.0, 70.0));
                                        paint_page_thumb(ui.painter(), thumb, pw, ph, mode == Persona::Layout, &pal);
                                        ui.painter().text(egui::pos2(r.center().x, r.top() + 96.0), Align2::CENTER_CENTER, pr.name, crate::theme::semibold(11.5), pal.ink);
                                        ui.painter().text(egui::pos2(r.center().x, r.top() + 113.0), Align2::CENTER_CENTER, size_text(pw, ph, pr.unit, pr.dpi), FontId::proportional(10.5), pal.muted);
                                        if resp.clicked() && !on {
                                            apply_preset(st, pr);
                                        }
                                        if resp.double_clicked() {
                                            if !on {
                                                apply_preset(st, pr);
                                            }
                                            create = true;
                                        }
                                    }
                                });
                            }
                        });
                    });
                    // Properties of the document to create.
                    let props = Rect::from_min_max(egui::pos2(main.right() - props_w, main.top()), main.max);
                    p.rect_filled(props, CornerRadius { se: 14, ..Default::default() }, pal.panel);
                    p.line_segment([props.left_top(), props.left_bottom()], Stroke::new(1.0, pal.line));
                    ui.scope_builder(egui::UiBuilder::new().max_rect(props.shrink2(Vec2::new(16.0, 14.0))), |ui| {
                        create |= self.start_properties(ui, st, mode);
                    });
                }
            }
        });
        let cancel_id = egui::Id::new("start-cancel");
        if ctx.data(|d| d.get_temp::<bool>(cancel_id)).unwrap_or(false) {
            ctx.data_mut(|d| d.remove::<bool>(cancel_id));
            close = true;
        }
        if mode != Persona::for_kind(st.kind) {
            let title = std::mem::take(&mut st.title);
            apply_mode(st, mode);
            st.title = title;
            self.set_persona(mode);
        }
        if open_dialog {
            // The files arrive when the window closes (app.rs); the start window closes then.
            self.ask_file(crate::app::FileWhat::Open { from_start: true });
        }
        if let Some(p) = open_recent {
            close |= self.open_path(&p);
        }
        if let Some(which) = sample {
            self.open_sample(which);
            close = true;
        }
        if create {
            let nd = NewDoc { title: if st.title.trim().is_empty() { "Sin título".into() } else { st.title.clone() }, kind: st.kind, w: st.w, h: st.h, pages: st.pages.max(1), facing: st.facing && st.kind == DocKind::Layout, margins: st.margins, columns: st.columns, gutter: st.gutter, bleed: st.bleed, dpi: st.dpi, unit: st.unit, color: st.color, profile: st.profile.clone(), transparent: st.transparent };
            let mut doc = crate::sample::new_document(&nd);
            // Font: a font, a Lienzo per glyph. Deck: a presentation (its views come after).
            if mode == Persona::Font {
                doc = crate::fontmode::new_font_document(&nd.title, crate::fontmode::SETS[0].1);
            }
            if mode == Persona::Deck {
                doc.deck = Some(Box::default());
            }
            doc.units = st.units;
            if let Some(af) = st.auto_frame.filter(|_| st.kind == DocKind::Layout) {
                crate::autoframe::install(&mut doc, af);
            }
            self.docs.push(DocTab::new(doc, None));
            self.active = self.docs.len() - 1;
            self.set_persona(Persona::for_kind(st.kind));
            close = true;
        }
        close
    }

    /// The properties column of the start window; true when "Crear" was pressed.
    fn start_properties(&mut self, ui: &mut egui::Ui, st: &mut NewDocState, mode: Persona) -> bool {
        let pal = self.pal;
        let mut create = false;
        let bottom = ui.max_rect().bottom();
        ui.label(RichText::new("Propiedades").font(crate::theme::semibold(14.0)).color(pal.ink));
        ui.label(RichText::new(if st.preset.is_empty() { "Tamaño personalizado".to_string() } else { st.preset.clone() }).size(12.0).color(pal.muted));
        ui.add_space(8.0);
        let before = (st.w, st.h);
        // On short windows the properties scroll and the buttons stay at the bottom, visible.
        let grid_h = (bottom - ui.cursor().top() - 40.0).max(80.0);
        egui::ScrollArea::vertical().id_salt("start-props-scroll").max_height(grid_h).auto_shrink([false, true]).show(ui, |ui| {
        // The fields take the room the column leaves after its names (never past its edge).
        let fw = (ui.available_width() - 96.0).clamp(110.0, 200.0);
        egui::Grid::new("start-props").num_columns(2).spacing([10.0, 7.0]).min_col_width(86.0).show(ui, |ui| {
            ui.label("Nombre");
            ui.add(egui::TextEdit::singleline(&mut st.title).desired_width(fw));
            ui.end_row();
            ui.label("Ancho");
            crate::dialogs_ui::unit_field(ui, &mut st.w, st.unit, st.dpi);
            ui.end_row();
            ui.label("Alto");
            crate::dialogs_ui::unit_field(ui, &mut st.h, st.unit, st.dpi);
            ui.end_row();
            ui.label("Orientación").tip("Lienzo vertical o apaisado: intercambia el ancho y el alto");
            let mut landscape = st.w > st.h;
            let was = landscape;
            crate::theme::segmented(ui, &pal, &mut landscape, &[(false, "icon:lienzo-vertical"), (true, "icon:lienzo-apaisado")], 80.0);
            if landscape != was {
                std::mem::swap(&mut st.w, &mut st.h);
            }
            ui.end_row();
        });
        // The document's units, General, Trazo and Texto, in one row as wide as the column.
        ui.add_space(2.0);
        ui.label("Unidades");
        crate::dialogs_ui::units_row(ui, &pal, "start-units", &mut st.unit, &mut st.units, ui.available_width() - 4.0);
        ui.add_space(4.0);
        egui::Grid::new("start-props-2").num_columns(2).spacing([10.0, 7.0]).min_col_width(86.0).show(ui, |ui| {
            ui.label("Resolución");
            crate::theme::num_field!(ui, &mut st.dpi, 36.0..=1200.0, ui.add(crate::units::Num::new(&mut st.dpi).range(36.0..=1200.0).speed(1.0).suffix(" ppp")));
            ui.end_row();
            // The colour mode (RGB, CMYK, LAB, grey, HDR) and its profile, Affinity's way: the
            // profiles listed are the ones that suit the mode.
            ui.label("Color");
            let was = st.color;
            crate::theme::segmented(ui, &pal, &mut st.color, &ColorMode::ALL, fw);
            if st.color != was || !st.profile.as_deref().is_some_and(|p| crate::icc::suits(p, st.color)) {
                st.profile = crate::icc::default_for(st.color);
            }
            ui.end_row();
            ui.label("Perfil");
            crate::colorui::profile_combo(ui, &pal, "start-profile", st.color, &mut st.profile, fw);
            ui.end_row();
            match mode {
                Persona::Layout | Persona::Table | Persona::Pack => {
                    ui.label("Lienzos");
                    crate::theme::num_field!(ui, &mut st.pages, 1..=999, ui.add(crate::units::Num::new(&mut st.pages).range(1..=999)));
                    ui.end_row();
                    ui.label("");
                    crate::theme::checkbox(ui, &mut st.facing, "Lienzos enfrentados");
                    ui.end_row();
                    ui.label("Márgenes");
                    crate::dialogs_ui::unit_field(ui, &mut st.margins, st.unit, st.dpi);
                    ui.end_row();
                    ui.label("Columnas");
                    crate::theme::num_field!(ui, &mut st.columns, 1..=12, ui.add(crate::units::Num::new(&mut st.columns).range(1..=12)));
                    ui.end_row();
                    ui.label("Medianil");
                    crate::dialogs_ui::unit_field(ui, &mut st.gutter, st.unit, st.dpi);
                    ui.end_row();
                    ui.label("Sangrado");
                    crate::dialogs_ui::unit_field(ui, &mut st.bleed, st.unit, st.dpi);
                    ui.end_row();
                    // Form: a text frame on every Lienzo, linked, that adds Lienzos for its text.
                    if mode == Persona::Layout {
                        let mut on = st.auto_frame.is_some();
                        ui.label("");
                        if crate::theme::checkbox(ui, &mut on, "Marco de texto automático").tip("Un marco de texto en cada Lienzo, dentro de los márgenes y enlazado con el siguiente: el texto que no cabe crea los Lienzos que hagan falta").changed() {
                            st.auto_frame = on.then(crate::autoframe::AutoFrame::default);
                        }
                        ui.end_row();
                        if let Some(af) = &mut st.auto_frame {
                            ui.label("Columnas");
                            crate::theme::num_field!(ui, &mut af.columns, 1..=12, ui.add(crate::units::Num::new(&mut af.columns).range(1..=12))).tip("Columnas del marco de texto automático");
                            ui.end_row();
                            ui.label("Medianil").tip("Espacio entre las columnas del marco");
                            crate::dialogs_ui::unit_field(ui, &mut af.gutter, st.unit, st.dpi);
                            ui.end_row();
                            ui.label("Margen interno").tip("Espacio entre el borde del marco y su texto");
                            crate::dialogs_ui::unit_field(ui, &mut af.inset, st.unit, st.dpi);
                            ui.end_row();
                        }
                    }
                }
                Persona::Vector | Persona::Trace | Persona::Graph | Persona::Chart | Persona::Stitch | Persona::Code | Persona::Math | Persona::Ai | Persona::Font | Persona::Deck => {
                    ui.label("Lienzos");
                    crate::theme::num_field!(ui, &mut st.pages, 1..=99, ui.add(crate::units::Num::new(&mut st.pages).range(1..=99)));
                    ui.end_row();
                    ui.label("Sangrado");
                    crate::dialogs_ui::unit_field(ui, &mut st.bleed, st.unit, st.dpi);
                    ui.end_row();
                    ui.label("");
                    crate::theme::checkbox(ui, &mut st.transparent, "Fondo transparente");
                    ui.end_row();
                }
                Persona::Pixel => {
                    ui.label("Píxeles");
                    ui.label(RichText::new(size_text(st.w, st.h, Unit::Px, st.dpi)).color(pal.muted));
                    ui.end_row();
                    ui.label("");
                    crate::theme::checkbox(ui, &mut st.transparent, "Fondo transparente");
                    ui.end_row();
                }
            }
        });
        });
        if (st.w, st.h) != before && !(st.w == before.1 && st.h == before.0) {
            st.preset.clear();
        }
        // The buttons stay at the bottom of the column.
        let room = bottom - ui.cursor().top() - 30.0;
        if room > 0.0 {
            ui.add_space(room);
        }
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add(egui::Button::new(RichText::new("Crear").color(Color32::WHITE)).fill(pal.accent).min_size(Vec2::new(96.0, 26.0))).tip("Crea el documento (doble clic en un formato también)").clicked() {
                    create = true;
                }
                if ui.add(egui::Button::new("Cancelar").min_size(Vec2::new(86.0, 26.0))).clicked() {
                    ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("start-cancel"), true));
                }
            });
        });
        create
    }
}
