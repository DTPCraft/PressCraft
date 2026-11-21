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

fn svg_source(name: &str) -> Option<String> {
    let s = ICONS.iter().find(|(n, _)| *n == name)?.1;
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
    ICONS.iter().any(|(n, _)| *n == name) || crate::model::ShapeKind::from_icon(name).is_some()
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

/// The window icon (straight RGBA).
pub fn window_icon() -> egui::IconData {
    match rasterize(APP_ICON_SVG, 256) {
        Some(pm) => egui::IconData { rgba: pm.take_demultiplied(), width: 256, height: 256 },
        None => egui::IconData::default(),
    }
}
