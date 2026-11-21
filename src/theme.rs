//! PressCraft's look: the same family as FontCraft (the person's font manager) — the system font,
//! macOS colours for the light and dark look, floating rounded cards with a soft shadow and a
//! hairline edge, neutral grey selections — and the controls a creative app needs (icon buttons,
//! segmented controls, compact number fields, colour chips) drawn to Apple's guidelines.

use eframe::egui::{self, Align2, Color32, CornerRadius, FontFamily, FontId, Pos2, Rect, Response, Sense, Shadow, Stroke, Ui, Vec2};

#[derive(Clone, Copy, PartialEq)]
pub struct Pal {
    pub dark: bool,
    pub accent: Color32,
    pub accent_soft: Color32,
    pub ink: Color32,
    pub muted: Color32,
    pub faint: Color32,
    pub line: Color32,
    /// The window background (toolbar, status bar, behind the cards).
    pub panel: Color32,
    /// The floating cards (tools, studio panels).
    pub card: Color32,
    pub hover: Color32,
    /// Selected rows and tools: neutral grey, as Finder and FontCraft show their selection.
    pub sel: Color32,
    pub field: Color32,
    /// Behind the pages.
    pub pasteboard: Color32,
    pub warn: Color32,
    pub ok: Color32,
}

fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()))
}

impl Pal {
    pub fn new(dark: bool) -> Pal {
        if dark {
            // macOS dark: content #1E1E1E, labels white 85 % / 55 %, separators white 10 %.
            let panel = Color32::from_rgb(0x1E, 0x1E, 0x1F);
            let accent = Color32::from_rgb(0x0A, 0x84, 0xFF);
            Pal {
                dark,
                accent,
                accent_soft: mix(panel, accent, 0.30),
                ink: Color32::from_rgb(0xE2, 0xE2, 0xE4),
                muted: Color32::from_rgb(0x9A, 0x9A, 0xA0),
                faint: Color32::from_rgb(0x62, 0x62, 0x68),
                line: Color32::from_rgb(0x34, 0x34, 0x37),
                panel,
                card: mix(panel, Color32::WHITE, 0.055),
                hover: mix(panel, Color32::WHITE, 0.10),
                sel: mix(panel, Color32::WHITE, 0.17),
                field: Color32::from_rgb(0x1F, 0x1F, 0x22),
                pasteboard: Color32::from_rgb(0x2E, 0x2E, 0x31),
                warn: Color32::from_rgb(0xE8, 0x9A, 0x5A),
                ok: Color32::from_rgb(0x32, 0xD1, 0x5A),
            }
        } else {
            let panel = Color32::from_rgb(0xF4, 0xF4, 0xF6);
            let accent = Color32::from_rgb(0x00, 0x7A, 0xFF);
            Pal {
                dark,
                accent,
                accent_soft: mix(panel, accent, 0.16),
                ink: Color32::from_rgb(0x1D, 0x1D, 0x1F),
                muted: Color32::from_rgb(0x6E, 0x6E, 0x73),
                faint: Color32::from_rgb(0xAE, 0xAE, 0xB2),
                line: Color32::from_rgb(0xD9, 0xD9, 0xDE),
                panel,
                card: Color32::from_rgb(0xFF, 0xFF, 0xFF),
                hover: Color32::from_rgb(0xEA, 0xEA, 0xEE),
                sel: Color32::from_rgb(0xDE, 0xDE, 0xE3),
                field: Color32::WHITE,
                pasteboard: Color32::from_rgb(0xC9, 0xC9, 0xCE),
                warn: Color32::from_rgb(0xC0, 0x6A, 0x2B),
                ok: Color32::from_rgb(0x1E, 0x9E, 0x45),
            }
        }
    }

    pub fn visuals(&self) -> egui::Visuals {
        let mut v = if self.dark { egui::Visuals::dark() } else { egui::Visuals::light() };
        v.panel_fill = self.panel;
        v.window_fill = self.card;
        v.window_stroke = Stroke::new(1.0, self.line);
        v.window_corner_radius = CornerRadius::same(12);
        v.menu_corner_radius = CornerRadius::same(8);
        // Text fields sit a little below the card, with a hairline edge that is always visible;
        // the field being typed in gets a soft accent ring instead of a white outline (the same
        // colour marks selected text and chosen list rows, with readable text on it).
        v.extreme_bg_color = self.field;
        v.text_edit_bg_color = Some(self.field);
        v.faint_bg_color = self.hover;
        let focus = if self.dark { Color32::from_rgb(0x4C, 0x9A, 0xF5) } else { Color32::from_rgb(0x00, 0x62, 0xDB) };
        v.selection.bg_fill = if self.dark { mix(self.card, self.accent, 0.24) } else { mix(Color32::WHITE, self.accent, 0.20) };
        v.selection.stroke = Stroke::new(1.0, focus);
        v.hyperlink_color = self.accent;
        v.slider_trailing_fill = true;
        v.handle_shape = egui::style::HandleShape::Circle;
        v.window_shadow = Shadow { offset: [0, 8], blur: 28, spread: 0, color: Color32::from_black_alpha(if self.dark { 120 } else { 45 }) };
        v.popup_shadow = Shadow { offset: [0, 4], blur: 16, spread: 0, color: Color32::from_black_alpha(if self.dark { 110 } else { 40 }) };
        // Buttons and number fields: a quiet fill with an edge that reads in the dark look.
        let (fill, hover, press, border, border_hover) = if self.dark {
            (Color32::from_rgb(0x38, 0x38, 0x3D), Color32::from_rgb(0x42, 0x42, 0x47), Color32::from_rgb(0x4A, 0x4A, 0x50), Color32::from_rgb(0x55, 0x55, 0x5B), Color32::from_rgb(0x68, 0x68, 0x6F))
        } else {
            (Color32::WHITE, Color32::from_rgb(0xF6, 0xF6, 0xF8), Color32::from_rgb(0xE8, 0xE8, 0xEC), Color32::from_rgb(0xC4, 0xC4, 0xCA), Color32::from_rgb(0xAE, 0xAE, 0xB5))
        };
        for (w, f, b) in [(&mut v.widgets.inactive, fill, border), (&mut v.widgets.hovered, hover, border_hover), (&mut v.widgets.active, press, focus), (&mut v.widgets.open, press, border_hover)] {
            w.weak_bg_fill = f;
            w.bg_fill = f;
            w.bg_stroke = Stroke::new(1.0, b);
            w.corner_radius = CornerRadius::same(6);
            w.expansion = 0.0;
            w.fg_stroke = Stroke::new(1.0, self.ink);
        }
        v.widgets.inactive.bg_fill = if self.dark { Color32::from_rgb(0x3A, 0x3A, 0x3F) } else { Color32::from_rgb(0xDC, 0xDC, 0xE0) };
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, self.line);
        v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, self.ink);
        v.widgets.noninteractive.bg_fill = self.card;
        v.widgets.noninteractive.weak_bg_fill = self.card;
        v.widgets.noninteractive.corner_radius = CornerRadius::same(6);
        v
    }
}

/// The system's interface font (San Francisco on macOS, read in place), as FontCraft uses it; a
/// semibold cut for titles through the font's weight axis.
pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let candidates = ["/System/Library/Fonts/SFNS.ttf", "/System/Library/Fonts/HelveticaNeue.ttc", "C:\\Windows\\Fonts\\segoeui.ttf", "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf"];
    for c in candidates {
        if let Ok(bytes) = std::fs::read(c) {
            let blob: std::sync::Arc<dyn AsRef<[u8]> + Send + Sync> = std::sync::Arc::new(bytes);
            fonts.font_data.insert("system".into(), std::sync::Arc::new(egui::FontData::from_blob(blob.clone(), 0)));
            let mut semi = egui::FontData::from_blob(blob, 0);
            semi.tweak.coords = egui::epaint::text::VariationCoords::new([(b"wght", 640.0)]);
            fonts.font_data.insert("system-semibold".into(), std::sync::Arc::new(semi));
            fonts.families.entry(FontFamily::Proportional).or_default().insert(0, "system".into());
            let mut semi_list = vec!["system-semibold".to_string()];
            semi_list.extend(fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default());
            fonts.families.insert(FontFamily::Name("semibold".into()), semi_list);
            break;
        }
    }
    if !fonts.families.contains_key(&FontFamily::Name("semibold".into())) {
        let p = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
        fonts.families.insert(FontFamily::Name("semibold".into()), p);
    }
    ctx.set_fonts(fonts);
}

pub fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("semibold".into()))
}

pub fn apply_style(ctx: &egui::Context, pal: &Pal) {
    ctx.set_theme(if pal.dark { egui::Theme::Dark } else { egui::Theme::Light });
    ctx.all_styles_mut(|s| {
        use egui::TextStyle;
        s.visuals = pal.visuals();
        s.spacing.button_padding = Vec2::new(8.0, 3.0);
        s.spacing.interact_size.y = 22.0;
        s.spacing.item_spacing = Vec2::new(6.0, 5.0);
        s.spacing.icon_width = 14.0;
        s.spacing.icon_width_inner = 9.0;
        s.spacing.combo_width = 110.0;
        s.spacing.slider_width = 120.0;
        s.spacing.menu_margin = egui::Margin::same(6);
        s.text_styles.insert(TextStyle::Body, FontId::proportional(13.0));
        s.text_styles.insert(TextStyle::Button, FontId::proportional(13.0));
        s.text_styles.insert(TextStyle::Small, FontId::proportional(11.0));
        s.text_styles.insert(TextStyle::Heading, semibold(17.0));
        s.text_styles.insert(TextStyle::Monospace, FontId::monospace(12.0));
        s.interaction.tooltip_delay = 0.45;
        s.animation_time = 0.12;
    });
}

pub const CARD_RADIUS: u8 = 12;

/// FontCraft's floating card: soft shadow, fill and hairline edge.
pub fn paint_card(ui: &Ui, rect: Rect, pal: &Pal) {
    let p = ui.painter();
    let shadow = Shadow { offset: [0, 2], blur: 14, spread: 0, color: Color32::from_black_alpha(if pal.dark { 90 } else { 26 }) };
    p.add(shadow.as_shape(rect, CornerRadius::same(CARD_RADIUS)));
    p.rect_filled(rect, CornerRadius::same(CARD_RADIUS), pal.card);
    let edge = if pal.dark { Color32::from_white_alpha(22) } else { Color32::from_black_alpha(18) };
    p.rect_stroke(rect, CornerRadius::same(CARD_RADIUS), Stroke::new(1.0, edge), egui::StrokeKind::Inside);
}

/// A square icon button (tools, panel buttons). `on` draws it selected.
pub fn icon_button(ui: &mut Ui, pal: &Pal, icon: &str, size: f32, on: bool, tip: &str) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    if ui.is_rect_visible(rect) {
        let hovered = resp.hovered();
        if on {
            ui.painter().rect_filled(rect, CornerRadius::same(6), pal.sel);
        } else if hovered {
            ui.painter().rect_filled(rect, CornerRadius::same(6), pal.hover);
        }
        let col = if on { pal.ink } else if hovered { pal.ink } else { pal.muted };
        let isz = (size * 0.62).round().clamp(12.0, 22.0);
        crate::icons::paint(ui, icon, Rect::from_center_size(rect.center(), Vec2::splat(isz)), col);
    }
    if tip.is_empty() {
        resp
    } else {
        resp.on_hover_text(tip)
    }
}

/// A small text button with a hover fill, no border (toolbar style).
pub fn flat_button(ui: &mut Ui, pal: &Pal, text: &str, on: bool) -> Response {
    let font = FontId::proportional(13.0);
    let galley = ui.painter().layout_no_wrap(text.to_string(), font, pal.ink);
    let size = Vec2::new(galley.size().x + 16.0, 24.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    if ui.is_rect_visible(rect) {
        if on {
            ui.painter().rect_filled(rect, CornerRadius::same(6), pal.sel);
        } else if resp.hovered() {
            ui.painter().rect_filled(rect, CornerRadius::same(6), pal.hover);
        }
        ui.painter().galley(Pos2::new(rect.center().x - galley.size().x / 2.0, rect.center().y - galley.size().y / 2.0), galley, pal.ink);
    }
    resp
}

/// Which way a chevron points.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Dir {
    Up,
    Down,
    Left,
    Right,
}

/// The host system's chevron, drawn the way it draws its own: the thin, round-capped chevron of
/// macOS and iOS (SF Symbols), the lighter one of Windows (Fluent) and the heavier one of Linux
/// and Android (Adwaita and Material). `size` is the chevron's width across its arms.
pub fn chevron(p: &egui::Painter, c: Pos2, size: f32, dir: Dir, color: Color32) {
    let (stroke, depth) = if cfg!(any(target_os = "macos", target_os = "ios")) {
        (1.6, 0.5)
    } else if cfg!(windows) {
        (1.3, 0.5)
    } else {
        (1.9, 0.55)
    };
    let (half, d) = (size / 2.0, size * depth / 2.0);
    let pts = match dir {
        Dir::Down => [c + Vec2::new(-half, -d), c + Vec2::new(0.0, d), c + Vec2::new(half, -d)],
        Dir::Up => [c + Vec2::new(-half, d), c + Vec2::new(0.0, -d), c + Vec2::new(half, d)],
        Dir::Right => [c + Vec2::new(-d, -half), c + Vec2::new(d, 0.0), c + Vec2::new(-d, half)],
        Dir::Left => [c + Vec2::new(d, -half), c + Vec2::new(-d, 0.0), c + Vec2::new(d, half)],
    };
    let s = Stroke::new(stroke * (size / 9.0).clamp(0.55, 1.4), color);
    p.add(egui::Shape::line(pts.to_vec(), s));
    // Round caps and join, as the systems draw them.
    for q in pts {
        p.circle_filled(q, s.width / 2.0, color);
    }
}

/// The indicator of a pop-up menu, as the system draws it in its own pop-up buttons: the stacked
/// up and down chevrons of macOS, a single down chevron elsewhere. Used by every drop-down list.
pub fn combo_icon(ui: &Ui, rect: Rect, v: &egui::style::WidgetVisuals, _open: bool) {
    let c = rect.center();
    let color = v.fg_stroke.color;
    if cfg!(any(target_os = "macos", target_os = "ios")) {
        chevron(ui.painter(), c - Vec2::new(0.0, 2.6), 6.0, Dir::Up, color);
        chevron(ui.painter(), c + Vec2::new(0.0, 2.6), 6.0, Dir::Down, color);
    } else {
        chevron(ui.painter(), c, 8.0, Dir::Down, color);
    }
}

/// A drop-down list with the system's pop-up indicator ([`combo_icon`]).
pub fn combo(id: impl std::hash::Hash + std::fmt::Debug) -> egui::ComboBox<'static> {
    egui::ComboBox::from_id_salt(id).icon(combo_icon)
}

/// The track of a group of related controls, the way Affinity groups its personas and view
/// options: a capsule a little darker than the bar, with a hairline edge. Every group of
/// controls in PressCraft uses it.
pub fn capsule_track(p: &egui::Painter, r: Rect, pal: &Pal) {
    let radius = CornerRadius::same((r.height() / 2.0).round() as u8);
    let fill = if pal.dark { Color32::from_rgb(0x16, 0x16, 0x17) } else { Color32::from_rgb(0xE6, 0xE6, 0xEA) };
    p.rect_filled(r, radius, fill);
    let edge = if pal.dark { Color32::from_white_alpha(20) } else { Color32::from_black_alpha(22) };
    p.rect_stroke(r, radius, Stroke::new(1.0, edge), egui::StrokeKind::Inside);
}

/// The chosen item inside a capsule track: the accent (the chosen mode, as Affinity marks its
/// persona) or a raised neutral knob (the chosen view and other options).
pub fn capsule_knob(p: &egui::Painter, r: Rect, pal: &Pal, accent: bool) {
    let radius = CornerRadius::same((r.height() / 2.0).round() as u8);
    if accent {
        p.rect_filled(r, radius, pal.accent);
    } else {
        p.add(Shadow { offset: [0, 1], blur: 3, spread: 0, color: Color32::from_black_alpha(if pal.dark { 70 } else { 35 }) }.as_shape(r, radius));
        p.rect_filled(r, radius, if pal.dark { Color32::from_rgb(0x4A, 0x4A, 0x4F) } else { Color32::WHITE });
    }
}

/// A hairline between two parts of one capsule (an icon and its chevron).
pub fn capsule_divider(p: &egui::Painter, x: f32, r: Rect, pal: &Pal) {
    let c = if pal.dark { Color32::from_white_alpha(34) } else { Color32::from_black_alpha(34) };
    p.line_segment([Pos2::new(x, r.top() + 6.0), Pos2::new(x, r.bottom() - 6.0)], Stroke::new(1.0, c));
}

/// macOS segmented control in PressCraft's grouping style: options side by side in a capsule
/// track (Affinity's), the chosen one raised.
pub fn segmented<T: PartialEq + Copy>(ui: &mut Ui, pal: &Pal, value: &mut T, options: &[(T, &str)], width: f32) -> bool {
    let h = 24.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, h), Sense::hover());
    capsule_track(ui.painter(), rect, pal);
    let n = options.len().max(1) as f32;
    let w = rect.width() / n;
    let mut changed = false;
    for (i, (v, label)) in options.iter().enumerate() {
        let r = Rect::from_min_size(Pos2::new(rect.left() + w * i as f32, rect.top()), Vec2::new(w, h)).shrink(2.0);
        let resp = ui.interact(r, ui.id().with(("seg", i, label)), Sense::click());
        let on = *value == *v;
        if on {
            capsule_knob(ui.painter(), r, pal, false);
        } else if resp.hovered() {
            ui.painter().rect_filled(r, CornerRadius::same((r.height() / 2.0) as u8), pal.hover);
        }
        if let Some(icon) = label.strip_prefix("icon:") {
            let col = if on { pal.ink } else { pal.muted };
            crate::icons::paint(ui, icon, Rect::from_center_size(r.center(), Vec2::splat(15.0)), col);
        } else {
            ui.painter().text(r.center(), Align2::CENTER_CENTER, *label, FontId::proportional(12.0), if on { pal.ink } else { pal.muted });
        }
        if resp.clicked() && !on {
            *value = *v;
            changed = true;
        }
    }
    changed
}

/// A section title inside a card, FontCraft's style: small, muted, sentence case.
pub fn section_title(ui: &mut Ui, pal: &Pal, title: &str) {
    ui.add_space(2.0);
    ui.label(egui::RichText::new(title).font(semibold(11.5)).color(pal.muted));
}

/// A collapsible section header; returns whether it is open.
pub fn fold_header(ui: &mut Ui, pal: &Pal, id: &str, title: &str, default_open: bool) -> bool {
    let key = ui.id().with(("fold", id));
    let mut open = ui.data(|d| d.get_temp::<bool>(key)).unwrap_or(default_open);
    let w = ui.available_width();
    let (r, resp) = ui.allocate_exact_size(Vec2::new(w, 22.0), Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(r, CornerRadius::same(5), pal.hover);
    }
    chevron(ui.painter(), Pos2::new(r.left() + 9.0, r.center().y), 8.0, if open { Dir::Down } else { Dir::Right }, pal.muted);
    ui.painter().text(Pos2::new(r.left() + 20.0, r.center().y), Align2::LEFT_CENTER, title, semibold(12.0), pal.ink);
    if resp.clicked() {
        open = !open;
        ui.data_mut(|d| d.insert_temp(key, open));
    }
    open
}

/// A compact labelled number field ("W 210 mm").
pub fn num(ui: &mut Ui, label: &str, v: &mut f64, speed: f64, range: std::ops::RangeInclusive<f64>, suffix: &str, decimals: usize) -> Response {
    ui.horizontal(|ui| {
        if !label.is_empty() {
            ui.add_sized(Vec2::new(14.0, 20.0), egui::Label::new(egui::RichText::new(label).size(11.5)));
        }
        ui.add(egui::DragValue::new(v).speed(speed).range(range).suffix(suffix).max_decimals(decimals).min_decimals(0))
    })
    .inner
}

/// A labelled slider with its value field (brushes, adjustments, effects).
pub fn slider(ui: &mut Ui, label: &str, v: &mut f32, range: std::ops::RangeInclusive<f32>, suffix: &str) -> Response {
    ui.horizontal(|ui| {
        ui.add_sized(Vec2::new(92.0, 20.0), egui::Label::new(egui::RichText::new(label).size(12.0)).truncate());
        ui.spacing_mut().slider_width = (ui.available_width() - 70.0).max(60.0);
        ui.add(egui::Slider::new(v, range).suffix(suffix).max_decimals(1))
    })
    .inner
}

pub fn slider64(ui: &mut Ui, label: &str, v: &mut f64, range: std::ops::RangeInclusive<f64>, suffix: &str) -> Response {
    ui.horizontal(|ui| {
        ui.add_sized(Vec2::new(92.0, 20.0), egui::Label::new(egui::RichText::new(label).size(12.0)).truncate());
        ui.spacing_mut().slider_width = (ui.available_width() - 70.0).max(60.0);
        ui.add(egui::Slider::new(v, range).suffix(suffix).max_decimals(1))
    })
    .inner
}

/// Checkerboard behind transparent colours.
pub fn checker(p: &egui::Painter, r: Rect, cell: f32) {
    p.rect_filled(r, 0.0, Color32::from_gray(250));
    let (nx, ny) = ((r.width() / cell).ceil() as i32, (r.height() / cell).ceil() as i32);
    for y in 0..ny {
        for x in 0..nx {
            if (x + y) % 2 == 1 {
                let c = Rect::from_min_size(Pos2::new(r.left() + x as f32 * cell, r.top() + y as f32 * cell), Vec2::splat(cell)).intersect(r);
                p.rect_filled(c, 0.0, Color32::from_gray(205));
            }
        }
    }
}

pub fn to_c32(c: crate::model::Rgba) -> Color32 {
    let [r, g, b, a] = c.to_u8();
    Color32::from_rgba_unmultiplied(r, g, b, a)
}

pub fn from_c32(c: Color32) -> crate::model::Rgba {
    let [r, g, b, a] = c.to_srgba_unmultiplied();
    crate::model::Rgba::from_u8([r, g, b, a])
}

/// A colour chip (swatch); `none` draws the red slash of "no colour".
pub fn paint_chip(p: &egui::Painter, r: Rect, paint: &crate::model::Paint, radius: f32) {
    use crate::model::Paint;
    match paint {
        Paint::None => {
            p.rect_filled(r, radius, Color32::WHITE);
            p.line_segment([r.left_bottom() + Vec2::new(2.0, -2.0), r.right_top() + Vec2::new(-2.0, 2.0)], Stroke::new(1.6, Color32::from_rgb(0xE0, 0x30, 0x30)));
        }
        Paint::Solid(c) => {
            if c.a < 1.0 {
                checker(p, r, 4.0);
            }
            p.rect_filled(r, radius, to_c32(*c));
        }
        Paint::Linear(g) => {
            let n = 24;
            for i in 0..n {
                let t0 = i as f32 / n as f32;
                let x0 = r.left() + r.width() * t0;
                let x1 = r.left() + r.width() * (i + 1) as f32 / n as f32;
                p.rect_filled(Rect::from_min_max(Pos2::new(x0, r.top()), Pos2::new(x1 + 0.5, r.bottom())), 0.0, to_c32(g.color_at(t0)));
            }
        }
        other => {
            // A grid of samples: radial, conical, square and shaped gradients, meshes, patterns
            // and textures all show their character at chip size.
            let n = 10;
            let (cw, ch) = (r.width() / n as f32, r.height() / n as f32);
            for iy in 0..n {
                for ix in 0..n {
                    let c = other.sample((ix as f64 + 0.5) / n as f64, (iy as f64 + 0.5) / n as f64);
                    let cell = Rect::from_min_size(Pos2::new(r.left() + ix as f32 * cw, r.top() + iy as f32 * ch), Vec2::new(cw + 0.5, ch + 0.5));
                    p.rect_filled(cell, 0.0, to_c32(c));
                }
            }
        }
    }
    p.rect_stroke(r, radius, Stroke::new(1.0, Color32::from_black_alpha(70)), egui::StrokeKind::Inside);
}
