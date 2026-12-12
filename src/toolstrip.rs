//! The tools bar on the left, drawn the way Pixelmator Pro draws its tools: one column of tool
//! buttons on a floating card (two or three when the window is too short for one), the tool in
//! use on a round highlight, sections set apart, and the colour chips at the bottom. Buttons that
//! hold several tools carry the system's small chevron; holding them down, right-clicking them or
//! clicking the chevron opens their list beside the bar — each tool with its icon, its name, what
//! it does and its key. Resting the pointer on a button shows its help beside the bar, never over
//! the button; Visualización ▸ Información emergente turns that help off.

use crate::app::{App, ColorTarget, Flyout, Persona};
use crate::model::{Paint, Rgba, ShapeKind};
use crate::theme::{chevron, Dir};
use crate::tools::{groups_for, info, Group, Tool};
use eframe::egui::{self, Align2, Color32, CornerRadius, FontId, Rect, RichText, Sense, Stroke, Vec2};
use crate::theme::Tip;

/// One tool button.
pub const CELL: f32 = 34.0;
/// The gap between sections.
const SEP: f32 = 10.0;
/// Inside the card.
const PAD: f32 = 6.0;
/// Between the card and the window's edge, the top bar and the next card (the sidebars' gap).
const MARGIN: f32 = crate::sidebar::GAP;
/// The colour chips at the bottom.
const CHIPS_H: f32 = 60.0;

/// How many columns the bar needs to fit in `height`.
pub fn columns(p: Persona, height: f32) -> usize {
    let groups = groups_for(p);
    let seps = groups.iter().filter(|g| g.is_none()).count();
    let need = |cols: usize| -> f32 {
        let (mut rows, mut n) = (0usize, 0usize);
        for g in &groups {
            if g.is_some() {
                n += 1;
            } else {
                rows += n.div_ceil(cols);
                n = 0;
            }
        }
        rows += n.div_ceil(cols);
        rows as f32 * CELL + seps as f32 * SEP + 2.0 * PAD + 2.0 * MARGIN + CHIPS_H
    };
    (1..=3).find(|c| need(*c) <= height).unwrap_or(3)
}

/// The bar's width for `cols` columns.
pub fn width(cols: usize) -> f32 {
    cols as f32 * CELL + 2.0 * PAD + 2.0 * MARGIN
}

/// What a tool does, in a few words (the tools bar's help and lists).
pub fn about(t: Tool) -> &'static str {
    match t {
        Tool::Move => "Selecciona, mueve, escala y gira objetos",
        Tool::Trace => "Convierte fotos, dibujos y logotipos en curvas",
        Tool::Diagram => "Mapas mentales, organigramas y flujos que se ordenan solos",
        Tool::GraphLink => "Une dos nodos de un diagrama con una línea",
        Tool::Chart => "Gráficos de columnas, sectores, líneas y más desde una tabla",
        Tool::Node => "Edita los nodos y curvas de un trazado",
        Tool::Hand => "Desplaza la vista arrastrando",
        Tool::Zoom => "Clic acerca, con ⌥ aleja; arrastra un área",
        Tool::Eyedropper => "Toma un color del documento",
        Tool::Pen => "Dibuja curvas Bézier nodo a nodo",
        Tool::Pencil => "Dibuja a mano alzada y suaviza el trazo",
        Tool::VBrush => "Línea de pincel que se afina en las puntas",
        Tool::Rect => "Rectángulos; con Mayús, cuadrados",
        Tool::Ellipse => "Elipses; con Mayús, círculos",
        Tool::Polygon => "Polígonos regulares de varios lados",
        Tool::Star => "Estrellas de puntas y radio ajustables",
        Tool::Shape(k) => shape_about(k),
        Tool::Line => "Líneas rectas; con Mayús, cada 45°",
        Tool::ArtText => "Clic: texto artístico. Arrastre: marco de texto",
        Tool::FrameText => "Marcos de texto con columnas enlazables",
        Tool::Gradient => "Degradados lineales, radiales y cónicos",
        Tool::Fill => "Rellena el objeto con el color actual",
        Tool::Knife => "Corta trazados y formas en dos",
        Tool::RectFrame => "Marco rectangular para colocar imágenes",
        Tool::EllipseFrame => "Marco elíptico para colocar imágenes",
        Tool::MarqueeRect => "Selección rectangular de píxeles",
        Tool::MarqueeEllipse => "Selección elíptica de píxeles",
        Tool::Lasso => "Selección de píxeles a mano alzada",
        Tool::PolyLasso => "Selección con segmentos rectos",
        Tool::Wand => "Selecciona píxeles de color parecido",
        Tool::Crop => "Recorta el Lienzo o la imagen",
        Tool::Brush => "Pinta píxeles con dureza y flujo",
        Tool::PixelPencil => "Pinta píxeles nítidos, sin suavizado",
        Tool::Eraser => "Borra píxeles hasta dejarlos transparentes",
        Tool::Bucket => "Rellena un área de color parecido",
        Tool::Clone => "Copia una zona de la imagen sobre otra",
        Tool::Blur => "Suaviza los detalles donde pintas",
        Tool::Sharpen => "Realza los detalles donde pintas",
        Tool::Smudge => "Arrastra y mezcla los colores",
        Tool::Dodge => "Aclara las zonas que pintas",
        Tool::Burn => "Oscurece las zonas que pintas",
        Tool::Sponge => "Satura o desatura donde pintas",
        Tool::Rect3 => "Rectángulo girado: base en dos clics y alto",
        Tool::Ellipse3 => "Elipse girada: eje en dos clics y ancho",
        Tool::Cell => "Celdas de las tablas: elegirlas, combinarlas y escribir en ellas",
        Tool::Pack => "Cajas, sobres y bolsas a medida, con su troquel",
        Tool::Stitch => "Convierte cualquier objeto en bordado",
        Tool::Calligraphic => "Trazo de plumilla, grueso según el ángulo",
        Tool::Mesh => "Relleno de malla con un color por nodo",
        Tool::Outline => "Grosor, estilo, puntas y flechas del trazado",
        Tool::Transparency => "Transparencia uniforme o degradada",
        Tool::Shadow => "Sombra paralela que se arrastra",
        Tool::Extrude => "Extrusión en tres dimensiones",
        Tool::Envelope => "Deforma el objeto con una envoltura",
        Tool::Perspective => "Perspectiva con cuatro esquinas",
        Tool::PageTool => "Cambia el tamaño del Lienzo arrastrando",
        Tool::Heal => "Corrige imperfecciones con su entorno",
        Tool::Solarize => "Invierte los tonos claros donde pintas",
        Tool::VEraser => "Borra partes de los objetos por donde pasas",
        Tool::Contour => "Contornos concéntricos por dentro o por fuera",
        Tool::Blend => "Pasos intermedios de un objeto a otro",
        Tool::Dimension => "Cotas que miden y siguen a los objetos",
        Tool::Measure => "Mide distancias y ángulos al momento",
        Tool::Code => "Códigos de barras, QR y bidimensionales",
        Tool::Formula => "Fórmulas y ecuaciones editables",
        Tool::Deck => "Vistas de la presentación sobre el Lienzo",
    }
}

/// What each shape is for (the Shapes and Flowchart lists).
fn shape_about(k: ShapeKind) -> &'static str {
    match k {
        ShapeKind::Triangle => "Triángulo de vértice ajustable",
        ShapeKind::Diamond => "Rombo de cuatro lados iguales",
        ShapeKind::Trapezoid => "Trapecio de lados inclinados ajustables",
        ShapeKind::Arrow => "Flecha de punta y grosor ajustables",
        ShapeKind::DoubleArrow => "Flecha con punta en los dos extremos",
        ShapeKind::Heart => "Corazón simétrico",
        ShapeKind::Donut => "Anillo de grosor ajustable",
        ShapeKind::Pie => "Sector circular de ángulo ajustable",
        ShapeKind::Crescent => "Media luna",
        ShapeKind::Cog => "Rueda dentada",
        ShapeKind::Callout => "Bocadillo rectangular para diálogos",
        ShapeKind::CalloutRound => "Bocadillo redondeado para diálogos",
        ShapeKind::CalloutCloud => "Bocadillo de pensamiento",
        ShapeKind::Cloud => "Nube de bordes redondeados",
        ShapeKind::Spiral => "Espiral de vueltas ajustables",
        ShapeKind::Cross => "Cruz de brazos ajustables",
        ShapeKind::Lightning => "Rayo en zigzag",
        ShapeKind::Smiley => "Cara sonriente",
        ShapeKind::Burst => "Estallido de puntas para avisos y ofertas",
        ShapeKind::FlowProcess => "Diagrama: un paso o acción del proceso",
        ShapeKind::FlowDecision => "Diagrama: una pregunta con varias salidas",
        ShapeKind::FlowTerminator => "Diagrama: el inicio o el final",
        ShapeKind::FlowData => "Diagrama: entrada o salida de datos",
        ShapeKind::FlowDocument => "Diagrama: un documento o informe",
        ShapeKind::FlowPredefined => "Diagrama: un subproceso definido aparte",
        ShapeKind::FlowManualInput => "Diagrama: datos escritos a mano",
        ShapeKind::FlowPreparation => "Diagrama: preparación o arranque",
        ShapeKind::FlowDatabase => "Diagrama: una base de datos",
        ShapeKind::FlowConnector => "Diagrama: une partes del diagrama",
        ShapeKind::FlowOffPage => "Diagrama: sigue en otro Lienzo",
        ShapeKind::FlowDelay => "Diagrama: una espera o retraso",
        ShapeKind::FlowManualOp => "Diagrama: una operación manual",
        ShapeKind::FlowDisplay => "Diagrama: información en pantalla",
        ShapeKind::RightTriangle => "Triángulo con un ángulo recto",
        ShapeKind::Parallelogram => "Paralelogramo de inclinación ajustable",
        ShapeKind::Semicircle => "Medio círculo",
        ShapeKind::QuarterCircle => "Un cuarto de círculo",
        ShapeKind::Segment => "Segmento de círculo cortado por una cuerda",
        ShapeKind::Arc => "Arco grueso de ángulo ajustable",
        ShapeKind::Tear => "Lágrima o gota",
        ShapeKind::Leaf => "Hoja de dos curvas",
        ShapeKind::Frame => "Marco rectangular de grosor ajustable",
        ShapeKind::Corner => "Esquina en L de grosor ajustable",
        ShapeKind::RoundCorner => "Esquina curva (un cuarto de anillo)",
        ShapeKind::XMark => "Aspa (×) de grosor ajustable",
        ShapeKind::Check => "Marca de visto (✓)",
        ShapeKind::Cylinder => "Cilindro con su borde superior",
        ShapeKind::Cube => "Cubo en perspectiva isométrica",
        ShapeKind::DoubleStar => "Estrella de puntas largas y cortas",
        ShapeKind::SquareStar => "Estrella de puntas cuadradas",
        ShapeKind::Seal => "Sello de borde ondulado",
        ShapeKind::Sun => "Sol con sus rayos",
        ShapeKind::Flower => "Flor de pétalos redondos",
        ShapeKind::Gem => "Gema tallada",
        ShapeKind::Chevron => "Galón que señala a la derecha",
        ShapeKind::HomePlate => "Pentágono con punta de flecha",
        ShapeKind::QuadArrow => "Flecha hacia los cuatro lados",
        ShapeKind::CurvedArrow => "Flecha que gira en arco",
        ShapeKind::UTurnArrow => "Flecha que da la vuelta",
        ShapeKind::CircularArrow => "Flecha en círculo (repetir, actualizar)",
        ShapeKind::CalloutEllipse => "Bocadillo elíptico para diálogos",
        ShapeKind::Bookmark => "Marcador de Lienzo",
        ShapeKind::Tag => "Etiqueta con su agujero",
        ShapeKind::Shield => "Escudo",
        ShapeKind::Flag => "Bandera ondeando en su mástil",
        ShapeKind::Pin => "Marcador de mapa",
        ShapeKind::House => "Casa con su puerta",
        ShapeKind::Ribbon => "Cinta o banderola para títulos",
        ShapeKind::Cat => "Cabeza de gato",
    }
}

impl App {
    /// The tool a group's button shows: the one in use, or the group's last used.
    fn shown_tool(&self, g: &Group) -> Tool {
        let cur = if self.tool() == Tool::Node { Tool::Move } else { self.tool() };
        if g.tools.contains(&cur) {
            cur
        } else {
            self.group_pick.get(g.name).copied().filter(|t| g.tools.contains(t)).unwrap_or(g.tools[0])
        }
    }

    /// The tools bar (left).
    pub fn tool_strip(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal;
        let full = ui.max_rect();
        let cols = columns(self.persona, full.height());
        let card = full.shrink(MARGIN);
        crate::theme::paint_card(ui, card, &pal);
        ui.data_mut(|d| d.insert_temp(egui::Id::new("strip-right"), card.right()));
        let groups = groups_for(self.persona);
        // Editing nodes is the Selection tool's: its button stays lit.
        let cur = if self.tool() == Tool::Node { Tool::Move } else { self.tool() };
        let now = ui.input(|i| i.time);
        let mut pick: Option<Tool> = None;
        let mut open: Option<(usize, Rect)> = None;
        let mut hovered: Option<(usize, Rect)> = None;
        let x0 = card.left() + PAD;
        let mut y = card.top() + PAD;
        let mut col = 0usize;
        for (gi, g) in groups.iter().enumerate() {
            let Some(g) = g else {
                if col > 0 {
                    col = 0;
                    y += CELL;
                }
                let ly = y + SEP / 2.0;
                ui.painter().line_segment([egui::pos2(card.left() + 12.0, ly), egui::pos2(card.right() - 12.0, ly)], Stroke::new(1.0, pal.line));
                y += SEP;
                continue;
            };
            let r = Rect::from_min_size(egui::pos2(x0 + col as f32 * CELL, y), Vec2::splat(CELL));
            col += 1;
            if col == cols {
                col = 0;
                y += CELL;
            }
            let shown = self.shown_tool(g);
            let many = g.tools.len() > 1;
            let resp = ui.interact(r, ui.id().with(("strip", gi)), Sense::click_and_drag());
            let on = g.tools.contains(&cur);
            let disc = r.shrink(3.0);
            if on {
                // Pixelmator Pro marks the tool in use with a round highlight in the label colour.
                ui.painter().circle_filled(disc.center(), disc.width() / 2.0, pal.ink);
            } else if resp.hovered() {
                ui.painter().circle_filled(disc.center(), disc.width() / 2.0, pal.hover);
            }
            let ic = if on { pal.card } else if resp.hovered() { pal.ink } else { pal.muted };
            crate::icons::paint(ui, info(shown).icon, Rect::from_center_size(r.center(), Vec2::splat(18.0)), ic);
            let hot = Rect::from_center_size(r.right_bottom() + Vec2::new(-7.0, -7.0), Vec2::splat(14.0));
            if many {
                chevron(ui.painter(), r.right_bottom() + Vec2::new(-5.0, -6.0), 5.0, Dir::Right, if resp.hovered() { pal.ink } else { pal.muted });
            }
            let lp = egui::Id::new("strip-longpress");
            let consumed = ui.data(|d| d.get_temp::<usize>(lp));
            let held = resp.is_pointer_button_down_on();
            let long = many && held && ui.input(|i| i.pointer.press_start_time()).map(|t| now - t > 0.35).unwrap_or(false);
            if held {
                ui.ctx().request_repaint();
            }
            if long {
                if consumed != Some(gi) {
                    ui.data_mut(|d| d.insert_temp(lp, gi));
                    open = Some((gi, r));
                }
            } else if resp.clicked() || resp.drag_stopped() {
                if consumed == Some(gi) {
                    ui.data_mut(|d| d.remove::<usize>(lp));
                } else if resp.clicked() {
                    let at_chevron = resp.interact_pointer_pos().map(|p| hot.contains(p)).unwrap_or(false);
                    if many && at_chevron {
                        open = Some((gi, r));
                    } else {
                        pick = Some(shown);
                    }
                }
            } else if many && resp.secondary_clicked() {
                open = Some((gi, r));
            }
            if resp.hovered() && !held {
                hovered = Some((gi, r));
            }
        }
        if let Some(t) = pick {
            self.set_tool(t);
            self.flyout = None;
        }
        if let Some((gi, r)) = open {
            self.flyout = Some(Flyout { persona: self.persona, group: gi, anchor: r, left: false });
        }
        // The colour chips, at the bottom of the card.
        let chips = Rect::from_min_max(egui::pos2(card.left(), card.bottom() - CHIPS_H), card.max);
        ui.painter().line_segment([egui::pos2(card.left() + 10.0, chips.top()), egui::pos2(card.right() - 10.0, chips.top())], Stroke::new(1.0, pal.line));
        self.strip_chips(ui, chips);
        self.strip_tip(ui, hovered, card, now);
    }

    /// The fill and outline chips (main and secondary colours in Pixel), with swap and none.
    fn strip_chips(&mut self, ui: &mut egui::Ui, area: Rect) {
        let pal = self.pal;
        let cx = area.center().x;
        let s = 20.0;
        let a = Rect::from_min_size(egui::pos2(cx - 15.0, area.top() + 7.0), Vec2::splat(s));
        let b = Rect::from_min_size(egui::pos2(cx - 5.0, area.top() + 17.0), Vec2::splat(s));
        let small = |dx: f32| Rect::from_center_size(egui::pos2(cx + dx, area.bottom() - 11.0), Vec2::splat(18.0));
        let pixel = self.persona == Persona::Pixel;
        if pixel {
            crate::theme::paint_chip(ui.painter(), b, &Paint::Solid(self.bg), 4.0);
            crate::theme::paint_chip(ui.painter(), a, &Paint::Solid(self.fg), 4.0);
            let resp = ui.interact(a.union(b), ui.id().with("strip-fgbg"), Sense::click()).tip("Color principal y secundario: clic para elegirlos (X los intercambia, D los restablece)");
            if resp.clicked() {
                self.open_palette(crate::studio::P_COLOR);
            }
        } else {
            let fill_front = self.color_target == ColorTarget::Fill;
            let order = if fill_front { [(b, false), (a, true)] } else { [(a, true), (b, false)] };
            for (r, is_fill) in order {
                if is_fill {
                    crate::theme::paint_chip(ui.painter(), r, &self.fill, 4.0);
                } else {
                    crate::theme::paint_chip(ui.painter(), r, &self.stroke.paint, 4.0);
                    if !self.stroke.paint.is_none() {
                        ui.painter().rect_filled(r.shrink(6.0), 2.0, pal.card);
                    }
                }
                // The one being edited is the one in front (no border round it).
            }
            // The front chip takes the click where they overlap.
            for (r, is_fill) in if fill_front { [(a, true), (b, false)] } else { [(b, false), (a, true)] } {
                let resp = ui.interact(r, ui.id().with(("strip-chip", is_fill)), Sense::click()).tip(if is_fill { "Relleno: clic para editarlo" } else { "Trazado: clic para editarlo" });
                if resp.clicked() {
                    self.color_target = if is_fill { ColorTarget::Fill } else { ColorTarget::Stroke };
                    self.open_palette(crate::studio::P_COLOR);
                }
            }
        }
        // Swap, and none (or the default colours in Pixel).
        let (sr, nr) = (small(-10.0), small(10.0));
        for (r, icon, tip) in [(sr, "arrow-right-left", if pixel { "Intercambiar los colores (X)" } else { "Intercambiar relleno y trazado" }), (nr, if pixel { "contrast" } else { "paint-none" }, if pixel { "Negro y blanco (D)" } else { "Ninguno para el que está delante" })] {
            let resp = ui.interact(r, ui.id().with(("strip-small", icon)), Sense::click()).tip(tip);
            if resp.hovered() {
                ui.painter().rect_filled(r, CornerRadius::same(5), pal.hover);
            }
            crate::icons::paint(ui, icon, r.shrink(3.0), if resp.hovered() { pal.ink } else { pal.muted });
            if !resp.clicked() {
                continue;
            }
            match (pixel, icon) {
                (true, "arrow-right-left") => std::mem::swap(&mut self.fg, &mut self.bg),
                (true, _) => {
                    self.fg = Rgba::BLACK;
                    self.bg = Rgba::WHITE;
                }
                (false, "arrow-right-left") => {
                    let f = self.fill.clone();
                    self.fill = self.stroke.paint.clone();
                    self.stroke.paint = f;
                    self.apply_paint_to_selection(true);
                    self.apply_paint_to_selection(false);
                }
                _ => {
                    if self.color_target == ColorTarget::Fill {
                        self.fill = Paint::None;
                        self.apply_paint_to_selection(true);
                    } else {
                        self.stroke.paint = Paint::None;
                        self.apply_paint_to_selection(false);
                    }
                }
            }
        }
    }

    /// A tool's help, beside the bar at the button's height (so it never covers the button).
    fn strip_tip(&self, ui: &egui::Ui, hovered: Option<(usize, Rect)>, card: Rect, now: f64) {
        let key = egui::Id::new("strip-tip");
        let Some((gi, r)) = hovered.filter(|_| self.settings.tooltips && self.flyout.is_none()) else {
            ui.data_mut(|d| d.remove::<(usize, f64)>(key));
            return;
        };
        // It shows once the pointer rests on the button, and goes as soon as the pointer moves or
        // the tool is chosen (it comes back when the pointer rests again).
        let moved = crate::theme::tips_hidden(ui.ctx());
        let chosen = ui.input(|i| i.pointer.time_since_last_click() < i.pointer.time_since_last_movement() + 0.1);
        let since = match ui.data(|d| d.get_temp::<(usize, f64)>(key)) {
            Some((g, t)) if g == gi && !moved => t,
            _ => {
                ui.data_mut(|d| d.insert_temp(key, (gi, now)));
                now
            }
        };
        if moved || chosen {
            ui.ctx().request_repaint_after(std::time::Duration::from_secs_f32(crate::theme::TIP_DELAY + 0.05));
            return;
        }
        if now - since < crate::theme::TIP_DELAY as f64 {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(60));
            return;
        }
        let groups = groups_for(self.persona);
        let Some(Some(g)) = groups.get(gi) else { return };
        let shown = self.shown_tool(g);
        let inf = info(shown);
        let pal = self.pal;
        egui::Area::new(egui::Id::new("strip-tip-area")).order(egui::Order::Tooltip).interactable(false).pivot(Align2::LEFT_CENTER).fixed_pos(egui::pos2(card.right() + 10.0, r.center().y)).show(ui.ctx(), |ui| {
            egui::Frame::popup(&ui.ctx().global_style()).corner_radius(10).inner_margin(egui::Margin::symmetric(10, 7)).show(ui, |ui| {
                ui.set_max_width(crate::theme::TIP_WIDTH - 20.0);
                ui.spacing_mut().item_spacing = Vec2::new(6.0, 2.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new(inf.name).font(crate::theme::semibold(12.5)).color(pal.ink));
                    if inf.key != ' ' {
                        ui.label(RichText::new(inf.key.to_string()).font(FontId::proportional(11.5)).color(pal.muted));
                    }
                });
                ui.label(RichText::new(about(shown)).font(FontId::proportional(11.5)).color(pal.muted));
                if g.tools.len() > 1 {
                    ui.label(RichText::new(format!("Mantén pulsado para ver sus {} herramientas", g.tools.len())).font(FontId::proportional(11.0)).color(pal.faint));
                }
            });
        });
    }

    /// The open list of a tools bar button, beside the bar: each tool with its icon, name, what it
    /// does and its key. Choosing one makes it the button's tool and closes the list.
    pub fn tool_flyout(&mut self, ctx: &egui::Context) {
        let Some(f) = self.flyout else { return };
        let groups = groups_for(self.persona);
        let g = match groups.get(f.group) {
            Some(Some(g)) if f.persona == self.persona => *g,
            _ => {
                self.flyout = None;
                return;
            }
        };
        let pal = self.pal;
        let cur = self.tool();
        let mut pick: Option<Tool> = None;
        let mut form_pick: Option<crate::forms::FormPick> = None;
        let (user, libs) = (self.shape_opts.user, self.settings.shape_libs.clone());
        let screen = ctx.content_rect();
        let right = ctx.data(|d| d.get_temp::<f32>(egui::Id::new("strip-right"))).unwrap_or(f.anchor.right() + PAD);
        let max_h = (screen.height() - 24.0).max(160.0);
        // Beside its button, moved up as far as the whole list needs (measured in the last
        // frame): it opens complete instead of cut at the window's bottom.
        let forms = crate::tools::collections_of(g).is_some();
        let need = if forms { ctx.data(|d| d.get_temp::<f32>(egui::Id::new("forms-flyout").with("need"))).unwrap_or(0.0) + 150.0 } else { g.tools.len() as f32 * 34.0 + 40.0 };
        let top = (f.anchor.top() - 8.0).min(screen.bottom() - 8.0 - need.min(max_h)).max(screen.top() + 8.0);
        let pos = egui::pos2(right + 8.0, top);
        let area = egui::Area::new(egui::Id::new("tool-flyout")).order(egui::Order::Foreground).fixed_pos(pos).constrain_to(screen.shrink(8.0)).show(ctx, |ui| {
            egui::Frame::popup(&ctx.global_style()).corner_radius(12).inner_margin(egui::Margin::same(6)).show(ui, |ui| {
                ui.spacing_mut().item_spacing = Vec2::new(4.0, 2.0);
                ui.horizontal(|ui| {
                    ui.add_space(6.0);
                    ui.label(RichText::new(g.name).font(crate::theme::semibold(11.5)).color(pal.muted));
                });
                // «Formas y figuras»: its collections, as Pixelmator lists its shapes.
                if forms {
                    form_pick = crate::forms::forms_list(ui, &pal, cur, user, &libs, egui::Id::new("forms-flyout"), 330.0, max_h - 140.0);
                    ctx.request_repaint();
                    return;
                }
                egui::ScrollArea::vertical().max_height(max_h - 40.0).auto_shrink([true, true]).show(ui, |ui| {
                    // Each tool's icon, name and key; what it does is its pop-up help.
                    for t in g.tools {
                        let inf = info(*t);
                        let h = 32.0;
                        let (r, resp) = ui.allocate_exact_size(Vec2::new(236.0, h), Sense::click());
                        let on = cur == *t;
                        let fill = if on { pal.sel } else if resp.hovered() { pal.hover } else { Color32::TRANSPARENT };
                        ui.painter().rect_filled(r, CornerRadius::same(8), fill);
                        let c = if on || resp.hovered() { pal.ink } else { pal.muted };
                        crate::icons::paint(ui, inf.icon, Rect::from_center_size(egui::pos2(r.left() + 20.0, r.center().y), Vec2::splat(20.0)), c);
                        ui.painter().text(egui::pos2(r.left() + 42.0, r.center().y), Align2::LEFT_CENTER, inf.name, crate::theme::semibold(12.5), pal.ink);
                        let mut key_x = r.right() - 12.0;
                        if on {
                            chevron(ui.painter(), egui::pos2(r.right() - 12.0, r.center().y), 6.0, Dir::Left, pal.accent);
                            key_x -= 14.0;
                        }
                        if inf.key != ' ' {
                            ui.painter().text(egui::pos2(key_x, r.center().y), Align2::RIGHT_CENTER, inf.key.to_string(), FontId::proportional(11.5), pal.faint);
                        }
                        if resp.tip(crate::keys::os(about(*t))).clicked() {
                            pick = Some(*t);
                        }
                    }
                });
            });
        });
        let pressed_outside = ctx.input(|i| i.pointer.any_pressed() && i.pointer.interact_pos().map(|p| !area.response.rect.contains(p) && !f.anchor.contains(p)).unwrap_or(false));
        if let Some(p) = form_pick {
            self.apply_form_pick(p);
            self.flyout = None;
        } else if let Some(t) = pick {
            self.set_tool(t);
            self.flyout = None;
        } else if pressed_outside || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.flyout = None;
        }
    }
}
