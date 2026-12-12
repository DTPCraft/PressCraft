//! «Combinar datos» (CorelDRAW's print merge, TraceDraw's data merge): a table of records (made
//! and edited here, or a CSV or TSV file whose first row names the fields) merged into the
//! document; fields hold text, a numbering, random numbers, pictures (in frames) or QR codes. Fields are written in
//! any text as «Nombre» (the field's name between angle quotes); the card inserts them where the
//! text is being typed (or at the end of the chosen text), shows a record in the document to
//! check it, and makes a new document with the page repeated once per record, each with its
//! record's values in its fields — ready to print or export.

use crate::app::App;
use crate::model::*;
use eframe::egui::{self, RichText};
use crate::theme::Tip;

/// The data being merged and the card's state.
#[derive(Clone, Default)]
pub struct MergeState {
    pub open: bool,
    pub path: Option<std::path::PathBuf>,
    pub fields: Vec<String>,
    pub rows: Vec<Vec<String>>,
    /// The record shown in the preview (0-based).
    pub at: usize,
    pub error: Option<String>,
    /// Each field's kind and settings.
    pub specs: Vec<FieldSpec>,
    /// Where the pictures named in the data are (the data file's folder when none).
    pub folder: Option<std::path::PathBuf>,
    /// The field being added.
    pub new_field: String,
    pub new_kind: FieldKind,
}

/// Splits a line of delimited values, with quoted values (doubled quotes inside).
fn split_line(line: &str, sep: char) -> Vec<String> {
    let mut out = vec![];
    let mut cur = String::new();
    let mut quoted = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                cur.push('"');
                chars.next();
            }
            '"' => quoted = !quoted,
            c if c == sep && !quoted => out.push(std::mem::take(&mut cur).trim().to_string()),
            c => cur.push(c),
        }
    }
    out.push(cur.trim().to_string());
    out
}

/// Reads a table of records: the separator found by the header (tab, semicolon or comma), the
/// first row the fields' names.
pub fn parse_table(text: &str) -> Result<(Vec<String>, Vec<Vec<String>>), String> {
    let text = text.trim_start_matches('\u{feff}');
    let mut lines = text.lines().filter(|l| !l.trim().is_empty());
    let head = lines.next().ok_or("El archivo está vacío.")?;
    let sep = if head.contains('\t') { '\t' } else if head.matches(';').count() > head.matches(',').count() { ';' } else { ',' };
    let fields: Vec<String> = split_line(head, sep).into_iter().map(|f| f.trim().to_string()).collect();
    if fields.iter().all(|f| f.is_empty()) {
        return Err("La primera fila debe tener los nombres de los campos.".into());
    }
    let rows: Vec<Vec<String>> = lines.map(|l| split_line(l, sep)).collect();
    if rows.is_empty() {
        return Err("No hay registros debajo de la fila de campos.".into());
    }
    Ok((fields, rows))
}

/// Replaces the fields in every paragraph of a story: each value takes the type of the field
/// it replaces (its runs rebuilt round it).
fn fill_story(st: &mut Story, fields: &[String], row: &[String]) {
    for p in &mut st.paras {
        if !p.text.contains('«') {
            continue;
        }
        // Each character's run.
        let chars: Vec<char> = p.text.chars().collect();
        let mut owner: Vec<usize> = Vec::with_capacity(chars.len());
        for (k, r) in p.runs.iter().enumerate() {
            owner.extend(std::iter::repeat_n(k, r.len));
        }
        owner.resize(chars.len(), p.runs.len().saturating_sub(1));
        let mut text = String::new();
        let mut own: Vec<usize> = vec![];
        let mut i = 0;
        'outer: while i < chars.len() {
            if chars[i] == '«' {
                for (fi, f) in fields.iter().enumerate() {
                    let token: Vec<char> = format!("«{f}»").chars().collect();
                    if !f.is_empty() && chars[i..].starts_with(&token) {
                        let v = row.get(fi).map(String::as_str).unwrap_or("");
                        for c in v.chars() {
                            text.push(c);
                            own.push(owner[i]);
                        }
                        i += token.len();
                        continue 'outer;
                    }
                }
            }
            text.push(chars[i]);
            own.push(owner[i]);
            i += 1;
        }
        // The runs again, from who owns each character.
        let mut runs: Vec<Run> = vec![];
        for k in own {
            match runs.last_mut() {
                Some(r) if r.fmt == p.runs[k].fmt => r.len += 1,
                _ => runs.push(Run { len: 1, fmt: p.runs[k].fmt.clone() }),
            }
        }
        if runs.is_empty() {
            if let Some(first) = p.runs.first().cloned() {
                runs.push(Run { len: 0, ..first });
            }
        }
        p.text = text;
        p.runs = runs;
    }
}

impl App {
    /// A table anchored in a text: where the text is being typed (or at the end of the chosen
    /// text frame's story), as wide as the frame's column; it moves with the text and flows on to
    /// the next column and the next linked frame. It's an ordinary table: choose it and edit it
    /// as in Board.
    pub(crate) fn table_in_text(&mut self) {
        let mut tb = TableData::new(200.0, 3.0 * 22.0, 3, 3);
        tb.header = true;
        self.anchor_table_in_text(tb, "Tabla en el texto");
    }

    /// Anchors `tb` in the text frame being typed in, at the caret: a paragraph of its own (the
    /// one the caret is in is split there), as wide as the frame's column. The text goes on
    /// being typed after it. False when no text frame is being typed in or chosen.
    pub(crate) fn anchor_table_in_text(&mut self, mut tb: TableData, label: &str) -> bool {
        let Some(tab) = self.tab() else { return false };
        let (frame, story, caret) = match &tab.text {
            Some(te) => (te.node, te.story, Some(te.caret)),
            None => match tab.first_selected().map(|n| (n.id, &n.kind)) {
                Some((id, Kind::Text(t))) => (id, t.story, None),
                _ => {
                    let now = self.graph.now;
                    self.notify("Escribe en un marco de texto (o elígelo) para poner en él una tabla.", now);
                    return false;
                }
            },
        };
        let Some(Kind::Text(td)) = tab.doc.get(frame).map(|n| n.kind.clone()) else { return false };
        let page = tab.doc.find(frame).map(|p| p.page).unwrap_or(tab.page);
        let style = tab.doc.story(story).and_then(|s| s.paras.get(caret.map(|c| c.0).unwrap_or(0)).or(s.paras.first())).map(|p| (p.style.clone(), p.fmt.clone(), p.runs.first().map(|r| r.fmt.clone()).unwrap_or_default()));
        // As wide as the column it's made in (less its paragraph's indents), never wider: the
        // frame's columns are all as wide.
        let cols = crate::compose::frame_columns(&td);
        let col_w = cols.first().map(|c| c.1 - c.0).unwrap_or(td.w);
        let indents = style.as_ref().map(|(_, pf, _)| pf.left_indent.max(0.0) + pf.right_indent.max(0.0)).unwrap_or(0.0);
        let width = (col_w - indents).max(40.0);
        // Its columns keep their proportions (col_w holds shares of the width).
        tb.w = width;
        // It goes on row by row in the next column or linked frame when it doesn't fit.
        tb.keep_whole = false;
        let editing = caret.is_some();
        let mut made = 0u64;
        let mut caret_after = None;
        self.edit(label, |t| {
            let id = t.doc.new_id();
            made = id;
            let node = Node::new(id, label, Kind::Shape(ShapeData { geom: Geom::Table(Box::new(tb)), fill: Paint::None, stroke: StrokeStyle::default(), xf: td.xf, frame: false }));
            t.insert(page, node);
            if let Some(st) = t.doc.stories.iter_mut().find(|s| s.id == story) {
                let (pstyle, pf, cf) = style.clone().unwrap_or_default();
                let mut p = Para::new("", if pstyle.is_empty() { "[Párrafo básico]" } else { &pstyle }, cf, ParaFmt { space_before: 4.0, space_after: 6.0, ..pf });
                p.anchor = Some(id);
                let at = match caret {
                    // At the caret: before its paragraph, after it, or between its two halves.
                    Some((pi, ch)) if pi < st.paras.len() => {
                        let len = st.paras[pi].len();
                        if ch == 0 && len > 0 {
                            pi
                        } else if ch >= len {
                            pi + 1
                        } else {
                            let rest = st.paras[pi].split(ch);
                            st.paras.insert(pi + 1, rest);
                            pi + 1
                        }
                    }
                    _ => st.paras.len(),
                };
                st.paras.insert(at, p);
                // The caret goes on after the table (a paragraph to type in, made when needed).
                if st.paras.get(at + 1).is_none_or(|q| q.anchor.is_some()) {
                    let mut q = st.paras[at.saturating_sub(1).min(st.paras.len() - 1)].clone();
                    q.text.clear();
                    q.runs.truncate(1);
                    if let Some(r) = q.runs.first_mut() {
                        r.len = 0;
                    }
                    q.anchor = None;
                    let (pstyle, pf, cf) = style.clone().unwrap_or_default();
                    let q = if q.runs.is_empty() { Para::new("", if pstyle.is_empty() { "[Párrafo básico]" } else { &pstyle }, cf, pf) } else { q };
                    st.paras.insert(at + 1, q);
                }
                caret_after = Some((at + 1, 0));
            }
            if editing {
                if let (Some(te), Some(c)) = (t.text.as_mut(), caret_after) {
                    te.caret = c;
                    te.anchor = c;
                }
            } else {
                t.sel = vec![id];
                t.text = None;
            }
        });
        // Its cells are ready for Celdas.
        self.table_cell = Some((made, 0, 0));
        self.table_cell_end = None;
        let now = self.graph.now;
        self.notify("La tabla va con el texto y sigue fila a fila en la columna o el marco enlazado siguiente: elige sus celdas con Celdas y edítala como en Board.", now);
        true
    }

    /// A field written where the text is being typed, or at the end of the chosen text.
    fn insert_field(&mut self, f: &str) {
        let token = format!("«{f}»");
        let editing = self.tab().is_some_and(|t| t.text.is_some());
        if editing {
            self.pending_events.push(egui::Event::Text(token));
            return;
        }
        let story = self.tab().and_then(|t| t.first_selected()).and_then(|n| if let Kind::Text(td) = &n.kind { Some(td.story) } else { None });
        let Some(sid) = story else {
            let now = self.graph.now;
            self.notify("Elige un texto (o escribe en uno) para insertar el campo.", now);
            return;
        };
        self.edit("Insertar campo", |t| {
            if let Some(st) = t.doc.stories.iter_mut().find(|s| s.id == sid) {
                if let Some(p) = st.paras.last_mut() {
                    p.text.push_str(&token);
                    if let Some(r) = p.runs.last_mut() {
                        r.len += token.chars().count();
                    }
                }
            }
        });
    }
}

/// What a field holds: text from the table, a number counted record by record, a random number,
/// a picture (its file's name in the table) or a QR code (its data in the table).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum FieldKind {
    #[default]
    Text,
    Number,
    Random,
    Picture,
    Qr,
}

impl FieldKind {
    pub const ALL: [FieldKind; 5] = [FieldKind::Text, FieldKind::Number, FieldKind::Random, FieldKind::Picture, FieldKind::Qr];
    pub fn name(self) -> &'static str {
        match self {
            FieldKind::Text => "Texto",
            FieldKind::Number => "Numeración",
            FieldKind::Random => "Número aleatorio",
            FieldKind::Picture => "Imagen",
            FieldKind::Qr => "Código QR",
        }
    }
    /// Its values are worked out, not typed in the table.
    pub fn computed(self) -> bool {
        matches!(self, FieldKind::Number | FieldKind::Random)
    }
}

/// A field's kind and settings.
#[derive(Clone, Debug, PartialEq)]
pub struct FieldSpec {
    pub kind: FieldKind,
    /// Numbering: where it starts, its step, its digits (zeros in front) and whether it counts
    /// 1, 2, 3 (0), A, B, C (1) or a, b, c (2), with text before and after.
    pub start: i64,
    pub step: i64,
    pub digits: usize,
    pub letters: u8,
    pub prefix: String,
    pub suffix: String,
    /// Random numbers: their range, whether they may repeat and the draw.
    pub min: i64,
    pub max: i64,
    pub unique: bool,
    pub seed: u64,
    /// Pictures: how each fills its frame (0 fill, 1 fit, 2 stretch, 3 actual size).
    pub fit: u8,
}

impl Default for FieldSpec {
    fn default() -> Self {
        FieldSpec { kind: FieldKind::Text, start: 1, step: 1, digits: 1, letters: 0, prefix: String::new(), suffix: String::new(), min: 1, max: 100, unique: true, seed: 1, fit: 0 }
    }
}

/// `n` in letters: 1 → A, 26 → Z, 27 → AA.
fn letters(mut n: i64, upper: bool) -> String {
    if n < 1 {
        return n.to_string();
    }
    let mut s = vec![];
    while n > 0 {
        n -= 1;
        let c = (b'a' + (n % 26) as u8) as char;
        s.push(if upper { c.to_ascii_uppercase() } else { c });
        n /= 26;
    }
    s.iter().rev().collect()
}

impl MergeState {
    /// The field's spec (one per field, made as needed).
    pub fn spec(&self, i: usize) -> FieldSpec {
        self.specs.get(i).cloned().unwrap_or_default()
    }

    /// Each record's value of field `i`.
    pub fn values(&self, i: usize) -> Vec<String> {
        let sp = self.spec(i);
        let n = self.rows.len();
        match sp.kind {
            FieldKind::Number => (0..n)
                .map(|r| {
                    let v = sp.start + sp.step * r as i64;
                    let body = match sp.letters {
                        1 => letters(v, true),
                        2 => letters(v, false),
                        _ => format!("{:0width$}", v, width = sp.digits.max(1)),
                    };
                    format!("{}{}{}", sp.prefix, body, sp.suffix)
                })
                .collect(),
            FieldKind::Random => {
                let (lo, hi) = (sp.min.min(sp.max), sp.min.max(sp.max));
                let span = (hi - lo + 1).max(1) as u64;
                let mut x = sp.seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (i as u64 + 1).wrapping_mul(0xBF58_476D_1CE4_E5B9);
                let mut next = || {
                    x ^= x << 13;
                    x ^= x >> 7;
                    x ^= x << 17;
                    x
                };
                if sp.unique && span >= n as u64 {
                    // Different numbers: a partial shuffle of the range (drawn as needed).
                    let mut taken = std::collections::HashMap::<u64, u64>::new();
                    (0..n as u64)
                        .map(|k| {
                            let j = k + next() % (span - k);
                            let vj = *taken.get(&j).unwrap_or(&j);
                            let vk = *taken.get(&k).unwrap_or(&k);
                            taken.insert(j, vk);
                            (lo + vj as i64).to_string()
                        })
                        .collect()
                } else {
                    (0..n).map(|_| (lo + (next() % span) as i64).to_string()).collect()
                }
            }
            _ => self.rows.iter().map(|r| r.get(i).cloned().unwrap_or_default()).collect(),
        }
    }

    /// A record's values, every field (worked out ones too).
    pub fn record(&self, r: usize) -> Vec<String> {
        (0..self.fields.len()).map(|i| self.values(i).get(r).cloned().unwrap_or_default()).collect()
    }

    /// The table as CSV (worked out fields with their values).
    pub fn to_csv(&self) -> String {
        let q = |s: &str| if s.contains([',', '"', '\n', ';']) { format!("\"{}\"", s.replace('"', "\"\"")) } else { s.to_string() };
        let mut out = self.fields.iter().map(|f| q(f)).collect::<Vec<_>>().join(",");
        out.push('\n');
        for r in 0..self.rows.len() {
            out.push_str(&self.record(r).iter().map(|v| q(v)).collect::<Vec<_>>().join(","));
            out.push('\n');
        }
        out
    }
}

/// A picture fitted into a frame's box (page units) as its fit says.
fn fit_picture(pm: &tiny_skia::Pixmap, fb: kurbo::Rect, fit: u8) -> kurbo::Affine {
    let (w, h) = (pm.width().max(1) as f64, pm.height().max(1) as f64);
    match fit {
        2 => kurbo::Affine::translate((fb.x0, fb.y0)) * kurbo::Affine::scale_non_uniform(fb.width() / w, fb.height() / h),
        3 => kurbo::Affine::translate((fb.center().x - w / 2.0, fb.center().y - h / 2.0)),
        _ => {
            let s = if fit == 1 { (fb.width() / w).min(fb.height() / h) } else { (fb.width() / w).max(fb.height() / h) };
            kurbo::Affine::translate((fb.x0 + (fb.width() - w * s) / 2.0, fb.y0 + (fb.height() - h * s) / 2.0)) * kurbo::Affine::scale(s)
        }
    }
}

impl App {
    /// The «Combinar datos» card, while it's open: the data (made here, or read from a file),
    /// each field's kind and settings, the records, and inserting the fields in the document.
    pub(crate) fn merge_window(&mut self, ctx: &egui::Context) {
        if !self.merge.open {
            return;
        }
        let pal = self.pal;
        let mut st = self.merge.clone();
        let mut pick_file = false;
        let mut save_file = false;
        let mut pick_folder = false;
        let mut insert: Option<usize> = None;
        let mut make = false;
        let mut close = false;
        let screen = ctx.content_rect();
        let width = 470.0f32.min(screen.width() - 40.0).max(300.0);
        let height = (screen.height() - 120.0).clamp(300.0, 760.0);
        egui::Window::new("Combinar datos").collapsible(false).resizable(false).fixed_size(egui::vec2(width, height)).default_pos(screen.center() - egui::vec2(width / 2.0, height / 2.0)).show(ctx, |ui| {
            ui.set_width(width);
            egui::ScrollArea::vertical().max_height(height - 8.0).auto_shrink([false, false]).show(ui, |ui| {
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Importar archivo…").tip("Los registros de un CSV, TSV o TXT (la primera fila, los nombres de los campos)").clicked() {
                        pick_file = true;
                    }
                    if ui.add_enabled(!st.fields.is_empty(), egui::Button::new("Guardar datos…")).clicked() {
                        save_file = true;
                    }
                    if let Some(p) = &st.path {
                        ui.label(RichText::new(p.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default()).size(11.0).color(pal.muted));
                    }
                });
                if let Some(e) = &st.error {
                    ui.label(RichText::new(e).size(11.0).color(pal.warn));
                }
                // A new field.
                crate::theme::section_title_tip(ui, &pal, "Campos", "Los campos de texto, numeración y números aleatorios se escriben en cualquier texto como «Nombre»; los de imagen van en un marco y los QR cambian con cada registro.");
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut st.new_field).hint_text("Nombre del campo").desired_width((width - 230.0).max(90.0)));
                    crate::theme::combo("merge-new-kind").width(120.0).selected_text(st.new_kind.name()).show_ui(ui, |ui| {
                        for k in FieldKind::ALL {
                            ui.selectable_value(&mut st.new_kind, k, k.name());
                        }
                    });
                    let name = st.new_field.trim().to_string();
                    if ui.add_enabled(!name.is_empty() && !st.fields.contains(&name), egui::Button::new("Añadir")).clicked() {
                        st.fields.push(name);
                        st.specs.resize(st.fields.len() - 1, FieldSpec::default());
                        st.specs.push(FieldSpec { kind: st.new_kind, seed: st.fields.len() as u64, ..Default::default() });
                        for r in &mut st.rows {
                            r.resize(st.fields.len(), String::new());
                        }
                        if st.rows.is_empty() {
                            st.rows.push(vec![String::new(); st.fields.len()]);
                        }
                        st.new_field.clear();
                    }
                });
                st.specs.resize(st.fields.len(), FieldSpec::default());
                let mut remove: Option<usize> = None;
                for i in 0..st.fields.len() {
                    egui::Frame::NONE.fill(pal.card).corner_radius(6.0).inner_margin(6.0).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(format!("«{}»", st.fields[i])).font(crate::theme::semibold(12.0)));
                            let mut kind = st.specs[i].kind;
                            crate::theme::combo(("merge-kind", i)).width(130.0).selected_text(kind.name()).show_ui(ui, |ui| {
                                for k in FieldKind::ALL {
                                    ui.selectable_value(&mut kind, k, k.name());
                                }
                            });
                            st.specs[i].kind = kind;
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui.small_button("×").tip("Quitar el campo").clicked() {
                                    remove = Some(i);
                                }
                                let label = match kind {
                                    FieldKind::Picture => "Colocar en el marco",
                                    FieldKind::Qr => "Insertar QR",
                                    _ => "Insertar",
                                };
                                if ui.small_button(label).tip(match kind {
                                    FieldKind::Picture => "La forma elegida pasa a ser el marco de esta imagen en cada Lienzo",
                                    FieldKind::Qr => "Un código QR con los datos de este campo, distinto en cada Lienzo",
                                    _ => "Insertarlo donde escribes (o al final del texto elegido)",
                                }).clicked() {
                                    insert = Some(i);
                                }
                            });
                        });
                        let sp = &mut st.specs[i];
                        match sp.kind {
                            FieldKind::Number => {
                                ui.horizontal_wrapped(|ui| {
                                    ui.label("Inicio");
                                    ui.add(crate::units::Num::new(&mut sp.start));
                                    ui.label("Paso");
                                    ui.add(crate::units::Num::new(&mut sp.step));
                                    ui.label("Dígitos");
                                    ui.add(crate::units::Num::new(&mut sp.digits).range(1..=12));
                                });
                                ui.horizontal_wrapped(|ui| {
                                    crate::theme::segmented(ui, &pal, &mut sp.letters, &[(0, "1, 2, 3"), (1, "A, B, C"), (2, "a, b, c")], 180.0);
                                    ui.label("Antes");
                                    ui.add(egui::TextEdit::singleline(&mut sp.prefix).desired_width(50.0));
                                    ui.label("Después");
                                    ui.add(egui::TextEdit::singleline(&mut sp.suffix).desired_width(50.0));
                                });
                            }
                            FieldKind::Random => {
                                ui.horizontal_wrapped(|ui| {
                                    ui.label("Desde");
                                    ui.add(crate::units::Num::new(&mut sp.min));
                                    ui.label("hasta");
                                    ui.add(crate::units::Num::new(&mut sp.max));
                                    crate::theme::checkbox(ui, &mut sp.unique, "Sin repetir");
                                    if ui.small_button("Sortear de nuevo").clicked() {
                                        sp.seed = sp.seed.wrapping_add(7919);
                                    }
                                });
                            }
                            FieldKind::Picture => {
                                ui.horizontal_wrapped(|ui| {
                                    ui.label("Encaje");
                                    let fits = ["Llenar proporcionalmente", "Encajar proporcionalmente", "Estirar", "Tamaño real"];
                                    crate::theme::combo(("merge-fit", i)).width(180.0).selected_text(fits[(sp.fit as usize).min(3)]).show_ui(ui, |ui| {
                                        for (k, n) in fits.iter().enumerate() {
                                            ui.selectable_value(&mut sp.fit, k as u8, *n);
                                        }
                                    });
                                });
                            }
                            _ => {}
                        }
                    });
                    ui.add_space(3.0);
                }
                if let Some(i) = remove {
                    st.fields.remove(i);
                    st.specs.remove(i);
                    for r in &mut st.rows {
                        if i < r.len() {
                            r.remove(i);
                        }
                    }
                }
                if st.specs.iter().any(|s| s.kind == FieldKind::Picture) {
                    ui.horizontal_wrapped(|ui| {
                        if ui.button("Carpeta de imágenes…").tip("Donde están las imágenes que nombran los datos (un nombre sin extensión busca .jpg, .png…)").clicked() {
                            pick_folder = true;
                        }
                        let shown = st.folder.as_ref().map(|p| p.display().to_string()).unwrap_or_else(|| "La carpeta de los datos".into());
                        ui.label(RichText::new(shown).size(11.0).color(pal.muted));
                    });
                }
                if !st.fields.is_empty() {
                    // The records as a table: typed fields edit here; worked out ones show their value.
                    crate::theme::section_title(ui, &pal, &format!("Registros ({})", st.rows.len()));
                    let vals: Vec<Vec<String>> = (0..st.fields.len()).map(|i| st.values(i)).collect();
                    egui::ScrollArea::both().id_salt("merge-table").max_height(220.0).auto_shrink([false, true]).show(ui, |ui| {
                        egui::Grid::new("merge-grid").striped(true).min_col_width(28.0).spacing([6.0, 3.0]).show(ui, |ui| {
                            ui.label(RichText::new("#").size(11.0).color(pal.muted));
                            for f in &st.fields {
                                ui.label(RichText::new(f).size(11.0).color(pal.muted));
                            }
                            ui.end_row();
                            for r in 0..st.rows.len() {
                                let on = r == st.at;
                                if ui.selectable_label(on, format!("{}", r + 1)).clicked() {
                                    st.at = r;
                                }
                                for i in 0..st.fields.len() {
                                    if st.specs[i].kind.computed() {
                                        ui.label(RichText::new(vals[i].get(r).cloned().unwrap_or_default()).size(12.0).color(pal.muted));
                                    } else {
                                        st.rows[r].resize(st.fields.len(), String::new());
                                        ui.add_sized([110.0, 20.0], egui::TextEdit::singleline(&mut st.rows[r][i]));
                                    }
                                }
                                ui.end_row();
                            }
                        });
                    });
                    ui.horizontal(|ui| {
                        if ui.button("Añadir registro").clicked() {
                            let at = (st.at + 1).min(st.rows.len());
                            st.rows.insert(at, vec![String::new(); st.fields.len()]);
                            st.at = at;
                        }
                        if ui.add_enabled(!st.rows.is_empty(), egui::Button::new("Quitar registro")).tip("Quita el registro elegido").clicked() && st.at < st.rows.len() {
                            st.rows.remove(st.at);
                            st.at = st.at.min(st.rows.len().saturating_sub(1));
                        }
                    });
                    ui.add_space(6.0);
                    if crate::dialogs_ui::primary_tip(ui, &pal, "Combinar en un documento nuevo", "Un Lienzo por registro, con sus campos rellenos, sus imágenes en sus marcos y sus códigos; luego imprímelo o expórtalo a PDF.") {
                        make = true;
                    }
                }
                ui.add_space(4.0);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Cerrar").clicked() {
                        close = true;
                    }
                });
            });
        });
        if close {
            st.open = false;
        }
        self.merge = st;
        if pick_file {
            self.ask_file(crate::app::FileWhat::MergeData);
        }
        if save_file {
            if let Some(p) = crate::fileio::pick_save("datos", "csv") {
                let now = self.graph.now;
                match std::fs::write(&p, self.merge.to_csv()) {
                    Ok(()) => {
                        self.merge.path = Some(p);
                        self.notify("Datos guardados.", now);
                    }
                    Err(e) => self.notify(format!("No se pudieron guardar los datos: {e}"), now),
                }
            }
        }
        if pick_folder {
            if let Some(p) = crate::fileio::pick_dir("Carpeta de imágenes") {
                self.merge.folder = Some(p);
            }
        }
        if let Some(i) = insert {
            self.insert_merge_field(i);
        }
        if make {
            self.merge_into_new();
        }
    }

    /// The data file chosen: read its fields and records.
    pub(crate) fn merge_load(&mut self, path: &std::path::Path) {
        let read = std::fs::read(path).map_err(|e| e.to_string()).map(|b| String::from_utf8_lossy(&b).to_string());
        match read.and_then(|t| parse_table(&t)) {
            Ok((fields, rows)) => {
                // Columns of picture file names are taken as pictures.
                let specs = (0..fields.len())
                    .map(|i| {
                        let pics = rows.iter().filter(|r| r.get(i).is_some_and(|v| [".jpg", ".jpeg", ".png", ".tif", ".tiff", ".webp", ".gif", ".bmp"].iter().any(|e| v.to_lowercase().ends_with(e)))).count();
                        FieldSpec { kind: if pics > 0 && pics * 2 >= rows.len() { FieldKind::Picture } else { FieldKind::Text }, seed: i as u64 + 1, ..Default::default() }
                    })
                    .collect();
                self.merge.fields = fields;
                self.merge.rows = rows;
                self.merge.specs = specs;
                self.merge.at = 0;
                self.merge.error = None;
                self.merge.path = Some(path.to_path_buf());
            }
            Err(e) => self.merge.error = Some(format!("No se pudo leer: {e}")),
        }
    }

    /// A field put in the document: its name in the text being typed (or at the end of the chosen
    /// text); a picture field makes the chosen shape its frame; a QR field places a code.
    fn insert_merge_field(&mut self, i: usize) {
        let Some(f) = self.merge.fields.get(i).cloned() else { return };
        let kind = self.merge.spec(i).kind;
        let now = self.graph.now;
        let token = format!("«{f}»");
        match kind {
            FieldKind::Picture => {
                let Some(id) = self.tab().and_then(|t| t.first_selected()).filter(|n| matches!(n.kind, Kind::Shape(_))).map(|n| n.id) else {
                    self.notify("Elige primero la forma que hará de marco de la imagen.", now);
                    return;
                };
                self.edit("Marco de imagen del campo", |t| {
                    if let Some(n) = t.doc.get_mut(id) {
                        n.name = token.clone();
                        if let Kind::Shape(s) = &mut n.kind {
                            s.frame = true;
                        }
                    }
                });
                self.notify(format!("La forma elegida es el marco de {token}: en cada Lienzo llevará la imagen de su registro."), now);
            }
            FieldKind::Qr => {
                let value = self.merge.record(self.merge.at).get(i).cloned().filter(|v| !v.is_empty()).unwrap_or_else(|| f.clone());
                let mut code = crate::codes::Code::new(crate::codes::CodeKind::Qr);
                code.data = value.clone();
                code.fields = vec![value];
                let Some((page, p)) = self.tab().map(|t| self.page_point(t, self.canvas_rect.center())) else { return };
                let b = code.outline(&self.fonts);
                let (w, h) = (b.w, b.h);
                self.edit("Insertar campo QR", |t| {
                    let id = t.doc.new_id();
                    let node = Node::new(id, &token, Kind::Shape(ShapeData { geom: Geom::Code(Box::new(code)), fill: Paint::Solid(Rgba::BLACK), stroke: StrokeStyle::default(), xf: Xf::translate(p.x - w / 2.0, p.y - h / 2.0), frame: false }));
                    t.insert(page, node);
                    t.sel = vec![id];
                });
            }
            _ => self.insert_field(&f),
        }
    }

    /// The file of a picture named in the data: in the pictures folder (or the data's), with or
    /// without its extension.
    fn merge_picture(&self, name: &str) -> Option<std::path::PathBuf> {
        let name = name.trim();
        if name.is_empty() {
            return None;
        }
        let p = std::path::Path::new(name);
        if p.is_absolute() && p.exists() {
            return Some(p.to_path_buf());
        }
        let dir = self.merge.folder.clone().or_else(|| self.merge.path.as_ref().and_then(|d| d.parent().map(|x| x.to_path_buf())))?;
        let direct = dir.join(name);
        if direct.exists() {
            return Some(direct);
        }
        ["jpg", "jpeg", "png", "tif", "tiff", "webp", "gif", "bmp"].iter().chain(crate::imgformats::READ_EXTS).map(|e| dir.join(format!("{name}.{e}"))).find(|c| c.exists())
    }

    /// A new document: the current page once per record, its fields filled, its pictures in
    /// their frames and its codes made from the record.
    fn merge_into_new(&mut self) {
        let Some(tab) = self.tab() else { return };
        let fields = self.merge.fields.clone();
        let specs: Vec<FieldSpec> = (0..fields.len()).map(|i| self.merge.spec(i)).collect();
        let records: Vec<Vec<String>> = (0..self.merge.rows.len()).map(|r| self.merge.record(r)).collect();
        let page = tab.page;
        let mut doc = tab.doc.clone();
        let Some(src) = doc.pages.get(page).cloned() else { return };
        let mut pictures: std::collections::HashMap<std::path::PathBuf, Option<std::sync::Arc<tiny_skia::Pixmap>>> = std::collections::HashMap::new();
        let mut missing = 0usize;
        let mut pages = vec![];
        for row in &records {
            let mut p = src.clone();
            let mut next = doc.next_id + 1;
            p.id = next;
            next += 1;
            for l in &mut p.layers {
                l.reassign_ids(&mut next);
            }
            doc.next_id = next;
            // Each copy's texts get stories of their own, filled with the record.
            let mut frames: Vec<(u64, u64)> = vec![];
            for l in &p.layers {
                l.walk(&mut |n| {
                    if let Kind::Text(td) = &n.kind {
                        frames.push((n.id, td.story));
                    }
                });
            }
            let mut map: std::collections::HashMap<u64, u64> = std::collections::HashMap::new();
            for (_, sid) in &frames {
                if map.contains_key(sid) {
                    continue;
                }
                if let Some(s) = doc.stories.iter().find(|s| s.id == *sid).cloned() {
                    let nid = doc.new_id();
                    let mut ns = Story { id: nid, ..s };
                    ns.frames.clear();
                    fill_story(&mut ns, &fields, row);
                    doc.stories.push(ns);
                    map.insert(*sid, nid);
                }
            }
            // Pictures for the frames named after picture fields.
            let mut pics: Vec<(u64, usize)> = vec![];
            for l in &p.layers {
                l.walk(&mut |n| {
                    if let Some(i) = fields.iter().position(|f| n.name == format!("«{f}»")) {
                        if specs[i].kind == FieldKind::Picture && matches!(n.kind, Kind::Shape(_)) {
                            pics.push((n.id, i));
                        }
                    }
                });
            }
            let mut loaded: Vec<(u64, usize, Option<std::sync::Arc<tiny_skia::Pixmap>>)> = vec![];
            for (id, i) in pics {
                let file = self.merge_picture(row.get(i).map(String::as_str).unwrap_or(""));
                let pm = file.and_then(|f| pictures.entry(f.clone()).or_insert_with(|| crate::fileio::load_image(&f).ok().map(std::sync::Arc::new)).clone());
                if pm.is_none() {
                    missing += 1;
                }
                loaded.push((id, i, pm));
            }
            let mut fresh_ids: Vec<u64> = (0..loaded.len()).map(|_| doc.new_id()).collect();
            for l in &mut p.layers {
                l.walk_mut(&mut |n| {
                    let id = n.id;
                    if let Kind::Text(td) = &mut n.kind {
                        if let Some(nid) = map.get(&td.story) {
                            td.story = *nid;
                            if let Some(s) = doc.stories.iter_mut().find(|s| s.id == *nid) {
                                s.frames.push(id);
                            }
                        }
                    }
                    // A code named after a field: its data is the record's.
                    if let Some(i) = fields.iter().position(|f| n.name == format!("«{f}»")) {
                        if let Kind::Shape(ShapeData { geom: Geom::Code(c), .. }) = &mut n.kind {
                            c.data = row.get(i).cloned().unwrap_or_default();
                            c.fields = vec![c.data.clone()];
                            c.content = 0;
                            c.built = None;
                        }
                    }
                    if let Some((_, i, Some(pm))) = loaded.iter().find(|(fid, _, _)| *fid == id) {
                        if let Some(fb) = n.page_bounds() {
                            let xf = fit_picture(pm, fb, specs[*i].fit);
                            let pid = fresh_ids.pop().unwrap_or(0);
                            n.children = vec![Node::new(pid, &fields[*i], Kind::Pixel(PixelData { raster: Raster(pm.clone()), xf: Xf::from(xf), source: None }))];
                            if let Kind::Shape(s) = &mut n.kind {
                                s.frame = true;
                            }
                        }
                    }
                });
            }
            pages.push(p);
        }
        doc.pages = pages;
        doc.title = format!("{} (combinado)", doc.title);
        let n = records.len();
        let mut t = crate::app::DocTab::new(doc, None);
        t.need_fit = true;
        self.docs.push(t);
        self.active = self.docs.len() - 1;
        let now = self.graph.now;
        if missing > 0 {
            self.notify(format!("Documento combinado: {n} Lienzos; {missing} imágenes no se encontraron en la carpeta."), now);
        } else {
            self.notify(format!("Documento combinado: {n} Lienzos, uno por registro."), now);
        }
    }
}
