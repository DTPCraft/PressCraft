//! How the windows look and what their buttons do (second part).

use crate::app::{App, Persona};
use crate::dialogs::{adj_editor, filter_editor, Dialog};
use crate::dialogs_ui::{primary, secondary};
use crate::model::*;
use eframe::egui::{self, RichText, Vec2};
use crate::theme::Tip;

impl App {
    /// The other windows; true when the window should close.
    pub(crate) fn dialog_more(&mut self, ui: &mut egui::Ui, d: &mut Dialog, escape: bool) -> bool {
        let pal = self.pal;
        let now = ui.ctx().input(|i| i.time);
        let mut close = false;
        match d {
            Dialog::About => {
                close = escape;
                ui.vertical_centered(|ui| {
                    if let Some(t) = crate::icons::app_icon(ui.ctx(), 256) {
                        ui.add(egui::Image::new((t.id(), Vec2::splat(96.0))));
                    }
                    ui.label(RichText::new("PressCraft").font(crate::theme::semibold(22.0)));
                    ui.label(RichText::new(format!("Versión {}", env!("CARGO_PKG_VERSION"))).color(pal.muted));
                    ui.add_space(6.0);
                    ui.label("Draw, Form y Pixel en una sola app modular.");
                    ui.label(RichText::new("De la familia de FontCraft. Iconos de interfaz: Lucide (licencia ISC), la familia que usan las apps ArtCraft.").small().color(pal.muted));
                    ui.add_space(10.0);
                    if primary(ui, &pal, "Aceptar") {
                        close = true;
                    }
                });
            }
            Dialog::Settings => {
                close = escape;
                let s = &mut self.settings;
                egui::Grid::new("settings").num_columns(2).spacing([14.0, 8.0]).show(ui, |ui| {
                    ui.label("Apariencia");
                    let mut v = s.dark;
                    crate::theme::segmented(ui, &pal, &mut v, &[(None, "Sistema"), (Some(false), "Clara"), (Some(true), "Oscura")], 240.0);
                    s.dark = v;
                    ui.end_row();
                    ui.label("Cuadrícula");
                    crate::theme::num_field!(ui, &mut s.grid_size, 2.0..=500.0, ui.add(crate::units::Num::new(&mut s.grid_size).range(2.0..=500.0).suffix(" pt")));
                    ui.end_row();
                    ui.label("Lienzo");
                    ui.vertical(|ui| {
                        crate::theme::checkbox(ui, &mut s.rulers, "Mostrar reglas");
                        crate::theme::checkbox(ui, &mut s.guides, "Mostrar guías, márgenes y columnas");
                        crate::theme::checkbox(ui, &mut s.frame_edges, "Mostrar bordes de marco");
                        crate::theme::checkbox(ui, &mut s.snap, "Ajustar a guías y objetos");
                    });
                    ui.end_row();
                    ui.label("Historial");
                    crate::theme::num_field!(ui, &mut s.undo_levels, 10..=500, ui.add(crate::units::Num::new(&mut s.undo_levels).range(10..=500).suffix(" pasos")));
                    ui.end_row();
                    ui.label("Al abrir");
                    crate::theme::checkbox(ui, &mut s.show_start, "Mostrar la ventana de inicio");
                    ui.end_row();
                    ui.label("Ayuda");
                    crate::theme::checkbox(ui, &mut s.tooltips, "Mostrar información emergente sobre botones y herramientas");
                    ui.end_row();
                    ui.label("Modos");
                    ui.vertical(|ui| {
                        let shown = s.visible_modes();
                        for p in Persona::ALL {
                            let mut on = shown.contains(&p);
                            if crate::theme::checkbox(ui, &mut on, p.name()).tip(p.description()).changed() {
                                if on {
                                    s.modes.push(p);
                                } else if shown.len() > 1 {
                                    s.modes.retain(|x| *x != p);
                                }
                            }
                        }
                    });
                    ui.end_row();
                });
                if !self.settings.visible_modes().contains(&self.persona) {
                    let first = self.settings.visible_modes()[0];
                    self.set_persona(first);
                }
                ui.add_space(10.0);
                if primary(ui, &pal, "Listo") {
                    self.settings.save();
                    close = true;
                }
            }
            Dialog::Help => {
                close = escape;
                egui::ScrollArea::vertical().max_height(420.0).show(ui, |ui| {
                    for (h, t) in [
                        ("Modos", "Arriba, en la barra del título, eliges el modo, siempre en este orden: Draw (ilustración: pluma, formas, operaciones booleanas, rellenos y efectos), Form (publicaciones: Lienzos, marcos de texto, tablas, Lienzos maestros y estilos) y Pixel (fotografía: capas de píxeles, pinceles, selecciones, ajustes y filtros). Todos trabajan sobre el mismo documento. Los tres puntos a su izquierda abren Modos, donde muestras u ocultas cada uno y ves los que vienen: Trace, Graph y Chart. ⌃1, ⌃2 y ⌃3 cambian de modo."),
                        ("Ventana de inicio", "Al abrir PressCraft (y con Archivo › Nuevo) eliges el modo y, de cada tipo de documento, el formato: impresión, libros, revistas, pantalla, redes sociales, dispositivos, fotografía… A la derecha ajustas tamaño, orientación, resolución, color, Lienzos, márgenes y columnas. También abre los documentos recientes y las muestras."),
                        ("Herramientas y opciones", "A la izquierda está la barra Herramientas, con los iconos de las herramientas por secciones (selección; marcos, texto y tablas; formas y líneas; relleno y contorno; efectos; Lienzo; vista) y, debajo, las opciones de la que usas y de lo que tienes elegido. Un icono con un triángulo en la esquina tiene más herramientas: mantenlo pulsado o haz clic derecho. A la derecha están las Capas (y los Lienzos en Form). Los iconos del pie de Herramientas abren más paneles al pasar el puntero; el alfiler los deja fijos."),
                        ("Vistas", "En la barra de arriba, los botones de vista: Vector dibuja a la resolución de la pantalla y Píxeles muestra los píxeles que tendrá la imagen exportada (⌥⌘Y; con ⌥⇧⌘Y, el doble para pantallas Retina). Ver › Modo de vista › Contorno (⌘Y) muestra solo los trazados."),
                        ("Barras laterales", "Los botones de los extremos de la barra de arriba muestran u ocultan Capas y Herramientas; la tecla Tab oculta las dos para dejar todo el Lienzo."),
                        ("Texto", "Con Marco de texto arrastra un marco y escribe. Para encadenar marcos, selecciona uno y haz clic en su puerto de salida (abajo a la derecha); luego haz clic en otro marco o en un espacio vacío. Un + rojo indica texto que no cabe."),
                        ("Imágenes", "Archivo › Colocar… pone una imagen o un SVG; si hay un marco seleccionado, lo llena. Objeto › Encaje ajusta la imagen al marco."),
                        ("Guardar y exportar", "PressCraft guarda en PDF: cualquier visor muestra sus Lienzos y el mismo archivo lleva dentro el documento editable, así que al abrirlo en PressCraft sigues trabajando con capas, textos y estilos. Si otra app vuelve a guardar ese PDF, puede quitarle esos datos: anota sobre una copia. Exporta además a PDF, PNG, JPEG y SVG, y Archivo › Empaquetar reúne el documento, sus imágenes y la lista de fuentes en una carpeta."),
                    ] {
                        ui.label(RichText::new(h).font(crate::theme::semibold(13.5)));
                        ui.label(crate::keys::os(t));
                        ui.add_space(8.0);
                    }
                });
                if primary(ui, &pal, "Cerrar") {
                    close = true;
                }
            }
            Dialog::Shortcuts => {
                close = escape;
                let model = self.menu_model();
                egui::ScrollArea::vertical().max_height(440.0).show(ui, |ui| {
                    ui.label(RichText::new("Herramientas").font(crate::theme::semibold(13.5)));
                    for p in Persona::ALL {
                        let names: Vec<String> = crate::tools::tools_for(p).into_iter().map(|t| format!("{} ({})", crate::tools::info(t).name, crate::tools::info(t).key)).collect();
                        ui.label(RichText::new(format!("{}: {}", p.name(), names.join(" · "))).small());
                    }
                    ui.add_space(8.0);
                    fn rec(ui: &mut egui::Ui, items: &[crate::menus::MItem]) {
                        for it in items {
                            match it {
                                crate::menus::MItem::Act { label, key: Some(k), .. } => {
                                    ui.horizontal(|ui| {
                                        ui.add_sized(Vec2::new(300.0, 16.0), egui::Label::new(label.as_str()).truncate());
                                        ui.label(RichText::new(crate::menus::pretty_key(k)).monospace());
                                    });
                                }
                                crate::menus::MItem::Sub { items, .. } => rec(ui, items),
                                _ => {}
                            }
                        }
                    }
                    for (title, items) in &model {
                        ui.label(RichText::new(title).font(crate::theme::semibold(13.5)));
                        rec(ui, items);
                        ui.add_space(6.0);
                    }
                });
                if primary(ui, &pal, "Cerrar") {
                    close = true;
                }
            }
            Dialog::ConfirmClose(i) => {
                close = escape;
                let i = *i;
                let name = self.docs.get(i).map(|t| t.title()).unwrap_or_default();
                ui.label(RichText::new(format!("¿Quieres guardar los cambios de «{name}»?")).font(crate::theme::semibold(14.0)));
                ui.label(RichText::new("Si no los guardas, se perderán.").color(pal.muted));
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    if secondary(ui, "No guardar") {
                        if i < self.docs.len() {
                            self.docs.remove(i);
                            self.active = self.active.min(self.docs.len().saturating_sub(1));
                        }
                        close = true;
                    }
                    if secondary(ui, "Cancelar") {
                        close = true;
                    }
                    if primary(ui, &pal, "Guardar") {
                        self.active = i;
                        self.save(false, now);
                        if !self.docs.get(i).map(|t| t.dirty).unwrap_or(true) {
                            self.docs.remove(i);
                            self.active = self.active.min(self.docs.len().saturating_sub(1));
                        }
                        close = true;
                    }
                });
            }
            Dialog::ConfirmCloseAll | Dialog::ConfirmQuit => {
                close = escape;
                let quit = matches!(d, Dialog::ConfirmQuit);
                ui.label(RichText::new("Hay documentos con cambios sin guardar.").font(crate::theme::semibold(14.0)));
                ui.label(RichText::new(if quit { "Si sales ahora, se perderán." } else { "Si los cierras ahora, se perderán." }).color(pal.muted));
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    if secondary(ui, "Cancelar") {
                        close = true;
                    }
                    if primary(ui, &pal, if quit { "Salir sin guardar" } else { "Cerrar sin guardar" }) {
                        if quit {
                            self.quit_requested = true;
                        } else {
                            self.docs.clear();
                            self.active = 0;
                        }
                        close = true;
                    }
                });
            }
            Dialog::StepRepeat { count, dx, dy } => {
                close = escape;
                egui::Grid::new("steprep").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                    ui.label("Copias");
                    crate::theme::num_field!(ui, count, 1..=500, ui.add(crate::units::Num::new(count).range(1..=500)));
                    ui.end_row();
                    ui.label("Desplazamiento horizontal");
                    crate::theme::num_field!(ui, dx, ui.add(crate::units::Num::new(dx).speed(0.5).suffix(" pt")));
                    ui.end_row();
                    ui.label("Desplazamiento vertical");
                    crate::theme::num_field!(ui, dy, ui.add(crate::units::Num::new(dy).speed(0.5).suffix(" pt")));
                    ui.end_row();
                });
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    if secondary(ui, "Cancelar") {
                        close = true;
                    }
                    if primary(ui, &pal, "Duplicar") {
                        let (c, x, y) = (*count, *dx, *dy);
                        self.duplicate(x, y, c);
                        close = true;
                    }
                });
            }
            Dialog::FindReplace { find, replace, case, grep, found } => {
                close = escape;
                let bad = *grep && !find.is_empty() && crate::compose::grep_regex(find).is_none();
                egui::Grid::new("findrep").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                    ui.label("Buscar");
                    ui.add(egui::TextEdit::singleline(find).desired_width(300.0).text_color_opt(bad.then_some(pal.warn))).tip(if *grep { "Un patrón: \\d+ cifras, \\s espacios, [A-Z]+ mayúsculas, (…) grupos" } else { "El texto tal cual" });
                    ui.end_row();
                    ui.label("Cambiar por");
                    ui.add(egui::TextEdit::singleline(replace).desired_width(300.0)).tip(if *grep { "$1, $2… lo que halló cada grupo" } else { "El texto nuevo" });
                    ui.end_row();
                    ui.label("");
                    ui.horizontal(|ui| {
                        crate::theme::checkbox(ui, case, "Distinguir mayúsculas y minúsculas");
                        crate::theme::checkbox(ui, grep, "GREP").tip("Buscar con patrones, como InDesign");
                    });
                    ui.end_row();
                });
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    if secondary(ui, "Cerrar") {
                        close = true;
                    }
                    if secondary(ui, "Buscar siguiente") && !find.is_empty() && !bad {
                        *found = if *grep { self.find_next_grep(find, *case, *found) } else { self.find_next(find, *case, *found) };
                        if found.is_none() {
                            self.notify("No se encontró el texto.", now);
                        }
                    }
                    if primary(ui, &pal, "Cambiar todo") && !find.is_empty() && !bad {
                        let n = if *grep { self.replace_all_grep(find, replace, *case) } else { self.replace_all(find, replace, *case) };
                        self.notify(format!("{n} cambio{}.", if n == 1 { "" } else { "s" }), now);
                    }
                });
            }
            Dialog::InsertPages { count } => {
                close = escape;
                ui.horizontal(|ui| {
                    ui.label("Lienzos");
                    crate::theme::num_field!(ui, count, 1..=500, ui.add(crate::units::Num::new(count).range(1..=500)));
                    ui.label("después de la actual");
                });
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    if secondary(ui, "Cancelar") {
                        close = true;
                    }
                    if primary(ui, &pal, "Insertar") {
                        let c = *count;
                        self.add_pages(c);
                        close = true;
                    }
                });
            }
            Dialog::GoToPage { page } => {
                close = escape;
                let n = self.tab().map(|t| t.pages().len()).unwrap_or(1);
                ui.horizontal(|ui| {
                    ui.label("Lienzo");
                    crate::theme::num_field!(ui, page, 1..=n, ui.add(crate::units::Num::new(page).range(1..=n)));
                    ui.label(format!("de {n}"));
                });
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    if secondary(ui, "Cancelar") {
                        close = true;
                    }
                    if primary(ui, &pal, "Ir") {
                        let p = *page;
                        if let Some(t) = self.tab_mut() {
                            t.page = (p.max(1) - 1).min(n - 1);
                            t.need_fit = true;
                        }
                        close = true;
                    }
                });
            }
            Dialog::Numbering { start } => {
                close = escape;
                ui.horizontal(|ui| {
                    ui.label("Empezar en");
                    crate::theme::num_field!(ui, start, 1..=9999, ui.add(crate::units::Num::new(start).range(1..=9999)));
                });
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    if secondary(ui, "Cancelar") {
                        close = true;
                    }
                    if primary(ui, &pal, "Aplicar") {
                        let s = *start;
                        self.edit("Numeración", |t| t.doc.start_number = s);
                        close = true;
                    }
                });
            }
            Dialog::TextFrame { columns, gutter, inset, valign, opts } => {
                close = escape;
                // InDesign's Text Frame Options: columns and their rule, the insets (all round or
                // per side), where the first baseline sits, vertical alignment and justification,
                // and a frame that grows with its text.
                egui::Grid::new("tframe").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                    ui.label("Columnas");
                    crate::theme::num_field!(ui, columns, 1..=12, ui.add(crate::units::Num::new(columns).range(1..=12)));
                    ui.end_row();
                    ui.label("Medianil");
                    crate::theme::num_field!(ui, gutter, 0.0..=200.0, ui.add(crate::units::Num::new(gutter).range(0.0..=200.0).suffix(" pt")));
                    ui.end_row();
                    ui.label("Filete entre columnas");
                    ui.horizontal(|ui| {
                        let mut on = opts.col_rule.is_some();
                        if crate::theme::checkbox(ui, &mut on, "").changed() {
                            opts.col_rule = on.then_some((0.5, Rgba::BLACK));
                        }
                        if let Some((w, c)) = &mut opts.col_rule {
                            crate::theme::num_field!(ui, w, 0.1..=20.0, ui.add(crate::units::Num::new(w).range(0.1..=20.0).speed(0.1).suffix(" pt")));
                            crate::colorui::edit(ui, c);
                        }
                    });
                    ui.end_row();
                    ui.label("Margen interior");
                    ui.horizontal(|ui| {
                        let mut per_side = opts.insets.is_some();
                        if !per_side {
                            crate::theme::num_field!(ui, inset, 0.0..=200.0, ui.add(crate::units::Num::new(inset).range(0.0..=200.0).suffix(" pt")));
                        }
                        if crate::theme::checkbox(ui, &mut per_side, "por lado").changed() {
                            opts.insets = per_side.then_some([*inset; 4]);
                        }
                    });
                    ui.end_row();
                    if let Some(ins) = &mut opts.insets {
                        for (i, name) in ["Arriba", "Derecha", "Abajo", "Izquierda"].iter().enumerate() {
                            ui.label(*name);
                            crate::theme::num_field!(ui, &mut ins[i], 0.0..=200.0, ui.add(crate::units::Num::new(&mut ins[i]).range(0.0..=200.0).suffix(" pt")));
                            ui.end_row();
                        }
                    }
                    ui.label("Primera línea base");
                    let names = [(FirstBaseline::Ascent, "Ascendente"), (FirstBaseline::CapHeight, "Altura de mayúsculas"), (FirstBaseline::XHeight, "Altura de la x"), (FirstBaseline::Leading, "Interlineado"), (FirstBaseline::Fixed(12.0), "Fija")];
                    let shown = names.iter().find(|(f, _)| std::mem::discriminant(f) == std::mem::discriminant(&opts.first_baseline)).map(|(_, n)| *n).unwrap_or("Ascendente");
                    ui.horizontal(|ui| {
                        crate::theme::combo("first-baseline").width(150.0).selected_text(shown).show_ui(ui, |ui| {
                            for (f, n) in names {
                                if ui.selectable_label(std::mem::discriminant(&f) == std::mem::discriminant(&opts.first_baseline), n).clicked() {
                                    opts.first_baseline = f;
                                }
                            }
                        });
                        if let FirstBaseline::Fixed(v) = &mut opts.first_baseline {
                            crate::theme::num_field!(ui, v, 0.0..=500.0, ui.add(crate::units::Num::new(v).range(0.0..=500.0).suffix(" pt")));
                        }
                    });
                    ui.end_row();
                    ui.label("Alineación vertical");
                    crate::theme::segmented(ui, &pal, valign, &[(VAlign::Top, "Arriba"), (VAlign::Center, "Centro"), (VAlign::Bottom, "Abajo"), (VAlign::Justify, "Justificar")], 280.0);
                    ui.end_row();
                    ui.label("");
                    crate::theme::checkbox(ui, &mut opts.autosize, "El marco crece con su texto (ajuste automático de altura)");
                    ui.end_row();
                });
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    if secondary(ui, "Cancelar") {
                        close = true;
                    }
                    if primary(ui, &pal, "Aplicar") {
                        let (c, g, i, v, o) = (*columns, *gutter, *inset, *valign, opts.clone());
                        let ids = self.tab().map(|t| t.sel.clone()).unwrap_or_default();
                        self.edit("Opciones de marco de texto", |t| {
                            for id in ids {
                                if let Some(Node { kind: Kind::Text(td), .. }) = t.doc.get_mut(id) {
                                    td.columns = c;
                                    td.gutter = g;
                                    td.inset = i;
                                    td.valign = v;
                                    td.opts = o.clone();
                                }
                            }
                        });
                        close = true;
                    }
                });
            }
            Dialog::Transform { dx, dy, scale, angle } => {
                close = escape;
                egui::Grid::new("transform").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                    ui.label("Mover horizontal");
                    crate::theme::num_field!(ui, dx, ui.add(crate::units::Num::new(dx).speed(0.5).suffix(" pt")));
                    ui.end_row();
                    ui.label("Mover vertical");
                    crate::theme::num_field!(ui, dy, ui.add(crate::units::Num::new(dy).speed(0.5).suffix(" pt")));
                    ui.end_row();
                    ui.label("Escala");
                    crate::theme::num_field!(ui, scale, 1.0..=5000.0, ui.add(crate::units::Num::new(scale).range(1.0..=5000.0).suffix(" %")));
                    ui.end_row();
                    ui.label("Rotar");
                    crate::theme::num_field!(ui, angle, -360.0..=360.0, ui.add(crate::units::Num::new(angle).range(-360.0..=360.0).suffix("°")));
                    ui.end_row();
                });
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    if secondary(ui, "Cancelar") {
                        close = true;
                    }
                    if primary(ui, &pal, "Aplicar") {
                        let (x, y, s, a) = (*dx, *dy, *scale / 100.0, angle.to_radians());
                        self.transform_selection("Transformar", &move |c| kurbo::Affine::translate((x, y)) * kurbo::Affine::translate(c.to_vec2()) * kurbo::Affine::rotate(a) * kurbo::Affine::scale(s) * kurbo::Affine::translate(-c.to_vec2()));
                        close = true;
                    }
                });
            }
            Dialog::SelModify { kind, amount } => {
                close = escape;
                ui.horizontal(|ui| {
                    ui.label(if *kind == 0 { "Radio" } else { "Píxeles" });
                    crate::theme::num_field!(ui, amount, 0.5..=200.0, ui.add(crate::units::Num::new(amount).range(0.5..=200.0).suffix(" px")));
                });
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    if secondary(ui, "Cancelar") {
                        close = true;
                    }
                    if primary(ui, &pal, "Aplicar") {
                        let (k, a) = (*kind, *amount);
                        if let Some(t) = self.tab_mut() {
                            let doc_px = (t.doc.dpi / 72.0) as f32;
                            if let Some(s) = &mut t.psel {
                                let ratio = s.scale as f32 / doc_px.max(1e-3);
                                match k {
                                    0 => s.feather(a * ratio),
                                    1 => s.grow((a * ratio).round().max(1.0) as i32),
                                    _ => s.grow(-((a * ratio).round().max(1.0) as i32)),
                                }
                            }
                        }
                        close = true;
                    }
                });
            }
            Dialog::Adjust { layer, adj, orig } => {
                if adj_editor(ui, adj) {
                    let (id, a, o) = (*layer, adj.clone(), orig.clone());
                    self.preview_pixels(id, &o, &move |pm| crate::filters::apply_adj(pm, &a, 1.0, None));
                }
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    if secondary(ui, "Cancelar") || escape {
                        let (id, o) = (*layer, orig.clone());
                        self.restore_pixels(id, o);
                        close = true;
                    }
                    if primary(ui, &pal, "Aplicar") {
                        let (id, a, o) = (*layer, adj.clone(), orig.clone());
                        self.restore_pixels(id, o);
                        self.pixel_op(a.name(), now, &move |pm| crate::filters::apply_adj(pm, &a, 1.0, None));
                        close = true;
                    }
                });
            }
            Dialog::Filter { layer, filter, orig, preview } => {
                let mut changed = filter_editor(ui, filter);
                changed |= crate::theme::checkbox(ui, preview, "Previsualizar").changed();
                if changed {
                    let (id, f, o, fg, bg) = (*layer, *filter, orig.clone(), self.fg, self.bg);
                    if *preview {
                        self.preview_pixels(id, &o, &move |pm| crate::filters::apply_filter(pm, f, fg, bg, None));
                    } else {
                        self.restore_pixels(id, o);
                    }
                }
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    if secondary(ui, "Cancelar") || escape {
                        let (id, o) = (*layer, orig.clone());
                        self.restore_pixels(id, o);
                        close = true;
                    }
                    if primary(ui, &pal, "Aplicar") {
                        let (id, f, o, fg, bg) = (*layer, *filter, orig.clone(), self.fg, self.bg);
                        self.restore_pixels(id, o);
                        self.last_filter = Some(f);
                        self.pixel_op(f.name(), now, &move |pm| crate::filters::apply_filter(pm, f, fg, bg, None));
                        close = true;
                    }
                });
            }
            _ => {}
        }
        close
    }

    /// Shows a pixel operation on a layer without an undo step (previews).
    fn preview_pixels(&mut self, id: u64, orig: &Raster, f: &dyn Fn(&mut tiny_skia::Pixmap)) {
        let Some(t) = self.tab_mut() else { return };
        if let Some(Node { kind: Kind::Pixel(p), .. }) = t.doc.get_mut(id) {
            let mut pm = (*orig.0).clone();
            f(&mut pm);
            p.raster = Raster(std::sync::Arc::new(pm));
            t.touch();
        }
    }

    fn restore_pixels(&mut self, id: u64, orig: Raster) {
        let Some(t) = self.tab_mut() else { return };
        if let Some(Node { kind: Kind::Pixel(p), .. }) = t.doc.get_mut(id) {
            p.raster = orig;
            t.touch();
        }
    }

    fn find_next(&mut self, find: &str, case: bool, from: Option<(u64, usize, usize)>) -> Option<(u64, usize, usize)> {
        let tab = self.tab()?;
        let norm = |s: &str| if case { s.to_string() } else { s.to_lowercase() };
        let needle = norm(find);
        let mut seen_from = from.is_none();
        let mut hit = None;
        'outer: for s in &tab.doc.stories {
            for (pi, p) in s.paras.iter().enumerate() {
                let hay = norm(&p.text);
                let mut start = 0usize;
                while start <= hay.len() {
                    let Some(b) = hay[start..].find(&needle) else { break };
                    let byte = start + b;
                    let ci = hay[..byte].chars().count();
                    let here = (s.id, pi, ci);
                    if seen_from {
                        hit = Some(here);
                        break 'outer;
                    }
                    if Some(here) == from {
                        seen_from = true;
                    }
                    start = byte + needle.len().max(1);
                }
            }
        }
        let (sid, pi, ci) = hit?;
        let frame = tab.doc.story(sid)?.frames.first().copied()?;
        let len = find.chars().count();
        let t = self.tab_mut()?;
        t.text = Some(crate::app::TextEdit { node: frame, story: sid, caret: (pi, ci + len), anchor: (pi, ci) });
        t.sel = vec![frame];
        if let Some(p) = t.page_of(frame) {
            t.page = p;
        }
        Some((sid, pi, ci))
    }

    /// The pattern as asked: without telling capitals apart unless `case`.
    fn grep_for(find: &str, case: bool) -> Option<regex::Regex> {
        crate::compose::grep_regex(&if case { find.to_string() } else { format!("(?i){find}") })
    }

    fn find_next_grep(&mut self, find: &str, case: bool, from: Option<(u64, usize, usize)>) -> Option<(u64, usize, usize)> {
        let re = App::grep_for(find, case)?;
        let tab = self.tab()?;
        let mut seen_from = from.is_none();
        let mut hit = None;
        'outer: for s in &tab.doc.stories {
            for (pi, p) in s.paras.iter().enumerate() {
                for m in re.find_iter(&p.text) {
                    if m.as_str().is_empty() {
                        continue;
                    }
                    let ci = p.text[..m.start()].chars().count();
                    let here = (s.id, pi, ci);
                    if seen_from {
                        hit = Some((here, m.as_str().chars().count()));
                        break 'outer;
                    }
                    if Some(here) == from {
                        seen_from = true;
                    }
                }
            }
        }
        let ((sid, pi, ci), len) = hit?;
        let frame = self.tab()?.doc.story(sid)?.frames.first().copied()?;
        let t = self.tab_mut()?;
        t.text = Some(crate::app::TextEdit { node: frame, story: sid, caret: (pi, ci + len), anchor: (pi, ci) });
        t.sel = vec![frame];
        if let Some(p) = t.page_of(frame) {
            t.page = p;
        }
        Some((sid, pi, ci))
    }

    /// Every match of the pattern changed ($1… are its groups), each keeping its text's format.
    fn replace_all_grep(&mut self, find: &str, replace: &str, case: bool) -> usize {
        let Some(re) = App::grep_for(find, case) else { return 0 };
        let replace = replace.to_string();
        let mut total = 0usize;
        self.edit("Cambiar todo (GREP)", |t| {
            for s in &mut t.doc.stories {
                for p in &mut s.paras {
                    let text = p.text.clone();
                    let mut edits: Vec<(usize, usize, String)> = vec![];
                    for caps in re.captures_iter(&text) {
                        let Some(m) = caps.get(0) else { continue };
                        if m.as_str().is_empty() {
                            continue;
                        }
                        let mut out = String::new();
                        caps.expand(&replace, &mut out);
                        let ci = text[..m.start()].chars().count();
                        edits.push((ci, m.as_str().chars().count(), out));
                    }
                    for (ci, n, out) in edits.into_iter().rev() {
                        let f = p.fmt_at(ci).clone();
                        p.delete(ci, ci + n);
                        p.insert(ci, &out, f);
                        total += 1;
                    }
                }
            }
        });
        total
    }

    fn replace_all(&mut self, find: &str, replace: &str, case: bool) -> usize {
        let (find, replace) = (find.to_string(), replace.to_string());
        let mut total = 0usize;
        let loops = replace.to_lowercase().contains(&find.to_lowercase());
        self.edit("Cambiar todo", |t| {
            for s in &mut t.doc.stories {
                for p in &mut s.paras {
                    let mut from = 0usize;
                    loop {
                        let hay: String = if case { p.text.clone() } else { p.text.to_lowercase() };
                        let needle = if case { find.clone() } else { find.to_lowercase() };
                        let tail_start = hay.char_indices().nth(from).map(|(b, _)| b).unwrap_or(hay.len());
                        let Some(b) = hay[tail_start..].find(&needle) else { break };
                        let ci = hay[..tail_start + b].chars().count();
                        let n = find.chars().count();
                        let f = p.fmt_at(ci).clone();
                        p.delete(ci, ci + n);
                        p.insert(ci, &replace, f);
                        from = ci + replace.chars().count();
                        total += 1;
                        if total > 100_000 || (loops && replace.is_empty()) {
                            break;
                        }
                    }
                }
            }
        });
        total
    }
}
