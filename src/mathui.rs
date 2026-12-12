//! The Math mode, MATH Keys' way: the formula is built and edited where it is, on the Lienzo
//! (typing, the arrows and Tab move through it), while the options hold the keyboards (Básico,
//! Matemática pura, Estadística, Física, Química and Gráfica), the formula's look and its
//! actions: Nuevo, Copiar (as a picture), Copiar LaTeX, Copiar Typst, the formulas made before
//! (Guardadas), own keys, and reading a formula or a graph from a picture.

use crate::app::App;
use crate::mathedit::{Editor, Marks, KEYBOARDS};
use crate::mathobj::Formula;
use crate::model::*;
use crate::theme::Tip;
use eframe::egui::{self, Color32, RichText, Vec2};
use kurbo::Point;

impl App {
    /// The formula node being edited, if it still is one.
    fn math_formula(&self) -> Option<(u64, Formula)> {
        let ed = self.math_edit.as_ref()?;
        match self.tab()?.doc.get(ed.node).map(|n| &n.kind) {
            Some(Kind::Shape(ShapeData { geom: Geom::Math(f), .. })) => Some((ed.node, (**f).clone())),
            _ => None,
        }
    }

    /// Starts editing formula `node` on the Lienzo, the caret at the end (or nearest `at`, in the
    /// formula's own units).
    pub(crate) fn math_begin(&mut self, node: u64, at: Option<Point>) {
        let src = match self.tab().and_then(|t| t.doc.get(node)).map(|n| &n.kind) {
            Some(Kind::Shape(ShapeData { geom: Geom::Math(f), .. })) => f.src.clone(),
            _ => return,
        };
        if self.math_edit.as_ref().is_some_and(|e| e.node != node) {
            self.math_end();
        }
        if self.math_edit.is_none() {
            self.math_edit = Some(Editor::new(node, &src));
            if let Some(t) = self.tab_mut() {
                t.snapshot("Editar la fórmula");
                t.sel = vec![node];
                t.text = None;
            }
        }
        self.math_apply(false);
        if let (Some(p), Some(ed)) = (at, self.math_edit.as_mut()) {
            if let Some(k) = ed.nearest_stop((p.x, p.y)) {
                ed.go_to_stop(k);
            }
        }
        self.math_refresh_places();
    }

    /// Writes the tree being edited into its formula (and keeps the editing marks in view).
    fn math_apply(&mut self, record: bool) {
        let Some(ed) = &self.math_edit else { return };
        let (node, plain, marked) = (ed.node, crate::mathedit::latex(&ed.root, Marks::None), crate::mathedit::latex(&ed.root, Marks::Edit));
        let apply = move |t: &mut crate::app::DocTab| {
            if let Some(Node { kind: Kind::Shape(s), .. }) = t.doc.get_mut(node) {
                if let Geom::Math(f) = &mut s.geom {
                    f.src = plain.clone();
                    f.edit_src = Some(marked.clone());
                    f.built = None;
                }
            }
            t.touch();
        };
        if record {
            self.live_edit("Fórmula", apply);
        } else if let Some(t) = self.tab_mut() {
            apply(t);
        }
        self.math_refresh_places();
    }

    fn math_refresh_places(&mut self) {
        let places = self.math_formula().map(|(_, mut f)| {
            if f.family.is_empty() {
                f.family = crate::mathobj::default_family(&self.fonts);
            }
            f.stop_places(&self.fonts)
        });
        let now = self.graph.now;
        if let (Some(ed), Some(p)) = (self.math_edit.as_mut(), places) {
            ed.places = p;
            ed.moved = now;
        }
    }

    /// Ends editing: the formula keeps what was typed (an empty one goes).
    pub(crate) fn math_end(&mut self) {
        let Some(ed) = self.math_edit.take() else { return };
        let plain = crate::mathedit::latex(&ed.root, Marks::None);
        if plain.trim().is_empty() {
            if let Some(t) = self.tab_mut() {
                crate::ops::remove_nodes(&mut t.doc, &[ed.node]);
                t.sel.retain(|s| *s != ed.node);
                t.touch();
            }
            return;
        }
        if let Some(t) = self.tab_mut() {
            if let Some(Node { kind: Kind::Shape(s), .. }) = t.doc.get_mut(ed.node) {
                if let Geom::Math(f) = &mut s.geom {
                    f.src = plain.clone();
                    f.edit_src = None;
                    f.built = None;
                }
            }
            t.touch();
        }
        // Kept among the formulas made (Guardadas).
        self.settings.math_saved.retain(|s| *s != plain);
        self.settings.math_saved.insert(0, plain);
        self.settings.math_saved.truncate(24);
        self.settings.save();
    }

    /// A new empty formula at `p` (page `page`), edited at once.
    pub(crate) fn math_new_at(&mut self, page: usize, p: Point) {
        self.math_end();
        let mut f: Formula = self.formula_draft.clone();
        f.src.clear();
        f.built = None;
        if f.family.is_empty() {
            f.family = crate::mathobj::default_family(&self.fonts);
        }
        let ink = self.formula_ink;
        let size = f.size;
        let mut made = 0;
        self.edit("Nueva fórmula", |t| {
            let id = t.doc.new_id();
            made = id;
            let node = Node::new(id, "Fórmula", Kind::Shape(ShapeData { geom: Geom::Math(Box::new(f)), fill: Paint::Solid(ink), stroke: StrokeStyle::default(), xf: Xf::translate(p.x, p.y - size * 0.8), frame: false }));
            t.insert(page, node);
            t.sel = vec![id];
        });
        self.math_begin(made, None);
    }

    /// A click with the Fórmula tool, or a double click on a formula: editing it (the caret where
    /// it was clicked), or a new formula there. True when it was taken.
    pub(crate) fn math_click(&mut self, page: usize, p: Point, tol: f64) -> bool {
        let hit = self.object_at(page, p, tol).filter(|id| matches!(self.tab().and_then(|t| t.doc.get(*id)).map(|n| &n.kind), Some(Kind::Shape(s)) if matches!(s.geom, Geom::Math(_))));
        match hit {
            Some(id) => {
                let local = self.tab().and_then(|t| t.doc.get(id)).and_then(|n| match &n.kind {
                    Kind::Shape(s) => Some(s.xf.a().inverse() * p),
                    _ => None,
                });
                self.math_begin(id, local);
            }
            None => {
                if self.math_edit.is_some() {
                    self.math_end();
                    return true;
                }
                self.math_new_at(page, p);
            }
        }
        true
    }

    /// The keys while a formula is edited. True when it took them.
    pub(crate) fn math_keys(&mut self, ctx: &egui::Context) -> bool {
        if self.math_edit.is_none() || ctx.egui_wants_keyboard_input() {
            return false;
        }
        let events = ctx.input(|i| i.events.clone());
        let mut changed = false;
        let mut moved = false;
        let mut done = false;
        for ev in events {
            let Some(ed) = self.math_edit.as_mut() else { break };
            match ev {
                egui::Event::Text(t) => {
                    for c in t.chars().filter(|c| !c.is_control()) {
                        ed.type_char(c);
                    }
                    changed = true;
                }
                egui::Event::Paste(t) => {
                    ed.insert_latex(&t);
                    changed = true;
                }
                egui::Event::Copy => {
                    let s = crate::mathedit::latex(&ed.root, Marks::None);
                    crate::fileio::set_clipboard_text(&s);
                }
                egui::Event::Key { key, pressed: true, modifiers, .. } => {
                    use egui::Key as K;
                    match key {
                        K::ArrowLeft => ed.left(),
                        K::ArrowRight => ed.right(),
                        K::ArrowUp => ed.vertical(true),
                        K::ArrowDown => ed.vertical(false),
                        K::Home => ed.home(),
                        K::End => ed.end(),
                        K::Tab => ed.tab(modifiers.shift),
                        K::Backspace => {
                            ed.backspace();
                            changed = true;
                        }
                        K::Delete => {
                            ed.delete();
                            changed = true;
                        }
                        K::Escape | K::Enter => done = true,
                        _ => continue,
                    }
                    moved = true;
                }
                _ => {}
            }
        }
        if changed {
            self.math_apply(true);
        } else if moved {
            self.math_refresh_places();
        }
        if done {
            self.math_end();
        }
        true
    }

    /// The caret and the edited formula's box, over the Lienzo.
    pub(crate) fn math_overlay(&self, painter: &egui::Painter, view: egui::Rect, now: f64) {
        let Some(ed) = &self.math_edit else { return };
        let Some(tab) = self.tab() else { return };
        let Some(n) = tab.doc.get(ed.node) else { return };
        let Kind::Shape(s) = &n.kind else { return };
        let Some(page) = tab.page_of(ed.node) else { return };
        let a = crate::canvas::xf_to_screen(tab, view, page) * s.xf.a();
        let to = |x: f64, y: f64| {
            let q = a * Point::new(x, y);
            egui::pos2(q.x as f32, q.y as f32)
        };
        // The formula's box, faintly.
        let b = s.local_bounds();
        let r = egui::Rect::from_two_pos(to(b.x0, b.y0), to(b.x1, b.y1)).expand(4.0);
        painter.rect_stroke(r, 4.0, egui::Stroke::new(1.0, self.pal.accent.gamma_multiply(0.6)), egui::StrokeKind::Outside);
        // The caret: steady for a moment after it moves, then blinking.
        let k = ed.stop_index();
        if let Some(&(x, y, size)) = ed.places.get(k) {
            let on = now - ed.moved < 0.6 || ((now - ed.moved) * 1.6) as i64 % 2 == 0;
            if on {
                painter.line_segment([to(x, y - size * 0.78), to(x, y + size * 0.2)], egui::Stroke::new(1.6, self.pal.accent));
            }
        }
    }

    /// Inserts a key's LaTeX where the caret is (a new formula in the middle of the view when
    /// none is being edited).
    fn math_key(&mut self, latex: &str) {
        if self.math_edit.is_none() {
            match self.formula_target() {
                Some(id) => self.math_begin(id, None),
                None => {
                    let Some((page, p)) = self.tab().map(|t| self.page_point(t, self.canvas_rect.center())) else { return };
                    self.math_new_at(page, p);
                }
            }
        }
        if let Some(ed) = self.math_edit.as_mut() {
            if latex == crate::mathedit::FRACTION {
                ed.type_char('/');
            } else {
                ed.insert_latex(latex);
            }
        }
        self.math_apply(true);
    }

    /// The formula (or the one being edited) as a picture on the clipboard.
    fn math_copy_picture(&mut self, f: &Formula, ink: Rgba) {
        let mut f = f.clone();
        f.edit_src = None;
        f.built = None;
        let b = f.outline(&self.fonts);
        let k = 4.0;
        let (w, h) = (((b.w + 8.0) * k).ceil() as u32, ((b.h + 8.0) * k).ceil() as u32);
        let Some(mut pm) = tiny_skia::Pixmap::new(w.max(2), h.max(2)) else { return };
        let a = kurbo::Affine::scale(k) * kurbo::Affine::translate((4.0, 4.0));
        if let Some(sp) = crate::render::to_skia_path(&b.path) {
            crate::paints::fill_path(&mut pm, &sp, &b.path, &Paint::Solid(ink), kurbo::Shape::bounding_box(&b.path), a, None);
        }
        crate::fileio::set_clipboard_image(&pm);
        let now = self.graph.now;
        self.notify("Fórmula copiada como imagen.", now);
    }

    /// The Fórmula tool's options: the keyboards, the formula's look and its actions.
    pub(crate) fn formula_options(&mut self, ui: &mut egui::Ui) {
        use crate::theme::section;
        let pal = self.pal;
        // The formula worked on: the one edited, the one chosen, or the next one's settings.
        let target = self.math_edit.as_ref().map(|e| e.node).or(self.formula_target());
        let (mut f, mut ink) = match target.and_then(|id| self.tab().and_then(|t| t.doc.get(id)).map(|n| (id, n))) {
            Some((_id, n)) => match &n.kind {
                Kind::Shape(ShapeData { geom: Geom::Math(f), fill, .. }) => ((**f).clone(), fill.main_color().unwrap_or(Rgba::BLACK)),
                _ => (self.formula_draft.clone(), self.formula_ink),
            },
            None => (self.formula_draft.clone(), self.formula_ink),
        };
        let _ = id_of(target);
        if f.family.is_empty() {
            f.family = crate::mathobj::default_family(&self.fonts);
        }
        let before = (f.size, f.family.clone(), ink);
        // The keyboards (MATH Keys' tabs); Gráfica builds a graph.
        let mut tab = self.math_kb;
        let names: Vec<(usize, &str)> = KEYBOARDS.iter().enumerate().map(|(i, k)| (i, k.name)).chain(std::iter::once((KEYBOARDS.len(), "Gráfica"))).collect();
        section(ui, &pal, "Teclado", None, |ui| {
            // Two rows of tabs, as the keyboards' own.
            for row in names.chunks(3) {
                let opts: Vec<(usize, &str)> = row.to_vec();
                crate::theme::segmented(ui, &pal, &mut tab, &opts, ui.available_width());
            }
            crate::theme::note(ui, "Escribe en el Lienzo: «/» hace una fracción, «^» una potencia y «_» un subíndice; las flechas y Tab recorren la fórmula. Nombres como sin, alpha o sqrt se convierten solos.");
            if tab < KEYBOARDS.len() {
                let kb = &KEYBOARDS[tab];
                for (title, keys) in kb.groups {
                    ui.add_space(2.0);
                    ui.label(RichText::new(*title).size(11.0).color(pal.muted));
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);
                        for key in keys.iter() {
                            let b = egui::Button::new(RichText::new(key.label).size(13.0)).min_size(Vec2::new(36.0, 26.0));
                            if ui.add(b).tip(format!("{}\n{}", key.help, key.latex.replace("{}", "□"))).clicked() {
                                self.math_key(key.latex);
                            }
                        }
                    });
                }
                if tab == 4 {
                    // Chemistry: rings and chains drawn as shapes on the Lienzo.
                    ui.label(RichText::new("Estructuras").size(11.0).color(pal.muted));
                    ui.horizontal_wrapped(|ui| {
                        for (label, kind, help) in [("⌬", 0u8, "Anillo de benceno"), ("⬡", 1, "Ciclohexano"), ("⬠", 2, "Ciclopentano"), ("⌇", 3, "Cadena en zigzag")] {
                            if ui.add(egui::Button::new(RichText::new(label).size(15.0)).min_size(Vec2::new(36.0, 26.0))).tip(help).clicked() {
                                self.chem_structure(kind);
                            }
                        }
                    });
                }
                // Own keys: the formula being edited kept as a key.
                ui.add_space(2.0);
                ui.label(RichText::new("Mis teclas").size(11.0).color(pal.muted)).tip("Teclas propias: la fórmula que editas, guardada para ponerla de nuevo");
                let own = self.settings.math_keys.clone();
                let mut remove = None;
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);
                    for (i, s) in own.iter().enumerate() {
                        let short: String = s.chars().take(10).collect();
                        let r = ui.add(egui::Button::new(RichText::new(short).size(11.5).monospace()).min_size(Vec2::new(36.0, 26.0))).tip(format!("{s}\nClic derecho para quitarla"));
                        if r.clicked() {
                            self.math_key(s);
                        }
                        if r.secondary_clicked() {
                            remove = Some(i);
                        }
                    }
                    if ui.add(egui::Button::new("+").min_size(Vec2::new(30.0, 26.0))).tip("Guarda como tecla la fórmula que editas").clicked() {
                        if let Some(ed) = &self.math_edit {
                            let s = crate::mathedit::latex(&ed.root, Marks::None);
                            if !s.trim().is_empty() && !self.settings.math_keys.contains(&s) {
                                self.settings.math_keys.push(s);
                                self.settings.save();
                            }
                        }
                    }
                });
                if let Some(i) = remove {
                    self.settings.math_keys.remove(i);
                    self.settings.save();
                }
                // Matrices: rows and columns where the caret is.
                if self.math_edit.as_ref().is_some_and(|e| in_matrix(e)) {
                    ui.horizontal_wrapped(|ui| {
                        for (label, add, row) in [("+ Fila", true, true), ("+ Columna", true, false), ("− Fila", false, true), ("− Columna", false, false)] {
                            if ui.button(label).clicked() {
                                if let Some(ed) = self.math_edit.as_mut() {
                                    ed.matrix_change(add, row);
                                }
                                self.math_apply(true);
                            }
                        }
                    });
                }
            }
        });
        self.math_kb = tab;
        if tab == KEYBOARDS.len() {
            self.plot_options(ui);
            return;
        }
        section(ui, &pal, "Fórmula", None, |ui| {
            ui.horizontal_wrapped(|ui| {
                if ui.button("Nueva").tip("Termina la fórmula que editas; la próxima empieza con un clic en el Lienzo").clicked() {
                    self.math_end();
                    if let Some(t) = self.tab_mut() {
                        t.sel.clear();
                    }
                }
                if ui.button("Copiar").tip("La fórmula como imagen, para pegarla en cualquier sitio").clicked() {
                    self.math_copy_picture(&f, ink);
                }
                if ui.button("Copiar LaTeX").tip("Su código LaTeX").clicked() {
                    let s = self.math_edit.as_ref().map(|e| crate::mathedit::latex(&e.root, Marks::None)).unwrap_or(f.src.clone());
                    crate::fileio::set_clipboard_text(&s);
                }
                if ui.button("Copiar Typst").tip("Su código en la notación matemática de Typst").clicked() {
                    let tree = self.math_edit.as_ref().map(|e| e.root.clone()).unwrap_or_else(|| crate::mathedit::parse(&f.src));
                    crate::fileio::set_clipboard_text(&crate::mathedit::typst(&tree));
                }
            });
            let mut size = f.size;
            if crate::theme::pslider(ui, "Tamaño", &mut size, 6.0..=200.0, " pt", 0, false).changed() {
                f.size = size;
            }
            ui.horizontal(|ui| {
                ui.label("Color");
                crate::colorui::edit(ui, &mut ink);
            });
            // The LaTeX, readable and editable as text too.
            let mut src = self.math_edit.as_ref().map(|e| crate::mathedit::latex(&e.root, Marks::None)).unwrap_or(f.src.clone());
            let r = ui.add(egui::TextEdit::multiline(&mut src).font(egui::TextStyle::Monospace).desired_rows(2).desired_width(f32::INFINITY)).tip("Su código LaTeX: también se puede escribir aquí");
            if r.changed() {
                match target {
                    Some(id) => {
                        if self.math_edit.as_ref().is_some_and(|e| e.node == id) {
                            if let Some(ed) = self.math_edit.as_mut() {
                                ed.root = crate::mathedit::parse(&src);
                                ed.cur = crate::mathedit::Cursor { path: vec![], pos: ed.root.len() };
                            }
                            self.math_apply(true);
                        } else {
                            self.live_edit("Fórmula", |t| {
                                if let Some(Node { kind: Kind::Shape(s), .. }) = t.doc.get_mut(id) {
                                    if let Geom::Math(g) = &mut s.geom {
                                        g.src = src.clone();
                                        g.built = None;
                                    }
                                }
                            });
                        }
                    }
                    None => self.formula_draft.src = src,
                }
            }
        });
        // The formulas made before.
        crate::theme::fold_section(ui, &pal, "math-saved", "Guardadas", false, |ui| {
            let saved = self.settings.math_saved.clone();
            if saved.is_empty() {
                crate::theme::empty_state(ui, &pal, "Ninguna todavía", "Las fórmulas que termines quedan aquí para ponerlas otra vez.");
            }
            for s in saved {
                let short: String = s.chars().take(38).collect();
                if ui.add(egui::Button::new(RichText::new(short).size(11.5).monospace()).wrap()).tip(&s).clicked() {
                    self.math_key(&s);
                }
            }
        });
        // A formula (or a graph) read from a picture on the Lienzo.
        section(ui, &pal, "Leer una imagen", None, |ui| {
            let picture = self.tab().and_then(|t| t.first_selected()).filter(|n| matches!(n.kind, Kind::Pixel(_))).map(|n| n.id);
            crate::theme::note(ui, "Elige en el Lienzo una imagen con una fórmula o una gráfica: se lee en este ordenador y queda como fórmula o gráfica editable.");
            if ui.add_enabled(picture.is_some() && self.math_read.is_none(), egui::Button::new("Leer la fórmula o la gráfica")).tip("Lee la imagen elegida sin conexión y pone a su lado la fórmula o la gráfica que encuentra").clicked() {
                if let Some(id) = picture {
                    self.math_read_picture(id);
                }
            }
            if let Some(msg) = &self.math_read_note {
                ui.add(egui::Label::new(RichText::new(msg).size(11.0).color(pal.muted)).wrap());
            }
        });
        // The look applies to the formula worked on, or to the next one.
        if (f.size, f.family.clone(), ink) != before {
            match target {
                Some(id) => {
                    let (size, fam) = (f.size, f.family.clone());
                    self.live_edit("Fórmula", |t| {
                        if let Some(Node { kind: Kind::Shape(s), .. }) = t.doc.get_mut(id) {
                            if let Geom::Math(g) = &mut s.geom {
                                g.size = size;
                                g.family = fam.clone();
                                g.built = None;
                            }
                            s.fill = Paint::Solid(ink);
                        }
                    });
                    self.math_refresh_places();
                }
                None => {
                    self.formula_draft.size = f.size;
                    self.formula_draft.family = f.family;
                    self.formula_ink = ink;
                }
            }
        }
        let _ = Color32::WHITE;
    }

    /// Chemistry's structures as shapes (a benzene ring, rings of six and five, a zigzag chain)
    /// in the middle of the view, chosen.
    fn chem_structure(&mut self, kind: u8) {
        let Some((page, c)) = self.tab().map(|t| self.page_point(t, self.canvas_rect.center())) else { return };
        let r = 34.0;
        let ring = |n: usize, start: f64| -> Vec<Point> { (0..n).map(|i| { let a = start + i as f64 * std::f64::consts::TAU / n as f64; Point::new(c.x + r * a.cos(), c.y + r * a.sin()) }).collect() };
        let mut lines: Vec<(Point, Point)> = vec![];
        match kind {
            0 | 1 => {
                let p = ring(6, -std::f64::consts::FRAC_PI_2);
                for i in 0..6 {
                    lines.push((p[i], p[(i + 1) % 6]));
                }
                if kind == 0 {
                    // Benzene: every other bond doubled, inside the ring.
                    for i in [0usize, 2, 4] {
                        let (a, b) = (p[i], p[(i + 1) % 6]);
                        let k = 0.18;
                        let (a2, b2) = (a + (c - a) * k, b + (c - b) * k);
                        let (a3, b3) = (a2 + (b2 - a2) * 0.12, b2 + (a2 - b2) * 0.12);
                        lines.push((a3, b3));
                    }
                }
            }
            2 => {
                let p = ring(5, -std::f64::consts::FRAC_PI_2);
                for i in 0..5 {
                    lines.push((p[i], p[(i + 1) % 5]));
                }
            }
            _ => {
                let mut prev = Point::new(c.x - 2.5 * r, c.y);
                for i in 1..=5 {
                    let q = Point::new(c.x - 2.5 * r + i as f64 * r, c.y + if i % 2 == 1 { -r * 0.55 } else { 0.0 });
                    lines.push((prev, q));
                    prev = q;
                }
            }
        }
        let ink = self.formula_ink;
        self.edit("Estructura química", |t| {
            let gid = t.doc.new_id();
            let mut g = Node::new(gid, "Estructura", Kind::Group);
            for (a, b) in lines {
                let id = t.doc.new_id();
                let mut bez = kurbo::BezPath::new();
                bez.move_to(a);
                bez.line_to(b);
                g.children.push(Node::new(id, "Enlace", Kind::Shape(ShapeData { geom: Geom::Path(VPath::from_bez(&bez)), fill: Paint::None, stroke: StrokeStyle { cap: Cap::Round, ..StrokeStyle::solid(ink, 2.0) }, xf: Xf::default(), frame: false })));
            }
            t.insert(page, g);
            t.sel = vec![gid];
        });
    }

    /// Reads a picture of a formula or a graph on this computer (mathocr.rs, in the background),
    /// and puts what it reads on the Lienzo beside it: a formula, or a graph of its functions
    /// (see `math_read_poll`).
    pub(crate) fn math_read_picture(&mut self, id: u64) {
        let Some(tab) = self.tab() else { return };
        let Some(n) = tab.doc.get(id) else { return };
        let Kind::Pixel(px) = &n.kind else { return };
        let pm = px.raster.0.clone();
        let page = tab.page_of(id).unwrap_or(tab.page);
        let b = n.page_bounds();
        let at = b.map(|b| Point::new(b.x1 + 16.0, b.y0 + 24.0)).unwrap_or_default();
        // Page units per pixel of the picture, so what is read keeps its size.
        let scale = b.map(|b| b.width() / pm.width().max(1) as f64).filter(|s| s.is_finite() && *s > 0.0).unwrap_or(1.0);
        let faces: Vec<crate::text::FaceInfo> = self.fonts.families.values().flatten().cloned().collect();
        let family = if self.formula_draft.family.is_empty() { crate::mathobj::default_family(&self.fonts) } else { self.formula_draft.family.clone() };
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(crate::mathocr::read(&pm, &faces, &family));
        });
        self.math_read = Some((rx, page, at, scale));
        self.math_read_note = Some("Leyendo la imagen…".into());
    }

    /// Every pass: what was read from a picture, when it's ready.
    pub(crate) fn math_read_poll(&mut self, ctx: &egui::Context) {
        let Some((rx, page, at, scale)) = &self.math_read else { return };
        let (page, at, scale) = (*page, *at, *scale);
        let reading = match rx.try_recv() {
            Ok(r) => r,
            Err(std::sync::mpsc::TryRecvError::Empty) => {
                ctx.request_repaint_after(std::time::Duration::from_millis(100));
                return;
            }
            Err(_) => crate::mathocr::Reading::Nothing("No se pudo leer la imagen.".into()),
        };
        self.math_read = None;
        self.math_place_reading(reading, page, at, scale);
        ctx.request_repaint();
    }

    /// What was read from a picture, put on page `page` at `at` (`scale`: page units per pixel
    /// of the picture).
    pub(crate) fn math_place_reading(&mut self, reading: crate::mathocr::Reading, page: usize, at: Point, scale: f64) {
        use crate::mathocr::Reading;
        match reading {
            Reading::Formula { latex, em, unsure, .. } => {
                let mut f: crate::mathobj::Formula = self.formula_draft.clone();
                f.src = latex;
                f.built = None;
                f.edit_src = None;
                if f.family.is_empty() {
                    f.family = crate::mathobj::default_family(&self.fonts);
                }
                // The size its letters have in the picture, as placed on the page.
                let size = em * scale;
                if size.is_finite() && size > 0.0 {
                    f.size = size.clamp(8.0, 96.0).round();
                }
                let ink = self.formula_ink;
                self.edit("Fórmula leída de una imagen", |t| {
                    let id = t.doc.new_id();
                    t.insert(page, Node::new(id, "Fórmula", Kind::Shape(ShapeData { geom: Geom::Math(Box::new(f)), fill: Paint::Solid(ink), stroke: StrokeStyle::default(), xf: Xf::translate(at.x, at.y), frame: false })));
                    t.sel = vec![id];
                });
                self.math_read_note = Some(match unsure {
                    0 => "Fórmula leída: edítala en el Lienzo con doble clic.".to_string(),
                    1 => "Fórmula leída, con un signo dudoso: revísala en el Lienzo con doble clic.".to_string(),
                    n => format!("Fórmula leída, con {n} signos dudosos: revísala en el Lienzo con doble clic."),
                });
            }
            Reading::Graph { functions, x, y, grid, size, note } => {
                let n = functions.len();
                let list: Vec<String> = functions.iter().map(|f| format!("y = {}", f.0)).collect();
                self.plot_from_reading(page, at, functions, x, y, grid, (size.0 * scale, size.1 * scale));
                let mut msg = format!("Gráfica leída ({}): {}. Ajústala en la pestaña Gráfica.", if n == 1 { "1 función".to_string() } else { format!("{n} funciones") }, list.join("; "));
                if let Some(note) = note {
                    msg.push(' ');
                    msg.push_str(&note);
                }
                self.math_read_note = Some(msg);
            }
            Reading::Nothing(why) => self.math_read_note = Some(why),
        }
    }

    /// PRESSCRAFT_TEST=mathread (or mathgraph): a photo-like picture of a formula (or a picture
    /// of a graph) put on the Lienzo, chosen and read (screenshots of «Leer una imagen»).
    pub(crate) fn math_read_sample(&mut self, graph: bool) {
        use crate::mathocr::samples;
        let (faces, db) = samples::system_fonts();
        let family = crate::mathobj::default_family(&db);
        let pm = if graph {
            let f = |e: &str, c: usize| crate::plot::PlotFn { expr: e.into(), color: crate::plot::COLORS[c], ..Default::default() };
            let p = crate::plot::Plot { functions: vec![f("x^2 − 2", 0), f("2sin(x)", 1)], x: [-4.0, 4.0], y: [-3.0, 6.0], ..Default::default() };
            samples::graph_picture(&db, &p, 2.0)
        } else {
            samples::render_formula(&db, "x = \\frac{-b \\pm \\sqrt{b^2 - 4ac}}{2a}", None, 3.0).map(|mut pm| {
                samples::jpeg_like(&mut pm, 5);
                pm
            })
        };
        let Some(pm) = pm else { return };
        let Some(page) = self.tab().map(|t| t.page) else { return };
        let (s, x, y) = (0.35, 40.0, 80.0);
        let w = pm.width() as f64;
        let reading = crate::mathocr::read(&pm, &faces, &family);
        self.edit("Imagen", |t| {
            let id = t.doc.new_id();
            t.insert(page, Node::new(id, "Imagen", Kind::Pixel(PixelData { raster: Raster(std::sync::Arc::new(pm)), xf: Xf::from(kurbo::Affine::translate((x, y)) * kurbo::Affine::scale(s)), source: None })));
            t.sel = vec![id];
        });
        self.math_place_reading(reading, page, Point::new(x + w * s + 16.0, y + 24.0), s);
    }
}

impl App {
    /// The chosen graph (a group made from a Plot), if one is chosen.
    fn plot_target(&self) -> Option<u64> {
        let tab = self.tab()?;
        let [id] = tab.sel.as_slice() else { return None };
        tab.doc.get(*id).filter(|n| n.plot.is_some()).map(|n| n.id)
    }

    /// A graph's shapes, made from its settings, with its box's top left at `at` (page units).
    fn plot_shapes(&self, doc: &mut Document, p: &crate::plot::Plot, at: Point) -> Vec<Node> {
        let prims = crate::plot::build(p);
        let to = kurbo::Affine::translate(at.to_vec2());
        let c = |c: [u8; 4]| Rgba { r: c[0] as f32 / 255.0, g: c[1] as f32 / 255.0, b: c[2] as f32 / 255.0, a: c[3] as f32 / 255.0 };
        let mut out = vec![];
        for (path, col) in prims.fills {
            let id = doc.new_id();
            out.push(Node::new(id, "Relleno", Kind::Shape(ShapeData { geom: Geom::Path(VPath::from_bez(&(to * path))), fill: Paint::Solid(c(col)), stroke: StrokeStyle::default(), xf: Xf::default(), frame: false })));
        }
        for (path, col, w, dashed) in prims.lines {
            if path.elements().is_empty() {
                continue;
            }
            let id = doc.new_id();
            let st = StrokeStyle { cap: Cap::Round, join: Join::Round, dash: if dashed { vec![4.0, 3.0] } else { vec![] }, ..StrokeStyle::solid(c(col), w) };
            out.push(Node::new(id, "Línea", Kind::Shape(ShapeData { geom: Geom::Path(VPath::from_bez(&(to * path))), fill: Paint::None, stroke: st, xf: Xf::default(), frame: false })));
        }
        // Numbers and labels as outlines, in the interface's family.
        let face = self.fonts.face(&crate::text::sans_family(&self.fonts), "Regular").or_else(|| self.fonts.face(&crate::mathobj::default_family(&self.fonts), "Regular"));
        if let Some(face) = face {
            for t in prims.texts {
                let glyphs = face.shape(&t.text);
                let width: f64 = glyphs.iter().map(|g| g.adv).sum::<f64>() * t.size;
                let x0 = match t.align {
                    crate::plot::Align::Left => t.at.x,
                    crate::plot::Align::Center => t.at.x - width / 2.0,
                    crate::plot::Align::Right => t.at.x - width,
                };
                let mut path = kurbo::BezPath::new();
                let mut x = x0;
                for g in glyphs.iter() {
                    if let Some(gp) = face.glyph_path(g.gid) {
                        let mut b = crate::strokes::skia_to_bez(&gp);
                        b.apply_affine(to * kurbo::Affine::translate((x + g.dx * t.size, t.at.y - g.dy * t.size)) * kurbo::Affine::scale(t.size));
                        path.extend(b);
                    }
                    x += g.adv * t.size;
                }
                let id = doc.new_id();
                out.push(Node::new(id, &t.text, Kind::Shape(ShapeData { geom: Geom::Path(VPath::from_bez(&path)), fill: Paint::Solid(c(t.color)), stroke: StrokeStyle::default(), xf: Xf::default(), frame: false })));
            }
        }
        out
    }

    /// A new graph on page `page` with its top left at `at`, chosen.
    pub(crate) fn plot_insert(&mut self, page: usize, at: Point, p: crate::plot::Plot) {
        let mut made = 0;
        let mut doc = self.tab().map(|t| t.doc.clone()).unwrap_or_else(|| crate::sample::sample_document());
        let kids = self.plot_shapes(&mut doc, &p, at);
        self.edit("Gráfica", |t| {
            t.doc.next_id = t.doc.next_id.max(doc.next_id);
            let id = t.doc.new_id();
            made = id;
            let mut g = Node::new(id, "Gráfica", Kind::Group);
            g.children = kids.clone();
            g.plot = Some(Box::new(p.clone()));
            t.insert(page, g);
            t.sel = vec![id];
        });
        let _ = made;
    }

    /// The chosen graph made again from `p` (in the box it has now: moved or resized by its
    /// handles, it keeps where it is and its size).
    fn plot_update(&mut self, id: u64, mut p: crate::plot::Plot) {
        let Some(tab) = self.tab() else { return };
        let Some(n) = tab.doc.get(id) else { return };
        let b = n.children.first().and_then(|c| c.page_bounds()).or_else(|| n.page_bounds()).unwrap_or_default();
        if b.width() > 4.0 && b.height() > 4.0 && p.background.is_some() {
            p.w = b.width();
            p.h = b.height();
        }
        let at = Point::new(b.x0, b.y0);
        let mut doc = tab.doc.clone();
        let kids = self.plot_shapes(&mut doc, &p, at);
        self.live_edit("Gráfica", |t| {
            t.doc.next_id = t.doc.next_id.max(doc.next_id);
            if let Some(g) = t.doc.get_mut(id) {
                g.children = kids.clone();
                g.plot = Some(Box::new(p.clone()));
            }
        });
    }

    /// A graph of the functions read from a picture (with their colours), its view and grid,
    /// about the size it has there.
    pub(crate) fn plot_from_reading(&mut self, page: usize, at: Point, fns: Vec<(String, [u8; 4])>, x: [f64; 2], y: [f64; 2], grid: bool, size: (f64, f64)) {
        let functions = fns.into_iter().map(|(expr, color)| crate::plot::PlotFn { expr, color, ..Default::default() }).collect();
        let d = crate::plot::Plot::default();
        let (w, h) = if size.0.is_finite() && size.1.is_finite() && size.0 > 1.0 && size.1 > 1.0 { (size.0.clamp(160.0, 720.0), size.1.clamp(120.0, 540.0)) } else { (d.w, d.h) };
        self.plot_insert(page, at, crate::plot::Plot { functions, x, y, grid, w, h, ..d });
    }

    /// Gráfica: the chosen graph's settings, or a new graph.
    pub(crate) fn plot_options(&mut self, ui: &mut egui::Ui) {
        use crate::theme::{pslider, section, segmented};
        let pal = self.pal;
        let target = self.plot_target();
        let Some(id) = target else {
            section(ui, &pal, "Gráfica", None, |ui| {
                crate::theme::note(ui, "Gráficas de funciones cartesianas, polares, paramétricas y superficies en 3D, vivas y editables: elige una para cambiarla.");
                if crate::dialogs_ui::primary(ui, &pal, "Insertar una gráfica") {
                    if let Some((page, c)) = self.tab().map(|t| self.page_point(t, self.canvas_rect.center())) {
                        let p = crate::plot::Plot::default();
                        self.plot_insert(page, Point::new(c.x - p.w / 2.0, c.y - p.h / 2.0), p);
                    }
                }
            });
            return;
        };
        let Some(mut p) = self.tab().and_then(|t| t.doc.get(id)).and_then(|n| n.plot.as_deref().cloned()) else { return };
        let before = p.clone();
        let errors = crate::plot::check(&p);
        section(ui, &pal, "Gráfica", None, |ui| {
            let w = ui.available_width();
            let opts: Vec<(crate::plot::PlotKind, &str)> = crate::plot::PlotKind::ALL.to_vec();
            segmented(ui, &pal, &mut p.kind, &opts[..2], w);
            segmented(ui, &pal, &mut p.kind, &opts[2..], w);
            let hint = match p.kind {
                crate::plot::PlotKind::Cartesian => "y = f(x): sin x, x^2 − 1, 1/x…",
                crate::plot::PlotKind::Polar => "r = f(θ): 1 + cos θ, sin(3θ)…",
                crate::plot::PlotKind::Parametric => "x(t); y(t): cos t; sin(2t)…",
                crate::plot::PlotKind::Surface => "z = f(x, y): sin x · cos y…",
            };
            ui.label(RichText::new(hint).size(11.0).color(pal.muted));
            let mut remove = None;
            for (i, f) in p.functions.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    let mut c = Rgba { r: f.color[0] as f32 / 255.0, g: f.color[1] as f32 / 255.0, b: f.color[2] as f32 / 255.0, a: 1.0 };
                    if crate::colorui::edit(ui, &mut c) {
                        f.color = [(c.r * 255.0).round() as u8, (c.g * 255.0).round() as u8, (c.b * 255.0).round() as u8, 255];
                    }
                    let r = ui.add(egui::TextEdit::singleline(&mut f.expr).desired_width((ui.available_width() - 30.0).max(60.0)));
                    if let Some(Some(e)) = errors.get(i) {
                        r.tip(e.as_str());
                    }
                    if ui.small_button("−").tip("Quitar la función").clicked() {
                        remove = Some(i);
                    }
                });
                if let Some(Some(e)) = errors.get(i) {
                    ui.label(RichText::new(e).size(11.0).color(pal.warn));
                }
            }
            if let Some(i) = remove {
                p.functions.remove(i);
            }
            if ui.button("+ Función").clicked() {
                let k = p.functions.len();
                p.functions.push(crate::plot::PlotFn { expr: "cos(x)".into(), color: crate::plot::COLORS[k % crate::plot::COLORS.len()], ..Default::default() });
            }
        });
        section(ui, &pal, "Vista", None, |ui| {
            egui::Grid::new("plot-view").num_columns(3).spacing([6.0, 5.0]).show(ui, |ui| {
                for (name, r) in [("x", &mut p.x), ("y", &mut p.y)] {
                    ui.label(name);
                    crate::theme::num_field!(ui, &mut r[0], ui.add(crate::units::Num::new(&mut r[0]).speed(0.1).max_decimals(3)));
                    crate::theme::num_field!(ui, &mut r[1], ui.add(crate::units::Num::new(&mut r[1]).speed(0.1).max_decimals(3)));
                    ui.end_row();
                }
                if matches!(p.kind, crate::plot::PlotKind::Polar | crate::plot::PlotKind::Parametric) {
                    ui.label(if p.kind == crate::plot::PlotKind::Polar { "θ" } else { "t" });
                    crate::theme::num_field!(ui, &mut p.t[0], ui.add(crate::units::Num::new(&mut p.t[0]).speed(0.05).max_decimals(3)));
                    crate::theme::num_field!(ui, &mut p.t[1], ui.add(crate::units::Num::new(&mut p.t[1]).speed(0.05).max_decimals(3)));
                    ui.end_row();
                }
            });
            ui.horizontal_wrapped(|ui| {
                let mid = Point::new(p.w / 2.0, p.h / 2.0);
                if ui.button("+").tip("Acercar").clicked() {
                    crate::plot::zoom(&mut p, 1.25, mid);
                }
                if ui.button("−").tip("Alejar").clicked() {
                    crate::plot::zoom(&mut p, 0.8, mid);
                }
                for (label, d, tip) in [("←", kurbo::Vec2::new(-30.0, 0.0), "Mover a la izquierda"), ("→", kurbo::Vec2::new(30.0, 0.0), "Mover a la derecha"), ("↑", kurbo::Vec2::new(0.0, -30.0), "Mover hacia arriba"), ("↓", kurbo::Vec2::new(0.0, 30.0), "Mover hacia abajo")] {
                    if ui.button(label).tip(if p.kind == crate::plot::PlotKind::Surface { "Girar la superficie" } else { tip }).clicked() {
                        crate::plot::pan(&mut p, -d);
                    }
                }
                if ui.button("Restablecer").tip("La vista de partida").clicked() {
                    let d = crate::plot::Plot::default();
                    p.x = d.x;
                    p.y = d.y;
                    p.yaw = d.yaw;
                    p.pitch = d.pitch;
                }
            });
            if p.kind == crate::plot::PlotKind::Surface {
                pslider(ui, "Giro", &mut p.yaw, -180.0..=180.0, "°", 0, false);
                pslider(ui, "Inclinación", &mut p.pitch, -89.0..=89.0, "°", 0, false);
            }
            ui.horizontal_wrapped(|ui| {
                crate::theme::checkbox(ui, &mut p.grid, "Cuadrícula");
                crate::theme::checkbox(ui, &mut p.axes, "Ejes");
                crate::theme::checkbox(ui, &mut p.numbers, "Números");
                crate::theme::checkbox(ui, &mut p.arrows, "Flechas");
            });
            ui.horizontal(|ui| {
                ui.label("Ejes");
                ui.add(egui::TextEdit::singleline(&mut p.x_label).desired_width(50.0)).tip("Nombre del eje horizontal");
                ui.add(egui::TextEdit::singleline(&mut p.y_label).desired_width(50.0)).tip("Nombre del eje vertical");
            });
            pslider(ui, "Tamaño del texto", &mut p.font_size, 5.0..=24.0, " pt", 0, false);
        });
        if p != before {
            self.plot_update(id, p);
        }
    }
}

fn id_of(t: Option<u64>) -> u64 {
    t.unwrap_or(0)
}

/// Whether the caret is in a matrix's cell.
fn in_matrix(ed: &Editor) -> bool {
    (0..ed.cur.path.len()).any(|d| {
        let (e, _) = ed.cur.path[d];
        matches!(crate::mathedit::row_at(&ed.root, &ed.cur.path[..d]).and_then(|r| r.get(e)), Some(crate::mathedit::El::Matrix(..)))
    })
}
