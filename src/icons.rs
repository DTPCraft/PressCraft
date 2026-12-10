//! Interface icons: the Lucide line icons the ArtCraft apps use (assets/icons, ISC licence),
//! drawn from their SVG files with resvg at the size and screen density they are shown at, white,
//! and tinted when painted (like template images on macOS). Also PressCraft's own app icon.

use eframe::egui::{self, Color32, Pos2, Rect, TextureHandle, Ui};
use std::cell::RefCell;
use std::collections::HashMap;

include!(concat!(env!("OUT_DIR"), "/icons_table.rs"));

pub const APP_ICON_SVG: &str = include_str!("../assets/presscraft-icon.svg");

thread_local! {
    static CACHE: RefCell<HashMap<(String, u32), Option<TextureHandle>>> = RefCell::new(HashMap::new());
}

/// Pack's later kinds of package, drawn in the line of assets/icons/pack-*.svg (24 units, 1.75
/// strokes, round ends).
macro_rules! pack_icon {
    ($($el:expr),+) => {
        concat!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"24\" height=\"24\" viewBox=\"0 0 24 24\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"1.75\" stroke-linecap=\"round\" stroke-linejoin=\"round\">", $($el),+, "</svg>")
    };
}

pub(crate) const PACK_ICONS: &[(&str, &str)] = &[
    // A bottom that opens out by itself: four flaps turning round its middle.
    ("pack-autobottom", pack_icon!("<path d=\"M4 4h16v16H4z\"/>", "<path d=\"M4 4l8.5 6M20 4l-6 8.5M20 20l-8.5-6M4 20l6-8.5\"/>")),
    // A 1-2-3 bottom: side flaps slanting in and a tongue locking into a notch.
    ("pack-snapbottom", pack_icon!("<path d=\"M4 4h16v16H4z\"/>", "<path d=\"M4 13h4.5v-3h7v3H20\"/>", "<path d=\"M4 4l4 4M20 4l-4 4\"/>")),
    // A carton with its four flaps open.
    ("pack-slotted", pack_icon!("<path d=\"M5 10h14v11H5z\"/>", "<path d=\"M5 10 2 6M19 10l3-4\"/>", "<path d=\"M7.5 10 9 5h6l1.5 5\"/>")),
    // A mailer open, its lid standing up at the back.
    ("pack-rollmailer", pack_icon!("<path d=\"M3 13h13v8H3z\"/>", "<path d=\"M16 13l5-3v8l-5 3\"/>", "<path d=\"M3 13l5-3h13\"/>", "<path d=\"M8 10V3h13v7\"/>")),
    // A box with a handle on top.
    ("pack-handle", pack_icon!("<path d=\"M4 12h16v9H4z\"/>", "<path d=\"M4 12l4-3h8l4 3\"/>", "<path d=\"M9 9V3h6v6\"/>", "<path d=\"M10.75 5.5h2.5\"/>")),
    // A box hanging from its tab.
    ("pack-hanging", pack_icon!("<path d=\"M6 9h12v12H6z\"/>", "<path d=\"M8.5 9V3h7v6\"/>", "<path d=\"M10.5 6h3\"/>", "<path d=\"M12 6V4.8\"/>")),
    // A counter display: low front, sloping sides, tall back.
    ("pack-display", pack_icon!("<path d=\"M3 16h12v5H3z\"/>", "<path d=\"M15 21l6-4V3l-6 13\"/>", "<path d=\"M3 16 9 3h12\"/>")),
    // A cone cut short (a cup).
    ("pack-cone", pack_icon!("<ellipse cx=\"12\" cy=\"5\" rx=\"7\" ry=\"2\"/>", "<path d=\"M5 5l3 14.5M19 5l-3 14.5\"/>", "<path d=\"M8 19.5a4 1.3 0 0 0 8 0\"/>")),
    // A slice of cake.
    ("pack-cake", pack_icon!("<path d=\"M3 11 18 5l3 4z\"/>", "<path d=\"M3 11v6l18-4V9\"/>", "<path d=\"M18 5v4\"/>")),
    // A gem.
    ("pack-gem", pack_icon!("<path d=\"M7 3h10l4 6-9 12L3 9z\"/>", "<path d=\"M3 9h18\"/>", "<path d=\"M12 21 8.5 9 10 3M12 21l3.5-12L14 3\"/>")),
    // A base with its walls fallen open.
    ("pack-exploding", pack_icon!("<path d=\"M9 9h6v6H9z\"/>", "<path d=\"M9 9 7.5 3h9L15 9M15 9l6-1.5v9L15 15M15 15l1.5 6h-9L9 15M9 15l-6 1.5v-9L9 9\"/>")),
    // A shopping bag with a cord handle.
    ("pack-shopbag", pack_icon!("<path d=\"M4 9h16v12H4z\"/>", "<path d=\"M4 12.5h16\"/>", "<path d=\"M8.5 11V7.5a3.5 3.5 0 0 1 7 0V11\"/>")),
];

fn svg_source(name: &str) -> Option<String> {
    let s = ICONS.iter().chain(PACK_ICONS.iter()).find(|(n, _)| *n == name)?.1;
    // White strokes, a touch thinner than Lucide's 2 px for a calmer, Apple-like line.
    Some(s.replace("currentColor", "#ffffff").replace("stroke-width=\"2\"", "stroke-width=\"1.8\""))
}

pub fn rasterize(svg: &str, px: u32) -> Option<resvg::tiny_skia::Pixmap> {
    let opt = resvg::usvg::Options::default();
    let tree = resvg::usvg::Tree::from_str(svg, &opt).ok()?;
    let size = tree.size();
    let scale = px as f32 / size.width().max(size.height());
    let mut pm = resvg::tiny_skia::Pixmap::new(px, px)?;
    resvg::render(&tree, resvg::tiny_skia::Transform::from_scale(scale, scale), &mut pm.as_mut());
    Some(pm)
}

fn texture(ctx: &egui::Context, name: &str, px: u32) -> Option<TextureHandle> {
    let key = (name.to_string(), px);
    if let Some(t) = CACHE.with(|c| c.borrow().get(&key).cloned()) {
        return t;
    }
    let made = if let Some(kind) = crate::model::ShapeKind::from_icon(name) {
        shape_icon(kind, px).map(|data| {
            let img = egui::ColorImage::from_rgba_premultiplied([px as usize, px as usize], &data);
            ctx.load_texture(format!("icon-{name}-{px}"), img, egui::TextureOptions::LINEAR)
        })
    } else {
        svg_source(name).and_then(|svg| rasterize(&svg, px)).map(|pm| {
            let img = egui::ColorImage::from_rgba_premultiplied([px as usize, px as usize], pm.data());
            ctx.load_texture(format!("icon-{name}-{px}"), img, egui::TextureOptions::LINEAR)
        })
    };
    CACHE.with(|c| c.borrow_mut().insert(key, made.clone()));
    made
}

/// A shape tool's icon: the shape's own outline, drawn as a line icon in Lucide's proportions
/// (a 24-unit box with a margin and a 1.8-unit line), so the icon is always the shape it makes.
fn shape_icon(kind: crate::model::ShapeKind, px: u32) -> Option<Vec<u8>> {
    use crate::model::ShapeKind as K;
    let a = match kind {
        K::Spiral => 2.4,
        K::Cog => 8.0,
        K::Cloud => 6.0,
        K::Burst => 10.0,
        k => k.default_param(),
    };
    let path = kind.unit_path(a);
    let u = px as f64 / 24.0;
    // Wide or tall shapes keep a squarish look inside the icon.
    let (w, h) = match kind {
        K::Arrow | K::DoubleArrow | K::FlowProcess | K::FlowTerminator | K::FlowData | K::FlowDocument | K::FlowPredefined | K::FlowManualInput | K::FlowPreparation | K::FlowDelay | K::FlowManualOp | K::FlowDisplay => (19.0, 14.0),
        K::Callout | K::CalloutRound | K::CalloutCloud | K::Cloud => (19.0, 16.0),
        K::FlowDatabase => (15.0, 19.0),
        _ => (18.0, 18.0),
    };
    let m = kurbo::Affine::scale(u) * kurbo::Affine::translate(((24.0 - w) / 2.0, (24.0 - h) / 2.0)) * kurbo::Affine::scale_non_uniform(w, h);
    let mut p = path.clone();
    p.apply_affine(m);
    let sp = crate::render::to_skia_path(&p)?;
    let mut pm = tiny_skia::Pixmap::new(px, px)?;
    let mut paint = tiny_skia::Paint { anti_alias: true, ..Default::default() };
    paint.set_color(tiny_skia::Color::WHITE);
    let stroke = tiny_skia::Stroke { width: (1.8 * u) as f32, line_cap: tiny_skia::LineCap::Round, line_join: tiny_skia::LineJoin::Round, ..Default::default() };
    pm.stroke_path(&sp, &paint, &stroke, tiny_skia::Transform::identity(), None);
    Some(pm.data().to_vec())
}

pub fn exists(name: &str) -> bool {
    ICONS.iter().any(|(n, _)| *n == name) || PACK_ICONS.iter().any(|(n, _)| *n == name) || crate::model::ShapeKind::from_icon(name).is_some()
}

/// Paints icon `name` filling `rect`, tinted with `color`.
pub fn paint(ui: &Ui, name: &str, rect: Rect, color: Color32) {
    paint_with(ui.painter(), ui.ctx(), name, rect, color);
}

pub fn paint_with(p: &egui::Painter, ctx: &egui::Context, name: &str, rect: Rect, color: Color32) {
    let ppp = ctx.pixels_per_point();
    let px = ((rect.width().max(rect.height())) * ppp).round().clamp(8.0, 256.0) as u32;
    if let Some(tex) = texture(ctx, name, px) {
        p.image(tex.id(), rect, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), color);
    }
}

/// PressCraft's icon as a texture (About window, start screen).
pub fn app_icon(ctx: &egui::Context, px: u32) -> Option<TextureHandle> {
    let key = ("__app".to_string(), px);
    if let Some(t) = CACHE.with(|c| c.borrow().get(&key).cloned()) {
        return t;
    }
    let made = rasterize(APP_ICON_SVG, px).map(|pm| {
        let img = egui::ColorImage::from_rgba_premultiplied([px as usize, px as usize], pm.data());
        ctx.load_texture("presscraft-icon", img, egui::TextureOptions::LINEAR)
    });
    CACHE.with(|c| c.borrow_mut().insert(key, made.clone()));
    made
}

/// The app's icon as PNG bytes, `px` wide.
fn icon_png(px: u32) -> Result<Vec<u8>, String> {
    use image::ImageEncoder as _;
    let pm = rasterize(APP_ICON_SVG, px).ok_or("no se pudo dibujar el icono")?;
    let rgba = pm.take_demultiplied();
    let mut out = vec![];
    image::codecs::png::PngEncoder::new(&mut out).write_image(&rgba, px, px, image::ExtendedColorType::Rgba8).map_err(|e| e.to_string())?;
    Ok(out)
}

/// The icon for iPhone and iPad: the same drawing filling the whole square, because iOS rounds
/// the corners itself and shows transparent pixels as black.
fn ios_icon_svg() -> String {
    APP_ICON_SVG.replacen(r#"viewBox="0 0 1024 1024""#, r#"viewBox="100 100 824 824""#, 1).replacen(r#"rx="186""#, r#"rx="0""#, 1)
}

/// The iPhone and iPad icon's pixels, `px` wide, without transparency (red, green, blue).
fn ios_icon_rgb(px: u32) -> Result<Vec<u8>, String> {
    let rgba = rasterize(&ios_icon_svg(), px).ok_or("no se pudo dibujar el icono")?.take_demultiplied();
    Ok(rgba.chunks_exact(4).flat_map(|p| [p[0], p[1], p[2]]).collect())
}

/// The app's icon at every size the installers use (`--write-icons <folder>`):
/// `presscraft-<n>.png` from 16 to 1024 pixels (Linux's icon theme), `presscraft.icns` (the Mac),
/// `presscraft.ico` from 16 to 256 (Windows: the small sizes as 32-bit bitmaps, which every
/// Windows tool reads, and 256 as PNG) and `presscraft-ios-1024.png` (iPhone and iPad: kept as
/// packaging/ipados/AppIcon-1024.png, since GitHub's iOS build has no PressCraft to draw it).
pub fn write_app_icons(dir: &std::path::Path) -> Result<(), String> {
    use image::ImageEncoder as _;
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    for px in [16, 32, 48, 64, 128, 256, 512, 1024] {
        std::fs::write(dir.join(format!("presscraft-{px}.png")), icon_png(px)?).map_err(|e| e.to_string())?;
    }
    let mut ios = vec![];
    image::codecs::png::PngEncoder::new(&mut ios).write_image(&ios_icon_rgb(1024)?, 1024, 1024, image::ExtendedColorType::Rgb8).map_err(|e| e.to_string())?;
    std::fs::write(dir.join("presscraft-ios-1024.png"), ios).map_err(|e| e.to_string())?;
    let sizes = [16u32, 24, 32, 48, 64, 128, 256];
    let mut images: Vec<Vec<u8>> = vec![];
    for &px in &sizes {
        if px == 256 {
            images.push(icon_png(px)?);
            continue;
        }
        let rgba = rasterize(APP_ICON_SVG, px).ok_or("no se pudo dibujar el icono")?.take_demultiplied();
        // BITMAPINFOHEADER (the height counts the colour rows and the mask's), the pixels in BGRA
        // from the bottom row up, then the 1-bit mask (empty: the alpha channel says it all).
        let mask_row = px.div_ceil(32) * 4;
        let mut b = vec![];
        for v in [40u32, px, px * 2] {
            b.extend(v.to_le_bytes());
        }
        b.extend(1u16.to_le_bytes());
        b.extend(32u16.to_le_bytes());
        for v in [0u32, px * px * 4 + mask_row * px, 0, 0, 0, 0] {
            b.extend(v.to_le_bytes());
        }
        for y in (0..px).rev() {
            for x in 0..px {
                let i = ((y * px + x) * 4) as usize;
                b.extend([rgba[i + 2], rgba[i + 1], rgba[i], rgba[i + 3]]);
            }
        }
        b.resize(b.len() + (mask_row * px) as usize, 0);
        images.push(b);
    }
    let mut ico = vec![];
    for v in [0u16, 1, sizes.len() as u16] {
        ico.extend(v.to_le_bytes());
    }
    let mut offset = 6 + 16 * sizes.len() as u32;
    for (px, data) in sizes.iter().zip(&images) {
        let d = if *px >= 256 { 0 } else { *px as u8 };
        ico.extend([d, d, 0, 0]);
        ico.extend(1u16.to_le_bytes());
        ico.extend(32u16.to_le_bytes());
        ico.extend((data.len() as u32).to_le_bytes());
        ico.extend(offset.to_le_bytes());
        offset += data.len() as u32;
    }
    for data in &images {
        ico.extend(data);
    }
    std::fs::write(dir.join("presscraft.ico"), ico).map_err(|e| e.to_string())?;
    // The Mac's .icns, written here because `iconutil` refuses every icon set on macOS 26: one PNG
    // per size, each under the code the Mac reads it by (16 to 512 points at 1× and 2×).
    let mut entries = vec![];
    for (code, px) in [(b"icp4", 16u32), (b"icp5", 32), (b"ic11", 32), (b"ic12", 64), (b"ic07", 128), (b"ic13", 256), (b"ic08", 256), (b"ic14", 512), (b"ic09", 512), (b"ic10", 1024)] {
        let png = icon_png(px)?;
        entries.extend(code);
        entries.extend((png.len() as u32 + 8).to_be_bytes());
        entries.extend(png);
    }
    let mut icns = b"icns".to_vec();
    icns.extend((entries.len() as u32 + 8).to_be_bytes());
    icns.extend(entries);
    std::fs::write(dir.join("presscraft.icns"), icns).map_err(|e| e.to_string())
}

/// The window icon (straight RGBA).
pub fn window_icon() -> egui::IconData {
    match rasterize(APP_ICON_SVG, 256) {
        Some(pm) => egui::IconData { rgba: pm.take_demultiplied(), width: 256, height: 256 },
        None => egui::IconData::default(),
    }
}

#[cfg(test)]
mod tests {
    /// packaging/ipados/AppIcon-1024.png (the iPhone and iPad icon) is the app's current icon.
    /// After changing assets/presscraft-icon.svg, write it again: `PressCraft --write-icons
    /// <carpeta>` and copy its presscraft-ios-1024.png there.
    #[test]
    fn ios_icon_is_the_current_one() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("packaging/ipados/AppIcon-1024.png");
        let kept = image::open(&path).expect("packaging/ipados/AppIcon-1024.png").to_rgb8();
        assert_eq!(kept.dimensions(), (1024, 1024));
        let now = super::ios_icon_rgb(1024).unwrap();
        let diff: u64 = kept.as_raw().iter().zip(&now).map(|(a, b)| a.abs_diff(*b) as u64).sum();
        let mean = diff as f64 / now.len() as f64;
        assert!(mean < 0.5, "packaging/ipados/AppIcon-1024.png no es el icono actual (diferencia media {mean:.2}): escríbelo otra vez con --write-icons");
    }
}
