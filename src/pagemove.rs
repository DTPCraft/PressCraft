//! Objects dragged from one Lienzo onto another go to that Lienzo when they're let go: each page
//! keeps its objects in its own layers and units and draws them over its own paper, so an object
//! left belonging to the Lienzo it came from was hidden under the paper of the one it was dropped
//! on (drawn after it), missing from that Lienzo's export and print, and gone from view when its
//! own Lienzo scrolled away. While they're dragged over another Lienzo they're drawn over it.

use crate::app::DocTab;
use crate::model::*;
use kurbo::{Affine, Point};

/// The Lienzo (other than `page`) a page's object `n` is over: the one under its middle.
pub fn page_under(tab: &DocTab, page: usize, n: &Node) -> Option<usize> {
    let origins = tab.origins();
    let o = *origins.get(page)?;
    let c = n.box_page_bounds().or_else(|| n.page_bounds())?.center() + o.to_vec2();
    tab.pages().iter().enumerate().find(|(i, p)| *i != page && origins.get(*i).is_some_and(|q| kurbo::Rect::new(q.x, q.y, q.x + p.w, q.y + p.h).contains(c))).map(|(i, _)| i)
}

/// What leaves for another Lienzo with a node: itself (a member of a layer or of a plain group),
/// or the whole blend it's an end of; nothing for what a frame, a text or a picture holds.
fn movable(tab: &DocTab, id: u64) -> Option<NodePath> {
    let mut p = tab.doc.find(id)?;
    loop {
        if p.master != tab.masters_view || p.idx.len() < 2 {
            return None;
        }
        let parent = NodePath { master: p.master, page: p.page, idx: p.idx[..p.idx.len() - 1].to_vec() };
        let holder = tab.doc.node(&parent)?;
        if holder.blend_spec.is_none() {
            return holder.is_group().then_some(p);
        }
        p = parent;
    }
}

/// The objects that go to another Lienzo for the dragged `ids`: where each one is and the Lienzo
/// the dragged one's middle is over, each once.
fn leaving(tab: &DocTab, ids: &[u64]) -> Vec<(NodePath, usize)> {
    let mut out: Vec<(NodePath, usize)> = vec![];
    for id in ids {
        let (Some(p), Some(n)) = (movable(tab, *id), tab.doc.get(*id)) else { continue };
        let Some(to) = tab.doc.find(*id).and_then(|q| page_under(tab, q.page, n)) else { continue };
        if !out.iter().any(|(q, _)| *q == p) {
            out.push((p, to));
        }
    }
    out
}

/// Moves the objects `ids` whose middle is over another Lienzo onto that Lienzo, where they are on
/// the page (its own units), on top of the layer of the same name there (or of the layer new
/// objects go to). True when one moved. The Lienzo of the first one moved becomes the current one.
pub fn rehome(tab: &mut DocTab, ids: &[u64]) -> bool {
    let origins = tab.origins();
    let mut moves: Vec<(u64, usize, usize, String)> = vec![];
    for (p, to) in leaving(tab, ids) {
        let Some(id) = tab.doc.node(&p).map(|n| n.id) else { continue };
        let layer = tab.pages().get(p.page).and_then(|pg| pg.layers.get(p.idx[0])).map(|l| l.name.clone()).unwrap_or_default();
        moves.push((id, p.page, to, layer));
    }
    if moves.is_empty() {
        return false;
    }
    let first = moves[0].2;
    for (id, from, to, layer) in moves {
        let Some(mut n) = tab.doc.remove(id) else { continue };
        let (Some(a), Some(b)) = (origins.get(from), origins.get(to)) else { continue };
        // Where it is on the pasteboard, in the other Lienzo's units.
        n.transform_by(Affine::translate(*a - *b));
        let same = tab.pages().get(to).and_then(|pg| pg.layers.iter().rev().find(|l| l.is_group() && l.name == layer && !l.locked)).map(|l| l.id);
        let target = match same {
            Some(l) => l,
            None => tab.target_layer(to),
        };
        match tab.doc.get_mut(target) {
            Some(l) => l.children.push(n),
            None => {
                if let Some(pg) = tab.pages_mut().get_mut(to) {
                    pg.layers.push(n);
                }
            }
        }
    }
    tab.page = first;
    true
}

/// While the selection is dragged: the objects over another Lienzo (their own Lienzo, the
/// object), to draw over the Lienzos.
pub fn dragged_over(tab: &DocTab, drag: &crate::tools::Drag) -> Vec<(usize, Node)> {
    let crate::tools::Drag::MoveSel { moved: true, orig, .. } = drag else { return vec![] };
    let ids: Vec<u64> = orig.iter().map(|(id, _)| *id).collect();
    leaving(tab, &ids).into_iter().filter_map(|(p, _)| tab.doc.node(&p).map(|n| (p.page, n.clone()))).collect()
}

impl crate::app::App {
    /// PRESSCRAFT_TEST=pagedrag (Draw: Lienzos side by side) and =pagedragform (Form: one under
    /// the other): a document of two Lienzos, a red square on the first and a blue one on the
    /// second, the red one dragged onto the second Lienzo and let go there (=pagedraghold: still
    /// held for the picture; =pagedragundo: undone after; =pagedragredo: undone and done again;
    /// =pagedragsave: saved as a PressCraft PDF and opened again, the one opened in the picture).
    /// The Lienzos' objects are printed at the end.
    pub(crate) fn page_drag_test(&mut self) {
        let test = std::env::var("PRESSCRAFT_TEST").unwrap_or_default();
        // PRESSCRAFT_TEST=orient: the Lienzos bar, then every Lienzo laid on its side as its
        // «Lienzo apaisado» button does.
        if test == "orient" {
            match self.frame_no {
                100 => self.left_tab = 1,
                150 => self.turn_lienzos(true),
                _ => {}
            }
            return;
        }
        // PRESSCRAFT_TEST=orientstart: the window that makes a new document (Form), its format
        // turned with Orientación's «apaisado» button (the format stays chosen, its card turned).
        if test == "orientstart" {
            let at = eframe::egui::pos2(1132.0, 350.0);
            let button = |pressed: bool| eframe::egui::Event::PointerButton { pos: at, button: eframe::egui::PointerButton::Primary, pressed, modifiers: eframe::egui::Modifiers::NONE };
            match self.frame_no {
                20 => self.dialog = Some(crate::dialogs::Dialog::new_document(crate::app::Persona::Layout)),
                60 => self.pending_events.extend([eframe::egui::Event::PointerMoved(at), button(true)]),
                61 => self.pending_events.push(button(false)),
                _ => {}
            }
            return;
        }
        if !matches!(test.as_str(), "pagedrag" | "pagedragform" | "pagedraghold" | "pagedragundo" | "pagedragredo" | "pagedragsave") {
            return;
        }
        let form = test == "pagedragform";
        let f = self.frame_no;
        if f == 20 {
            let nd = crate::sample::NewDoc {
                title: "Dos Lienzos".into(),
                kind: if form { DocKind::Layout } else { DocKind::Vector },
                w: 300.0,
                h: 220.0,
                pages: 2,
                facing: false,
                margins: 18.0,
                columns: 1,
                gutter: 12.0,
                bleed: 0.0,
                dpi: 300.0,
                unit: Unit::Mm,
                color: ColorMode::Rgb,
                profile: None,
                transparent: false,
            };
            let mut tab = DocTab::new(crate::sample::new_document(&nd), None);
            for (page, c, name) in [(0usize, 0xE5484Du32, "Rojo"), (1, 0x0A84FF, "Azul")] {
                let id = tab.doc.new_id();
                let n = Node::new(id, name, Kind::Shape(ShapeData { geom: Geom::Rect { w: 80.0, h: 80.0, r: 0.0, rc: None, ck: None }, fill: Paint::Solid(Rgba::hex(c)), stroke: StrokeStyle::default(), xf: Xf::translate(40.0, 60.0), frame: false }));
                tab.insert(page, n);
            }
            tab.sel.clear();
            self.set_persona(if form { crate::app::Persona::Layout } else { crate::app::Persona::Vector });
            self.docs.push(tab);
            self.active = self.docs.len() - 1;
            self.set_tool(crate::tools::Tool::Move);
        }
        if f == 30 || f == 140 {
            // Both Lienzos in view (again in the document opened again).
            let ai = self.active;
            let rect = self.canvas_rect;
            let t = &mut self.docs[ai];
            let o = t.origins();
            let r = t.pages().iter().enumerate().map(|(i, p)| kurbo::Rect::new(o[i].x, o[i].y, o[i].x + p.w, o[i].y + p.h)).reduce(|a, b| a.union(b)).unwrap_or(kurbo::Rect::ZERO);
            crate::canvas::fit_rect(t, rect, r.inflate(30.0, 30.0));
            t.need_fit = false;
        }
        // The red square from the first Lienzo's middle to the second's.
        let Some(tab) = self.tab() else { return };
        let rect = self.canvas_rect;
        let from = crate::canvas::page_to_screen(tab, rect, 0, Point::new(80.0, 100.0));
        let to = crate::canvas::page_to_screen(tab, rect, 1, Point::new(200.0, 120.0));
        let ev = |e: &mut Vec<eframe::egui::Event>, pos: eframe::egui::Pos2, pressed: Option<bool>| {
            e.push(eframe::egui::Event::PointerMoved(pos));
            if let Some(p) = pressed {
                e.push(eframe::egui::Event::PointerButton { pos, button: eframe::egui::PointerButton::Primary, pressed: p, modifiers: eframe::egui::Modifiers::NONE });
            }
        };
        match f {
            50 => ev(&mut self.pending_events, from, None),
            52 => ev(&mut self.pending_events, from, Some(true)),
            53..=82 => ev(&mut self.pending_events, from + (to - from) * ((f - 52) as f32 / 30.0), None),
            90 if test != "pagedraghold" => ev(&mut self.pending_events, to, Some(false)),
            // Undone (and done again), as Deshacer and Rehacer do.
            110 if matches!(test.as_str(), "pagedragundo" | "pagedragredo") => {
                let ai = self.active;
                self.docs[ai].undo();
            }
            130 if test == "pagedragredo" => {
                let ai = self.active;
                self.docs[ai].redo();
            }
            // Saved as Guardar saves it, and opened again (left out of the recent documents).
            110 if test == "pagedragsave" => {
                let Some(tab) = self.tab() else { return };
                let path = std::env::temp_dir().join("presscraft-pagedrag.pdf");
                match crate::export::save_native(tab, &self.fonts, &path).and_then(|_| crate::fileio::open_any_with(&path, Some(&self.fonts))) {
                    Ok(doc) => {
                        self.docs.push(DocTab::new(doc, None));
                        self.active = self.docs.len() - 1;
                    }
                    Err(e) => println!("PRESSCRAFT_PAGES: no se pudo guardar y abrir: {e}"),
                }
            }
            200 => {
                let Some(tab) = self.tab() else { return };
                let names = |i: usize| -> Vec<String> {
                    let mut v = vec![];
                    if let Some(p) = tab.pages().get(i) {
                        for l in &p.layers {
                            for c in &l.children {
                                v.push(format!("{} {:?}", c.name, c.box_page_bounds().map(|b| (b.x0.round(), b.y0.round()))));
                            }
                        }
                    }
                    v
                };
                println!("PRESSCRAFT_PAGES: Lienzo 1 {:?} · Lienzo 2 {:?}", names(0), names(1));
            }
            _ => {}
        }
    }
}
