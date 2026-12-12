//! Pack's interface: the Envase tool (a click makes a package of the chosen kind there, chosen
//! with the selection tool; a click on one chooses it), the options cards (the kind, its
//! measurements, the material, the dieline's look, the package folded in 3D — turned with the
//! pointer, folded and unfolded — and exporting the dieline to PDF, DXF and SVG) and
//! «Convertir en objetos».

use crate::app::{App, DocTab};
use crate::model::*;
use crate::pack::{self, Material, PackKind, Package, Solid, MM};
use crate::tools::Tool;
use eframe::egui::{self, Color32, Vec2};
use kurbo::{Affine, Point};
use std::sync::Arc;
use crate::theme::Tip;

pub struct PackState {
    /// The kind new packages get.
    pub kind: PackKind,
    /// The 3D view: how far it's folded (0..1), turned and seen from above (degrees).
    pub fold: f64,
    pub yaw: f64,
    pub pitch: f64,
    /// Folding on its own: when it started, from and to.
    pub anim: Option<(f64, f64, f64)>,
    /// The artwork on the printed side: its key, the picture and the map from the net to it.
    tex: Option<(u64, Arc<tiny_skia::Pixmap>, Affine)>,
    /// The picture shown and its key.
    view: Option<(u64, egui::TextureHandle)>,
    /// The options panel scrolls to the 3D view once (the checks' pictures).
    pub reveal: bool,
    pub now: f64,
}

impl Default for PackState {
    fn default() -> Self {
        PackState { kind: PackKind::TuckReverse, fold: 1.0, yaw: -34.0, pitch: 22.0, anim: None, tex: None, view: None, reveal: false, now: 0.0 }
    }
}

/// A package's object, mutable, inside a document tab.
pub(crate) fn pack_mut(t: &mut DocTab, id: u64) -> Option<&mut Package> {
    match t.doc.get_mut(id).map(|n| &mut n.kind) {
        Some(Kind::Shape(ShapeData { geom: Geom::Pack(p), .. })) => Some(p),
        _ => None,
    }
}

fn without(n: &mut Node, id: u64) {
    n.children.retain(|c| c.id != id);
    for c in &mut n.children {
        without(c, id);
    }
}

fn hash_of(v: &[u64]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    v.hash(&mut h);
    h.finish()
}

impl App {
    pub(crate) fn pack_of(&self, id: u64) -> Option<(&Package, Affine, usize)> {
        let tab = self.tab()?;
        let n = tab.doc.get(id)?;
        let Kind::Shape(s) = &n.kind else { return None };
        let Geom::Pack(p) = &s.geom else { return None };
        Some((p, s.xf.a(), tab.page_of(id)?))
    }

    /// The package the options speak of: the chosen one.
    pub(crate) fn pack_target(&self) -> Option<u64> {
        let tab = self.tab()?;
        tab.sel.iter().copied().find(|id| self.pack_of(*id).is_some())
    }

    /// The topmost package whose box holds a page point.
    fn pack_at(&self, page: usize, p: Point) -> Option<u64> {
        let tab = self.tab()?;
        let pg = tab.pages().get(page)?;
        let mut found = None;
        fn walk(n: &Node, p: Point, found: &mut Option<u64>) {
            if !n.visible || n.locked {
                return;
            }
            if let Kind::Shape(ShapeData { geom: Geom::Pack(pk), xf, .. }) = &n.kind {
                if pk.bounds().contains(xf.a().inverse() * p) {
                    *found = Some(n.id);
                }
            }
            for c in &n.children {
                walk(c, p, found);
            }
        }
        for l in &pg.layers {
            walk(l, p, &mut found);
        }
        found
    }

    fn pack_edit(&mut self, id: u64, label: &str, f: impl FnOnce(&mut Package)) {
        self.edit(label, |t| {
            if let Some(p) = pack_mut(t, id) {
                f(p);
            }
        });
    }

    fn pack_live(&mut self, id: u64, label: &str, f: impl FnOnce(&mut Package)) {
        self.live_edit(label, |t| {
            if let Some(p) = pack_mut(t, id) {
                f(p);
            }
        });
    }

    /// The Envase tool's press: a package under it is chosen; elsewhere a new one is made there.
    /// Either way the selection tool takes over, the package chosen.
    pub(crate) fn pack_press(&mut self, page: usize, p: Point) -> bool {
        if let Some(id) = self.pack_at(page, p) {
            if let Some(t) = self.tab_mut() {
                t.sel = vec![id];
            }
            self.set_tool(Tool::Move);
            return true;
        }
        let kind = self.pack.kind;
        self.pack_new(page, p, kind);
        true
    }

    /// A new package of `kind` with its corner at `at`, chosen with the selection tool. The
    /// document gets the spot inks «Corte» and «Hendido» of its dieline.
    pub(crate) fn pack_new(&mut self, page: usize, at: Point, kind: PackKind) -> u64 {
        let mut pkg = Package::new(kind);
        pkg.material = Material::White;
        let mut made = 0;
        self.edit("Nuevo envase", |t| {
            let id = t.doc.new_id();
            for (name, color) in [("Corte", pkg.cut), ("Hendido", pkg.crease)] {
                if !t.doc.swatches.iter().any(|s| s.name == name) {
                    t.doc.swatches.push(Swatch { name: name.into(), color, cmyk: false, spot: true });
                }
            }
            let name = kind.name().to_string();
            pkg.built = None;
            t.insert(page, Node::new(id, &name, Kind::Shape(ShapeData { geom: Geom::Pack(Box::new(pkg)), fill: Paint::None, stroke: StrokeStyle::default(), xf: Xf::translate(at.x, at.y), frame: false })));
            t.sel = vec![id];
            made = id;
        });
        self.set_tool(Tool::Move);
        self.pack.fold = 1.0;
        made
    }

    /// A new package in the middle of the page (Insertar ▸ Envase).
    pub(crate) fn pack_insert(&mut self, kind: PackKind) {
        let Some(tab) = self.tab() else { return };
        let page = tab.page;
        let Some(pg) = tab.pages().get(page) else { return };
        let (pw, ph) = (pg.w, pg.h);
        let id = self.pack_new(page, Point::new(36.0, 36.0), kind);
        // Centred, once its size is known.
        let b = Package::new(kind).build(&self.fonts).bounds;
        self.edit("Centrar el envase", |t| {
            if let Some(Node { kind: Kind::Shape(s), .. }) = t.doc.get_mut(id) {
                s.xf = Xf::translate(((pw - b.width()) / 2.0).max(0.0), ((ph - b.height()) / 2.0).max(0.0));
            }
        });
    }

    /// «Convertir en objetos»: the dieline as paths (the cut and the creases in their spot inks,
    /// glue areas), grouped, editable anywhere.
    pub(crate) fn pack_expand(&mut self, id: u64) {
        let Some((p, xf, _)) = self.pack_of(id) else { return };
        let net = p.net(&self.fonts);
        let p = p.clone();
        let fill = self.tab().and_then(|t| t.doc.get(id)).and_then(|n| if let Kind::Shape(s) = &n.kind { Some(s.fill.clone()) } else { None }).unwrap_or(Paint::None);
        let path = |b: &kurbo::BezPath| {
            let mut q = b.clone();
            q.apply_affine(xf);
            Geom::Path(VPath::from_bez(&q))
        };
        let k = xf.determinant().abs().sqrt();
        self.edit("Convertir en objetos", |t| {
            let gid = t.doc.new_id();
            let mut group = Node::new(gid, &format!("{} (troquel)", p.kind.name()), Kind::Group);
            if !fill.is_none() {
                let nid = t.doc.new_id();
                group.children.push(Node::new(nid, "Área impresa", Kind::Shape(ShapeData { geom: path(&net.area), fill: fill.clone(), stroke: StrokeStyle::default(), xf: Xf::default(), frame: false })));
            }
            if p.show_glue {
                for pn in net.panels.iter().filter(|x| x.glue) {
                    let nid = t.doc.new_id();
                    group.children.push(Node::new(nid, "Pegado", Kind::Shape(ShapeData { geom: path(&pn.outline), fill: Paint::Solid(Rgba { r: 0.0, g: 0.55, b: 0.85, a: 0.10 }), stroke: StrokeStyle::default(), xf: Xf::default(), frame: false })));
                }
            }
            let mut crease = StrokeStyle::solid(p.crease, p.line_w * k);
            crease.dash = vec![8.0, 5.0];
            for c in &net.creases {
                let nid = t.doc.new_id();
                group.children.push(Node::new(nid, "Hendido", Kind::Shape(ShapeData { geom: path(c), fill: Paint::None, stroke: crease.clone(), xf: Xf::default(), frame: false })));
            }
            for c in &net.cuts {
                let nid = t.doc.new_id();
                group.children.push(Node::new(nid, "Corte", Kind::Shape(ShapeData { geom: path(c), fill: Paint::None, stroke: StrokeStyle::solid(p.cut, p.line_w * k), xf: Xf::default(), frame: false })));
            }
            crate::tools::replace_node(&mut t.doc, id, group);
            t.sel = vec![gid];
        });
        let now = self.pack.now;
        self.notify("El troquel es ahora un grupo de trazados (corte, hendido y pegado) que se editan en Draw y Form.", now);
    }

    /// Saves the dieline alone: «pdf» (vector, spot inks), «dxf» or «svg».
    pub(crate) fn pack_export(&mut self, id: u64, ext: &str) {
        let Some((p, _, _)) = self.pack_of(id) else { return };
        let net = p.net(&self.fonts);
        let p = p.clone();
        let name = format!("{} (troquel)", p.kind.name());
        let now = self.pack.now;
        #[cfg(not(any(target_os = "android", target_os = "ios")))]
        {
            let Some(path) = crate::fileio::pick_save(&name, ext) else { return };
            let res = match ext {
                "dxf" => std::fs::write(&path, pack::dxf(&net)),
                "svg" => std::fs::write(&path, pack::svg_file(&net, &p)),
                _ => std::fs::write(&path, pack::pdf(&net, &p)),
            };
            match res {
                Ok(()) => self.notify(format!("Troquel guardado: {}", path.display()), now),
                Err(e) => self.notify(format!("No se pudo guardar el troquel: {e}"), now),
            }
        }
        #[cfg(any(target_os = "android", target_os = "ios"))]
        {
            let _ = (net, name);
            self.notify("Exportar el troquel llegará pronto a esta plataforma.", now);
        }
    }

    /// The artwork on the package's printed side: the page under and over it (all but the
    /// package itself) in the net's units, on the board's colour.
    fn pack_texture(&mut self, id: u64, net: &pack::Net, board: Rgba) -> Option<(Arc<tiny_skia::Pixmap>, Affine)> {
        let tab = self.tab()?;
        let key = hash_of(&[tab.rev, id, net.key, board.to_u8().iter().fold(0u64, |a, v| a * 256 + *v as u64)]);
        if let Some((k, pm, xf)) = &self.pack.tex {
            if *k == key {
                return Some((pm.clone(), *xf));
            }
        }
        let n = tab.doc.get(id)?;
        let Kind::Shape(s) = &n.kind else { return None };
        let xf = s.xf.a();
        let page = tab.page_of(id)?;
        let mut pg = tab.pages().get(page)?.clone();
        for l in &mut pg.layers {
            without(l, id);
        }
        pg.bg = Some(Rgba::CLEAR);
        let b = net.bounds;
        let k = (1100.0 / b.width().max(b.height()).max(1.0)).clamp(0.4, 3.0);
        let (w, h) = ((b.width() * k).ceil() as u32 + 2, (b.height() * k).ceil() as u32 + 2);
        let mut pm = tiny_skia::Pixmap::new(w, h)?;
        pm.fill(crate::render::skia_color(board));
        let to_tex = Affine::scale(k) * Affine::translate((-b.x0, -b.y0));
        let ctx = crate::render::Ctx { doc: &tab.doc, fonts: &self.fonts, layouts: &tab.layouts, outline: false, draft: true, page_number: std::cell::Cell::new(None), grid: None, stitches: false };
        crate::render::render_page(&ctx, &pg, &mut pm, to_tex * xf.inverse(), false);
        let pm = Arc::new(pm);
        self.pack.tex = Some((key, pm.clone(), to_tex));
        Some((pm, to_tex))
    }

    /// Pack's cards in the options panel.
    pub(crate) fn pack_options(&mut self, ui: &mut egui::Ui) {
        use crate::theme::{fold_section, section};
        let pal = self.pal;
        self.pack.now = ui.input(|i| i.time);
        let target = self.pack_target();
        let current: Option<Package> = target.and_then(|id| self.pack_of(id).map(|(p, _, _)| p.clone()));
        // The kind: a tile for each, with its picture (its name and what it is as its pop-up help).
        section(ui, &pal, "Envase", None, |ui| {
            let kind_now = current.as_ref().map(|p| p.kind).unwrap_or(self.pack.kind);
            let tile_w = ((ui.available_width() - 12.0) / 4.0).floor();
            let mut chosen = None;
            for row in PackKind::ALL.chunks(4) {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    for k in row {
                        if crate::theme::option_tile(ui, &pal, tile_w, k.icon(), k.short(), *k == kind_now, &format!("{}\n{}", k.name(), k.hint())).clicked() {
                            chosen = Some(*k);
                        }
                    }
                });
            }
            crate::theme::note(ui, kind_now.hint());
            if let Some(k) = chosen {
                self.pack.kind = k;
                if let Some(id) = target {
                    self.pack_edit(id, "Tipo de envase", |p| p.set_kind(k));
                    if let Some(t) = self.tab_mut() {
                        if let Some(n) = t.doc.get_mut(id) {
                            n.name = k.name().to_string();
                        }
                    }
                }
            }
            if target.is_none() {
                crate::theme::note(ui, "Clic en el Lienzo con la herramienta Envase para crearlo; queda elegido con la herramienta Selección.");
                if crate::dialogs_ui::primary(ui, &pal, "Crear en el Lienzo") {
                    let k = self.pack.kind;
                    self.pack_insert(k);
                }
            }
        });
        let Some(id) = target else { return };
        let Some(p0) = current else { return };
        let unit = |v: f64| v / MM;
        // Measurements.
        section(ui, &pal, "Medidas", None, |ui| {
            let mut p = p0.clone();
            let names = p.kind.dims();
            egui::Grid::new("pack-dims").num_columns(2).spacing([8.0, 6.0]).show(ui, |ui| {
                for (k, name) in names.iter().enumerate() {
                    let Some(name) = name else { continue };
                    let v = match k {
                        0 => &mut p.l,
                        1 => &mut p.w,
                        _ => &mut p.h,
                    };
                    ui.label(*name);
                    let mut mm = unit(*v);
                    // A cone's top may be a point.
                    let lo = if p.kind == PackKind::Cone && k == 0 { 0.0 } else { 1.0 };
                    if crate::theme::num_field!(ui, &mut mm, lo..=2000.0, ui.add(crate::units::Num::new(&mut mm).range(lo..=2000.0).speed(0.5).max_decimals(1).suffix(" mm"))).changed() {
                        *v = mm * MM;
                    }
                    ui.end_row();
                }
                if matches!(p.kind, PackKind::Pyramid | PackKind::Prism | PackKind::Gem | PackKind::Exploding) {
                    ui.label("Lados");
                    let lo = if p.kind == PackKind::Prism { 3 } else { 3 };
                    crate::theme::num_field!(ui, &mut p.sides, lo..=12, ui.add(crate::units::Num::new(&mut p.sides).range(lo..=12)));
                    ui.end_row();
                }
                if let Some(name) = p.kind.tuck_name() {
                    ui.label(name);
                    let mut mm = unit(p.tuck);
                    if crate::theme::num_field!(ui, &mut mm, 2.0..=200.0, ui.add(crate::units::Num::new(&mut mm).range(2.0..=200.0).speed(0.2).max_decimals(1).suffix(" mm"))).changed() {
                        p.tuck = mm * MM;
                    }
                    ui.end_row();
                }
                if p.kind.has_glue() {
                    ui.label("Pegado");
                    let mut mm = unit(p.glue);
                    if crate::theme::num_field!(ui, &mut mm, 3.0..=60.0, ui.add(crate::units::Num::new(&mut mm).range(3.0..=60.0).speed(0.2).max_decimals(1).suffix(" mm"))).changed() {
                        p.glue = mm * MM;
                    }
                    ui.end_row();
                }
                // The kind's own settings (a lid's height and clearance, a heart's shape, a
                // star's points, a curve, a thumb notch...).
                for (i, spec) in p.kind.extras().iter().enumerate() {
                    let Some((name, u, lo, hi, _)) = *spec else { continue };
                    // Chosen with buttons below, not typed.
                    if u == "sel" {
                        continue;
                    }
                    ui.label(name);
                    let mut v = if u == "mm" { unit(p.ex(i)) } else { p.ex(i) };
                    let suffix = match u {
                        "mm" => " mm",
                        "%" => " %",
                        "°" => "°",
                        _ => "",
                    };
                    let decimals = if u.is_empty() { 0 } else { 1 };
                    if crate::theme::num_field!(ui, &mut v, lo..=hi, ui.add(crate::units::Num::new(&mut v).range(lo..=hi).speed(0.2).max_decimals(decimals).suffix(suffix))).changed() {
                        let v = if u.is_empty() { v.round() } else { v };
                        p.set_ex(i, if u == "mm" { v * MM } else { v });
                    }
                    ui.end_row();
                }
            });
            if p.kind == PackKind::Polyhedron {
                let opts: Vec<(Solid, &str)> = Solid::ALL.iter().map(|s| (*s, s.short())).collect();
                crate::theme::segmented(ui, &pal, &mut p.solid, &opts, ui.available_width());
            }
            // A cone open, with a bottom, or closed at both ends.
            if p.kind == PackKind::Cone {
                let mut caps = p.ex(0).round().clamp(0.0, 2.0) as u8;
                if crate::theme::segmented(ui, &pal, &mut caps, &[(0, "Abierto"), (1, "Con fondo"), (2, "Cerrado")], ui.available_width()) {
                    p.set_ex(0, caps as f64);
                }
            }
            if !p.exact() {
                let mut inside = p.inside;
                crate::theme::segmented(ui, &pal, &mut inside, &[(true, "Interiores"), (false, "Exteriores")], ui.available_width());
                p.inside = inside;
            }
            if p != p0 {
                self.pack_live(id, "Medidas del envase", |q| *q = p);
            }
        });
        // Material.
        section(ui, &pal, "Material", None, |ui| {
            let mut p = p0.clone();
            crate::theme::combo("pack-material").width(ui.available_width()).selected_text(p.material.name()).show_ui(ui, |ui| {
                for m in Material::ALL {
                    if ui.selectable_label(p.material == m, m.name()).clicked() {
                        p.material = m;
                        p.thickness = m.thickness() * MM;
                    }
                }
            });
            ui.horizontal(|ui| {
                ui.label("Grosor");
                let mut mm = p.thickness / MM;
                if crate::theme::num_field!(ui, &mut mm, 0.0..=10.0, ui.add(crate::units::Num::new(&mut mm).range(0.0..=10.0).speed(0.02).max_decimals(2).suffix(" mm"))).changed() {
                    p.thickness = mm * MM;
                }
            });
            if p != p0 {
                self.pack_live(id, "Material del envase", |q| *q = p);
            }
        });
        // The dieline's look.
        fold_section(ui, &pal, "pack-lines", "Troquel", true, |ui| {
            let mut p = p0.clone();
            egui::Grid::new("pack-lines-grid").num_columns(2).spacing([8.0, 6.0]).show(ui, |ui| {
                ui.label("Corte");
                crate::colorui::edit(ui, &mut p.cut);
                ui.end_row();
                ui.label("Hendido");
                crate::colorui::edit(ui, &mut p.crease);
                ui.end_row();
                ui.label("Grosor de línea");
                crate::theme::num_field!(ui, &mut p.line_w, 0.1..=4.0, ui.add(crate::units::Num::new(&mut p.line_w).range(0.1..=4.0).speed(0.02).max_decimals(2).suffix(" pt")));
                ui.end_row();
            });
            ui.horizontal(|ui| {
                crate::theme::checkbox(ui, &mut p.show_bleed, "Sangrado");
                ui.add_enabled_ui(p.show_bleed, |ui| {
                    let mut mm = p.bleed / MM;
                    if crate::theme::num_field!(ui, &mut mm, 0.0..=20.0, ui.add(crate::units::Num::new(&mut mm).range(0.0..=20.0).speed(0.1).max_decimals(1).suffix(" mm"))).changed() {
                        p.bleed = mm * MM;
                    }
                });
            });
            crate::theme::checkbox(ui, &mut p.show_glue, "Zonas de pegado");
            crate::theme::checkbox(ui, &mut p.labels, "Nombres de las caras");
            crate::theme::checkbox(ui, &mut p.dims_text, "Medidas y material");
            if p != p0 {
                self.pack_live(id, "Troquel", |q| *q = p);
            }
            crate::theme::note(ui, "Corte y Hendido son tintas planas: se imprimen en sus propias planchas y el troquel se exporta solo.");
        });
        // The package folded.
        section(ui, &pal, "Vista 3D", None, |ui| self.pack_view(ui, id, &p0));
        section(ui, &pal, "Exportar troquel", None, |ui| {
            ui.horizontal_wrapped(|ui| {
                for (label, ext, tip) in [("PDF", "pdf", "PDF vectorial con las tintas planas Corte y Hendido"), ("DXF", "dxf", "Para mesas de corte y plotters (capas CORTE, HENDIDO y SANGRADO)"), ("SVG", "svg", "Para cortadoras y editores vectoriales")] {
                    if ui.button(label).tip(tip).clicked() {
                        self.pack_export(id, ext);
                    }
                }
            });
            if ui.button("Convertir en objetos").tip("El troquel como trazados editables en Draw y Form").clicked() {
                self.pack_expand(id);
            }
        });
    }

    /// The «Vista 3D» card: the package folded, with the artwork on its faces.
    fn pack_view(&mut self, ui: &mut egui::Ui, id: u64, p: &Package) {
        let pal = self.pal;
        let now = ui.input(|i| i.time);
        if let Some((t0, from, to)) = self.pack.anim {
            let k = ((now - t0) / 2.4).clamp(0.0, 1.0);
            self.pack.fold = from + (to - from) * k;
            if k >= 1.0 {
                self.pack.anim = None;
            } else {
                ui.ctx().request_repaint();
            }
        }
        let w = ui.available_width().max(60.0);
        let h = (w * 0.8).round();
        let ppp = ui.ctx().pixels_per_point();
        let (pw, ph) = ((w * ppp).round() as u32, (h * ppp).round() as u32);
        let net = p.net(&self.fonts);
        let (outside, inside) = p.material.colors();
        let board = self.tab().and_then(|t| t.doc.get(id)).and_then(|n| if let Kind::Shape(s) = &n.kind { s.fill.main_color() } else { None }).unwrap_or(outside);
        let tex = self.pack_texture(id, &net, board);
        let view = pack::View3d { fold: self.pack.fold, yaw: self.pack.yaw, pitch: self.pack.pitch, outside: board, inside };
        let key = hash_of(&[net.key, self.pack.tex.as_ref().map(|t| t.0).unwrap_or(0), view.fold.to_bits(), view.yaw.to_bits(), view.pitch.to_bits(), pw as u64, ph as u64]);
        if self.pack.view.as_ref().map(|v| v.0) != Some(key) {
            if let Some(pm) = pack::render_3d(&net, &view, tex.as_ref().map(|(pm, xf)| (pm.as_ref(), *xf)), pw, ph) {
                let img = egui::ColorImage::from_rgba_premultiplied([pm.width() as usize, pm.height() as usize], pm.data());
                match &mut self.pack.view {
                    Some((k, t)) => {
                        t.set(img, egui::TextureOptions::LINEAR);
                        *k = key;
                    }
                    None => {
                        let t = ui.ctx().load_texture("pack-3d", img, egui::TextureOptions::LINEAR);
                        self.pack.view = Some((key, t));
                    }
                }
            }
        }
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, h), egui::Sense::drag());
        if self.pack.reveal {
            ui.scroll_to_rect(rect, Some(egui::Align::Center));
            self.pack.reveal = false;
        }
        let bg = if pal.dark { Color32::from_gray(38) } else { Color32::from_gray(236) };
        ui.painter().rect_filled(rect, 10.0, bg);
        if let Some((_, t)) = &self.pack.view {
            ui.painter().image(t.id(), rect, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
        }
        if resp.hovered() {
            ui.ctx().set_cursor_icon(if resp.dragged() { egui::CursorIcon::Grabbing } else { egui::CursorIcon::Grab });
        }
        if resp.dragged() {
            let d = resp.drag_delta();
            self.pack.yaw = (self.pack.yaw + d.x as f64 * 0.6) % 360.0;
            self.pack.pitch = (self.pack.pitch + d.y as f64 * 0.4).clamp(-85.0, 85.0);
        }
        crate::theme::note(ui, "Arrastra para girarlo. El diseño del Lienzo se ve en sus caras.");
        let mut fold = self.pack.fold * 100.0;
        if crate::theme::pslider(ui, "Plegado", &mut fold, 0.0..=100.0, " %", 0, false).changed() {
            self.pack.fold = fold / 100.0;
            self.pack.anim = None;
        }
        ui.horizontal_wrapped(|ui| {
            let folded = self.pack.fold > 0.5;
            if ui.button(if folded { "Desplegar" } else { "Plegar" }).tip("Lo pliega o despliega paso a paso").clicked() {
                self.pack.anim = Some((now, self.pack.fold, if folded { 0.0 } else { 1.0 }));
                ui.ctx().request_repaint();
            }
            if ui.button("Vista inicial").clicked() {
                self.pack.yaw = -34.0;
                self.pack.pitch = 22.0;
            }
        });
    }

    /// A Form document (A4 across) with a reverse tuck box and its artwork (Pack's sample).
    pub(crate) fn pack_sample_tab(&self) -> DocTab {
        let doc = crate::sample::new_document(&crate::sample::NewDoc {
            title: "Envase".into(),
            kind: DocKind::Layout,
            w: 1191.0,
            h: 842.0,
            pages: 1,
            facing: false,
            margins: 24.0,
            columns: 1,
            gutter: 12.0,
            bleed: 0.0,
            dpi: 300.0,
            unit: Unit::Mm,
            color: ColorMode::Cmyk,
            profile: None,
            transparent: false,
        });
        let mut tab = DocTab::new(doc, None);
        let mut pkg = Package::new(PackKind::TuckReverse);
        pkg.l = 70.0 * MM;
        pkg.w = 35.0 * MM;
        pkg.h = 110.0 * MM;
        let net = pkg.build(&self.fonts);
        let at = Point::new(40.0, 40.0);
        // The artwork: a colour over the faces, a band and a title on the front.
        let front = net.panels.iter().find(|p| p.name == "Frente").map(|p| kurbo::Shape::bounding_box(&p.outline)).unwrap_or_default();
        let back = net.panels.iter().find(|p| p.name == "Trasera").map(|p| kurbo::Shape::bounding_box(&p.outline)).unwrap_or_default();
        let body = net.panels.iter().filter(|p| p.parent.is_none() || ["Lateral", "Trasera", "Frente"].contains(&p.name.as_str())).fold(None::<kurbo::Rect>, |a, p| {
            let r = kurbo::Shape::bounding_box(&p.outline);
            Some(a.map(|x| x.union(r)).unwrap_or(r))
        }).unwrap_or_default();
        let mv = |r: kurbo::Rect| r + at.to_vec2();
        let rect_node = |tab: &mut DocTab, r: kurbo::Rect, c: u32, name: &str| {
            let id = tab.doc.new_id();
            tab.insert(0, Node::new(id, name, Kind::Shape(ShapeData { geom: Geom::Rect { w: r.width(), h: r.height(), r: 0.0, rc: None, ck: None }, fill: Paint::Solid(Rgba::hex(c)), stroke: StrokeStyle::default(), xf: Xf::translate(r.x0, r.y0), frame: false })));
        };
        rect_node(&mut tab, mv(body), 0x2E5B8A, "Fondo");
        let band = kurbo::Rect::new(body.x0, body.y0 + body.height() * 0.58, body.x1, body.y0 + body.height() * 0.72);
        rect_node(&mut tab, mv(band), 0xF2B33D, "Franja");
        for (r, c) in [(front, 0xFFFFFF), (back, 0xFFFFFF)] {
            let sun = kurbo::Rect::from_center_size(r.center() - kurbo::Vec2::new(0.0, r.height() * 0.18), (r.width() * 0.5, r.width() * 0.5));
            let id = tab.doc.new_id();
            let s = mv(sun);
            tab.insert(0, Node::new(id, "Sol", Kind::Shape(ShapeData { geom: Geom::Ellipse { w: s.width(), h: s.height() }, fill: Paint::Solid(Rgba::hex(c)), stroke: StrokeStyle::default(), xf: Xf::translate(s.x0, s.y0), frame: false })));
        }
        let id = tab.doc.new_id();
        for (name, color) in [("Corte", pkg.cut), ("Hendido", pkg.crease)] {
            tab.doc.swatches.push(Swatch { name: name.into(), color, cmyk: false, spot: true });
        }
        tab.insert(0, Node::new(id, PackKind::TuckReverse.name(), Kind::Shape(ShapeData { geom: Geom::Pack(Box::new(pkg)), fill: Paint::None, stroke: StrokeStyle::default(), xf: Xf::translate(at.x, at.y), frame: false })));
        tab.sel = vec![id];
        tab.need_fit = true;
        tab
    }

    /// PRESSCRAFT_TEST=packkinds: every kind of package on a large page.
    pub(crate) fn test_pack_kinds(&mut self) {
        self.set_persona(crate::app::Persona::Pack);
        let doc = crate::sample::new_document(&crate::sample::NewDoc {
            title: "Envases".into(),
            kind: DocKind::Layout,
            w: 2600.0,
            h: 1500.0,
            pages: 1,
            facing: false,
            margins: 20.0,
            columns: 1,
            gutter: 12.0,
            bleed: 0.0,
            dpi: 300.0,
            unit: Unit::Mm,
            color: ColorMode::Cmyk,
            profile: None,
            transparent: false,
        });
        let mut tab = DocTab::new(doc, None);
        let (mut x, mut y, mut row_h) = (20.0, 20.0, 0.0f64);
        for k in PackKind::ALL {
            let mut pkg = Package::new(k);
            if k == PackKind::Polyhedron {
                pkg.solid = Solid::Dodeca;
            }
            let b = pkg.build(&self.fonts).bounds;
            if x + b.width() > 2580.0 {
                x = 20.0;
                y += row_h + 20.0;
                row_h = 0.0;
            }
            let id = tab.doc.new_id();
            tab.insert(0, Node::new(id, k.name(), Kind::Shape(ShapeData { geom: Geom::Pack(Box::new(pkg)), fill: Paint::None, stroke: StrokeStyle::default(), xf: Xf::translate(x, y), frame: false })));
            x += b.width() + 20.0;
            row_h = row_h.max(b.height());
        }
        // The page grows to hold every kind.
        if let Some(p) = tab.doc.pages.first_mut() {
            p.h = p.h.max(y + row_h + 20.0);
        }
        tab.need_fit = true;
        self.docs.push(tab);
        self.active = self.docs.len() - 1;
        self.set_tool(Tool::Move);
    }

    /// PRESSCRAFT_TEST=pack3d (or =pack3d:<kind number>): Pack's sample (or that kind), chosen,
    /// with its 3D view.
    pub(crate) fn test_pack_3d(&mut self, kind: Option<usize>) {
        self.set_persona(crate::app::Persona::Pack);
        let mut tab = self.pack_sample_tab();
        if let Some(k) = kind.and_then(|k| PackKind::ALL.get(k).copied()) {
            if let Some(id) = tab.sel.first().copied() {
                if let Some(p) = pack_mut(&mut tab, id) {
                    p.set_kind(k);
                    if k == PackKind::Polyhedron {
                        p.solid = Solid::Icosa;
                    }
                    // PRESSCRAFT_PACK_SVG=<file>: its dieline written there too (to look at it
                    // closely).
                    if let Ok(path) = std::env::var("PRESSCRAFT_PACK_SVG") {
                        let net = p.build(&self.fonts);
                        let body = crate::pack::svg(&net, p, kurbo::Affine::IDENTITY);
                        let bb = kurbo::Shape::bounding_box(&net.area);
                        let _ = std::fs::write(path, format!("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"{:.1} {:.1} {:.1} {:.1}\">{body}</svg>", bb.x0 - 10.0, bb.y0 - 10.0, bb.width() + 20.0, bb.height() + 20.0));
                    }
                }
            }
        }
        self.docs.push(tab);
        self.active = self.docs.len() - 1;
        self.set_tool(Tool::Move);
        self.pack.fold = std::env::var("PRESSCRAFT_FOLD").ok().and_then(|v| v.parse().ok()).unwrap_or(1.0);
        self.pack.reveal = true;
    }
}
