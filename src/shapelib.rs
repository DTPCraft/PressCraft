//! The person's own shapes, Pixelmator Pro's way: shapes drawn on the canvas are kept in
//! libraries of their own (saved with PressCraft's settings, so every document has them), shown
//! in «Formas y figuras» after its collections and drawn like any other shape: dragged out to any
//! size (⇧ keeps their proportions), then edited as curves.

use crate::app::App;
use crate::model::*;
use eframe::egui;
use kurbo::{Affine, BezPath, PathEl, Shape as _};

/// One shape of a library.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize, Default)]
pub struct UserShape {
    pub name: String,
    /// Its outline in a box from 0 to 1 across and down.
    pub path: VPath,
    /// Its width over its height when it was kept (a click draws it that way).
    pub aspect: f64,
}

/// A library of the person's shapes.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize, Default)]
pub struct UserLibrary {
    pub name: String,
    pub shapes: Vec<UserShape>,
}

/// The outline of some objects (their shapes, inside groups too), on the page.
pub fn outline_of(nodes: &[&Node]) -> BezPath {
    fn walk(n: &Node, out: &mut BezPath) {
        match &n.kind {
            Kind::Group => {
                for c in &n.children {
                    walk(c, out);
                }
            }
            Kind::Shape(s) if !matches!(s.geom, Geom::Table(_)) => {
                let mut b = s.geom.to_bez();
                b.apply_affine(s.xf.a());
                for el in b.elements() {
                    out.push(*el);
                }
            }
            _ => {}
        }
    }
    let mut out = BezPath::new();
    for n in nodes {
        walk(n, &mut out);
    }
    out
}

/// A shape to keep from an outline on the page: the outline in a 0..1 box, and its proportions.
pub fn user_shape(name: &str, page_path: &BezPath) -> Option<UserShape> {
    if page_path.elements().is_empty() {
        return None;
    }
    let b = page_path.bounding_box();
    let (w, h) = (b.width().max(1e-6), b.height().max(1e-6));
    let mut p = page_path.clone();
    p.apply_affine(Affine::scale_non_uniform(1.0 / w, 1.0 / h) * Affine::translate((-b.x0, -b.y0)));
    Some(UserShape { name: name.into(), path: VPath::from_bez(&p), aspect: w / h })
}

/// The shape drawn into `r` (on the page): a path of its own, and where it goes.
pub fn shape_geom(s: &UserShape, r: kurbo::Rect) -> (Geom, Xf) {
    let mut b = s.path.to_bez();
    b.apply_affine(Affine::scale_non_uniform(r.width().max(0.5), r.height().max(0.5)));
    (Geom::Path(VPath::from_bez(&b)), Xf::translate(r.x0, r.y0))
}

/// The box dragged from `start` to `p` with the proportions `aspect` (width over height), from
/// its middle with `center`.
pub fn keep_aspect(start: kurbo::Point, p: kurbo::Point, aspect: f64, center: bool) -> kurbo::Rect {
    let d = p - start;
    let aspect = aspect.max(1e-6);
    let (mut w, mut h) = (d.x.abs(), d.y.abs());
    if w / h.max(1e-9) > aspect {
        h = w / aspect;
    } else {
        w = h * aspect;
    }
    let (sx, sy) = (if d.x < 0.0 { -1.0 } else { 1.0 }, if d.y < 0.0 { -1.0 } else { 1.0 });
    if center {
        kurbo::Rect::new(start.x - w, start.y - h, start.x + w, start.y + h)
    } else {
        kurbo::Rect::from_points(start, start + kurbo::Vec2::new(w * sx, h * sy))
    }
}

/// A shape's outline as an icon in `rect`, keeping its proportions.
pub fn paint_icon(p: &egui::Painter, rect: egui::Rect, s: &UserShape, color: egui::Color32) {
    let (w, h) = if s.aspect >= 1.0 { (1.0, 1.0 / s.aspect.max(1e-6)) } else { (s.aspect, 1.0) };
    let size = rect.width().min(rect.height()) as f64 * 0.86;
    let (bw, bh) = (w * size, h * size);
    let (x0, y0) = (rect.center().x as f64 - bw / 2.0, rect.center().y as f64 - bh / 2.0);
    let mut b = s.path.to_bez();
    b.apply_affine(Affine::translate((x0, y0)) * Affine::scale_non_uniform(bw, bh));
    let pos = |q: kurbo::Point| egui::pos2(q.x as f32, q.y as f32);
    let mut line: Vec<egui::Pos2> = vec![];
    let mut lines: Vec<Vec<egui::Pos2>> = vec![];
    kurbo::flatten(b.elements().iter().copied(), 0.25, |el| match el {
        PathEl::MoveTo(q) => {
            if line.len() > 1 {
                lines.push(std::mem::take(&mut line));
            }
            line = vec![pos(q)];
        }
        PathEl::LineTo(q) => line.push(pos(q)),
        PathEl::ClosePath => {
            if let Some(f) = line.first().copied() {
                line.push(f);
            }
        }
        _ => {}
    });
    if line.len() > 1 {
        lines.push(line);
    }
    for l in lines {
        p.add(egui::Shape::line(l, egui::Stroke::new(1.5, color)));
    }
}

impl App {
    /// The person's shape chosen for «Formas y figuras», if any.
    pub(crate) fn user_shape(&self) -> Option<&UserShape> {
        let (l, i) = self.shape_opts.user?;
        self.settings.shape_libs.get(l as usize)?.shapes.get(i as usize)
    }

    /// Keeps the selected shapes, as one, in library `lib` (a new one with None).
    pub(crate) fn add_selection_to_library(&mut self, lib: Option<usize>, now: f64) {
        let Some(tab) = self.tab() else { return };
        let nodes = tab.selected();
        let path = outline_of(&nodes);
        let first_name = nodes.first().map(|n| n.name.clone()).unwrap_or_default();
        let libs = &self.settings.shape_libs;
        let li = match lib {
            Some(i) if i < libs.len() => i,
            _ => {
                let n = libs.len() + 1;
                self.settings.shape_libs.push(UserLibrary { name: if n == 1 { "Mis formas".into() } else { format!("Mis formas {n}") }, shapes: vec![] });
                self.settings.shape_libs.len() - 1
            }
        };
        let count = self.settings.shape_libs[li].shapes.len();
        let name = if first_name.is_empty() || first_name.starts_with("Capa") { format!("Forma {}", count + 1) } else { first_name };
        let Some(shape) = user_shape(&name, &path) else {
            self.notify("Elige una o más formas en el lienzo para guardarlas en una biblioteca.", now);
            return;
        };
        self.settings.shape_libs[li].shapes.push(shape);
        self.settings.save();
        let lib_name = self.settings.shape_libs[li].name.clone();
        self.notify(format!("«{name}» se guardó en «{lib_name}»."), now);
    }

    /// The libraries' card in «Formas y figuras»: keep the selection as a shape, make, rename
    /// and delete libraries and shapes.
    pub(crate) fn libraries_card(&mut self, ui: &mut egui::Ui) {
        use egui::RichText;
        let pal = self.pal;
        let now = ui.input(|i| i.time);
        let has_shapes = self.tab().map(|t| t.selected().iter().any(|n| matches!(n.kind, Kind::Shape(_) | Kind::Group))).unwrap_or(false);
        let key = egui::Id::new("shape-lib-current");
        let mut cur: usize = ui.data(|d| d.get_temp(key)).unwrap_or(0);
        let n = self.settings.shape_libs.len();
        cur = cur.min(n.saturating_sub(1));
        if n == 0 {
            ui.label(RichText::new("Dibuja una forma, elígela y guárdala aquí: aparecerá en la lista de formas, en todos tus documentos.").size(11.5).color(pal.muted));
        } else {
            ui.horizontal(|ui| {
                ui.label("Biblioteca");
                let name = self.settings.shape_libs[cur].name.clone();
                crate::theme::combo("shape-lib").width(ui.available_width()).selected_text(name).show_ui(ui, |ui| {
                    for (i, l) in self.settings.shape_libs.iter().enumerate() {
                        ui.selectable_value(&mut cur, i, format!("{} ({})", l.name, l.shapes.len()));
                    }
                });
            });
            let mut name = self.settings.shape_libs[cur].name.clone();
            ui.horizontal(|ui| {
                ui.label("Nombre");
                if ui.add(egui::TextEdit::singleline(&mut name).desired_width(ui.available_width())).changed() && !name.trim().is_empty() {
                    self.settings.shape_libs[cur].name = name.clone();
                    self.settings.save();
                }
            });
        }
        ui.data_mut(|d| d.insert_temp(key, cur));
        ui.horizontal_wrapped(|ui| {
            if ui.add_enabled(has_shapes, egui::Button::new(if n == 0 { "Guardar la selección" } else { "Añadir la selección" })).on_hover_text("La forma elegida (o varias, como una sola) pasa a la biblioteca").clicked() {
                self.add_selection_to_library((n > 0).then_some(cur), now);
            }
            if ui.button("Nueva biblioteca").clicked() {
                let k = self.settings.shape_libs.len() + 1;
                self.settings.shape_libs.push(UserLibrary { name: if k == 1 { "Mis formas".into() } else { format!("Mis formas {k}") }, shapes: vec![] });
                self.settings.save();
                ui.data_mut(|d| d.insert_temp(key, k - 1));
            }
            if n > 0 && ui.button("Borrar la biblioteca").on_hover_text("Borra la biblioteca y sus formas").clicked() {
                self.settings.shape_libs.remove(cur);
                if self.shape_opts.user.map(|(l, _)| l as usize == cur).unwrap_or(false) {
                    self.shape_opts.user = None;
                }
                self.settings.save();
            }
        });
        // The shape of a library being drawn now: its name, and taking it out.
        if let Some((l, i)) = self.shape_opts.user {
            let (l, i) = (l as usize, i as usize);
            if let Some(mut name) = self.settings.shape_libs.get(l).and_then(|lib| lib.shapes.get(i)).map(|s| s.name.clone()) {
                ui.separator();
                ui.horizontal(|ui| {
                    ui.label("Forma");
                    if ui.add(egui::TextEdit::singleline(&mut name).desired_width(ui.available_width())).changed() && !name.trim().is_empty() {
                        self.settings.shape_libs[l].shapes[i].name = name.clone();
                        self.settings.save();
                    }
                });
                if ui.button("Quitar esta forma de la biblioteca").clicked() {
                    self.settings.shape_libs[l].shapes.remove(i);
                    self.shape_opts.user = None;
                    self.settings.save();
                }
            }
        }
    }
}
