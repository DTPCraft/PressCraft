//! «Combinar datos» (CorelDRAW's print merge, TraceDraw's data merge): a table of records (a CSV
//! or TSV file whose first row names the fields) merged into the document. Fields are written in
//! any text as «Nombre» (the field's name between angle quotes); the card inserts them where the
//! text is being typed (or at the end of the chosen text), shows a record in the document to
//! check it, and makes a new document with the page repeated once per record, each with its
//! record's values in its fields — ready to print or export.

use crate::app::App;
use crate::model::*;
use eframe::egui::{self, RichText, Vec2};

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
    /// A table anchored in a text: after the paragraph being typed in (or at the end of the chosen
    /// text frame's story), as wide as the frame's column; it moves with the text and flows on
    /// to the next linked frame. It's an ordinary table: choose it and edit it as in Board.
    pub(crate) fn table_in_text(&mut self) {
        let Some(tab) = self.tab() else { return };
        let (frame, story, after) = match &tab.text {
            Some(te) => (te.node, te.story, Some(te.caret.0)),
            None => match tab.first_selected().map(|n| (n.id, &n.kind)) {
                Some((id, Kind::Text(t))) => (id, t.story, None),
                _ => {
                    let now = self.graph.now;
                    self.notify("Escribe en una caja de texto (o elígela) para insertar en ella una tabla.", now);
                    return;
                }
            },
        };
        let Some(Kind::Text(td)) = tab.doc.get(frame).map(|n| n.kind.clone()) else { return };
        let page = tab.doc.find(frame).map(|p| p.page).unwrap_or(tab.page);
        let cols = crate::compose::frame_columns(&td);
        let width = cols.first().map(|c| (c.1 - c.0).max(40.0)).unwrap_or(td.w.max(40.0));
        let style = tab.doc.story(story).and_then(|s| s.paras.first()).map(|p| (p.style.clone(), p.fmt.clone(), p.runs.first().map(|r| r.fmt.clone()).unwrap_or_default()));
        self.edit("Tabla en el texto", |t| {
            let id = t.doc.new_id();
            let mut tb = TableData::new(width, 3.0 * 22.0, 3, 3);
            tb.header = true;
            // It goes on row by row in the next linked frame when it doesn't fit.
            tb.keep_whole = false;
            let node = Node::new(id, "Tabla en el texto", Kind::Shape(ShapeData { geom: Geom::Table(Box::new(tb)), fill: Paint::None, stroke: StrokeStyle::default(), xf: td.xf, frame: false }));
            t.insert(page, node);
            if let Some(st) = t.doc.stories.iter_mut().find(|s| s.id == story) {
                let (pstyle, pf, cf) = style.clone().unwrap_or_default();
                let mut p = Para::new("", if pstyle.is_empty() { "[Párrafo básico]" } else { &pstyle }, cf, ParaFmt { space_before: 4.0, space_after: 6.0, ..pf });
                p.anchor = Some(id);
                let at = after.map(|i| (i + 1).min(st.paras.len())).unwrap_or(st.paras.len());
                st.paras.insert(at, p);
            }
            t.sel = vec![id];
            t.text = None;
        });
        let now = self.graph.now;
        self.notify("La tabla va con el texto y sigue fila a fila en la caja enlazada siguiente si no cabe (con su encabezado otra vez): elige cualquier parte y edítala como en Board.", now);
    }

    /// The «Combinar datos» card, while it's open.
    pub(crate) fn merge_window(&mut self, ctx: &egui::Context) {
        if !self.merge.open {
            return;
        }
        let pal = self.pal;
        let mut st = self.merge.clone();
        let mut pick_file = false;
        let mut insert: Option<String> = None;
        let mut make = false;
        let mut close = false;
        egui::Window::new("Combinar datos").collapsible(false).resizable(false).default_width(320.0).show(ctx, |ui| {
            ui.set_width(320.0);
            ui.label(RichText::new("Los campos se escriben en cualquier texto entre comillas angulares, como «Nombre». Cada registro hace una copia de la página con sus datos.").size(11.0).color(pal.muted));
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if crate::dialogs_ui::primary(ui, &pal, "Elegir datos (CSV)…") {
                    pick_file = true;
                }
                if let Some(p) = &st.path {
                    ui.label(RichText::new(p.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default()).size(11.0).color(pal.muted));
                }
            });
            if let Some(e) = &st.error {
                ui.label(RichText::new(e).size(11.0).color(pal.accent));
            }
            if !st.fields.is_empty() {
                crate::theme::section_title(ui, &pal, &format!("{} campos · {} registros", st.fields.len(), st.rows.len()));
                ui.horizontal_wrapped(|ui| {
                    for f in &st.fields {
                        if ui.button(format!("«{f}»")).on_hover_text("Insertarlo donde escribes (o al final del texto elegido)").clicked() {
                            insert = Some(f.clone());
                        }
                    }
                });
                ui.add_space(4.0);
                crate::theme::section_title(ui, &pal, "Registro");
                ui.horizontal(|ui| {
                    if ui.add_enabled(st.at > 0, egui::Button::new("◀")).clicked() {
                        st.at -= 1;
                    }
                    let mut n = st.at + 1;
                    let max = st.rows.len().max(1);
                    if ui.add(egui::DragValue::new(&mut n).range(1..=max)).changed() {
                        st.at = n - 1;
                    }
                    ui.label(format!("de {max}"));
                    if ui.add_enabled(st.at + 1 < st.rows.len(), egui::Button::new("▶")).clicked() {
                        st.at += 1;
                    }
                });
                if let Some(row) = st.rows.get(st.at) {
                    egui::Grid::new("merge-record").num_columns(2).spacing([8.0, 3.0]).show(ui, |ui| {
                        for (i, f) in st.fields.iter().enumerate().take(12) {
                            ui.label(RichText::new(f).size(11.0).color(pal.muted));
                            ui.label(RichText::new(row.get(i).cloned().unwrap_or_default()).size(12.0));
                            ui.end_row();
                        }
                    });
                }
                ui.add_space(6.0);
                if crate::dialogs_ui::primary(ui, &pal, "Combinar en un documento nuevo") {
                    make = true;
                }
                ui.label(RichText::new("Una página por registro, con todos sus campos rellenos; luego imprímelo o expórtalo a PDF.").size(11.0).color(pal.muted));
            }
            ui.add_space(4.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Cerrar").clicked() {
                    close = true;
                }
            });
            let _ = Vec2::ZERO;
        });
        if close {
            st.open = false;
        }
        self.merge = st;
        if pick_file {
            self.ask_file(crate::app::FileWhat::MergeData);
        }
        if let Some(f) = insert {
            self.insert_field(&f);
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
                self.merge.fields = fields;
                self.merge.rows = rows;
                self.merge.at = 0;
                self.merge.error = None;
                self.merge.path = Some(path.to_path_buf());
            }
            Err(e) => self.merge.error = Some(format!("No se pudo leer: {e}")),
        }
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

    /// A new document: the current page once per record, its fields filled.
    fn merge_into_new(&mut self) {
        let Some(tab) = self.tab() else { return };
        let (fields, rows) = (self.merge.fields.clone(), self.merge.rows.clone());
        let page = tab.page;
        let mut doc = tab.doc.clone();
        let Some(src) = doc.pages.get(page).cloned() else { return };
        let mut pages = vec![];
        for row in &rows {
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
                });
            }
            pages.push(p);
        }
        doc.pages = pages;
        doc.title = format!("{} (combinado)", doc.title);
        let mut t = crate::app::DocTab::new(doc, None);
        t.need_fit = true;
        self.docs.push(t);
        self.active = self.docs.len() - 1;
        let now = self.graph.now;
        self.notify(format!("Documento combinado: {} páginas, una por registro.", rows.len()), now);
    }
}
