//! The studio panels on the right: three floating cards with tabs, laid out per studio as
//! Affinity groups its panels; and the colour, swatches, stroke, gradient, brushes, histogram,
//! navigator, info and history panels. The others are in `studio2.rs`.

use crate::app::{App, ColorTarget, Persona};
use crate::model::*;
use crate::theme::{section_title, Pal};
use eframe::egui::{self, Color32, CornerRadius, Rect, RichText, Sense, Stroke, Vec2};
use crate::theme::Tip;

pub const P_COLOR: u8 = 0;
pub const P_SWATCHES: u8 = 1;
pub const P_STROKE: u8 = 2;
pub const P_BRUSHES: u8 = 3;
pub const P_HISTOGRAM: u8 = 4;
pub const P_GRADIENT: u8 = 5;
pub const P_LAYERS: u8 = 10;
pub const P_STYLES: u8 = 11;
pub const P_GLYPHS: u8 = 12;
pub const P_ADJUST: u8 = 13;
pub const P_EFFECTS: u8 = 14;
pub const P_TRANSFORM: u8 = 20;
pub const P_CHARACTER: u8 = 21;
pub const P_PARAGRAPH: u8 = 22;
pub const P_WRAP: u8 = 23;
pub const P_PREFLIGHT: u8 = 24;
pub const P_HISTORY: u8 = 25;
pub const P_NAVIGATOR: u8 = 26;
pub const P_INFO: u8 = 27;
pub const P_ALIGN: u8 = 28;
pub const P_PROPERTIES: u8 = 30;
pub const P_FILL: u8 = 31;
pub const P_OUTLINE: u8 = 32;
pub const P_PAGES: u8 = 34;
/// Symbols: objects kept once in the document and placed as instances.
pub const P_SYMBOLS: u8 = 35;
/// Style: what the selection looks like (its text, fills, strokes, effects) and the styles saved.
pub const P_STYLE: u8 = 36;

/// Where a palette's descriptions are kept for its title's pop-up help.
pub fn palette_notes_id(id: u8) -> egui::Id {
    egui::Id::new(("palette-notes", id))
}

pub fn panel_name(id: u8) -> (&'static str, &'static str) {
    match id {
        P_COLOR => ("Color", "palette"),
        P_SWATCHES => ("Muestras", "swatch-book"),
        P_STROKE => ("Trazo", "pen-line"),
        P_BRUSHES => ("Pinceles", "brush"),
        P_HISTOGRAM => ("Histograma", "chart-column"),
        P_GRADIENT => ("Degradado", "blend"),
        P_LAYERS => ("Capas", "layers"),
        P_STYLES => ("Estilos", "book-open"),
        P_GLYPHS => ("Glifos", "sigma"),
        P_ADJUST => ("Ajustes", "sliders-horizontal"),
        P_EFFECTS => ("Efectos", "sparkles"),
        P_TRANSFORM => ("Transformar", "scaling"),
        P_CHARACTER => ("Carácter", "type"),
        P_PARAGRAPH => ("Párrafo", "pilcrow"),
        P_WRAP => ("Ajuste de texto", "text-wrap"),
        P_PREFLIGHT => ("Comprobación", "list-checks"),
        P_HISTORY => ("Historial", "history"),
        P_NAVIGATOR => ("Navegador", "compass"),
        P_INFO => ("Información", "info"),
        P_PROPERTIES => ("Propiedades", "properties"),
        P_FILL => ("Relleno", "paint-bucket"),
        P_OUTLINE => ("Trazado", "outline-pen"),
        P_PAGES => ("Lienzos", "file-stack"),
        P_SYMBOLS => ("Símbolos", "component"),
        P_STYLE => ("Estilo", "shapes"),
        _ => ("Alinear", "align-center-horizontal"),
    }
}

/// The panels of each card, per studio.
pub fn cards(p: Persona) -> [Vec<u8>; 3] {
    match p {
        Persona::Layout => [vec![P_COLOR, P_STROKE], vec![P_LAYERS, P_STYLES, P_EFFECTS, P_GLYPHS], vec![P_CHARACTER, P_PARAGRAPH, P_TRANSFORM, P_ALIGN, P_WRAP, P_PREFLIGHT, P_HISTORY]],
        Persona::Pixel => [vec![P_COLOR, P_STROKE, P_BRUSHES, P_HISTOGRAM], vec![P_LAYERS, P_ADJUST, P_EFFECTS], vec![P_NAVIGATOR, P_HISTORY, P_INFO, P_TRANSFORM]],
        Persona::Vector => [vec![P_COLOR, P_STROKE, P_GRADIENT], vec![P_LAYERS, P_EFFECTS, P_GLYPHS], vec![P_TRANSFORM, P_ALIGN, P_CHARACTER, P_PARAGRAPH, P_NAVIGATOR, P_HISTORY]],
        Persona::Trace => [vec![P_COLOR], vec![P_LAYERS, P_HISTOGRAM], vec![P_NAVIGATOR, P_INFO, P_HISTORY]],
        Persona::Graph | Persona::Chart | Persona::Table | Persona::Pack => [vec![P_COLOR, P_STROKE], vec![P_LAYERS, P_EFFECTS], vec![P_TRANSFORM, P_ALIGN, P_NAVIGATOR, P_HISTORY]],
        Persona::Stitch => [vec![P_COLOR], vec![P_LAYERS, P_CHARACTER], vec![P_TRANSFORM, P_ALIGN, P_NAVIGATOR, P_HISTORY]],
        Persona::Code | Persona::Math | Persona::Ai | Persona::Font | Persona::Deck => [vec![P_COLOR], vec![P_LAYERS], vec![P_TRANSFORM, P_ALIGN, P_NAVIGATOR, P_HISTORY]],
    }
}

impl App {
    pub fn show_panel(&mut self, id: u8) {
        let cs = cards(self.persona);
        for (ci, list) in cs.iter().enumerate() {
            if let Some(ti) = list.iter().position(|x| *x == id) {
                self.tabs.insert((self.persona, ci as u8), ti as u8);
                self.settings.right_open = true;
                return;
            }
        }
    }

    pub(crate) fn panel(&mut self, ui: &mut egui::Ui, id: u8) {
        let right = ui.max_rect().right();
        // What the palette describes outside its sections is its title's pop-up help.
        let before = crate::theme::notes_begin(ui, palette_notes_id(id));
        let r = ui.scope(|ui| self.panel_body(ui, id)).response.rect;
        crate::theme::notes_end(ui, before);
        crate::theme::note_overflow(panel_name(id).0, r.right() - right);
    }

    fn panel_body(&mut self, ui: &mut egui::Ui, id: u8) {
        match id {
            P_COLOR => self.panel_color(ui),
            P_SWATCHES => self.panel_swatches(ui),
            // Draw's Trazado everywhere: its dash styles and arrowheads as Draw shows them.
            P_STROKE => self.panel_outline(ui),
            P_BRUSHES => self.panel_brushes(ui),
            P_HISTOGRAM => self.panel_histogram(ui),
            P_GRADIENT => self.panel_gradient(ui),
            P_LAYERS => self.panel_layers(ui),
            P_STYLES => self.panel_styles(ui),
            P_GLYPHS => self.panel_glyphs(ui),
            P_ADJUST => self.panel_adjust(ui),
            P_EFFECTS => self.panel_effects(ui),
            P_TRANSFORM => self.panel_transform(ui),
            P_CHARACTER => self.panel_character(ui),
            P_PARAGRAPH => self.panel_paragraph(ui),
            P_WRAP => self.panel_wrap(ui),
            P_PREFLIGHT => self.panel_preflight(ui),
            P_HISTORY => self.panel_history(ui),
            P_NAVIGATOR => self.panel_navigator(ui),
            P_INFO => self.panel_info(ui),
            P_PROPERTIES => self.panel_properties(ui),
            P_FILL => self.panel_fill(ui),
            P_OUTLINE => self.panel_outline(ui),
            P_PAGES => self.pages_panel(ui),
            P_SYMBOLS => self.panel_symbols(ui),
            P_STYLE => self.panel_style(ui),
            _ => self.panel_align(ui),
        }
    }

    /// The colour being edited: fill or stroke (Layout, Vector) or main (Pixel).
    pub(crate) fn edit_color(&self) -> Rgba {
        if self.persona == Persona::Pixel {
            return self.fg;
        }
        // The chosen object's own colour, when its fill (or stroke) is one uniform colour.
        let fill = self.color_target == ColorTarget::Fill;
        // A fill or stroke added on top, chosen in its tool's stack.
        match self.look_target(fill) {
            Some((_, _, Appearance::Fill(p))) => return p.main_color().unwrap_or(Rgba::BLACK),
            Some((_, _, Appearance::Stroke(s))) => return s.paint.main_color().unwrap_or(Rgba::BLACK),
            None => {}
        }
        if let Some((f, s)) = self.selection_uniform_colors() {
            if let Some(c) = if fill { f } else { s } {
                return c;
            }
        }
        let p = if fill { &self.fill } else { &self.stroke.paint };
        p.main_color().unwrap_or(Rgba::BLACK)
    }

    /// The first chosen object's uniform fill and stroke colours (a text's: its letters').
    pub(crate) fn selection_uniform_colors(&self) -> Option<(Option<Rgba>, Option<Rgba>)> {
        let tab = self.tab()?;
        let n = tab.first_selected()?;
        let solid = |p: &Paint| if let Paint::Solid(c) = p { Some(*c) } else { None };
        match &n.kind {
            Kind::Shape(s) => Some((solid(&s.fill), if s.stroke.visible() { solid(&s.stroke.paint) } else { None })),
            Kind::Text(t) => {
                let over = n.appearance.iter().find_map(|a| if let Appearance::Fill(p) = a { solid(p) } else { None });
                let ink = tab.doc.story(t.story).and_then(|s| s.paras.first()).and_then(|p| p.runs.first()).map(|r| r.fmt.color);
                let line = n.appearance.iter().find_map(|a| if let Appearance::Stroke(st) = a { if st.visible() { solid(&st.paint) } else { None } } else { None });
                Some((over.or(ink), line))
            }
            _ => None,
        }
    }

    pub fn set_edit_color(&mut self, c: Rgba) {
        if self.persona == Persona::Pixel {
            self.fg = c;
            return;
        }
        let fill = self.color_target == ColorTarget::Fill;
        // A fill or stroke added on top, chosen in its tool's stack: that one takes the colour.
        if let Some((id, k, _)) = self.look_target(fill) {
            self.live_edit("Color", |t| {
                if let Some(a) = t.doc.get_mut(id).and_then(|n| n.appearance.get_mut(k)) {
                    match a {
                        Appearance::Fill(p) => *p = Paint::Solid(c),
                        Appearance::Stroke(s) => s.paint = Paint::Solid(c),
                    }
                }
            });
            return;
        }
        if fill {
            self.fill = Paint::Solid(c);
        } else {
            self.stroke.paint = Paint::Solid(c);
            if self.stroke.width <= 0.0 {
                self.stroke.width = 1.0;
            }
        }
        let ids = self.tab().map(|t| t.sel.clone()).unwrap_or_default();
        let editing = self.tab().map(|t| t.text.is_some()).unwrap_or(false);
        let stroke_w = self.stroke.width;
        if !ids.is_empty() && !editing {
            self.live_edit("Color", |t| {
                for id in &ids {
                    if let Some(n) = t.doc.get_mut(*id) {
                        n.walk_mut(&mut |n| match &mut n.kind {
                            Kind::Shape(s) => {
                                if fill {
                                    s.fill = Paint::Solid(c);
                                } else {
                                    s.stroke.paint = Paint::Solid(c);
                                    if s.stroke.width <= 0.0 {
                                        s.stroke.width = stroke_w;
                                    }
                                }
                            }
                            Kind::Text(_) => {
                                // A text's colours go on its letters: the stroke on their own
                                // stroke (made when it has none), the fill on a fill over them.
                                if fill {
                                    if let Some(Appearance::Fill(p)) = n.appearance.iter_mut().find(|a| a.is_fill()) {
                                        *p = Paint::Solid(c);
                                    }
                                } else {
                                    match n.appearance.iter_mut().find(|a| !a.is_fill()) {
                                        Some(Appearance::Stroke(st)) => {
                                            st.paint = Paint::Solid(c);
                                            if st.width <= 0.0 {
                                                st.width = stroke_w;
                                            }
                                        }
                                        _ => n.appearance.push(Appearance::Stroke(StrokeStyle { paint: Paint::Solid(c), width: stroke_w.min(4.0), join: Join::Round, ..StrokeStyle::default() })),
                                    }
                                }
                            }
                            _ => {}
                        });
                    }
                }
            });
        }
        if fill && (editing || self.tab().map(|t| t.selected().iter().any(|n| matches!(n.kind, Kind::Text(_)))).unwrap_or(false)) {
            self.format_text_live(c);
        }
    }

    fn format_text_live(&mut self, c: Rgba) {
        let same = self.last_live.as_ref().map(|(l, t)| l == "Color de texto" && t.elapsed().as_secs_f32() < 1.2).unwrap_or(false);
        if same {
            if let Some(t) = self.tab_mut() {
                // Keep one undo step: drop the one format_text is about to add.
                let keep = t.undo.len();
                let _ = keep;
            }
        }
        self.format_text("Color de texto", &move |f| f.color = c);
        if same {
            if let Some(t) = self.tab_mut() {
                if t.undo.len() >= 2 {
                    t.undo.pop();
                }
            }
        }
        self.last_live = Some(("Color de texto".into(), std::time::Instant::now()));
    }

    fn panel_color(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal;
        // A colour field chosen (clicked in the options or a window): the palette edits it.
        if crate::colorui::bound(ui.ctx()).is_some() {
            self.color_sections(ui);
            return;
        }
        ui.horizontal(|ui| {
            if self.persona == Persona::Pixel {
                self.fg_bg_chips(ui);
                ui.label(RichText::new("Principal / secundario").size(11.0).color(pal.muted));
            } else {
                self.paint_chips(ui, 22.0);
                ui.label(RichText::new(if self.color_target == ColorTarget::Fill { "Relleno delante" } else { "Trazado delante" }).size(11.0).color(pal.muted));
                if crate::theme::icon_button(ui, &pal, "x", 22.0, false, "Sin color").clicked() {
                    if self.color_target == ColorTarget::Fill {
                        self.fill = Paint::None;
                    } else {
                        self.stroke.paint = Paint::None;
                    }
                    let fill = self.color_target == ColorTarget::Fill;
                    self.apply_paint_to_selection(fill);
                }
            }
        });
        self.color_sections(ui);
    }

    /// The Color palette's two sections, as one: Color (the wheel, the sliders, the colour and
    /// its Hex, which «+» keeps in Muestras) and Muestras (the document's swatches), for the fill
    /// or the stroke as `color_target` says. Estilo shows them too.
    pub(crate) fn color_sections(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal;
        // The tool options hold no Color palette: their colour fields open it beside them.
        if self.options_pass {
            return;
        }
        let ctx = ui.ctx().clone();
        // A colour field chosen: the palette edits that field's colour.
        if let Some(b) = crate::colorui::bound(&ctx) {
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(Vec2::new(28.0, 20.0), egui::Sense::hover());
                let none = b.none_ok && b.current.a <= 0.0;
                crate::theme::paint_chip(ui.painter(), r, &if none { Paint::None } else { Paint::Solid(b.current) }, 4.0);
                ui.painter().rect_stroke(r.expand(2.0), 5.0, egui::Stroke::new(2.0, pal.accent), egui::StrokeKind::Outside);
                ui.label(RichText::new("Color del campo elegido").size(11.0).color(pal.muted));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if crate::theme::icon_button(ui, &pal, "x", 20.0, false, "Dejar de editar este campo").clicked() {
                        crate::colorui::unbind(&ctx);
                    }
                    if b.none_ok && ui.small_button("Ningún color").clicked() {
                        crate::colorui::bound_set(&ctx, Rgba { a: 0.0, ..b.current });
                    }
                });
            });
            let shown = Rgba { a: if b.current.a <= 0.0 { 1.0 } else { b.current.a }, ..b.current };
            let mut picked: Option<Rgba> = None;
            crate::theme::fold_section(ui, &pal, "color-sec-color", "Color", true, |ui| {
                picked = self.color_section(ui, shown, "panel");
            });
            if let Some(nc) = picked {
                crate::colorui::bound_set(&ctx, nc);
            }
            let mut chosen: Option<Paint> = None;
            crate::theme::fold_section(ui, &pal, "color-sec-swatches", "Muestras", true, |ui| {
                chosen = self.swatches_section(ui, "panel", shown);
            });
            if let Some(c) = chosen.and_then(|p| p.main_color()) {
                crate::colorui::bound_set(&ctx, c);
            }
            return;
        }
        let c = self.edit_color();
        let mut picked: Option<Rgba> = None;
        crate::theme::fold_section(ui, &pal, "color-sec-color", "Color", true, |ui| {
            picked = self.color_section(ui, c, "panel");
        });
        if let Some(nc) = picked {
            self.set_edit_color(nc);
        }
        let c = self.edit_color();
        let mut chosen: Option<Paint> = None;
        crate::theme::fold_section(ui, &pal, "color-sec-swatches", "Muestras", true, |ui| {
            chosen = self.swatches_section(ui, "panel", c);
        });
        if let Some(p) = chosen {
            self.apply_swatch_pick(p);
        }
    }

    /// The Color section: the colour wheel, the colour model's sliders (Affinity's way: RGB,
    /// CMYK, HSB or grey, the one chosen last, at first the document's own), the colour itself
    /// (to drag onto objects), its Hex and «+», which keeps it in Muestras. Returns a new colour.
    pub(crate) fn color_section(&mut self, ui: &mut egui::Ui, c: Rgba, key: &str) -> Option<Rgba> {
        let pal = self.pal;
        let mut out = None;
        let doc_model = self.tab().map(|t| crate::colorui::ColorModel::for_mode(t.doc.color_mode)).unwrap_or_default();
        let mut model = self.settings.color_model.unwrap_or(doc_model);
        // The list: the colour systems, then the harmonies.
        let mut harmony = self.settings.color_harmony;
        let shown = if harmony { "Armonías" } else { crate::colorui::ColorModel::ALL.iter().find(|m| m.0 == model).map(|m| m.1).unwrap_or("RGB") };
        crate::theme::combo(("color-system", key)).width(ui.available_width()).selected_text(shown).show_ui(ui, |ui| {
            for (m, name) in crate::colorui::ColorModel::ALL {
                if ui.selectable_label(!harmony && model == m, name).clicked() {
                    model = m;
                    harmony = false;
                }
            }
            ui.separator();
            if ui.selectable_label(harmony, "Armonías").tip("La rueda de colores con sus armonías").clicked() {
                harmony = true;
            }
        });
        if harmony != self.settings.color_harmony {
            self.settings.color_harmony = harmony;
            self.settings.save();
        }
        if harmony {
            if let Some(nc) = self.harmony_inline(ui, c) {
                out = Some(nc);
            }
            return out;
        }
        if let Some(nc) = hsv_picker(ui, &pal, c) {
            out = Some(nc);
        }
        let c = out.unwrap_or(c);
        if let Some(nc) = crate::colorui::editor_body(ui, &pal, c, model) {
            out = Some(nc);
        }
        if Some(model) != self.settings.color_model && (self.settings.color_model.is_some() || model != doc_model) {
            self.settings.color_model = Some(model);
            self.settings.save();
        }
        crate::colorui::set_model(ui.ctx(), model);
        let c = out.unwrap_or(c);
        ui.horizontal(|ui| {
            // The colour itself, to drag onto any object.
            let (cr, cresp) = ui.allocate_exact_size(Vec2::new(30.0, 18.0), Sense::drag());
            crate::theme::paint_chip(ui.painter(), cr, &Paint::Solid(c), 4.0);
            crate::dropstyle::source(&cresp, crate::dropstyle::StyleDrop::Color(c));
            cresp.tip(crate::keys::os("Arrastra el color a un objeto: relleno; a su borde o con ⌥, trazo"));
            ui.label(RichText::new("Hex").size(11.0).color(pal.muted));
            let hex_key = egui::Id::new(("color-hex", key));
            let mut s = ui.data(|d| d.get_temp::<String>(hex_key)).unwrap_or_else(|| c.to_hex());
            let w = (ui.available_width() - 34.0).clamp(48.0, 76.0);
            let r = ui.add(egui::TextEdit::singleline(&mut s).desired_width(w));
            if r.changed() {
                if let Some(nc) = Rgba::parse_hex(&s) {
                    out = Some(nc.with_a(c.a));
                }
            }
            if r.has_focus() {
                ui.data_mut(|d| d.insert_temp(hex_key, s));
            } else {
                ui.data_mut(|d| d.remove::<String>(hex_key));
            }
            // The colour mixed here, kept in Muestras.
            if crate::theme::icon_button(ui, &pal, "plus", 22.0, false, "Añadir este color a Muestras").clicked() {
                self.add_swatch(c);
            }
        });
        out
    }

    /// Keeps a colour among the document's swatches (named after its Hex, or its CMYK values in
    /// a print document).
    pub(crate) fn add_swatch(&mut self, c: Rgba) {
        let Some(tab) = self.tab() else { return };
        let cmyk_doc = tab.doc.color_mode == ColorMode::Cmyk;
        if tab.doc.swatches.iter().any(|s| s.color == c) {
            let now = self.graph.now;
            self.notify("Ese color ya está en Muestras.", now);
            return;
        }
        let name = if cmyk_doc {
            let [cc, m, y, k] = c.to_cmyk();
            format!("C{:.0} M{:.0} Y{:.0} K{:.0}", cc * 100.0, m * 100.0, y * 100.0, k * 100.0)
        } else {
            format!("#{}", c.to_hex())
        };
        self.edit("Nueva muestra", |t| t.doc.swatches.push(Swatch { name, color: c, cmyk: cmyk_doc, spot: false }));
    }

    /// A swatch clicked: the fill's or the stroke's colour (or none).
    fn apply_swatch_pick(&mut self, p: Paint) {
        match p {
            Paint::Solid(c) => self.set_edit_color(c),
            Paint::None => {
                if self.color_target == ColorTarget::Fill {
                    self.fill = Paint::None;
                } else {
                    self.stroke.paint = Paint::None;
                }
                let fill = self.color_target == ColorTarget::Fill;
                self.apply_paint_to_selection(fill);
            }
            _ => {}
        }
    }

    /// The chosen objects' colours as fills (fills, letters) and as strokes, apart.
    pub(crate) fn colors_in_selection_split(&self) -> (Vec<Rgba>, Vec<Rgba>) {
        let Some(tab) = self.tab() else { return (vec![], vec![]) };
        let (mut fills, mut strokes): (Vec<Rgba>, Vec<Rgba>) = (vec![], vec![]);
        fn paint(p: &Paint, out: &mut Vec<Rgba>) {
            match p {
                Paint::None => {}
                Paint::Mesh(m) => out.extend(m.colors.iter().copied()),
                p => {
                    if let Some(g) = p.gradient() {
                        out.extend(g.stops.iter().map(|s| s.1));
                    } else if let Some(c) = p.main_color() {
                        out.push(c);
                    }
                }
            }
        }
        for n in tab.selected() {
            n.walk(&mut |n| {
                match &n.kind {
                    Kind::Shape(s) => {
                        paint(&s.fill, &mut fills);
                        if s.stroke.visible() {
                            paint(&s.stroke.paint, &mut strokes);
                        }
                    }
                    Kind::Text(t) => {
                        paint(&t.fill, &mut fills);
                        if t.stroke.visible() {
                            paint(&t.stroke.paint, &mut strokes);
                        }
                        if let Some(st) = tab.doc.story(t.story) {
                            for p in &st.paras {
                                for r in &p.runs {
                                    fills.push(r.fmt.color);
                                }
                            }
                        }
                    }
                    _ => {}
                }
                for a in &n.appearance {
                    match a {
                        Appearance::Fill(p) => paint(p, &mut fills),
                        Appearance::Stroke(st) => paint(&st.paint, &mut strokes),
                    }
                }
            });
        }
        (fills, strokes)
    }

    /// Every colour the chosen objects use: fills, strokes, gradients' colours, mesh nodes,
    /// letters (and what they hold).
    pub(crate) fn colors_in_selection(&self) -> Vec<Rgba> {
        let Some(tab) = self.tab() else { return vec![] };
        let mut out: Vec<Rgba> = vec![];
        fn paint(p: &Paint, out: &mut Vec<Rgba>) {
            match p {
                Paint::None => {}
                Paint::Mesh(m) => out.extend(m.colors.iter().copied()),
                p => {
                    if let Some(g) = p.gradient() {
                        out.extend(g.stops.iter().map(|s| s.1));
                    } else if let Some(c) = p.main_color() {
                        out.push(c);
                    }
                }
            }
        }
        for n in tab.selected() {
            n.walk(&mut |n| {
                match &n.kind {
                    Kind::Shape(s) => {
                        paint(&s.fill, &mut out);
                        if s.stroke.visible() {
                            paint(&s.stroke.paint, &mut out);
                        }
                    }
                    Kind::Text(t) => {
                        paint(&t.fill, &mut out);
                        if t.stroke.visible() {
                            paint(&t.stroke.paint, &mut out);
                        }
                        if let Some(st) = tab.doc.story(t.story) {
                            for p in &st.paras {
                                for r in &p.runs {
                                    out.push(r.fmt.color);
                                }
                            }
                        }
                    }
                    _ => {}
                }
                for a in &n.appearance {
                    match a {
                        Appearance::Fill(p) => paint(p, &mut out),
                        Appearance::Stroke(st) => paint(&st.paint, &mut out),
                    }
                }
            });
        }
        out
    }

    fn panel_swatches(&mut self, ui: &mut egui::Ui) {
        let c = self.edit_color();
        if let Some(p) = self.swatches_section(ui, "panel", c) {
            self.apply_swatch_pick(p);
        }
    }

    /// The Muestras section: the document's swatches (those the chosen objects use marked),
    /// dragged onto objects, clicked to pick (returned), double clicked to edit; «+ Color actual»
    /// keeps `current`, «+ Tinta plana» names a spot ink.
    pub(crate) fn swatches_section(&mut self, ui: &mut egui::Ui, key: &str, current: Rgba) -> Option<Paint> {
        let pal = self.pal;
        let tab = self.tab()?;
        let swatches = tab.doc.swatches.clone();
        let cmyk_doc = tab.doc.color_mode == ColorMode::Cmyk;
        let used = self.colors_in_selection();
        let is_used = |c: Rgba| c.a > 0.0 && used.iter().any(|u| (u.r - c.r).abs() < 0.003 && (u.g - c.g).abs() < 0.003 && (u.b - c.b).abs() < 0.003);
        // Which of them are fills and which strokes of the chosen objects.
        let (fills, strokes) = self.colors_in_selection_split();
        let same = |list: &Vec<Rgba>, c: Rgba| c.a > 0.0 && list.iter().any(|u| (u.r - c.r).abs() < 0.003 && (u.g - c.g).abs() < 0.003 && (u.b - c.b).abs() < 0.003);
        let used_count = swatches.iter().filter(|s| is_used(s.color)).count();
        if used_count > 0 {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 3.0;
                let (r, _) = ui.allocate_exact_size(Vec2::splat(12.0), Sense::hover());
                fill_mark(ui.painter(), r.center(), &pal);
                ui.label(RichText::new("relleno").size(11.0).color(pal.muted));
                let (r, _) = ui.allocate_exact_size(Vec2::splat(12.0), Sense::hover());
                stroke_mark(ui.painter(), r.center(), &pal);
                ui.label(RichText::new("trazo").size(11.0).color(pal.muted));
                ui.label(RichText::new(if used_count == 1 { "· 1 en la selección".to_string() } else { format!("· {used_count} en la selección") }).size(11.0).color(pal.muted));
            });
        }
        let draft_id = egui::Id::new((SWATCH_DRAFT, key));
        let mut draft: SwatchDraft = ui.ctx().data(|d| d.get_temp(draft_id)).unwrap_or_default();
        let cell = 22.0;
        let per_row = ((ui.available_width() + 4.0) / (cell + 4.0)).floor().max(1.0) as usize;
        let mut pick: Option<Paint> = None;
        let mut remove: Option<usize> = None;
        let mut toggle_spot: Option<usize> = None;
        for row in swatches.chunks(per_row).enumerate() {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                for (k, s) in row.1.iter().enumerate() {
                    let idx = row.0 * per_row + k;
                    let (r, resp) = ui.allocate_exact_size(Vec2::splat(cell), Sense::click_and_drag());
                    let paint = if s.color.a == 0.0 { Paint::None } else { Paint::Solid(s.color) };
                    // Dragged onto an object: its fill (on its edge or with ⌥, its stroke).
                    crate::dropstyle::source(&resp, match &paint {
                        Paint::Solid(c) => crate::dropstyle::StyleDrop::Color(*c),
                        p => crate::dropstyle::StyleDrop::Fill(p.clone()),
                    });
                    crate::theme::paint_chip(ui.painter(), r, &paint, 4.0);
                    if s.spot {
                        spot_mark(ui.painter(), r);
                    }
                    let in_sel = is_used(s.color);
                    let (as_fill, as_stroke) = (same(&fills, s.color), same(&strokes, s.color));
                    if as_fill {
                        fill_mark(ui.painter(), r.right_bottom() - Vec2::new(3.0, 3.0), &pal);
                    }
                    if as_stroke {
                        stroke_mark(ui.painter(), r.left_bottom() + Vec2::new(3.0, -3.0), &pal);
                    }
                    if draft.open && draft.edit == Some(idx) {
                        ui.painter().rect_stroke(r.expand(2.0), 6.0, egui::Stroke::new(2.0, pal.accent), egui::StrokeKind::Inside);
                    }
                    let values = if s.cmyk {
                        let [c, m, y, kk] = s.color.to_cmyk();
                        format!("C{:.0} M{:.0} Y{:.0} K{:.0}", c * 100.0, m * 100.0, y * 100.0, kk * 100.0)
                    } else {
                        format!("#{}", s.color.to_hex())
                    };
                    let tip = if s.spot { format!("{} — tinta plana · {values}", s.name) } else { format!("{} — {values}", s.name) };
                    let tip = match (as_fill, as_stroke) {
                        (true, true) => format!("{tip} · relleno y trazo de la selección"),
                        (true, false) => format!("{tip} · relleno de la selección"),
                        (false, true) => format!("{tip} · trazo de la selección"),
                        _ if in_sel => format!("{tip} · en la selección"),
                        _ => tip,
                    };
                    let resp = resp.tip(tip);
                    if resp.double_clicked() {
                        draft = SwatchDraft::of(idx, s);
                    } else if resp.clicked() {
                        pick = Some(paint);
                    }
                    resp.context_menu(|ui| {
                        if ui.button("Editar muestra…").clicked() {
                            draft = SwatchDraft::of(idx, s);
                            ui.close();
                        }
                        if ui.button(if s.spot { "Convertir en color de proceso" } else { "Convertir en tinta plana" }).clicked() {
                            toggle_spot = Some(idx);
                            ui.close();
                        }
                        ui.separator();
                        if ui.button("Eliminar muestra").clicked() {
                            remove = Some(idx);
                            ui.close();
                        }
                    });
                }
            });
        }
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            if ui.button("+ Color actual").tip("Guarda el color actual como muestra del documento").clicked() {
                self.add_swatch(current);
            }
            if ui.button("+ Tinta plana").tip("Una tinta con nombre que se imprime en su propia plancha, con su lineatura (Imprimir ▸ Salida ▸ Tintas planas)").clicked() {
                let n = swatches.iter().filter(|s| s.spot).count() + 1;
                let c = current;
                draft = SwatchDraft { open: true, edit: None, name: format!("Tinta plana {n}"), color: [c.r, c.g, c.b, 1.0], spot: true };
            }
        });
        // The card that names a new spot ink or edits a swatch (Pixelmator's inline popover).
        if draft.open {
            ui.add_space(4.0);
            let mut commit = false;
            let mut cancel = false;
            egui::Frame::new().fill(pal.field).stroke(egui::Stroke::new(1.0, pal.line)).corner_radius(10).inner_margin(egui::Margin::same(10)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new(if draft.edit.is_some() { "Editar muestra" } else { "Nueva tinta plana" }).font(crate::theme::semibold(12.5)).color(pal.ink));
                ui.add_space(2.0);
                egui::Grid::new(("swatch-draft-grid", key)).num_columns(2).spacing([8.0, 6.0]).show(ui, |ui| {
                    ui.label(RichText::new("Nombre").size(12.0).color(pal.muted));
                    let name = ui.add(egui::TextEdit::singleline(&mut draft.name).desired_width((ui.available_width() - 4.0).max(80.0)).hint_text("Nombre de la tinta"));
                    if name.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        commit = true;
                    }
                    ui.end_row();
                    ui.label(RichText::new("Color").size(12.0).color(pal.muted));
                    ui.horizontal(|ui| {
                        let [r, g, b, a] = draft.color;
                        let mut c = Rgba { r, g, b, a };
                        if crate::colorui::edit(ui, &mut c) {
                            draft.color = [c.r, c.g, c.b, 1.0];
                        }
                        let shown = if cmyk_doc {
                            let [cc, m, y, k] = c.to_cmyk();
                            format!("C{:.0} M{:.0} Y{:.0} K{:.0}", cc * 100.0, m * 100.0, y * 100.0, k * 100.0)
                        } else {
                            format!("#{}", c.to_hex())
                        };
                        ui.label(RichText::new(shown).size(11.0).color(pal.muted));
                    });
                    ui.end_row();
                    ui.label(RichText::new("Tipo").size(12.0).color(pal.muted));
                    let mut kind = draft.spot as u8;
                    crate::theme::segmented(ui, &pal, &mut kind, &[(1, "Tinta plana"), (0, "Proceso")], (ui.available_width() - 4.0).max(120.0));
                    draft.spot = kind == 1;
                    ui.end_row();
                });
                let [r, g, b, a] = draft.color;
                let c = Rgba { r, g, b, a };
                let clash = draft.spot && swatches.iter().enumerate().any(|(i, s)| s.spot && Some(i) != draft.edit && crate::spot::is_ink(s.color, c));
                let empty = draft.name.trim().is_empty();
                if clash {
                    ui.label(RichText::new("Ya hay una tinta plana de este color: cada tinta necesita un color propio.").size(11.0).color(pal.warn));
                }
                ui.label(
                    RichText::new(if draft.spot {
                        "Se imprime en su propia plancha con la salida «Tintas planas»; lo que la lleva se reserva en las demás planchas."
                    } else {
                        "Se imprime con las tintas de proceso (CMYK)."
                    })
                    .size(11.0)
                    .color(pal.muted),
                );
                ui.horizontal(|ui| {
                    ui.add_enabled_ui(!clash && !empty, |ui| {
                        if crate::dialogs_ui::primary(ui, &pal, if draft.edit.is_some() { "Guardar" } else { "Añadir" }) {
                            commit = true;
                        }
                    });
                    if ui.button("Cancelar").clicked() {
                        cancel = true;
                    }
                });
                if clash || empty {
                    commit = false;
                }
            });
            if commit {
                let [r, g, b, a] = draft.color;
                let c = Rgba { r, g, b, a };
                let (name, spot, edit) = (draft.name.trim().to_string(), draft.spot, draft.edit);
                match edit {
                    None => self.edit("Nueva tinta plana", |t| t.doc.swatches.push(Swatch { name, color: c, cmyk: cmyk_doc, spot })),
                    Some(i) => self.edit("Editar muestra", |t| {
                        let Some(s) = t.doc.swatches.get(i).cloned() else { return };
                        // A spot ink's objects follow its new colour, so they stay on its plate.
                        if s.spot && !crate::spot::is_ink(s.color, c) {
                            crate::spot::recolor(&mut t.doc, s.color, c);
                        }
                        if let Some(sw) = t.doc.swatches.get_mut(i) {
                            sw.name = name;
                            sw.color = Rgba { a: s.color.a, ..c };
                            sw.spot = spot;
                        }
                    }),
                }
                draft = SwatchDraft::default();
            } else if cancel {
                draft = SwatchDraft::default();
            }
        }
        ui.ctx().data_mut(|d| d.insert_temp(draft_id, draft));
        // A spot ink (or a tint of one) as the colour: how much of the ink, its tint.
        if let Some((name, ink, k)) = swatches.iter().filter(|s| s.spot).find_map(|s| crate::spot::tint_of(current, s.color).map(|k| (s.name.clone(), s.color, k))) {
            let mut pct = k * 100.0;
            if crate::theme::pslider(ui, &format!("Matiz de «{name}»"), &mut pct, 0.0..=100.0, " %", 0, false).tip("El porcentaje de la tinta plana: se imprime en su plancha con esa trama").changed() {
                pick = Some(Paint::Solid(crate::spot::tint(ink, pct / 100.0)));
            }
        }
        crate::theme::note(ui, "Clic aplica la muestra; arrástrala a un objeto (a su borde o con ⌥, a su trazado). Doble clic la edita y clic derecho da más opciones. Las tintas planas llevan ◉.");
        if let Some(i) = toggle_spot {
            self.edit("Tinta plana", |t| {
                if let Some(s) = t.doc.swatches.get_mut(i) {
                    s.spot = !s.spot;
                }
            });
        }
        if let Some(i) = remove {
            self.edit("Eliminar muestra", |t| {
                if i < t.doc.swatches.len() {
                    t.doc.swatches.remove(i);
                }
            });
        }
        pick
    }

    fn panel_gradient(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal;
        let Some(tab) = self.tab() else { return };
        let sel = tab.first_selected().and_then(|n| if let Kind::Shape(s) = &n.kind { Some((n.id, s.fill.clone())) } else { None });
        let Some((id, fill)) = sel else {
            ui.label(RichText::new("Sin forma elegida").size(12.0).color(pal.muted)).tip("Selecciona una forma para editar su degradado. La herramienta Degradado (G) lo dibuja arrastrando.");
            return;
        };
        let mut kind = match &fill {
            Paint::Linear(_) => 1,
            Paint::Radial(_) => 2,
            _ => 0,
        };
        let before_kind = kind;
        crate::theme::segmented(ui, &pal, &mut kind, &[(0, "Sólido"), (1, "Lineal"), (2, "Radial")], ui.available_width());
        let mut g = match &fill {
            Paint::Solid(c) => Gradient::linear(*c, Rgba::WHITE),
            other => other.gradient().cloned().unwrap_or_else(|| Gradient::linear(Rgba::hex(0xB595FF), Rgba::hex(0x5A22B8))),
        };
        let gb = g.clone();
        let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 22.0), Sense::hover());
        crate::theme::paint_chip(ui.painter(), r, &Paint::Linear(g.clone()), 4.0);
        let mut del = None;
        for (i, s) in g.stops.iter_mut().enumerate() {
            ui.horizontal(|ui| {
                crate::colorui::edit(ui, &mut s.1);
                let mut t = s.0 * 100.0;
                let room = (ui.available_width() - 28.0).max(90.0);
                if crate::theme::pslider_sized(ui, room, "Posición", &mut t, 0.0..=100.0, " %", 0, false).changed() {
                    s.0 = t / 100.0;
                }
                if crate::theme::icon_button(ui, &pal, "minus", 20.0, false, "Quitar parada").clicked() {
                    del = Some(i);
                }
            });
        }
        if let Some(i) = del {
            if g.stops.len() > 2 {
                g.stops.remove(i);
            }
        }
        if ui.button("+ Añadir parada").clicked() {
            let c = g.color_at(0.5);
            g.stops.push((0.5, c));
        }
        g.stops.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
        ui.horizontal(|ui| {
            ui.label("Dirección");
            for (label, s, e) in [("→", [0.0, 0.5], [1.0, 0.5]), ("↓", [0.5, 0.0], [0.5, 1.0]), ("↘", [0.0, 0.0], [1.0, 1.0]), ("↗", [0.0, 1.0], [1.0, 0.0])] {
                if ui.button(label).clicked() {
                    g.start = s;
                    g.end = e;
                }
            }
        });
        if kind != before_kind || g != gb {
            let new = match kind {
                0 => Paint::Solid(g.stops.first().map(|s| s.1).unwrap_or(Rgba::BLACK)),
                1 => Paint::Linear(Gradient { start: if before_kind == 2 { [0.0, 0.5] } else { g.start }, end: if before_kind == 2 { [1.0, 0.5] } else { g.end }, ..g.clone() }),
                _ => Paint::Radial(Gradient { start: if before_kind != 2 { [0.5, 0.5] } else { g.start }, end: if before_kind != 2 { [1.0, 0.5] } else { g.end }, ..g.clone() }),
            };
            self.fill = new.clone();
            self.live_edit("Degradado", |t| {
                if let Some(Node { kind: Kind::Shape(s), .. }) = t.doc.get_mut(id) {
                    s.fill = new;
                }
            });
        }
    }

    pub(crate) fn panel_brushes(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal;
        let presets: [(&str, f32, f32, f32, f32); 6] = [("Redondo suave", 48.0, 0.0, 0.8, 1.0), ("Redondo duro", 24.0, 0.9, 1.0, 1.0), ("Aerógrafo", 120.0, 0.0, 0.12, 1.0), ("Lápiz técnico", 4.0, 1.0, 1.0, 1.0), ("Tiza", 36.0, 0.4, 0.35, 0.8), ("Rotulador", 18.0, 0.75, 0.9, 0.7)];
        for (name, size, hard, flow, opacity) in presets {
            let (r, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 30.0), Sense::click());
            let on = (self.brush.size - size).abs() < 0.5 && (self.brush.hardness - hard).abs() < 0.01;
            if on {
                ui.painter().rect_filled(r, CornerRadius::same(6), pal.sel);
            } else if resp.hovered() {
                ui.painter().rect_filled(r, CornerRadius::same(6), pal.hover);
            }
            // A sample stroke drawn with the preset's softness.
            let y = r.center().y;
            let w = (size / 6.0).clamp(1.5, 9.0);
            for i in 0..24 {
                let t = i as f32 / 23.0;
                let x = r.left() + 8.0 + t * 90.0;
                let yy = y + (t * 6.28).sin() * 5.0;
                let a = (flow * 255.0 * (0.4 + 0.6 * hard)) as u8;
                ui.painter().circle_filled(egui::pos2(x, yy), w, Color32::from_rgba_unmultiplied(pal.ink.r(), pal.ink.g(), pal.ink.b(), a.max(30)));
            }
            ui.painter().text(egui::pos2(r.left() + 110.0, y), egui::Align2::LEFT_CENTER, name, egui::FontId::proportional(12.5), pal.ink);
            if resp.clicked() {
                self.brush.size = size;
                self.brush.hardness = hard;
                self.brush.flow = flow;
                self.brush.opacity = opacity;
                if !crate::tools::is_pixel_brush(self.tool()) {
                    self.set_tool(crate::tools::Tool::Brush);
                }
            }
        }
        ui.add_space(6.0);
        let b = &mut self.brush;
        crate::theme::slider(ui, "Tamaño", &mut b.size, 1.0..=1000.0, " px");
        let mut h = b.hardness * 100.0;
        if crate::theme::slider(ui, "Dureza", &mut h, 0.0..=100.0, " %").changed() {
            b.hardness = h / 100.0;
        }
        let mut o = b.opacity * 100.0;
        if crate::theme::slider(ui, "Opacidad", &mut o, 1.0..=100.0, " %").changed() {
            b.opacity = o / 100.0;
        }
        let mut f = b.flow * 100.0;
        if crate::theme::slider(ui, "Flujo", &mut f, 1.0..=100.0, " %").changed() {
            b.flow = f / 100.0;
        }
        let mut s = b.spacing * 100.0;
        if crate::theme::slider(ui, "Espaciado", &mut s, 2.0..=200.0, " %").changed() {
            b.spacing = s / 100.0;
        }
    }

    fn panel_histogram(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal;
        let Some(tab) = self.tab() else { return };
        let page = tab.page;
        let Some(pg) = tab.pages().get(page) else { return };
        let scale = (300.0 / pg.w.max(pg.h)).min(1.0);
        let Some(comp) = self.composite(page, scale) else { return };
        let h = crate::raster::histogram(&comp);
        let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 110.0), Sense::hover());
        ui.painter().rect_filled(r, CornerRadius::same(6), pal.field);
        let max = h.iter().flat_map(|c| c.iter()).copied().max().unwrap_or(1).max(1) as f32;
        let cols = [Color32::from_rgba_unmultiplied(255, 70, 70, 110), Color32::from_rgba_unmultiplied(70, 220, 90, 110), Color32::from_rgba_unmultiplied(80, 140, 255, 110), Color32::from_rgba_unmultiplied(220, 220, 220, 160)];
        for (ch, col) in cols.iter().enumerate() {
            for i in 0..256 {
                let v = (h[ch][i] as f32 / max).sqrt();
                let x = r.left() + r.width() * i as f32 / 256.0;
                ui.painter().line_segment([egui::pos2(x, r.bottom()), egui::pos2(x, r.bottom() - v * (r.height() - 4.0))], Stroke::new(r.width() / 256.0 + 0.4, *col));
            }
        }
        crate::theme::note(ui, "Rojo, verde, azul y luminosidad del Lienzo actual.");
    }

    fn panel_navigator(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal;
        let ctx = ui.ctx().clone();
        let Some(ai) = (!self.docs.is_empty()).then_some(self.active) else { return };
        let page = self.docs[ai].page;
        let mut budget = 1;
        let tex = self.navigator_thumb(&ctx, page, &mut budget);
        let tab = &self.docs[ai];
        let Some(pg) = tab.pages().get(page) else { return };
        let w = ui.available_width();
        let h = (w * (pg.h / pg.w) as f32).min(200.0);
        let w = h * (pg.w / pg.h) as f32;
        let (r, resp) = ui.allocate_exact_size(Vec2::new(w, h), Sense::click_and_drag());
        ui.painter().rect_filled(r, 0.0, Color32::WHITE);
        if let Some(t) = tex {
            ui.painter().image(t.id(), r, Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)), Color32::WHITE);
        }
        // The part of the page the canvas shows.
        let view = tab.view_rect;
        if view.is_positive() {
            let o = tab.origins()[page];
            let a = crate::canvas::screen_to_board(tab, view, view.min);
            let b = crate::canvas::screen_to_board(tab, view, view.max);
            let s = w as f64 / pg.w;
            let vr = Rect::from_min_max(egui::pos2(r.left() + ((a.x - o.x) * s) as f32, r.top() + ((a.y - o.y) * s) as f32), egui::pos2(r.left() + ((b.x - o.x) * s) as f32, r.top() + ((b.y - o.y) * s) as f32)).intersect(r.expand(2.0));
            ui.painter().rect_stroke(vr, 0.0, Stroke::new(1.5, Color32::from_rgb(0xE5, 0x3E, 0x3E)), egui::StrokeKind::Middle);
        }
        if let Some(p) = resp.interact_pointer_pos().filter(|_| resp.clicked() || resp.dragged()) {
            let s = pg.w / w as f64;
            let o = tab.origins()[page];
            let target = kurbo::Point::new(o.x + (p.x - r.left()) as f64 * s, o.y + (p.y - r.top()) as f64 * s);
            let t = &mut self.docs[ai];
            let z = t.zoom;
            let vr = t.view_rect;
            t.pan = Vec2::new(vr.width() / 2.0 - (target.x * z) as f32, vr.height() / 2.0 - (target.y * z) as f32);
        }
        ui.add_space(6.0);
        let t = &mut self.docs[ai];
        let mut z = (t.zoom * 100.0) as f32;
        if crate::theme::pslider(ui, "Zoom", &mut z, 5.0..=1600.0, " %", 0, true).changed() {
            crate::canvas::set_zoom_center(t, z as f64 / 100.0);
        }
        let _ = pal;
    }

    fn navigator_thumb(&mut self, ctx: &egui::Context, page: usize, budget: &mut u32) -> Option<egui::TextureHandle> {
        let ai = self.active;
        let tab = &self.docs[ai];
        let key = (tab.masters_view, page + 100_000);
        if let Some((r, t)) = tab.thumbs.get(&key) {
            if *r == tab.rev || *budget == 0 {
                return Some(t.clone());
            }
        }
        *budget = budget.saturating_sub(1);
        let pg = tab.pages().get(page)?;
        let scale = (420.0 / pg.w.max(pg.h)).min(2.0);
        let rctx = crate::render::Ctx { doc: &tab.doc, fonts: &self.fonts, layouts: &tab.layouts, outline: false, draft: true, page_number: std::cell::Cell::new(Some(tab.doc.page_number(page))), grid: None, stitches: false };
        let pm = crate::render::render_page_image(&rctx, pg, scale, false)?;
        let img = egui::ColorImage::from_rgba_premultiplied([pm.width() as usize, pm.height() as usize], pm.data());
        let tex = ctx.load_texture(format!("nav-{ai}"), img, egui::TextureOptions::LINEAR);
        let rev = tab.rev;
        self.docs[ai].thumbs.insert(key, (rev, tex.clone()));
        Some(tex)
    }

    fn panel_info(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal;
        let Some(tab) = self.tab() else { return };
        let k = tab.doc.unit.pts(tab.doc.dpi);
        let u = tab.doc.unit.short();
        // Each item's name over its value (Pixelmator's Info): the values wrap inside the
        // palette, however long they are.
        let item = |ui: &mut egui::Ui, name: &str, value: String| {
            ui.label(RichText::new(name).size(11.0).color(pal.muted));
            ui.add(egui::Label::new(RichText::new(value).size(12.0).color(pal.ink)).wrap());
            ui.add_space(3.0);
        };
        if let Some((pg, p)) = self.cursor_pt {
            let z = tab.zero_of(pg);
            item(ui, "Puntero", format!("X {:.1}  Y {:.1} {u}", (p.x - z.x) / k, (p.y - z.y) / k));
        }
        if let Some(b) = tab.sel_bounds() {
            item(ui, "Selección", format!("{:.1} × {:.1} {u}", b.width() / k, b.height() / k));
        }
        if let Some(s) = &tab.psel {
            if let Some((x0, y0, x1, y1)) = s.bounds_px() {
                let f = tab.doc.dpi / 72.0 / s.scale;
                item(ui, "Píxeles seleccionados", format!("{:.0} × {:.0} px", (x1 - x0) as f64 * f, (y1 - y0) as f64 * f));
            }
        }
        item(ui, "Documento", format!("{} Lienzo{} · {:.0} ppp", tab.doc.pages.len(), if tab.doc.pages.len() == 1 { "" } else { "s" }, tab.doc.dpi));
        let mut counts = (0, 0, 0, 0);
        tab.doc.all_nodes(&mut |n| match n.kind {
            Kind::Shape(_) => counts.0 += 1,
            Kind::Text(_) => counts.1 += 1,
            Kind::Pixel(_) => counts.2 += 1,
            Kind::Adjust(_) => counts.3 += 1,
            _ => {}
        });
        item(ui, "Objetos", format!("{} formas · {} textos · {} píxeles · {} ajustes", counts.0, counts.1, counts.2, counts.3));
    }

    fn panel_history(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal;
        let Some(tab) = self.tab() else { return };
        let labels: Vec<String> = tab.undo.iter().map(|(l, _)| l.clone()).collect();
        let redo: Vec<String> = tab.redo.iter().rev().map(|(l, _)| l.clone()).collect();
        let mut go: Option<usize> = None;
        let row = |ui: &mut egui::Ui, text: &str, on: bool, future: bool| -> bool {
            let (r, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 22.0), Sense::click());
            if on {
                ui.painter().rect_filled(r, CornerRadius::same(5), pal.sel);
            } else if resp.hovered() {
                ui.painter().rect_filled(r, CornerRadius::same(5), pal.hover);
            }
            ui.painter().text(egui::pos2(r.left() + 8.0, r.center().y), egui::Align2::LEFT_CENTER, text, egui::FontId::proportional(12.5), if future { pal.faint } else { pal.ink });
            resp.clicked()
        };
        if row(ui, "Estado inicial", labels.is_empty(), false) {
            go = Some(0);
        }
        for (i, l) in labels.iter().enumerate() {
            if row(ui, l, i + 1 == labels.len(), false) {
                go = Some(i + 1);
            }
        }
        for (j, l) in redo.iter().enumerate() {
            if row(ui, l, false, true) {
                go = Some(labels.len() + j + 1);
            }
        }
        if let Some(i) = go {
            if let Some(t) = self.tab_mut() {
                t.goto_history(i);
            }
        }
    }
}

/// A colour picker in the system's manner: a saturation–brightness square and a hue bar.
/// Returns the new colour while it's being changed.
pub fn hsv_picker(ui: &mut egui::Ui, pal: &Pal, c: Rgba) -> Option<Rgba> {
    use egui::epaint::{Mesh, Vertex};
    let key = ui.id().with("hsv-hue");
    let [h0, s0, v0] = c.to_hsv();
    // Keep the hue while the colour is grey (where it would be lost).
    let hue = if s0 < 0.01 || v0 < 0.01 { ui.data(|d| d.get_temp::<f32>(key)).unwrap_or(h0) } else { h0 };
    let w = ui.available_width();
    let (sq, resp) = ui.allocate_exact_size(Vec2::new(w, 120.0), Sense::click_and_drag());
    let pure = crate::theme::to_c32(Rgba::from_hsv(hue, 1.0, 1.0));
    let mut mesh = Mesh::default();
    let uv = egui::pos2(0.0, 0.0);
    let add = |m: &mut Mesh, p: egui::Pos2, col: Color32| m.vertices.push(Vertex { pos: p, uv, color: col });
    add(&mut mesh, sq.left_top(), Color32::WHITE);
    add(&mut mesh, sq.right_top(), pure);
    add(&mut mesh, sq.right_bottom(), pure);
    add(&mut mesh, sq.left_bottom(), Color32::WHITE);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    add(&mut mesh, sq.left_top(), Color32::TRANSPARENT);
    add(&mut mesh, sq.right_top(), Color32::TRANSPARENT);
    add(&mut mesh, sq.right_bottom(), Color32::BLACK);
    add(&mut mesh, sq.left_bottom(), Color32::BLACK);
    mesh.add_triangle(4, 5, 6);
    mesh.add_triangle(4, 6, 7);
    ui.painter().add(egui::Shape::mesh(mesh));
    ui.painter().rect_stroke(sq, CornerRadius::same(6), Stroke::new(1.0, pal.line), egui::StrokeKind::Inside);
    let knob = egui::pos2(sq.left() + s0 * sq.width(), sq.top() + (1.0 - v0) * sq.height());
    ui.painter().circle_stroke(knob, 6.0, Stroke::new(2.0, Color32::WHITE));
    ui.painter().circle_stroke(knob, 7.5, Stroke::new(1.0, Color32::from_black_alpha(120)));
    let mut out = None;
    if let Some(p) = resp.interact_pointer_pos().filter(|_| resp.dragged() || resp.clicked()) {
        let s = ((p.x - sq.left()) / sq.width()).clamp(0.0, 1.0);
        let v = (1.0 - (p.y - sq.top()) / sq.height()).clamp(0.0, 1.0);
        out = Some(Rgba::from_hsv(hue, s, v).with_a(c.a));
        ui.data_mut(|d| d.insert_temp(key, hue));
    }
    ui.add_space(4.0);
    let (bar, bresp) = ui.allocate_exact_size(Vec2::new(w, 14.0), Sense::click_and_drag());
    let mut hm = Mesh::default();
    let n = 12;
    for i in 0..=n {
        let t = i as f32 / n as f32;
        let col = crate::theme::to_c32(Rgba::from_hsv(t * 360.0, 1.0, 1.0));
        let x = bar.left() + t * bar.width();
        hm.vertices.push(Vertex { pos: egui::pos2(x, bar.top()), uv, color: col });
        hm.vertices.push(Vertex { pos: egui::pos2(x, bar.bottom()), uv, color: col });
        if i > 0 {
            let k = (i * 2) as u32;
            hm.add_triangle(k - 2, k - 1, k);
            hm.add_triangle(k - 1, k, k + 1);
        }
    }
    ui.painter().add(egui::Shape::mesh(hm));
    let hx = bar.left() + hue / 360.0 * bar.width();
    ui.painter().rect_stroke(Rect::from_center_size(egui::pos2(hx, bar.center().y), Vec2::new(6.0, 18.0)), CornerRadius::same(3), Stroke::new(2.0, Color32::WHITE), egui::StrokeKind::Middle);
    if let Some(p) = bresp.interact_pointer_pos().filter(|_| bresp.dragged() || bresp.clicked()) {
        let h = ((p.x - bar.left()) / bar.width()).clamp(0.0, 1.0) * 360.0;
        ui.data_mut(|d| d.insert_temp(key, h));
        let (s, v) = if s0 < 0.01 && v0 < 0.01 { (1.0, 1.0) } else { (s0.max(0.05), v0.max(0.05)) };
        out = Some(Rgba::from_hsv(h, s, v).with_a(c.a));
    }
    out
}

/// A small muted note; it wraps at the room left (beside a control too), never past its card.
pub fn small_label(ui: &mut egui::Ui, pal: &Pal, s: &str) {
    ui.add(egui::Label::new(RichText::new(s).size(11.0).color(pal.muted)).wrap());
}

pub fn section(ui: &mut egui::Ui, pal: &Pal, s: &str) {
    section_title(ui, pal, s);
}

/// The egui memory key of the Muestras card that names or edits a swatch.
pub(crate) const SWATCH_DRAFT: &str = "presscraft-swatch-draft";

/// The swatch being named or edited in Muestras: a new spot ink (`edit` none) or the swatch at
/// `edit`.
#[derive(Clone, Default)]
pub(crate) struct SwatchDraft {
    pub open: bool,
    pub edit: Option<usize>,
    pub name: String,
    pub color: [f32; 4],
    pub spot: bool,
}

impl SwatchDraft {
    fn of(i: usize, s: &Swatch) -> SwatchDraft {
        SwatchDraft { open: true, edit: Some(i), name: s.name.clone(), color: [s.color.r, s.color.g, s.color.b, 1.0], spot: s.spot }
    }
}

/// A spot ink's mark on its swatch: a small white disc with an ink dot in its lower right
/// corner (as Illustrator and InDesign mark spot colours).
fn spot_mark(p: &egui::Painter, r: Rect) {
    let c = egui::pos2(r.right() - 5.0, r.bottom() - 5.0);
    p.circle(c, 4.2, Color32::WHITE, Stroke::new(0.8, Color32::from_black_alpha(110)));
    p.circle_filled(c, 1.7, Color32::from_gray(30));
}

/// The mark on a swatch the chosen objects use: a small dot in the accent colour, ringed white.
/// A swatch used as a fill of the chosen objects: a small filled square.
pub(crate) fn fill_mark(p: &egui::Painter, at: egui::Pos2, pal: &crate::theme::Pal) {
    let r = egui::Rect::from_center_size(at, Vec2::splat(7.0));
    p.rect_filled(r.expand(1.2), 2.0, egui::Color32::WHITE);
    p.rect_filled(r, 1.5, pal.accent);
}

/// A swatch used as a stroke of the chosen objects: a small ring.
pub(crate) fn stroke_mark(p: &egui::Painter, at: egui::Pos2, pal: &crate::theme::Pal) {
    p.circle_filled(at, 4.6, egui::Color32::WHITE);
    p.circle_stroke(at, 3.0, egui::Stroke::new(1.8, pal.accent));
}
