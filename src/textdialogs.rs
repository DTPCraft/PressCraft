//! The text windows (InDesign's and Affinity's): a paragraph style's options (all of the
//! Character and Paragraph panels', with its name, the style it's based on and the next one), a
//! character style's options (each attribute set or left as the text has it), a note's text, the
//! notes' options, the baseline grid, a table of contents, and finding and replacing fonts.

use crate::app::App;
use crate::dialogs_ui::{primary, secondary};
use crate::model::*;
use crate::theme::Tip;
use eframe::egui::{self, RichText, Vec2};

pub enum TextDialog {
    /// `orig`: the style's name before editing (empty: a new style).
    ParaStyle { orig: String, st: Box<ParaStyle>, part: u8 },
    CharStyle { orig: String, st: Box<CharStyle> },
    EditNote { story: u64, id: u32, text: String, end: bool },
    Notes(Box<NoteOpts>),
    Grid(BaselineGrid),
    /// The styles offered (name, level, chosen) and what's made from them.
    Toc { spec: TocSpec, styles: Vec<(String, u32, bool)>, replace: bool },
    FindFont { pick: Option<usize>, family: String, style: String },
    /// A hyperlink's address for the chosen text.
    Link(String),
    Import(Box<crate::textimport::ImportState>),
    /// An index mark for the alphabetical index: its entry and keys.
    IndexMark { entry: String, key1: String, key2: String, main: bool },
    /// Line numbers in the margin (Revisión ▸ Numeración de renglones).
    LineNumbers(Box<LineNumbering>),
    /// Numbered headings by level (Revisión ▸ Numeración de párrafos, LibreOffice's heading
    /// numbering): each level's paragraph style, its numbers, what follows them, whether the
    /// levels above go first, and where it starts.
    HeadingNumbers(Vec<HeadLevel>),
    /// Words and characters of the selection and of the text (Revisión ▸ Contador de palabras).
    WordCount,
}

/// One level of numbered headings.
#[derive(Clone, Debug, PartialEq)]
pub struct HeadLevel {
    pub style: String,
    /// None: no number.
    pub num: Option<NumStyle>,
    pub sep: String,
    pub chain: bool,
    pub start: u32,
}

impl TextDialog {
    pub fn title(&self) -> String {
        match self {
            TextDialog::ParaStyle { orig, .. } => if orig.is_empty() { "Nuevo estilo de párrafo".into() } else { format!("Opciones de estilo de párrafo: {orig}") },
            TextDialog::CharStyle { orig, .. } => if orig.is_empty() { "Nuevo estilo de carácter".into() } else { format!("Opciones de estilo de carácter: {orig}") },
            TextDialog::EditNote { end, .. } => if *end { "Nota al final".into() } else { "Nota al pie".into() },
            TextDialog::Notes(_) => "Opciones de notas al pie y al final".into(),
            TextDialog::Grid(_) => "Cuadrícula base".into(),
            TextDialog::Toc { .. } => "Índices y tablas".into(),
            TextDialog::IndexMark { .. } => "Insertar entrada de índice".into(),
            TextDialog::LineNumbers(_) => "Numeración de renglones".into(),
            TextDialog::HeadingNumbers(_) => "Numeración de párrafos".into(),
            TextDialog::WordCount => "Contador de palabras".into(),
            TextDialog::FindFont { .. } => "Buscar fuente".into(),
            TextDialog::Link(_) => "Hipervínculo".into(),
            TextDialog::Import(st) => format!("Importar «{}»", st.name),
        }
    }
}

/// A row of a window: its name, then its field.
fn row(ui: &mut egui::Ui, label: &str, add: impl FnOnce(&mut egui::Ui)) {
    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(Vec2::new(120.0, 20.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
            ui.label(RichText::new(label).size(12.5));
        });
        add(ui);
    });
}

fn num(ui: &mut egui::Ui, v: &mut f64, range: std::ops::RangeInclusive<f64>, suffix: &str) -> egui::Response {
    crate::theme::num_field!(ui, v, range, ui.add(crate::units::Num::new(v).range(range.clone()).speed(0.2).max_decimals(2).suffix(suffix)))
}

const NUMBERS: [(NumStyle, &str); 5] = [(NumStyle::Arabic, "1, 2, 3"), (NumStyle::LowerAlpha, "a, b, c"), (NumStyle::UpperAlpha, "A, B, C"), (NumStyle::LowerRoman, "i, ii, iii"), (NumStyle::UpperRoman, "I, II, III")];

fn numbers_combo(ui: &mut egui::Ui, id: &str, v: &mut NumStyle) {
    let shown = NUMBERS.iter().find(|(s, _)| s == v).map(|(_, n)| *n).unwrap_or("1, 2, 3");
    crate::theme::combo(id).width(110.0).selected_text(shown).show_ui(ui, |ui| {
        for (s, n) in NUMBERS {
            ui.selectable_value(v, s, n);
        }
    });
}

/// An attribute a character style may set: its tick, then its field while set.
fn opt_row<T: Clone>(ui: &mut egui::Ui, label: &str, v: &mut Option<T>, default: T, field: impl FnOnce(&mut egui::Ui, &mut T)) {
    ui.horizontal(|ui| {
        let mut on = v.is_some();
        ui.allocate_ui_with_layout(Vec2::new(130.0, 20.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
            if crate::theme::checkbox(ui, &mut on, RichText::new(label).size(12.5)).tip("Sin marcar: el texto lo conserva como lo tenga").changed() {
                *v = on.then(|| default.clone());
            }
        });
        match v {
            Some(x) => field(ui, x),
            None => {
                ui.label(RichText::new("—").weak());
            }
        }
    });
}

impl App {
    /// The window of a paragraph style: the one named, the one at the caret, or a new one from the
    /// text's format.
    pub fn open_para_style_editor(&mut self, name: Option<String>, new: bool) {
        let Some(tab) = self.tab() else { return };
        let cur = self.current_para().map(|p| p.1);
        let name = name.or(cur).unwrap_or_else(|| "[Párrafo básico]".into());
        let st = if new {
            let cf = self.current_char_fmt();
            let pf = self.current_para().map(|p| p.0).unwrap_or_default();
            let taken: Vec<String> = tab.doc.para_styles.iter().map(|s| s.name.clone()).collect();
            ParaStyle { name: crate::textstyles::free_name("Estilo de párrafo", &taken), based_on: Some(name.clone()), next: None, char: CharFmt { char_style: None, ..cf }, para: pf }
        } else {
            match tab.doc.para_style(&name) {
                Some(s) => s.clone(),
                None => return,
            }
        };
        let orig = if new { String::new() } else { st.name.clone() };
        self.dialog = Some(crate::dialogs::Dialog::Text(Box::new(TextDialog::ParaStyle { orig, st: Box::new(st), part: 0 })));
    }

    pub fn open_char_style_editor(&mut self, name: Option<String>, new: bool) {
        let Some(tab) = self.tab() else { return };
        let cf = self.current_char_fmt();
        let name = name.or(cf.char_style.clone());
        let st = match name.as_deref().and_then(|n| tab.doc.char_styles.iter().find(|c| c.name == n)) {
            Some(c) if !new => c.clone(),
            _ => {
                let taken: Vec<String> = tab.doc.char_styles.iter().map(|s| s.name.clone()).collect();
                CharStyle { name: crate::textstyles::free_name("Estilo de carácter", &taken), ..Default::default() }
            }
        };
        let orig = if new || name.is_none() { String::new() } else { st.name.clone() };
        self.dialog = Some(crate::dialogs::Dialog::Text(Box::new(TextDialog::CharStyle { orig, st: Box::new(st) })));
    }

    /// The text windows; true when the window should close.
    pub(crate) fn text_dialog(&mut self, ui: &mut egui::Ui, d: &mut TextDialog, escape: bool) -> bool {
        let pal = self.pal;
        let now = ui.ctx().input(|i| i.time);
        let mut close = escape;
        match d {
            TextDialog::ParaStyle { orig, st, part } => {
                ui.set_width(470.0);
                let others: Vec<String> = self.tab().map(|t| t.doc.para_styles.iter().map(|s| s.name.clone()).filter(|n| n != orig).collect()).unwrap_or_default();
                row(ui, "Nombre", |ui| {
                    ui.add(egui::TextEdit::singleline(&mut st.name).desired_width(240.0));
                });
                row(ui, "Basado en", |ui| {
                    let shown = st.based_on.clone().unwrap_or_else(|| "[Sin estilo]".into());
                    crate::theme::combo("ps-based").width(240.0).selected_text(shown).show_ui(ui, |ui| {
                        ui.selectable_value(&mut st.based_on, None, "[Sin estilo]");
                        for n in &others {
                            ui.selectable_value(&mut st.based_on, Some(n.clone()), n);
                        }
                    });
                });
                row(ui, "Estilo siguiente", |ui| {
                    let shown = st.next.clone().unwrap_or_else(|| "[El mismo estilo]".into());
                    crate::theme::combo("ps-next").width(240.0).selected_text(shown).show_ui(ui, |ui| {
                        ui.selectable_value(&mut st.next, None, "[El mismo estilo]");
                        for n in &others {
                            ui.selectable_value(&mut st.next, Some(n.clone()), n);
                        }
                    });
                });
                ui.add_space(6.0);
                crate::theme::segmented(ui, &pal, part, &[(0u8, "Carácter"), (1u8, "Párrafo")], 470.0);
                ui.add_space(4.0);
                egui::ScrollArea::vertical().max_height(380.0).auto_shrink([false, true]).show(ui, |ui| {
                    ui.set_width(450.0);
                    self.no_font_preview = true;
                    if *part == 0 {
                        if let Some((f, s)) = self.char_fields(ui, &mut st.char) {
                            st.char.family = f;
                            st.char.style = s;
                        }
                    } else {
                        self.para_fields(ui, &mut st.para);
                    }
                    self.no_font_preview = false;
                });
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if secondary(ui, "Cancelar") {
                        close = true;
                    }
                    if primary(ui, &pal, "Aceptar") {
                        let taken = others.clone();
                        let mut s = (**st).clone();
                        s.name = s.name.trim().to_string();
                        if s.name.is_empty() || taken.contains(&s.name) {
                            self.notify("Ese nombre ya lo tiene otro estilo.", now);
                        } else {
                            let o = orig.clone();
                            let label = if o.is_empty() { "Nuevo estilo de párrafo" } else { "Opciones de estilo de párrafo" };
                            self.edit(label, |t| crate::textstyles::redefine_para_style(&mut t.doc, &o, s.clone()));
                            // A new style goes on the text it was made from.
                            if o.is_empty() && self.current_para().is_some() {
                                self.apply_para_style(&s.name);
                            }
                            close = true;
                        }
                    }
                });
            }
            TextDialog::CharStyle { orig, st } => {
                ui.set_width(470.0);
                let others: Vec<String> = self.tab().map(|t| t.doc.char_styles.iter().map(|s| s.name.clone()).filter(|n| n != orig).collect()).unwrap_or_default();
                row(ui, "Nombre", |ui| {
                    ui.add(egui::TextEdit::singleline(&mut st.name).desired_width(240.0));
                });
                row(ui, "Basado en", |ui| {
                    let shown = st.based_on.clone().unwrap_or_else(|| "[Ninguno]".into());
                    crate::theme::combo("cs-based").width(240.0).selected_text(shown).show_ui(ui, |ui| {
                        ui.selectable_value(&mut st.based_on, None, "[Ninguno]");
                        for n in &others {
                            ui.selectable_value(&mut st.based_on, Some(n.clone()), n);
                        }
                    });
                });
                ui.add_space(4.0);
                let base = self.current_char_fmt();
                egui::ScrollArea::vertical().max_height(400.0).auto_shrink([false, true]).show(ui, |ui| {
                    ui.set_width(450.0);
                    self.char_style_fields(ui, st, &base);
                });
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if secondary(ui, "Cancelar") {
                        close = true;
                    }
                    if primary(ui, &pal, "Aceptar") {
                        let mut s = (**st).clone();
                        s.name = s.name.trim().to_string();
                        if s.name.is_empty() || others.contains(&s.name) {
                            self.notify("Ese nombre ya lo tiene otro estilo.", now);
                        } else {
                            let o = orig.clone();
                            self.edit(if o.is_empty() { "Nuevo estilo de carácter" } else { "Opciones de estilo de carácter" }, |t| crate::textstyles::redefine_char_style(&mut t.doc, &o, s.clone()));
                            // A new style goes on the text chosen.
                            if o.is_empty() && self.tab().and_then(|t| t.text.as_ref()).is_some_and(|te| te.has_sel()) {
                                self.apply_char_style(&s.name);
                            }
                            close = true;
                        }
                    }
                });
            }
            TextDialog::EditNote { story, id, text, end } => {
                ui.set_width(440.0);
                crate::theme::note(ui, if *end { "Su número va al final del texto, con las demás notas al final." } else { "Va al pie de la columna donde está su marca." });
                ui.add(egui::TextEdit::multiline(text).desired_rows(6).desired_width(440.0).hint_text("Texto de la nota"));
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if ui.button("Eliminar nota").clicked() {
                        let (sid, nid) = (*story, *id);
                        self.edit("Eliminar nota", |t| {
                            if let Some(s) = t.doc.story_mut(sid) {
                                let mark = note_char(nid);
                                for p in &mut s.paras {
                                    while let Some(ci) = p.text.chars().position(|c| c == mark) {
                                        p.delete(ci, ci + 1);
                                    }
                                }
                                s.notes.retain(|n| n.id != nid);
                            }
                            if let Some(te) = t.text.as_mut() {
                                if let Some(p) = t.doc.story(te.story).and_then(|s| s.paras.get(te.caret.0)) {
                                    let n = p.len();
                                    te.caret.1 = te.caret.1.min(n);
                                    te.anchor = te.caret;
                                }
                            }
                        });
                        close = true;
                    }
                    if secondary(ui, "Cancelar") {
                        close = true;
                    }
                    if primary(ui, &pal, "Aceptar") {
                        let (sid, nid, tx) = (*story, *id, text.clone());
                        self.set_note_text(sid, nid, &tx);
                        close = true;
                    }
                });
            }
            TextDialog::Notes(o) => {
                ui.set_width(470.0);
                let styles: Vec<String> = self.tab().map(|t| t.doc.para_styles.iter().map(|s| s.name.clone()).collect()).unwrap_or_default();
                ui.label(RichText::new("Notas al pie").font(crate::theme::semibold(13.0)));
                row(ui, "Numeración", |ui| {
                    numbers_combo(ui, "note-num", &mut o.numbers);
                    ui.label("desde");
                    crate::theme::num_field!(ui, &mut o.start, 1..=9999, ui.add(crate::units::Num::new(&mut o.start).range(1..=9999)));
                });
                row(ui, "", |ui| {
                    crate::theme::checkbox(ui, &mut o.restart_page, "Empezar de nuevo en cada Lienzo");
                });
                row(ui, "Antes y después", |ui| {
                    ui.add(egui::TextEdit::singleline(&mut o.prefix).desired_width(40.0)).tip("Antes del número, en la nota");
                    ui.label("1");
                    ui.add(egui::TextEdit::singleline(&mut o.suffix).desired_width(40.0)).tip("Tras el número, en la nota");
                });
                row(ui, "Marca en el texto", |ui| {
                    crate::theme::checkbox(ui, &mut o.superscript, "Superíndice");
                });
                row(ui, "Estilo de las notas", |ui| {
                    let shown = if o.style.is_empty() { "El del texto, más pequeño".to_string() } else { o.style.clone() };
                    crate::theme::combo("note-style").width(220.0).selected_text(shown).show_ui(ui, |ui| {
                        ui.selectable_value(&mut o.style, String::new(), "El del texto, más pequeño");
                        for n in &styles {
                            ui.selectable_value(&mut o.style, n.clone(), n);
                        }
                    });
                });
                row(ui, "Filete encima", |ui| {
                    crate::theme::checkbox(ui, &mut o.rule, "");
                    if o.rule {
                        num(ui, &mut o.rule_weight, 0.1..=10.0, " pt").tip("Grosor");
                        num(ui, &mut o.rule_width, 0.0..=1000.0, " pt").tip("Largo (0: la columna)");
                        crate::colorui::edit(ui, &mut o.rule_color);
                    }
                });
                row(ui, "Espacio", |ui| {
                    num(ui, &mut o.space_above, 0.0..=200.0, " pt").tip("Entre el texto y la primera nota");
                    num(ui, &mut o.between, 0.0..=100.0, " pt").tip("Entre notas");
                });
                ui.add_space(6.0);
                ui.label(RichText::new("Notas al final").font(crate::theme::semibold(13.0)));
                row(ui, "Numeración", |ui| numbers_combo(ui, "endnote-num", &mut o.end_numbers));
                row(ui, "Título", |ui| {
                    ui.add(egui::TextEdit::singleline(&mut o.end_title).desired_width(220.0));
                });
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if secondary(ui, "Cancelar") {
                        close = true;
                    }
                    if primary(ui, &pal, "Aceptar") {
                        let v = (**o).clone();
                        self.edit("Opciones de notas", |t| t.doc.note_opts = v);
                        close = true;
                    }
                });
            }
            TextDialog::Grid(g) => {
                ui.set_width(400.0);
                row(ui, "Empieza en", |ui| {
                    num(ui, &mut g.start, 0.0..=2000.0, " pt");
                    crate::theme::checkbox(ui, &mut g.from_margin, "desde el margen superior");
                });
                row(ui, "Cada", |ui| {
                    num(ui, &mut g.every, 1.0..=500.0, " pt").tip("Suele ser el interlineado del texto");
                });
                row(ui, "Color", |ui| {
                    crate::colorui::edit(ui, &mut g.color);
                });
                row(ui, "", |ui| {
                    crate::theme::checkbox(ui, &mut g.show, "Mostrar en el Lienzo");
                });
                crate::theme::note(ui, "Los párrafos se alinean con ella desde Párrafo › Cuadrícula base.");
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if secondary(ui, "Cancelar") {
                        close = true;
                    }
                    if primary(ui, &pal, "Aceptar") {
                        let v = g.clone();
                        self.edit("Cuadrícula base", |t| t.doc.baseline_grid = v);
                        close = true;
                    }
                });
            }
            TextDialog::Toc { spec, styles, replace } => {
                ui.set_width(470.0);
                // LibreOffice's kinds of index; a caption index starts with its caption style.
                row(ui, "Tipo", |ui| {
                    let before = spec.kind;
                    crate::theme::combo("index-kind").width(260.0).selected_text(spec.kind.name()).show_ui(ui, |ui| {
                        for k in IndexKind::ALL {
                            ui.selectable_value(&mut spec.kind, k, k.name());
                        }
                    });
                    if spec.kind != before {
                        spec.title = spec.kind.title().to_string();
                        if spec.kind == IndexKind::Alphabetical {
                            spec.letters = true;
                            spec.combine = true;
                        }
                        if let Some(cap) = spec.kind.caption_style() {
                            for (name, level, on) in styles.iter_mut() {
                                *on = name.as_str() == cap || name.to_lowercase().starts_with(&cap.to_lowercase());
                                *level = 1;
                            }
                        }
                    }
                });
                row(ui, "Título", |ui| {
                    ui.add(egui::TextEdit::singleline(&mut spec.title).desired_width(260.0));
                });
                let alpha = spec.kind == IndexKind::Alphabetical;
                if alpha {
                    row(ui, "", |ui| {
                        crate::theme::checkbox(ui, &mut spec.letters, "Separadores alfabéticos").tip("Una letra sobre cada grupo de entradas");
                    });
                    row(ui, "", |ui| {
                        crate::theme::checkbox(ui, &mut spec.combine, "Combinar entradas idénticas").tip("Cada entrada una vez, con todos sus números de Lienzo");
                    });
                }
                ui.add_enabled_ui(!alpha, |ui| {
                ui.label(RichText::new(if alpha { "Recoge las entradas de índice del texto" } else { "Estilos que recoge" }).size(12.0).color(pal.muted));
                egui::ScrollArea::vertical().max_height(220.0).auto_shrink([false, true]).show(ui, |ui| {
                    for (i, (name, level, on)) in styles.iter_mut().enumerate() {
                        ui.horizontal(|ui| {
                            ui.add_sized([300.0, 20.0], crate::theme::Check::new(on, name.as_str()));
                            if *on {
                                ui.label("nivel");
                                ui.push_id(i, |ui| {
                                    crate::theme::num_field!(ui, level, 1..=6, ui.add(crate::units::Num::new(level).range(1..=6)));
                                });
                            }
                        });
                    }
                });
                });
                row(ui, "Números de Lienzo", |ui| {
                    crate::theme::checkbox(ui, &mut spec.numbers, "");
                    if spec.numbers {
                        ui.label("relleno");
                        ui.add(egui::TextEdit::singleline(&mut spec.leader).desired_width(36.0)).tip("«.» para puntos");
                    }
                });
                let has_old = self.tab().map(|t| t.doc.tocs.iter().any(|x| t.doc.story(x.story).is_some())).unwrap_or(false);
                if has_old {
                    row(ui, "", |ui| {
                        crate::theme::checkbox(ui, replace, "Reemplazar la tabla existente");
                    });
                }
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if secondary(ui, "Cancelar") {
                        close = true;
                    }
                    if primary(ui, &pal, "Aceptar") {
                        let mut s = spec.clone();
                        s.styles = styles.iter().filter(|(_, _, on)| *on).map(|(n, l, _)| (n.clone(), *l)).collect();
                        if s.styles.is_empty() && s.kind != IndexKind::Alphabetical {
                            self.notify("Elige al menos un estilo de párrafo.", now);
                        } else {
                            if *replace && has_old {
                                let kind = s.kind;
                                s.story = self.tab().and_then(|t| t.doc.tocs.iter().rev().find(|x| x.kind == kind && t.doc.story(x.story).is_some()).map(|x| x.story)).unwrap_or(0);
                            } else {
                                s.story = 0;
                            }
                            self.make_toc(s, now);
                            close = true;
                        }
                    }
                });
            }
            TextDialog::IndexMark { entry, key1, key2, main } => {
                ui.set_width(420.0);
                row(ui, "Entrada", |ui| {
                    ui.add(egui::TextEdit::singleline(entry).desired_width(260.0).hint_text("La palabra que sigue a la marca"));
                });
                row(ui, "1.ª clave", |ui| {
                    ui.add(egui::TextEdit::singleline(key1).desired_width(260.0)).tip("Un encabezado sobre la entrada en el índice");
                });
                ui.add_enabled_ui(!key1.trim().is_empty(), |ui| {
                    row(ui, "2.ª clave", |ui| {
                        ui.add(egui::TextEdit::singleline(key2).desired_width(260.0));
                    });
                });
                row(ui, "", |ui| {
                    crate::theme::checkbox(ui, main, "Entrada principal").tip("Su número de Lienzo se destaca");
                });
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if secondary(ui, "Cerrar") {
                        close = true;
                    }
                    if primary(ui, &pal, "Insertar") {
                        let (e, k1, k2, m) = (entry.clone(), key1.clone(), key2.clone(), *main);
                        self.insert_index_mark(&e, &k1, &k2, m, now);
                        close = true;
                    }
                });
            }
            TextDialog::LineNumbers(ln) => {
                ui.set_width(420.0);
                row(ui, "", |ui| {
                    crate::theme::checkbox(ui, &mut ln.on, "Mostrar numeración");
                });
                ui.add_enabled_ui(ln.on, |ui| {
                    let mut every = ln.every as f32;
                    if crate::theme::pslider(ui, "Intervalo", &mut every, 1.0..=20.0, " líneas", 0, false).tip("Se numera una línea de cada tantas").changed() {
                        ln.every = every.round().max(1.0) as u32;
                    }
                    let mut start = ln.start as f32;
                    if crate::theme::pslider(ui, "Empezar en", &mut start, 1.0..=999.0, "", 0, false).changed() {
                        ln.start = start.round().max(1.0) as u32;
                    }
                    let mut dist = ln.distance as f32;
                    if crate::theme::pslider(ui, "Distancia del texto", &mut dist, 0.0..=72.0, " pt", 1, false).changed() {
                        ln.distance = dist as f64;
                    }
                    let mut size = ln.size as f32;
                    if crate::theme::pslider(ui, "Tamaño", &mut size, 4.0..=24.0, " pt", 1, false).changed() {
                        ln.size = size as f64;
                    }
                    row(ui, "Posición", |ui| {
                        crate::theme::segmented(ui, &pal, &mut ln.side, &[(0u8, "Izquierda"), (1, "Derecha"), (2, "Interior"), (3, "Exterior")], 300.0);
                    });
                    row(ui, "Color", |ui| {
                        crate::colorui::edit(ui, &mut ln.color);
                    });
                    row(ui, "", |ui| {
                        crate::theme::checkbox(ui, &mut ln.count_blank, "Contar las líneas vacías");
                    });
                    row(ui, "", |ui| {
                        crate::theme::checkbox(ui, &mut ln.restart_page, "Empezar de nuevo en cada Lienzo");
                    });
                });
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if secondary(ui, "Cancelar") {
                        close = true;
                    }
                    if primary(ui, &pal, "Aceptar") {
                        let v = (**ln).clone();
                        self.edit("Numeración de renglones", |t| t.doc.line_numbers = v.clone());
                        close = true;
                    }
                });
            }
            TextDialog::HeadingNumbers(levels) => {
                ui.set_width(520.0);
                let styles: Vec<String> = self.tab().map(|t| t.doc.para_styles.iter().map(|s| s.name.clone()).collect()).unwrap_or_default();
                let nums: [(Option<NumStyle>, &str); 6] = [(None, "Ninguno"), (Some(NumStyle::Arabic), "1, 2, 3"), (Some(NumStyle::UpperAlpha), "A, B, C"), (Some(NumStyle::LowerAlpha), "a, b, c"), (Some(NumStyle::UpperRoman), "I, II, III"), (Some(NumStyle::LowerRoman), "i, ii, iii")];
                egui::Grid::new("heading-numbers").num_columns(6).spacing([8.0, 6.0]).show(ui, |ui| {
                    for h in ["Nivel", "Estilo de párrafo", "Número", "Después", "Subniveles", "Desde"] {
                        ui.label(RichText::new(h).size(11.0).color(pal.muted));
                    }
                    ui.end_row();
                    for (i, lv) in levels.iter_mut().enumerate() {
                        ui.label(format!("{}", i + 1));
                        crate::theme::combo(&format!("hn-style-{i}")).width(150.0).selected_text(if lv.style.is_empty() { "(ninguno)".to_string() } else { lv.style.clone() }).show_ui(ui, |ui| {
                            ui.selectable_value(&mut lv.style, String::new(), "(ninguno)");
                            for s in &styles {
                                ui.selectable_value(&mut lv.style, s.clone(), s);
                            }
                        });
                        let shown = nums.iter().find(|(n, _)| *n == lv.num).map(|(_, l)| *l).unwrap_or("Ninguno");
                        crate::theme::combo(&format!("hn-num-{i}")).width(90.0).selected_text(shown).show_ui(ui, |ui| {
                            for (n, l) in nums {
                                ui.selectable_value(&mut lv.num, n, l);
                            }
                        });
                        ui.add(egui::TextEdit::singleline(&mut lv.sep).desired_width(36.0));
                        crate::theme::checkbox(ui, &mut lv.chain, "").tip("Los números de los niveles de arriba van delante (1.2.3)");
                        ui.push_id(("hn-start", i), |ui| {
                            crate::theme::num_field!(ui, &mut lv.start, 1..=999, ui.add(crate::units::Num::new(&mut lv.start).range(1..=999)));
                        });
                        ui.end_row();
                    }
                });
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if secondary(ui, "Cancelar") {
                        close = true;
                    }
                    if primary(ui, &pal, "Aceptar") {
                        let lv = levels.clone();
                        self.apply_heading_numbers(&lv);
                        close = true;
                    }
                });
            }
            TextDialog::WordCount => {
                ui.set_width(380.0);
                let (sel, all) = self.word_counts();
                egui::Grid::new("word-count").num_columns(3).spacing([18.0, 6.0]).show(ui, |ui| {
                    ui.label("");
                    ui.label(RichText::new("Selección").size(11.0).color(pal.muted));
                    ui.label(RichText::new("Documento").size(11.0).color(pal.muted));
                    ui.end_row();
                    for (name, a, b) in [("Palabras", sel.0, all.0), ("Caracteres con espacios", sel.1, all.1), ("Caracteres sin espacios", sel.2, all.2), ("Párrafos", sel.3, all.3)] {
                        ui.label(name);
                        ui.label(RichText::new(a.to_string()).font(crate::theme::semibold(13.0)));
                        ui.label(RichText::new(b.to_string()).font(crate::theme::semibold(13.0)));
                        ui.end_row();
                    }
                });
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(500));
                ui.add_space(10.0);
                if secondary(ui, "Cerrar") {
                    close = true;
                }
            }
            TextDialog::FindFont { pick, family, style } => {
                ui.set_width(470.0);
                let used = self.used_fonts();
                ui.label(RichText::new("Fuentes del documento").size(12.0).color(pal.muted));
                egui::ScrollArea::vertical().max_height(220.0).auto_shrink([false, true]).show(ui, |ui| {
                    for (i, (f, s, n, ok)) in used.iter().enumerate() {
                        let text = format!("{f} {s}   ·   {n} uso{}{}", if *n == 1 { "" } else { "s" }, if *ok { "" } else { "   ·   falta" });
                        let resp = ui.selectable_label(*pick == Some(i), RichText::new(text).color(if *ok { pal.ink } else { pal.warn }));
                        if resp.clicked() {
                            *pick = Some(i);
                        }
                    }
                });
                ui.add_space(6.0);
                let families = self.fonts.family_names();
                row(ui, "Reemplazar por", |ui| {
                    crate::theme::combo("ff-family").width(190.0).selected_text(if family.is_empty() { "Fuente" } else { family.as_str() }).show_ui(ui, |ui| {
                        for f in &families {
                            if ui.selectable_label(family == f, f).clicked() {
                                *family = f.clone();
                                *style = self.plain_style(f);
                            }
                        }
                    });
                    let styles = self.fonts.styles(family);
                    crate::theme::combo("ff-style").width(110.0).selected_text(style.as_str()).show_ui(ui, |ui| {
                        for s in &styles {
                            ui.selectable_value(style, s.clone(), s);
                        }
                    });
                });
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if secondary(ui, "Cerrar") {
                        close = true;
                    }
                    let ready = pick.is_some() && !family.is_empty();
                    if ui.add_enabled(ready, egui::Button::new("Cambiar todo").min_size(Vec2::new(110.0, 24.0))).clicked() {
                        if let Some((f, s, _, _)) = pick.and_then(|i| used.get(i)).cloned() {
                            let (tf, ts) = (family.clone(), style.clone());
                            self.replace_font((&f, &s), (&tf, &ts));
                            self.notify(format!("«{f} {s}» cambiada por «{tf} {ts}»"), now);
                            *pick = None;
                        }
                    }
                });
            }
            TextDialog::Link(url) => {
                ui.set_width(420.0);
                row(ui, "Dirección", |ui| {
                    ui.add(egui::TextEdit::singleline(url).desired_width(280.0).hint_text("https://…"));
                });
                crate::theme::note(ui, "Funciona en los PDF exportados: un clic en el texto abre la dirección.");
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if secondary(ui, "Cancelar") {
                        close = true;
                    }
                    if primary(ui, &pal, "Aceptar") {
                        let u = url.trim().to_string();
                        let v = (!u.is_empty() && u != "https://").then_some(u);
                        self.format_text("Hipervínculo", &move |f| f.link = v.clone());
                        close = true;
                    }
                });
            }
            TextDialog::Import(st) => close = self.import_dialog(ui, st, escape),
        }
        close
    }

    /// A character style's attributes: each one set (ticked) or left as the text has it.
    fn char_style_fields(&mut self, ui: &mut egui::Ui, st: &mut CharStyle, base: &CharFmt) {
        let pal = self.pal;
        // The font: family and style.
        let mut fam_on = st.family.is_some();
        ui.horizontal(|ui| {
            ui.allocate_ui_with_layout(Vec2::new(130.0, 20.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                if crate::theme::checkbox(ui, &mut fam_on, RichText::new("Fuente").size(12.5)).changed() {
                    st.family = fam_on.then(|| base.family.clone());
                }
            });
            if st.family.is_some() {
                let cf = CharFmt { family: st.family.clone().unwrap_or_default(), style: st.style.clone().unwrap_or_else(|| "Regular".into()), ..base.clone() };
                self.no_font_preview = true;
                if let Some((f, s)) = self.font_picker(ui, &cf) {
                    st.family = Some(f);
                    st.style = Some(s);
                }
                self.no_font_preview = false;
            } else {
                ui.label(RichText::new("—").weak());
            }
        });
        let fam = st.family.clone().unwrap_or_else(|| base.family.clone());
        let styles = self.fonts.styles(&fam);
        opt_row(ui, "Estilo de fuente", &mut st.style, "Bold".to_string(), |ui, v| {
            crate::theme::combo("cs-fstyle").width(160.0).selected_text(v.as_str()).show_ui(ui, |ui| {
                let mut names: Vec<String> = styles.clone();
                for s in ["Regular", "Bold", "Italic", "Bold Italic"] {
                    if !names.iter().any(|n| n == s) {
                        names.push(s.to_string());
                    }
                }
                for n in names {
                    ui.selectable_value(v, n.clone(), n);
                }
            });
        });
        opt_row(ui, "Tamaño", &mut st.size, base.size, |ui, v| {
            num(ui, v, 1.0..=1296.0, " pt");
        });
        opt_row(ui, "Color", &mut st.color, base.color, |ui, v| {
            crate::colorui::edit(ui, v);
        });
        opt_row(ui, "Resaltado", &mut st.highlight, Some(Rgba::hex(0xFFF176)), |ui, v| {
            let mut on = v.is_some();
            if crate::theme::checkbox(ui, &mut on, "").tip("Sin marcar: lo quita").changed() {
                *v = on.then_some(Rgba::hex(0xFFF176));
            }
            if let Some(c) = v {
                crate::colorui::edit(ui, c);
            }
        });
        opt_row(ui, "Espaciado", &mut st.tracking, 0.0, |ui, v| {
            crate::theme::num_field!(ui, v, -500.0..=2000.0, ui.add(crate::units::Num::new(v).range(-500.0..=2000.0).speed(1.0).max_decimals(0))).tip("Milésimas de eme");
        });
        opt_row(ui, "Línea base", &mut st.baseline, 0.0, |ui, v| {
            num(ui, v, -200.0..=200.0, " pt");
        });
        opt_row(ui, "Escala horizontal", &mut st.hscale, 100.0, |ui, v| {
            num(ui, v, 1.0..=1000.0, "%");
        });
        opt_row(ui, "Escala vertical", &mut st.vscale, 100.0, |ui, v| {
            num(ui, v, 1.0..=1000.0, "%");
        });
        opt_row(ui, "Inclinación", &mut st.skew, 12.0, |ui, v| {
            num(ui, v, -60.0..=60.0, "°");
        });
        opt_row(ui, "Subrayado", &mut st.underline, true, |ui, v| {
            crate::theme::checkbox(ui, v, "Sí");
        });
        opt_row(ui, "Tachado", &mut st.strike, true, |ui, v| {
            crate::theme::checkbox(ui, v, "Sí");
        });
        opt_row(ui, "Mayúsculas", &mut st.caps, Caps::Small, |ui, v| {
            crate::theme::segmented(ui, &pal, v, &[(Caps::Normal, "Aa"), (Caps::All, "AA"), (Caps::Small, "Versalitas"), (Caps::AllSmall, "Todo vers.")], 300.0);
        });
        opt_row(ui, "Posición", &mut st.position, 1i8, |ui, v| {
            crate::theme::segmented(ui, &pal, v, &[(0i8, "Normal"), (1i8, "Superíndice"), (-1i8, "Subíndice")], 300.0);
        });
        opt_row(ui, "Interletraje", &mut st.kerning, Kerning::Metrics, |ui, v| {
            crate::theme::segmented(ui, &pal, v, &[(Kerning::Metrics, "Métrico"), (Kerning::None, "Ninguno")], 200.0);
        });
        opt_row(ui, "Idioma", &mut st.lang, "es".to_string(), |ui, v| {
            let name = crate::textpanels::LANGS.iter().find(|(c, _)| *c == v.as_str()).map(|(_, n)| *n).unwrap_or("Español");
            crate::theme::combo("cs-lang").width(140.0).selected_text(name).show_ui(ui, |ui| {
                for (c, n) in crate::textpanels::LANGS {
                    if ui.selectable_label(v.as_str() == c, n).clicked() {
                        *v = c.to_string();
                    }
                }
            });
        });
        opt_row(ui, "No separar", &mut st.nobreak, true, |ui, v| {
            crate::theme::checkbox(ui, v, "Sí");
        });
    }
}
