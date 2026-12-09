//! Form's automatic text frame: a text frame inside the margins of every Lienzo, all threaded in
//! one story; while its text overflows, Lienzos are added after the last one (each with its own
//! frame, linked), and the empty ones it added at its end go away again when the text shrinks.

use crate::compose::StoryLayout;
use crate::model::*;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// The frames' setup: columns, the gutter between them and the inset round their text (points).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct AutoFrame {
    pub columns: u32,
    pub gutter: f64,
    pub inset: f64,
}

impl Default for AutoFrame {
    fn default() -> Self {
        AutoFrame { columns: 1, gutter: 12.0, inset: 0.0 }
    }
}

/// The most Lienzos an overflowing story may add at once (a safety stop).
const MAX_ADDED: usize = 2000;

/// The rectangle inside a Lienzo's margins (inside and outside swap on left-hand Lienzos).
fn inside_margins(doc: &Document, page: usize) -> kurbo::Rect {
    let Some(pg) = doc.pages.get(page) else { return kurbo::Rect::ZERO };
    let [top, inside, bottom, outside] = pg.margins;
    // Facing Lienzos: the first is a right-hand one, so odd ones are left-hand.
    let left_hand = doc.facing && page % 2 == 1;
    let (l, r) = if left_hand { (outside, inside) } else { (inside, outside) };
    let x1 = (pg.w - r).max(l + 12.0);
    let y1 = (pg.h - bottom).max(top + 12.0);
    kurbo::Rect::new(l, top, x1, y1)
}

/// A new automatic frame for the Lienzo `page`, in story `sid` (not yet threaded).
fn new_frame(doc: &mut Document, page: usize, sid: u64, af: AutoFrame) -> Node {
    let r = inside_margins(doc, page);
    let id = doc.new_id();
    let t = TextData {
        kind: TextKind::Frame,
        w: r.width(),
        h: r.height(),
        xf: Xf::translate(r.x0, r.y0),
        story: sid,
        columns: af.columns.max(1),
        gutter: af.gutter.max(0.0),
        inset: af.inset.max(0.0),
        valign: VAlign::Top,
        fill: Paint::None,
        stroke: StrokeStyle::default(),
        opts: FrameOpts { auto: true, ..Default::default() },
    };
    Node::new(id, "Marco de texto automático", Kind::Text(t))
}

fn put_on_page(doc: &mut Document, page: usize, n: Node) {
    if let Some(pg) = doc.pages.get_mut(page) {
        if pg.layers.is_empty() {
            return;
        }
        pg.layers[0].children.push(n);
    }
}

/// Sets up a new Form document: a frame on each Lienzo, threaded in one story (written in the
/// body style), and remembers the setup for the Lienzos the text adds.
pub fn install(doc: &mut Document, af: AutoFrame) {
    doc.auto_frame = Some(af);
    let sid = doc.new_id();
    let (cf, pf, style) = match doc.para_style("Cuerpo") {
        Some(s) => (s.char.clone(), s.para.clone(), s.name.clone()),
        None => (CharFmt::default(), ParaFmt::default(), "[Párrafo básico]".to_string()),
    };
    let mut frames = vec![];
    for page in 0..doc.pages.len() {
        let n = new_frame(doc, page, sid, af);
        frames.push(n.id);
        put_on_page(doc, page, n);
    }
    doc.stories.push(Story { id: sid, paras: vec![Para::new("", &style, cf, pf)], frames });
}

/// Is `id` an automatic frame?
fn is_auto(doc: &Document, id: u64) -> bool {
    matches!(doc.get(id).map(|n| &n.kind), Some(Kind::Text(t)) if t.opts.auto)
}

/// Characters of a story before paragraph `para`, char `ch` (paragraph breaks count one).
fn offset(story: &Story, para: usize, ch: usize) -> usize {
    story.paras.iter().take(para).map(|p| p.len() + 1).sum::<usize>() + ch
}

/// Adds or drops Lienzos for the stories that end in an automatic frame, from their layout:
/// enough new Lienzos (each with a frame threaded after the last) for an overflowing story, and
/// the empty Lienzos at its end that hold nothing but its frame. True when the document changed
/// (lay the text out again then).
pub fn reflow(doc: &mut Document, layouts: &HashMap<u64, StoryLayout>) -> bool {
    let Some(af) = doc.auto_frame else { return false };
    let mut changed = false;
    let sids: Vec<u64> = doc.stories.iter().map(|s| s.id).collect();
    for sid in sids {
        let Some(story) = doc.story(sid) else { continue };
        let Some(&last) = story.frames.last() else { continue };
        if !is_auto(doc, last) {
            continue;
        }
        let Some(lay) = layouts.get(&sid) else { continue };
        if lay.overset {
            // How much text the frames hold, and how many more frames the rest needs.
            let total = story.char_count().max(1);
            let held = lay.frames.iter().flat_map(|f| f.lines.iter()).map(|l| offset(story, l.para, l.end)).max().unwrap_or(0);
            let used = lay.frames.iter().filter(|f| !f.lines.is_empty()).count().max(1);
            let per = (held as f64 / used as f64).max(1.0);
            let more = (((total.saturating_sub(held)) as f64 / per).ceil() as usize).clamp(1, MAX_ADDED);
            let Some(at) = doc.find(last).filter(|p| !p.master).map(|p| p.page) else { continue };
            let src = doc.pages[at].clone();
            for k in 0..more {
                let id = doc.new_id();
                let mut pg = Page::new(id, "", src.w, src.h);
                pg.master = src.master;
                pg.bg = src.bg;
                pg.margins = src.margins;
                pg.columns = src.columns;
                pg.gutter = src.gutter;
                pg.own_setup = src.own_setup;
                // Its layers, empty, like the Lienzo it follows.
                pg.layers = src.layers.iter().map(|l| {
                    let mut e = l.clone();
                    e.id = doc.new_id();
                    e.children.clear();
                    e
                }).collect();
                if pg.layers.is_empty() {
                    let lid = doc.new_id();
                    pg.layers.push(Node::new(lid, "Capa 1", Kind::Group));
                }
                let index = at + 1 + k;
                doc.pages.insert(index, pg);
                let n = new_frame(doc, index, sid, af);
                let fid = n.id;
                put_on_page(doc, index, n);
                if let Some(s) = doc.story_mut(sid) {
                    s.frames.push(fid);
                }
            }
            changed = true;
        } else {
            // Empty frames at the end of the story, alone on their Lienzos: those Lienzos go.
            let frames = story.frames.clone();
            let mut drop: Vec<u64> = vec![];
            for (i, fid) in frames.iter().enumerate().rev() {
                if i == 0 || !is_auto(doc, *fid) {
                    break;
                }
                let empty = lay.frame(*fid).is_none_or(|f| f.lines.is_empty());
                let Some(p) = doc.find(*fid).filter(|p| !p.master) else { break };
                let alone = doc.pages.get(p.page).is_some_and(|pg| pg.layers.iter().map(|l| l.children.len()).sum::<usize>() == 1);
                if !empty || !alone || doc.pages.len() <= 1 {
                    break;
                }
                drop.push(*fid);
            }
            if drop.is_empty() {
                continue;
            }
            for fid in &drop {
                if let Some(p) = doc.find(*fid).filter(|p| !p.master).map(|p| p.page) {
                    doc.pages.remove(p);
                }
            }
            if let Some(s) = doc.story_mut(sid) {
                s.frames.retain(|f| !drop.contains(f));
            }
            changed = true;
        }
    }
    changed
}
