//! Stitch's interface: the Puntadas tool (a click on any object of the Lienzo — a shape, a text in
//! any installed or active font, a group such as a logo — makes it embroidery; a picture is
//! digitized on its own), the options cards (the chosen objects' stitches, the design and its
//! hoop, its threads, the simulation, auto-digitizing a picture and the machine files), the hoop
//! drawn round the page and the simulation's needle.

use crate::app::{App, DocTab};
use crate::model::*;
use crate::stitch::{self, Block, Design, StitchKind, StitchSpec, MM};
use crate::tools::Tool;
use eframe::egui::{self, Color32, RichText, Stroke, Vec2};
use kurbo::{Affine, Point};
use std::collections::HashMap;
use std::sync::Arc;

pub struct StitchState {
    /// The stitches drawn as thread (else the objects as they are).
    pub realistic: bool,
    /// The simulation: how many stitches are sewn so far (None: all), whether it runs and how
    /// fast (stitches a second).
    pub sim: Option<f64>,
    pub playing: bool,
    pub speed: f64,
    last: f64,
    /// Auto-digitizing: colours, background left out, detail.
    pub colors: u32,
    pub remove_bg: bool,
    pub detail: f32,
    /// The machine file's format (stitch::FORMATS).
    pub format: usize,
    shown: Option<usize>,
    pub now: f64,
}

impl Default for StitchState {
    fn default() -> Self {
        StitchState { realistic: true, sim: None, playing: false, speed: 400.0, last: 0.0, colors: 5, remove_bg: true, detail: 45.0, format: 0, shown: None, now: 0.0 }
    }
}

/// Hoops (width × height, mm): the most common ones.
pub const HOOPS: [(f64, f64); 11] = [(100.0, 100.0), (130.0, 180.0), (150.0, 150.0), (160.0, 260.0), (180.0, 130.0), (200.0, 200.0), (240.0, 150.0), (260.0, 160.0), (300.0, 200.0), (360.0, 200.0), (400.0, 400.0)];

fn leaves(n: &Node, out: &mut Vec<u64>) {
    match &n.kind {
        Kind::Group => {
            for c in &n.children {
                leaves(c, out);
            }
        }
        Kind::Shape(_) | Kind::Text(_) => out.push(n.id),
        _ => {}
    }
}

impl App {
    /// The chosen objects' parts that can be embroidered (a group's members, deep).
    fn stitch_leaves(&self) -> Vec<u64> {
        let Some(tab) = self.tab() else { return vec![] };
        let mut out = vec![];
        for id in &tab.sel {
            if let Some(n) = tab.doc.get(*id) {
                leaves(n, &mut out);
            }
        }
        out
    }

    /// The Puntadas tool's press: the object under it becomes embroidery (a picture is
    /// digitized), chosen with the selection tool.
    pub(crate) fn stitch_press(&mut self, page: usize, p: Point) -> bool {
        let Some(tab) = self.tab() else { return true };
        let tol = 4.0 / tab.zoom;
        let hit = tab.pages().get(page).and_then(|pg| crate::tools::hit_test(pg, p, tol, false));
        match hit {
            Some(id) => {
                let pixel = matches!(tab.doc.get(id).map(|n| &n.kind), Some(Kind::Pixel(_)));
                if pixel {
                    self.stitch_autodigitize(id);
                } else {
                    if let Some(t) = self.tab_mut() {
                        t.sel = vec![id];
                    }
                    self.stitch_convert(&[id]);
                }
                self.set_tool(Tool::Move);
            }
            None => {
                if let Some(t) = self.tab_mut() {
                    t.sel.clear();
                }
            }
        }
        true
    }

    /// Makes these objects embroidery (each part of a group with the stitch that suits it).
    pub(crate) fn stitch_convert(&mut self, ids: &[u64]) {
        let mut count = 0;
        self.edit("Convertir en bordado", |t| {
            for id in ids {
                if let Some(n) = t.doc.get_mut(*id) {
                    n.walk_mut(&mut |m| {
                        if m.stitch.is_none() && matches!(m.kind, Kind::Shape(_) | Kind::Text(_)) {
                            if let Some(s) = stitch::auto_spec(m) {
                                m.stitch = Some(Box::new(s));
                                count += 1;
                            }
                        }
                    });
                }
            }
        });
        let now = self.stitch.now;
        if count > 0 {
            self.notify(format!("{count} objeto{} ahora se borda{}.", if count == 1 { "" } else { "s" }, if count == 1 { "" } else { "n" }), now);
        }
    }

    fn stitch_remove(&mut self, ids: &[u64]) {
        self.edit("Quitar el bordado", |t| {
            for id in ids {
                if let Some(n) = t.doc.get_mut(*id) {
                    n.walk_mut(&mut |m| m.stitch = None);
                }
            }
        });
    }

    /// A picture digitized: its colours traced into shapes (the background left out), each one
    /// filled with stitches in its colour, grouped above the picture, which is hidden.
    pub(crate) fn stitch_autodigitize(&mut self, id: u64) {
        let now = self.stitch.now;
        let Some((pm, xf, name)) = self.tab().and_then(|t| t.doc.get(id)).and_then(|n| if let Kind::Pixel(p) = &n.kind { Some((p.raster.0.clone(), p.xf.a(), n.name.clone())) } else { None }) else { return };
        // Small enough to trace at once.
        let long = pm.width().max(pm.height()) as f64;
        let k = (420.0 / long).min(1.0);
        let pic = if k < 1.0 {
            let (w, h) = (((pm.width() as f64) * k).round().max(1.0) as u32, ((pm.height() as f64) * k).round().max(1.0) as u32);
            let Some(mut small) = tiny_skia::Pixmap::new(w, h) else { return };
            small.draw_pixmap(0, 0, pm.as_ref().as_ref(), &tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Bicubic, ..Default::default() }, tiny_skia::Transform::from_scale(k as f32, k as f32), None);
            Arc::new(small)
        } else {
            pm.clone()
        };
        let mut opts = crate::trace::TraceOpts::default();
        opts.preset = crate::trace::Preset::Logo;
        opts.colors = self.stitch.colors.clamp(2, 16);
        opts.background = if self.stitch.remove_bg { crate::trace::Background::Edge } else { crate::trace::Background::Keep };
        opts.stacked = false;
        opts.merge = true;
        opts.by_color = false;
        opts.detail = self.stitch.detail;
        opts.smooth = 70.0;
        opts.specks = 35.0;
        opts.gradients = false;
        opts.detect_gradients = false;
        opts.contours = false;
        opts.enlarge = false;
        let Some(res) = crate::trace::trace_now(pic, opts) else {
            self.notify("No se pudo digitalizar la imagen.", now);
            return;
        };
        if res.shapes.is_empty() {
            self.notify("Con estos ajustes no queda nada que bordar: prueba con más colores o sin quitar el fondo.", now);
            return;
        }
        let a = xf * Affine::scale(pm.width() as f64 / res.w.max(1) as f64);
        let mut made = 0;
        self.edit("Autodigitalizar", |t| {
            let gid = t.doc.new_id();
            let mut group = Node::new(gid, &format!("Bordado · {name}"), Kind::Group);
            group.expanded = false;
            for (i, s) in res.shapes.iter().enumerate() {
                let Some(crate::trace::TFill::Solid(c)) = &s.fill else { continue };
                let mut p = s.path.clone();
                p.apply_affine(a);
                let mut n = Node::new(t.doc.new_id(), &format!("Relleno {}", i + 1), Kind::Shape(ShapeData { geom: Geom::Path(VPath::from_bez(&p)), fill: Paint::Solid(*c), stroke: StrokeStyle::default(), xf: Xf::default(), frame: false }));
                // Rows at alternate angles so neighbouring areas show apart.
                n.stitch = Some(Box::new(StitchSpec { kind: StitchKind::Fill, angle: if i % 2 == 0 { 45.0 } else { 135.0 }, ..StitchSpec::default() }));
                group.children.push(n);
            }
            let page = t.doc.find(id).map(|p| p.page).unwrap_or(t.page);
            t.sel = vec![id];
            t.insert(page, group);
            if let Some(n) = t.doc.get_mut(id) {
                n.visible = false;
            }
            t.sel = vec![gid];
            made = gid;
        });
        if made != 0 {
            self.set_tool(Tool::Move);
            self.notify(format!("Imagen digitalizada: {} rellenos en {} colores, agrupados sobre ella (la imagen queda oculta).", res.shapes.len(), res.palette.len()), now);
        }
    }

    /// The page's design for machines (and its blocks in order).
    pub(crate) fn stitch_blocks(&self) -> Vec<(u64, Arc<Vec<Block>>)> {
        let Some(tab) = self.tab() else { return vec![] };
        let Some(pg) = tab.pages().get(tab.page) else { return vec![] };
        stitch::page_blocks(pg, &tab.doc, &tab.layouts)
    }

    pub(crate) fn stitch_design(&self) -> Design {
        let blocks: Vec<Block> = self.stitch_blocks().iter().flat_map(|(_, b)| b.iter().cloned()).collect();
        let name = self.tab().map(|t| t.doc.title.clone()).unwrap_or_else(|| "Bordado".into());
        Design::from_blocks(&name, &blocks)
    }

    pub(crate) fn stitch_export(&mut self) {
        let now = self.stitch.now;
        let d = self.stitch_design();
        if d.stitches.len() < 2 {
            self.notify("La página no tiene nada bordado: convierte objetos en bordado primero.", now);
            return;
        }
        let ext = stitch::FORMATS[self.stitch.format.min(stitch::FORMATS.len() - 1)].0;
        #[cfg(not(any(target_os = "android", target_os = "ios")))]
        {
            let Some(path) = crate::fileio::pick_save(&d.name, ext) else { return };
            match std::fs::write(&path, stitch::write(&d, ext)) {
                Ok(()) => self.notify(format!("Bordado guardado: {}", path.display()), now),
                Err(e) => self.notify(format!("No se pudo guardar el bordado: {e}"), now),
            }
        }
        #[cfg(any(target_os = "android", target_os = "ios"))]
        {
            let _ = ext;
            self.notify("Exportar el bordado llegará pronto a esta plataforma.", now);
        }
    }

    /// Reads a machine file into the page: each colour as stitches exactly where the needle goes.
    pub(crate) fn stitch_import(&mut self) {
        let now = self.stitch.now;
        #[cfg(not(any(target_os = "android", target_os = "ios")))]
        {
            let Some(path) = rfd::FileDialog::new().set_title("Importar bordado").add_filter("Bordados", &["dst", "pes", "pec", "jef", "exp"]).pick_file() else { return };
            let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
            let Ok(data) = std::fs::read(&path) else {
                self.notify("No se pudo leer el archivo.", now);
                return;
            };
            match stitch::read(&data, &ext) {
                Some(d) => self.stitch_place(&d, &path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default()),
                None => self.notify("Este archivo de bordado no se puede leer.", now),
            }
        }
        #[cfg(any(target_os = "android", target_os = "ios"))]
        self.notify("Importar bordados llegará pronto a esta plataforma.", now);
    }

    /// A design read from a file, in the middle of the page, chosen.
    pub(crate) fn stitch_place(&mut self, d: &Design, name: &str) {
        let Some(tab) = self.tab() else { return };
        let page = tab.page;
        let Some(pg) = tab.pages().get(page) else { return };
        let at = Point::new(pg.w / 2.0, pg.h / 2.0);
        self.edit("Importar bordado", |t| {
            let mut next = || t.doc.new_id();
            let nodes = stitch::design_nodes(d, at, &mut next);
            let gid = t.doc.new_id();
            let mut group = Node::new(gid, if name.is_empty() { "Bordado importado" } else { name }, Kind::Group);
            group.children = nodes;
            t.insert(page, group);
        });
        self.set_tool(Tool::Move);
    }

    /// The hoop: the page as big as it, the design kept in its middle.
    fn stitch_set_hoop(&mut self, w_mm: f64, h_mm: f64) {
        self.edit("Bastidor", |t| {
            let page = t.page;
            let Some(pg) = t.pages_mut().get_mut(page) else { return };
            let (w, h) = (w_mm * MM, h_mm * MM);
            let d = kurbo::Vec2::new((w - pg.w) / 2.0, (h - pg.h) / 2.0);
            pg.w = w;
            pg.h = h;
            pg.keep_own_setup();
            for l in &mut pg.layers {
                for c in &mut l.children {
                    c.transform_by(Affine::translate(d));
                }
            }
            t.need_fit = true;
        });
    }

    /// Each frame in Stitch: the simulation goes on, and what it shows reaches the drawing.
    pub(crate) fn stitch_frame(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        let dt = (now - self.stitch.last).clamp(0.0, 0.2);
        self.stitch.last = now;
        self.stitch.now = now;
        let active = self.persona == crate::app::Persona::Stitch && self.stitch.sim.is_some();
        if !active {
            if stitch::SIM.lock().map(|s| s.is_some()).unwrap_or(false) {
                if let Ok(mut s) = stitch::SIM.lock() {
                    *s = None;
                }
                self.stitch.shown = None;
                if let Some(t) = self.tab_mut() {
                    t.canvas.key = None;
                }
            }
            return;
        }
        let blocks = self.stitch_blocks();
        let mut starts = HashMap::new();
        let mut total = 0;
        for (id, b) in &blocks {
            starts.insert(*id, total);
            total += b.iter().map(|x| x.stitches()).sum::<usize>();
        }
        let mut n = self.stitch.sim.unwrap_or(0.0);
        if self.stitch.playing {
            n += self.stitch.speed * dt;
            if n >= total as f64 {
                n = total as f64;
                self.stitch.playing = false;
            }
            ctx.request_repaint();
        }
        self.stitch.sim = Some(n.clamp(0.0, total as f64));
        let shown = n as usize;
        if self.stitch.shown != Some(shown) {
            self.stitch.shown = Some(shown);
            if let Ok(mut s) = stitch::SIM.lock() {
                *s = Some((shown, starts));
            }
            if let Some(t) = self.tab_mut() {
                t.canvas.key = None;
            }
        }
    }

    /// The hoop round the page, and the needle where the simulation is.
    pub(crate) fn paint_stitch(&self, painter: &egui::Painter, view: egui::Rect) {
        if self.persona != crate::app::Persona::Stitch {
            return;
        }
        let Some(tab) = self.tab() else { return };
        let page = tab.page;
        let Some(pg) = tab.pages().get(page) else { return };
        let a = crate::canvas::page_to_screen(tab, view, page, Point::new(0.0, 0.0));
        let b = crate::canvas::page_to_screen(tab, view, page, Point::new(pg.w, pg.h));
        let r = egui::Rect::from_two_pos(a, b);
        let ring = r.expand(9.0);
        let rad = (ring.width().min(ring.height()) * 0.08).clamp(6.0, 40.0);
        painter.rect_stroke(ring, rad, Stroke::new(7.0, Color32::from_rgba_unmultiplied(150, 140, 125, 150)), egui::StrokeKind::Middle);
        painter.rect_stroke(ring.shrink(3.5), rad, Stroke::new(1.0, Color32::from_rgba_unmultiplied(90, 80, 70, 120)), egui::StrokeKind::Middle);
        // The hoop's middle marks.
        let c = r.center();
        let mark = Color32::from_rgba_unmultiplied(120, 120, 128, 120);
        for (from, to) in [(egui::pos2(r.left(), c.y), egui::pos2(r.left() + 8.0, c.y)), (egui::pos2(r.right() - 8.0, c.y), egui::pos2(r.right(), c.y)), (egui::pos2(c.x, r.top()), egui::pos2(c.x, r.top() + 8.0)), (egui::pos2(c.x, r.bottom() - 8.0), egui::pos2(c.x, r.bottom()))] {
            painter.line_segment([from, to], Stroke::new(1.0, mark));
        }
        // The needle.
        if let Some(n) = self.stitch.shown {
            let mut left = n;
            let mut at: Option<Point> = None;
            'outer: for (_, blocks) in self.stitch_blocks() {
                for bl in blocks.iter() {
                    let mut prev: Option<Point> = None;
                    for (p, jump) in &bl.pts {
                        if prev.is_some() && !jump {
                            if left == 0 {
                                break 'outer;
                            }
                            left -= 1;
                        }
                        prev = Some(*p);
                        at = Some(*p);
                    }
                }
            }
            if let Some(p) = at {
                let s = crate::canvas::page_to_screen(tab, view, page, p);
                painter.circle_stroke(s, 7.0, Stroke::new(1.5, self.pal.accent));
                painter.line_segment([s - Vec2::new(11.0, 0.0), s + Vec2::new(11.0, 0.0)], Stroke::new(1.0, self.pal.accent));
                painter.line_segment([s - Vec2::new(0.0, 11.0), s + Vec2::new(0.0, 11.0)], Stroke::new(1.0, self.pal.accent));
            }
        }
    }

    /// Stitch's cards in the options panel.
    pub(crate) fn stitch_options(&mut self, ui: &mut egui::Ui) {
        use crate::theme::{fold_section, section};
        let pal = self.pal;
        self.stitch.now = ui.input(|i| i.time);
        let leaves = self.stitch_leaves();
        let (embroidered, plain): (Vec<u64>, Vec<u64>) = {
            let tab = self.tab();
            leaves.iter().copied().partition(|id| tab.and_then(|t| t.doc.get(*id)).is_some_and(|n| n.stitch.is_some()))
        };
        let pictures: Vec<u64> = self.tab().map(|t| t.sel.iter().copied().filter(|id| matches!(t.doc.get(*id).map(|n| &n.kind), Some(Kind::Pixel(_)))).collect()).unwrap_or_default();
        section(ui, &pal, "Bordado", None, |ui| {
            if leaves.is_empty() && pictures.is_empty() {
                ui.add(egui::Label::new(RichText::new("Cualquier objeto del Lienzo se puede bordar: formas, textos (con cualquier fuente instalada o activa en FontCraft), un logotipo agrupado o una imagen. Elígelo y conviértelo, o haz clic en él con la herramienta Puntadas.").size(11.0).color(pal.muted)).wrap());
                if ui.button("Convertir toda la página").on_hover_text("Todos los objetos de la página pasan a bordarse").clicked() {
                    let ids: Vec<u64> = self.tab().and_then(|t| t.pages().get(t.page).map(|p| p.layers.iter().flat_map(|l| l.children.iter().map(|c| c.id)).collect())).unwrap_or_default();
                    self.stitch_convert(&ids);
                }
            }
            if !plain.is_empty() {
                let n = plain.len();
                if crate::dialogs_ui::primary(ui, &pal, &format!("Convertir en bordado ({n})")) {
                    let sel = self.tab().map(|t| t.sel.clone()).unwrap_or_default();
                    self.stitch_convert(&sel);
                }
            }
            if !pictures.is_empty() {
                ui.add(egui::Label::new(RichText::new("Una imagen se borda digitalizándola: sus colores pasan a rellenos de puntadas (abajo, «Autodigitalizar»).").size(11.0).color(pal.muted)).wrap());
            }
            if let Some(first) = embroidered.first().copied() {
                self.stitch_spec_ui(ui, first, &embroidered);
            }
        });
        if !pictures.is_empty() {
            section(ui, &pal, "Autodigitalizar", None, |ui| {
                ui.horizontal(|ui| {
                    ui.label("Colores");
                    crate::theme::num_field!(ui, &mut self.stitch.colors, 2..=16, ui.add(egui::DragValue::new(&mut self.stitch.colors).range(2..=16)));
                });
                crate::theme::pslider(ui, "Detalle", &mut self.stitch.detail, 0.0..=100.0, "", 0, false);
                ui.checkbox(&mut self.stitch.remove_bg, "Sin bordar el fondo");
                if crate::dialogs_ui::primary(ui, &pal, "Autodigitalizar") {
                    self.stitch_autodigitize(pictures[0]);
                }
            });
        }
        // The design.
        let d = self.stitch_design();
        let st = d.stats();
        section(ui, &pal, "Diseño", None, |ui| {
            let line = |ui: &mut egui::Ui, name: &str, value: String| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(name).size(11.0).color(pal.muted));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(RichText::new(value).size(12.0).color(pal.ink));
                    });
                });
            };
            line(ui, "Puntadas", thousands(st.stitches));
            line(ui, "Colores", st.colors.to_string());
            line(ui, "Saltos y cortes", format!("{} · {}", st.jumps, st.trims));
            line(ui, "Tamaño", format!("{} × {} mm", dec(st.w), dec(st.h)));
            line(ui, "Hilo", format!("{} m", dec(st.thread_m)));
            line(ui, "Tiempo", format!("{} min", dec(st.minutes)));
            let (pw, ph) = self.tab().and_then(|t| t.pages().get(t.page).map(|p| (p.w / MM, p.h / MM))).unwrap_or((100.0, 100.0));
            let fits = st.w <= pw + 0.5 && st.h <= ph + 0.5;
            ui.horizontal(|ui| {
                ui.label("Bastidor");
                let current = format!("{} × {} mm", pw.round(), ph.round());
                let mut pick = None;
                crate::theme::combo("stitch-hoop").width(ui.available_width()).selected_text(current).show_ui(ui, |ui| {
                    for (w, h) in HOOPS {
                        if ui.selectable_label((pw - w).abs() < 0.5 && (ph - h).abs() < 0.5, format!("{w} × {h} mm")).clicked() {
                            pick = Some((w, h));
                        }
                    }
                });
                if let Some((w, h)) = pick {
                    self.stitch_set_hoop(w, h);
                }
            });
            if !fits {
                ui.add(egui::Label::new(RichText::new("El diseño no cabe en este bastidor: elige uno mayor o reduce el diseño.").size(11.0).color(pal.warn)).wrap());
            }
            let mut real = self.stitch.realistic;
            if ui.checkbox(&mut real, "Ver las puntadas como hilo").changed() {
                self.stitch.realistic = real;
                if let Some(t) = self.tab_mut() {
                    t.canvas.key = None;
                }
            }
        });
        fold_section(ui, &pal, "stitch-threads", "Hilos", true, |ui| {
            let blocks = self.stitch_blocks();
            let mut list: Vec<(Rgba, usize)> = vec![];
            for (_, bs) in &blocks {
                for b in bs.iter() {
                    match list.last_mut() {
                        Some(l) if l.0 == b.color => l.1 += b.stitches(),
                        _ => list.push((b.color, b.stitches())),
                    }
                }
            }
            if list.is_empty() {
                ui.label(RichText::new("Sin hilos todavía.").size(11.0).color(pal.muted));
            }
            for (k, (c, n)) in list.iter().enumerate() {
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(Vec2::new(18.0, 14.0), egui::Sense::hover());
                    let [cr, cg, cb, _] = c.to_u8();
                    ui.painter().rect_filled(r, 3.0, Color32::from_rgb(cr, cg, cb));
                    ui.painter().rect_stroke(r, 3.0, Stroke::new(1.0, pal.line), egui::StrokeKind::Inside);
                    ui.label(RichText::new(format!("{}. #{:02X}{:02X}{:02X}", k + 1, cr, cg, cb)).size(12.0));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(RichText::new(thousands(*n)).size(11.0).color(pal.muted));
                    });
                });
            }
        });
        section(ui, &pal, "Simulación", None, |ui| {
            let total = st.stitches as f64;
            let mut n = self.stitch.sim.unwrap_or(total);
            if crate::theme::pslider(ui, "Puntada", &mut n, 0.0..=total.max(1.0), "", 0, false).changed() {
                self.stitch.sim = Some(n);
                self.stitch.playing = false;
            }
            ui.horizontal_wrapped(|ui| {
                let playing = self.stitch.playing;
                if ui.button(if playing { "Pausa" } else { "Bordar" }).on_hover_text("Recorre el diseño puntada a puntada").clicked() {
                    if playing {
                        self.stitch.playing = false;
                    } else {
                        if self.stitch.sim.is_none_or(|v| v >= total) {
                            self.stitch.sim = Some(0.0);
                        }
                        self.stitch.playing = true;
                        ui.ctx().request_repaint();
                    }
                }
                if ui.button("Ver todo").clicked() {
                    self.stitch.sim = None;
                    self.stitch.playing = false;
                }
            });
            let mut speed = self.stitch.speed;
            crate::theme::segmented(ui, &pal, &mut speed, &[(120.0, "Lenta"), (400.0, "Normal"), (2000.0, "Rápida")], ui.available_width());
            self.stitch.speed = speed;
        });
        section(ui, &pal, "Archivo para la bordadora", None, |ui| {
            let mut f = self.stitch.format;
            crate::theme::combo("stitch-format").width(ui.available_width()).selected_text(stitch::FORMATS[f.min(stitch::FORMATS.len() - 1)].1).show_ui(ui, |ui| {
                for (i, (_, name)) in stitch::FORMATS.iter().enumerate() {
                    if ui.selectable_label(f == i, *name).clicked() {
                        f = i;
                    }
                }
            });
            self.stitch.format = f;
            ui.horizontal_wrapped(|ui| {
                if crate::dialogs_ui::primary(ui, &pal, "Exportar bordado…") {
                    self.stitch_export();
                }
                if ui.button("Importar bordado…").on_hover_text("DST, PES, PEC, JEF o EXP: sus puntadas en la página").clicked() {
                    self.stitch_import();
                }
            });
        });
    }

    /// The chosen embroidered objects' stitches (what's changed reaches all of them).
    fn stitch_spec_ui(&mut self, ui: &mut egui::Ui, first: u64, ids: &[u64]) {
        let pal = self.pal;
        let Some((s0, has_line)) = self.tab().and_then(|t| t.doc.get(first)).and_then(|n| n.stitch.as_ref().map(|s| ((**s).clone(), matches!(&n.kind, Kind::Shape(sd) if sd.stroke.visible())))) else { return };
        let mut s = s0.clone();
        ui.add_space(2.0);
        // What it is now: its stitch's picture and name.
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(Vec2::splat(18.0), egui::Sense::hover());
            crate::icons::paint(ui, s.kind.icon(), r, pal.accent);
            let what = if ids.len() > 1 { format!("{} · {} objetos", s.kind.name(), ids.len()) } else { s.kind.name().to_string() };
            ui.label(RichText::new(what).font(crate::theme::semibold(12.0)).color(pal.ink));
        });
        if s.kind == StitchKind::Manual {
            ui.label(RichText::new("Puntadas manuales: la aguja pasa por cada nodo del trazado.").size(11.0).color(pal.muted));
        } else {
            let mut k = s.kind;
            crate::theme::segmented(ui, &pal, &mut k, &[(StitchKind::Fill, StitchKind::Fill.name()), (StitchKind::Satin, StitchKind::Satin.name()), (StitchKind::Run, StitchKind::Run.name())], ui.available_width());
            s.kind = k;
        }
        egui::Grid::new("stitch-spec").num_columns(2).spacing([8.0, 6.0]).show(ui, |ui| {
            ui.label("Hilo");
            ui.horizontal(|ui| {
                let mut own = s.color.is_none();
                if ui.checkbox(&mut own, "Del objeto").changed() {
                    s.color = if own { None } else { Some(Rgba::hex(0x1D1D1F)) };
                }
                if let Some(c) = &mut s.color {
                    crate::colorui::edit(ui, c);
                }
            });
            ui.end_row();
            let mm = |ui: &mut egui::Ui, name: &str, v: &mut f64, lo: f64, hi: f64, tip: &str| {
                ui.label(name).on_hover_text(tip);
                crate::theme::num_field!(ui, v, lo..=hi, ui.add(egui::DragValue::new(v).range(lo..=hi).speed(0.02).max_decimals(2).suffix(" mm")));
                ui.end_row();
            };
            match s.kind {
                StitchKind::Fill => {
                    ui.label("Ángulo");
                    crate::theme::num_field!(ui, &mut s.angle, -180.0..=180.0, ui.add(egui::DragValue::new(&mut s.angle).range(-180.0..=180.0).speed(1.0).suffix("°")));
                    ui.end_row();
                    mm(ui, "Densidad", &mut s.density, 0.15, 3.0, "La distancia entre filas: menos, más cubierto");
                    mm(ui, "Largo de puntada", &mut s.fill_len, 1.0, 8.0, "Cada puntada de una fila");
                    mm(ui, "Compensación", &mut s.pull, 0.0, 1.5, "La tela tira de las puntadas: se alargan esto");
                }
                StitchKind::Satin => {
                    if !has_line {
                        mm(ui, "Ancho", &mut s.width, 0.5, 12.0, "El ancho de la columna (sin trazo, en el contorno)");
                    }
                    mm(ui, "Densidad", &mut s.density, 0.15, 2.0, "La distancia entre puntadas a lo largo de la columna");
                    mm(ui, "Compensación", &mut s.pull, 0.0, 1.5, "La tela tira de las puntadas: se alargan esto");
                }
                StitchKind::Run | StitchKind::Manual => {
                    if s.kind == StitchKind::Run {
                        mm(ui, "Largo de puntada", &mut s.run_len, 0.5, 8.0, "Cada puntada a lo largo de la línea");
                    }
                }
            }
        });
        if s.kind == StitchKind::Run {
            let mut r = if s.repeats >= 3 { 3 } else { 1 };
            crate::theme::segmented(ui, &pal, &mut r, &[(1u32, "Sencillo"), (3u32, "Triple")], ui.available_width());
            s.repeats = r;
        }
        if matches!(s.kind, StitchKind::Fill | StitchKind::Satin) {
            ui.checkbox(&mut s.underlay, "Refuerzo (puntadas debajo)");
        }
        if s.kind == StitchKind::Fill && has_line {
            ui.checkbox(&mut s.outline, "Bordar también su contorno");
        }
        if s.kind != StitchKind::Manual {
            ui.checkbox(&mut s.lock, "Remates al empezar y acabar");
        }
        if s != s0 {
            let changed = s.clone();
            let ids = ids.to_vec();
            self.live_edit("Puntadas", |t| {
                for id in &ids {
                    if let Some(n) = t.doc.get_mut(*id) {
                        if let Some(cur) = &mut n.stitch {
                            apply_changes(cur, &s0, &changed);
                        }
                    }
                }
            });
        }
        if ui.button("Quitar el bordado").clicked() {
            let ids = ids.to_vec();
            self.stitch_remove(&ids);
        }
    }

    /// A Draw page as large as a 100 mm hoop, on linen, with an embroidered badge: a filled
    /// circle with its outline in satin, a star, a word and a running line (Stitch's sample).
    pub(crate) fn stitch_sample_tab(&self) -> DocTab {
        let side = 100.0 * MM;
        let mut doc = crate::sample::new_document(&crate::sample::NewDoc {
            title: "Bordado".into(),
            kind: DocKind::Vector,
            w: side,
            h: side,
            pages: 1,
            facing: false,
            margins: 0.0,
            columns: 1,
            gutter: 12.0,
            bleed: 0.0,
            dpi: 300.0,
            unit: Unit::Mm,
            color: ColorMode::Rgb,
            profile: None,
            transparent: false,
        });
        if let Some(p) = doc.pages.first_mut() {
            p.bg = Some(Rgba::hex(0xEFEAE0));
        }
        let mut tab = DocTab::new(doc, None);
        let c = Point::new(side / 2.0, side / 2.0);
        let mut ids = vec![];
        let mut add = |tab: &mut DocTab, name: &str, geom: Geom, fill: Paint, stroke: StrokeStyle, xf: Xf, spec: StitchSpec| {
            let id = tab.doc.new_id();
            let mut n = Node::new(id, name, Kind::Shape(ShapeData { geom, fill, stroke, xf, frame: false }));
            n.stitch = Some(Box::new(spec));
            tab.insert(0, n);
            ids.push(id);
        };
        let r = 36.0 * MM;
        add(&mut tab, "Insignia", Geom::Ellipse { w: 2.0 * r, h: 2.0 * r }, Paint::Solid(Rgba::hex(0x1E4E8C)), StrokeStyle::solid(Rgba::hex(0xF2F2F2), 2.4 * MM), Xf::translate(c.x - r, c.y - r), StitchSpec { kind: StitchKind::Fill, angle: 30.0, outline: true, ..StitchSpec::default() });
        let s = 30.0 * MM;
        add(&mut tab, "Estrella", Geom::Polygon { w: s, h: s, sides: 5, star: true, inner: 0.45, round: 0.0, twist: 0.0 }, Paint::Solid(Rgba::hex(0xF2B33D)), StrokeStyle::default(), Xf::translate(c.x - s / 2.0, c.y - s * 0.78), StitchSpec { kind: StitchKind::Fill, angle: 90.0, density: 0.35, ..StitchSpec::default() });
        let mut wave = BezPathBuilder::default();
        let y = c.y + 17.0 * MM;
        wave.points = vec![Point::new(c.x - 24.0 * MM, y), Point::new(c.x - 12.0 * MM, y - 3.0 * MM), Point::new(c.x, y), Point::new(c.x + 12.0 * MM, y - 3.0 * MM), Point::new(c.x + 24.0 * MM, y)];
        let path = VPath { subs: vec![SubPath { nodes: wave.points.iter().map(|p| PNode::corner(p.x, p.y)).collect(), closed: false }] };
        add(&mut tab, "Pespunte", Geom::Path(path), Paint::None, StrokeStyle::solid(Rgba::hex(0xF2B33D), 0.6), Xf::default(), StitchSpec { kind: StitchKind::Run, repeats: 3, run_len: 2.0, ..StitchSpec::default() });
        // A word in the interface's font, filled with stitches.
        let size = 11.0 * MM;
        let cf = CharFmt { family: crate::text::DEFAULT_FAMILY.into(), style: "Bold".into(), size, color: Rgba::hex(0xFFFFFF), ..CharFmt::default() };
        let pf = ParaFmt { align: Align::Center, ..ParaFmt::default() };
        let (mut frame, _) = crate::sample::text_node(&mut tab.doc, "Texto", c.x - 34.0 * MM, c.y + 3.0 * MM, 68.0 * MM, size * 1.4, vec![Para::new("BORDA", "[Párrafo básico]", cf, pf)], 1);
        frame.stitch = Some(Box::new(StitchSpec { kind: StitchKind::Fill, angle: 0.0, density: 0.32, fill_len: 2.5, ..StitchSpec::default() }));
        ids.push(frame.id);
        tab.insert(0, frame);
        tab.sel = ids.first().copied().into_iter().collect();
        tab.need_fit = true;
        tab
    }

    /// PRESSCRAFT_TEST=stitchsample / stitchsim / stitchdesign: Stitch's sample (half sewn, or
    /// seen as objects).
    pub(crate) fn test_stitch(&mut self, which: &str) {
        self.set_persona(crate::app::Persona::Stitch);
        let has = self.tab().is_some_and(|t| t.doc.title == "Bordado");
        if !has {
            let tab = self.stitch_sample_tab();
            self.docs.push(tab);
            self.active = self.docs.len() - 1;
        }
        self.set_tool(Tool::Move);
        match which {
            "stitchsim" => {
                let total = self.stitch_design().stats().stitches as f64;
                self.stitch.sim = Some(total * 0.55);
            }
            "stitchdesign" => self.stitch.realistic = false,
            _ => {}
        }
        if let Some(t) = self.tab_mut() {
            t.canvas.key = None;
        }
    }
}

#[derive(Default)]
struct BezPathBuilder {
    points: Vec<Point>,
}

/// What changed from `old` to `new`, put on `cur` (the other settings stay its own).
fn apply_changes(cur: &mut StitchSpec, old: &StitchSpec, new: &StitchSpec) {
    if old.kind != new.kind {
        cur.kind = new.kind;
    }
    if old.color != new.color {
        cur.color = new.color;
    }
    if old.run_len != new.run_len {
        cur.run_len = new.run_len;
    }
    if old.repeats != new.repeats {
        cur.repeats = new.repeats;
    }
    if old.density != new.density {
        cur.density = new.density;
    }
    if old.width != new.width {
        cur.width = new.width;
    }
    if old.pull != new.pull {
        cur.pull = new.pull;
    }
    if old.angle != new.angle {
        cur.angle = new.angle;
    }
    if old.fill_len != new.fill_len {
        cur.fill_len = new.fill_len;
    }
    if old.underlay != new.underlay {
        cur.underlay = new.underlay;
    }
    if old.lock != new.lock {
        cur.lock = new.lock;
    }
    if old.outline != new.outline {
        cur.outline = new.outline;
    }
}

fn thousands(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push('.');
        }
        out.push(ch);
    }
    out
}

fn dec(v: f64) -> String {
    format!("{:.1}", v).replace('.', ",")
}
