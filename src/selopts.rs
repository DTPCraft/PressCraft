//! The Selección tool's options, each group in its own folding section: «Posición y tamaño» (place,
//! size, reference point, rotation, slant and reflections), a live shape's own settings,
//! «Duplicación avanzada», «Matriz de repetición», «Organizar» (group and ungroup, the path
//! operations, geometry and clipping masks, each in its own list), «Alinear y distribuir» (to the
//! Lienzo or to the objects, the selection as one group or each object on its own, and the chosen
//! nodes), «Extruir» and «Efectos». Fill and stroke belong to the Relleno and Trazado tools.

use crate::app::App;
use crate::menus::{Action, AlignTo};
use crate::model::*;
use eframe::egui::{self, RichText, Vec2};
use kurbo::{Affine, Point};
use crate::theme::Tip;

/// What alignment measures against.
pub const ALIGN_TO: [(u8, &str); 3] = [(0, "Lienzo"), (1, "Objetos"), (2, "Primer elegido")];

/// A list button that runs one of its actions: its title on the button, the actions inside.
fn action_list(ui: &mut egui::Ui, key: &str, title: &str, width: f32, items: &[(&str, Action, bool)]) -> Option<Action> {
    let mut out = None;
    crate::theme::combo(key).width(width).selected_text(title).show_ui(ui, |ui| {
        for (name, a, on) in items {
            if ui.add_enabled(*on, egui::Button::selectable(false, *name)).clicked() {
                out = Some(a.clone());
            }
        }
    });
    out
}

impl App {
    /// The Selección tool's options for what's chosen.
    pub(crate) fn selection_options(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal;
        use crate::theme::{fold_section, section};
        let Some(tab) = self.tab() else { return };
        let sel: Vec<Node> = tab.selected().into_iter().cloned().collect();
        let nodes_chosen = self.node_sel.is_some() && (self.node_more.len() + 1) >= 2;
        if sel.is_empty() && !nodes_chosen {
            ui.label(RichText::new("Sin selección").size(11.0).color(pal.muted)).tip("Elige un objeto en el Lienzo para ver su posición, tamaño, duplicación, organización, alineación, extrusión y efectos.");
            return;
        }
        section(ui, &pal, "Posición y tamaño", None, |ui| self.panel_transform(ui));
        // A live shape's own settings (a rectangle's corners, a polygon's sides, a triangle's
        // angles, a gear's circles...), as its handles on the Lienzo change them.
        if sel.len() == 1 {
            if let Some((id, geom, tool)) = sel.first().and_then(|n| match &n.kind {
                Kind::Shape(s) => crate::figures::tool_for_geom(&s.geom).map(|t| (n.id, s.geom.clone(), t)),
                _ => None,
            }) {
                section(ui, &pal, "Ajustes de la figura", None, |ui| self.figure_settings(ui, tool, Some((id, geom))));
            }
        }
        section(ui, &pal, "Duplicación avanzada", None, |ui| self.duplicate_section(ui));
        section(ui, &pal, "Matriz de repetición", None, |ui| self.repeat_section(ui));
        section(ui, &pal, "Organizar", None, |ui| self.arrange_section(ui, &sel));
        section(ui, &pal, "Alinear y distribuir", None, |ui| self.align_section(ui, sel.len(), nodes_chosen));
        // A text's letters (its type and paragraphs) folded below; dimmed when no text is chosen.
        let has_text = sel.iter().any(|n| matches!(n.kind, Kind::Text(_)));
        fold_section(ui, &pal, "prop-char", "Carácter", false, |ui| {
            ui.add_enabled_ui(has_text, |ui| self.panel_character(ui));
        });
        fold_section(ui, &pal, "prop-para", "Párrafo", false, |ui| {
            ui.add_enabled_ui(has_text, |ui| self.panel_paragraph(ui));
        });
        // Extrusion works on one object at a time.
        section(ui, &pal, "Extruir", None, |ui| {
            ui.add_enabled_ui(sel.len() == 1, |ui| self.vfx_parts(ui, true, false));
        });
        section(ui, &pal, "Efectos", None, |ui| self.vfx_parts(ui, false, true));
    }

    /// Group and ungroup; the path operations, the geometry (booleans) and the clipping mask,
    /// each in its own list (what can't be done with the selection is dimmed).
    fn arrange_section(&mut self, ui: &mut egui::Ui, sel: &[Node]) {
        let ctx = ui.ctx().clone();
        let n = sel.len();
        let group = sel.iter().any(|x| matches!(x.kind, Kind::Group) && !x.children.is_empty());
        let paths = sel.iter().filter(|x| matches!(&x.kind, Kind::Shape(s) if matches!(s.geom, Geom::Path(_)))).count();
        let compound = sel.iter().any(|x| matches!(&x.kind, Kind::Shape(ShapeData { geom: Geom::Path(p), .. }) if p.subs.len() > 1));
        let shapes = sel.iter().filter(|x| matches!(x.kind, Kind::Shape(_) | Kind::Text(_))).count();
        let clipped = sel.iter().any(|x| matches!(x.kind, Kind::Shape(_)) && !x.children.is_empty());
        let mut act: Option<Action> = None;
        ui.horizontal(|ui| {
            let w = ((ui.available_width() - 6.0) / 2.0).max(60.0);
            if ui.add_enabled(n >= 2, egui::Button::new("Agrupar").min_size(Vec2::new(w, 22.0))).clicked() {
                act = Some(Action::Group);
            }
            if ui.add_enabled(group, egui::Button::new("Desagrupar").min_size(Vec2::new(w, 22.0))).clicked() {
                act = Some(Action::Ungroup);
            }
        });
        let w = ui.available_width();
        if let Some(a) = action_list(ui, "sel-paths", "Trazados", w, &[("Combinar", Action::CompoundPath, shapes >= 2 || paths >= 2), ("Descombinar", Action::ReleaseCompound, compound), ("Cerrar trazado", Action::ClosePath, paths >= 1), ("Invertir dirección", Action::ReversePath, paths >= 1)]) {
            act = Some(a);
        }
        use crate::booleans::BoolOp;
        let two = shapes >= 2;
        if let Some(a) = action_list(ui, "sel-geometry", "Geometría", w, &[("Añadir", Action::Boolean(BoolOp::Add), two), ("Sustraer", Action::Boolean(BoolOp::Subtract), two), ("Intersección", Action::Boolean(BoolOp::Intersect), two), ("Excluir", Action::Boolean(BoolOp::Xor), two), ("Dividir", Action::Boolean(BoolOp::Divide), two)]) {
            act = Some(a);
        }
        if let Some(a) = action_list(ui, "sel-clip", "Máscara de recorte", w, &[("Crear", Action::ClipMask, n >= 2), ("Liberar", Action::ReleaseClip, clipped)]) {
            act = Some(a);
        }
        if let Some(a) = act {
            self.action(a, &ctx);
        }
    }

    /// Alignment and distribution: of the objects to the Lienzo, to each other or to the first one
    /// chosen, the selection as one group or each object on its own (Inkscape's «tratar la
    /// selección como un grupo»); and of the chosen nodes.
    fn align_section(&mut self, ui: &mut egui::Ui, count: usize, nodes: bool) {
        let pal = self.pal;
        let ctx = ui.ctx().clone();
        use crate::theme::icon_button;
        if count > 0 {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Con relación a").size(12.0));
                let mut to = self.settings.align_to;
                let w = ui.available_width();
                if crate::theme::segmented(ui, &pal, &mut to, &ALIGN_TO, w) {
                    self.settings.align_to = to;
                    self.settings.save();
                }
            });
            ui.horizontal(|ui| {
                ui.label(RichText::new("La selección").size(12.0));
                for (on, icon, tip) in [(true, "align-as-group", "Como un grupo: se mueve entera, sin cambiar sus posiciones relativas"), (false, "align-each", "Cada objeto por su cuenta")] {
                    if icon_button(ui, &pal, icon, 24.0, self.settings.align_group == on, tip).clicked() {
                        self.settings.align_group = on;
                        self.settings.save();
                    }
                }
                ui.label(RichText::new(if self.settings.align_group { "como un grupo" } else { "cada objeto" }).size(11.0).color(pal.muted));
            });
            let mut act = None;
            ui.horizontal(|ui| {
                for (icon, tip, a) in [("align-start-vertical", "Izquierda", AlignTo::Left), ("align-center-vertical", "Centro horizontal", AlignTo::HCenter), ("align-end-vertical", "Derecha", AlignTo::Right)] {
                    if icon_button(ui, &pal, icon, 28.0, false, tip).clicked() {
                        act = Some(a);
                    }
                }
                ui.add_space(6.0);
                for (icon, tip, a) in [("align-start-horizontal", "Arriba", AlignTo::Top), ("align-center-horizontal", "Centro vertical", AlignTo::VCenter), ("align-end-horizontal", "Abajo", AlignTo::Bottom)] {
                    if icon_button(ui, &pal, icon, 28.0, false, tip).clicked() {
                        act = Some(a);
                    }
                }
            });
            ui.horizontal(|ui| {
                if icon_button(ui, &pal, "align-horizontal-distribute-center", 28.0, false, "Distribuir horizontalmente").clicked() {
                    act = Some(AlignTo::DistH);
                }
                if icon_button(ui, &pal, "align-vertical-distribute-center", 28.0, false, "Distribuir verticalmente").clicked() {
                    act = Some(AlignTo::DistV);
                }
                ui.label(RichText::new("Distribuir").size(11.0).color(pal.muted));
            });
            if let Some(a) = act {
                self.action(Action::AlignObjects(a), &ctx);
            }
        }
        // The nodes chosen in node editing.
        ui.add_space(4.0);
        crate::theme::section_title(ui, &pal, "Nodos");
        let mut node_act = None;
        ui.add_enabled_ui(nodes, |ui| {
            ui.horizontal(|ui| {
                for (icon, tip, a) in [("align-start-vertical", "Nodos a la izquierda", AlignTo::Left), ("align-center-vertical", "Nodos al centro horizontal", AlignTo::HCenter), ("align-end-vertical", "Nodos a la derecha", AlignTo::Right), ("align-start-horizontal", "Nodos arriba", AlignTo::Top), ("align-center-horizontal", "Nodos al centro vertical", AlignTo::VCenter), ("align-end-horizontal", "Nodos abajo", AlignTo::Bottom)] {
                    if icon_button(ui, &pal, icon, 26.0, false, tip).clicked() {
                        node_act = Some(a);
                    }
                }
            });
            ui.horizontal(|ui| {
                if icon_button(ui, &pal, "align-horizontal-distribute-center", 26.0, false, "Distribuir los nodos horizontalmente").clicked() {
                    node_act = Some(AlignTo::DistH);
                }
                if icon_button(ui, &pal, "align-vertical-distribute-center", 26.0, false, "Distribuir los nodos verticalmente").clicked() {
                    node_act = Some(AlignTo::DistV);
                }
            });
        });
        if !nodes {
            crate::theme::note(ui, "Doble clic en una forma y elige dos nodos o más (⇧ clic o un recuadro) para alinearlos o distribuirlos.");
        }
        if let Some(a) = node_act {
            self.align_nodes(a);
        }
    }

    /// Lines up or spreads the chosen nodes (with their handles), in page space.
    pub(crate) fn align_nodes(&mut self, how: AlignTo) {
        let keys: Vec<(u64, usize, usize)> = self.node_sel.iter().chain(self.node_more.iter()).copied().collect();
        if keys.len() < 2 {
            return;
        }
        let Some(tab) = self.tab() else { return };
        // Each node's place on the page.
        let mut at: Vec<((u64, usize, usize), Point, Affine)> = vec![];
        for k in &keys {
            if let Some(Node { kind: Kind::Shape(ShapeData { geom: Geom::Path(p), xf, .. }), .. }) = tab.doc.get(k.0) {
                if let Some(nd) = p.subs.get(k.1).and_then(|s| s.nodes.get(k.2)) {
                    let a = xf.a();
                    at.push((*k, a * Point::new(nd.p[0], nd.p[1]), a));
                }
            }
        }
        if at.len() < 2 {
            return;
        }
        let xs: Vec<f64> = at.iter().map(|x| x.1.x).collect();
        let ys: Vec<f64> = at.iter().map(|x| x.1.y).collect();
        let (x0, x1) = (xs.iter().cloned().fold(f64::MAX, f64::min), xs.iter().cloned().fold(f64::MIN, f64::max));
        let (y0, y1) = (ys.iter().cloned().fold(f64::MAX, f64::min), ys.iter().cloned().fold(f64::MIN, f64::max));
        let mut want: Vec<Point> = at.iter().map(|x| x.1).collect();
        match how {
            AlignTo::Left => want.iter_mut().for_each(|p| p.x = x0),
            AlignTo::Right => want.iter_mut().for_each(|p| p.x = x1),
            AlignTo::HCenter => want.iter_mut().for_each(|p| p.x = (x0 + x1) / 2.0),
            AlignTo::Top => want.iter_mut().for_each(|p| p.y = y0),
            AlignTo::Bottom => want.iter_mut().for_each(|p| p.y = y1),
            AlignTo::VCenter => want.iter_mut().for_each(|p| p.y = (y0 + y1) / 2.0),
            AlignTo::DistH | AlignTo::DistV => {
                let h = how == AlignTo::DistH;
                let mut order: Vec<usize> = (0..at.len()).collect();
                order.sort_by(|a, b| {
                    let (pa, pb) = (at[*a].1, at[*b].1);
                    let (ka, kb) = if h { (pa.x, pb.x) } else { (pa.y, pb.y) };
                    ka.total_cmp(&kb)
                });
                let (lo, hi) = if h { (x0, x1) } else { (y0, y1) };
                let step = (hi - lo) / (order.len() - 1) as f64;
                for (rank, i) in order.iter().enumerate() {
                    if h {
                        want[*i].x = lo + step * rank as f64;
                    } else {
                        want[*i].y = lo + step * rank as f64;
                    }
                }
            }
        }
        let moves: Vec<((u64, usize, usize), kurbo::Vec2)> = at
            .iter()
            .zip(&want)
            .map(|((k, p, a), w)| {
                // The move in the shape's own units (its transform's linear part undone).
                let inv = a.inverse();
                let d = (inv * *w) - (inv * *p);
                (*k, d)
            })
            .collect();
        self.edit("Alinear nodos", |t| {
            for (k, d) in &moves {
                if let Some(Node { kind: Kind::Shape(ShapeData { geom: Geom::Path(p), .. }), .. }) = t.doc.get_mut(k.0) {
                    if let Some(nd) = p.subs.get_mut(k.1).and_then(|s| s.nodes.get_mut(k.2)) {
                        for q in [&mut nd.p, &mut nd.cin, &mut nd.cout] {
                            q[0] += d.x;
                            q[1] += d.y;
                        }
                    }
                }
            }
        });
    }
}
