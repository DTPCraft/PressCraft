//! The Print window in Pixelmator Pro's look: tabs in a capsule, every option set apart in its
//! own card, and the preview of each sheet beside them with the system's chevrons to move
//! between sheets. The tabs follow the prepress print windows (TraceDraw's, CorelDRAW's): General,
//! Color, Tramas, Imposición, Marcas and Problemas. It always fits in PressCraft's window: the
//! options scroll inside.

use crate::app::App;
use crate::print::*;
use crate::theme::{chevron, section, Dir, Pal};
use eframe::egui::{self, Color32, CornerRadius, RichText, Sense, Vec2};
use crate::theme::Tip;

fn grid(ui: &mut egui::Ui, id: &str, add: impl FnOnce(&mut egui::Ui)) {
    egui::Grid::new(id).num_columns(2).spacing([12.0, 7.0]).show(ui, |ui| add(ui));
}

fn swatch(ui: &mut egui::Ui, rgb: [u8; 3]) {
    let (r, _) = ui.allocate_exact_size(Vec2::splat(12.0), Sense::hover());
    ui.painter().rect_filled(r, CornerRadius::same(3), Color32::from_rgb(rgb[0], rgb[1], rgb[2]));
}

fn note(ui: &mut egui::Ui, _pal: &Pal, text: &str) {
    crate::theme::note(ui, text);
}

/// A small button with the system's chevron (the sheets of the preview).
pub(crate) fn nav_button(ui: &mut egui::Ui, pal: &Pal, dir: Dir, enabled: bool, tip: &str) -> bool {
    let (r, resp) = ui.allocate_exact_size(Vec2::new(26.0, 22.0), Sense::click());
    if enabled && resp.hovered() {
        ui.painter().rect_filled(r, CornerRadius::same(11), pal.hover);
    }
    chevron(ui.painter(), r.center(), 8.0, dir, if enabled { pal.ink } else { pal.faint });
    enabled && resp.tip(tip).clicked()
}

pub(crate) fn general(ui: &mut egui::Ui, pal: &Pal, st: &mut PrintState) {
    section(ui, pal, "Impresora", None, |ui| {
        grid(ui, "print-general", |ui| {
            ui.label("Destino");
            crate::theme::combo("print-dest").width(240.0).selected_text(st.printers.get(st.printer).cloned().unwrap_or_default()).show_ui(ui, |ui| {
                for (i, p) in st.printers.iter().enumerate() {
                    ui.selectable_value(&mut st.printer, i, p);
                }
            });
            ui.end_row();
            ui.label("Papel");
            crate::theme::combo("print-paper").width(240.0).selected_text(PAPERS[st.paper].0).show_ui(ui, |ui| {
                for (i, p) in PAPERS.iter().enumerate() {
                    ui.selectable_value(&mut st.paper, i, p.0);
                }
            });
            ui.end_row();
            ui.label("Orientación");
            crate::theme::segmented(ui, pal, &mut st.orientation, &[(0, "Automática"), (1, "Vertical"), (2, "Horizontal")], 240.0);
            ui.end_row();
        });
    });
    section(ui, pal, "Lienzos", None, |ui| {
        ui.radio_value(&mut st.range, 0, "Todo el documento");
        ui.radio_value(&mut st.range, 1, "Lienzo actual");
        ui.horizontal(|ui| {
            ui.radio_value(&mut st.range, 2, "Lienzos:");
            ui.add_enabled(st.range == 2, egui::TextEdit::singleline(&mut st.pages).desired_width(150.0));
        });
        ui.radio_value(&mut st.range, 3, "Selección");
        crate::theme::segmented(ui, pal, &mut st.parity, &[(0, "Todas"), (1, "Impares"), (2, "Pares")], 240.0);
        ui.checkbox(&mut st.reverse, "Orden inverso (la última hoja primero)");
    });
    section(ui, pal, "Copias", None, |ui| {
        ui.horizontal(|ui| {
            crate::theme::num_field!(ui, &mut st.copies, 1..=999, ui.add(egui::DragValue::new(&mut st.copies).range(1..=999)));
            ui.checkbox(&mut st.collate, "Intercalar");
        });
    });
}

/// Salida: what the sheets carry (composite colour, grey, process separations, or process and
/// spot plates), and every ink with its plate and screen — lineature, angle and dot shape each
/// (the separations and the halftone screens together, as InDesign's Output and Ink Manager).
pub(crate) fn output(ui: &mut egui::Ui, pal: &Pal, st: &mut PrintState) {
    section(ui, pal, "Salida", None, |ui| {
        let w = ui.available_width().min(300.0);
        crate::theme::combo("print-output").width(w).selected_text(OUTPUTS[(st.color as usize).min(3)]).show_ui(ui, |ui| {
            for (i, o) in OUTPUTS.iter().enumerate() {
                ui.selectable_value(&mut st.color, i as u8, *o);
            }
        });
        note(
            ui,
            pal,
            match st.color {
                0 => "Una hoja por Lienzo, en color, como se ve en el Lienzo.",
                1 => "Una hoja por Lienzo, en grises.",
                2 => "Una plancha por tinta de proceso (cian, magenta, amarillo y negro); las tintas planas se convierten a CMYK.",
                _ => "Las planchas de proceso y una plancha para cada tinta plana del documento; lo que lleva una tinta plana se reserva en las demás.",
            },
        );
    });
    let dpi = st.dpi;
    let separated = st.color >= 2;
    section(ui, pal, "Tintas y tramas", None, |ui| {
        ui.horizontal(|ui| {
            crate::theme::toggle(ui, pal, &mut st.halftone);
            ui.label(RichText::new("Simular la trama de semitonos").size(12.0));
        });
        // Every ink at once: a lineature and a dot shape for all of them.
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Para todas").size(11.0).color(pal.muted));
            crate::theme::combo("print-lpi-all").width(96.0).selected_text("Lineatura…").show_ui(ui, |ui| {
                for l in LPIS {
                    if ui.selectable_label(false, format!("{l:.0} lpp")).clicked() {
                        st.lpi = l;
                        st.lpis = [l; 4];
                        for s in &mut st.spots {
                            s.lpi = l;
                        }
                    }
                }
            });
            crate::theme::combo("print-dot-all").width(96.0).selected_text("Punto…").show_ui(ui, |ui| {
                for (i, d) in DOTS.iter().enumerate() {
                    if ui.selectable_label(false, *d).clicked() {
                        st.dot = i as u8;
                        st.dots = [i as u8; 4];
                        for s in &mut st.spots {
                            s.dot = i as u8;
                        }
                    }
                }
            });
        });
        ui.add_space(2.0);
        // One row per ink: plate, colour, name, lineature, angle, dot.
        let spots_shown = st.color == 3;
        let rows = 4 + if spots_shown { st.spots.len() } else { 0 };
        if ui.available_width() < 430.0 {
            for i in 0..rows {
                let (name, rgb) = if i < 4 { (INKS[i].0.to_string(), INKS[i].1) } else { (st.spots[i - 4].name.clone(), st.spots[i - 4].rgb()) };
                egui::Frame::NONE.fill(pal.field).corner_radius(6.0).inner_margin(egui::Margin::symmetric(6, 4)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        {
                            let print = if i < 4 { &mut st.plates[i] } else { &mut st.spots[i - 4].print };
                            ui.add_enabled(separated, egui::Checkbox::without_text(print)).tip("Imprimir su plancha");
                        }
                        swatch(ui, rgb);
                        let dot_w = 92.0;
                        let name_w = (ui.available_width() - dot_w - 8.0).max(30.0);
                        ui.allocate_ui_with_layout(Vec2::new(name_w, 18.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            ui.add(egui::Label::new(RichText::new(&name).size(12.0)).truncate()).tip(&name);
                        });
                        let dot = if i < 4 { &mut st.dots[i] } else { &mut st.spots[i - 4].dot };
                        crate::theme::combo(("print-dot", i)).width(dot_w - 6.0).selected_text(DOTS[(*dot as usize) % DOTS.len()]).show_ui(ui, |ui| {
                            for (k, d) in DOTS.iter().enumerate() {
                                ui.selectable_value(dot, k as u8, *d);
                            }
                        });
                    });
                    ui.horizontal(|ui| {
                        let (lpi, angle) = if i < 4 { (&mut st.lpis[i], &mut st.angles[i]) } else {
                            let s = &mut st.spots[i - 4];
                            (&mut s.lpi, &mut s.angle)
                        };
                        crate::theme::num_field!(ui, lpi, 1.0..=300.0, ui.add(egui::DragValue::new(lpi).range(1.0..=300.0).speed(0.5).max_decimals(0).suffix(" lpp"))).tip("Lineatura de esta tinta (desde 1 lpp)");
                        crate::theme::num_field!(ui, angle, 0.0..=180.0, ui.add(egui::DragValue::new(angle).range(0.0..=180.0).speed(0.5).max_decimals(1).suffix("°"))).tip("Ángulo de su trama");
                    });
                });
                ui.add_space(3.0);
            }
        } else {
        egui::Grid::new("print-inks").num_columns(6).spacing([6.0, 5.0]).show(ui, |ui| {
            for i in 0..rows {
                let (name, rgb) = if i < 4 { (INKS[i].0.to_string(), INKS[i].1) } else { (st.spots[i - 4].name.clone(), st.spots[i - 4].rgb()) };
                {
                    let print = if i < 4 { &mut st.plates[i] } else { &mut st.spots[i - 4].print };
                    ui.add_enabled(separated, egui::Checkbox::without_text(print)).tip("Imprimir su plancha");
                }
                ui.horizontal(|ui| {
                    swatch(ui, rgb);
                    ui.allocate_ui_with_layout(Vec2::new(96.0, 18.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.set_min_width(96.0);
                        ui.add(egui::Label::new(RichText::new(&name).size(12.0)).truncate()).tip(&name);
                    });
                });
                let (lpi, angle, dot) = if i < 4 { (&mut st.lpis[i], &mut st.angles[i], &mut st.dots[i]) } else {
                    let s = &mut st.spots[i - 4];
                    (&mut s.lpi, &mut s.angle, &mut s.dot)
                };
                crate::theme::num_field!(ui, lpi, 1.0..=300.0, ui.add(egui::DragValue::new(lpi).range(1.0..=300.0).speed(0.5).max_decimals(0).suffix(" lpp"))).tip("Lineatura de esta tinta (desde 1 lpp)");
                crate::theme::num_field!(ui, angle, 0.0..=180.0, ui.add(egui::DragValue::new(angle).range(0.0..=180.0).speed(0.5).max_decimals(1).suffix("°"))).tip("Ángulo de su trama");
                crate::theme::combo(("print-dot", i)).width(84.0).selected_text(DOTS[(*dot as usize) % DOTS.len()]).show_ui(ui, |ui| {
                    for (k, d) in DOTS.iter().enumerate() {
                        ui.selectable_value(dot, k as u8, *d);
                    }
                });
                ui.end_row();
            }
        });
        }
        if st.color != 3 && !st.spots.is_empty() {
            note(ui, pal, &format!("El documento tiene {} tinta(s) plana(s): elige «Tintas planas» para darles su plancha y su trama.", st.spots.len()));
        }
        ui.horizontal_wrapped(|ui| {
            if ui.button("Ángulos habituales (15°, 75°, 0°, 45°)").clicked() {
                st.angles = STD_ANGLES;
            }
        });
        ui.add_enabled_ui(separated, |ui| {
            ui.checkbox(&mut st.skip_empty, "Omitir las planchas vacías");
            ui.checkbox(&mut st.ink_in_color, "Mostrar cada plancha en su color");
        });
        note(ui, pal, &format!("Lineaturas de 1 a 300 lpp. A {dpi:.0} ppp caben hasta {:.0} lpp; sin trama simulada, la impresora o la filmadora trama las hojas con su propio lineaje.", dpi / 6.0));
    });
    section(ui, pal, "Resolución", None, |ui| {
        let mut d = st.dpi as u32;
        crate::theme::segmented(ui, pal, &mut d, &[(150, "150 ppp"), (300, "300 ppp"), (600, "600 ppp")], 260.0);
        st.dpi = d as f64;
        note(ui, pal, "La resolución de las hojas que recibe la impresora.");
    });
}

pub(crate) fn imposition(ui: &mut egui::Ui, pal: &Pal, st: &mut PrintState) {
    section(ui, pal, "Posición y tamaño", None, |ui| {
        ui.radio_value(&mut st.position, 0, "Como en el documento");
        ui.radio_value(&mut st.position, 1, "Ajustar al Lienzo");
        ui.radio_value(&mut st.position, 2, "Cambiar la posición:");
        ui.add_enabled_ui(st.position == 2, |ui| {
            crate::theme::segmented(ui, pal, &mut st.anchor, &[(0, "Centro"), (1, "Arriba a la izquierda")], 260.0);
        });
        ui.horizontal(|ui| {
            ui.label("Escala");
            ui.add_enabled(st.position != 1, egui::DragValue::new(&mut st.scale).range(5.0..=800.0).suffix(" %"));
        });
    });
    section(ui, pal, "Imposición", None, |ui| {
        crate::theme::combo("print-imp").width(260.0).selected_text(LAYOUTS[st.imposition as usize % LAYOUTS.len()]).show_ui(ui, |ui| {
            for (i, n) in LAYOUTS.iter().enumerate() {
                ui.selectable_value(&mut st.imposition, i as u8, *n);
            }
        });
        grid(ui, "print-imposition", |ui| {
            if matches!(st.imposition, 4 | 5) {
                ui.label("Columnas × filas");
                ui.horizontal(|ui| {
                    crate::theme::num_field!(ui, &mut st.cols, 1..=12, ui.add(egui::DragValue::new(&mut st.cols).range(1..=12)));
                    ui.label("×");
                    crate::theme::num_field!(ui, &mut st.rows, 1..=12, ui.add(egui::DragValue::new(&mut st.rows).range(1..=12)));
                });
                ui.end_row();
            }
            if st.imposition == 4 {
                ui.label("Orden");
                crate::theme::segmented(ui, pal, &mut st.order, &[(0, ORDERS[0]), (1, ORDERS[1]), (2, ORDERS[2])], 290.0);
                ui.end_row();
            }
            if (1..=5).contains(&st.imposition) {
                ui.label("Calles");
                ui.horizontal(|ui| {
                    crate::theme::num_field!(ui, &mut st.gap_x, 0.0..=50.0, ui.add(egui::DragValue::new(&mut st.gap_x).range(0.0..=50.0).speed(0.1).suffix(" mm")));
                    ui.label("↔");
                    crate::theme::num_field!(ui, &mut st.gap_y, 0.0..=50.0, ui.add(egui::DragValue::new(&mut st.gap_y).range(0.0..=50.0).speed(0.1).suffix(" mm")));
                    ui.label("↕");
                });
                ui.end_row();
            }
            if st.imposition == 3 {
                ui.label("Hojas por firma");
                ui.horizontal(|ui| {
                    crate::theme::num_field!(ui, &mut st.signature, 0..=32, ui.add(egui::DragValue::new(&mut st.signature).range(0..=32)));
                    ui.label(RichText::new(if st.signature == 0 { "(todas en una)" } else { "" }).size(11.0).color(pal.muted));
                });
                ui.end_row();
                ui.label("Deslizamiento");
                crate::theme::num_field!(ui, &mut st.creep, 0.0..=3.0, ui.add(egui::DragValue::new(&mut st.creep).range(0.0..=3.0).speed(0.01).max_decimals(2).suffix(" mm por hoja")));
                ui.end_row();
                ui.label("");
                ui.checkbox(&mut st.fold_marks, "Marcas de plegado");
                ui.end_row();
            }
        });
        let (c, r) = st.grid();
        let what = match st.imposition {
            3 => "Cada hoja lleva dos Lienzos, en el orden de un folleto grapado por el centro; las hojas interiores acercan sus Lienzos al lomo según el deslizamiento.".to_string(),
            4 if st.order == 2 => format!("{} Lienzos por hoja: corta la pila y coloca un montón sobre otro para que salgan en orden.", c * r),
            5 => format!("Cada Lienzo se repite {} veces en su hoja.", c * r),
            0 => "Un Lienzo por hoja.".to_string(),
            _ => format!("{} Lienzos por hoja.", c * r),
        };
        note(ui, pal, &what);
    });
    section(ui, pal, "Mosaico", Some(&mut st.tile), |ui| {
        ui.horizontal(|ui| {
            ui.label("Superposición");
            crate::theme::num_field!(ui, &mut st.overlap, 0.0..=100.0, ui.add(egui::DragValue::new(&mut st.overlap).range(0.0..=100.0).suffix(" mm")));
        });
        ui.checkbox(&mut st.tile_marks, "Marcas de mosaico");
    });
    section(ui, pal, "Sangrado", None, |ui| {
        ui.horizontal(|ui| {
            ui.label("Límite de sangrado");
            crate::theme::num_field!(ui, &mut st.bleed, 0.0..=30.0, ui.add(egui::DragValue::new(&mut st.bleed).range(0.0..=30.0).speed(0.1).suffix(" mm")));
        });
    });
}

pub(crate) fn marks(ui: &mut egui::Ui, pal: &Pal, st: &mut PrintState) {
    section(ui, pal, "Papel o película", None, |ui| {
        ui.checkbox(&mut st.invert, "Negativo");
        ui.checkbox(&mut st.mirror, "Emulsión abajo (imagen reflejada)");
    });
    section(ui, pal, "Marcas de corte", Some(&mut st.crop_marks), |ui| {
        grid(ui, "print-crop", |ui| {
            ui.label("Longitud");
            crate::theme::num_field!(ui, &mut st.crop_len, 1.0..=20.0, ui.add(egui::DragValue::new(&mut st.crop_len).range(1.0..=20.0).speed(0.1).suffix(" mm")));
            ui.end_row();
            ui.label("Separación del corte");
            crate::theme::num_field!(ui, &mut st.crop_off, 0.0..=20.0, ui.add(egui::DragValue::new(&mut st.crop_off).range(0.0..=20.0).speed(0.1).suffix(" mm")));
            ui.end_row();
            ui.label("Grosor");
            crate::theme::num_field!(ui, &mut st.crop_w, 0.05..=2.0, ui.add(egui::DragValue::new(&mut st.crop_w).range(0.05..=2.0).speed(0.01).max_decimals(2).suffix(" pt")));
            ui.end_row();
        });
    });
    section(ui, pal, "Registro y control", None, |ui| {
        ui.checkbox(&mut st.reg_marks, "Marcas de registro (en todas las planchas)");
        ui.checkbox(&mut st.color_bars, "Barras de calibración");
        ui.checkbox(&mut st.densitometer, "Escala de densitómetro");
    });
    section(ui, pal, "Información", None, |ui| {
        ui.checkbox(&mut st.file_info, "Nombre del archivo y Lienzo");
        ui.checkbox(&mut st.page_numbers, "Números de Lienzo");
        ui.checkbox(&mut st.plate_info, "Plancha, lineatura y ángulo");
    });
}

impl App {
    /// The Print window; true when it should close.
    pub fn print_window(&mut self, ctx: &egui::Context, st: &mut PrintState) -> bool {
        if st.big {
            return self.print_preview(ctx, st);
        }
        let pal = self.pal;
        let mut close = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        let mut go = false;
        let mut preview_app = false;
        let Some(tab_i) = (!self.docs.is_empty()).then_some(self.active) else { return true };
        st.sync_choices();
        let before = st.key();
        if before != st.drawn {
            st.rev += 1;
            st.drawn = before.clone();
        }
        let screen = ctx.content_rect();
        let width = (screen.width() - 64.0).clamp(600.0, 900.0);
        let left_w = (width - 370.0).clamp(330.0, 500.0);
        let preview_w = (width - left_w - 30.0).clamp(220.0, 340.0);
        let body_h = (screen.height() - 190.0).clamp(260.0, 480.0);
        let list = issues(&self.docs[tab_i], st);
        egui::Modal::new(egui::Id::new("presscraft-print")).frame(egui::Frame::popup(&ctx.global_style()).inner_margin(egui::Margin::same(18)).corner_radius(14)).show(ctx, |ui| {
            ui.set_width(width);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Imprimir").font(crate::theme::semibold(16.0)).color(pal.ink));
                ui.label(RichText::new(self.docs[tab_i].title()).color(pal.muted));
            });
            ui.add_space(6.0);
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(left_w);
                    let mut t = st.tab;
                    let problems = if list.is_empty() { "Problemas".to_string() } else { format!("Problemas ({})", list.len()) };
                    crate::theme::segmented(ui, &pal, &mut t, &[(0, "General"), (1, "Salida"), (2, "Imposición"), (3, "Marcas"), (4, problems.as_str())], left_w);
                    st.tab = t;
                    ui.add_space(4.0);
                    egui::ScrollArea::vertical().id_salt("print-options").max_height(body_h - 34.0).auto_shrink([false, true]).show(ui, |ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(8.0, 6.0);
                        match st.tab {
                            0 => general(ui, &pal, st),
                            1 => output(ui, &pal, st),
                            2 => imposition(ui, &pal, st),
                            3 => marks(ui, &pal, st),
                            _ => {
                                section(ui, &pal, "Problemas", None, |ui| {
                                    if list.is_empty() {
                                        ui.label(RichText::new("Ningún problema: todo está listo para imprimir.").color(pal.ok));
                                    }
                                    for i in &list {
                                        ui.label(RichText::new(format!("• {i}")).color(pal.warn));
                                    }
                                });
                            }
                        }
                    });
                });
                // A divider as tall as the options (a separator here would take the screen's
                // whole height and push the window off it).
                let (line, _) = ui.allocate_exact_size(Vec2::new(9.0, body_h), Sense::hover());
                ui.painter().line_segment([egui::pos2(line.center().x, line.top()), egui::pos2(line.center().x, line.bottom())], egui::Stroke::new(1.0, pal.line));
                // The preview of the sheets.
                ui.vertical(|ui| {
                    ui.set_width(preview_w);
                    let tab = &self.docs[tab_i];
                    let stale = st.preview.as_ref().map(|p| p.2 != st.rev || p.1 != st.sheet).unwrap_or(true);
                    let sheets_n;
                    if stale {
                        let sheets = compose(&self.fonts, tab, st, 40.0);
                        sheets_n = sheets.len();
                        st.sheet = st.sheet.min(sheets_n.saturating_sub(1));
                        if let Some((_, _, pm, name)) = sheets.get(st.sheet) {
                            let img = egui::ColorImage::from_rgba_premultiplied([pm.width() as usize, pm.height() as usize], pm.data());
                            let tex = ui.ctx().load_texture("print-preview", img, egui::TextureOptions::LINEAR);
                            st.preview = Some((tex, st.sheet, st.rev));
                            st.message = name.clone();
                        } else {
                            st.preview = None;
                            st.message = "No hay nada que imprimir.".into();
                        }
                        ui.data_mut(|d| d.insert_temp(egui::Id::new("print-sheets"), sheets_n));
                    } else {
                        sheets_n = ui.data(|d| d.get_temp::<usize>(egui::Id::new("print-sheets"))).unwrap_or(1);
                    }
                    let (area, _) = ui.allocate_exact_size(Vec2::new(preview_w, body_h - 40.0), Sense::hover());
                    ui.painter().rect_filled(area, 10.0, pal.pasteboard);
                    if let Some((tex, _, _)) = &st.preview {
                        let s = tex.size_vec2();
                        let k = ((area.width() - 24.0) / s.x).min((area.height() - 24.0) / s.y);
                        let r = egui::Rect::from_center_size(area.center(), s * k);
                        ui.painter().add(egui::epaint::Shadow { offset: [0, 2], blur: 10, spread: 0, color: Color32::from_black_alpha(80) }.as_shape(r, 0));
                        ui.painter().image(tex.id(), r, egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)), Color32::WHITE);
                    }
                    ui.horizontal(|ui| {
                        if nav_button(ui, &pal, Dir::Left, st.sheet > 0, "Hoja anterior") {
                            st.sheet -= 1;
                        }
                        ui.label(RichText::new(format!("Hoja {} de {}", st.sheet + 1, sheets_n.max(1))).size(12.0).color(pal.ink));
                        if nav_button(ui, &pal, Dir::Right, st.sheet + 1 < sheets_n, "Hoja siguiente") {
                            st.sheet += 1;
                        }
                    });
                    ui.label(RichText::new(&st.message).size(11.0).color(pal.muted));
                });
            });
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if ui.button("Ajuste avanzado").tip("Las hojas en grande en la ventana, con todas las opciones de impresión y preimpresión, y la imposición Lienzo a Lienzo (girar cada Lienzo y elegir qué Lienzo va en cada casilla)").clicked() {
                    preview_app = true;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if crate::dialogs_ui::primary(ui, &pal, "Imprimir") {
                        go = true;
                    }
                    if crate::dialogs_ui::secondary(ui, "Cancelar") {
                        close = true;
                    }
                });
            });
        });
        let after = st.key();
        if after != before {
            st.rev += 1;
            st.drawn = after;
        }
        if preview_app {
            // TraceDraw's way: the sheets large in PressCraft's own window, with every option.
            st.big = true;
            st.zoom = 0.0;
            st.pan = Vec2::ZERO;
            return false;
        }
        if go {
            let now = ctx.input(|i| i.time);
            return self.print_output(st, None, false, now);
        }
        close
    }

    /// Makes the sheets at the print resolution and sends them to the chosen printer, or saves
    /// them as a PDF when the destination is a file or `save_pdf` asks for it; `only` prints one
    /// sheet. True when it went out (the print windows then close).
    pub(crate) fn print_output(&mut self, st: &mut PrintState, only: Option<usize>, save_pdf: bool, now: f64) -> bool {
        let Some(tab) = self.docs.get(self.active) else { return true };
        let mut sheets = compose_upto(&self.fonts, tab, st, st.dpi, only);
        if let Some(i) = only {
            // Printed last first, the list is reversed: the sheet shown is counted from the end.
            let i = if st.reverse { sheets.len().saturating_sub(1).saturating_sub(i) } else { i };
            sheets = sheets.into_iter().nth(i).into_iter().collect();
        }
        let mut imgs = vec![];
        for (w, h, pm, _) in &sheets {
            if let Ok(j) = crate::export::jpeg(pm, 92) {
                imgs.push((*w, *h, pm.width(), pm.height(), j));
            }
        }
        if imgs.is_empty() {
            self.notify("No hay nada que imprimir.", now);
            return false;
        }
        let title = tab.title();
        let intent = crate::export::doc_intent(&tab.doc);
        let bytes = crate::export::pdf(&title, &imgs, None, crate::export::intent_ref(&intent));
        let to_file = save_pdf || st.printers.get(st.printer).map(|p| p == TO_FILE).unwrap_or(true);
        if to_file {
            if let Some(path) = crate::fileio::pick_save(&format!("{title} — impresión"), "pdf") {
                match std::fs::write(&path, &bytes) {
                    Ok(()) => self.notify(format!("Impresión guardada: {}", path.display()), now),
                    Err(e) => self.notify(format!("No se pudo guardar: {e}"), now),
                }
                return true;
            }
            return false;
        }
        let tmp = std::env::temp_dir().join(format!("PressCraft-impresion-{}.pdf", std::process::id()));
        if let Err(e) = std::fs::write(&tmp, &bytes) {
            self.notify(format!("No se pudo preparar la impresión: {e}"), now);
            return false;
        }
        // Into the chosen printer's queue, as the system does it (printsys.rs); its answer (the
        // job's number) is shown, and a refusal keeps the window open to try again.
        let printer = st.printers[st.printer].clone();
        let pages: Vec<(f64, f64, &tiny_skia::Pixmap)> = sheets.iter().map(|(w, h, pm, _)| (*w, *h, pm)).collect();
        match crate::printsys::print(&printer, &title, &pages, &tmp, st.copies, st.collate) {
            Ok(answer) => {
                let job = if answer.is_empty() { String::new() } else { format!(" ({answer})") };
                self.notify(format!("En la cola de {printer}{job}: {} hoja(s) × {} copia(s).", sheets.len(), st.copies), now);
                true
            }
            Err(e) => {
                self.notify(format!("No se pudo imprimir en {printer}: {e}"), now);
                st.message = format!("No se pudo imprimir: {e}");
                false
            }
        }
    }
}
