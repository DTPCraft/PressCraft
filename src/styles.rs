//! Estilo and Símbolos.
//!
//! Estilo shows what the selection is made of, whatever it is (Affinity's Appearance and
//! Illustrator's Appearance panel, in Pixelmator's cards): artistic or paragraph text with its
//! character and paragraph options, its fills and strokes (every kind of fill; width, dashes,
//! arrowheads and markers, variable width, brushes and motifs), its effects, and the styles saved
//! in the document (Illustrator's graphic styles, Affinity's styles), applied with a click.
//!
//! Símbolos keeps objects once in the document and places them as instances that follow them
//! when they change (Illustrator's and Affinity's symbols). Patterns for fills and motifs for
//! lines are made from the selection the same way.

use crate::app::App;
use crate::model::*;
use eframe::egui::{self, Color32, Rect, RichText, Sense, Vec2};
use kurbo::Affine;
use std::hash::{Hash, Hasher};

/// The shapes of some objects (and what is inside their groups) as motif shapes: their outlines
/// on the page, fills and strokes, and the box round them. A clipping mask counts as its own
/// outline: what it holds is cut to it, and its outline is the box (the masked objects beyond it
/// don't widen it).
pub fn shapes_of(nodes: &[Node]) -> (Vec<MotifShape>, kurbo::Rect) {
    type Contours = Vec<Vec<[f64; 2]>>;
    struct Acc {
        out: Vec<MotifShape>,
        bb: Option<kurbo::Rect>,
    }
    fn clipped(p: &kurbo::BezPath, clip: Option<&Contours>) -> Option<kurbo::BezPath> {
        match clip {
            None => Some(p.clone()),
            Some(c) => {
                let r = crate::booleans::run(crate::booleans::BoolOp::Intersect, &[crate::booleans::flatten(p), c.clone()]);
                r.into_iter().find(|b| !b.elements().is_empty())
            }
        }
    }
    fn collect(n: &Node, clip: Option<&Contours>, acc: &mut Acc, grow: bool) {
        if !n.visible {
            return;
        }
        match &n.kind {
            Kind::Shape(s) if !matches!(s.geom, Geom::Table(_)) => {
                let mut p = s.geom.to_bez();
                p.apply_affine(s.xf.a());
                if p.elements().is_empty() {
                    return;
                }
                let mask = s.frame && !n.children.is_empty();
                let half = if s.stroke.visible() { s.stroke.width / 2.0 } else { 0.0 };
                if grow {
                    let r = kurbo::Shape::bounding_box(&p).inflate(half, half);
                    acc.bb = Some(acc.bb.map(|b| b.union(r)).unwrap_or(r));
                }
                // Its fill (cut to the masks it is inside).
                if !s.fill.is_none() {
                    if let Some(c) = clipped(&p, clip) {
                        acc.out.push(MotifShape { path: VPath::from_bez(&c), fill: s.fill.clone(), stroke: None });
                    }
                }
                if mask {
                    // What it holds, cut to its outline; its outline is the box.
                    let own = crate::booleans::flatten(&p);
                    let inner = match clip {
                        Some(c) => crate::booleans::flatten(&crate::booleans::run(crate::booleans::BoolOp::Intersect, &[own.clone(), c.clone()]).into_iter().next().unwrap_or_default()),
                        None => own,
                    };
                    for c in &n.children {
                        collect(c, Some(&inner), acc, false);
                    }
                }
                // Its stroke over what it holds: as an area of its paint, cut like the fill.
                if s.stroke.visible() {
                    let closed = matches!(p.elements().last(), Some(kurbo::PathEl::ClosePath));
                    match clip {
                        None => acc.out.push(MotifShape { path: VPath::from_bez(&p), fill: Paint::None, stroke: Some((s.stroke.paint.clone(), s.stroke.width)) }),
                        Some(_) => {
                            if let Some(area) = crate::strokes::stroke_area(&p, &s.stroke, 1.0, closed).and_then(|a| clipped(&a, clip)) {
                                acc.out.push(MotifShape { path: VPath::from_bez(&area), fill: s.stroke.paint.clone(), stroke: None });
                            }
                        }
                    }
                }
                if !mask {
                    for c in &n.children {
                        collect(c, clip, acc, grow);
                    }
                }
            }
            _ => {
                for c in &n.children {
                    collect(c, clip, acc, grow);
                }
            }
        }
    }
    let mut acc = Acc { out: vec![], bb: None };
    for n in nodes {
        collect(n, None, &mut acc, true);
    }
    (acc.out, acc.bb.unwrap_or(kurbo::Rect::ZERO))
}

/// Shapes moved so their box starts at (0, 0).
fn moved(shapes: Vec<MotifShape>, by: kurbo::Vec2) -> Vec<MotifShape> {
    shapes
        .into_iter()
        .map(|mut s| {
            let mut b = s.path.to_bez();
            b.apply_affine(Affine::translate(-by));
            s.path = VPath::from_bez(&b);
            s
        })
        .collect()
}

/// A symbol's instance placed with `xf` (symbol box → page): a group of copies of its objects.
fn make_instance(doc: &mut Document, sym: &Symbol, xf: Affine) -> Node {
    let gid = doc.new_id();
    let mut g = Node::new(gid, &sym.name, Kind::Group);
    let mut next = doc.next_id + 1;
    for n in &sym.nodes {
        let mut c = n.clone();
        c.reassign_ids(&mut next);
        c.transform_by(xf);
        g.children.push(c);
    }
    doc.next_id = next;
    g.symbol = Some(SymbolLink { id: sym.id, xf: Xf::from(xf) });
    g.expanded = false;
    g
}

/// Every instance of symbol `sid` redone from it (each where it was).
fn refresh_instances(doc: &mut Document, sid: u64) {
    let Some(sym) = doc.symbols.iter().find(|s| s.id == sid).cloned() else { return };
    let mut found: Vec<(u64, Affine)> = vec![];
    for p in doc.pages.iter().chain(doc.masters.iter()) {
        for l in &p.layers {
            l.walk(&mut |n| {
                if let Some(link) = n.symbol.filter(|l| l.id == sid) {
                    found.push((n.id, link.xf.a()));
                }
            });
        }
    }
    for (id, xf) in found {
        let fresh = make_instance(doc, &sym, xf);
        if let Some(n) = doc.get_mut(id) {
            n.children = fresh.children;
            n.name = sym.name.clone();
        }
        let ids: Vec<u64> = doc.get(id).map(|n| n.children.iter().map(|c| c.id).collect()).unwrap_or_default();
        crate::tools::duplicate_stories(doc, &ids);
    }
}

impl App {
    /// Estilo: the selection's text options (artistic or paragraph), its fills and strokes, its
    /// effects, and the styles saved in the document.
    pub(crate) fn panel_style(&mut self, ui: &mut egui::Ui) {
        use crate::theme::{fold_section, section};
        let pal = self.pal;
        let Some(tab) = self.tab() else { return };
        let sel: Vec<Node> = tab.selected().into_iter().cloned().collect();
        let editing = tab.text.as_ref().and_then(|te| tab.doc.get(te.node)).and_then(|n| if let Kind::Text(t) = &n.kind { Some(t.kind) } else { None });
        let text_kind = editing.or_else(|| sel.first().and_then(|n| if let Kind::Text(t) = &n.kind { Some(t.kind) } else { None }));
        if sel.is_empty() && editing.is_none() {
            ui.label(RichText::new("Elige un objeto en el Lienzo: aquí aparecen su texto, su relleno, su trazado y sus efectos.").size(11.5).color(pal.muted));
        }
        // Text: what kind it is, and its options.
        if let Some(k) = text_kind {
            let frame = k == TextKind::Frame;
            let text_id = tab.text.as_ref().map(|te| te.node).or_else(|| sel.first().map(|n| n.id));
            let on_path = text_id.and_then(|id| tab.doc.get(id)).is_some_and(|n| matches!(&n.kind, Kind::Text(t) if t.opts.path.is_some()));
            let title = if frame {
                "Texto de párrafo (marco de texto)"
            } else if on_path {
                "Texto en trazado"
            } else {
                "Texto artístico"
            };
            ui.label(RichText::new(title).font(crate::theme::semibold(12.0)).color(pal.accent));
            fold_section(ui, &pal, "style-char", "Carácter", true, |ui| self.panel_character(ui));
            if frame {
                fold_section(ui, &pal, "style-para", "Párrafo", true, |ui| self.panel_paragraph(ui));
            }
            if on_path {
                fold_section(ui, &pal, "style-path", "Trazado del texto", true, |ui| self.path_text_options(ui));
            } else if !frame {
                ui.label(RichText::new("Para ponerlo sobre un trazado, haz clic con Texto en el borde de una forma, o elige el texto y la forma y usa Texto › Colocar texto en el trazado.").size(11.0).color(pal.muted));
            }
        }
        if sel.first().is_some_and(|n| matches!(n.kind, Kind::Shape(_) | Kind::Text(_))) {
            section(ui, &pal, if text_kind.is_some() { "Relleno y trazado de las letras y el marco" } else { "Relleno y trazado" }, None, |ui| self.panel_appearance(ui));
            fold_section(ui, &pal, "style-fx", "Efectos", false, |ui| self.panel_effects(ui));
        }
        section(ui, &pal, "Estilos del documento", None, |ui| self.saved_styles(ui));
    }

    /// The first selected object's look, as a style.
    pub fn style_from_selection(&self) -> Option<GraphicStyle> {
        let n = self.tab()?.first_selected()?;
        let (fill, stroke) = match &n.kind {
            Kind::Shape(s) => (Some(s.fill.clone()), Some(s.stroke.clone())),
            Kind::Text(t) => (Some(t.fill.clone()), Some(t.stroke.clone())),
            _ => (None, None),
        };
        Some(GraphicStyle { name: String::new(), fill, stroke, appearance: n.appearance.clone(), effects: n.effects.clone(), vfx: n.vfx.clone(), opacity: n.opacity, blend: n.blend })
    }

    /// A saved style on the selected objects.
    pub fn apply_style(&mut self, s: &GraphicStyle) {
        let Some(tab) = self.tab() else { return };
        let ids: Vec<u64> = tab.sel.clone();
        let s = s.clone();
        self.edit("Aplicar estilo", |t| {
            for id in &ids {
                if let Some(n) = t.doc.get_mut(*id) {
                    match &mut n.kind {
                        Kind::Shape(sh) => {
                            if let Some(f) = &s.fill {
                                sh.fill = f.clone();
                            }
                            if let Some(st) = &s.stroke {
                                sh.stroke = st.clone();
                            }
                        }
                        Kind::Text(tx) => {
                            if let Some(f) = &s.fill {
                                tx.fill = f.clone();
                            }
                            if let Some(st) = &s.stroke {
                                tx.stroke = st.clone();
                            }
                        }
                        _ => {}
                    }
                    n.appearance = s.appearance.clone();
                    n.effects = s.effects.clone();
                    n.vfx = s.vfx.clone();
                    n.opacity = s.opacity;
                    n.blend = s.blend;
                }
            }
        });
    }

    /// The styles saved in the document: a chip each (click applies it), and saving the
    /// selection's.
    fn saved_styles(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal;
        let styles = self.tab().map(|t| t.doc.styles.clone()).unwrap_or_default();
        let current = self.style_from_selection();
        let mut apply = None;
        let mut remove = None;
        if styles.is_empty() {
            ui.label(RichText::new("Guarda el aspecto del objeto elegido (rellenos, trazados, efectos y opacidad) para dárselo a otros con un clic.").size(11.0).color(pal.muted));
        }
        let bg = if pal.dark { Color32::from_gray(38) } else { Color32::from_gray(246) };
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
            for (i, s) in styles.iter().enumerate() {
                let (r, resp) = ui.allocate_exact_size(Vec2::new(44.0, 44.0), Sense::click());
                ui.painter().rect_filled(r, 8.0, if resp.hovered() { pal.hover } else { Color32::TRANSPARENT });
                let chip = r.shrink(7.0);
                ui.painter().rect_filled(chip, 6.0, bg);
                if let Some(f) = &s.fill {
                    crate::theme::paint_chip(ui.painter(), chip.shrink(2.0), f, 5.0);
                }
                if let Some(st) = s.stroke.as_ref().filter(|st| st.visible()) {
                    let ring = Rect::from_center_size(chip.center(), chip.size());
                    ui.painter().rect_stroke(ring, 6.0, egui::Stroke::new((st.width as f32).clamp(1.0, 4.0), st.paint.main_color().map(|c| {
                        let [r, g, b, _] = crate::colormgmt::screen(c).to_u8();
                        Color32::from_rgb(r, g, b)
                    }).unwrap_or(pal.ink)), egui::StrokeKind::Inside);
                }
                let resp = resp.on_hover_text(format!("{}: clic para aplicarlo a la selección", s.name));
                if resp.clicked() {
                    apply = Some(i);
                }
                resp.context_menu(|ui| {
                    if ui.button("Eliminar el estilo").clicked() {
                        remove = Some(i);
                        ui.close();
                    }
                });
            }
        });
        if let Some(cur) = current {
            if let Some(name) = crate::palettes::name_popup(ui, "style-save", "Guardar el estilo de la selección…", &format!("Estilo {}", styles.len() + 1)) {
                self.edit("Guardar estilo", |t| t.doc.styles.push(GraphicStyle { name, ..cur }));
            }
        }
        if let Some(i) = apply {
            if let Some(s) = styles.get(i) {
                self.apply_style(s);
            }
        }
        if let Some(i) = remove {
            self.edit("Eliminar estilo", |t| {
                if i < t.doc.styles.len() {
                    t.doc.styles.remove(i);
                }
            });
        }
    }

    /// Símbolos: the document's symbols (a click places one), a new one from the selection, and
    /// an instance redefined, renamed or set free.
    pub(crate) fn panel_symbols(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal;
        let now = ui.input(|i| i.time);
        let Some(tab) = self.tab() else { return };
        let syms = tab.doc.symbols.clone();
        let sel_ids = tab.sel.clone();
        let instance = tab.first_selected().and_then(|n| n.symbol).map(|l| l.id);
        let mut place = None;
        let mut redefine = None;
        let mut remove = None;
        if syms.is_empty() {
            ui.label(RichText::new("Un símbolo guarda objetos una sola vez: sus copias (instancias) cambian todas cuando cambia el símbolo. Elige objetos y crea uno.").size(11.0).color(pal.muted));
        }
        let ctx = ui.ctx().clone();
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
            for s in &syms {
                let tex = self.symbol_thumb(&ctx, s);
                let (r, resp) = ui.allocate_exact_size(Vec2::new(70.0, 84.0), Sense::click());
                let on = instance == Some(s.id);
                ui.painter().rect_filled(r, 8.0, if on { pal.sel } else if resp.hovered() { pal.hover } else { Color32::TRANSPARENT });
                let pic = Rect::from_min_size(r.min + Vec2::new(5.0, 5.0), Vec2::new(60.0, 60.0));
                ui.painter().rect_filled(pic, 6.0, Color32::WHITE);
                if let Some(t) = tex {
                    let sz = t.size_vec2();
                    let k = (56.0 / sz.x.max(sz.y)).min(1.0);
                    ui.painter().image(t.id(), Rect::from_center_size(pic.center(), sz * k), Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
                }
                let name = if s.name.chars().count() > 10 { format!("{}…", s.name.chars().take(9).collect::<String>()) } else { s.name.clone() };
                ui.painter().text(egui::pos2(r.center().x, r.bottom() - 9.0), egui::Align2::CENTER_CENTER, name, egui::FontId::proportional(10.5), pal.ink);
                let resp = resp.on_hover_text(format!("{}: clic para colocarlo en la página", s.name));
                if resp.clicked() {
                    place = Some(s.id);
                }
                resp.context_menu(|ui| {
                    if ui.add_enabled(!sel_ids.is_empty(), egui::Button::new("Redefinir con la selección")).clicked() {
                        redefine = Some(s.id);
                        ui.close();
                    }
                    if ui.button("Eliminar el símbolo (sus copias quedan como grupos)").clicked() {
                        remove = Some(s.id);
                        ui.close();
                    }
                });
            }
        });
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            if ui.add_enabled(!sel_ids.is_empty(), egui::Button::new("+ Símbolo con la selección")).clicked() {
                self.symbol_from_selection(now);
            }
            if ui.add_enabled(instance.is_some(), egui::Button::new("Separar del símbolo")).on_hover_text("La copia elegida deja de seguir al símbolo (queda como un grupo)").clicked() {
                let ids = sel_ids.clone();
                self.edit("Separar del símbolo", |t| {
                    for id in &ids {
                        if let Some(n) = t.doc.get_mut(*id) {
                            n.symbol = None;
                        }
                    }
                });
            }
        });
        if let Some(sid) = instance {
            if let Some(s) = syms.iter().find(|s| s.id == sid) {
                let mut name = s.name.clone();
                ui.horizontal(|ui| {
                    ui.label("Nombre");
                    if ui.text_edit_singleline(&mut name).lost_focus() && name != s.name && !name.trim().is_empty() {
                        let nm = name.trim().to_string();
                        self.edit("Renombrar símbolo", |t| {
                            if let Some(x) = t.doc.symbols.iter_mut().find(|x| x.id == sid) {
                                x.name = nm.clone();
                            }
                            refresh_instances(&mut t.doc, sid);
                        });
                    }
                });
            }
        }
        if let Some(sid) = place {
            self.place_symbol(sid);
        }
        if let Some(sid) = redefine {
            self.redefine_symbol(sid, now);
        }
        if let Some(sid) = remove {
            self.edit("Eliminar símbolo", |t| {
                t.doc.symbols.retain(|s| s.id != sid);
                for p in t.doc.pages.iter_mut().chain(t.doc.masters.iter_mut()) {
                    for l in &mut p.layers {
                        l.walk_mut(&mut |n| {
                            if n.symbol.is_some_and(|x| x.id == sid) {
                                n.symbol = None;
                            }
                        });
                    }
                }
            });
        }
    }

    /// A symbol's picture for the palette (redone when it changes).
    fn symbol_thumb(&mut self, ctx: &egui::Context, s: &Symbol) -> Option<egui::TextureHandle> {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        for n in &s.nodes {
            n.id.hash(&mut h);
        }
        (s.w.to_bits(), s.h.to_bits()).hash(&mut h);
        let key = h.finish();
        if let Some((k, t)) = self.sym_thumbs.get(&s.id) {
            if *k == key {
                return Some(t.clone());
            }
        }
        let tab = self.tab()?;
        let k = 112.0 / s.w.max(s.h).max(1e-6);
        let (w, hh) = (((s.w * k).ceil() as u32).max(1), ((s.h * k).ceil() as u32).max(1));
        let mut pm = tiny_skia::Pixmap::new(w, hh)?;
        let mut page = Page::new(0, "", s.w, s.h);
        let mut layer = Node::new(0, "", Kind::Group);
        layer.children = s.nodes.clone();
        page.layers.push(layer);
        page.bg = None;
        let rc = crate::render::Ctx { doc: &tab.doc, fonts: &self.fonts, layouts: &tab.layouts, outline: false, draft: false, page_number: std::cell::Cell::new(None), grid: None, stitches: false };
        crate::render::render_page(&rc, &page, &mut pm, Affine::scale(k), false);
        let img = egui::ColorImage::from_rgba_premultiplied([w as usize, hh as usize], pm.data());
        let t = ctx.load_texture(format!("symbol-{}", s.id), img, egui::TextureOptions::LINEAR);
        self.sym_thumbs.insert(s.id, (key, t.clone()));
        Some(t)
    }

    /// The selection kept as a new symbol; it becomes an instance of it where it was.
    pub fn symbol_from_selection(&mut self, now: f64) {
        let Some(tab) = self.tab() else { return };
        let sel: Vec<Node> = tab.selected().into_iter().cloned().collect();
        let Some(bb) = tab.sel_bounds() else {
            self.notify("Elige los objetos con los que hacer el símbolo.", now);
            return;
        };
        let page = tab.sel_page().unwrap_or(tab.page);
        let n = tab.doc.symbols.len() + 1;
        let name = if sel.len() == 1 { sel[0].name.clone() } else { format!("Símbolo {n}") };
        self.edit("Crear símbolo", |t| {
            let sid = t.doc.new_id();
            let nodes: Vec<Node> = sel
                .iter()
                .map(|n| {
                    let mut c = n.clone();
                    c.transform_by(Affine::translate(-bb.origin().to_vec2()));
                    c
                })
                .collect();
            let sym = Symbol { id: sid, name: name.clone(), nodes, w: bb.width().max(1e-3), h: bb.height().max(1e-3) };
            for n in &sel {
                t.doc.remove(n.id);
            }
            t.sel.clear();
            let inst = make_instance(&mut t.doc, &sym, Affine::translate(bb.origin().to_vec2()));
            t.doc.symbols.push(sym);
            let id = t.insert(page, inst);
            let kids: Vec<u64> = t.doc.get(id).map(|n| n.children.iter().map(|c| c.id).collect()).unwrap_or_default();
            crate::tools::duplicate_stories(&mut t.doc, &kids);
        });
        self.notify(format!("Símbolo «{name}» creado: sus copias cambian con él (paleta Símbolos)."), now);
    }

    /// An instance of a symbol in the middle of the page, selected.
    pub fn place_symbol(&mut self, sid: u64) {
        let Some(tab) = self.tab() else { return };
        let Some(sym) = tab.doc.symbols.iter().find(|s| s.id == sid).cloned() else { return };
        let page = tab.page;
        let Some(pg) = tab.pages().get(page) else { return };
        let at = Affine::translate(((pg.w - sym.w) / 2.0, (pg.h - sym.h) / 2.0));
        self.edit("Colocar símbolo", |t| {
            let inst = make_instance(&mut t.doc, &sym, at);
            let id = t.insert(page, inst);
            let kids: Vec<u64> = t.doc.get(id).map(|n| n.children.iter().map(|c| c.id).collect()).unwrap_or_default();
            crate::tools::duplicate_stories(&mut t.doc, &kids);
        });
    }

    /// A symbol made of the selection instead (every instance follows).
    pub fn redefine_symbol(&mut self, sid: u64, now: f64) {
        let Some(tab) = self.tab() else { return };
        let sel: Vec<Node> = tab.selected().into_iter().filter(|n| n.symbol.map(|l| l.id) != Some(sid)).cloned().collect();
        let Some(bb) = sel.iter().filter_map(|n| n.box_page_bounds()).reduce(|a, b| a.union(b)) else {
            self.notify("Elige los objetos que pasan a ser el símbolo.", now);
            return;
        };
        self.edit("Redefinir símbolo", |t| {
            if let Some(s) = t.doc.symbols.iter_mut().find(|s| s.id == sid) {
                s.nodes = sel
                    .iter()
                    .map(|n| {
                        let mut c = n.clone();
                        c.transform_by(Affine::translate(-bb.origin().to_vec2()));
                        c
                    })
                    .collect();
                s.w = bb.width().max(1e-3);
                s.h = bb.height().max(1e-3);
            }
            refresh_instances(&mut t.doc, sid);
        });
    }

    /// The selection as a pattern tile kept in the document (for any fill: Relleno ▸ Patrón).
    pub fn pattern_from_selection(&mut self, now: f64) {
        let Some((shapes, image, bb)) = self.motif_source() else {
            self.notify("Elige formas o una imagen para hacer el patrón.", now);
            return;
        };
        let n = self.tab().map(|t| t.doc.library.patterns.len()).unwrap_or(0) + 1;
        let name = format!("Patrón {n}");
        let tile = PatternTile { name: name.clone(), w: bb.width().max(1e-3), h: bb.height().max(1e-3), shapes: moved(shapes, bb.origin().to_vec2()), image };
        self.edit("Crear patrón", |t| t.doc.library.patterns.push(tile));
        self.notify(format!("«{name}» guardado en el documento: elígelo en Estilo ▸ Relleno ▸ Patrón."), now);
    }

    /// The selection as a motif for lines kept in the document (Estilo ▸ Trazado ▸ Motivo).
    pub fn motif_from_selection(&mut self, now: f64) {
        let Some((shapes, image, bb)) = self.motif_source() else {
            self.notify("Elige formas o una imagen para hacer el motivo.", now);
            return;
        };
        let n = self.tab().map(|t| t.doc.library.motifs.len()).unwrap_or(0) + 1;
        let name = format!("Motivo {n}");
        let m = Motif { name: name.clone(), shapes: moved(shapes, bb.origin().to_vec2()), image, w: bb.width().max(1e-3), h: bb.height().max(1e-3), tint: false, size: 4.0, ..Default::default() };
        self.edit("Crear motivo", |t| t.doc.library.motifs.push(m));
        self.notify(format!("«{name}» guardado: elígelo en Estilo ▸ Trazado ▸ Motivo para ponerlo a lo largo de un trazado."), now);
    }

    /// The selection's shapes (and a picture, when one is chosen alone) with their box.
    fn motif_source(&self) -> Option<(Vec<MotifShape>, Option<Raster>, kurbo::Rect)> {
        let tab = self.tab()?;
        let sel: Vec<Node> = tab.selected().into_iter().cloned().collect();
        if let [one] = sel.as_slice() {
            if let Kind::Pixel(p) = &one.kind {
                let bb = one.page_bounds()?;
                return Some((vec![], Some(p.raster.clone()), bb));
            }
        }
        let (shapes, bb) = shapes_of(&sel);
        (!shapes.is_empty() && bb.width() > 0.0 && bb.height() > 0.0).then_some((shapes, None, bb))
    }
}
