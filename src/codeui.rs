//! The Code and Math modes' options: a code's kind, content, settings and look (with a preview
//! before it's placed), and a formula's source with templates, symbols and a live preview. What's
//! chosen on the Lienzo is edited live; otherwise the settings are the next one's to place.

use crate::app::App;
use crate::codes::{content_data, CodeKind, CONTENTS, GROUPS};
use crate::mathobj::Formula;
use crate::model::*;
use crate::theme::{fold_section, num_field, pslider, section, segmented};
use crate::tools::Tool;
use eframe::egui::{self, Color32, RichText, Vec2};
use kurbo::{Affine, BezPath, Point};

/// Symbols the formula editor offers as buttons: (shown, inserted).
const SYMBOLS: [(&str, &str); 40] = [
    ("α", "\\alpha "),
    ("β", "\\beta "),
    ("γ", "\\gamma "),
    ("δ", "\\delta "),
    ("ε", "\\epsilon "),
    ("θ", "\\theta "),
    ("λ", "\\lambda "),
    ("μ", "\\mu "),
    ("π", "\\pi "),
    ("ρ", "\\rho "),
    ("σ", "\\sigma "),
    ("τ", "\\tau "),
    ("φ", "\\phi "),
    ("ω", "\\omega "),
    ("Δ", "\\Delta "),
    ("Σ", "\\Sigma "),
    ("Ω", "\\Omega "),
    ("±", "\\pm "),
    ("×", "\\times "),
    ("÷", "\\div "),
    ("·", "\\cdot "),
    ("≤", "\\leq "),
    ("≥", "\\geq "),
    ("≠", "\\neq "),
    ("≈", "\\approx "),
    ("≡", "\\equiv "),
    ("∞", "\\infty "),
    ("∂", "\\partial "),
    ("∇", "\\nabla "),
    ("∈", "\\in "),
    ("∉", "\\notin "),
    ("⊂", "\\subset "),
    ("∪", "\\cup "),
    ("∩", "\\cap "),
    ("∀", "\\forall "),
    ("∃", "\\exists "),
    ("→", "\\to "),
    ("⇒", "\\Rightarrow "),
    ("⇔", "\\Leftrightarrow "),
    ("°", "^{\\circ}"),
];

/// A small picture of an outline (in `ink` over `bg`, fitted into `r`), redrawn only when `key`
/// changes.
fn preview(ui: &mut egui::Ui, key: &str, r: egui::Rect, path: &BezPath, w: f64, h: f64, ink: Rgba, bg: Option<Rgba>) {
    let ppp = ui.ctx().pixels_per_point();
    let (pw, ph) = (((r.width() * ppp) as u32).max(2), ((r.height() * ppp) as u32).max(2));
    let id = egui::Id::new(("outline-preview", key.len(), r.width() as i32));
    let full_key = format!("{key}|{pw}x{ph}|{:?}|{:?}", ink, bg);
    let cached = ui.ctx().data(|d| d.get_temp::<(String, egui::TextureHandle)>(id)).filter(|(k, _)| *k == full_key);
    let tex = match cached {
        Some((_, t)) => t,
        None => {
            let Some(mut pm) = tiny_skia::Pixmap::new(pw, ph) else { return };
            let pad = 10.0 * ppp as f64;
            let k = ((pw as f64 - 2.0 * pad) / w.max(1e-6)).min((ph as f64 - 2.0 * pad) / h.max(1e-6)).max(1e-6);
            let a = Affine::translate(((pw as f64 - w * k) / 2.0, (ph as f64 - h * k) / 2.0)) * Affine::scale(k);
            if let Some(bg) = bg.filter(|c| c.a > 0.0) {
                if let Some(rp) = crate::render::to_skia_path(&kurbo::Shape::to_path(&kurbo::Rect::new(0.0, 0.0, w, h), 0.1)) {
                    let mut paint = tiny_skia::Paint::default();
                    paint.set_color(crate::render::skia_color(bg));
                    pm.fill_path(&rp, &paint, tiny_skia::FillRule::Winding, crate::render::skia_xf(a), None);
                }
            }
            if let Some(sp) = crate::render::to_skia_path(path) {
                let mut paint = tiny_skia::Paint { anti_alias: true, ..Default::default() };
                paint.set_color(crate::render::skia_color(ink));
                pm.fill_path(&sp, &paint, tiny_skia::FillRule::EvenOdd, crate::render::skia_xf(a), None);
            }
            let img = egui::ColorImage::from_rgba_premultiplied([pw as usize, ph as usize], pm.data());
            let t = ui.ctx().load_texture(format!("outline-preview-{key}"), img, egui::TextureOptions::LINEAR);
            ui.ctx().data_mut(|d| d.insert_temp(id, (full_key, t.clone())));
            t
        }
    };
    ui.painter().image(tex.id(), r, egui::Rect::from_min_max(egui::Pos2::ZERO, egui::Pos2::new(1.0, 1.0)), Color32::WHITE);
}

/// A switch row: a label on the left, the switch on the right.
fn switch_row(ui: &mut egui::Ui, pal: &crate::theme::Pal, label: &str, on: &mut bool) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.label(RichText::new(label).size(12.0));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            changed = crate::theme::toggle(ui, pal, on).changed();
        });
    });
    changed
}

impl App {
    /// The one chosen object that is a code.
    pub(crate) fn code_target(&self) -> Option<u64> {
        let tab = self.tab()?;
        let [id] = tab.sel.as_slice() else { return None };
        matches!(&tab.doc.get(*id)?.kind, Kind::Shape(s) if matches!(s.geom, Geom::Code(_))).then_some(*id)
    }

    /// The one chosen object that is a formula.
    pub(crate) fn formula_target(&self) -> Option<u64> {
        let tab = self.tab()?;
        let [id] = tab.sel.as_slice() else { return None };
        matches!(&tab.doc.get(*id)?.kind, Kind::Shape(s) if matches!(s.geom, Geom::Math(_))).then_some(*id)
    }

    fn shape_ink(&self, id: u64) -> Rgba {
        match self.tab().and_then(|t| t.doc.get(id)).map(|n| &n.kind) {
            Some(Kind::Shape(s)) => s.fill.main_color().unwrap_or(Rgba::BLACK),
            _ => Rgba::BLACK,
        }
    }

    /// Code's cards: the kind and a preview, what it holds, its kind's settings and its look.
    pub(crate) fn code_options(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal;
        let target = self.code_target();
        let (mut code, mut ink) = match target {
            Some(id) => {
                let c = self.tab().and_then(|t| t.doc.get(id)).and_then(|n| match &n.kind {
                    Kind::Shape(ShapeData { geom: Geom::Code(c), .. }) => Some((**c).clone()),
                    _ => None,
                });
                (c.unwrap_or_default(), self.shape_ink(id))
            }
            None => (self.code_draft.clone(), self.code_ink),
        };
        code.built = None;
        let (before, ink_before) = (code.clone(), ink);
        let built = code.outline(&self.fonts);
        let w = ui.available_width();
        section(ui, &pal, "Código", None, |ui| {
            crate::theme::combo("code-kind").width(ui.available_width()).height(440.0).selected_text(code.kind.name()).show_ui(ui, |ui| {
                for (g, kinds) in GROUPS {
                    ui.label(RichText::new(g).size(11.0).color(pal.muted));
                    for k in kinds.iter().copied() {
                        if ui.selectable_label(code.kind == k, k.name()).clicked() && code.kind != k {
                            code = code.with_kind(k);
                        }
                    }
                }
            });
            ui.add(egui::Label::new(RichText::new(code.kind.about()).size(11.0).color(pal.muted)).wrap());
            // The preview: the code as it will be placed (or as it is on the Lienzo).
            let ph = if code.kind.is_2d() { 150.0 } else { 110.0 };
            let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), ph), egui::Sense::hover());
            ui.painter().rect_filled(r, 8.0, if pal.dark { Color32::from_gray(58) } else { Color32::from_gray(236) });
            let key = serde_json::to_string(&code).unwrap_or_default();
            preview(ui, &key, r.shrink(4.0), &built.path, built.w, built.h, ink, Some(code.bg));
            if let Some(e) = &built.error {
                ui.add(egui::Label::new(RichText::new(e).size(11.5).color(pal.warn)).wrap());
            } else {
                ui.label(RichText::new(format!("{:.1} × {:.1} mm", built.w * 25.4 / 72.0, built.h * 25.4 / 72.0)).size(11.0).color(pal.muted));
            }
        });
        section(ui, &pal, "Contenido", None, |ui| {
            if code.kind.is_2d() && !matches!(code.kind, CodeKind::MaxiCode) {
                let mut content = code.content.min(CONTENTS.len() as u8 - 1);
                crate::theme::combo("code-content").width(ui.available_width()).selected_text(CONTENTS[content as usize].0).show_ui(ui, |ui| {
                    for (i, (n, _)) in CONTENTS.iter().enumerate() {
                        ui.selectable_value(&mut content, i as u8, *n);
                    }
                });
                if content != code.content {
                    code.content = content;
                    code.fields = if content == 0 { vec![code.data.clone()] } else { vec![String::new(); CONTENTS[content as usize].1.len()] };
                }
                let labels = CONTENTS[code.content as usize].1;
                code.fields.resize(labels.len(), String::new());
                let mut changed = false;
                for (i, l) in labels.iter().enumerate() {
                    ui.label(RichText::new(*l).size(11.5).color(pal.muted));
                    let multi = code.content == 0 || (*l == "Mensaje");
                    let edit = if multi { egui::TextEdit::multiline(&mut code.fields[i]).desired_rows(3) } else { egui::TextEdit::singleline(&mut code.fields[i]) };
                    changed |= ui.add(edit.desired_width(f32::INFINITY)).changed();
                }
                if changed || code.content != before.content {
                    code.data = content_data(code.content, &code.fields);
                }
            } else {
                ui.label(RichText::new(if code.kind == CodeKind::MaxiCode { "Datos (modos 2 y 3: código postal|país|servicio|mensaje)" } else { "Datos" }).size(11.5).color(pal.muted));
                if ui.add(egui::TextEdit::singleline(&mut code.data).desired_width(f32::INFINITY)).changed() {
                    code.fields = vec![code.data.clone()];
                }
            }
        });
        let has_settings = matches!(code.kind, CodeKind::Qr | CodeKind::DataMatrix | CodeKind::Pdf417 | CodeKind::Aztec | CodeKind::MaxiCode | CodeKind::Code39 | CodeKind::Code93 | CodeKind::Itf);
        if has_settings {
            section(ui, &pal, "Ajustes", None, |ui| match code.kind {
                CodeKind::Qr => {
                    ui.label(RichText::new("Corrección de errores").size(11.5).color(pal.muted));
                    segmented(ui, &pal, &mut code.ecc, &[(0, "L 7 %"), (1, "M 15 %"), (2, "Q 25 %"), (3, "H 30 %")], ui.available_width());
                }
                CodeKind::DataMatrix => {
                    switch_row(ui, &pal, "Rectangular", &mut code.rect);
                }
                CodeKind::Pdf417 => {
                    ui.horizontal(|ui| {
                        ui.label("Columnas");
                        num_field!(ui, &mut code.columns, 0..=30, ui.add(egui::DragValue::new(&mut code.columns).range(0..=30).custom_formatter(|v, _| if v < 0.5 { "Auto".into() } else { format!("{v:.0}") })));
                        ui.label("Corrección");
                        num_field!(ui, &mut code.ecc, 0..=8, ui.add(egui::DragValue::new(&mut code.ecc).range(0..=8)));
                    });
                }
                CodeKind::Aztec => {
                    let mut e = code.ecc.clamp(5, 90) as f64;
                    if pslider(ui, "Corrección de errores", &mut e, 5.0..=90.0, " %", 0, false).changed() {
                        code.ecc = e.round() as u8;
                    }
                }
                CodeKind::MaxiCode => {
                    ui.label(RichText::new("Modo").size(11.5).color(pal.muted));
                    segmented(ui, &pal, &mut code.mode, &[(2, "2 Postal"), (3, "3 Postal"), (4, "4 Estándar"), (5, "5 Seguro")], ui.available_width());
                }
                CodeKind::Code39 => {
                    switch_row(ui, &pal, "Carácter de control", &mut code.check);
                    switch_row(ui, &pal, "ASCII completo", &mut code.full_ascii);
                }
                CodeKind::Code93 => {
                    switch_row(ui, &pal, "ASCII completo", &mut code.full_ascii);
                }
                CodeKind::Itf => {
                    switch_row(ui, &pal, "Carácter de control", &mut code.check);
                }
                _ => {}
            });
        }
        section(ui, &pal, "Aspecto", None, |ui| {
            egui::Grid::new("code-look").num_columns(2).spacing([8.0, 6.0]).show(ui, |ui| {
                ui.label(if code.kind.is_2d() { "Módulo" } else { "Barra estrecha" });
                num_field!(ui, &mut code.module, 0.1..=50.0, ui.add(egui::DragValue::new(&mut code.module).range(0.1..=50.0).speed(0.05).max_decimals(2).suffix(" pt")));
                ui.end_row();
                if !code.kind.is_2d() {
                    ui.label("Altura");
                    num_field!(ui, &mut code.height, 2.0..=2000.0, ui.add(egui::DragValue::new(&mut code.height).range(2.0..=2000.0).speed(0.5).max_decimals(1).suffix(" pt")));
                    ui.end_row();
                }
                ui.label("Color");
                ui.horizontal(|ui| {
                    crate::colorui::edit(ui, &mut ink);
                    ui.label(RichText::new("Fondo").size(11.5).color(pal.muted));
                    crate::colorui::edit_or_none(ui, &mut code.bg);
                });
                ui.end_row();
            });
            if !code.kind.is_2d() && !code.kind.is_postal() {
                switch_row(ui, &pal, "Texto legible", &mut code.text);
            }
            switch_row(ui, &pal, "Margen de silencio", &mut code.quiet);
            if matches!(code.kind, CodeKind::Qr | CodeKind::DataMatrix | CodeKind::Aztec) {
                ui.label(RichText::new("Módulos").size(11.5).color(pal.muted));
                segmented(ui, &pal, &mut code.dots, &[(0, "Cuadrados"), (1, "Puntos"), (2, "Redondeados")], ui.available_width());
            }
            if code.kind == CodeKind::Qr {
                ui.label(RichText::new("Esquinas").size(11.5).color(pal.muted));
                segmented(ui, &pal, &mut code.eyes, &[(0, "Cuadradas"), (1, "Redondeadas"), (2, "Circulares")], ui.available_width());
            }
        });
        ui.add_space(4.0);
        let mut place = false;
        let mut curves = false;
        ui.horizontal(|ui| {
            if target.is_none() {
                place = crate::dialogs_ui::primary(ui, &pal, "Insertar en el Lienzo");
            } else {
                curves = crate::dialogs_ui::secondary(ui, "Convertir en curvas");
            }
        });
        ui.add(egui::Label::new(RichText::new(if target.is_none() { "O haz clic en el Lienzo con la herramienta Código. El código queda vectorial y editable: elígelo para cambiar sus datos." } else { "Editas el código elegido: cambia sus datos y su aspecto aquí; escálalo y gíralo con sus tiradores." }).size(11.0).color(pal.muted)).wrap());
        // What changed goes to the code chosen, or to the next one.
        if code != before || ink != ink_before {
            match target {
                Some(id) => {
                    let c = code.clone();
                    self.live_edit("Código", |t| {
                        if let Some(Node { kind: Kind::Shape(s), name, .. }) = t.doc.get_mut(id) {
                            if let Geom::Code(old) = &s.geom {
                                if old.kind != c.kind && name.starts_with("Código") {
                                    *name = format!("Código {}", c.kind.name());
                                }
                            }
                            s.geom = Geom::Code(Box::new(c));
                            if ink != ink_before {
                                s.fill = Paint::Solid(ink);
                            }
                        }
                    });
                }
                None => {
                    self.code_draft = code.clone();
                    self.code_ink = ink;
                }
            }
        }
        if place {
            self.insert_code(None);
        }
        if let (true, Some(id)) = (curves, target) {
            self.shape_to_curves(id, "Código");
        }
    }

    /// Places the next code (its settings in Code's options) centred on `at`, or in the middle of
    /// the view.
    pub(crate) fn insert_code(&mut self, at: Option<(usize, Point)>) {
        let mut code = self.code_draft.clone();
        code.built = None;
        let b = code.outline(&self.fonts);
        let Some((page, p)) = at.or_else(|| self.tab().map(|t| self.page_point(t, self.canvas_rect.center()))) else { return };
        let ink = self.code_ink;
        let name = format!("Código {}", code.kind.name());
        let (w, h) = (b.w, b.h);
        self.edit("Insertar código", |t| {
            let id = t.doc.new_id();
            let node = Node::new(id, &name, Kind::Shape(ShapeData { geom: Geom::Code(Box::new(code)), fill: Paint::Solid(ink), stroke: StrokeStyle::default(), xf: Xf::translate(p.x - w / 2.0, p.y - h / 2.0), frame: false }));
            t.insert(page, node);
            t.sel = vec![id];
        });
    }

    /// A code or a formula as plain curves: its outline, with its background as a rectangle
    /// under it (grouped), no longer made from data.
    pub(crate) fn shape_to_curves(&mut self, id: u64, what: &str) {
        let Some(n) = self.tab().and_then(|t| t.doc.get(id)).cloned() else { return };
        let Kind::Shape(s) = &n.kind else { return };
        let (path, bg) = match &s.geom {
            Geom::Code(c) => (c.outline(&self.fonts).path.clone(), Some(c.bg).filter(|c| c.a > 0.0)),
            Geom::Math(f) => (f.outline(&self.fonts).path.clone(), None),
            _ => return,
        };
        let lb = s.local_bounds();
        let xf = s.xf;
        let fill = s.fill.clone();
        let name = n.name.clone();
        let what = what.to_string();
        self.edit("Convertir en curvas", |t| {
            let mut curves = n.clone();
            if let Kind::Shape(cs) = &mut curves.kind {
                cs.geom = Geom::Path(VPath::from_bez(&path));
                cs.fill = fill.clone();
            }
            match bg {
                Some(bg) => {
                    let gid = t.doc.new_id();
                    let mut group = Node::new(gid, &name, Kind::Group);
                    let bid = t.doc.new_id();
                    group.children.push(Node::new(bid, "Fondo", Kind::Shape(ShapeData { geom: Geom::Rect { w: lb.width(), h: lb.height(), r: 0.0, rc: None, ck: None }, fill: Paint::Solid(bg), stroke: StrokeStyle::default(), xf, frame: false })));
                    curves.name = what.clone();
                    group.children.push(curves);
                    crate::tools::replace_node(&mut t.doc, id, group);
                    t.sel = vec![gid];
                }
                None => {
                    crate::tools::replace_node(&mut t.doc, id, curves);
                    t.sel = vec![id];
                }
            }
        });
    }

    /// Math's cards: the formula's source with its preview, templates and symbols, and its look.
    pub(crate) fn formula_options(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal;
        let target = self.formula_target();
        let (mut f, mut ink) = match target {
            Some(id) => {
                let c = self.tab().and_then(|t| t.doc.get(id)).and_then(|n| match &n.kind {
                    Kind::Shape(ShapeData { geom: Geom::Math(f), .. }) => Some((**f).clone()),
                    _ => None,
                });
                (c.unwrap_or_default(), self.shape_ink(id))
            }
            None => (self.formula_draft.clone(), self.formula_ink),
        };
        f.built = None;
        if f.family.is_empty() {
            f.family = crate::mathobj::default_family(&self.fonts);
        }
        let (before, ink_before) = (f.clone(), ink);
        let built = f.outline(&self.fonts);
        let w = ui.available_width();
        let edit_id = egui::Id::new("formula-source");
        let mut insert: Option<(String, usize)> = None;
        section(ui, &pal, "Fórmula", None, |ui| {
            let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 96.0), egui::Sense::hover());
            ui.painter().rect_filled(r, 8.0, if pal.dark { Color32::from_gray(58) } else { Color32::WHITE });
            let key = format!("{}|{}|{}", f.src, f.size, f.family);
            preview(ui, &key, r.shrink(4.0), &built.path, built.w, built.h, if pal.dark && ink.r + ink.g + ink.b < 0.3 { Rgba::WHITE } else { ink }, None);
            ui.add(egui::TextEdit::multiline(&mut f.src).id(edit_id).font(egui::TextStyle::Monospace).desired_rows(3).desired_width(f32::INFINITY).hint_text("x^2 + \\frac{a}{b}"));
            if let Some(e) = &built.error {
                ui.add(egui::Label::new(RichText::new(e).size(11.5).color(pal.warn)).wrap());
            } else {
                ui.label(RichText::new("Escribe como en LaTeX: ^ y _ para índices, \\frac, \\sqrt, \\sum, \\int, \\begin{pmatrix}…").size(11.0).color(pal.muted));
            }
        });
        section(ui, &pal, "Plantillas", None, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);
                for (label, snippet, caret) in crate::mathlayout::templates() {
                    if ui.small_button(label).on_hover_text(snippet).clicked() {
                        insert = Some((snippet.to_string(), caret));
                    }
                }
            });
        });
        fold_section(ui, &pal, "formula-symbols", "Símbolos", true, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(3.0, 3.0);
                for (shown, src) in SYMBOLS {
                    if ui.add(egui::Button::new(RichText::new(shown).size(14.0)).min_size(Vec2::new(26.0, 24.0))).on_hover_text(src.trim()).clicked() {
                        insert = Some((src.to_string(), src.chars().count()));
                    }
                }
            });
        });
        section(ui, &pal, "Aspecto", None, |ui| {
            egui::Grid::new("formula-look").num_columns(2).spacing([8.0, 6.0]).show(ui, |ui| {
                ui.label("Tamaño");
                num_field!(ui, &mut f.size, 4.0..=500.0, ui.add(egui::DragValue::new(&mut f.size).range(4.0..=500.0).speed(0.5).max_decimals(1).suffix(" pt")));
                ui.end_row();
                ui.label("Letra");
                let fams: Vec<String> = {
                    let mut v: Vec<String> = ["STIX Two Text", "Times New Roman", "Cambria", "Georgia", "Palatino", "Baskerville", "New York", crate::text::DEFAULT_FAMILY].iter().filter(|n| self.fonts.has_family(n)).map(|s| s.to_string()).collect();
                    if !v.contains(&f.family) {
                        v.push(f.family.clone());
                    }
                    v
                };
                crate::theme::combo("formula-family").width((w - 90.0).max(100.0)).selected_text(f.family.clone()).show_ui(ui, |ui| {
                    for fam in &fams {
                        ui.selectable_value(&mut f.family, fam.clone(), fam);
                    }
                });
                ui.end_row();
                ui.label("Color");
                crate::colorui::edit(ui, &mut ink);
                ui.end_row();
            });
        });
        // A template or a symbol goes where the caret is.
        if let Some((snippet, caret)) = insert {
            let mut state = egui::TextEdit::load_state(ui.ctx(), edit_id).unwrap_or_default();
            let chars: Vec<char> = f.src.chars().collect();
            let at = state.cursor.char_range().map(|r| r.primary.index.0).unwrap_or(chars.len()).min(chars.len());
            let mut s: String = chars[..at].iter().collect();
            s.push_str(&snippet);
            s.extend(chars[at..].iter());
            f.src = s;
            state.cursor.set_char_range(Some(egui::text::CCursorRange::one(egui::text::CCursor::new(at + caret))));
            state.store(ui.ctx(), edit_id);
            ui.ctx().memory_mut(|m| m.request_focus(edit_id));
        }
        ui.add_space(4.0);
        let mut place = false;
        let mut curves = false;
        ui.horizontal(|ui| {
            if target.is_none() {
                place = crate::dialogs_ui::primary(ui, &pal, "Insertar en el Lienzo");
            } else {
                curves = crate::dialogs_ui::secondary(ui, "Convertir en curvas");
            }
        });
        ui.add(egui::Label::new(RichText::new(if target.is_none() { "O haz clic en el Lienzo con la herramienta Fórmula. La fórmula queda editable en cualquier modo: elígela para cambiarla." } else { "Editas la fórmula elegida: los cambios se ven en el Lienzo al escribir." }).size(11.0).color(pal.muted)).wrap());
        if f != before || ink != ink_before {
            match target {
                Some(id) => {
                    let c = f.clone();
                    self.live_edit("Fórmula", |t| {
                        if let Some(Node { kind: Kind::Shape(s), .. }) = t.doc.get_mut(id) {
                            s.geom = Geom::Math(Box::new(c));
                            if ink != ink_before {
                                s.fill = Paint::Solid(ink);
                            }
                        }
                    });
                }
                None => {
                    self.formula_draft = f.clone();
                    self.formula_ink = ink;
                }
            }
        }
        if place {
            self.insert_formula(None);
        }
        if let (true, Some(id)) = (curves, target) {
            self.shape_to_curves(id, "Fórmula");
        }
    }

    /// Places the next formula centred on `at`, or in the middle of the view.
    pub(crate) fn insert_formula(&mut self, at: Option<(usize, Point)>) {
        let mut f: Formula = self.formula_draft.clone();
        f.built = None;
        if f.family.is_empty() {
            f.family = crate::mathobj::default_family(&self.fonts);
        }
        let b = f.outline(&self.fonts);
        let Some((page, p)) = at.or_else(|| self.tab().map(|t| self.page_point(t, self.canvas_rect.center()))) else { return };
        let ink = self.formula_ink;
        let (w, h) = (b.w, b.h);
        self.edit("Insertar fórmula", |t| {
            let id = t.doc.new_id();
            let node = Node::new(id, "Fórmula", Kind::Shape(ShapeData { geom: Geom::Math(Box::new(f)), fill: Paint::Solid(ink), stroke: StrokeStyle::default(), xf: Xf::translate(p.x - w / 2.0, p.y - h / 2.0), frame: false }));
            t.insert(page, node);
            t.sel = vec![id];
        });
    }

    /// A click with the Code or Fórmula tool: a code (or formula) there is chosen to edit;
    /// elsewhere the next one is placed.
    pub(crate) fn code_tool_press(&mut self, tool: Tool, page: usize, p: Point, tol: f64) -> bool {
        if let Some(id) = self.object_at(page, p, tol) {
            let is = |g: &Geom| match tool {
                Tool::Code => matches!(g, Geom::Code(_)),
                _ => matches!(g, Geom::Math(_)),
            };
            if matches!(self.tab().and_then(|t| t.doc.get(id)).map(|n| &n.kind), Some(Kind::Shape(s)) if is(&s.geom)) {
                if let Some(t) = self.tab_mut() {
                    t.sel = vec![id];
                }
                return true;
            }
        }
        if tool == Tool::Code {
            self.insert_code(Some((page, p)));
        } else {
            self.insert_formula(Some((page, p)));
        }
        true
    }
}
