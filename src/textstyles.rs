//! What the Texto menu's style, note, list and contents commands do (InDesign's and Affinity's):
//! - a style changed reaches the styles based on it and the text in it, except what they set
//!   themselves (InDesign's way: a local change stays);
//! - unused styles go; styles come in from another file;
//! - footnotes and endnotes are inserted at the caret and edited;
//! - list levels go up and down, numbering starts again;
//! - tables of contents are made from paragraph styles, with their page numbers, and updated.

use crate::app::App;
use crate::model::*;

/// The attributes of `target` that still have `old`'s value take `new`'s.
pub fn follow_char(old: &CharFmt, new: &CharFmt, target: &mut CharFmt) {
    macro_rules! take {
        ($($x:ident),*) => {
            $( if old.$x != new.$x && target.$x == old.$x { target.$x = new.$x.clone(); } )*
        };
    }
    take!(family, style, size, color, tracking, baseline, underline, strike, caps, position, kerning, hscale, vscale, skew, ot, lang, nobreak, highlight, under, strike_opts, link);
}

pub fn follow_para(old: &ParaFmt, new: &ParaFmt, target: &mut ParaFmt) {
    macro_rules! take {
        ($($x:ident),*) => {
            $( if old.$x != new.$x && target.$x == old.$x { target.$x = new.$x.clone(); } )*
        };
    }
    take!(align, first_indent, left_indent, right_indent, last_indent, space_before, space_after, leading, drop_lines, drop_chars, list, hyphenate, keep_next, keep_together, keep_start, start, hyph, justify, composer, rule_above, rule_below, shading, tabs, tab_every, list_style, hang, list_level, restart, grid, border, nested, grep);
}

/// Every paragraph of the document's stories and their notes.
fn all_paras_mut(doc: &mut Document, f: &mut dyn FnMut(&mut Para)) {
    for s in &mut doc.stories {
        for p in &mut s.paras {
            f(p);
        }
        for n in &mut s.notes {
            for p in &mut n.paras {
                f(p);
            }
        }
    }
}

fn all_paras(doc: &Document, f: &mut dyn FnMut(&Para)) {
    for s in &doc.stories {
        for p in &s.paras {
            f(p);
        }
        for n in &s.notes {
            for p in &n.paras {
                f(p);
            }
        }
    }
}

/// A paragraph style changed (maybe renamed): the styles based on it, and the paragraphs in any of
/// them, follow what they hadn't changed themselves.
pub fn redefine_para_style(doc: &mut Document, old_name: &str, new: ParaStyle) {
    let Some(idx) = doc.para_styles.iter().position(|s| s.name == old_name) else {
        doc.para_styles.push(new);
        return;
    };
    let old = doc.para_styles[idx].clone();
    doc.para_styles[idx] = new.clone();
    // The styles based on it, deeper and deeper, each as it was and as it is now.
    let mut pairs = vec![(old.clone(), new.clone())];
    let mut k = 0;
    while k < pairs.len() && pairs.len() < 500 {
        let (o, n) = pairs[k].clone();
        k += 1;
        for i in 0..doc.para_styles.len() {
            let s = &doc.para_styles[i];
            if s.based_on.as_deref() != Some(o.name.as_str()) || s.name == n.name || pairs.iter().any(|(a, _)| a.name == s.name) {
                continue;
            }
            let before = s.clone();
            let s = &mut doc.para_styles[i];
            follow_char(&o.char, &n.char, &mut s.char);
            follow_para(&o.para, &n.para, &mut s.para);
            if o.name != n.name {
                s.based_on = Some(n.name.clone());
            }
            pairs.push((before, s.clone()));
        }
    }
    if old.name != new.name {
        for s in &mut doc.para_styles {
            if s.next.as_deref() == Some(old.name.as_str()) {
                s.next = Some(new.name.clone());
            }
        }
    }
    all_paras_mut(doc, &mut |p| {
        if let Some((o, n)) = pairs.iter().find(|(o, _)| o.name == p.style) {
            follow_para(&o.para, &n.para, &mut p.fmt);
            for r in &mut p.runs {
                follow_char(&o.char, &n.char, &mut r.fmt);
            }
            p.style = n.name.clone();
            p.normalize();
        }
    });
}

/// A character style changed (maybe renamed): text in it (or in a style based on it) takes the
/// new values where it still had the old ones; what it no longer sets goes back to the
/// paragraph style's.
pub fn redefine_char_style(doc: &mut Document, old_name: &str, new: CharStyle) {
    // The style and those based on it, resolved before and after.
    let family = |doc: &Document, root: &str| -> Vec<String> {
        let mut v = vec![root.to_string()];
        let mut k = 0;
        while k < v.len() && v.len() < 200 {
            let n = v[k].clone();
            k += 1;
            for c in &doc.char_styles {
                if c.based_on.as_deref() == Some(n.as_str()) && !v.contains(&c.name) {
                    v.push(c.name.clone());
                }
            }
        }
        v
    };
    let names = family(doc, old_name);
    let before: Vec<(String, CharStyle)> = names.iter().filter_map(|n| doc.char_style(n).map(|c| (n.clone(), c))).collect();
    match doc.char_styles.iter().position(|c| c.name == old_name) {
        Some(i) => doc.char_styles[i] = new.clone(),
        None => doc.char_styles.push(new.clone()),
    }
    let renamed = old_name != new.name;
    if renamed {
        for c in &mut doc.char_styles {
            if c.based_on.as_deref() == Some(old_name) {
                c.based_on = Some(new.name.clone());
            }
        }
        for s in &mut doc.para_styles {
            for ns in &mut s.para.nested {
                if ns.style == old_name {
                    ns.style = new.name.clone();
                }
            }
            for gs in &mut s.para.grep {
                if gs.style == old_name {
                    gs.style = new.name.clone();
                }
            }
        }
    }
    let after: Vec<(String, String, CharStyle)> = before.iter().map(|(n, _)| if n == old_name { new.name.clone() } else { n.clone() }).filter_map(|n| doc.char_style(&n).map(|c| (n.clone(), n, c))).collect();
    let para_chars: Vec<(String, CharFmt)> = doc.para_styles.iter().map(|s| (s.name.clone(), s.char.clone())).collect();
    let new_name = new.name.clone();
    all_paras_mut(doc, &mut |p| {
        if renamed {
            for ns in &mut p.fmt.nested {
                if ns.style == old_name {
                    ns.style = new_name.clone();
                }
            }
            for gs in &mut p.fmt.grep {
                if gs.style == old_name {
                    gs.style = new_name.clone();
                }
            }
        }
        let base = para_chars.iter().find(|(n, _)| *n == p.style).map(|(_, c)| c.clone());
        for r in &mut p.runs {
            let Some(cur) = r.fmt.char_style.clone() else { continue };
            let Some(k) = before.iter().position(|(n, _)| *n == cur) else { continue };
            let (o, n) = (&before[k].1, &after[k].2);
            let base = base.clone().unwrap_or_else(|| r.fmt.clone());
            macro_rules! follow {
                ($($x:ident),*) => {
                    $(
                        if let Some(ov) = &o.$x {
                            if r.fmt.$x == *ov {
                                r.fmt.$x = match &n.$x { Some(nv) => nv.clone(), None => base.$x.clone() };
                            }
                        } else if let Some(nv) = &n.$x {
                            r.fmt.$x = nv.clone();
                        }
                    )*
                };
            }
            follow!(family, style, size, color, tracking, underline, caps, strike, position, baseline, kerning, hscale, vscale, skew, lang, nobreak, ot, highlight);
            if k == 0 {
                r.fmt.char_style = Some(new_name.clone());
            }
        }
        p.normalize();
    });
}

/// The paragraph and character styles nothing uses (kept: the basic ones, and those others are
/// based on or followed by).
pub fn unused_styles(doc: &Document) -> (Vec<String>, Vec<String>) {
    let mut used_p: Vec<String> = vec![];
    let mut used_c: Vec<String> = vec![];
    all_paras(doc, &mut |p| {
        if !used_p.contains(&p.style) {
            used_p.push(p.style.clone());
        }
        for r in &p.runs {
            if let Some(c) = &r.fmt.char_style {
                if !used_c.contains(c) {
                    used_c.push(c.clone());
                }
            }
        }
        for n in p.fmt.nested.iter().map(|n| &n.style).chain(p.fmt.grep.iter().map(|g| &g.style)) {
            if !used_c.contains(n) {
                used_c.push(n.clone());
            }
        }
    });
    // What used styles lean on is used too.
    let mut k = 0;
    while k < used_p.len() {
        if let Some(s) = doc.para_style(&used_p[k]).cloned() {
            for n in [s.based_on, s.next].into_iter().flatten() {
                if !used_p.contains(&n) {
                    used_p.push(n);
                }
            }
            for n in s.para.nested.iter().map(|n| &n.style).chain(s.para.grep.iter().map(|g| &g.style)) {
                if !used_c.contains(n) {
                    used_c.push(n.clone());
                }
            }
        }
        k += 1;
    }
    let mut k = 0;
    while k < used_c.len() {
        if let Some(b) = doc.char_styles.iter().find(|c| c.name == used_c[k]).and_then(|c| c.based_on.clone()) {
            if !used_c.contains(&b) {
                used_c.push(b);
            }
        }
        k += 1;
    }
    let tocs: Vec<String> = doc.tocs.iter().flat_map(|t| t.styles.iter().map(|(s, _)| s.clone())).collect();
    let p = doc.para_styles.iter().filter(|s| !s.name.starts_with('[') && !used_p.contains(&s.name) && !tocs.contains(&s.name) && s.name != doc.note_opts.style).map(|s| s.name.clone()).collect();
    let c = doc.char_styles.iter().filter(|s| !used_c.contains(&s.name)).map(|s| s.name.clone()).collect();
    (p, c)
}

/// What a table of contents lists: each paragraph in its styles (not its own), in the order of
/// the Lienzos (then across and down them), with its level, text and Lienzo number.
pub fn toc_entries(doc: &Document, layouts: &std::collections::HashMap<u64, crate::compose::StoryLayout>, spec: &TocSpec) -> Vec<(usize, f64, f64, u32, String, u32)> {
    let mut entries: Vec<(usize, f64, f64, u32, String, u32)> = vec![];
    for s in &doc.stories {
        if s.id == spec.story {
            continue;
        }
        let Some(l) = layouts.get(&s.id) else { continue };
        for (pi, p) in s.paras.iter().enumerate() {
            let Some((_, level)) = spec.styles.iter().find(|(n, _)| *n == p.style) else { continue };
            let text = entry_text(p);
            if text.is_empty() {
                continue;
            }
            let at = l.frames.iter().find_map(|f| f.lines.iter().find(|ln| ln.para == pi).map(|ln| (f.node, ln.baseline)));
            let Some((fid, y)) = at else { continue };
            let Some(np) = doc.find(fid).filter(|np| !np.master) else { continue };
            let (fx, fy) = match doc.get(fid).map(|n| &n.kind) {
                Some(Kind::Text(t)) => (t.xf.0[4], t.xf.0[5]),
                _ => (0.0, 0.0),
            };
            entries.push((np.page, fy + y, fx, *level, text, doc.page_number(np.page)));
        }
    }
    entries.sort_by(|a, b| a.0.cmp(&b.0).then(a.2.total_cmp(&b.2)).then(a.1.total_cmp(&b.1)));
    entries
}

/// One line of an index: its level, its text, its Lienzo numbers (as shown) and whether it's a
/// letter over a group of entries (alphabetical indexes).
pub struct IndexLine {
    pub level: u32,
    pub text: String,
    pub pages: String,
    pub letter: bool,
}

/// How entries sort in an alphabetical index: without case or accents, ñ after n.
fn sort_key(s: &str) -> String {
    s.chars()
        .flat_map(|c| c.to_lowercase())
        .map(|c| match c {
            'á' | 'à' | 'ä' | 'â' | 'ã' => "a".to_string(),
            'é' | 'è' | 'ë' | 'ê' => "e".to_string(),
            'í' | 'ì' | 'ï' | 'î' => "i".to_string(),
            'ó' | 'ò' | 'ö' | 'ô' | 'õ' => "o".to_string(),
            'ú' | 'ù' | 'ü' | 'û' => "u".to_string(),
            'ñ' => "n~".to_string(),
            'ç' => "c".to_string(),
            c => c.to_string(),
        })
        .collect()
}

/// The word that follows an index mark (an entry that says nothing of its own).
fn word_after(p: &Para, ci: usize) -> String {
    p.text.chars().skip(ci + 1).skip_while(|c| c.is_whitespace() || index_of(*c).is_some()).take_while(|c| c.is_alphanumeric() || *c == '-' || *c == '\'').collect()
}

/// What an index lists, line by line: contents and caption indexes from paragraph styles (with
/// their Lienzo), alphabetical ones from the index marks in the text — sorted, an entry's keys
/// over it, the same entry once with all its Lienzos (when combined), a letter over each group
/// (when asked).
pub fn index_lines(doc: &Document, layouts: &std::collections::HashMap<u64, crate::compose::StoryLayout>, spec: &TocSpec) -> Vec<IndexLine> {
    if spec.kind != IndexKind::Alphabetical {
        return toc_entries(doc, layouts, spec).into_iter().map(|(_, _, _, level, text, num)| IndexLine { level, text, pages: num.to_string(), letter: false }).collect();
    }
    // (keys and entry, Lienzo number, main entry)
    let mut found: Vec<(Vec<String>, u32, bool)> = vec![];
    for s in &doc.stories {
        if s.id == spec.story {
            continue;
        }
        let Some(l) = layouts.get(&s.id) else { continue };
        for (pi, p) in s.paras.iter().enumerate() {
            for (ci, c) in p.text.chars().enumerate() {
                let Some(id) = index_of(c) else { continue };
                let Some(m) = doc.index_marks.iter().find(|m| m.id == id && m.kind == IndexKind::Alphabetical) else { continue };
                let at = l.frames.iter().find_map(|f| f.lines.iter().find(|ln| ln.para == pi && ci >= ln.start && ci <= ln.end).map(|_| f.node));
                let Some(fid) = at else { continue };
                let Some(np) = doc.find(fid).filter(|np| !np.master) else { continue };
                let entry = if m.entry.trim().is_empty() { word_after(p, ci) } else { m.entry.trim().to_string() };
                if entry.is_empty() {
                    continue;
                }
                let mut path: Vec<String> = [m.key1.trim(), m.key2.trim()].iter().filter(|k| !k.is_empty()).map(|k| k.to_string()).collect();
                path.push(entry);
                found.push((path, doc.page_number(np.page), m.main));
            }
        }
    }
    found.sort_by(|a, b| {
        let ka: Vec<String> = a.0.iter().map(|x| sort_key(x)).collect();
        let kb: Vec<String> = b.0.iter().map(|x| sort_key(x)).collect();
        ka.cmp(&kb).then(a.1.cmp(&b.1))
    });
    // The same entry once, with its Lienzos.
    let mut merged: Vec<(Vec<String>, Vec<u32>)> = vec![];
    for (path, page, _) in found {
        match merged.last_mut() {
            Some((p, pages)) if spec.combine && p.iter().map(|x| sort_key(x)).eq(path.iter().map(|x| sort_key(x))) => {
                if !pages.contains(&page) {
                    pages.push(page);
                }
            }
            _ => merged.push((path, vec![page])),
        }
    }
    let mut out = vec![];
    let mut shown: Vec<String> = vec![];
    let mut letter: Option<char> = None;
    for (path, pages) in merged {
        let first = sort_key(&path[0]).chars().next().map(|c| c.to_ascii_uppercase());
        if spec.letters && first.is_some() && first != letter {
            letter = first;
            out.push(IndexLine { level: 1, text: first.map(|c| c.to_string()).unwrap_or_default(), pages: String::new(), letter: true });
        }
        // Its keys over it, once.
        for (k, part) in path.iter().enumerate().take(path.len() - 1) {
            if shown.get(k).map(|s| sort_key(s)) != Some(sort_key(part)) {
                shown.truncate(k);
                shown.push(part.clone());
                out.push(IndexLine { level: k as u32 + 1, text: part.clone(), pages: String::new(), letter: false });
            }
        }
        shown.truncate(path.len() - 1);
        let pages: Vec<String> = pages.iter().map(|p| p.to_string()).collect();
        out.push(IndexLine { level: path.len() as u32, text: path[path.len() - 1].clone(), pages: pages.join(", "), letter: false });
    }
    out
}

/// A name not yet taken among `taken` ("Cita", then "Cita 2"...).
pub fn free_name(base: &str, taken: &[String]) -> String {
    if !taken.iter().any(|t| t == base) {
        return base.to_string();
    }
    (2..).map(|k| format!("{base} {k}")).find(|n| !taken.iter().any(|t| t == n)).unwrap_or_else(|| base.to_string())
}

/// The text of a paragraph as an entry shows it: notes' marks and fields out, breaks and tabs as
/// spaces.
pub fn entry_text(p: &Para) -> String {
    let s: String = p.text.chars().filter(|c| note_of(*c).is_none() && index_of(*c).is_none() && !('\u{E000}'..='\u{E0FF}').contains(c) && *c != '\u{00AD}').map(|c| if c == '\t' || c == '\u{2028}' { ' ' } else { c }).collect();
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

impl App {
    /// An index mark where the text is being typed (before the selection): what it puts in the
    /// alphabetical index is kept in the document.
    pub fn insert_index_mark(&mut self, entry: &str, key1: &str, key2: &str, main: bool, now: f64) {
        let Some(te) = self.tab().and_then(|t| t.text.clone()) else {
            self.notify("Haz clic en el texto donde va la entrada de índice.", now);
            return;
        };
        let m = IndexMark { id: 0, entry: entry.trim().to_string(), key1: key1.trim().to_string(), key2: key2.trim().to_string(), kind: IndexKind::Alphabetical, main };
        self.edit("Insertar entrada de índice", |t| {
            let id = t.doc.index_marks.iter().map(|m| m.id + 1).max().unwrap_or(1);
            let Some(s) = t.doc.story_mut(te.story) else { return };
            let (a, _) = te.range();
            let fmt = s.paras.get(a.0).map(|p| p.typing_fmt(a.1)).unwrap_or_default();
            crate::textedit::insert_text(s, a, &index_char(id).to_string(), &fmt);
            t.doc.index_marks.push(IndexMark { id, ..m.clone() });
            if let Some(e) = t.text.as_mut() {
                // The selection stays on the same letters, one place on.
                if e.caret.0 == a.0 && e.caret.1 >= a.1 {
                    e.caret.1 += 1;
                }
                if e.anchor.0 == a.0 && e.anchor.1 >= a.1 {
                    e.anchor.1 += 1;
                }
            }
        });
        self.notify("Entrada de índice insertada: Texto ▸ Índices ▸ Actualizar índices la lleva al índice.", now);
    }

    /// Words, characters (with and without spaces) and paragraphs: of the text chosen (or the
    /// story being typed in) and of the whole document.
    pub fn word_counts(&self) -> ((usize, usize, usize, usize), (usize, usize, usize, usize)) {
        fn count(text: &str) -> (usize, usize, usize, usize) {
            let words = text.split(|c: char| !(c.is_alphanumeric() || c == '\'' || c == '’' || c == '-')).filter(|w| w.chars().any(|c| c.is_alphanumeric())).count();
            let chars = text.chars().filter(|c| *c != '\n').count();
            let no_space = text.chars().filter(|c| !c.is_whitespace()).count();
            let paras = text.split('\n').filter(|p| !p.trim().is_empty()).count();
            (words, chars, no_space, paras)
        }
        let clean = |p: &Para| p.text.chars().filter(|c| note_of(*c).is_none() && index_of(*c).is_none() && !('\u{E000}'..='\u{E0FF}').contains(c)).collect::<String>();
        let Some(tab) = self.tab() else { return ((0, 0, 0, 0), (0, 0, 0, 0)) };
        let mut all = String::new();
        for s in &tab.doc.stories {
            for p in &s.paras {
                all.push_str(&clean(p));
                all.push('\n');
            }
        }
        let sel = self.selected_text();
        (count(&sel), count(&all))
    }

    /// The heading levels as the document numbers them now: «Título 1»… «Título 6» (or the
    /// styles whose names end in a level).
    pub fn heading_levels(&self) -> Vec<crate::textdialogs::HeadLevel> {
        let Some(tab) = self.tab() else { return vec![] };
        (1..=6u32)
            .map(|lv| {
                let st = tab.doc.para_styles.iter().find(|s| {
                    let lower = s.name.to_lowercase();
                    ["título ", "heading ", "encabezado "].iter().any(|h| lower.starts_with(h)) && s.name.rsplit(' ').next().and_then(|d| d.parse::<u32>().ok()) == Some(lv)
                });
                match st {
                    Some(s) => crate::textdialogs::HeadLevel {
                        style: s.name.clone(),
                        num: (s.para.list == ListKind::Number).then_some(s.para.list_style.numbers),
                        sep: if s.para.list == ListKind::Number { s.para.list_style.sep.clone() } else { ".".into() },
                        chain: s.para.list == ListKind::Number && s.para.list_style.chain || s.para.list != ListKind::Number,
                        start: s.para.list_style.start.max(1),
                    },
                    None => crate::textdialogs::HeadLevel { style: String::new(), num: None, sep: ".".into(), chain: true, start: 1 },
                }
            })
            .collect()
    }

    /// Numbered headings: each level's paragraph style numbered (or not) at its level, and every
    /// paragraph in it the same.
    pub fn apply_heading_numbers(&mut self, levels: &[crate::textdialogs::HeadLevel]) {
        let levels = levels.to_vec();
        self.edit("Numeración de párrafos", |t| {
            for (i, lv) in levels.iter().enumerate() {
                if lv.style.is_empty() {
                    continue;
                }
                let set = |pf: &mut ParaFmt| {
                    match lv.num {
                        Some(n) => {
                            pf.list = ListKind::Number;
                            pf.list_level = i as u32;
                            pf.list_style.numbers = n;
                            pf.list_style.sep = lv.sep.clone();
                            pf.list_style.chain = lv.chain;
                            pf.list_style.start = lv.start.max(1);
                        }
                        None => {
                            if pf.list == ListKind::Number {
                                pf.list = ListKind::None;
                            }
                        }
                    }
                };
                if let Some(st) = t.doc.para_styles.iter_mut().find(|s| s.name == lv.style) {
                    set(&mut st.para);
                }
                for s in &mut t.doc.stories {
                    for p in &mut s.paras {
                        if p.style == lv.style {
                            set(&mut p.fmt);
                        }
                    }
                }
            }
        });
    }

    /// Revisión's spelling tools (spell.rs): spelling, automatic checking, synonyms, language,
    /// autocorrect and autotext.
    pub fn review_action(&mut self, k: u8, now: f64) {
        crate::review::action(self, k, now);
    }

    /// The text chosen, as an index entry starts.    /// The text chosen, as an index entry starts.
    pub fn selected_text(&self) -> String {
        let Some(tab) = self.tab() else { return String::new() };
        let Some(te) = tab.text.as_ref() else { return String::new() };
        let Some(s) = tab.doc.story(te.story) else { return String::new() };
        let (a, b) = te.range();
        let mut out = String::new();
        for pi in a.0..=b.0.min(s.paras.len().saturating_sub(1)) {
            let p = &s.paras[pi];
            let from = if pi == a.0 { a.1 } else { 0 };
            let to = if pi == b.0 { b.1 } else { p.len() };
            out.extend(p.text.chars().skip(from).take(to.saturating_sub(from)));
            if pi != b.0 {
                out.push(' ');
            }
        }
        out.chars().filter(|c| note_of(*c).is_none() && index_of(*c).is_none()).collect::<String>().trim().to_string()
    }

    /// A footnote (or endnote) at the caret: its mark goes in the text and its window opens to
    /// write it.
    pub fn insert_note(&mut self, end: bool, now: f64) {
        let Some(te) = self.tab().and_then(|t| t.text.clone()) else {
            self.notify("Haz clic en el texto donde va la nota.", now);
            return;
        };
        let mut made: Option<u32> = None;
        self.edit(if end { "Insertar nota al final" } else { "Insertar nota al pie" }, |t| {
            let opts = t.doc.note_opts.clone();
            let style = t.doc.para_style(&opts.style).cloned();
            let Some(s) = t.doc.story_mut(te.story) else { return };
            let (a, b) = te.range();
            let at = crate::textedit::delete_range(s, a, b);
            let mark_fmt = s.paras.get(at.0).map(|p| p.typing_fmt(at.1)).unwrap_or_default();
            let id = s.next_note_id();
            let (cf, pf, name) = match &style {
                Some(st) => (st.char.clone(), st.para.clone(), st.name.clone()),
                None => {
                    let mut cf = CharFmt { position: 0, char_style: None, ..mark_fmt.clone() };
                    cf.size = (mark_fmt.size * 0.8 * 2.0).round() / 2.0;
                    (cf, ParaFmt::default(), "[Párrafo básico]".to_string())
                }
            };
            let after = crate::textedit::insert_text(s, at, &note_char(id).to_string(), &mark_fmt);
            s.notes.push(Note { id, end, paras: vec![Para::new("", &name, cf, pf)] });
            if let Some(e) = t.text.as_mut() {
                e.caret = after;
                e.anchor = after;
            }
            made = Some(id);
        });
        if let Some(id) = made {
            self.dialog = Some(crate::dialogs::Dialog::Text(Box::new(crate::textdialogs::TextDialog::EditNote { story: te.story, id, text: String::new(), end })));
        }
    }

    /// The note whose mark is next to the caret (before it, else after it).
    pub fn note_at_caret(&self) -> Option<(u64, u32)> {
        let tab = self.tab()?;
        let te = tab.text.as_ref()?;
        let s = tab.doc.story(te.story)?;
        let p = s.paras.get(te.caret.0)?;
        let chars: Vec<char> = p.text.chars().collect();
        let ci = te.caret.1;
        [ci.checked_sub(1), Some(ci)].into_iter().flatten().filter_map(|k| chars.get(k).and_then(|c| note_of(*c))).find(|id| s.note(*id).is_some()).map(|id| (s.id, id))
    }

    pub fn edit_note_at_caret(&mut self, now: f64) {
        let Some((sid, id)) = self.note_at_caret() else {
            self.notify("Pon el cursor junto a la marca de una nota.", now);
            return;
        };
        let Some(n) = self.tab().and_then(|t| t.doc.story(sid)).and_then(|s| s.note(id)).cloned() else { return };
        let text = n.paras.iter().map(|p| p.text.as_str()).collect::<Vec<_>>().join("\n");
        self.dialog = Some(crate::dialogs::Dialog::Text(Box::new(crate::textdialogs::TextDialog::EditNote { story: sid, id, text, end: n.end })));
    }

    /// A note's text written anew (each line a paragraph, in the note's own format); unchanged
    /// text keeps its formatting.
    pub fn set_note_text(&mut self, sid: u64, id: u32, text: &str) {
        self.edit("Editar nota", |t| {
            let Some(s) = t.doc.story_mut(sid) else { return };
            let Some(n) = s.notes.iter_mut().find(|n| n.id == id) else { return };
            let now: String = n.paras.iter().map(|p| p.text.as_str()).collect::<Vec<_>>().join("\n");
            if now == text {
                return;
            }
            let first = n.paras.first().cloned().unwrap_or_else(|| Para::new("", "[Párrafo básico]", CharFmt::default(), ParaFmt::default()));
            let cf = first.runs.first().map(|r| r.fmt.clone()).unwrap_or_default();
            n.paras = text.split('\n').map(|line| Para::new(line.trim_end_matches('\r'), &first.style, cf.clone(), first.fmt.clone())).collect();
        });
    }

    /// Lists: the level one deeper (or shallower), indented by the mark's room; bullets and
    /// numbers change their look with the level, as word processors do.
    pub fn list_level(&mut self, delta: i32) {
        self.format_para("Nivel de lista", &move |p| {
            if p.list == ListKind::None {
                if delta <= 0 {
                    return;
                }
                p.list = ListKind::Bullet;
                p.list_level = 0;
                return;
            }
            let old = p.list_level as i32;
            let new = (old + delta).clamp(0, 8);
            if new == old {
                return;
            }
            p.list_level = new as u32;
            let step = if p.list_style.indent > 0.0 { p.list_style.indent } else { 18.0 };
            p.left_indent = (p.left_indent + step * (new - old) as f64).max(0.0);
            match p.list {
                ListKind::Bullet => p.list_style.bullet = ["•", "◦", "▪"][new as usize % 3].into(),
                ListKind::Number if !p.list_style.chain => p.list_style.numbers = [NumStyle::Arabic, NumStyle::LowerAlpha, NumStyle::LowerRoman][new as usize % 3],
                _ => {}
            }
        });
    }

    /// Lists: on and off (bullets or numbers).
    pub fn toggle_list(&mut self, kind: ListKind) {
        let on = self.current_para().map(|(p, _)| p.list == kind).unwrap_or(false);
        self.format_para("Lista", &move |p| p.list = if on { ListKind::None } else { kind });
    }

    pub fn restart_numbering(&mut self) {
        let on = self.current_para().map(|(p, _)| p.restart).unwrap_or(false);
        self.format_para("Reiniciar numeración", &move |p| p.restart = !on);
    }

    /// Unused styles go.
    pub fn delete_unused_styles(&mut self, now: f64) {
        let Some(tab) = self.tab() else { return };
        let (p, c) = unused_styles(&tab.doc);
        if p.is_empty() && c.is_empty() {
            self.notify("Todos los estilos se usan.", now);
            return;
        }
        let n = p.len() + c.len();
        self.edit("Eliminar estilos no utilizados", |t| {
            t.doc.para_styles.retain(|s| !p.contains(&s.name));
            t.doc.char_styles.retain(|s| !c.contains(&s.name));
        });
        self.notify(format!("{n} estilo{} eliminado{}", if n == 1 { "" } else { "s" }, if n == 1 { "" } else { "s" }), now);
    }

    /// A table of contents from `spec`: its paragraphs (the title, then each paragraph in the
    /// chosen styles, in the order of the Lienzos, with its Lienzo number after a leader) set into
    /// its story, or into a new frame on this Lienzo.
    pub fn make_toc(&mut self, mut spec: TocSpec, now: f64) {
        let Some(tab) = self.tab() else { return };
        let page = tab.page;
        let lines = index_lines(&tab.doc, &tab.layouts, &spec);
        let alpha = spec.kind == IndexKind::Alphabetical;
        if lines.is_empty() {
            self.notify(if alpha { "El texto no tiene entradas de índice (Texto ▸ Índices ▸ Insertar entrada de índice)." } else { "Ningún párrafo tiene los estilos elegidos (o el texto aún no está en un Lienzo)." }, now);
            return;
        }
        let count = lines.iter().filter(|l| !l.letter).count();
        let kind = spec.kind;
        let existing = tab.doc.story(spec.story).and_then(|s| s.frames.first().copied()).and_then(|f| match tab.doc.get(f).map(|n| &n.kind) {
            Some(Kind::Text(t)) => Some(t.w - 2.0 * t.inset),
            _ => None,
        });
        let pg = tab.pages().get(page).cloned();
        self.edit(kind.name(), |t| {
            let doc = &mut t.doc;
            let base = doc.para_style("[Párrafo básico]").cloned().unwrap_or(ParaStyle { name: "[Párrafo básico]".into(), based_on: None, next: None, char: CharFmt::default(), para: ParaFmt::default() });
            let (frame_w, frame_rect) = match (existing, &pg) {
                (Some(w), _) => (w, None),
                (None, Some(pg)) => {
                    let [top, inside, bottom, outside] = pg.margins;
                    let r = kurbo::Rect::new(inside, top, (pg.w - outside).max(inside + 60.0), (pg.h - bottom).max(top + 60.0));
                    (r.width(), Some(r))
                }
                _ => (400.0, Some(kurbo::Rect::new(36.0, 36.0, 436.0, 600.0))),
            };
            // Its styles: a title, and one per level (made when missing).
            let title_name = if kind == IndexKind::Contents { "Título de TDC".to_string() } else { "Título de índice".to_string() };
            if doc.para_style(&title_name).is_none() {
                let mut c = base.char.clone();
                c.size = (base.char.size * 1.5).round();
                c.style = "Bold".into();
                doc.para_styles.push(ParaStyle { name: title_name.clone(), based_on: Some(base.name.clone()), next: None, char: c, para: ParaFmt { space_after: base.char.size, ..base.para.clone() } });
            }
            let mut paras = vec![];
            if !spec.title.trim().is_empty() {
                let st = doc.para_style(&title_name).cloned().unwrap_or(base.clone());
                paras.push(Para::new(&spec.title, &st.name, st.char.clone(), st.para.clone()));
            }
            for ln in &lines {
                let level = ln.level.max(1);
                // Alphabetical indexes: «Índice n» and a letter over each group; the others «TDC n».
                let name = if ln.letter { "Índice separador".to_string() } else if alpha { format!("Índice {level}") } else { format!("TDC {level}") };
                if doc.para_style(&name).is_none() {
                    let mut pf = base.para.clone();
                    let mut cf = base.char.clone();
                    pf.left_indent = if ln.letter { 0.0 } else { (level - 1) as f64 * 14.0 };
                    pf.space_after = 3.0;
                    pf.list = ListKind::None;
                    if ln.letter {
                        cf.style = "Bold".into();
                        cf.size = (base.char.size * 1.2).round();
                        pf.space_before = base.char.size * 0.6;
                    }
                    doc.para_styles.push(ParaStyle { name: name.clone(), based_on: Some(base.name.clone()), next: None, char: cf, para: pf });
                }
                let mut st = doc.para_style(&name).cloned().unwrap_or(base.clone());
                let line = if ln.letter || ln.pages.is_empty() || !spec.numbers {
                    ln.text.clone()
                } else if alpha {
                    // LibreOffice's way: the entry, a comma, its Lienzos.
                    format!("{}, {}", ln.text, ln.pages)
                } else {
                    st.para.tabs = vec![TabStop { pos: frame_w.max(40.0) - st.para.right_indent, align: TabAlign::Right, leader: spec.leader.clone() }];
                    format!("{}\t{}", ln.text, ln.pages)
                };
                paras.push(Para::new(&line, &st.name, st.char.clone(), st.para.clone()));
            }
            match doc.story_mut(spec.story) {
                Some(s) => s.paras = paras,
                None => {
                    let r = frame_rect.unwrap_or(kurbo::Rect::new(36.0, 36.0, 436.0, 600.0));
                    let sid = doc.new_id();
                    let id = doc.new_id();
                    let td = TextData {
                        kind: TextKind::Frame,
                        w: r.width(),
                        h: r.height(),
                        xf: Xf::translate(r.x0, r.y0),
                        story: sid,
                        columns: 1,
                        gutter: 12.0,
                        inset: 0.0,
                        valign: VAlign::Top,
                        fill: Paint::None,
                        stroke: StrokeStyle::default(),
                        opts: FrameOpts::default(),
                    };
                    doc.stories.push(Story::new(sid, paras, vec![id]));
                    spec.story = sid;
                    t.insert(page, Node::new(id, kind.name(), Kind::Text(td)));
                }
            }
            let doc = &mut t.doc;
            match doc.tocs.iter_mut().find(|x| x.story == spec.story) {
                Some(x) => *x = spec.clone(),
                None => doc.tocs.push(spec.clone()),
            }
        });
        self.notify(format!("{} con {count} entrada{}", kind.name(), if count == 1 { "" } else { "s" }), now);
    }

    /// Every table of contents made again (their pages may have changed).
    pub fn update_tocs(&mut self, now: f64) {
        let specs: Vec<TocSpec> = self.tab().map(|t| t.doc.tocs.iter().filter(|s| t.doc.story(s.story).is_some()).cloned().collect()).unwrap_or_default();
        if specs.is_empty() {
            self.notify("Este documento no tiene índices ni tablas de contenido.", now);
            return;
        }
        for s in specs {
            self.make_toc(s, now);
        }
    }

    /// The fonts the document's text and styles use: family, style, how many runs, and whether
    /// it's installed.
    pub fn used_fonts(&self) -> Vec<(String, String, usize, bool)> {
        let Some(tab) = self.tab() else { return vec![] };
        let mut v: Vec<(String, String, usize, bool)> = vec![];
        let mut add = |f: &str, s: &str| match v.iter_mut().find(|x| x.0 == f && x.1 == s) {
            Some(x) => x.2 += 1,
            None => v.push((f.to_string(), s.to_string(), 1, false)),
        };
        all_paras(&tab.doc, &mut |p| {
            for r in &p.runs {
                add(&r.fmt.family, &r.fmt.style);
            }
        });
        for s in &tab.doc.para_styles {
            add(&s.char.family, &s.char.style);
        }
        for x in &mut v {
            x.3 = self.fonts.face(&x.0, &x.1).is_some() && self.fonts.has_family(&x.0);
        }
        v.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)));
        v
    }

    /// A font replaced by another everywhere (text, paragraph styles, character styles).
    pub fn replace_font(&mut self, from: (&str, &str), to: (&str, &str)) {
        let (ff, fs, tf, ts) = (from.0.to_string(), from.1.to_string(), to.0.to_string(), to.1.to_string());
        self.edit("Reemplazar fuente", |t| {
            let swap = |f: &mut CharFmt| {
                if f.family == ff && f.style == fs {
                    f.family = tf.clone();
                    f.style = ts.clone();
                }
            };
            all_paras_mut(&mut t.doc, &mut |p| {
                for r in &mut p.runs {
                    swap(&mut r.fmt);
                }
                p.normalize();
            });
            for s in &mut t.doc.para_styles {
                swap(&mut s.char);
            }
            for c in &mut t.doc.char_styles {
                if c.family.as_deref() == Some(ff.as_str()) && c.style.as_deref().is_none_or(|s| s == fs) {
                    c.family = Some(tf.clone());
                    if c.style.is_some() {
                        c.style = Some(ts.clone());
                    }
                }
            }
        });
    }
}

impl App {
    /// The Texto menu's second-pass commands (see `Action::TextMore`).
    pub fn text_more(&mut self, k: u8, now: f64) {
        use crate::dialogs::Dialog;
        use crate::textdialogs::TextDialog as T;
        let Some(tab) = self.tab() else { return };
        match k {
            0 | 1 => self.insert_note(k == 1, now),
            2 => self.edit_note_at_caret(now),
            3 => self.dialog = Some(Dialog::Text(Box::new(T::Notes(Box::new(tab.doc.note_opts.clone()))))),
            4 => {
                // Headings first, at the level their name says ("Título 2" → 2).
                let styles: Vec<(String, u32, bool)> = tab
                    .doc
                    .para_styles
                    .iter()
                    .filter(|s| !s.name.starts_with("TDC") && s.name != "Título de TDC")
                    .map(|s| {
                        let lower = s.name.to_lowercase();
                        let level = s.name.rsplit(' ').next().and_then(|d| d.parse::<u32>().ok()).filter(|_| ["título ", "heading ", "encabezado "].iter().any(|h| lower.starts_with(h)));
                        (s.name.clone(), level.unwrap_or(1).clamp(1, 6), level.is_some_and(|l| l <= 3))
                    })
                    .collect();
                let spec = TocSpec { title: "Contenido".into(), styles: vec![], numbers: true, leader: ". ".into(), story: 0, ..Default::default() };
                self.dialog = Some(Dialog::Text(Box::new(T::Toc { spec, styles, replace: true })));
            }
            5 => self.update_tocs(now),
            6 => self.dialog = Some(Dialog::Text(Box::new(T::Grid(tab.doc.baseline_grid.clone())))),
            7 => {
                if let Some(t) = self.tab_mut() {
                    t.doc.baseline_grid.show = !t.doc.baseline_grid.show;
                    t.touch();
                }
            }
            8 => self.dialog = Some(Dialog::Text(Box::new(T::FindFont { pick: None, family: String::new(), style: String::new() }))),
            9 => self.list_level(1),
            10 => self.list_level(-1),
            11 => self.restart_numbering(),
            12 => self.ask_file(crate::app::FileWhat::TextStyles),
            13 => self.open_para_style_editor(None, false),
            14 => self.open_char_style_editor(None, false),
            15 => self.open_char_style_editor(None, true),
            16 => self.delete_unused_styles(now),
            19 => {
                let cur = self.current_char_fmt().link.unwrap_or_default();
                if self.tab().is_some_and(|t| t.text.as_ref().is_some_and(|te| te.has_sel()) || !t.sel.is_empty()) {
                    self.dialog = Some(Dialog::Text(Box::new(T::Link(if cur.is_empty() { "https://".into() } else { cur }))));
                } else {
                    self.notify("Elige el texto del hipervínculo.", now);
                }
            }
            20 => self.format_text("Quitar hipervínculo", &|f| f.link = None),
            17 => self.toggle_list(ListKind::Bullet),
            18 => self.toggle_list(ListKind::Number),
            // Revisión: words, numbered headings, line numbers; index entries.
            36 => self.dialog = Some(Dialog::Text(Box::new(T::WordCount))),
            39 => {
                let levels = self.heading_levels();
                self.dialog = Some(Dialog::Text(Box::new(T::HeadingNumbers(levels))));
            }
            40 => self.dialog = Some(Dialog::Text(Box::new(T::LineNumbers(Box::new(tab.doc.line_numbers.clone()))))),
            41 => {
                let entry = self.selected_text();
                self.dialog = Some(Dialog::Text(Box::new(T::IndexMark { entry, key1: String::new(), key2: String::new(), main: false })));
            }
            30..=38 => self.review_action(k, now),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc_with(paras: Vec<Para>, styles: Vec<ParaStyle>) -> Document {
        let mut d = crate::sample::new_document(&crate::sample::NewDoc {
            title: "t".into(),
            kind: DocKind::Layout,
            w: 400.0,
            h: 400.0,
            pages: 1,
            facing: false,
            margins: 20.0,
            columns: 1,
            gutter: 0.0,
            bleed: 0.0,
            dpi: 72.0,
            unit: Unit::Pt,
            color: ColorMode::Rgb,
            profile: None,
            transparent: false,
        });
        d.para_styles.extend(styles);
        d.stories.push(Story::new(999, paras, vec![]));
        d
    }

    #[test]
    fn style_change_reaches_children_and_text_but_not_overrides() {
        let mut parent = ParaStyle { name: "Título".into(), based_on: None, next: None, char: CharFmt::default(), para: ParaFmt::default() };
        parent.char.size = 18.0;
        let mut child = parent.clone();
        child.name = "Título 2".into();
        child.based_on = Some("Título".into());
        child.char.color = Rgba::hex(0xAA0000);
        let p1 = Para::new("uno", "Título", parent.char.clone(), parent.para.clone());
        let mut p2 = Para::new("dos", "Título 2", child.char.clone(), child.para.clone());
        // A local change: this paragraph's size was set by hand.
        p2.format_range(0, 3, &|f| f.size = 30.0);
        let mut d = doc_with(vec![p1, p2], vec![parent.clone(), child]);
        let mut new = parent.clone();
        new.char.size = 24.0;
        new.char.family = "Georgia".into();
        redefine_para_style(&mut d, "Título", new);
        let s = d.story(999).unwrap();
        assert_eq!(s.paras[0].fmt_at(0).size, 24.0);
        assert_eq!(s.paras[0].fmt_at(0).family, "Georgia");
        // The child follows the family, keeps its own colour and the hand-set size.
        assert_eq!(s.paras[1].fmt_at(0).family, "Georgia");
        assert_eq!(s.paras[1].fmt_at(0).color, Rgba::hex(0xAA0000));
        assert_eq!(s.paras[1].fmt_at(0).size, 30.0);
        assert_eq!(d.para_style("Título 2").unwrap().char.size, 24.0);
    }

    #[test]
    fn char_style_change_and_unused() {
        let mut d = doc_with(vec![], vec![]);
        d.char_styles = vec![CharStyle { name: "Fuerte".into(), style: Some("Bold".into()), ..Default::default() }, CharStyle { name: "Suelto".into(), ..Default::default() }];
        let base = d.para_style("[Párrafo básico]").unwrap().char.clone();
        let mut p = Para::new("abc def", "[Párrafo básico]", base, ParaFmt::default());
        let cs = d.char_style("Fuerte").unwrap();
        p.format_range(0, 3, &|f| cs.apply(f));
        d.stories.last_mut().unwrap().paras = vec![p];
        let new = CharStyle { name: "Muy fuerte".into(), style: Some("Bold".into()), color: Some(Rgba::hex(0x0000FF)), ..Default::default() };
        redefine_char_style(&mut d, "Fuerte", new);
        let p = &d.story(999).unwrap().paras[0];
        assert_eq!(p.fmt_at(0).color, Rgba::hex(0x0000FF));
        assert_eq!(p.fmt_at(0).char_style.as_deref(), Some("Muy fuerte"));
        assert_ne!(p.fmt_at(5).color, Rgba::hex(0x0000FF));
        let (_, c) = unused_styles(&d);
        assert!(c.contains(&"Suelto".to_string()) && !c.contains(&"Muy fuerte".to_string()));
    }
}
