//! The export window (Archivo › Exportar…): the «Formato» list in sections (imgformats.rs's
//! GROUPS: Documento, Vector, Imagen, Icono, Otros mapas de bits), then only the chosen format's
//! options.

use crate::app::App;
use crate::dialogs::ExportState;
use crate::imgformats::{BmpDepth, PcxDepth, TiffCompression, ICNS_SIZES, ICO_SIZES};
use crate::menus::ExportKind;
use crate::theme::{Pal, Tip};
use eframe::egui::{self, RichText};

/// The width of the options' column.
const W: f32 = 250.0;

impl App {
    /// The export window; true when it should close.
    pub(crate) fn export_dialog(&mut self, ui: &mut egui::Ui, st: &mut ExportState, escape: bool) -> bool {
        let pal = self.pal;
        let now = ui.ctx().input(|i| i.time);
        let mut close = escape;
        ui.set_width(420.0);
        egui::Grid::new("export").num_columns(2).spacing([12.0, 8.0]).min_col_width(78.0).show(ui, |ui| {
            ui.label("Formato");
            format_list(ui, &pal, &mut st.kind);
            ui.end_row();
            options(ui, &pal, st);
        });
        ui.add_space(12.0);
        // An icon without any size has nothing to write.
        let ready = st.kind.unavailable().is_none()
            && match st.kind {
                ExportKind::Ico => !st.img.ico_sizes.is_empty(),
                ExportKind::Icns => !st.img.icns_sizes.is_empty(),
                _ => true,
            };
        ui.horizontal(|ui| {
            if crate::dialogs_ui::secondary(ui, "Cancelar") {
                close = true;
            }
            if ui.add_enabled_ui(ready, |ui| crate::dialogs_ui::primary(ui, &pal, "Exportar…")).inner {
                self.run_export(st.clone(), now);
                close = true;
            }
        });
        close
    }
}

/// «Formato»: every format under its group's title; one this system can't write is dimmed, its
/// pop-up help saying why.
fn format_list(ui: &mut egui::Ui, pal: &Pal, kind: &mut ExportKind) {
    let r = crate::theme::combo("export-format").width(W).height(640.0).selected_text(kind.name()).show_ui(ui, |ui| {
        for (g, (group, kinds)) in crate::imgformats::GROUPS.iter().enumerate() {
            if g > 0 {
                ui.add_space(4.0);
            }
            ui.label(RichText::new(*group).size(11.0).color(pal.muted));
            for &k in kinds.iter() {
                match k.unavailable() {
                    None => {
                        ui.selectable_value(kind, k, k.name()).tip(k.tip());
                    }
                    Some(why) => {
                        dimmed_tip(ui.add_enabled(false, egui::Button::selectable(false, k.name())), why);
                    }
                }
            }
        }
    });
    let id = r.response.id;
    r.response.tip(kind.tip());
    // PRESSCRAFT_TEST=export:<format>:list shows the list open (a check of its sections).
    if std::env::var("PRESSCRAFT_TEST").is_ok_and(|t| t.starts_with("export:") && t.ends_with(":list")) && !egui::ComboBox::is_open(ui.ctx(), id) {
        egui::Popup::open_id(ui.ctx(), id.with("popup"));
    }
}

/// The pop-up help of a dimmed control: why it can't act.
fn dimmed_tip(r: egui::Response, why: &str) -> egui::Response {
    if crate::theme::tips_hidden(&r.ctx) {
        // As theme's `tip`: look again once the pointer rests.
        if r.contains_pointer() {
            r.ctx.request_repaint_after_secs(crate::theme::TIP_DELAY + 0.05);
        }
        return r;
    }
    r.on_disabled_hover_text(why)
}

/// A row with a slider (`enabled` false: dimmed, `why` its help then).
#[allow(clippy::too_many_arguments)]
fn slider<N: egui::emath::Numeric>(ui: &mut egui::Ui, label: &str, v: &mut N, range: std::ops::RangeInclusive<N>, suffix: &str, tip: &str, enabled: bool, why: &str) {
    ui.label(label);
    let r = ui.add_enabled_ui(enabled, |ui| crate::theme::pslider_sized(ui, W, "", v, range, suffix, 0, false)).inner;
    if enabled {
        r.tip(tip);
    } else {
        dimmed_tip(r, why);
    }
    ui.end_row();
}

/// A row with a checkbox (`enabled` false: dimmed and off, `why` its help then).
fn check(ui: &mut egui::Ui, on: &mut bool, text: &str, tip: &str, enabled: bool, why: &str) {
    ui.label("");
    let mut v = *on && enabled;
    let r = ui.add_enabled(enabled, crate::theme::Check::new(&mut v, text));
    if enabled {
        *on = v;
        r.tip(tip);
    } else {
        dimmed_tip(r, why);
    }
    ui.end_row();
}

/// An icon's sizes, each a checkbox.
fn sizes(ui: &mut egui::Ui, chosen: &mut Vec<u32>, all: &[u32]) {
    ui.label("Tamaños");
    ui.horizontal_wrapped(|ui| {
        ui.set_max_width(W + 70.0);
        for &s in all {
            let mut on = chosen.contains(&s);
            if crate::theme::checkbox(ui, &mut on, s.to_string()).tip(format!("{s} × {s} píxeles")).changed() {
                chosen.retain(|&v| v != s);
                if on {
                    chosen.push(s);
                    chosen.sort_unstable();
                }
            }
        }
    });
    ui.end_row();
}

/// A vector format's options (vecexport.rs), as rows of the window's grid.
fn vector_options(ui: &mut egui::Ui, pal: &Pal, k: ExportKind, v: &mut crate::vecexport::VecOptions) {
    use crate::vecexport::{BoundsMode, CdrVersion, ColorMode, DxfUnits, DxfVersion, PltPens, PsLevel, Transparency};
    match k {
        ExportKind::Eps | ExportKind::Ps => {
            ui.label("PostScript");
            crate::theme::segmented(ui, pal, &mut v.ps_level, &[(PsLevel::Level2, "Nivel 2"), (PsLevel::Level3, "Nivel 3")], W);
            ui.end_row();
            ui.label("Color");
            crate::theme::segmented(ui, pal, &mut v.color, &[(ColorMode::Rgb, "RGB"), (ColorMode::Cmyk, "CMYK"), (ColorMode::Gray, "Gris")], W);
            ui.end_row();
            if k == ExportKind::Eps {
                ui.label("Límites");
                crate::theme::segmented(ui, pal, &mut v.bounds, &[(BoundsMode::Page, "Lienzo"), (BoundsMode::Objects, "Objetos")], W);
                ui.end_row();
                check(ui, &mut v.eps_preview, "Vista previa TIFF", "Para los programas que no leen PostScript", true, "");
            }
        }
        ExportKind::Cdr | ExportKind::Cmx => {
            if k == ExportKind::Cdr {
                ui.label("Versión");
                crate::theme::segmented(ui, pal, &mut v.cdr_version, &[(CdrVersion::X3, "X3"), (CdrVersion::X4, "X4"), (CdrVersion::X5, "X5")], W);
            } else {
                ui.label("Precisión");
                crate::theme::segmented(ui, pal, &mut v.cmx_32bit, &[(true, "32 bits"), (false, "16 bits")], W);
            }
            ui.end_row();
            if v.color == ColorMode::Gray {
                v.color = ColorMode::Cmyk;
            }
            ui.label("Color");
            crate::theme::segmented(ui, pal, &mut v.color, &[(ColorMode::Rgb, "RGB"), (ColorMode::Cmyk, "CMYK")], W);
            ui.end_row();
        }
        ExportKind::Wmf | ExportKind::Emf => {
            ui.label("Unidades");
            crate::theme::segmented(ui, pal, &mut v.metafile_units_per_inch, &[(1440, "1440 por pulgada"), (2540, "2540 por pulgada")], W);
            ui.end_row();
            check(ui, &mut v.metafile_pictures, "Imágenes", "Las imágenes del Lienzo, dentro del archivo", true, "");
            if k == ExportKind::Emf {
                check(ui, &mut v.emf_beziers, "Curvas Bézier", "Curvas exactas; sin ellas, tramos rectos", true, "");
            }
        }
        ExportKind::Dxf => {
            ui.label("Versión");
            crate::theme::segmented(ui, pal, &mut v.dxf_version, &[(DxfVersion::R12, "R12"), (DxfVersion::R2000, "2000"), (DxfVersion::R2004, "2004")], W);
            ui.end_row();
            ui.label("Unidades");
            crate::theme::segmented(ui, pal, &mut v.dxf_units, &[(DxfUnits::Mm, "mm"), (DxfUnits::In, "pulgadas"), (DxfUnits::Pt, "pt")], W);
            ui.end_row();
            let newer = v.dxf_version != DxfVersion::R12;
            check(ui, &mut v.dxf_layers, "Capas", "Una capa por cada grupo con nombre", true, "");
            check(ui, &mut v.dxf_splines, "Curvas como splines", "Curvas exactas en lugar de tramos rectos", newer, "La versión R12 no tiene splines");
            check(ui, &mut v.dxf_fills, "Rellenos", "Los rellenos como sombreados sólidos, además de los contornos", newer, "La versión R12 no tiene sombreados");
            check(ui, &mut v.dxf_true_color, "Colores exactos", "Además del color más cercano de la paleta del formato", v.dxf_version == DxfVersion::R2004, "Solo en la versión 2004");
        }
        ExportKind::Plt => {
            ui.label("Plumas");
            let mut by_color = matches!(v.plt_pens, PltPens::ByColor);
            crate::theme::segmented(ui, pal, &mut by_color, &[(true, "Una por color"), (false, "Una sola")], W);
            ui.end_row();
            v.plt_pens = if by_color {
                PltPens::ByColor
            } else {
                match v.plt_pens {
                    PltPens::Single(n) => PltPens::Single(n),
                    PltPens::ByColor => PltPens::Single(1),
                }
            };
            check(ui, &mut v.plt_outlines_only, "Solo contornos", "Los rellenos se trazan por su contorno", true, "");
            check(ui, &mut v.plt_close_paths, "Cerrar los trazados", "Los trazados abiertos de un relleno vuelven a su inicio", true, "");
        }
        _ => {}
    }
    // How far curves made of straight pieces may stray (WMF, DXF and PLT lines, bands of gradients).
    ui.label("Tolerancia");
    crate::theme::pslider_sized(ui, W, "", &mut v.tolerance, 0.01..=1.0, " pt", 2, false).tip("Lo que una curva hecha de tramos rectos puede apartarse de la real");
    ui.end_row();
    // Transparency: blended over white, or the transparent parts as a picture.
    if !matches!(k, ExportKind::Dxf | ExportKind::Plt) {
        ui.label("Transparencia");
        crate::theme::segmented(ui, pal, &mut v.transparency, &[(Transparency::Flatten, "Aplanar"), (Transparency::Rasterize, "Como imagen")], W);
        ui.end_row();
        let raster = v.transparency == Transparency::Rasterize;
        slider(ui, "Resolución", &mut v.raster_dpi, 72.0..=600.0, " ppp", "La de las partes transparentes hechas imagen", raster, "Solo con «Como imagen»");
    }
}

/// The chosen format's options, as rows of the window's grid.
fn options(ui: &mut egui::Ui, pal: &Pal, st: &mut ExportState) {
    let k = st.kind;
    // Icons are measured by their sizes in pixels; vector formats have their own options.
    if k != ExportKind::Svg && !k.is_icon() && k != ExportKind::Ai && k.vector().is_none() {
        ui.label("Resolución");
        ui.horizontal(|ui| {
            for v in [72.0, 150.0, 300.0] {
                if ui.selectable_label(st.dpi == v, format!("{v:.0}")).clicked() {
                    st.dpi = v;
                }
            }
            crate::theme::num_field!(ui, &mut st.dpi, 36.0..=1200.0, ui.add(crate::units::Num::new(&mut st.dpi).range(36.0..=1200.0).suffix(" ppp")));
        });
        ui.end_row();
    }
    ui.label("Lienzos");
    ui.horizontal(|ui| {
        ui.radio_value(&mut st.all_pages, true, "Todos");
        ui.radio_value(&mut st.all_pages, false, "Solo el actual");
    });
    ui.end_row();
    let o = &mut st.img;
    match k {
        ExportKind::Pdf => check(ui, &mut st.keep_editing, "Conservar la edición en PressCraft", "El PDF lleva también el documento editable, como al guardar.", true, ""),
        ExportKind::Ai => check(ui, &mut st.keep_editing, "Conservar la edición en PressCraft", "El archivo lleva también el documento editable, como al guardar.", true, ""),
        ExportKind::Eps | ExportKind::Ps | ExportKind::Cdr | ExportKind::Cmx | ExportKind::Wmf | ExportKind::Emf | ExportKind::Dxf | ExportKind::Plt => vector_options(ui, pal, k, &mut st.vec),
        ExportKind::Svg | ExportKind::Pict => {}
        ExportKind::Png => {
            ui.label("Compresión");
            crate::theme::segmented(ui, pal, &mut o.png_level, &[(0, "Rápida"), (1, "Normal"), (2, "Máxima")], W);
            ui.end_row();
        }
        ExportKind::Jpeg => slider(ui, "Calidad", &mut st.quality, 10..=100, " %", "Más calidad: archivos más grandes", true, ""),
        ExportKind::Heif => slider(ui, "Calidad", &mut o.heif_quality, 10..=100, " %", "Más calidad: archivos más grandes", true, ""),
        ExportKind::WebP => {
            check(ui, &mut o.webp_lossless, "Sin pérdida", "Cada píxel exacto; archivos más grandes", true, "");
            let lossy = !o.webp_lossless;
            slider(ui, "Calidad", &mut o.webp_quality, 10..=100, " %", "Más calidad: archivos más grandes", lossy, "Sin pérdida no tiene calidad que elegir");
        }
        ExportKind::Avif => {
            slider(ui, "Calidad", &mut o.avif_quality, 10..=100, " %", "Más calidad: archivos más grandes", true, "");
            slider(ui, "Velocidad", &mut o.avif_speed, 1..=10, "", "Más lenta: archivos más pequeños", true, "");
        }
        ExportKind::Jxl => slider(ui, "Esfuerzo", &mut o.jxl_effort, 1..=9, "", "Sin pérdida. Más esfuerzo: archivos algo más pequeños", true, ""),
        ExportKind::Tiff => {
            ui.label("Compresión");
            crate::theme::segmented(ui, pal, &mut o.tiff, &[(TiffCompression::None, "Ninguna"), (TiffCompression::Lzw, "LZW"), (TiffCompression::Deflate, "ZIP"), (TiffCompression::PackBits, "PackBits")], W);
            ui.end_row();
        }
        ExportKind::Gif => {
            slider(ui, "Colores", &mut o.gif_colors, 2..=256, "", "Menos colores: archivos más pequeños", true, "");
            check(ui, &mut o.gif_dither, "Tramado", "Mezcla con puntos los colores que faltan", true, "");
        }
        ExportKind::Bmp => {
            ui.label("Profundidad");
            crate::theme::segmented(ui, pal, &mut o.bmp, &[(BmpDepth::Indexed8, "8 bits"), (BmpDepth::Rgb24, "24 bits"), (BmpDepth::Rgba32, "32 bits")], W);
            ui.end_row();
            let eight = o.bmp == BmpDepth::Indexed8;
            check(ui, &mut o.bmp_rle, "Compresión RLE", "Archivos más pequeños", eight, "Solo a 8 bits (256 colores)");
        }
        ExportKind::Tga => check(ui, &mut o.tga_rle, "Compresión RLE", "Archivos más pequeños", true, ""),
        ExportKind::Pcx => {
            ui.label("Colores");
            crate::theme::segmented(ui, pal, &mut o.pcx, &[(PcxDepth::Rgb24, "Millones (24 bits)"), (PcxDepth::Indexed8, "256 (8 bits)")], W);
            ui.end_row();
        }
        ExportKind::Wbmp => {
            ui.label("Blanco y negro");
            crate::theme::segmented(ui, pal, &mut o.wbmp_dither, &[(false, "Umbral"), (true, "Tramado")], W);
            ui.end_row();
            let threshold = !o.wbmp_dither;
            slider(ui, "Umbral", &mut o.wbmp_threshold, 1..=254, "", "Los grises más claros quedan blancos", threshold, "El tramado no usa umbral");
        }
        ExportKind::Ico => {
            sizes(ui, &mut o.ico_sizes, &ICO_SIZES);
            check(ui, &mut o.ico_png, "Todos los tamaños en PNG", "Archivos más pequeños, que los sistemas antiguos no leen", true, "");
        }
        ExportKind::Icns => sizes(ui, &mut o.icns_sizes, &ICNS_SIZES),
    }
    // Transparency, where the format keeps it (with these options).
    if k.has_alpha() {
        let can = k.alpha(&st.img);
        let tip = if k == ExportKind::Gif { "Lo transparente toma un color de la paleta que no se ve" } else { "Sin el blanco del Lienzo" };
        check(ui, &mut st.transparent, "Fondo transparente", tip, can, "Solo a 32 bits");
    }
}
