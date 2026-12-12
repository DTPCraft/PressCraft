//! More of the Trazado panel: arrowheads at the line's ends and markers on its nodes (with the
//! arrowhead editor), a rough edge, and motifs along the line (Illustrator's pattern, art and
//! scatter brushes, CorelDRAW's artistic media), in Pixelmator's look.

use crate::app::App;
use crate::arrowedit::{arrow_choices, centred, marker_preview};
use crate::model::*;
use eframe::egui::{self, RichText, Vec2};
use crate::theme::Tip;

/// What the panel asks for after drawing (it can't while the stroke is being edited).
pub enum StrokeAsk {
    EditArrow(u8),
    MotifFromSelection,
    /// An arrowhead (and node marker) made from the objects chosen.
    ArrowFromSelection,
}

/// The built-in motifs and the document's.
pub fn motif_choices(lib: &StrokeLibrary) -> Vec<Motif> {
    let mut out: Vec<Motif> = builtin_motifs();
    out.extend(lib.motifs.iter().cloned());
    out
}

/// A line's arrowhead or marker as shown: its own marker, or its built-in arrowhead.
fn current_mark(st: &StrokeStyle, place: u8) -> Option<Marker> {
    match place {
        0 => st.start_marker.clone().or_else(|| (st.start_arrow != ArrowHead::None).then(|| Marker::from_arrow(st.start_arrow))),
        1 => st.end_marker.clone().or_else(|| (st.end_arrow != ArrowHead::None).then(|| Marker::from_arrow(st.end_arrow))),
        _ => st.mid_marker.clone(),
    }
}

/// Puts a marker chosen from the list (a built-in arrowhead stays one) on an end or the nodes.
fn put_mark(st: &mut StrokeStyle, place: u8, m: Option<Marker>) {
    let builtin = m.as_ref().and_then(|m| ArrowHead::ALL.iter().copied().find(|a| *a != ArrowHead::None && Marker::from_arrow(*a).path == m.path && Marker::from_arrow(*a).name == m.name));
    match place {
        0 => {
            st.start_arrow = builtin.unwrap_or(ArrowHead::None);
            st.start_marker = if builtin.is_some() { None } else { m };
        }
        1 => {
            st.end_arrow = builtin.unwrap_or(ArrowHead::None);
            st.end_marker = if builtin.is_some() { None } else { m };
        }
        _ => st.mid_marker = m.map(|m| centred(Marker { size: 0.7, ..m })),
    }
}

impl App {
    /// Arrowheads, node markers, the rough edge and the motif of the line being edited.
    pub(crate) fn stroke_more(&mut self, ui: &mut egui::Ui, st: &mut StrokeStyle, lib: &StrokeLibrary) -> Option<StrokeAsk> {
        let pal = self.pal;
        let mut ask = None;
        let choices = arrow_choices(lib);
        crate::theme::section_title(ui, &pal, "Puntas y marcadores");
        // One row each, as wide as the card: name, picture, list and the editor's button.
        let full = ui.available_width();
        for (place, label, tip) in [(0u8, "Inicio", "La punta del principio de la línea"), (1, "Final", "La punta del final de la línea"), (2, "Nodos", "Una marca en cada nodo entre los extremos")] {
            let current = current_mark(st, place);
            let shown = current.as_ref().map(|m| if m.name.is_empty() { "Personalizada".to_string() } else { m.name.clone() }).unwrap_or_else(|| "Ninguna".into());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                ui.add_sized(Vec2::new(44.0, 20.0), egui::Label::new(RichText::new(label).size(12.0))).tip(tip);
                let (pr, _) = ui.allocate_exact_size(Vec2::new(32.0, 18.0), egui::Sense::hover());
                if let Some(m) = &current {
                    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(pr));
                    marker_preview(&mut child, m, pr.size(), pal.ink);
                }
                let combo_w = (full - 44.0 - 32.0 - 26.0 - 16.0).max(70.0);
                crate::theme::combo(("stroke-mark", place)).width(combo_w).selected_text(shown).show_ui(ui, |ui| {
                    if ui.selectable_label(current.is_none(), "Ninguna").clicked() {
                        put_mark(st, place, None);
                    }
                    for c in &choices {
                        ui.horizontal(|ui| {
                            let pic = marker_preview(ui, c, Vec2::new(46.0, 18.0), pal.ink);
                            let on = current.as_ref().is_some_and(|m| m.path == c.path && m.name == c.name);
                            if ui.selectable_label(on, &c.name).clicked() || pic.clicked() {
                                put_mark(st, place, Some(c.clone()));
                            }
                        });
                    }
                });
                if crate::theme::icon_button(ui, &pal, "square-pen", 22.0, false, "Editor de puntas: sus nodos, tamaño, posición, giro y forma").clicked() {
                    ask = Some(StrokeAsk::EditArrow(place));
                }
            });
        }
        // The objects chosen as a new arrowhead or marker (vector objects only).
        let can = self.arrow_source_ok();
        if ui.add_enabled(can, egui::Button::new("Crear punta con la selección")).tip("El contorno de los objetos elegidos se guarda en el documento como punta, para el inicio, el final o los nodos").on_disabled_hover_text("Elige formas, trazados o textos (no imágenes)").clicked() {
            ask = Some(StrokeAsk::ArrowFromSelection);
        }
        // The rough edge is in «Dibujo», after «Línea».
        // Motifs along the line.
        ui.add_space(2.0);
        if crate::theme::fold_header(ui, &pal, "stroke-motif", "Motivo a lo largo del trazado", st.motif.is_some()) {
            let motifs = motif_choices(lib);
            let mut on = st.motif.is_some();
            if crate::theme::checkbox(ui, &mut on, RichText::new("Motivos en vez de la línea").size(12.0)).changed() {
                st.motif = if on { motifs.first().cloned() } else { None };
            }
            if let Some(m) = &mut st.motif {
                let name = if m.name.is_empty() { "Motivo".to_string() } else { m.name.clone() };
                crate::theme::combo("stroke-motif-pick").width(200.0).selected_text(name).show_ui(ui, |ui| {
                    for c in &motifs {
                        if ui.selectable_label(c.name == m.name && c.shapes == m.shapes, &c.name).clicked() {
                            // A new motif keeps how it goes along the line.
                            let keep = (m.mode, m.size, m.spacing, m.rotate, m.scatter, m.jitter, m.keep_line, m.tint);
                            *m = c.clone();
                            if !c.name.is_empty() && lib.motifs.iter().any(|x| x.name == c.name) {
                                (m.mode, m.size, m.spacing, m.rotate, m.scatter, m.jitter, m.keep_line, m.tint) = keep;
                            }
                        }
                    }
                });
                let w = ui.available_width();
                crate::theme::segmented(ui, &pal, &mut m.mode, &[(MotifMode::Repeat, "Repetir"), (MotifMode::Stretch, "Estirar"), (MotifMode::Scatter, "Dispersar")], w);
                crate::theme::pslider(ui, "Tamaño", &mut m.size, 0.2..=30.0, "×", 1, false).tip("El alto del motivo, en grosores de línea");
                if m.mode != MotifMode::Stretch {
                    crate::theme::pslider(ui, "Espaciado", &mut m.spacing, -0.6..=4.0, "", 2, false).tip("El hueco entre copias, en largos de copia");
                }
                if m.mode == MotifMode::Scatter {
                    crate::theme::pslider(ui, "Dispersión", &mut m.scatter, 0.0..=5.0, "", 2, false).tip("Lo lejos que se apartan las copias de la línea");
                    crate::theme::pslider(ui, "Variación", &mut m.jitter, 0.0..=1.0, "", 2, false).tip("Cuánto cambian el tamaño y el giro de cada copia");
                    let mut seed = m.seed as f64;
                    if crate::theme::pslider(ui, "Semilla", &mut seed, 0.0..=99.0, "", 0, false).changed() {
                        m.seed = seed as u32;
                    }
                }
                ui.horizontal_wrapped(|ui| {
                    crate::theme::checkbox(ui, &mut m.rotate, RichText::new("Gira con la línea").size(12.0));
                    ui.add_space(8.0);
                    crate::theme::checkbox(ui, &mut m.keep_line, RichText::new("Línea debajo").size(12.0));
                    ui.add_space(8.0);
                    crate::theme::checkbox(ui, &mut m.tint, RichText::new("Color del trazado").size(12.0));
                });
                // Its own colours, each one editable (they change everywhere it's used in the motif).
                if !m.tint && m.image.is_none() {
                    let mut colours: Vec<Rgba> = vec![];
                    for s in &m.shapes {
                        for p in [Some(&s.fill), s.stroke.as_ref().map(|x| &x.0)].into_iter().flatten() {
                            if let Paint::Solid(c) = p {
                                if !colours.contains(c) && colours.len() < 6 {
                                    colours.push(*c);
                                }
                            }
                        }
                    }
                    if !colours.is_empty() {
                        ui.label(RichText::new("Colores del motivo").size(11.0).color(pal.muted)).tip("Cada color del motivo; cámbialo y cambia en todas sus partes");
                        for (i, c0) in colours.iter().enumerate() {
                            let mut c = *c0;
                            let changed = ui.push_id(("motif-colour", i), |ui| crate::colorui::edit(ui, &mut c)).inner;
                            if changed && c != *c0 {
                                for s in &mut m.shapes {
                                    if s.fill == Paint::Solid(*c0) {
                                        s.fill = Paint::Solid(c);
                                    }
                                    if let Some((p, _)) = &mut s.stroke {
                                        if *p == Paint::Solid(*c0) {
                                            *p = Paint::Solid(c);
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if ui.button("Crear motivo con la selección").tip("Los objetos elegidos se guardan en el documento como motivo para líneas").clicked() {
                ask = Some(StrokeAsk::MotifFromSelection);
            }
        }
        ask
    }
}
