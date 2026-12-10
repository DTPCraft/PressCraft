//! Texto ▸ Revisión's spelling tools (LibreOffice's and OnlyOffice's, in Pixelmator's look):
//! spelling with suggestions, automatic checking (a wavy line under the words not in the
//! dictionary, only on the Lienzo), synonyms, the text's language, autocorrect while typing and
//! autotext. The dictionaries are the Hunspell ones installed with LibreOffice, ONLYOFFICE or the
//! system, or put in PressCraft's own folder (spell.rs finds them).

use crate::app::App;
use crate::dialogs_ui::{primary, secondary};
use crate::model::*;
use crate::spell::{AutoCorrect, AutoText, Checker, Meaning, Thesaurus};
use crate::theme::Tip;
use eframe::egui::{self, Color32, Pos2, RichText, Stroke, Vec2};
use std::collections::HashMap;

/// The language text without a language of its own is checked in.
const DEFAULT_LANG: &str = "es_ES";

/// What Revisión keeps between uses: the checker with its loaded dictionaries, the thesauri,
/// autocorrect, autotext, and the words found wrong in each paragraph (for the wavy lines).
#[derive(Default)]
pub struct Review {
    checker: Option<Checker>,
    thesauri: HashMap<String, Option<Thesaurus>>,
    autocorrect: Option<AutoCorrect>,
    autotext: Option<AutoText>,
    /// (story, paragraph) → (its text's digest, language, wrong words as char ranges).
    wrong: HashMap<(u64, usize), (u64, String, Vec<(usize, usize)>)>,
}

impl Review {
    pub fn checker(&mut self) -> &mut Checker {
        self.checker.get_or_insert_with(|| {
            let mut c = Checker::new();
            c.set_personal(crate::spell::load_personal());
            c
        })
    }
    pub fn autocorrect(&mut self) -> &AutoCorrect {
        self.autocorrect.get_or_insert_with(crate::spell::load_autocorrect)
    }
    fn autotext(&mut self) -> &AutoText {
        self.autotext.get_or_insert_with(AutoText::load)
    }
    fn thesaurus(&mut self, lang: &str) -> Option<&Thesaurus> {
        let code = self.checker().resolve(lang).unwrap_or_else(|| lang.to_string());
        if !self.thesauri.contains_key(&code) {
            let files = self.checker().dictionaries().iter().find(|d| d.lang == code).and_then(|d| d.thesaurus.clone());
            let t = files.and_then(|(idx, dat)| Thesaurus::load(&idx, &dat).ok());
            self.thesauri.insert(code.clone(), t);
        }
        self.thesauri.get(&code).and_then(|t| t.as_ref())
    }
    /// The words found wrong in a paragraph, as char ranges (checked again when it changes).
    fn wrong_in(&mut self, story: u64, para: usize, p: &Para) -> Vec<(usize, usize)> {
        let lang = lang_of(p);
        let digest = digest(&p.text);
        if let Some((d, l, w)) = self.wrong.get(&(story, para)) {
            if *d == digest && *l == lang {
                return w.clone();
            }
        }
        let text = p.text.clone();
        let ranges = self.checker().check_text(&lang, &text);
        let chars = byte_to_char(&text, &ranges);
        if self.wrong.len() > 20_000 {
            self.wrong.clear();
        }
        self.wrong.insert((story, para), (digest, lang, chars.clone()));
        chars
    }
    /// After the dictionaries changed (a word added or ignored): everything checked again.
    fn forget(&mut self) {
        self.wrong.clear();
    }
}

fn digest(s: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    s.hash(&mut h);
    h.finish()
}

/// A paragraph's language: its first letters' (empty: the default one).
fn lang_of(p: &Para) -> String {
    p.runs.iter().map(|r| r.fmt.lang.trim()).find(|l| !l.is_empty()).map(|l| l.replace('-', "_")).unwrap_or_else(|| DEFAULT_LANG.to_string())
}

/// Byte ranges of a text as char ranges.
fn byte_to_char(text: &str, ranges: &[(usize, usize)]) -> Vec<(usize, usize)> {
    ranges.iter().map(|(a, b)| (text[..(*a).min(text.len())].chars().count(), text[..(*b).min(text.len())].chars().count())).collect()
}

/// Revisión's windows.
pub enum ReviewDialog {
    /// Spelling: the word not in the dictionary (story, paragraph, its chars), its suggestions,
    /// the replacement, and where the search goes on from; `done` when the text is checked.
    Spelling { story: u64, para: usize, range: (usize, usize), word: String, sugg: Vec<String>, replace: String, lang: String, done: bool },
    /// Synonyms of the word at the caret (paragraph and chars) and the one chosen.
    Thesaurus { story: u64, para: usize, range: (usize, usize), word: String, meanings: Vec<Meaning>, replace: String },
    /// The language of the selection (0), the paragraph (1) or all the text (2).
    Language { scope: u8, lang: String },
    AutoCorrect { ac: Box<AutoCorrect>, from: String, to: String },
    AutoText { at: Box<AutoText>, pick: usize },
}

impl ReviewDialog {
    pub fn title(&self) -> String {
        match self {
            ReviewDialog::Spelling { lang, .. } => format!("Ortografía: {}", crate::spell::display_name(lang)),
            ReviewDialog::Thesaurus { .. } => "Sinónimos".into(),
            ReviewDialog::Language { scope, .. } => ["Idioma de la selección", "Idioma del párrafo", "Idioma de todo el texto"][(*scope as usize).min(2)].into(),
            ReviewDialog::AutoCorrect { .. } => "Corrección automática".into(),
            ReviewDialog::AutoText { .. } => "Texto automático".into(),
        }
    }
}

/// Revisión's spelling commands (Texto ▸ Revisión): 30 spelling, 31 automatic checking on or
/// off, 32 synonyms, 33–35 the language of the selection, the paragraph or all the text,
/// 37 autocorrect, 38 autotext.
pub fn action(app: &mut App, k: u8, now: f64) {
    use crate::dialogs::Dialog;
    match k {
        30 => {
            let from = app.tab().and_then(|t| t.text.as_ref().map(|te| (te.story, te.range().0)));
            match next_wrong(app, from) {
                Some(d) => app.dialog = Some(Dialog::Review(Box::new(d))),
                None => {
                    if app.review.checker().dictionaries().is_empty() {
                        app.notify("No hay diccionarios: instala LibreOffice u ONLYOFFICE, o pon diccionarios Hunspell (.aff y .dic) en la carpeta de PressCraft.", now);
                    } else {
                        app.notify("La revisión ortográfica ha terminado: no hay errores.", now);
                    }
                }
            }
        }
        31 => {
            app.settings.auto_spell = !app.settings.auto_spell;
            app.settings.save();
            if let Some(t) = app.tab_mut() {
                t.touch();
            }
        }
        32 => {
            let Some((story, para, range, word, lang)) = word_at_caret(app) else {
                app.notify("Pon el cursor en una palabra para buscar sus sinónimos.", now);
                return;
            };
            let meanings = app.review.thesaurus(&lang).map(|t| t.lookup(&word)).unwrap_or_default();
            let replace = meanings.first().and_then(|m| m.synonyms.first().cloned()).unwrap_or_default();
            app.dialog = Some(Dialog::Review(Box::new(ReviewDialog::Thesaurus { story, para, range, word, meanings, replace })));
        }
        33..=35 => {
            let lang = app.tab().and_then(|t| t.text.as_ref().and_then(|te| t.doc.story(te.story).and_then(|s| s.paras.get(te.caret.0)).map(lang_of))).unwrap_or_else(|| DEFAULT_LANG.to_string());
            app.dialog = Some(Dialog::Review(Box::new(ReviewDialog::Language { scope: k - 33, lang })));
        }
        37 => {
            let ac = app.review.autocorrect().clone();
            app.dialog = Some(Dialog::Review(Box::new(ReviewDialog::AutoCorrect { ac: Box::new(ac), from: String::new(), to: String::new() })));
        }
        38 => {
            let at = app.review.autotext().clone();
            app.dialog = Some(Dialog::Review(Box::new(ReviewDialog::AutoText { at: Box::new(at), pick: 0 })));
        }
        _ => {}
    }
}

/// The next word not in the dictionary from `from` (a story and a place in it; the start of the
/// document otherwise), through the document's stories in order.
fn next_wrong(app: &mut App, from: Option<(u64, (usize, usize))>) -> Option<ReviewDialog> {
    let stories: Vec<(u64, Vec<Para>)> = app.tab()?.doc.stories.iter().map(|s| (s.id, s.paras.clone())).collect();
    let start = from.and_then(|(sid, _)| stories.iter().position(|(id, _)| *id == sid)).unwrap_or(0);
    let order: Vec<usize> = (start..stories.len()).chain(0..start).collect();
    for (k, si) in order.iter().enumerate() {
        let (sid, paras) = &stories[*si];
        for (pi, p) in paras.iter().enumerate() {
            // In the first story, from the caret on.
            let after = match (k, from) {
                (0, Some((_, (fp, fc)))) => {
                    if pi < fp {
                        continue;
                    }
                    if pi == fp {
                        fc
                    } else {
                        0
                    }
                }
                _ => 0,
            };
            let wrong = app.review.wrong_in(*sid, pi, p);
            if let Some(&(a, b)) = wrong.iter().find(|(a, _)| *a >= after) {
                let word: String = p.text.chars().skip(a).take(b - a).collect();
                let lang = lang_of(p);
                let sugg = app.review.checker().suggest(&lang, &word, 8);
                let replace = sugg.first().cloned().unwrap_or_else(|| word.clone());
                // The word chosen in the text, so it shows where it is.
                if let Some(t) = app.tab_mut() {
                    let node = t.doc.story(*sid).and_then(|s| s.frames.first().copied());
                    if let Some(node) = node {
                        t.text = Some(crate::app::TextEdit { node, story: *sid, caret: (pi, b), anchor: (pi, a) });
                    }
                }
                return Some(ReviewDialog::Spelling { story: *sid, para: pi, range: (a, b), word, sugg, replace, lang, done: false });
            }
        }
    }
    None
}

/// The word at the caret (or chosen): its story, paragraph, chars, text and language.
fn word_at_caret(app: &App) -> Option<(u64, usize, (usize, usize), String, String)> {
    let tab = app.tab()?;
    let te = tab.text.as_ref()?;
    let p = tab.doc.story(te.story)?.paras.get(te.caret.0)?;
    let chars: Vec<char> = p.text.chars().collect();
    let (a, b) = if te.has_sel() && te.caret.0 == te.anchor.0 {
        let (x, y) = te.range();
        (x.1, y.1)
    } else {
        let mut a = te.caret.1.min(chars.len());
        while a > 0 && chars[a - 1].is_alphanumeric() {
            a -= 1;
        }
        let mut b = te.caret.1.min(chars.len());
        while b < chars.len() && chars[b].is_alphanumeric() {
            b += 1;
        }
        (a, b)
    };
    if a >= b {
        return None;
    }
    Some((te.story, te.caret.0, (a, b), chars[a..b].iter().collect(), lang_of(p)))
}

/// Replaces chars `range` of a paragraph with `with` (in the format of its first letter).
fn replace_word(app: &mut App, story: u64, para: usize, range: (usize, usize), with: &str, label: &str) {
    let with = with.to_string();
    app.edit(label, |t| {
        if let Some(p) = t.doc.story_mut(story).and_then(|s| s.paras.get_mut(para)) {
            let fmt = p.fmt_at(range.0).clone();
            p.delete(range.0, range.1);
            p.insert(range.0, &with, fmt);
        }
        if let Some(te) = t.text.as_mut().filter(|te| te.story == story) {
            let end = range.0 + with.chars().count();
            te.caret = (para, end);
            te.anchor = (para, end);
        }
    });
}

impl App {
    /// Revisión's windows; true when the window should close.
    pub(crate) fn review_dialog(&mut self, ui: &mut egui::Ui, d: &mut ReviewDialog, escape: bool) -> bool {
        let pal = self.pal;
        let now = ui.ctx().input(|i| i.time);
        let mut close = escape;
        let mut next: Option<Option<ReviewDialog>> = None;
        match d {
            ReviewDialog::Spelling { story, para, range, word, sugg, replace, lang, done } => {
                ui.set_width(470.0);
                if *done {
                    ui.label("La revisión ortográfica ha terminado.");
                    ui.add_space(10.0);
                    if primary(ui, &pal, "Cerrar") {
                        close = true;
                    }
                    return close;
                }
                // The word in its sentence.
                let text: String = self.tab().and_then(|t| t.doc.story(*story)).and_then(|s| s.paras.get(*para)).map(|p| p.text.clone()).unwrap_or_default();
                let chars: Vec<char> = text.chars().collect();
                let from = range.0.saturating_sub(60);
                let to = (range.1 + 60).min(chars.len());
                ui.label(RichText::new("No está en el diccionario").size(11.0).color(pal.muted));
                egui::Frame::new().fill(pal.field).corner_radius(8).inner_margin(egui::Margin::same(10)).show(ui, |ui| {
                    ui.set_width(450.0);
                    let mut job = egui::text::LayoutJob::default();
                    let normal = egui::TextFormat { font_id: egui::FontId::proportional(13.0), color: pal.ink, ..Default::default() };
                    let bad = egui::TextFormat { font_id: egui::FontId::proportional(13.0), color: Color32::from_rgb(0xE5, 0x3E, 0x3E), underline: Stroke::new(1.5, Color32::from_rgb(0xE5, 0x3E, 0x3E)), ..Default::default() };
                    let clean = |s: &[char]| s.iter().filter(|c| note_of(**c).is_none() && index_of(**c).is_none()).collect::<String>();
                    job.append(&format!("{}{}", if from > 0 { "…" } else { "" }, clean(&chars[from..range.0])), 0.0, normal.clone());
                    job.append(&clean(&chars[range.0..range.1.min(chars.len())]), 0.0, bad);
                    job.append(&format!("{}{}", clean(&chars[range.1.min(chars.len())..to]), if to < chars.len() { "…" } else { "" }), 0.0, normal);
                    job.wrap.max_width = 440.0;
                    ui.label(job);
                });
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Cambiar por").size(12.0));
                    ui.add(egui::TextEdit::singleline(replace).desired_width(300.0));
                });
                ui.label(RichText::new("Sugerencias").size(11.0).color(pal.muted));
                egui::ScrollArea::vertical().max_height(150.0).auto_shrink([false, true]).show(ui, |ui| {
                    if sugg.is_empty() {
                        ui.label(RichText::new("(sin sugerencias)").color(pal.muted));
                    }
                    for s in sugg.iter() {
                        let on = replace == s;
                        let r = ui.selectable_label(on, s);
                        if r.clicked() {
                            *replace = s.clone();
                        }
                        if r.double_clicked() {
                            let (sid, pi, rg, with) = (*story, *para, *range, s.clone());
                            replace_word(self, sid, pi, rg, &with, "Corregir ortografía");
                            next = Some(next_wrong(self, Some((sid, (pi, rg.0 + with.chars().count())))));
                        }
                    }
                });
                ui.add_space(8.0);
                let (sid, pi, rg, w) = (*story, *para, *range, word.clone());
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Ignorar una vez").clicked() {
                        next = Some(next_wrong(self, Some((sid, (pi, rg.1)))));
                    }
                    if ui.button("Ignorar todo").tip("Esta palabra no se marca más en esta sesión").clicked() {
                        self.review.checker().ignore_word(&w);
                        self.review.forget();
                        next = Some(next_wrong(self, Some((sid, (pi, rg.1)))));
                    }
                    if ui.button("Añadir al diccionario").tip("Al diccionario personal (para todos los idiomas)").clicked() {
                        self.review.checker().add_word(&w);
                        let words = self.review.checker().personal().to_vec();
                        let _ = crate::spell::save_personal(&words);
                        self.review.forget();
                        next = Some(next_wrong(self, Some((sid, (pi, rg.1)))));
                    }
                });
                ui.add_space(4.0);
                let with = replace.clone();
                ui.horizontal(|ui| {
                    if secondary(ui, "Cerrar") {
                        close = true;
                    }
                    if ui.button("Corregir todo").tip("Cambia la palabra en todo el documento").clicked() && !with.is_empty() {
                        let (wd, rp) = (w.clone(), with.clone());
                        self.edit("Corregir todo", |t| {
                            for s in &mut t.doc.stories {
                                for p in &mut s.paras {
                                    let chars: Vec<char> = p.text.chars().collect();
                                    let wc: Vec<char> = wd.chars().collect();
                                    let mut i = 0;
                                    let mut spots = vec![];
                                    while i + wc.len() <= chars.len() {
                                        let whole = (i == 0 || !chars[i - 1].is_alphanumeric()) && (i + wc.len() == chars.len() || !chars[i + wc.len()].is_alphanumeric());
                                        if whole && chars[i..i + wc.len()] == wc[..] {
                                            spots.push(i);
                                            i += wc.len();
                                        } else {
                                            i += 1;
                                        }
                                    }
                                    for at in spots.into_iter().rev() {
                                        let fmt = p.fmt_at(at).clone();
                                        p.delete(at, at + wc.len());
                                        p.insert(at, &rp, fmt);
                                    }
                                }
                            }
                        });
                        self.review.forget();
                        next = Some(next_wrong(self, Some((sid, (pi, rg.0)))));
                    }
                    if primary(ui, &pal, "Corregir") && !with.is_empty() {
                        replace_word(self, sid, pi, rg, &with, "Corregir ortografía");
                        next = Some(next_wrong(self, Some((sid, (pi, rg.0 + with.chars().count())))));
                    }
                });
                if let Some(n) = next.take() {
                    match n {
                        Some(n) => *d = n,
                        None => *done = true,
                    }
                }
            }
            ReviewDialog::Thesaurus { story, para, range, word, meanings, replace } => {
                ui.set_width(440.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Palabra").size(12.0));
                    ui.label(RichText::new(word.as_str()).font(crate::theme::semibold(13.0)));
                });
                ui.add_space(4.0);
                egui::ScrollArea::vertical().max_height(260.0).auto_shrink([false, true]).show(ui, |ui| {
                    if meanings.is_empty() {
                        ui.label(RichText::new("No hay sinónimos de esta palabra en el diccionario de sinónimos.").color(pal.muted));
                    }
                    for (i, m) in meanings.iter().enumerate() {
                        ui.label(RichText::new(if m.pos.is_empty() { format!("Significado {}", i + 1) } else { m.pos.clone() }).size(11.0).color(pal.muted));
                        ui.horizontal_wrapped(|ui| {
                            for (s, k) in m.synonyms.iter().zip(m.kinds.iter()) {
                                let label = if k.label().is_empty() { s.clone() } else { format!("{s} ({})", k.label()) };
                                if ui.selectable_label(replace == s, label).clicked() {
                                    *replace = s.clone();
                                }
                            }
                        });
                    }
                });
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Reemplazar por").size(12.0));
                    ui.add(egui::TextEdit::singleline(replace).desired_width(260.0));
                });
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if secondary(ui, "Cerrar") {
                        close = true;
                    }
                    if primary(ui, &pal, "Reemplazar") && !replace.trim().is_empty() {
                        let (sid, pi, rg, with) = (*story, *para, *range, replace.trim().to_string());
                        replace_word(self, sid, pi, rg, &with, "Sinónimo");
                        close = true;
                    }
                });
            }
            ReviewDialog::Language { scope, lang } => {
                ui.set_width(380.0);
                let dicts: Vec<(String, String)> = self.review.checker().dictionaries().iter().map(|d| (d.lang.clone(), d.name.clone())).collect();
                let shown = if lang.is_empty() { "Ninguno (no revisar)".to_string() } else { crate::spell::display_name(lang) };
                ui.horizontal(|ui| {
                    ui.label("Idioma");
                    crate::theme::combo("review-lang").width(260.0).selected_text(shown).show_ui(ui, |ui| {
                        ui.selectable_value(lang, String::new(), "Ninguno (no revisar)");
                        for (code, name) in &dicts {
                            ui.selectable_value(lang, code.clone(), name);
                        }
                    });
                });
                if dicts.is_empty() {
                    ui.label(RichText::new("No hay diccionarios instalados.").size(11.0).color(pal.muted));
                }
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if secondary(ui, "Cancelar") {
                        close = true;
                    }
                    if primary(ui, &pal, "Aceptar") {
                        let l = lang.clone();
                        match scope {
                            0 => self.format_text("Idioma", &|f| f.lang = l.clone()),
                            1 => {
                                let targets = self.target_paras();
                                self.edit("Idioma del párrafo", |t| {
                                    for (sid, paras) in &targets {
                                        if let Some(s) = t.doc.story_mut(*sid) {
                                            for pi in paras {
                                                if let Some(p) = s.paras.get_mut(*pi) {
                                                    let n = p.len();
                                                    p.format_range(0, n.max(1), &|f| f.lang = l.clone());
                                                }
                                            }
                                        }
                                    }
                                });
                            }
                            _ => {
                                self.edit("Idioma del texto", |t| {
                                    for s in &mut t.doc.stories {
                                        for p in &mut s.paras {
                                            for r in &mut p.runs {
                                                r.fmt.lang = l.clone();
                                            }
                                        }
                                    }
                                });
                            }
                        }
                        self.review.forget();
                        close = true;
                    }
                });
            }
            ReviewDialog::AutoCorrect { ac, from, to } => {
                ui.set_width(470.0);
                for (label, v) in [
                    ("Corregir mientras se escribe", &mut ac.enabled),
                    ("Mayúscula al empezar cada oración", &mut ac.capitalize_sentences),
                    ("Corregir DOs MAyúsculas iniciales", &mut ac.two_initial_caps),
                    ("Comillas tipográficas", &mut ac.smart_quotes),
                    ("Rayas en lugar de guiones (-- y « - »)", &mut ac.dashes),
                    ("Puntos suspensivos (...)", &mut ac.ellipsis),
                ] {
                    ui.horizontal(|ui| {
                        ui.label(label);
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            crate::theme::toggle(ui, &pal, v);
                        });
                    });
                }
                ui.add_space(6.0);
                ui.label(RichText::new("Reemplazar").size(11.0).color(pal.muted));
                let mut remove = None;
                egui::ScrollArea::vertical().max_height(200.0).auto_shrink([false, true]).show(ui, |ui| {
                    egui::Grid::new("autocorrect-list").num_columns(3).spacing([10.0, 3.0]).show(ui, |ui| {
                        for (i, (a, b)) in ac.replacements.iter().enumerate() {
                            ui.label(a);
                            ui.label(RichText::new(format!("→ {b}")).color(pal.ink));
                            if ui.small_button("−").tip("Quitar").clicked() {
                                remove = Some(i);
                            }
                            ui.end_row();
                        }
                    });
                });
                if let Some(i) = remove {
                    ac.replacements.remove(i);
                }
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(from).desired_width(140.0).hint_text("Reemplazar"));
                    ui.add(egui::TextEdit::singleline(to).desired_width(180.0).hint_text("Por"));
                    if ui.add_enabled(!from.trim().is_empty() && !to.is_empty(), egui::Button::new("Añadir")).clicked() {
                        ac.replacements.retain(|(a, _)| !a.eq_ignore_ascii_case(from.trim()));
                        ac.replacements.push((from.trim().to_string(), to.clone()));
                        from.clear();
                        to.clear();
                    }
                });
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if secondary(ui, "Cancelar") {
                        close = true;
                    }
                    if primary(ui, &pal, "Aceptar") {
                        let v = (**ac).clone();
                        let _ = crate::spell::save_autocorrect(&v);
                        self.review.autocorrect = Some(v);
                        close = true;
                    }
                });
            }
            ReviewDialog::AutoText { at, pick } => {
                ui.set_width(500.0);
                let n = at.entries.len();
                *pick = (*pick).min(n.saturating_sub(1));
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(170.0);
                        egui::ScrollArea::vertical().id_salt("autotext-list").max_height(220.0).auto_shrink([false, true]).show(ui, |ui| {
                            for (i, (name, key, _)) in at.entries.iter().enumerate() {
                                if ui.selectable_label(*pick == i, format!("{name}  ·  {key}")).clicked() {
                                    *pick = i;
                                }
                            }
                        });
                        ui.horizontal(|ui| {
                            if ui.button("Nuevo").tip("Uno nuevo con el texto elegido").clicked() {
                                let text = self.selected_text();
                                let k = at.entries.len() + 1;
                                at.entries.push((format!("Texto {k}"), format!("t{k}"), text));
                                *pick = at.entries.len() - 1;
                            }
                            if ui.add_enabled(n > 0, egui::Button::new("Eliminar")).clicked() {
                                at.entries.remove(*pick);
                                *pick = pick.saturating_sub(1);
                            }
                        });
                    });
                    ui.vertical(|ui| {
                        if let Some((name, key, text)) = at.entries.get_mut(*pick) {
                            ui.horizontal(|ui| {
                                ui.label("Nombre");
                                ui.add(egui::TextEdit::singleline(name).desired_width(200.0));
                            });
                            ui.horizontal(|ui| {
                                ui.label("Atajo");
                                ui.add(egui::TextEdit::singleline(key).desired_width(80.0)).tip("Escríbelo en el texto y elige Insertar para cambiarlo por el texto");
                            });
                            ui.add(egui::TextEdit::multiline(text).desired_rows(8).desired_width(300.0));
                        } else {
                            ui.label(RichText::new("Sin textos automáticos").color(pal.muted));
                        }
                    });
                });
                ui.add_space(10.0);
                let chosen = at.entries.get(*pick).map(|e| e.2.clone());
                ui.horizontal(|ui| {
                    if secondary(ui, "Cerrar") {
                        let v = (**at).clone();
                        let _ = v.save();
                        self.review.autotext = Some(v);
                        close = true;
                    }
                    let editing = self.tab().is_some_and(|t| t.text.is_some());
                    ui.add_enabled_ui(editing && chosen.is_some(), |ui| {
                        if primary(ui, &pal, "Insertar") {
                            let v = (**at).clone();
                            let _ = v.save();
                            self.review.autotext = Some(v);
                            if let Some(text) = chosen.clone() {
                                self.type_text(&text);
                            }
                            close = true;
                        }
                    });
                });
            }
        }
        let _ = now;
        close
    }

    /// The wavy line under the words not in the dictionary, on the Lienzo only (Revisión
    /// automática): in every text frame shown.
    pub(crate) fn paint_spelling(&mut self, painter: &egui::Painter, view: egui::Rect) {
        if !self.settings.auto_spell {
            return;
        }
        let ai = self.active;
        // The document and the checker apart (each paragraph checked once while it's the same).
        let App { docs, review, .. } = self;
        let Some(tab) = docs.get(ai) else { return };
        let mut marks: Vec<(Pos2, Pos2)> = vec![];
        let mut wrong: HashMap<(u64, usize), Vec<(usize, usize)>> = HashMap::new();
        for st in &tab.doc.stories {
            for (pi, p) in st.paras.iter().enumerate() {
                if p.len() == 0 {
                    continue;
                }
                let w = review.wrong_in(st.id, pi, p);
                if !w.is_empty() {
                    wrong.insert((st.id, pi), w);
                }
            }
        }
        for (sid, layout) in &tab.layouts {
            for f in &layout.frames {
                let Some(np) = tab.doc.find(f.node) else { continue };
                let Some(Kind::Text(td)) = tab.doc.get(f.node).map(|n| &n.kind) else { continue };
                if f.warp.is_some() {
                    continue;
                }
                let a = crate::canvas::xf_to_screen(tab, view, np.page) * td.xf.a();
                for l in &f.lines {
                    let Some(ranges) = wrong.get(&(*sid, l.para)) else { continue };
                    for &(ra, rb) in ranges {
                        let (x0c, x1c) = (ra.max(l.start), rb.min(l.end));
                        if x0c >= x1c {
                            continue;
                        }
                        let (Some(x0), Some(x1)) = (l.carets.get(x0c - l.start), l.carets.get(x1c - l.start)) else { continue };
                        let y = l.baseline + 2.0;
                        let p0 = a * kurbo::Point::new(*x0, y);
                        let p1 = a * kurbo::Point::new(*x1, y);
                        marks.push((Pos2::new(p0.x as f32, p0.y as f32), Pos2::new(p1.x as f32, p1.y as f32)));
                    }
                }
            }
        }
        let red = Color32::from_rgb(0xE5, 0x3E, 0x3E);
        for (a, b) in marks {
            if !view.expand(20.0).contains(a) && !view.expand(20.0).contains(b) {
                continue;
            }
            let len = a.distance(b);
            if len < 2.0 {
                continue;
            }
            let dir = (b - a) / len;
            let normal = Vec2::new(-dir.y, dir.x);
            let n = (len / 2.0).ceil() as usize;
            let pts: Vec<Pos2> = (0..=n).map(|i| a + dir * (len * i as f32 / n as f32) + normal * if i % 2 == 0 { -1.2 } else { 1.2 }).collect();
            painter.add(egui::Shape::line(pts, Stroke::new(1.0, red)));
        }
    }
}

/// Autocorrect after a typed character (spell.rs's rules on the paragraph before the caret).
pub fn after_typed(app: &mut App, typed: char) {
    let ac = app.review.autocorrect().clone();
    if !ac.enabled {
        return;
    }
    let Some(tab) = app.tab() else { return };
    let Some(te) = tab.text.clone() else { return };
    if te.has_sel() {
        return;
    }
    let Some(p) = tab.doc.story(te.story).and_then(|s| s.paras.get(te.caret.0)) else { return };
    let before: String = p.text.chars().take(te.caret.1).collect();
    let Some(edit) = ac.apply(&before, typed) else { return };
    if edit.start > edit.end || edit.end > before.len() || !before.is_char_boundary(edit.start) || !before.is_char_boundary(edit.end) {
        return;
    }
    let (cs, ce) = (before[..edit.start].chars().count(), before[..edit.end].chars().count());
    let added = edit.replacement.chars().count();
    let (story, para, caret) = (te.story, te.caret.0, te.caret.1);
    if let Some(t) = app.tab_mut() {
        if let Some(p) = t.doc.story_mut(story).and_then(|s| s.paras.get_mut(para)) {
            let fmt = p.fmt_at(cs.min(p.len().saturating_sub(1))).clone();
            p.delete(cs, ce);
            p.insert(cs, &edit.replacement, fmt);
        }
        let new_caret = (caret + added).saturating_sub(ce - cs);
        if let Some(e) = t.text.as_mut() {
            e.caret = (para, new_caret);
            e.anchor = (para, new_caret);
        }
        t.dirty = true;
        t.touch();
    }
}
