//! Text from word processors in PressCraft (InDesign's and Affinity's Place and Open): RTF, DOCX,
//! ODT, flat ODT and plain text, read by docimport.rs, come in with their styles as PressCraft's
//! paragraph and character styles (the style each is based on and the next one kept), their
//! direct formatting as overrides, lists with their levels, tables, pictures, footnotes and
//! endnotes, page and column breaks, page-number fields, the page size and margins, and the
//! header and footer (on the master Lienzo). A style already in the document is kept, redefined
//! with the file's, or the file's comes in under another name, as the person chooses.

use crate::app::{App, DocTab, Persona};
use crate::docimport::*;
use crate::model::*;
use crate::text::FontDb;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// What happens with what's read.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ImportMode {
    /// A new Form document.
    Open,
    /// Into the text being typed, the text frame chosen, or a new frame on this Lienzo.
    Place { page: usize },
    /// Only its styles.
    Styles,
}

/// When the file has a style the document has too (by name).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Conflict {
    /// The document's stays (the text takes it).
    Ours,
    /// The document's is redefined with the file's.
    Theirs,
    /// The file's comes in under another name.
    Rename,
}

pub struct ImportState {
    pub path: PathBuf,
    pub name: String,
    pub ext: String,
    pub doc: ImpDoc,
    /// Styles from a PressCraft document (Importar estilos de texto from a .pdf or .presscraft).
    pub pc_styles: Option<(Vec<ParaStyle>, Vec<CharStyle>)>,
    pub mode: ImportMode,
    /// Styles and formatting kept (else plain text in the document's body style).
    pub keep_styles: bool,
    pub conflict: Conflict,
    /// Straight quotes become typographic ones.
    pub quotes: bool,
    /// Plain text: lines that follow each other make one paragraph (a blank line separates them).
    pub join_lines: bool,
    pub pictures: bool,
    pub notes: bool,
}

impl ImportState {
    pub fn is_plain(&self) -> bool {
        matches!(self.ext.as_str(), "txt" | "text" | "md")
    }
}

/// Is this a text file PressCraft imports?
pub fn is_text_file(p: &Path) -> bool {
    let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    EXTENSIONS.contains(&ext.as_str())
}

/// What a file brings, in PressCraft's terms.
#[derive(Default)]
pub struct Mapped {
    /// Styles to add, and those that redefine the document's (by the name they replace).
    pub para_styles: Vec<ParaStyle>,
    pub char_styles: Vec<CharStyle>,
    pub redefine_para: Vec<(String, ParaStyle)>,
    pub redefine_char: Vec<(String, CharStyle)>,
    pub paras: Vec<Para>,
    pub notes: Vec<Note>,
    /// Objects anchored in the text: the paragraph that holds each.
    pub objects: Vec<(usize, Anchored)>,
    pub header: Vec<Para>,
    pub footer: Vec<Para>,
    pub warnings: Vec<String>,
}

pub enum Anchored {
    Table(TableData),
    Picture(tiny_skia::Pixmap, f64, f64),
}

pub struct MapOpts {
    pub keep_styles: bool,
    pub conflict: Conflict,
    pub quotes: bool,
    pub join_lines: bool,
    pub pictures: bool,
    pub notes: bool,
    /// The style plain text goes in: its name and formats.
    pub body: (String, CharFmt, ParaFmt),
}

fn merge_char(base: &mut ImpChar, o: &ImpChar) {
    macro_rules! take {
        ($($x:ident),*) => {
            $( if o.$x.is_some() { base.$x = o.$x.clone(); } )*
        };
    }
    take!(font, size, bold, italic, underline, double_underline, strike, caps, small_caps, position, color, highlight, spacing, raise, hscale, lang, hidden);
}

fn merge_para(base: &mut ImpPara, o: &ImpPara) {
    macro_rules! take {
        ($($x:ident),*) => {
            $( if o.$x.is_some() { base.$x = o.$x.clone(); } )*
        };
    }
    take!(align, left, right, first, before, after, line, keep_next, keep_together, page_break_before, column_break_before, widow_control, tabs, shading, outline_level);
}

fn rgb(c: [u8; 3]) -> Rgba {
    Rgba { r: c[0] as f32 / 255.0, g: c[1] as f32 / 255.0, b: c[2] as f32 / 255.0, a: 1.0 }
}

/// A style's name for its bold and italic (when the family isn't installed to ask it).
fn style_name(bold: bool, italic: bool) -> String {
    match (bold, italic) {
        (true, true) => "Bold Italic",
        (true, false) => "Bold",
        (false, true) => "Italic",
        _ => "Regular",
    }
    .into()
}

/// A format as the reader's terms see it (for a PressCraft style the file's text leans on).
fn imp_of(f: &CharFmt) -> ImpChar {
    let l = f.style.to_lowercase();
    ImpChar {
        font: Some(f.family.clone()),
        size: Some(f.size),
        bold: Some(l.contains("bold") || l.contains("black") || l.contains("heavy") || l.contains("semibold")),
        italic: Some(l.contains("italic") || l.contains("oblique")),
        ..Default::default()
    }
}

/// The reader's character attributes on top of `base`: the family and style from the font and its
/// bold and italic, then each attribute that's set.
fn to_char(c: &ImpChar, base: &CharFmt, fonts: &FontDb) -> CharFmt {
    let mut f = base.clone();
    let (bold, italic) = (c.bold.unwrap_or(false), c.italic.unwrap_or(false));
    if c.font.is_some() || c.bold.is_some() || c.italic.is_some() {
        let name = c.font.clone().unwrap_or_else(|| base.family.clone());
        match crate::richtext::resolve_font(fonts, &name, bold, italic) {
            Some((fam, sty)) => {
                f.family = fam;
                f.style = sty;
            }
            None => {
                // Not installed: the name stays (FontCraft can bring it), its style by name.
                f.family = name;
                f.style = style_name(bold, italic);
            }
        }
    }
    if let Some(s) = c.size {
        f.size = s.clamp(1.0, 1296.0);
    }
    if let Some(u) = c.underline {
        f.underline = u;
    }
    if let Some(d) = c.double_underline {
        if d {
            f.underline = true;
        }
        f.under.double = d;
    }
    if let Some(s) = c.strike {
        f.strike = s;
    }
    if c.small_caps == Some(true) {
        f.caps = Caps::Small;
    } else if c.caps == Some(true) {
        f.caps = Caps::All;
    } else if c.caps == Some(false) || c.small_caps == Some(false) {
        f.caps = Caps::Normal;
    }
    if let Some(p) = c.position {
        f.position = p.clamp(-1, 1);
    }
    if let Some(col) = c.color {
        f.color = rgb(col);
    }
    if let Some(h) = c.highlight {
        f.highlight = h.map(rgb);
    }
    if let Some(sp) = c.spacing {
        f.tracking = (sp / f.size.max(1.0) * 1000.0).clamp(-500.0, 2000.0);
    }
    if let Some(r) = c.raise {
        f.baseline = r;
    }
    if let Some(h) = c.hscale {
        f.hscale = h.clamp(1.0, 1000.0);
    }
    if let Some(l) = &c.lang {
        f.lang = l.split(['-', '_']).next().unwrap_or("").to_lowercase();
    }
    f
}

/// The reader's paragraph attributes on top of `base` (`size`: the text's, for line spacing).
fn to_para(p: &ImpPara, base: &ParaFmt, size: f64) -> ParaFmt {
    let mut f = base.clone();
    if let Some(a) = p.align {
        f.align = match a {
            ImpAlign::Left => Align::Left,
            ImpAlign::Center => Align::Center,
            ImpAlign::Right => Align::Right,
            ImpAlign::Justify => Align::Justify,
        };
    }
    if let Some(v) = p.left {
        f.left_indent = v.max(0.0);
    }
    if let Some(v) = p.right {
        f.right_indent = v.max(0.0);
    }
    if let Some(v) = p.first {
        f.first_indent = v;
    }
    if let Some(v) = p.before {
        f.space_before = v.max(0.0);
    }
    if let Some(v) = p.after {
        f.space_after = v.max(0.0);
    }
    if let Some(l) = p.line {
        f.leading = match l {
            // Word's single line is the font's, about 1.2 times its size: PressCraft's auto.
            ImpLine::Multiple(m) => Leading::Auto((m * 120.0).clamp(50.0, 1000.0)),
            ImpLine::Exact(v) => Leading::Fixed(v.max(1.0)),
            ImpLine::AtLeast(v) => Leading::Fixed(v.max(size * 1.2)),
        };
    }
    if let Some(k) = p.keep_next {
        f.keep_next = if k { 2 } else { 0 };
    }
    if let Some(k) = p.keep_together {
        f.keep_together = k;
    }
    if p.page_break_before == Some(true) {
        f.start = ParaStart::NextPage;
    } else if p.column_break_before == Some(true) {
        f.start = ParaStart::NextColumn;
    } else if p.page_break_before == Some(false) && f.start == ParaStart::NextPage {
        f.start = ParaStart::Anywhere;
    }
    if let Some(w) = p.widow_control {
        f.keep_start = if w { 2 } else { 0 };
    }
    if let Some(tabs) = &p.tabs {
        f.tabs = tabs
            .iter()
            .filter(|t| t.pos > 0.0)
            .map(|t| TabStop {
                pos: t.pos,
                align: match t.kind {
                    ImpTabKind::Left => TabAlign::Left,
                    ImpTabKind::Center => TabAlign::Center,
                    ImpTabKind::Right => TabAlign::Right,
                    ImpTabKind::Decimal => TabAlign::Decimal,
                },
                leader: t.leader.map(|c| if c == '.' { ". ".to_string() } else { c.to_string() }).unwrap_or_default(),
            })
            .collect();
    }
    if let Some(s) = p.shading {
        f.shading = Some(Shading { color: rgb(s), pad: [1.0, 2.0, 1.0, 2.0] });
    }
    f
}

/// A list as PressCraft's: its kind, look and level; the text's left edge and the mark's room.
fn apply_list(l: &ImpList, f: &mut ParaFmt) {
    match &l.kind {
        ImpListKind::Bullet(b) if b.trim().is_empty() => {
            f.list = ListKind::None;
            return;
        }
        ImpListKind::Bullet(b) => {
            f.list = ListKind::Bullet;
            f.list_style.bullet = b.clone();
        }
        ImpListKind::Number(n) => {
            f.list = ListKind::Number;
            f.list_style.numbers = match n {
                ImpNumFmt::Decimal => NumStyle::Arabic,
                ImpNumFmt::LowerAlpha => NumStyle::LowerAlpha,
                ImpNumFmt::UpperAlpha => NumStyle::UpperAlpha,
                ImpNumFmt::LowerRoman => NumStyle::LowerRoman,
                ImpNumFmt::UpperRoman => NumStyle::UpperRoman,
            };
            f.list_style.sep = l.suffix.clone();
            f.list_style.start = l.start.max(1);
            f.list_style.chain = l.chain;
        }
    }
    f.list_level = l.level.min(8);
    // The mark hangs in the room before the text's edge.
    let hang = l.hanging.unwrap_or(18.0).max(0.0);
    let left = l.left.unwrap_or(f.left_indent + hang);
    f.left_indent = (left - hang).max(0.0);
    f.list_style.indent = hang.max(6.0);
    f.first_indent = 0.0;
}

/// Straight quotes as typographic ones: opening after a space, a bracket or the start; closing
/// (and apostrophes) otherwise.
pub fn smart_quotes(s: &str, prev: Option<char>) -> String {
    let mut out = String::with_capacity(s.len());
    let mut before = prev;
    for c in s.chars() {
        let opening = before.is_none_or(|b| b.is_whitespace() || "([{«—–-/".contains(b));
        let c2 = match c {
            '"' if opening => '“',
            '"' => '”',
            '\'' if opening => '‘',
            '\'' => '’',
            other => other,
        };
        out.push(c2);
        before = Some(c);
    }
    out
}

/// The display name of a reader's style, or its id.
fn shown_name(s: &ImpStyle) -> String {
    let n = s.name.trim();
    if n.is_empty() {
        s.id.clone()
    } else {
        n.to_string()
    }
}

struct StyleTable {
    /// Reader's paragraph style id → PressCraft name, its formats, and its reader attributes.
    para: HashMap<String, (String, CharFmt, ParaFmt, ImpChar)>,
    /// Reader's character style id → PressCraft name and its attributes (resolved).
    chars: HashMap<String, (String, ImpChar)>,
}

/// Turns a read document into PressCraft paragraphs, styles, notes and objects.
pub fn map_doc(imp: &ImpDoc, o: &MapOpts, fonts: &FontDb, existing_p: &[ParaStyle], existing_c: &[CharStyle]) -> Mapped {
    let mut out = Mapped { warnings: imp.warnings.clone(), ..Default::default() };
    let by_id: HashMap<&str, &ImpStyle> = imp.styles.iter().map(|s| (s.id.as_str(), s)).collect();
    // A style and those it's based on, the root first.
    let chain = |id: &str| -> Vec<&ImpStyle> {
        let mut v: Vec<&ImpStyle> = vec![];
        let mut cur = by_id.get(id).copied();
        while let Some(s) = cur {
            if v.iter().any(|x| x.id == s.id) || v.len() > 24 {
                break;
            }
            v.push(s);
            cur = s.based_on.as_deref().and_then(|b| by_id.get(b).copied());
        }
        v.reverse();
        v
    };
    let mut taken_p: Vec<String> = existing_p.iter().map(|s| s.name.clone()).collect();
    let mut taken_c: Vec<String> = existing_c.iter().map(|s| s.name.clone()).collect();
    let mut table = StyleTable { para: HashMap::new(), chars: HashMap::new() };
    let body = o.body.clone();
    if o.keep_styles {
        // Paragraph styles, parents first (so "based on" names are known).
        let mut order: Vec<&ImpStyle> = imp.styles.iter().filter(|s| s.kind == ImpStyleKind::Paragraph).collect();
        order.sort_by_key(|s| chain(&s.id).len());
        for s in order {
            let name = shown_name(s);
            let mut ic = imp.default_chars.clone();
            let mut ip = imp.default_para.clone();
            let mut list = None;
            for x in chain(&s.id) {
                merge_char(&mut ic, &x.chars);
                merge_para(&mut ip, &x.para);
                if x.list.is_some() {
                    list = x.list.clone();
                }
            }
            let cf = to_char(&ic, &CharFmt::default(), fonts);
            let mut pf = to_para(&ip, &ParaFmt::default(), cf.size);
            if let Some(l) = &list {
                apply_list(l, &mut pf);
            }
            let exists = existing_p.iter().find(|e| e.name == name);
            let (target, def) = match (exists, o.conflict) {
                (Some(e), Conflict::Ours) => (e.name.clone(), None),
                (Some(_), Conflict::Theirs) => (name.clone(), Some(true)),
                (Some(_), Conflict::Rename) => (crate::textstyles::free_name(&name, &taken_p), Some(false)),
                (None, _) => (if taken_p.contains(&name) { crate::textstyles::free_name(&name, &taken_p) } else { name.clone() }, Some(false)),
            };
            let based_on = s.based_on.as_deref().and_then(|b| table.para.get(b)).map(|(n, ..)| n.clone());
            match def {
                Some(redefine) => {
                    let st = ParaStyle { name: target.clone(), based_on, next: None, char: cf.clone(), para: pf.clone() };
                    if redefine {
                        out.redefine_para.push((name.clone(), st));
                    } else {
                        taken_p.push(target.clone());
                        out.para_styles.push(st);
                    }
                    table.para.insert(s.id.clone(), (target, cf, pf, ic));
                }
                None => {
                    let e = exists.expect("an existing style");
                    table.para.insert(s.id.clone(), (target, e.char.clone(), e.para.clone(), imp_of(&e.char)));
                }
            }
        }
        // Next styles, now that every name is known.
        let next_of: Vec<(String, String)> = imp.styles.iter().filter_map(|s| Some((table.para.get(&s.id)?.0.clone(), table.para.get(s.next.as_deref()?)?.0.clone()))).collect();
        for st in out.para_styles.iter_mut().chain(out.redefine_para.iter_mut().map(|(_, s)| s)) {
            if let Some((_, n)) = next_of.iter().find(|(a, _)| *a == st.name) {
                if *n != st.name {
                    st.next = Some(n.clone());
                }
            }
        }
        // Character styles: only what they set, and the one they're based on.
        let mut corder: Vec<&ImpStyle> = imp.styles.iter().filter(|s| s.kind == ImpStyleKind::Character).collect();
        corder.sort_by_key(|s| chain(&s.id).len());
        for s in corder {
            let name = shown_name(s);
            let mut ic = ImpChar::default();
            for x in chain(&s.id) {
                merge_char(&mut ic, &x.chars);
            }
            let own = &s.chars;
            let size_for_spacing = ic.size.unwrap_or(12.0);
            let style = if own.bold.is_some() || own.italic.is_some() || own.font.is_some() {
                let fam = ic.font.clone();
                let (b, i) = (ic.bold.unwrap_or(false), ic.italic.unwrap_or(false));
                Some(match fam.as_deref().and_then(|f| crate::richtext::resolve_font(fonts, f, b, i)) {
                    Some((_, st)) => st,
                    None => style_name(b, i),
                })
            } else {
                None
            };
            let family = own.font.as_ref().map(|f| crate::richtext::resolve_font(fonts, f, false, false).map(|(fam, _)| fam).unwrap_or_else(|| f.clone()));
            let based_on = s.based_on.as_deref().and_then(|b| table.chars.get(b)).map(|(n, _)| n.clone());
            let caps = if own.small_caps == Some(true) {
                Some(Caps::Small)
            } else if own.caps == Some(true) {
                Some(Caps::All)
            } else if own.caps == Some(false) || own.small_caps == Some(false) {
                Some(Caps::Normal)
            } else {
                None
            };
            let cs_def = |n: String| CharStyle {
                name: n,
                based_on: based_on.clone(),
                family: family.clone(),
                style: style.clone(),
                size: own.size,
                color: own.color.map(rgb),
                tracking: own.spacing.map(|sp| (sp / size_for_spacing.max(1.0) * 1000.0).clamp(-500.0, 2000.0)),
                underline: own.underline.or(own.double_underline.filter(|d| *d)),
                caps,
                strike: own.strike,
                position: own.position,
                baseline: own.raise,
                kerning: None,
                hscale: own.hscale,
                vscale: None,
                skew: None,
                lang: own.lang.as_ref().map(|l| l.split(['-', '_']).next().unwrap_or("").to_lowercase()),
                nobreak: None,
                ot: None,
                highlight: own.highlight.map(|h| h.map(rgb)),
            };
            let exists = existing_c.iter().any(|e| e.name == name);
            let target = match (exists, o.conflict) {
                (true, Conflict::Ours) => name.clone(),
                (true, Conflict::Theirs) => {
                    out.redefine_char.push((name.clone(), cs_def(name.clone())));
                    name.clone()
                }
                (true, Conflict::Rename) | (false, _) => {
                    let n = if taken_c.contains(&name) { crate::textstyles::free_name(&name, &taken_c) } else { name.clone() };
                    taken_c.push(n.clone());
                    out.char_styles.push(cs_def(n.clone()));
                    n
                }
            };
            table.chars.insert(s.id.clone(), (target, ic));
        }
    }
    let default_para_id = imp.styles.iter().find(|s| s.kind == ImpStyleKind::Paragraph && s.is_default).map(|s| s.id.clone());
    let mut notes_made: HashMap<usize, u32> = HashMap::new();
    let mut last_list: HashMap<u32, String> = HashMap::new();
    // Plain text with joined lines: lines that follow each other become one paragraph.
    let blocks: Vec<ImpBlock> = if o.join_lines && imp.styles.is_empty() {
        let mut v: Vec<ImpBlock> = vec![];
        let mut acc = String::new();
        let flush = |acc: &mut String, v: &mut Vec<ImpBlock>| {
            if !acc.is_empty() {
                v.push(ImpBlock::Para(ImpParagraph { runs: vec![ImpRun { text: std::mem::take(acc), ..Default::default() }], ..Default::default() }));
            }
        };
        for b in &imp.blocks {
            if let ImpBlock::Para(p) = b {
                let t: String = p.runs.iter().map(|r| r.text.as_str()).collect();
                if t.trim().is_empty() {
                    flush(&mut acc, &mut v);
                } else {
                    if !acc.is_empty() {
                        acc.push(' ');
                    }
                    acc.push_str(t.trim_end());
                }
            }
        }
        flush(&mut acc, &mut v);
        v
    } else {
        imp.blocks.clone()
    };
    let ctx = ParaCtx { imp, o, fonts, table: &table, default_para_id: default_para_id.clone(), body: body.clone() };
    // A paragraph that only broke the page: the next one starts on the new Lienzo.
    let mut pending_page = false;
    for b in &blocks {
        let carry = std::mem::take(&mut pending_page);
        match b {
            ImpBlock::Para(p) => {
                let (made, objs) = ctx.map_para(p, &mut out, &mut notes_made, &mut last_list, &mut pending_page);
                let base = out.paras.len();
                for (k, mut q) in made.into_iter().enumerate() {
                    if k == 0 && carry {
                        q.fmt.start = ParaStart::NextPage;
                    }
                    out.paras.push(q);
                }
                for (local, a) in objs {
                    out.objects.push((base + local, a));
                }
                if carry && out.paras.len() == base {
                    pending_page = true;
                }
            }
            ImpBlock::Table(t) => {
                let tb = ctx.table(t);
                let mut q = Para::new("", &body.0, body.1.clone(), ParaFmt { space_before: 4.0, space_after: 6.0, ..body.2.clone() });
                if carry {
                    q.fmt.start = ParaStart::NextPage;
                }
                out.paras.push(q);
                out.objects.push((out.paras.len() - 1, Anchored::Table(tb)));
            }
        }
    }
    if out.paras.is_empty() {
        out.paras.push(Para::new("", &body.0, body.1.clone(), body.2.clone()));
    }
    // Header and footer.
    let mut none = false;
    for p in &imp.header {
        let (made, _) = ctx.map_para(p, &mut Mapped::default(), &mut HashMap::new(), &mut HashMap::new(), &mut none);
        out.header.extend(made);
    }
    for p in &imp.footer {
        let (made, _) = ctx.map_para(p, &mut Mapped::default(), &mut HashMap::new(), &mut HashMap::new(), &mut none);
        out.footer.extend(made);
    }
    out
}

struct ParaCtx<'a> {
    imp: &'a ImpDoc,
    o: &'a MapOpts,
    fonts: &'a FontDb,
    table: &'a StyleTable,
    default_para_id: Option<String>,
    body: (String, CharFmt, ParaFmt),
}

impl ParaCtx<'_> {
    /// One paragraph read: one or more PressCraft paragraphs (a page break inside it splits it;
    /// a picture alone makes its own anchored paragraph).
    fn map_para(&self, p: &ImpParagraph, out: &mut Mapped, notes_made: &mut HashMap<usize, u32>, last_list: &mut HashMap<u32, String>, pending_page: &mut bool) -> (Vec<Para>, Vec<(usize, Anchored)>) {
        let o = self.o;
        // Its style: the file's (mapped), the document's default, or the body style.
        let sid = p.style.clone().or_else(|| self.default_para_id.clone());
        let (name, base_cf, base_pf, base_ic) = match sid.as_deref().and_then(|id| self.table.para.get(id)).filter(|_| o.keep_styles) {
            Some((n, cf, pf, ic)) => (n.clone(), cf.clone(), pf.clone(), ic.clone()),
            None => (self.body.0.clone(), self.body.1.clone(), self.body.2.clone(), if o.keep_styles { imp_of(&self.body.1) } else { ImpChar::default() }),
        };
        let mut pf = if o.keep_styles { to_para(&p.fmt, &base_pf, base_cf.size) } else { base_pf.clone() };
        if !o.keep_styles {
            if p.fmt.page_break_before == Some(true) {
                pf.start = ParaStart::NextPage;
            }
        }
        // Explicitly outside any list (a heading taken out of its style's numbering).
        if p.no_list {
            pf.list = ListKind::None;
            pf.list_level = 0;
        }
        if let Some(l) = &p.list {
            apply_list(l, &mut pf);
            // Another list at this level starts its numbers again.
            let lvl = l.level.min(8);
            if last_list.get(&lvl).is_some_and(|prev| *prev != l.id) {
                pf.restart = true;
            }
            last_list.insert(lvl, l.id.clone());
            for deeper in lvl + 1..9 {
                last_list.remove(&deeper);
            }
        }
        let mut paras: Vec<Para> = vec![];
        let mut cur = Para::new("", &name, base_cf.clone(), pf.clone());
        cur.runs.clear();
        let mut pictures: Vec<usize> = vec![];
        let mut prev: Option<char> = None;
        for r in &p.runs {
            // The run's format: the paragraph style's, its character style's, then its own.
            let mut ic = base_ic.clone();
            let mut cs_name = None;
            if o.keep_styles {
                if let Some((n, cic)) = r.style.as_deref().and_then(|id| self.table.chars.get(id)) {
                    merge_char(&mut ic, cic);
                    cs_name = Some(n.clone());
                }
                merge_char(&mut ic, &r.fmt);
            }
            if ic.hidden == Some(true) {
                continue;
            }
            let mut cf = if o.keep_styles { to_char(&ic, &base_cf, self.fonts) } else { base_cf.clone() };
            cf.char_style = cs_name;
            cf.link = r.link.clone().filter(|l| !l.starts_with('#'));
            if let Some(ni) = r.note {
                if !o.notes {
                    continue;
                }
                let id = match notes_made.get(&ni) {
                    Some(id) => *id,
                    None => {
                        let id = notes_made.len() as u32 + 1;
                        notes_made.insert(ni, id);
                        if let Some(n) = self.imp.notes.get(ni) {
                            let mut np = vec![];
                            for q in &n.paras {
                                let mut sink = Mapped::default();
                                np.extend(self.map_para(q, &mut sink, &mut HashMap::new(), &mut HashMap::new(), &mut false).0);
                            }
                            if np.is_empty() {
                                np.push(Para::new("", &name, base_cf.clone(), ParaFmt::default()));
                            }
                            for q in &mut np {
                                q.anchor = None;
                            }
                            out.notes.push(Note { id, end: n.end, paras: np });
                        }
                        id
                    }
                };
                let mut mark = cf.clone();
                mark.position = 0;
                cur.insert(cur.len(), &note_char(id).to_string(), mark);
                continue;
            }
            if let Some(ii) = r.image {
                if o.pictures {
                    pictures.push(ii);
                }
                continue;
            }
            let text = if o.quotes { smart_quotes(&r.text, prev) } else { r.text.clone() };
            prev = text.chars().last().or(prev);
            // A page break splits the paragraph: what follows starts on the next Lienzo.
            let mut parts = text.split('\u{000C}').peekable();
            while let Some(part) = parts.next() {
                if !part.is_empty() {
                    let n = cur.len();
                    cur.insert(n, part, cf.clone());
                }
                if parts.peek().is_some() {
                    if cur.runs.is_empty() {
                        cur.runs.push(Run { len: 0, fmt: cf.clone() });
                    }
                    cur.normalize();
                    let mut next = Para::new("", &name, base_cf.clone(), pf.clone());
                    next.runs.clear();
                    next.fmt.start = ParaStart::NextPage;
                    let done = std::mem::replace(&mut cur, next);
                    if done.len() > 0 {
                        paras.push(done);
                    } else {
                        // An empty paragraph that only broke the page: the next one starts there.
                        cur.fmt.start = ParaStart::NextPage;
                    }
                }
            }
        }
        if cur.runs.is_empty() {
            cur.runs.push(Run { len: 0, fmt: base_cf.clone() });
        }
        cur.normalize();
        let broke = p.runs.iter().any(|r| r.text.contains('\u{000C}'));
        let start = cur.fmt.start;
        if cur.len() == 0 && broke && pictures.is_empty() {
            // It ended with a page break: the next paragraph starts the new Lienzo.
            *pending_page = true;
        } else if !(cur.len() == 0 && !pictures.is_empty()) {
            paras.push(cur);
        }
        // Pictures: each on a paragraph of its own, anchored there.
        let mut objs = vec![];
        for (k, ii) in pictures.iter().enumerate() {
            let Some(img) = self.imp.images.get(*ii) else { continue };
            let Ok(dynimg) = image::load_from_memory(&img.data) else {
                out.warnings.push("Una imagen no se pudo leer".into());
                continue;
            };
            let rgba = dynimg.to_rgba8();
            let (w, h) = rgba.dimensions();
            let Some(pm) = crate::fileio::pixmap_from_rgba(w, h, rgba.as_raw()) else { continue };
            let (dw, dh) = if img.w > 0.0 && img.h > 0.0 { (img.w, img.h) } else { (w as f64 * 0.75, h as f64 * 0.75) };
            let mut q = Para::new("", &name, base_cf.clone(), ParaFmt { space_before: 4.0, space_after: 6.0, list: ListKind::None, start: ParaStart::Anywhere, ..pf.clone() });
            if k == 0 && paras.is_empty() {
                q.fmt.start = start;
            }
            paras.push(q);
            objs.push((paras.len() - 1, Anchored::Picture(pm, dw, dh)));
        }
        (paras, objs)
    }

    /// A table read as PressCraft's: its cells' text, merged cells, header rows and column widths.
    fn table(&self, t: &ImpTable) -> TableData {
        let rows = t.rows.len().max(1);
        // The grid: each cell where it starts, spans marking the places they cover.
        let mut taken: Vec<Vec<bool>> = vec![];
        let mut placed: Vec<(usize, usize, &ImpCell)> = vec![];
        for (r, row) in t.rows.iter().enumerate() {
            while taken.len() <= r {
                taken.push(vec![]);
            }
            let mut c = 0;
            for cell in row {
                while taken[r].get(c).copied().unwrap_or(false) {
                    c += 1;
                }
                let (cs, rs) = (cell.colspan.max(1) as usize, cell.rowspan.max(1) as usize);
                for rr in r..r + rs {
                    while taken.len() <= rr {
                        taken.push(vec![]);
                    }
                    for cc in c..c + cs {
                        if taken[rr].len() <= cc {
                            taken[rr].resize(cc + 1, false);
                        }
                        taken[rr][cc] = true;
                    }
                }
                placed.push((r, c, cell));
                c += cs;
            }
        }
        let cols = taken.iter().map(|r| r.len()).max().unwrap_or(1).max(t.col_widths.len()).max(1);
        let rows = rows.max(taken.len());
        let widths: Vec<f64> = if t.col_widths.len() == cols && t.col_widths.iter().all(|w| *w > 0.0) { t.col_widths.clone() } else { vec![96.0; cols] };
        let total_w: f64 = widths.iter().sum::<f64>().max(1.0);
        let size = self.body.1.size.max(6.0);
        let mut tb = TableData::new(total_w, rows as f64 * size * 2.0, rows, cols);
        tb.col_w = widths.iter().map(|w| w / total_w).collect();
        tb.family = self.body.1.family.clone();
        tb.style = self.body.1.style.clone();
        tb.size = size;
        let mut heights = vec![size * 1.9; rows];
        for (r, c, cell) in &placed {
            let text: String = cell
                .paras
                .iter()
                .map(|p| p.runs.iter().filter(|r| r.note.is_none() && r.image.is_none()).map(|r| r.text.replace('\u{000C}', "")).collect::<String>())
                .collect::<Vec<_>>()
                .join("\n");
            let text = if self.o.quotes { smart_quotes(&text, None) } else { text };
            tb.set_cell(*r, *c, &text);
            let (cs, rs) = (cell.colspan.max(1) as usize, cell.rowspan.max(1) as usize);
            if cs > 1 || rs > 1 {
                tb.merge(*r, *c, (r + rs - 1).min(rows - 1), (c + cs - 1).min(cols - 1));
            }
            if let Some(sh) = cell.shading {
                tb.set_cell_look(*r, *c, Some(rgb(sh)), None);
            }
            // Room for its lines (roughly: its characters across its width).
            let w: f64 = widths[*c..(*c + cs).min(cols)].iter().sum::<f64>().max(20.0);
            let per_line = ((w - 8.0) / (size * 0.5)).max(4.0);
            let lines: f64 = text.split('\n').map(|l| (l.chars().count() as f64 / per_line).ceil().max(1.0)).sum();
            if rs == 1 {
                heights[*r] = heights[*r].max(lines * size * 1.25 + size * 0.8);
            }
        }
        tb.set_row_heights(&heights);
        if t.header_rows > 0 {
            tb.header = true;
            tb.heads = t.header_rows.min(rows);
            tb.repeat_header = true;
        }
        tb.keep_whole = false;
        tb
    }
}

impl App {
    /// A text file to import: read now, then its window (what to keep and how).
    pub fn start_text_import(&mut self, path: &Path, mode: ImportMode, now: f64) {
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
        let name = path.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        // Styles from another PressCraft document.
        if mode == ImportMode::Styles && matches!(ext.as_str(), "pdf" | "presscraft") {
            match crate::fileio::open_any(path) {
                Ok(d) => {
                    let st = ImportState { path: path.to_path_buf(), name, ext, doc: ImpDoc::default(), pc_styles: Some((d.para_styles, d.char_styles)), mode, keep_styles: true, conflict: Conflict::Rename, quotes: false, join_lines: false, pictures: false, notes: false };
                    self.dialog = Some(crate::dialogs::Dialog::Text(Box::new(crate::textdialogs::TextDialog::Import(Box::new(st)))));
                }
                Err(e) => self.notify(format!("No se pudo leer {}: {e}", path.display()), now),
            }
            return;
        }
        match crate::docimport::read_file(path) {
            Ok(doc) => {
                let plain = matches!(ext.as_str(), "txt" | "text" | "md");
                let st = ImportState { path: path.to_path_buf(), name, ext, doc, pc_styles: None, mode, keep_styles: true, conflict: Conflict::Rename, quotes: plain, join_lines: false, pictures: true, notes: true };
                self.dialog = Some(crate::dialogs::Dialog::Text(Box::new(crate::textdialogs::TextDialog::Import(Box::new(st)))));
            }
            Err(e) => self.notify(format!("No se pudo leer {}: {e}", path.display()), now),
        }
    }

    /// The import window: what comes in and how styles meet the document's.
    pub(crate) fn import_dialog(&mut self, ui: &mut eframe::egui::Ui, st: &mut ImportState, escape: bool) -> bool {
        use crate::theme::Tip;
        use eframe::egui::{self, RichText};
        let pal = self.pal;
        let now = ui.ctx().input(|i| i.time);
        let mut close = escape;
        ui.set_width(470.0);
        let d = &st.doc;
        let (np, nc) = match &st.pc_styles {
            Some((p, c)) => (p.len(), c.len()),
            None => (d.styles.iter().filter(|s| s.kind == ImpStyleKind::Paragraph).count(), d.styles.iter().filter(|s| s.kind == ImpStyleKind::Character).count()),
        };
        let paras = d.blocks.iter().filter(|b| matches!(b, ImpBlock::Para(_))).count();
        let tables = d.blocks.len() - paras;
        let (foot, end) = (d.notes.iter().filter(|n| !n.end).count(), d.notes.iter().filter(|n| n.end).count());
        let summary = if st.mode == ImportMode::Styles {
            format!("{np} estilos de párrafo y {nc} de carácter.")
        } else {
            let mut s = format!("{paras} párrafos");
            if tables > 0 {
                s += &format!(", {tables} tabla{}", if tables == 1 { "" } else { "s" });
            }
            if !d.images.is_empty() {
                s += &format!(", {} imagen{}", d.images.len(), if d.images.len() == 1 { "" } else { "es" });
            }
            if foot + end > 0 {
                s += &format!(", {} nota{}", foot + end, if foot + end == 1 { "" } else { "s" });
            }
            s + &format!("; {np} estilos de párrafo y {nc} de carácter.")
        };
        ui.label(RichText::new(summary).color(pal.muted));
        for w in d.warnings.iter().take(4) {
            ui.label(RichText::new(format!("• {w}")).size(11.5).color(pal.warn));
        }
        ui.add_space(6.0);
        if st.mode != ImportMode::Styles && !st.is_plain() {
            crate::theme::segmented(ui, &pal, &mut st.keep_styles, &[(true, "Conservar estilos y formato"), (false, "Solo el texto")], 470.0);
        }
        if st.keep_styles && !st.is_plain() {
            ui.add_space(4.0);
            ui.label(RichText::new("Si un estilo se llama como uno del documento").size(12.0).color(pal.muted));
            crate::theme::segmented(ui, &pal, &mut st.conflict, &[(Conflict::Rename, "Traer el del archivo con otro nombre"), (Conflict::Theirs, "Redefinir el del documento"), (Conflict::Ours, "Usar el del documento")], 470.0);
        }
        if st.mode != ImportMode::Styles {
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                crate::theme::checkbox(ui, &mut st.quotes, "Comillas tipográficas");
                if !st.is_plain() {
                    crate::theme::checkbox(ui, &mut st.pictures, "Imágenes");
                    crate::theme::checkbox(ui, &mut st.notes, "Notas al pie y al final");
                } else {
                    crate::theme::checkbox(ui, &mut st.join_lines, "Unir las líneas de cada párrafo").tip("Una línea en blanco separa los párrafos");
                }
            });
            let where_ = match st.mode {
                ImportMode::Open => "Se abre como documento nuevo de Form, con los Lienzos que haga falta.",
                ImportMode::Place { .. } => {
                    if self.tab().is_some_and(|t| t.text.is_some()) {
                        "Va en el texto, donde está el cursor."
                    } else if self.tab().is_some_and(|t| t.selected().iter().any(|n| matches!(n.kind, Kind::Text(_)))) {
                        "Reemplaza el texto del marco elegido."
                    } else {
                        "Va en un marco nuevo dentro de los márgenes; se añaden Lienzos si no cabe."
                    }
                }
                ImportMode::Styles => "",
            };
            crate::theme::note(ui, where_);
        }
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            if crate::dialogs_ui::secondary(ui, "Cancelar") {
                close = true;
            }
            if crate::dialogs_ui::primary(ui, &pal, if st.mode == ImportMode::Styles { "Importar estilos" } else { "Importar" }) {
                self.run_import(st, now);
                close = true;
            }
        });
        let _ = egui::Id::NULL;
        close
    }

    /// The body style a document's plain text goes in.
    fn body_style(doc: &Document) -> (String, CharFmt, ParaFmt) {
        for n in ["Cuerpo", "[Párrafo básico]"] {
            if let Some(s) = doc.para_style(n) {
                return (s.name.clone(), s.char.clone(), s.para.clone());
            }
        }
        ("[Párrafo básico]".into(), CharFmt::default(), ParaFmt::default())
    }

    pub fn run_import(&mut self, st: &ImportState, now: f64) {
        // Styles from a PressCraft document: added or meeting the document's as chosen.
        if let Some((ps, cs)) = &st.pc_styles {
            let (ps, cs, conflict) = (ps.clone(), cs.clone(), st.conflict);
            let mut n = 0;
            self.edit("Importar estilos de texto", |t| {
                for s in ps {
                    match (t.doc.para_style(&s.name).is_some(), conflict) {
                        (false, _) => t.doc.para_styles.push(s),
                        (true, Conflict::Theirs) => crate::textstyles::redefine_para_style(&mut t.doc, &s.name.clone(), s),
                        (true, Conflict::Rename) => {
                            let taken: Vec<String> = t.doc.para_styles.iter().map(|x| x.name.clone()).collect();
                            t.doc.para_styles.push(ParaStyle { name: crate::textstyles::free_name(&s.name, &taken), ..s });
                        }
                        (true, Conflict::Ours) => continue,
                    }
                    n += 1;
                }
                for s in cs {
                    match (t.doc.char_styles.iter().any(|x| x.name == s.name), conflict) {
                        (false, _) => t.doc.char_styles.push(s),
                        (true, Conflict::Theirs) => crate::textstyles::redefine_char_style(&mut t.doc, &s.name.clone(), s),
                        (true, Conflict::Rename) => {
                            let taken: Vec<String> = t.doc.char_styles.iter().map(|x| x.name.clone()).collect();
                            t.doc.char_styles.push(CharStyle { name: crate::textstyles::free_name(&s.name, &taken), ..s });
                        }
                        (true, Conflict::Ours) => continue,
                    }
                    n += 1;
                }
            });
            self.notify(format!("{n} estilos importados"), now);
            return;
        }
        let opts_for = |doc: &Document| MapOpts { keep_styles: st.keep_styles, conflict: st.conflict, quotes: st.quotes, join_lines: st.join_lines, pictures: st.pictures, notes: st.notes, body: App::body_style(doc) };
        match st.mode {
            ImportMode::Open => {
                let stem = st.path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "Documento".into());
                let doc = document_from(&st.doc, &stem, &|d| opts_for(d), &self.fonts);
                let mut tab = DocTab::new(doc, None);
                tab.touch();
                self.docs.push(tab);
                self.active = self.docs.len() - 1;
                if !self.settings.modes.contains(&Persona::Layout) {
                    self.settings.modes.push(Persona::Layout);
                }
                self.persona = Persona::Layout;
                self.settings.add_recent(&st.path);
                self.dialog = None;
            }
            ImportMode::Place { page } => {
                let Some(tab) = self.tab() else { return };
                let opts = opts_for(&tab.doc);
                let m = map_doc(&st.doc, &opts, &self.fonts, &tab.doc.para_styles, &tab.doc.char_styles);
                let caret = tab.text.clone();
                let frame = tab.selected().iter().find(|n| matches!(n.kind, Kind::Text(_))).map(|n| n.id);
                let warnings = m.warnings.clone();
                self.edit("Colocar texto", |t| {
                    let page = page.min(t.doc.pages.len().saturating_sub(1));
                    match (&caret, frame) {
                        // Into the text at the caret.
                        (Some(te), _) => {
                            let at = te.caret;
                            let Some(s) = t.doc.story_mut(te.story) else { return };
                            let tail = s.paras.get_mut(at.0).map(|p| p.split(at.1));
                            let insert_at = at.0 + 1;
                            let n = m.paras.len();
                            let sid = te.story;
                            place_mapped_at(&mut t.doc, sid, m, insert_at, page);
                            if let Some(s) = t.doc.story_mut(sid) {
                                if let Some(mut tail) = tail {
                                    // The paragraph the caret split goes on after what came in.
                                    if tail.len() > 0 {
                                        tail.anchor = None;
                                        s.paras.insert((insert_at + n).min(s.paras.len()), tail);
                                    }
                                }
                                // An empty first half goes.
                                if s.paras.get(at.0).is_some_and(|p| p.len() == 0 && p.anchor.is_none()) && s.paras.len() > 1 {
                                    s.paras.remove(at.0);
                                }
                            }
                            t.text = None;
                        }
                        // The frame chosen: its story replaced.
                        (None, Some(fid)) => {
                            let sid = match t.doc.get(fid).map(|n| &n.kind) {
                                Some(Kind::Text(td)) => td.story,
                                _ => return,
                            };
                            if let Some(s) = t.doc.story_mut(sid) {
                                s.paras.clear();
                                s.notes.clear();
                            }
                            let pg = t.doc.find(fid).map(|p| p.page).unwrap_or(page);
                            place_mapped_at(&mut t.doc, sid, m, 0, pg);
                        }
                        // A new frame inside the margins that flows on to new Lienzos.
                        (None, None) => {
                            if t.doc.auto_frame.is_none() {
                                t.doc.auto_frame = Some(crate::autoframe::AutoFrame { columns: 1, gutter: 12.0, inset: 0.0 });
                            }
                            let r = page_area(&t.doc, page);
                            let sid = t.doc.new_id();
                            let id = t.doc.new_id();
                            let af = t.doc.auto_frame.unwrap_or_default();
                            let td = TextData {
                                kind: TextKind::Frame,
                                w: r.width(),
                                h: r.height(),
                                xf: Xf::translate(r.x0, r.y0),
                                story: sid,
                                columns: af.columns.max(1),
                                gutter: af.gutter,
                                inset: af.inset,
                                valign: VAlign::Top,
                                fill: Paint::None,
                                stroke: StrokeStyle::default(),
                                opts: FrameOpts { auto: true, ..Default::default() },
                            };
                            t.doc.stories.push(Story::new(sid, vec![], vec![id]));
                            t.insert(page, Node::new(id, "Texto colocado", Kind::Text(td)));
                            place_mapped_at(&mut t.doc, sid, m, 0, page);
                            t.sel = vec![id];
                        }
                    }
                });
                if let Some(w) = warnings.first() {
                    self.notify(w.clone(), now);
                }
            }
            ImportMode::Styles => {
                let Some(tab) = self.tab() else { return };
                let opts = MapOpts { keep_styles: true, ..opts_for(&tab.doc) };
                let m = map_doc(&st.doc, &opts, &self.fonts, &tab.doc.para_styles, &tab.doc.char_styles);
                let n = m.para_styles.len() + m.char_styles.len() + m.redefine_para.len() + m.redefine_char.len();
                self.edit("Importar estilos de texto", |t| add_styles(&mut t.doc, &m));
                self.notify(format!("{n} estilos importados"), now);
            }
        }
    }
}

/// A new Form document from a read file: its page size, margins and columns, an automatic text
/// frame with its text (Lienzos are added as it flows), its styles, and its header and footer on
/// the master Lienzo.
pub fn document_from(imp: &ImpDoc, stem: &str, opts_for: &dyn Fn(&Document) -> MapOpts, fonts: &FontDb) -> Document {
    let page = imp.page.clone().unwrap_or(ImpPage { w: 595.28, h: 841.89, margins: [56.7; 4], columns: 1, gutter: 12.0 });
    let title = imp.title.clone().filter(|t| !t.trim().is_empty()).unwrap_or_else(|| stem.to_string());
    let mut doc = crate::sample::new_document(&crate::sample::NewDoc {
        title,
        kind: DocKind::Layout,
        w: page.w.max(72.0),
        h: page.h.max(72.0),
        pages: 1,
        facing: false,
        margins: page.margins[0],
        columns: page.columns.max(1),
        gutter: page.gutter.max(0.0),
        bleed: 0.0,
        dpi: 72.0,
        unit: Unit::Mm,
        color: ColorMode::Rgb,
        profile: None,
        transparent: false,
    });
    // The file's margins (top, right, bottom, left) as PressCraft's (top, inside, bottom,
    // outside).
    let [t, r, b, l] = page.margins;
    for pg in doc.pages.iter_mut().chain(doc.masters.iter_mut()) {
        pg.margins = [t, l, b, r];
    }
    crate::autoframe::install(&mut doc, crate::autoframe::AutoFrame { columns: page.columns.max(1), gutter: page.gutter.max(0.0), inset: 0.0 });
    let m = map_doc(imp, &opts_for(&doc), fonts, &doc.para_styles.clone(), &doc.char_styles.clone());
    let sid = doc.stories.last().map(|s| s.id).unwrap_or(0);
    place_mapped(&mut doc, sid, m, 0, true);
    doc
}

/// The area inside a Lienzo's margins.
fn page_area(doc: &Document, page: usize) -> kurbo::Rect {
    let Some(pg) = doc.pages.get(page) else { return kurbo::Rect::new(36.0, 36.0, 400.0, 600.0) };
    let [top, inside, bottom, outside] = pg.margins;
    let left_hand = doc.facing && page % 2 == 1;
    let (l, r) = if left_hand { (outside, inside) } else { (inside, outside) };
    kurbo::Rect::new(l, top, (pg.w - r).max(l + 24.0), (pg.h - bottom).max(top + 24.0))
}

fn add_styles(doc: &mut Document, m: &Mapped) {
    for s in &m.para_styles {
        if doc.para_style(&s.name).is_none() {
            doc.para_styles.push(s.clone());
        }
    }
    for s in &m.char_styles {
        if !doc.char_styles.iter().any(|c| c.name == s.name) {
            doc.char_styles.push(s.clone());
        }
    }
    for (old, s) in &m.redefine_para {
        crate::textstyles::redefine_para_style(doc, old, s.clone());
    }
    for (old, s) in &m.redefine_char {
        crate::textstyles::redefine_char_style(doc, old, s.clone());
    }
}

/// What a file brings put in story `sid` from paragraph `at`: its styles in the document, its
/// paragraphs, notes (their ids after the story's own) and anchored objects (on Lienzo `page`).
fn place_mapped_at(doc: &mut Document, sid: u64, mut m: Mapped, at: usize, page: usize) {
    add_styles(doc, &m);
    // Notes keep their marks: their ids move after the story's own.
    let base = doc.story(sid).map(|s| s.next_note_id().saturating_sub(1)).unwrap_or(0);
    if base > 0 {
        let shift = |c: char| note_of(c).map(|id| note_char(id + base)).unwrap_or(c);
        for p in &mut m.paras {
            if p.text.chars().any(|c| note_of(c).is_some()) {
                p.text = p.text.chars().map(shift).collect();
            }
        }
        for n in &mut m.notes {
            n.id += base;
        }
    }
    // The column the objects fit in.
    let width = doc.story(sid).and_then(|s| s.frames.first()).and_then(|f| match doc.get(*f).map(|n| &n.kind) {
        Some(Kind::Text(t)) => crate::compose::frame_columns(t).first().map(|c| c.1 - c.0),
        _ => None,
    });
    let xf = doc.story(sid).and_then(|s| s.frames.first()).and_then(|f| match doc.get(*f).map(|n| &n.kind) {
        Some(Kind::Text(t)) => Some(t.xf.clone()),
        _ => None,
    });
    let mut paras = std::mem::take(&mut m.paras);
    for (pi, obj) in std::mem::take(&mut m.objects) {
        let Some(p) = paras.get_mut(pi) else { continue };
        let id = doc.new_id();
        let node = match obj {
            Anchored::Table(mut tb) => {
                if let Some(w) = width {
                    // As wide as the column: its columns keep their proportions.
                    tb.w = w.max(40.0);
                }
                Node::new(id, "Tabla", Kind::Shape(ShapeData { geom: Geom::Table(Box::new(tb)), fill: Paint::None, stroke: StrokeStyle::default(), xf: xf.clone().unwrap_or_default(), frame: false }))
            }
            Anchored::Picture(pm, w, h) => {
                let (mut dw, mut dh) = (w.max(1.0), h.max(1.0));
                if let Some(cw) = width {
                    if dw > cw {
                        dh *= cw / dw;
                        dw = cw;
                    }
                }
                let s = kurbo::Affine::scale_non_uniform(dw / pm.width() as f64, dh / pm.height() as f64);
                Node::new(id, "Imagen", Kind::Pixel(PixelData { raster: Raster(std::sync::Arc::new(pm)), xf: Xf::from(s), source: None }))
            }
        };
        let pi = page.min(doc.pages.len().saturating_sub(1));
        if let Some(pg) = doc.pages.get_mut(pi) {
            if let Some(l) = pg.layers.first_mut() {
                l.children.push(node);
            }
        }
        p.anchor = Some(id);
    }
    if let Some(s) = doc.story_mut(sid) {
        let at = at.min(s.paras.len());
        s.paras.splice(at..at, paras);
        s.notes.extend(m.notes);
        if s.paras.is_empty() {
            s.paras.push(Para::new("", "[Párrafo básico]", CharFmt::default(), ParaFmt::default()));
        }
    }
}

/// A new document's story filled (its first paragraph replaced), and the header and footer as
/// text frames on its master Lienzo.
fn place_mapped(doc: &mut Document, sid: u64, mut m: Mapped, page: usize, replace: bool) {
    let header = std::mem::take(&mut m.header);
    let footer = std::mem::take(&mut m.footer);
    if replace {
        if let Some(s) = doc.story_mut(sid) {
            s.paras.clear();
        }
    }
    place_mapped_at(doc, sid, m, 0, page);
    // Header and footer on the master (A-Maestro): above and below the margins.
    let Some(master) = doc.masters.first().cloned() else { return };
    let [top, inside, bottom, outside] = master.margins;
    for (paras, at_top) in [(header, true), (footer, false)] {
        if paras.iter().all(|p| p.text.trim().is_empty()) {
            continue;
        }
        let h = (if at_top { top } else { bottom } * 0.6).max(14.0);
        let y = if at_top { (top - h - 6.0).max(4.0) } else { master.h - bottom + 6.0 };
        let sid = doc.new_id();
        let id = doc.new_id();
        let td = TextData {
            kind: TextKind::Frame,
            w: (master.w - inside - outside).max(40.0),
            h,
            xf: Xf::translate(inside, y),
            story: sid,
            columns: 1,
            gutter: 12.0,
            inset: 0.0,
            valign: if at_top { VAlign::Bottom } else { VAlign::Top },
            fill: Paint::None,
            stroke: StrokeStyle::default(),
            opts: FrameOpts::default(),
        };
        doc.stories.push(Story::new(sid, paras, vec![id]));
        if let Some(m) = doc.masters.first_mut() {
            if let Some(l) = m.layers.first_mut() {
                l.children.push(Node::new(id, if at_top { "Encabezado" } else { "Pie de página" }, Kind::Text(td)));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fonts() -> FontDb {
        FontDb::quick()
    }

    fn imp() -> ImpDoc {
        let heading = ImpStyle { id: "H1".into(), name: "Título 1".into(), kind: ImpStyleKind::Paragraph, based_on: Some("N".into()), next: Some("N".into()), para: ImpPara { before: Some(12.0), outline_level: Some(0), ..Default::default() }, chars: ImpChar { bold: Some(true), size: Some(18.0), ..Default::default() }, list: None, is_default: false };
        let normal = ImpStyle { id: "N".into(), name: "Normal".into(), kind: ImpStyleKind::Paragraph, based_on: None, next: None, para: ImpPara { after: Some(6.0), ..Default::default() }, chars: ImpChar { size: Some(11.0), ..Default::default() }, list: None, is_default: true };
        let strong = ImpStyle { id: "S".into(), name: "Énfasis fuerte".into(), kind: ImpStyleKind::Character, based_on: None, next: None, para: ImpPara::default(), chars: ImpChar { bold: Some(true), color: Some([192, 0, 0]), ..Default::default() }, list: None, is_default: false };
        let run = |t: &str| ImpRun { text: t.into(), ..Default::default() };
        let list = ImpList { id: "1".into(), level: 1, kind: ImpListKind::Bullet("◦".into()), start: 1, chain: false, suffix: String::new(), prefix: String::new(), left: Some(72.0), hanging: Some(18.0) };
        ImpDoc {
            styles: vec![normal, heading, strong],
            blocks: vec![
                ImpBlock::Para(ImpParagraph { style: Some("H1".into()), runs: vec![run("Capítulo")], ..Default::default() }),
                ImpBlock::Para(ImpParagraph { style: None, runs: vec![run("Uno "), ImpRun { text: "dos".into(), style: Some("S".into()), ..Default::default() }, ImpRun { note: Some(0), ..Default::default() }, run(" \"tres\"\u{000C}cuatro")], ..Default::default() }),
                ImpBlock::Para(ImpParagraph { runs: vec![run("punto")], list: Some(list), ..Default::default() }),
                ImpBlock::Table(ImpTable { rows: vec![vec![ImpCell { paras: vec![ImpParagraph { runs: vec![run("A")], ..Default::default() }], colspan: 2, rowspan: 1, shading: None }], vec![ImpCell { paras: vec![], colspan: 1, rowspan: 1, shading: None }, ImpCell { paras: vec![ImpParagraph { runs: vec![run("B")], ..Default::default() }], colspan: 1, rowspan: 1, shading: None }]], header_rows: 1, col_widths: vec![100.0, 50.0] }),
            ],
            notes: vec![ImpNote { end: false, paras: vec![ImpParagraph { runs: vec![run("Una nota.")], ..Default::default() }] }],
            ..Default::default()
        }
    }

    #[test]
    fn styles_paragraphs_notes_tables() {
        let f = fonts();
        let body = ("[Párrafo básico]".to_string(), CharFmt::default(), ParaFmt::default());
        let o = MapOpts { keep_styles: true, conflict: Conflict::Rename, quotes: true, join_lines: false, pictures: true, notes: true, body };
        let existing = vec![ParaStyle { name: "Normal".into(), based_on: None, next: None, char: CharFmt::default(), para: ParaFmt::default() }];
        let m = map_doc(&imp(), &o, &f, &existing, &[]);
        // "Normal" was there: the file's comes in renamed; the heading is based on it.
        let h = m.para_styles.iter().find(|s| s.name == "Título 1").expect("heading style");
        assert_eq!(h.char.size, 18.0);
        assert!(h.char.style.to_lowercase().contains("bold"));
        assert_eq!(h.based_on.as_deref(), Some("Normal 2"));
        assert_eq!(h.next.as_deref(), Some("Normal 2"));
        assert_eq!(h.para.space_before, 12.0);
        let cs = m.char_styles.iter().find(|c| c.name == "Énfasis fuerte").expect("char style");
        assert_eq!(cs.color, Some(Rgba::hex(0xC00000)));
        // The body paragraph: its character style on «dos», the note's mark, typographic quotes,
        // and the page break splitting it.
        let p = &m.paras[1];
        assert_eq!(p.style, "Normal 2");
        assert!(p.text.starts_with("Uno dos"));
        assert_eq!(p.fmt_at(4).char_style.as_deref(), Some("Énfasis fuerte"));
        assert!(p.text.chars().any(|c| note_of(c) == Some(1)));
        assert!(p.text.contains('“') && p.text.contains('”'));
        assert_eq!(m.paras[2].text, "cuatro");
        assert_eq!(m.paras[2].fmt.start, ParaStart::NextPage);
        assert_eq!(m.notes.len(), 1);
        assert_eq!(m.notes[0].paras[0].text, "Una nota.");
        // The list item: level 2, its bullet, the mark hanging before its text.
        let li = &m.paras[3];
        assert_eq!(li.fmt.list, ListKind::Bullet);
        assert_eq!(li.fmt.list_level, 1);
        assert_eq!(li.fmt.list_style.bullet, "◦");
        assert_eq!(li.fmt.left_indent, 54.0);
        // The table: anchored on its own paragraph, merged header cell.
        let (pi, obj) = m.objects.first().expect("table");
        assert_eq!(*pi, 4);
        match obj {
            Anchored::Table(tb) => {
                assert_eq!((tb.rows, tb.cols), (2, 2));
                assert_eq!(tb.merges, vec![[0, 0, 0, 1]]);
                assert!(tb.header && tb.heads == 1);
                assert!((tb.col_w[0] - 2.0 / 3.0).abs() < 1e-6);
            }
            _ => panic!("a table"),
        }
    }

    /// The real files (from LibreOffice and by hand) open as Form documents: their styles, notes,
    /// page break, table, picture and footer with the page number, all set without overflow.
    #[test]
    fn real_files_open_as_form_documents() {
        let fonts = fonts();
        let files: [(&str, &[u8]); 4] = [("docx", include_bytes!("testdata/import/rico.docx")), ("odt", include_bytes!("testdata/import/rico.odt")), ("rtf", include_bytes!("testdata/import/rico.rtf")), ("fodt", include_bytes!("testdata/import/rico.fodt"))];
        for (ext, bytes) in files {
            let imp = crate::docimport::read_bytes(bytes, ext).expect(ext);
            let opts = |d: &Document| MapOpts { keep_styles: true, conflict: Conflict::Rename, quotes: false, join_lines: false, pictures: true, notes: true, body: App::body_style(d) };
            let doc = document_from(&imp, "rico", &opts, &fonts);
            let mut tab = DocTab::new(doc, None);
            tab.relayout(&fonts);
            let d = &tab.doc;
            assert!(d.para_styles.iter().any(|s| s.name.starts_with("Título 1") && (s.char.size - 18.0).abs() < 0.6), "{ext}: heading style");
            assert!(d.char_styles.iter().any(|c| c.name.contains("Énfasis fuerte")), "{ext}: character style");
            let s = d.stories.iter().max_by_key(|s| s.paras.len()).expect("story");
            assert!(s.notes.iter().any(|n| !n.end) && s.notes.iter().any(|n| n.end), "{ext}: notes");
            assert!(d.pages.len() >= 2, "{ext}: the page break gives a second Lienzo ({})", d.pages.len());
            let anchored: Vec<u64> = s.paras.iter().filter_map(|p| p.anchor).collect();
            assert!(anchored.iter().any(|id| matches!(d.get(*id).map(|n| &n.kind), Some(Kind::Shape(ShapeData { geom: Geom::Table(_), .. })))), "{ext}: table");
            assert!(anchored.iter().any(|id| matches!(d.get(*id).map(|n| &n.kind), Some(Kind::Pixel(_)))), "{ext}: picture");
            assert!(d.stories.iter().any(|s| s.paras.iter().any(|p| p.text.contains(FIELD_PAGE))), "{ext}: footer with the page number");
            assert!(tab.layouts.values().all(|l| !l.overset), "{ext}: nothing overset");
            assert!(s.paras.iter().any(|p| p.text.contains('á') || p.text.contains('ñ')), "{ext}: accents");
        }
    }

    #[test]
    fn quotes() {
        assert_eq!(smart_quotes("dijo \"hola\" y 'adiós' l'eau", None), "dijo “hola” y ‘adiós’ l’eau");
    }
}
