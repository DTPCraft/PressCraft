//! Graph mode on the Lienzo: making diagrams, choosing, typing in, adding, moving, folding and
//! linking their nodes, and the options cards (src/graph.rs lays them out and draws them).
//!
//! The way MindNode, XMind and Lucidchart work: a click on the Lienzo makes a diagram; a node chosen
//! takes the keyboard — Tab adds a child, ↩ a sibling, ⌫ deletes, the arrows walk the diagram,
//! ⌥ with an arrow moves the node among its siblings, typing replaces its text and F2 or a double
//! click edits it; dragging a node onto another hangs it from that one, and beside its siblings
//! changes its place among them. Everything is laid out again at once.

use crate::app::App;
use crate::graph::{self, Diagram, DiagramKind, Dir, LinkStyle, NodeShape};
use crate::model::*;
use crate::tools::{Drag, Tool};
use eframe::egui::{self, Color32, Pos2, RichText, Stroke, Vec2};
use kurbo::{Affine, Point};

/// What Graph has chosen and is doing besides the document.
#[derive(Default)]
pub struct GraphState {
    /// The chosen node: the diagram (its object's id) and the node.
    pub sel: Option<(u64, u32)>,
    /// The chosen line: the diagram, its two ends and which link it is (None: a child's line).
    pub line: Option<(u64, u32, u32, Option<usize>)>,
    /// Text being typed into a node or a line's label.
    pub typing: Option<Typing>,
    /// The kind new diagrams get.
    pub kind: DiagramKind,
    /// «Desde texto»: the outline written for a diagram (None: for a new one).
    pub outline: Option<(Option<u64>, String)>,
    /// The app's clock at the last frame (for notices).
    pub now: f64,
    /// A node dragged freely: the lines it's lined up on (diagram units).
    pub guides: Vec<(Point, Point)>,
}

pub struct Typing {
    pub diagram: u64,
    pub node: u32,
    /// What a line's label belongs to, when that is what is typed.
    pub label: Option<LabelOf>,
    /// What it said before (Esc puts it back).
    pub before: String,
    pub buffer: String,
    /// The editor takes the keyboard (its first frames), with its text all chosen.
    pub focus: u8,
    pub select_all: bool,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum LabelOf {
    Link(usize),
    Child(u32),
}

/// What a point on the Lienzo is in a diagram.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Hit {
    Node(u32),
    Edge(usize),
    Inside,
}

/// A diagram's object, mutable, inside a document tab.
fn diag_mut(t: &mut crate::app::DocTab, id: u64) -> Option<&mut Diagram> {
    match t.doc.get_mut(id).map(|n| &mut n.kind) {
        Some(Kind::Shape(ShapeData { geom: Geom::Diagram(d), .. })) => Some(d),
        _ => None,
    }
}

impl App {
    /// A diagram object, its map from diagram units to the page, and its page.
    fn diagram_of(&self, id: u64) -> Option<(&Diagram, Affine, usize)> {
        let tab = self.tab()?;
        let n = tab.doc.get(id)?;
        let Kind::Shape(s) = &n.kind else { return None };
        let Geom::Diagram(d) = &s.geom else { return None };
        Some((d, s.xf.a(), tab.page_of(id)?))
    }

    /// Every diagram on a page, bottom to top (visible and unlocked ones).
    fn diagrams_on(&self, page: usize) -> Vec<u64> {
        let Some(tab) = self.tab() else { return vec![] };
        let Some(pg) = tab.pages().get(page) else { return vec![] };
        let mut out = vec![];
        fn walk(n: &Node, out: &mut Vec<u64>) {
            if !n.visible || n.locked {
                return;
            }
            if let Kind::Shape(ShapeData { geom: Geom::Diagram(_), .. }) = &n.kind {
                out.push(n.id);
            }
            for c in &n.children {
                walk(c, out);
            }
        }
        for l in &pg.layers {
            walk(l, &mut out);
        }
        out
    }

    /// What is under a page point: the topmost diagram and its node, line or empty inside.
    fn graph_hit(&self, page: usize, pt: Point) -> Option<(u64, Hit)> {
        let zoom = self.tab()?.zoom;
        for id in self.diagrams_on(page).into_iter().rev() {
            let Some((d, xf, _)) = self.diagram_of(id) else { continue };
            let Some(laid) = d.laid.as_ref() else { continue };
            let q = xf.inverse() * pt;
            let tol = 3.0 / (zoom * xf.determinant().abs().sqrt().max(1e-6));
            if let Some(n) = graph::node_at(laid, q, tol) {
                return Some((id, Hit::Node(n)));
            }
            if let Some(e) = graph::edge_at(laid, q, tol * 2.0) {
                return Some((id, Hit::Edge(e)));
            }
            if laid.bounds.contains(q) {
                return Some((id, Hit::Inside));
            }
        }
        None
    }

    fn graph_screen(&self, page: usize, p: Point) -> Pos2 {
        match self.tab() {
            Some(tab) => crate::canvas::page_to_screen(tab, self.canvas_rect, page, p),
            None => Pos2::ZERO,
        }
    }

    /// The chosen node's buttons on the Lienzo: «+» (a child) beyond its side where children
    /// grow, and «−» (fold) at its edge when it has children showing.
    fn graph_buttons(&self) -> Vec<(Pos2, bool)> {
        let Some((did, nid)) = self.graph.sel else { return vec![] };
        let Some((d, xf, page)) = self.diagram_of(did) else { return vec![] };
        let Some(ln) = d.laid.as_ref().and_then(|l| l.node(nid).cloned()) else { return vec![] };
        let zoom = self.tab().map(|t| t.zoom).unwrap_or(1.0) * xf.determinant().abs().sqrt();
        let edge = graph::fold_badge(&ln);
        let along = ln.out * (16.0 / zoom.max(1e-6));
        let mut out = vec![];
        let kids = d.kids(nid).len();
        if kids > 0 && !d.node(nid).is_some_and(|n| n.collapsed) {
            out.push((self.graph_screen(page, xf * edge), false));
            out.push((self.graph_screen(page, xf * (edge + along)), true));
        } else if ln.hidden > 0 {
            out.push((self.graph_screen(page, xf * (edge + along)), true));
        } else {
            out.push((self.graph_screen(page, xf * edge), true));
        }
        out
    }

    /// Chooses a node (and its diagram as the object chosen).
    fn graph_choose(&mut self, did: u64, nid: Option<u32>) {
        self.graph.sel = nid.map(|n| (did, n));
        self.graph.line = None;
        if let Some(t) = self.tab_mut() {
            t.sel = vec![did];
        }
    }

    /// Starts typing into a node (`replace`: with this text instead of its own).
    pub(crate) fn graph_type(&mut self, did: u64, nid: u32, replace: Option<String>) {
        self.graph_commit();
        let Some(before) = self.diagram_of(did).and_then(|(d, _, _)| d.node(nid)).map(|n| n.text.clone()) else { return };
        if let Some(t) = self.tab_mut() {
            t.snapshot("Escribir en el nodo");
        }
        let select_all = replace.is_none();
        let buffer = replace.clone().unwrap_or_else(|| before.clone());
        if let Some(text) = replace {
            if let Some(t) = self.tab_mut() {
                if let Some(n) = diag_mut(t, did).and_then(|d| d.node_mut(nid)) {
                    n.text = text;
                }
                t.touch();
            }
        }
        self.graph_choose(did, Some(nid));
        self.graph.typing = Some(Typing { diagram: did, node: nid, label: None, before, buffer, focus: 3, select_all });
    }

    /// Starts typing a line's label.
    fn graph_type_label(&mut self, did: u64, of: LabelOf) {
        self.graph_commit();
        let Some((d, _, _)) = self.diagram_of(did) else { return };
        let (before, node) = match of {
            LabelOf::Link(i) => (d.links.get(i).map(|l| l.label.clone()).unwrap_or_default(), d.links.get(i).map(|l| l.to).unwrap_or(0)),
            LabelOf::Child(c) => (d.node(c).map(|n| n.label.clone()).unwrap_or_default(), c),
        };
        if let Some(t) = self.tab_mut() {
            t.snapshot("Etiqueta de la línea");
        }
        self.graph.typing = Some(Typing { diagram: did, node, label: Some(of), buffer: before.clone(), before, focus: 3, select_all: true });
    }

    /// Ends typing, keeping what was typed.
    pub(crate) fn graph_commit(&mut self) {
        let Some(ty) = self.graph.typing.take() else { return };
        self.graph_write(&ty, ty.buffer.clone());
    }

    /// Ends typing, putting the text back as it was.
    fn graph_cancel(&mut self) {
        let Some(ty) = self.graph.typing.take() else { return };
        self.graph_write(&ty, ty.before.clone());
    }

    fn graph_write(&mut self, ty: &Typing, text: String) {
        let (did, nid, label) = (ty.diagram, ty.node, ty.label);
        if let Some(t) = self.tab_mut() {
            if let Some(d) = diag_mut(t, did) {
                match label {
                    None => {
                        if let Some(n) = d.node_mut(nid) {
                            n.text = text;
                        }
                    }
                    Some(LabelOf::Link(i)) => {
                        if let Some(l) = d.links.get_mut(i) {
                            l.label = text;
                        }
                    }
                    Some(LabelOf::Child(c)) => {
                        if let Some(n) = d.node_mut(c) {
                            n.label = text;
                        }
                    }
                }
            }
            t.dirty = true;
            t.touch();
        }
    }

    /// A change to a diagram, with its undo step.
    fn graph_edit(&mut self, did: u64, label: &str, f: impl FnOnce(&mut Diagram)) {
        self.edit(label, |t| {
            if let Some(d) = diag_mut(t, did) {
                f(d);
            }
        });
    }

    /// Adds a child (or, `sibling`, a node beside) to the chosen node and types in it.
    pub(crate) fn graph_add(&mut self, sibling: bool) {
        self.graph_commit();
        let Some((did, nid)) = self.graph.sel else { return };
        let mut made = None;
        self.graph_edit(did, if sibling { "Añadir hermano" } else { "Añadir hijo" }, |d| {
            made = Some(if sibling { d.add_sibling(nid) } else { d.add_child(nid) });
        });
        if let Some(m) = made {
            self.graph.sel = Some((did, m));
            self.graph_type(did, m, None);
        }
    }

    /// Adds an assistant or adviser to the chosen node (org charts and trees) and types in it.
    pub(crate) fn graph_add_assistant(&mut self) {
        self.graph_commit();
        let Some((did, nid)) = self.graph.sel else { return };
        let mut made = None;
        self.graph_edit(did, "Añadir reporte o asesoría", |d| made = Some(d.add_assistant(nid)));
        if let Some(m) = made {
            self.graph.sel = Some((did, m));
            self.graph_type(did, m, None);
        }
    }

    /// Deletes the chosen node (or line); the choice passes to its parent or a sibling.
    pub(crate) fn graph_delete(&mut self) -> bool {
        if self.tool() != Tool::Diagram && self.tool() != Tool::GraphLink {
            return false;
        }
        if let Some((did, from, to, link)) = self.graph.line {
            let kind = self.diagram_of(did).map(|(d, _, _)| d.kind);
            self.graph_edit(did, "Quitar la línea", |d| match link {
                Some(i) if i < d.links.len() => {
                    d.links.remove(i);
                }
                _ => {
                    // A child's line: in flows and networks the child stands alone.
                    if kind.is_some_and(|k| !k.tree()) {
                        if let Some(n) = d.node_mut(to) {
                            n.parent = None;
                        }
                    }
                }
            });
            let _ = from;
            self.graph.line = None;
            return true;
        }
        let Some((did, nid)) = self.graph.sel else { return false };
        let next = self.diagram_of(did).and_then(|(d, _, _)| {
            let parent = d.node(nid).and_then(|n| n.parent);
            let sibs = parent.map(|p| d.kids(p)).unwrap_or_default();
            let i = sibs.iter().position(|s| *s == nid);
            i.and_then(|i| sibs.get(i + 1).or_else(|| i.checked_sub(1).and_then(|j| sibs.get(j))).copied()).or(parent)
        });
        let roots = self.diagram_of(did).map(|(d, _, _)| d.roots().len()).unwrap_or(0);
        let is_root = self.diagram_of(did).and_then(|(d, _, _)| d.node(nid)).is_some_and(|n| n.parent.is_none());
        if is_root && roots <= 1 && self.diagram_of(did).is_some_and(|(d, _, _)| d.kind.tree()) {
            // The central idea of a tree is the diagram itself: it isn't deleted on its own.
            let now = self.graph.now;
            self.notify("La idea central no se borra sola: elige el diagrama con la Selección para borrarlo entero.", now);
            return true;
        }
        self.graph_edit(did, "Borrar nodo", |d| d.remove(nid));
        self.graph.sel = next.map(|n| (did, n));
        true
    }

    /// The node in a direction from the chosen one (by where they are on the Lienzo).
    fn graph_neighbour(&self, dir: Vec2) -> Option<u32> {
        let (did, nid) = self.graph.sel?;
        let (d, xf, _) = self.diagram_of(did)?;
        let laid = d.laid.as_ref()?;
        let from = laid.node(nid)?.rect.center();
        let from = xf * from;
        let mut best: Option<(f64, u32)> = None;
        for n in &laid.nodes {
            if n.id == nid {
                continue;
            }
            let v = (xf * n.rect.center()) - from;
            let len = v.hypot();
            if len < 1e-6 {
                continue;
            }
            let cos = (v.x * dir.x as f64 + v.y * dir.y as f64) / len;
            if cos < 0.5 {
                continue;
            }
            // Nearer and straighter first.
            let score = len * (2.0 - cos);
            if best.is_none_or(|(b, _)| score < b) {
                best = Some((score, n.id));
            }
        }
        best.map(|b| b.1)
    }

    /// Graph's keys while a node is chosen (before the other shortcuts): true when one was used.
    pub(crate) fn graph_keys(&mut self, ctx: &egui::Context) -> bool {
        self.graph.now = ctx.input(|i| i.time);
        // Its keys work with Graph's tools, and with the selection when an idea of a chosen
        // diagram is chosen (as it is when a diagram has just been made).
        let chosen_idea = self.tool() == Tool::Move && self.graph.sel.is_some_and(|(did, _)| self.tab().is_some_and(|t| t.sel == vec![did]));
        if self.persona != crate::app::Persona::Graph || !(matches!(self.tool(), Tool::Diagram | Tool::GraphLink) || chosen_idea) || self.graph.typing.is_some() || ctx.text_edit_focused() {
            return false;
        }
        // A chosen node that no longer exists is let go.
        if let Some((did, nid)) = self.graph.sel {
            if self.diagram_of(did).and_then(|(d, _, _)| d.node(nid)).is_none() {
                self.graph.sel = None;
            }
        }
        if let Some((did, _, _, _)) = self.graph.line {
            if self.diagram_of(did).is_none() {
                self.graph.line = None;
            }
        }
        if self.graph.sel.is_none() && self.graph.line.is_none() {
            return false;
        }
        // Tab (taken from the input before egui's focus could use it): a child; ⇧Tab: the parent.
        let tabs = std::mem::take(&mut self.tab_keys);
        if self.graph.sel.is_some() {
            for shift in &tabs {
                if *shift {
                    if let Some((did, nid)) = self.graph.sel {
                        if let Some(p) = self.diagram_of(did).and_then(|(d, _, _)| d.node(nid)).and_then(|n| n.parent) {
                            self.graph.sel = Some((did, p));
                        }
                    }
                } else {
                    self.graph_add(false);
                }
            }
            if !tabs.is_empty() {
                return true;
            }
        }
        let (keys, texts, mods) = ctx.input(|i| {
            let ks: Vec<egui::Key> = i.events.iter().filter_map(|e| if let egui::Event::Key { key, pressed: true, .. } = e { Some(*key) } else { None }).collect();
            let ts: Vec<String> = i.events.iter().filter_map(|e| if let egui::Event::Text(t) = e { Some(t.clone()) } else { None }).collect();
            (ks, ts, i.modifiers)
        });
        if mods.command || mods.ctrl {
            return false;
        }
        let mut used = false;
        for key in keys {
            use egui::Key as K;
            match key {
                K::Enter if self.graph.sel.is_some() => {
                    self.graph_add(true);
                    used = true;
                }
                K::F2 => {
                    if let Some((did, nid)) = self.graph.sel {
                        self.graph_type(did, nid, None);
                    }
                    used = true;
                }
                K::Backspace | K::Delete => {
                    used |= self.graph_delete();
                }
                K::Escape => {
                    self.graph.sel = None;
                    self.graph.line = None;
                    used = true;
                }
                K::Slash => {
                    if let Some((did, nid)) = self.graph.sel {
                        self.graph_edit(did, "Plegar", |d| {
                            if let Some(n) = d.node_mut(nid) {
                                n.collapsed = !n.collapsed;
                            }
                        });
                    }
                    used = true;
                }
                K::ArrowUp | K::ArrowDown | K::ArrowLeft | K::ArrowRight => {
                    let v = match key {
                        K::ArrowUp => Vec2::new(0.0, -1.0),
                        K::ArrowDown => Vec2::new(0.0, 1.0),
                        K::ArrowLeft => Vec2::new(-1.0, 0.0),
                        _ => Vec2::new(1.0, 0.0),
                    };
                    if let Some((did, nid)) = self.graph.sel {
                        if mods.alt {
                            // ⌥: earlier or later among its siblings (up and left are earlier).
                            let delta = if v.x + v.y < 0.0 { -1 } else { 1 };
                            self.graph_edit(did, "Cambiar de orden", |d| {
                                d.move_among_siblings(nid, delta);
                            });
                        } else if let Some(n) = self.graph_neighbour(v) {
                            self.graph.sel = Some((did, n));
                        }
                    }
                    used = true;
                }
                _ => {}
            }
        }
        // Typing replaces the chosen node's text (as in mind-mapping apps); its letters don't
        // pick tools meanwhile.
        if !used {
            if let Some((did, nid)) = self.graph.sel {
                let typed: String = texts.concat();
                if !typed.is_empty() && !typed.chars().all(|c| c == ' ') {
                    self.graph_type(did, nid, Some(typed));
                    used = true;
                } else if !texts.is_empty() {
                    used = true;
                }
            }
        }
        used
    }

    /// A press with Graph's tools (true: it was theirs).
    pub(crate) fn graph_press(&mut self, tool: Tool, page: usize, pt: Point, mods: egui::Modifiers) -> bool {
        let pos = self.graph_screen(page, pt);
        // The chosen node's buttons: «+» adds a child, «−» folds.
        if tool == Tool::Diagram {
            for (at, plus) in self.graph_buttons() {
                if at.distance(pos) <= 9.0 {
                    if plus {
                        if let Some((did, nid)) = self.graph.sel {
                            if self.diagram_of(did).and_then(|(d, _, _)| d.node(nid)).is_some_and(|n| n.collapsed) {
                                self.graph_edit(did, "Desplegar", |d| {
                                    if let Some(n) = d.node_mut(nid) {
                                        n.collapsed = false;
                                    }
                                });
                            }
                        }
                        self.graph_add(false);
                    } else if let Some((did, nid)) = self.graph.sel {
                        self.graph_edit(did, "Plegar", |d| {
                            if let Some(n) = d.node_mut(nid) {
                                n.collapsed = true;
                            }
                        });
                    }
                    return true;
                }
            }
        }
        // A connection dot beside a node: a line drawn from it (to a node, or to a new node where
        // it's let go).
        if tool == Tool::Diagram {
            if let Some((did, nid)) = self.graph_dot_at(pos) {
                self.graph_commit();
                self.graph_choose(did, Some(nid));
                self.drag = Drag::GraphLink { diagram: did, from: nid, page, cur: pt };
                return true;
            }
        }
        self.graph_commit();
        let hit = self.graph_hit(page, pt);
        // A folded node's badge unfolds it.
        if let Some((did, _)) = hit {
            if let Some((d, xf, _)) = self.diagram_of(did) {
                let q = xf.inverse() * pt;
                let r = 9.0 / (self.tab().map(|t| t.zoom).unwrap_or(1.0) * xf.determinant().abs().sqrt().max(1e-6));
                let badge = d.laid.as_ref().and_then(|l| l.nodes.iter().find(|n| n.hidden > 0 && graph::fold_badge(n).distance(q) <= r)).map(|n| n.id);
                if let Some(nid) = badge {
                    self.graph_edit(did, "Desplegar", |d| {
                        if let Some(n) = d.node_mut(nid) {
                            n.collapsed = false;
                        }
                    });
                    self.graph_choose(did, Some(nid));
                    return true;
                }
            }
        }
        match (tool, hit) {
            (Tool::GraphLink, Some((did, Hit::Node(nid)))) => {
                self.graph_choose(did, Some(nid));
                self.drag = Drag::GraphLink { diagram: did, from: nid, page, cur: pt };
            }
            (_, Some((did, Hit::Edge(i)))) => {
                let e = self.diagram_of(did).and_then(|(d, _, _)| d.laid.as_ref().and_then(|l| l.edges.get(i).cloned()));
                if let Some(e) = e {
                    self.graph.sel = None;
                    self.graph.line = Some((did, e.from, e.to, e.link));
                    if let Some(t) = self.tab_mut() {
                        t.sel = vec![did];
                    }
                }
            }
            (Tool::Diagram, Some((did, Hit::Node(nid)))) => {
                self.graph_choose(did, Some(nid));
                self.graph_grab(did, nid, page, pt, !mods.alt);
            }
            (_, Some((did, _))) => self.graph_choose(did, None),
            (Tool::Diagram, None) => {
                // A new diagram where the Lienzo was clicked, its root ready to type in.
                let kind = self.graph.kind;
                let mut id = 0;
                let fonts_node = {
                    let d = Diagram::new(kind);
                    let b = graph::layout(&d, &self.fonts).bounds;
                    let root = graph::layout(&d, &self.fonts).nodes.first().map(|n| n.rect.center()).unwrap_or(b.center());
                    (d, root)
                };
                let (d, root) = fonts_node;
                self.edit("Nuevo diagrama", |t| {
                    id = t.doc.new_id();
                    let xf = Affine::translate(pt.to_vec2() - root.to_vec2());
                    t.insert(page, Node::new(id, kind.name(), Kind::Shape(ShapeData { geom: Geom::Diagram(Box::new(d)), fill: Paint::None, stroke: StrokeStyle::default(), xf: Xf::from(xf), frame: false })));
                    t.sel = vec![id];
                });
                let rid = self.diagram_of(id).and_then(|(d, _, _)| d.roots().first().copied());
                if let Some(r) = rid {
                    self.graph_choose(id, Some(r));
                    self.graph_type(id, r, None);
                }
                // Made, its frame stays chosen with the selection tool (its root being typed in;
                // Tab and ↩ still add ideas to it).
                self.set_tool(Tool::Move);
            }
            (Tool::GraphLink, None) => {
                self.graph.sel = None;
                self.graph.line = None;
                if let Some(t) = self.tab_mut() {
                    t.sel.clear();
                }
            }
            _ => {}
        }
        let _ = mods;
        true
    }

    /// Dragging with Graph's tools.
    pub(crate) fn graph_drag(&mut self, pos: Pos2, mods: egui::Modifiers) {
        let mut drag = std::mem::replace(&mut self.drag, Drag::None);
        match &mut drag {
            Drag::GraphNode { diagram, node, page, start, cur, moved, base, free } => {
                *cur = self.to_page(*page, pos);
                let zoom = self.tab().map(|t| t.zoom).unwrap_or(1.0);
                if !*moved && cur.distance(*start) * zoom > 4.0 {
                    *moved = true;
                    if let Some(t) = self.tab_mut() {
                        t.snapshot("Mover nodo");
                    }
                }
                // Dragged freely, the node goes where it's put (what hangs from it along, its
                // lines following), lined up with the other nodes.
                if *moved && *free {
                    let (did, nid, st, at, b) = (*diagram, *node, *start, *cur, *base);
                    if let Some((want, guides)) = self.graph_place(did, nid, st, at, b, mods) {
                        if let Some(t) = self.tab_mut() {
                            if let Some(dg) = diag_mut(t, did) {
                                let net = dg.kind == DiagramKind::Network;
                                if let Some(n) = dg.node_mut(nid) {
                                    if net {
                                        n.pin = Some(want);
                                    } else {
                                        n.offset = Some(want);
                                    }
                                }
                            }
                            t.touch();
                        }
                        self.graph.guides = guides;
                    }
                }
            }
            Drag::GraphLink { page, cur, .. } => {
                *cur = self.to_page(*page, pos);
            }
            _ => {}
        }
        self.drag = drag;
    }

    /// Starts dragging a node: `free`, it goes where it's put (its lines follow, it lines up with
    /// the other nodes); otherwise (⌥) it changes its place among its siblings or its side.
    pub(crate) fn graph_grab(&mut self, did: u64, nid: u32, page: usize, pt: Point, free: bool) {
        let base = self
            .diagram_of(did)
            .map(|(d, _, _)| {
                let n = d.node(nid);
                if d.kind == DiagramKind::Network {
                    n.and_then(|n| n.pin)
                        .or_else(|| {
                            d.laid.as_ref().and_then(|l| l.node(nid)).map(|l| {
                                let c = l.rect.center();
                                [c.x, c.y]
                            })
                        })
                        .unwrap_or([0.0, 0.0])
                } else {
                    n.and_then(|n| n.offset).unwrap_or([0.0, 0.0])
                }
            })
            .unwrap_or([0.0, 0.0]);
        self.drag = Drag::GraphNode { diagram: did, node: nid, page, start: pt, cur: pt, moved: false, base, free };
    }

    /// The selection pressed on a node of the diagram already chosen: that node is chosen and
    /// moved on its own (its lines follow); with ⌥, among its siblings.
    pub(crate) fn graph_press_inside(&mut self, page: usize, pt: Point, mods: egui::Modifiers) -> bool {
        let Some(tab) = self.tab() else { return false };
        if tab.sel.len() != 1 || mods.shift || mods.command {
            return false;
        }
        let did = tab.sel[0];
        match self.graph_hit(page, pt) {
            Some((d, Hit::Node(nid))) if d == did => {
                self.graph_commit();
                self.graph_choose(did, Some(nid));
                self.graph_grab(did, nid, page, pt, !mods.alt);
                true
            }
            _ => false,
        }
    }

    /// Where a node dragged freely goes: its offset (a network's node: its centre) with the
    /// pointer moved from `start` to `at`, lined up with the other nodes' sides and middles
    /// (unless ⌘), straight across or down with ⇧; and the guides to show (diagram units).
    fn graph_place(&self, did: u64, nid: u32, start: Point, at: Point, base: [f64; 2], mods: egui::Modifiers) -> Option<([f64; 2], Vec<(Point, Point)>)> {
        let (d, xf, _) = self.diagram_of(did)?;
        let laid = d.laid.as_ref()?;
        let inv = xf.inverse();
        let mut dq = (inv * at) - (inv * start);
        if mods.shift {
            if dq.x.abs() >= dq.y.abs() {
                dq.y = 0.0;
            } else {
                dq.x = 0.0;
            }
        }
        let net = d.kind == DiagramKind::Network;
        let now = laid.node(nid)?.rect;
        let cur = if net { d.node(nid).and_then(|n| n.pin).unwrap_or([now.center().x, now.center().y]) } else { d.node(nid).and_then(|n| n.offset).unwrap_or([0.0, 0.0]) };
        let mut want = kurbo::Vec2::new(base[0] + dq.x, base[1] + dq.y);
        let r = now + (want - kurbo::Vec2::new(cur[0], cur[1]));
        let mut guides = vec![];
        if !mods.command {
            let zoom = self.tab()?.zoom * xf.determinant().abs().sqrt().max(1e-6);
            let tol = 7.0 / zoom;
            let moving = |id: u32| id == nid || (d.kind.tree() && d.is_under(id, nid));
            let mut bx: Option<(f64, f64, kurbo::Rect)> = None;
            let mut by: Option<(f64, f64, kurbo::Rect)> = None;
            for o in &laid.nodes {
                if moving(o.id) {
                    continue;
                }
                let q = o.rect;
                for mine in [r.x0, r.center().x, r.x1] {
                    for theirs in [q.x0, q.center().x, q.x1] {
                        let dl = theirs - mine;
                        if dl.abs() <= tol && bx.is_none_or(|b| dl.abs() < b.0.abs()) {
                            bx = Some((dl, theirs, q));
                        }
                    }
                }
                for mine in [r.y0, r.center().y, r.y1] {
                    for theirs in [q.y0, q.center().y, q.y1] {
                        let dl = theirs - mine;
                        if dl.abs() <= tol && by.is_none_or(|b| dl.abs() < b.0.abs()) {
                            by = Some((dl, theirs, q));
                        }
                    }
                }
            }
            let snapped = r + kurbo::Vec2::new(bx.map(|b| b.0).unwrap_or(0.0), by.map(|b| b.0).unwrap_or(0.0));
            let pad = 8.0 / zoom;
            if let Some((dl, x, q)) = bx {
                want.x += dl;
                guides.push((Point::new(x, q.y0.min(snapped.y0) - pad), Point::new(x, q.y1.max(snapped.y1) + pad)));
            }
            if let Some((dl, y, q)) = by {
                want.y += dl;
                guides.push((Point::new(q.x0.min(snapped.x0) - pad, y), Point::new(q.x1.max(snapped.x1) + pad, y)));
            }
        }
        Some(([want.x, want.y], guides))
    }

    /// The node a freely dragged node was let go on (not itself or what hangs from it).
    fn graph_onto(&self, did: u64, nid: u32, at: Point) -> Option<u32> {
        let (d, xf, _) = self.diagram_of(did)?;
        let laid = d.laid.as_ref()?;
        let q = xf.inverse() * at;
        laid.nodes.iter().rev().find(|n| n.id != nid && !d.is_under(n.id, nid) && n.rect.contains(q)).map(|n| n.id)
    }

    /// A node's connection dots (screen): just outside the middle of each side, but the side
    /// its children grow on when it shows its «+» or its fold badge there.
    fn graph_dots(&self, did: u64, nid: u32) -> Vec<Pos2> {
        let Some((d, xf, page)) = self.diagram_of(did) else { return vec![] };
        let Some(n) = d.laid.as_ref().and_then(|l| l.node(nid)) else { return vec![] };
        let zoom = self.tab().map(|t| t.zoom).unwrap_or(1.0) * xf.determinant().abs().sqrt().max(1e-6);
        let g = 11.0 / zoom;
        let (r, c) = (n.rect, n.rect.center());
        let busy = self.graph.sel == Some((did, nid)) || n.hidden > 0;
        let mut out = vec![];
        for (p, v) in [(Point::new(c.x, r.y0 - g), kurbo::Vec2::new(0.0, -1.0)), (Point::new(r.x1 + g, c.y), kurbo::Vec2::new(1.0, 0.0)), (Point::new(c.x, r.y1 + g), kurbo::Vec2::new(0.0, 1.0)), (Point::new(r.x0 - g, c.y), kurbo::Vec2::new(-1.0, 0.0))] {
            if busy && n.out.dot(v) > 0.7 {
                continue;
            }
            out.push(self.graph_screen(page, xf * p));
        }
        out
    }

    /// The node whose connection dot is under `pos` (the chosen node's, or one near the pointer).
    fn graph_dot_at(&self, pos: Pos2) -> Option<(u64, u32)> {
        let tab = self.tab()?;
        let (page, pt) = self.page_point(tab, pos);
        let mut cands: Vec<(u64, u32)> = vec![];
        if let Some(s) = self.graph.sel {
            cands.push(s);
        }
        for id in self.diagrams_on(page).into_iter().rev() {
            let Some((d, xf, _)) = self.diagram_of(id) else { continue };
            let Some(l) = d.laid.as_ref() else { continue };
            let q = xf.inverse() * pt;
            let zoom = tab.zoom * xf.determinant().abs().sqrt().max(1e-6);
            for n in l.nodes.iter().rev() {
                if n.rect.inflate(20.0 / zoom, 20.0 / zoom).contains(q) {
                    cands.push((id, n.id));
                }
            }
        }
        cands.into_iter().find(|(did, nid)| self.graph_dots(*did, *nid).iter().any(|d| d.distance(pos) <= 6.5))
    }

    /// A new node where a line drawn from `from` was let go: its child, put right there, typed in.
    fn graph_new_at(&mut self, did: u64, from: u32, at: Point) {
        let Some((_, xf, _)) = self.diagram_of(did) else { return };
        let q = xf.inverse() * at;
        let mut made = None;
        self.graph_edit(did, "Nodo nuevo", |d| made = Some(d.add_child(from)));
        let Some(m) = made else { return };
        let auto = self.diagram_of(did).filter(|(d, _, _)| d.kind != DiagramKind::Network).and_then(|(d, _, _)| graph::layout(d, &self.fonts).node(m).map(|n| n.rect.center()));
        if let Some(t) = self.tab_mut() {
            if let Some(d) = diag_mut(t, did) {
                let net = d.kind == DiagramKind::Network;
                if let Some(n) = d.node_mut(m) {
                    if net {
                        n.pin = Some([q.x, q.y]);
                    } else if let Some(c) = auto {
                        n.offset = Some([q.x - c.x, q.y - c.y]);
                    }
                }
            }
            t.touch();
        }
        self.graph.sel = Some((did, m));
        self.graph_type(did, m, None);
    }

    /// Where a dragged node would go: onto another node (hanging from it), or among its
    /// siblings (the place before which it goes), or a mind map's other side.
    fn graph_drop(&self, did: u64, nid: u32, at: Point) -> Option<Drop> {
        let (d, xf, _) = self.diagram_of(did)?;
        let laid = d.laid.as_ref()?;
        let q = xf.inverse() * at;
        let zoom = self.tab()?.zoom * xf.determinant().abs().sqrt().max(1e-6);
        if let Some(t) = graph::node_at(laid, q, 2.0 / zoom).filter(|t| *t != nid && !d.is_under(*t, nid)) {
            return Some(Drop::Onto(t));
        }
        if d.kind == DiagramKind::Network {
            return Some(Drop::Free(q));
        }
        let parent = d.node(nid)?.parent;
        // A main branch of a mind map dropped across the central idea changes side.
        if d.kind == DiagramKind::MindMap {
            if let (Some(p), Some(root)) = (parent, d.roots().first().copied()) {
                if p == root {
                    let rc = laid.node(root)?.rect.center();
                    let was_left = laid.node(nid)?.rect.center().x < rc.x;
                    let now_left = q.x < rc.x;
                    if was_left != now_left {
                        return Some(Drop::Side(now_left));
                    }
                }
            }
        }
        // Among its siblings: by where it is across the way the tree grows.
        let p = parent?;
        let sibs = d.kids(p);
        if sibs.len() < 2 {
            return None;
        }
        let vertical_list = match d.kind {
            DiagramKind::MindMap | DiagramKind::Tree => true,
            DiagramKind::OrgChart | DiagramKind::Flow => matches!(d.dir, Dir::Right | Dir::Left),
            _ => false,
        };
        let key = |r: kurbo::Rect| if vertical_list { r.center().y } else { r.center().x };
        let mine = key(laid.node(nid)?.rect);
        let want = if vertical_list { q.y } else { q.x };
        let mut index = 0;
        for s in &sibs {
            if *s == nid {
                continue;
            }
            if let Some(r) = laid.node(*s).map(|n| n.rect) {
                if want > key(r) {
                    index += 1;
                }
            }
        }
        let now = sibs.iter().filter(|s| **s != nid).position(|_| false).unwrap_or(0);
        let _ = now;
        let current = sibs.iter().position(|s| *s == nid)?;
        ((want - mine).abs() * zoom > 6.0 && index != current).then_some(Drop::Order(index))
    }

    /// Letting go with Graph's tools.
    pub(crate) fn graph_release(&mut self, pos: Pos2) {
        let drag = std::mem::replace(&mut self.drag, Drag::None);
        match drag {
            Drag::GraphNode { diagram, node, page, cur, moved, free, .. } => {
                self.graph.guides.clear();
                if !moved {
                    return;
                }
                let at = self.to_page(page, pos);
                let _ = cur;
                // The step was taken when the drag began; the change goes into it. Dragged
                // freely it stays where it was put, unless it was let go on another node.
                let drop = if free { self.graph_onto(diagram, node, at).map(Drop::Onto) } else { self.graph_drop(diagram, node, at) };
                match drop {
                    Some(Drop::Onto(t)) => {
                        let ok = self.tab_mut().and_then(|tb| diag_mut(tb, diagram)).is_some_and(|d| d.reparent(node, Some(t)));
                        if !ok {
                            let now = self.graph.now;
                            self.notify("Un nodo no puede colgar de uno de sus propios hijos.", now);
                        }
                    }
                    Some(Drop::Side(left)) => {
                        if let Some(n) = self.tab_mut().and_then(|tb| diag_mut(tb, diagram)).and_then(|d| d.node_mut(node)) {
                            n.left = Some(left);
                        }
                    }
                    Some(Drop::Order(index)) => {
                        if let Some(d) = self.tab_mut().and_then(|tb| diag_mut(tb, diagram)) {
                            let parent = d.node(node).and_then(|n| n.parent);
                            if let Some(p) = parent {
                                let sibs = d.kids(p);
                                let cur_i = sibs.iter().position(|s| *s == node).unwrap_or(0) as i32;
                                let delta = index as i32 - cur_i;
                                let step = delta.signum();
                                for _ in 0..delta.abs() {
                                    d.move_among_siblings(node, step);
                                }
                            }
                        }
                    }
                    Some(Drop::Free(q)) => {
                        if let Some(n) = self.tab_mut().and_then(|tb| diag_mut(tb, diagram)).and_then(|d| d.node_mut(node)) {
                            n.pin = Some([q.x, q.y]);
                        }
                    }
                    None => {}
                }
                if let Some(t) = self.tab_mut() {
                    t.dirty = true;
                    t.touch();
                }
                self.graph.sel = Some((diagram, node));
            }
            Drag::GraphLink { diagram, from, page, .. } => {
                let at = self.to_page(page, pos);
                let near_start = self.diagram_of(diagram).is_some_and(|(d, xf, _)| {
                    let zoom = self.tab().map(|t| t.zoom).unwrap_or(1.0) * xf.determinant().abs().sqrt().max(1e-6);
                    d.laid.as_ref().and_then(|l| l.node(from)).is_some_and(|n| n.rect.inflate(14.0 / zoom, 14.0 / zoom).contains(xf.inverse() * at))
                });
                match self.graph_hit(page, at) {
                    Some((did, Hit::Node(to))) if did == diagram && to != from => {
                        let mut ok = false;
                        self.graph_edit(diagram, "Unir nodos", |d| ok = d.add_link(from, to));
                        if !ok {
                            if let Some(t) = self.tab_mut() {
                                if let Some((_, d)) = t.undo.pop() {
                                    t.doc = d;
                                }
                                t.touch();
                            }
                            let now = self.graph.now;
                            self.notify("Esos nodos ya están unidos.", now);
                        }
                        self.graph.sel = Some((diagram, to));
                    }
                    Some((did, Hit::Node(_))) if did == diagram => {}
                    // Let go away from any node: a new node there, joined to it.
                    _ if !near_start => self.graph_new_at(diagram, from, at),
                    _ => {}
                }
            }
            other => self.drag = other,
        }
    }

    /// A double click with Graph's tools: typing into a node, or a line's label.
    /// A double click with the selection on a diagram's node or line (in any mode): types into
    /// it with the Diagram tool, as in Graph. False when it isn't on a diagram's node or line.
    pub(crate) fn graph_double_click_selection(&mut self, pos: Pos2) -> bool {
        let Some(tab) = self.tab() else { return false };
        let (page, pt) = self.page_point(tab, pos);
        match self.graph_hit(page, pt) {
            Some((_, Hit::Node(_) | Hit::Edge(_))) => {
                self.set_tool(Tool::Diagram);
                self.graph_double_click(pos);
                true
            }
            _ => false,
        }
    }

    pub(crate) fn graph_double_click(&mut self, pos: Pos2) {
        let Some(tab) = self.tab() else { return };
        let (page, pt) = self.page_point(tab, pos);
        match self.graph_hit(page, pt) {
            Some((did, Hit::Node(nid))) => self.graph_type(did, nid, None),
            Some((did, Hit::Edge(i))) => {
                let e = self.diagram_of(did).and_then(|(d, _, _)| d.laid.as_ref().and_then(|l| l.edges.get(i).cloned()));
                if let Some(e) = e {
                    self.graph_type_label(did, e.link.map(LabelOf::Link).unwrap_or(LabelOf::Child(e.to)));
                }
            }
            _ => {}
        }
    }

    /// Draws Graph's marks on the Lienzo: the chosen node and line, the node under the pointer,
    /// the buttons, a node being dragged and where it would go, a link being drawn.
    pub(crate) fn paint_graph(&self, painter: &egui::Painter, hover: Option<Pos2>) {
        if self.persona != crate::app::Persona::Graph && self.graph.sel.is_none() {
            return;
        }
        let Some(tab) = self.tab() else { return };
        let accent = self.pal.accent;
        let quad = |did: u64, r: kurbo::Rect, grow: f64| -> Option<Vec<Pos2>> {
            let (_, xf, page) = self.diagram_of(did)?;
            let zoom = tab.zoom * xf.determinant().abs().sqrt().max(1e-6);
            let r = r.inflate(grow / zoom, grow / zoom);
            Some([Point::new(r.x0, r.y0), Point::new(r.x1, r.y0), Point::new(r.x1, r.y1), Point::new(r.x0, r.y1)].iter().map(|p| self.graph_screen(page, xf * *p)).collect())
        };
        let ring = |did: u64, nid: u32, grow: f64, stroke: Stroke| {
            let Some((d, _, _)) = self.diagram_of(did) else { return };
            let Some(n) = d.laid.as_ref().and_then(|l| l.node(nid)) else { return };
            if let Some(q) = quad(did, n.rect, grow) {
                let r = egui::Rect::from_points(&q);
                painter.rect_stroke(r, 6.0, stroke, egui::StrokeKind::Outside);
            }
        };
        let tool = self.tool();
        let graph_tool = matches!(tool, Tool::Diagram | Tool::GraphLink);
        // The node under the pointer.
        if graph_tool && matches!(self.drag, Drag::None) {
            if let Some(h) = hover {
                let (page, pt) = self.page_point(tab, h);
                if let Some((did, Hit::Node(nid))) = self.graph_hit(page, pt) {
                    if self.graph.sel != Some((did, nid)) {
                        ring(did, nid, 2.0, Stroke::new(1.0, accent.gamma_multiply(0.6)));
                    }
                }
            }
        }
        // The chosen line.
        if let Some((did, from, to, link)) = self.graph.line {
            if let Some((d, xf, page)) = self.diagram_of(did) {
                if let Some(e) = d.laid.as_ref().and_then(|l| l.edges.iter().find(|e| e.from == from && e.to == to && e.link == link)) {
                    let pts: Vec<Pos2> = {
                        let mut v = vec![];
                        kurbo::flatten(e.path.elements().iter().cloned(), 0.25, |el| match el {
                            kurbo::PathEl::MoveTo(p) | kurbo::PathEl::LineTo(p) => v.push(self.graph_screen(page, xf * p)),
                            _ => {}
                        });
                        v
                    };
                    painter.add(egui::Shape::line(pts, Stroke::new(4.0, accent.gamma_multiply(0.45))));
                }
            }
        }
        // The chosen node, and its buttons.
        if let Some((did, nid)) = self.graph.sel {
            if graph_tool || self.persona == crate::app::Persona::Graph || tab.sel == [did] {
                ring(did, nid, 3.0, Stroke::new(2.0, accent));
            }
            if tool == Tool::Diagram && self.graph.typing.is_none() && matches!(self.drag, Drag::None) {
                for (at, plus) in self.graph_buttons() {
                    let on = hover.is_some_and(|h| h.distance(at) <= 9.0);
                    let r = if on { 8.5 } else { 7.5 };
                    painter.circle_filled(at, r, if plus { accent } else { Color32::WHITE });
                    painter.circle_stroke(at, r, Stroke::new(1.5, if plus { Color32::WHITE } else { accent }));
                    let c = if plus { Color32::WHITE } else { accent };
                    painter.line_segment([at - Vec2::new(3.5, 0.0), at + Vec2::new(3.5, 0.0)], Stroke::new(1.8, c));
                    if plus {
                        painter.line_segment([at - Vec2::new(0.0, 3.5), at + Vec2::new(0.0, 3.5)], Stroke::new(1.8, c));
                    }
                }
            }
        }
        // Connection dots beside the node under the pointer (and the chosen one): a line is drawn
        // from them.
        if tool == Tool::Diagram && matches!(self.drag, Drag::None) && self.graph.typing.is_none() {
            let mut shown: Vec<(u64, u32)> = vec![];
            if let Some(h) = hover {
                let (page, pt) = self.page_point(tab, h);
                if let Some((did, Hit::Node(nid))) = self.graph_hit(page, pt) {
                    shown.push((did, nid));
                } else if let Some(x) = self.graph_dot_at(h) {
                    shown.push(x);
                }
            }
            if let Some(s) = self.graph.sel {
                if !shown.contains(&s) {
                    shown.push(s);
                }
            }
            for (did, nid) in shown {
                for p in self.graph_dots(did, nid) {
                    let on = hover.is_some_and(|h| h.distance(p) <= 6.5);
                    let r = if on { 5.0 } else { 3.6 };
                    painter.circle_filled(p, r, if on { accent } else { Color32::WHITE });
                    painter.circle_stroke(p, r, Stroke::new(1.3, accent));
                }
            }
        }
        // A node dragged freely: the guides it lines up on, and the node it would hang from.
        if let Drag::GraphNode { diagram, node, cur, moved: true, free: true, .. } = &self.drag {
            if let Some((_, xf, page)) = self.diagram_of(*diagram) {
                for (a, b) in &self.graph.guides {
                    painter.line_segment([self.graph_screen(page, xf * *a), self.graph_screen(page, xf * *b)], Stroke::new(1.0, Color32::from_rgb(255, 59, 130)));
                }
            }
            if let Some(t) = self.graph_onto(*diagram, *node, *cur) {
                ring(*diagram, t, 4.0, Stroke::new(3.0, accent));
            }
        }
        // A node being dragged among its siblings (⌥): where it would go.
        if let Drag::GraphNode { diagram, node, cur, moved: true, page, free: false, .. } = &self.drag {
            let at = self.graph_screen(*page, *cur);
            if let Some((d, xf, _)) = self.diagram_of(*diagram) {
                let zoom = tab.zoom * xf.determinant().abs().sqrt();
                if let Some(n) = d.laid.as_ref().and_then(|l| l.node(*node)) {
                    let size = Vec2::new((n.rect.width() * zoom) as f32, (n.rect.height() * zoom) as f32);
                    let ghost = egui::Rect::from_center_size(at, size);
                    if d.kind != DiagramKind::Network {
                        painter.rect_filled(ghost, 6.0, accent.gamma_multiply(0.18));
                        painter.rect_stroke(ghost, 6.0, Stroke::new(1.5, accent), egui::StrokeKind::Inside);
                        if let Some(line) = n.lines.first() {
                            painter.text(ghost.center(), egui::Align2::CENTER_CENTER, &line.text, egui::FontId::proportional((line.size * zoom).clamp(9.0, 22.0) as f32), Color32::from_gray(30));
                        }
                    }
                }
            }
            match self.graph_drop(*diagram, *node, *cur) {
                Some(Drop::Onto(t)) => {
                    ring(*diagram, t, 4.0, Stroke::new(3.0, accent));
                    if let Some((d, xf, pg)) = self.diagram_of(*diagram) {
                        if let Some(r) = d.laid.as_ref().and_then(|l| l.node(t)).map(|n| n.rect) {
                            painter.line_segment([self.graph_screen(pg, xf * r.center()), at], Stroke::new(1.5, accent.gamma_multiply(0.7)));
                        }
                    }
                }
                Some(Drop::Order(_)) | Some(Drop::Side(_)) => {
                    painter.circle_filled(at, 4.0, accent);
                }
                _ => {}
            }
        }
        // A link being drawn.
        if let Drag::GraphLink { diagram, from, page, cur } = &self.drag {
            if let Some((d, xf, _)) = self.diagram_of(*diagram) {
                if let Some(r) = d.laid.as_ref().and_then(|l| l.node(*from)).map(|n| n.rect) {
                    let a = self.graph_screen(*page, xf * r.center());
                    let b = self.graph_screen(*page, *cur);
                    painter.add(egui::Shape::dashed_line(&[a, b], Stroke::new(2.0, accent), 6.0, 4.0));
                    painter.circle_filled(b, 4.0, accent);
                }
            }
            if let Some((did, Hit::Node(t))) = self.graph_hit(*page, *cur) {
                if did == *diagram && t != *from {
                    ring(did, t, 4.0, Stroke::new(3.0, accent));
                }
            }
        }
    }

    /// The text being typed into a node: a field over the node that grows with it.
    pub(crate) fn graph_editor(&mut self, ctx: &egui::Context) {
        let Some(ty) = self.graph.typing.as_ref() else { return };
        let (did, nid, label) = (ty.diagram, ty.node, ty.label);
        let Some((d, xf, page)) = self.diagram_of(did) else {
            self.graph.typing = None;
            return;
        };
        let Some(tab) = self.tab() else { return };
        let zoom = tab.zoom * xf.determinant().abs().sqrt().max(1e-6);
        let laid = d.laid.clone();
        // Where the field goes: over the node, or over the line's label.
        let (rect, size, fill, ink) = match (label, laid.as_ref()) {
            (None, Some(l)) => match l.node(nid) {
                Some(n) => {
                    let q = [Point::new(n.rect.x0, n.rect.y0), Point::new(n.rect.x1, n.rect.y1)].map(|p| self.graph_screen(page, xf * p));
                    let r = egui::Rect::from_two_pos(q[0], q[1]);
                    let s = n.lines.first().map(|l| l.size).unwrap_or(d.size);
                    let fill = if n.shape.open() { Color32::WHITE } else { to_c32(n.fill) };
                    let ink = if n.shape.open() { Color32::from_gray(30) } else { to_c32(n.ink) };
                    (r, s, fill, ink)
                }
                None => {
                    self.graph.typing = None;
                    return;
                }
            },
            (Some(of), Some(l)) => {
                let e = l.edges.iter().find(|e| match of {
                    LabelOf::Link(i) => e.link == Some(i),
                    LabelOf::Child(c) => e.to == c && e.link.is_none(),
                });
                match e {
                    Some(e) => {
                        let c = self.graph_screen(page, xf * e.label_at);
                        (egui::Rect::from_center_size(c, Vec2::new(120.0, 24.0)), d.size * 0.85, Color32::WHITE, Color32::from_gray(30))
                    }
                    None => {
                        self.graph.typing = None;
                        return;
                    }
                }
            }
            _ => return,
        };
        // Its keys first: ↩ keeps the text (⇧↩ breaks the line), Tab keeps it and adds a child,
        // Esc puts the old text back.
        let take = |ctx: &egui::Context, key: egui::Key, shift: bool| -> bool {
            ctx.input_mut(|i| {
                let at = i.events.iter().position(|e| matches!(e, egui::Event::Key { key: k, pressed: true, modifiers, .. } if *k == key && modifiers.shift == shift && !modifiers.command && !modifiers.alt));
                if let Some(at) = at {
                    i.events.remove(at);
                    i.events.retain(|e| !matches!(e, egui::Event::Key { key: k, pressed: false, .. } if *k == key));
                    true
                } else {
                    false
                }
            })
        };
        let enter = take(ctx, egui::Key::Enter, false);
        let tab_key = take(ctx, egui::Key::Tab, false);
        let esc = take(ctx, egui::Key::Escape, false);
        if esc {
            self.graph_cancel();
            return;
        }
        if enter || tab_key {
            self.graph_commit();
            if tab_key && label.is_none() {
                self.graph.sel = Some((did, nid));
                self.graph_add(false);
            }
            return;
        }
        let Some(ty) = self.graph.typing.as_mut() else { return };
        let px = ((size * zoom) as f32).clamp(10.0, 44.0);
        let id = egui::Id::new(("graph-typing", did, nid, label.is_some()));
        let mut buffer = ty.buffer.clone();
        let w = rect.width().max(80.0);
        let area = egui::Area::new(id.with("area")).order(egui::Order::Foreground).fixed_pos(rect.center() - Vec2::new(w / 2.0 + 6.0, rect.height() / 2.0 + 4.0)).show(ctx, |ui| {
            egui::Frame::new().fill(fill).stroke(Stroke::new(2.0, self.pal.accent)).corner_radius(7).inner_margin(egui::Margin::symmetric(6, 4)).show(ui, |ui| {
                let te = egui::TextEdit::multiline(&mut buffer).id(id).desired_width(w).desired_rows(1).frame(egui::Frame::NONE).font(egui::FontId::proportional(px)).text_color(ink).align(egui::Align2::CENTER_TOP);
                ui.add(te)
            })
        });
        let resp = area.inner.inner;
        if ty.focus > 0 {
            resp.request_focus();
            if ty.select_all {
                if let Some(mut st) = egui::TextEdit::load_state(ctx, id) {
                    let n = buffer.chars().count();
                    st.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(n))));
                    st.store(ctx, id);
                    ty.select_all = false;
                }
            } else if let Some(mut st) = egui::TextEdit::load_state(ctx, id) {
                let n = buffer.chars().count();
                st.cursor.set_char_range(Some(egui::text::CCursorRange::one(egui::text::CCursor::new(n))));
                st.store(ctx, id);
            }
            ty.focus -= 1;
        } else if resp.lost_focus() && !ctx.input(|i| i.pointer.any_pressed()) {
            // Focus taken elsewhere (a panel): the text stays.
            self.graph_commit();
            return;
        }
        if buffer != ty.buffer {
            ty.buffer = buffer.clone();
            // Live: the node grows as it's typed and the diagram makes room.
            let (lbl, node) = (ty.label, ty.node);
            if let Some(t) = self.tab_mut() {
                if let Some(dg) = diag_mut(t, did) {
                    match lbl {
                        None => {
                            if let Some(n) = dg.node_mut(node) {
                                n.text = buffer;
                            }
                        }
                        Some(LabelOf::Link(i)) => {
                            if let Some(l) = dg.links.get_mut(i) {
                                l.label = buffer;
                            }
                        }
                        Some(LabelOf::Child(c)) => {
                            if let Some(n) = dg.node_mut(c) {
                                n.label = buffer;
                            }
                        }
                    }
                }
                t.dirty = true;
                t.touch();
            }
        }
    }

    /// The diagram the options work on: the chosen one (or the one the chosen node is in).
    fn graph_target(&self) -> Option<u64> {
        if let Some((did, _)) = self.graph.sel {
            if self.diagram_of(did).is_some() {
                return Some(did);
            }
        }
        let tab = self.tab()?;
        tab.sel.iter().copied().find(|id| self.diagram_of(*id).is_some())
    }

    /// Graph's cards in the options panel: the diagram (kind, direction), its style, the chosen
    /// node, text to diagram, and organising.
    pub(crate) fn graph_options(&mut self, ui: &mut egui::Ui) {
        use crate::theme::{pslider, section, segmented};
        let pal = self.pal;
        let target = self.graph_target();
        let current: Option<Diagram> = target.and_then(|id| self.diagram_of(id).map(|(d, _, _)| d.clone()));
        let w = ui.available_width();
        // The kind: six tiles with their pictures (Pixelmator's shape picker).
        section(ui, &pal, "Diagrama", None, |ui| {
            let kind_now = current.as_ref().map(|d| d.kind).unwrap_or(self.graph.kind);
            // Three to a row, as wide as the card's inside (two 4-point gaps between them).
            let tile_w = ((ui.available_width() - 8.0) / 3.0).floor();
            let mut chosen = None;
            for row in DiagramKind::ALL.chunks(3) {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    for k in row {
                        if crate::theme::option_tile(ui, &pal, tile_w, k.icon(), k.short(), *k == kind_now, k.hint()).clicked() {
                            chosen = Some(*k);
                        }
                    }
                });
            }
            ui.label(RichText::new(kind_now.hint()).size(11.0).color(pal.muted));
            if let Some(k) = chosen {
                self.graph.kind = k;
                if let Some(id) = target {
                    self.graph_edit(id, "Tipo de diagrama", |d| d.set_kind(k));
                    if let Some(t) = self.tab_mut() {
                        if let Some(n) = t.doc.get_mut(id) {
                            n.name = k.name().to_string();
                        }
                    }
                }
            }
            if let (Some(id), Some(d)) = (target, current.as_ref()) {
                if matches!(d.kind, DiagramKind::OrgChart | DiagramKind::Flow | DiagramKind::Tree) {
                    let mut dir = d.dir;
                    let opts: Vec<(Dir, &str)> = Dir::ALL.iter().map(|x| (*x, x.arrow())).collect();
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Dirección").size(12.0));
                        segmented(ui, &pal, &mut dir, &opts, (ui.available_width() - 4.0).max(120.0));
                    });
                    if dir != d.dir {
                        self.graph_edit(id, "Dirección del diagrama", |dg| dg.dir = dir);
                    }
                }
            } else {
                ui.label(RichText::new("Haz clic en el Lienzo para empezar un diagrama de este tipo, o escríbelo en «Desde texto».").size(11.0).color(pal.muted));
                if ui.button("Insertar un ejemplo").clicked() {
                    self.graph_insert_example();
                }
            }
        });
        let Some(id) = target else {
            self.graph_outline_card(ui, None);
            return;
        };
        let Some(d) = current else { return };
        // The look: theme, shapes, lines, type and spacing.
        section(ui, &pal, "Estilo", None, |ui| {
            ui.label(RichText::new("Tema").size(11.0).color(pal.muted));
            let mut theme = None;
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(5.0, 5.0);
                for (i, t) in graph::THEMES.iter().enumerate() {
                    let (r, resp) = ui.allocate_exact_size(Vec2::new(54.0, 22.0), egui::Sense::click());
                    let on = d.theme % graph::THEMES.len() == i;
                    ui.painter().rect_filled(r, 6.0, pal.field);
                    let cw = (r.width() - 8.0) / 5.0;
                    let colours = [t.root, t.colors[0], t.colors[1], t.colors[2], t.colors[3]];
                    for (k, c) in colours.iter().enumerate() {
                        let cr = egui::Rect::from_min_size(egui::pos2(r.left() + 4.0 + k as f32 * cw, r.top() + 4.0), Vec2::new(cw - 1.0, r.height() - 8.0));
                        ui.painter().rect_filled(cr, 2.0, Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, *c as u8));
                    }
                    ui.painter().rect_stroke(r, 6.0, Stroke::new(if on && d.colors.is_empty() { 2.0 } else { 1.0 }, if on && d.colors.is_empty() { pal.accent } else { pal.line }), egui::StrokeKind::Inside);
                    if resp.on_hover_text(t.name).clicked() {
                        theme = Some(i);
                    }
                }
            });
            if let Some(i) = theme {
                self.graph_edit(id, "Tema del diagrama", |dg| {
                    dg.theme = i;
                    dg.colors.clear();
                });
            }
            // The document's colour schemes (from the colour wheel).
            let schemes = self.tab().map(|t| t.doc.schemes.clone()).unwrap_or_default();
            let mut scheme = None;
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(5.0, 5.0);
                for s in &schemes {
                    if crate::harmony::scheme_tile(ui, &pal, &s.colors, d.colors == s.colors, &s.name) {
                        scheme = Some(s.colors.clone());
                    }
                }
                if ui.small_button("Rueda de colores…").on_hover_text("Armonías de color: guárdalas como esquema y úsalas aquí").clicked() {
                    let ctx = ui.ctx().clone();
                    self.open_harmony(&ctx);
                }
            });
            if let Some(cols) = scheme {
                self.graph_edit(id, "Esquema del diagrama", |dg| dg.colors = cols);
            }
            let mut shape = d.shape;
            ui.horizontal(|ui| {
                ui.label(RichText::new("Formas").size(12.0));
                crate::theme::combo("graph-shapes").width((ui.available_width() - 4.0).max(120.0)).selected_text(shape.name()).show_ui(ui, |ui| {
                    for s in NodeShape::ALL {
                        ui.selectable_value(&mut shape, s, s.name());
                    }
                });
            });
            if shape != d.shape {
                self.graph_edit(id, "Forma de los nodos", |dg| dg.shape = shape);
            }
            let mut links = d.links_as;
            let opts: Vec<(LinkStyle, &str)> = LinkStyle::ALL.iter().map(|x| (*x, x.name())).collect();
            ui.label(RichText::new("Líneas").size(11.0).color(pal.muted));
            segmented(ui, &pal, &mut links, &opts, w);
            if links != d.links_as {
                self.graph_edit(id, "Líneas del diagrama", |dg| dg.links_as = links);
            }
            let mut arrows = d.arrows;
            if ui.checkbox(&mut arrows, "Flechas").changed() {
                self.graph_edit(id, "Flechas", |dg| dg.arrows = arrows);
            }
            let mut v = d.clone();
            let mut changed = false;
            changed |= pslider(ui, "Grosor de las líneas", &mut v.link_width, 0.5..=6.0, " pt", 1, false).changed();
            changed |= pslider(ui, "Tamaño del texto", &mut v.size, 7.0..=36.0, " pt", 1, false).changed();
            changed |= pslider(ui, "Ancho del texto", &mut v.max_w, 60.0..=400.0, " pt", 0, false).on_hover_text("Lo más ancho que llega el texto de un nodo antes de seguir en otra línea").changed();
            changed |= pslider(ui, "Separación", &mut v.gap, 2.0..=80.0, " pt", 0, false).changed();
            changed |= pslider(ui, if d.kind == DiagramKind::Network { "Largo de las uniones" } else { "Entre niveles" }, &mut v.level_gap, 10.0..=200.0, " pt", 0, false).changed();
            let mut font = v.font.clone();
            ui.horizontal(|ui| {
                ui.label(RichText::new("Tipo de letra").size(12.0));
                let fams: Vec<String> = self.fonts.families.keys().cloned().collect();
                crate::theme::combo("graph-font").width((ui.available_width() - 4.0).max(120.0)).selected_text(font.clone()).height(320.0).show_ui(ui, |ui| {
                    for f in fams {
                        let label = f.clone();
                        ui.selectable_value(&mut font, f, label);
                    }
                });
            });
            if font != v.font {
                v.font = font;
                changed = true;
            }
            if changed {
                let (lw, sz, mw, gap, lg, font) = (v.link_width, v.size, v.max_w, v.gap, v.level_gap, v.font.clone());
                self.live_edit("Estilo del diagrama", |t| {
                    if let Some(dg) = diag_mut(t, id) {
                        dg.link_width = lw;
                        dg.size = sz;
                        dg.max_w = mw;
                        dg.gap = gap;
                        dg.level_gap = lg;
                        dg.font = font;
                    }
                });
            }
        });
        // The chosen node.
        if let Some((did, nid)) = self.graph.sel.filter(|(did, _)| *did == id) {
            if let Some(n) = d.node(nid).cloned() {
                section(ui, &pal, "Nodo", None, |ui| {
                    let mut text = n.text.clone();
                    let typed = ui.add(egui::TextEdit::multiline(&mut text).desired_rows(2).desired_width(f32::INFINITY).hint_text("Texto del nodo"));
                    if typed.changed() {
                        self.live_edit("Texto del nodo", |t| {
                            if let Some(m) = diag_mut(t, did).and_then(|dg| dg.node_mut(nid)) {
                                m.text = text.clone();
                            }
                        });
                    }
                    if n.parent.is_some() {
                        let mut label = n.label.clone();
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("Etiqueta").size(12.0)).on_hover_text("El texto sobre la línea que llega a este nodo («Sí», «No»)");
                            if ui.add(egui::TextEdit::singleline(&mut label).desired_width(f32::INFINITY).hint_text("de su línea")).changed() {
                                self.live_edit("Etiqueta de la línea", |t| {
                                    if let Some(m) = diag_mut(t, did).and_then(|dg| dg.node_mut(nid)) {
                                        m.label = label.clone();
                                    }
                                });
                            }
                        });
                    }
                    let mut shape = n.shape;
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Forma").size(12.0));
                        crate::theme::combo("graph-node-shape").width((ui.available_width() - 4.0).max(120.0)).selected_text(shape.name()).show_ui(ui, |ui| {
                            for s in NodeShape::ALL {
                                ui.selectable_value(&mut shape, s, s.name());
                            }
                        });
                    });
                    if shape != n.shape {
                        self.graph_edit(did, "Forma del nodo", |dg| {
                            if let Some(m) = dg.node_mut(nid) {
                                m.shape = shape;
                            }
                        });
                    }
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Color").size(12.0));
                        let mut c = n.fill.unwrap_or(Rgba::CLEAR);
                        if crate::colorui::edit_or_none(ui, &mut c) {
                            let fill = (c.a > 0.0).then_some(c);
                            self.graph_edit(did, "Color del nodo", |dg| {
                                if let Some(m) = dg.node_mut(nid) {
                                    m.fill = fill;
                                }
                            });
                        }
                        if n.fill.is_some() && ui.small_button("Del tema").clicked() {
                            self.graph_edit(did, "Color del nodo", |dg| {
                                if let Some(m) = dg.node_mut(nid) {
                                    m.fill = None;
                                }
                            });
                        }
                    });
                    // Draw's fills (gradients, patterns, textures...) for the node.
                    if crate::theme::fold_header(ui, &pal, "graph-node-paint", "Relleno de Draw", n.paint.is_some()) {
                        let shown = d.laid.as_ref().and_then(|l| l.node(nid)).map(|l| l.fill).unwrap_or(Rgba::WHITE);
                        let start = n.paint.clone().unwrap_or(Paint::Solid(n.fill.unwrap_or(shown)));
                        let p = self.paint_body(ui, &start, &[]);
                        if p != start {
                            self.live_edit("Relleno del nodo", |t| {
                                if let Some(m) = diag_mut(t, did).and_then(|dg| dg.node_mut(nid)) {
                                    m.paint = Some(p.clone());
                                }
                            });
                        }
                        if n.paint.is_some() && ui.button("Quitar el relleno de Draw").clicked() {
                            self.graph_edit(did, "Relleno del nodo", |dg| {
                                if let Some(m) = dg.node_mut(nid) {
                                    m.paint = None;
                                }
                            });
                        }
                    }
                    // Org charts and trees: hanging as a direct report or as an assistant/adviser.
                    let org = matches!(d.kind, DiagramKind::OrgChart | DiagramKind::Tree);
                    if org && n.parent.is_some() {
                        let mut assist = n.assist;
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("Relación").size(12.0));
                            let w = ui.available_width();
                            if crate::theme::segmented(ui, &pal, &mut assist, &[(false, "Directa"), (true, "Reporte o asesoría")], w) {
                                self.graph_edit(did, "Relación del nodo", |dg| {
                                    if let Some(m) = dg.node_mut(nid) {
                                        m.assist = assist;
                                        m.offset = None;
                                    }
                                });
                            }
                        });
                    }
                    let placed = n.offset.is_some() || (d.kind == DiagramKind::Network && n.pin.is_some());
                    ui.horizontal_wrapped(|ui| {
                        // Adding: a child, a sibling or (org charts and trees) an assistant.
                        ui.menu_button("Añadir ▾", |ui| {
                            if ui.button("Hijo   (Tab)").clicked() {
                                self.graph_add(false);
                                ui.close();
                            }
                            if ui.button("Hermano   (↩)").clicked() {
                                self.graph_add(true);
                                ui.close();
                            }
                            if org && ui.button("Reporte o asesoría   (línea discontinua)").clicked() {
                                self.graph_add_assistant();
                                ui.close();
                            }
                        });
                        if placed && ui.button("Posición automática").on_hover_text("Vuelve a su sitio en el orden del diagrama").clicked() {
                            self.graph_edit(did, "Posición automática", |dg| {
                                if let Some(m) = dg.node_mut(nid) {
                                    m.offset = None;
                                    m.pin = None;
                                }
                            });
                        }
                        let kids = d.kids(nid).len();
                        if kids > 0 && ui.button(if n.collapsed { "Desplegar" } else { "Plegar" }).on_hover_text("/").clicked() {
                            self.graph_edit(did, "Plegar", |dg| {
                                if let Some(m) = dg.node_mut(nid) {
                                    m.collapsed = !m.collapsed;
                                }
                            });
                        }
                        if ui.button("Subir").on_hover_text("⌥↑").clicked() {
                            self.graph_edit(did, "Cambiar de orden", |dg| {
                                dg.move_among_siblings(nid, -1);
                            });
                        }
                        if ui.button("Bajar").on_hover_text("⌥↓").clicked() {
                            self.graph_edit(did, "Cambiar de orden", |dg| {
                                dg.move_among_siblings(nid, 1);
                            });
                        }
                        if ui.button("Borrar").on_hover_text("⌫").clicked() {
                            self.set_tool(Tool::Diagram);
                            self.graph_delete();
                        }
                    });
                });
            }
        }
        // The chosen line: its own route, ends, stroke, colour and width (Visio's and
        // OmniGraffle's connector options), over the diagram's.
        if let Some((did, from, to, link)) = self.graph.line.filter(|l| l.0 == id) {
            let look = match link {
                Some(i) => d.links.get(i).map(|l| l.look),
                None => d.node(to).map(|n| n.look),
            };
            if let Some(look) = look {
                let names = |n: u32| d.node(n).map(|x| x.text.lines().next().unwrap_or("").to_string()).unwrap_or_default();
                section(ui, &pal, "Línea", None, |ui| {
                    ui.label(RichText::new(format!("{} → {}", names(from), names(to))).size(11.0).color(pal.muted));
                    let mut v = look;
                    let mut changed = false;
                    let routes: Vec<(Option<LinkStyle>, &str)> = vec![(None, "Del diagrama"), (Some(LinkStyle::Straight), "Recta"), (Some(LinkStyle::Elbow), "Codo"), (Some(LinkStyle::Curved), "Curva")];
                    changed |= segmented(ui, &pal, &mut v.route, &routes, w);
                    // Draw's arrowheads, shown as Draw shows them: at the start, halfway and the end.
                    crate::theme::section_title(ui, &pal, "Puntas y marcadores");
                    for (label, key, place) in [("Inicio", "graph-line-start", 0u8), ("Nodo", "graph-line-mid", 1), ("Final", "graph-line-end", 2)] {
                        let cur = match place {
                            0 => v.start,
                            1 => v.mid,
                            _ => v.end,
                        };
                        if let Some(pick) = head_combo(ui, &pal, key, label, cur, place == 1) {
                            match place {
                                0 => v.start = pick,
                                1 => v.mid = pick,
                                _ => v.end = pick,
                            }
                            changed = true;
                        }
                    }
                    // Draw's dash styles, with their pictures.
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        ui.add_sized(Vec2::new(44.0, 20.0), egui::Label::new(RichText::new("Estilo").size(12.0)));
                        let (pr, _) = ui.allocate_exact_size(Vec2::new(32.0, 18.0), egui::Sense::hover());
                        if let Some(p) = v.dash.pattern() {
                            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(pr));
                            crate::widths::dash_preview(&mut child, &pal, p, pr.size());
                        }
                        crate::theme::combo("graph-line-dash").width((ui.available_width() - 4.0).max(70.0)).selected_text(v.dash.name()).show_ui(ui, |ui| {
                            for k in graph::LineDash::ALL {
                                ui.horizontal(|ui| {
                                    let pic = match k.pattern() {
                                        Some(p) => crate::widths::dash_preview(ui, &pal, p, Vec2::new(48.0, 14.0)),
                                        None => ui.allocate_exact_size(Vec2::new(48.0, 14.0), egui::Sense::click()).1,
                                    };
                                    if ui.selectable_label(v.dash == k, k.name()).clicked() || pic.clicked() {
                                        v.dash = k;
                                        changed = true;
                                    }
                                });
                            }
                        });
                    });
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Color").size(12.0));
                        let mut c = v.color.unwrap_or(Rgba::CLEAR);
                        if crate::colorui::edit_or_none(ui, &mut c) {
                            v.color = (c.a > 0.0).then_some(c);
                            changed = true;
                        }
                        if v.color.is_some() && ui.small_button("Del tema").clicked() {
                            v.color = None;
                            changed = true;
                        }
                    });
                    let mut width = v.width.unwrap_or(d.link_width);
                    if pslider(ui, "Grosor", &mut width, 0.25..=12.0, " pt", 2, false).changed() {
                        v.width = Some(width);
                        changed = true;
                    }
                    ui.horizontal_wrapped(|ui| {
                        if !look.is_plain() && ui.button("Como el diagrama").on_hover_text("Quita el aspecto propio de esta línea").clicked() {
                            v = graph::LineLook::default();
                            changed = true;
                        }
                        if link.is_some() && ui.button("Invertir el sentido").clicked() {
                            if let Some(i) = link {
                                self.graph_edit(did, "Invertir la línea", |dg| {
                                    if let Some(l) = dg.links.get_mut(i) {
                                        std::mem::swap(&mut l.from, &mut l.to);
                                    }
                                });
                                self.graph.line = Some((did, to, from, link));
                            }
                        }
                    });
                    if changed {
                        self.live_edit("Aspecto de la línea", |t| {
                            if let Some(dg) = diag_mut(t, did) {
                                match link {
                                    Some(i) => {
                                        if let Some(l) = dg.links.get_mut(i) {
                                            l.look = v;
                                        }
                                    }
                                    None => {
                                        if let Some(n) = dg.node_mut(to) {
                                            n.look = v;
                                        }
                                    }
                                }
                            }
                        });
                    }
                });
            }
        }
        self.graph_outline_card(ui, Some(id));
        section(ui, &pal, "Organizar", None, |ui| {
            ui.horizontal_wrapped(|ui| {
                if ui.button("Ordenar de nuevo").on_hover_text("Quita los lados y los sitios puestos a mano: todo vuelve a su orden automático").clicked() {
                    self.graph_edit(id, "Ordenar de nuevo", |dg| {
                        for n in &mut dg.nodes {
                            n.left = None;
                            n.pin = None;
                            n.offset = None;
                        }
                        dg.laid = None;
                    });
                }
                if ui.button("Desplegar todo").clicked() {
                    self.graph_edit(id, "Desplegar todo", |dg| {
                        for n in &mut dg.nodes {
                            n.collapsed = false;
                        }
                    });
                }
                if ui.button("Convertir en objetos").on_hover_text("Formas, líneas y marcos de texto agrupados, para editarlos uno a uno en Draw y Form").clicked() {
                    self.graph_expand(id);
                }
            });
            ui.label(RichText::new("En el Lienzo: arrastra un nodo adonde quieras (sus líneas lo siguen y se alinea con los demás nodos; ⌘ sin ajuste); suéltalo sobre otro para colgarlo de él, o con ⌥ entre sus hermanos para cambiar su orden. Con la selección, un segundo clic en un nodo del diagrama elegido lo mueve solo.").size(11.0).color(pal.muted));
        });
    }

    /// «Desde texto»: the diagram as an outline to edit (or a new diagram from one).
    fn graph_outline_card(&mut self, ui: &mut egui::Ui, id: Option<u64>) {
        let pal = self.pal;
        let fresh = !matches!(&self.graph.outline, Some((who, _)) if *who == id);
        if fresh {
            let text = id.and_then(|i| self.diagram_of(i)).map(|(d, _, _)| graph::to_outline(d)).unwrap_or_else(|| "Idea central\n  Rama\n    Detalle\n  Otra rama".into());
            self.graph.outline = Some((id, text));
        }
        crate::theme::fold_section(ui, &pal, "graph-outline", "Desde texto", false, |ui| {
            ui.label(RichText::new("Una idea por línea; la sangría la cuelga de la de arriba. «A -> B: etiqueta» une dos nodos y «[Sí]» al final pone la etiqueta de su línea.").size(11.0).color(pal.muted));
            let mut apply = false;
            let mut make = false;
            if let Some((_, text)) = self.graph.outline.as_mut() {
                ui.add(egui::TextEdit::multiline(text).desired_rows(8).desired_width(f32::INFINITY).font(egui::TextStyle::Monospace));
            }
            ui.horizontal(|ui| {
                if id.is_some() && crate::dialogs_ui::primary(ui, &pal, "Aplicar") {
                    apply = true;
                }
                if ui.button("Diagrama nuevo").clicked() {
                    make = true;
                }
                if id.is_some() && ui.button("Volver a leer").clicked() {
                    self.graph.outline = None;
                }
            });
            let text = self.graph.outline.as_ref().map(|o| o.1.clone()).unwrap_or_default();
            if apply {
                if let Some(i) = id {
                    self.graph_edit(i, "Diagrama desde texto", |dg| graph::apply_outline(dg, &text));
                    self.graph.sel = None;
                }
            }
            if make {
                let mut d = Diagram::new(self.graph.kind);
                graph::apply_outline(&mut d, &text);
                self.graph_insert(d);
            }
        });
    }

    /// Places a diagram in the middle of the page shown, chosen.
    fn graph_insert(&mut self, d: Diagram) {
        let Some(tab) = self.tab() else { return };
        let page = tab.page;
        let Some(pg) = tab.pages().get(page) else { return };
        let (w, h) = (pg.w, pg.h);
        let mut made = 0;
        let node_for = |id: u64, app: &App| app.diagram_node(id, d.clone(), Point::new(w / 2.0, h / 2.0), kurbo::Size::new(w * 0.9, h * 0.9));
        let id = self.tab_mut().map(|t| t.doc.new_id()).unwrap_or(0);
        let node = node_for(id, self);
        self.edit("Nuevo diagrama", |t| {
            t.insert(page, node);
            t.sel = vec![id];
            made = id;
        });
        let root = self.diagram_of(made).and_then(|(d, _, _)| d.roots().first().copied());
        self.graph.sel = root.map(|r| (made, r));
        self.graph.outline = None;
        self.set_tool(Tool::Move);
    }

    /// An example of the kind chosen, in the middle of the page.
    pub(crate) fn graph_insert_example(&mut self) {
        let d = graph::example(self.graph.kind);
        self.graph_insert(d);
    }

    /// The diagram turned into ordinary objects (shapes, lines and text frames in a group), for
    /// Draw and Form.
    pub(crate) fn graph_expand(&mut self, id: u64) {
        let Some((d, xf, _)) = self.diagram_of(id) else { return };
        let laid = match d.laid_now() {
            Some(l) => (**l).clone(),
            None => graph::layout(d, &self.fonts),
        };
        let (font, name, d_size) = (d.font.clone(), d.kind.name().to_string(), d.size);
        let faces = crate::chart::Faces::new(&self.fonts, &d.font);
        let shape = |geom: kurbo::BezPath, fill: Paint, stroke: StrokeStyle| -> ShapeData {
            let mut p = geom;
            p.apply_affine(xf);
            ShapeData { geom: Geom::Path(VPath::from_bez(&p)), fill, stroke, xf: Xf::default(), frame: false }
        };
        self.edit("Convertir en objetos", |t| {
            let gid = t.doc.new_id();
            let mut group = Node::new(gid, &format!("{name} (objetos)"), Kind::Group);
            // The connectors: lines with Draw's own arrowheads at their ends (the arrowhead
            // editor changes them), dashed or dotted as they were.
            let k = xf.determinant().abs().sqrt();
            for e in &laid.edges {
                let mut st = StrokeStyle::solid(e.color, e.width * k);
                st.cap = Cap::Round;
                st.join = Join::Round;
                st.dash = graph::edge_dash(e);
                if e.arrow.is_some() {
                    st.end_arrow = e.head;
                }
                if e.tail.is_some() {
                    st.start_arrow = e.tail_head;
                }
                let lid = t.doc.new_id();
                group.children.push(Node::new(lid, "Conector", Kind::Shape(shape(e.path.clone(), Paint::None, st))));
                // Its label on a white pill, with its text.
                if !e.label.is_empty() {
                    let size = d_size * 0.85;
                    let tw = faces.width(&e.label, size, false) + 10.0;
                    let pill = kurbo::RoundedRect::from_rect(kurbo::Rect::from_center_size(e.label_at, (tw, size * 1.5)), size * 0.75);
                    let pill = kurbo::Shape::to_path(&pill, 0.1);
                    let lg = t.doc.new_id();
                    let mut lnode = Node::new(lg, &format!("Etiqueta: {}", e.label), Kind::Group);
                    let pid = t.doc.new_id();
                    lnode.children.push(Node::new(pid, "Fondo de la etiqueta", Kind::Shape(shape(pill, Paint::Solid(Rgba::WHITE), StrokeStyle::solid(e.color, 0.8 * k)))));
                    let cf = CharFmt { family: font.clone(), style: "Regular".into(), size, color: Rgba::hex(0x1D1D1F), ..CharFmt::default() };
                    let pf = ParaFmt { align: Align::Center, ..ParaFmt::default() };
                    let (mut frame, _) = crate::sample::text_node(&mut t.doc, "Texto de la etiqueta", 0.0, 0.0, tw, size * 1.5, vec![Para::new(&e.label, "[Párrafo básico]", cf, pf)], 1);
                    if let Kind::Text(td) = &mut frame.kind {
                        td.xf = Xf::from(xf * Affine::translate((e.label_at.x - tw / 2.0, e.label_at.y - size * 0.75)));
                        td.valign = VAlign::Center;
                    }
                    lnode.children.push(frame);
                    group.children.push(lnode);
                }
            }
            // Each node: its shape and its text together in a group of their own, so both stay
            // editable (double click the text to type, the shape to change its outline).
            for n in &laid.nodes {
                let outline = graph::shape_path(n.shape, n.rect);
                let ngid = t.doc.new_id();
                let first = n.lines.first().map(|l| l.text.clone()).unwrap_or_default();
                let mut node_group = Node::new(ngid, &format!("Nodo: {}", first.trim()), Kind::Group);
                let nid = t.doc.new_id();
                let (fill, stroke) = match n.shape {
                    NodeShape::Underline => (Paint::None, StrokeStyle::solid(n.accent, n.accent_w)),
                    NodeShape::Plain => (Paint::None, StrokeStyle::default()),
                    _ => (n.paint.clone().unwrap_or(Paint::Solid(n.fill)), StrokeStyle::solid(n.stroke, 1.0)),
                };
                if n.shape != NodeShape::Plain {
                    node_group.children.push(Node::new(nid, "Forma del nodo", Kind::Shape(shape(outline, fill, stroke))));
                }
                // Its text in a frame of its own, centred.
                let th: f64 = n.lines.iter().map(graph::line_h).sum();
                let top = graph::text_top(n, th);
                let tw = n.lines.iter().map(|l| l.w).fold(0.0, f64::max) + 6.0;
                let paras: Vec<Para> = n
                    .lines
                    .iter()
                    .map(|l| {
                        let cf = CharFmt { family: font.clone(), style: if l.bold { "Bold".into() } else { "Regular".into() }, size: l.size, color: n.ink, ..CharFmt::default() };
                        let pf = ParaFmt { align: Align::Center, ..ParaFmt::default() };
                        Para::new(&l.text, "[Párrafo básico]", cf, pf)
                    })
                    .collect();
                let x0 = n.rect.center().x - tw / 2.0;
                let (mut frame, _) = crate::sample::text_node(&mut t.doc, "Texto del nodo", 0.0, 0.0, tw, th + 4.0, paras, 1);
                if let Kind::Text(td) = &mut frame.kind {
                    td.xf = Xf::from(xf * Affine::translate((x0, top - 1.0)));
                    td.valign = VAlign::Center;
                }
                node_group.children.push(frame);
                group.children.push(node_group);
            }
            crate::tools::replace_node(&mut t.doc, id, group);
            t.sel = vec![gid];
        });
        self.graph.sel = None;
        self.graph.line = None;
        let now = self.graph.now;
        self.notify("El diagrama es ahora un grupo de formas, líneas y textos: edítalos uno a uno.", now);
    }

    /// A Draw document (A4 across) with an example mind map in the middle (Graph's sample).
    pub(crate) fn graph_sample_tab(&self) -> crate::app::DocTab {
        let doc = crate::sample::new_document(&crate::sample::NewDoc {
            title: "Mapa mental".into(),
            kind: DocKind::Vector,
            w: 842.0,
            h: 595.0,
            pages: 1,
            facing: false,
            margins: 36.0,
            columns: 1,
            gutter: 12.0,
            bleed: 0.0,
            dpi: 300.0,
            unit: Unit::Mm,
            color: ColorMode::Rgb,
            profile: None,
            transparent: false,
        });
        let mut tab = crate::app::DocTab::new(doc, None);
        let d = graph::example(DiagramKind::MindMap);
        let id = tab.doc.new_id();
        let node = self.diagram_node(id, d, Point::new(421.0, 297.0), kurbo::Size::new(760.0, 520.0));
        tab.insert(0, node);
        tab.sel = vec![id];
        tab.need_fit = true;
        tab
    }

    /// A diagram as an object of the document, its middle at `centre`, made smaller to fit
    /// `room` when it's larger.
    pub(crate) fn diagram_node(&self, id: u64, d: Diagram, centre: Point, room: kurbo::Size) -> Node {
        let b = graph::layout(&d, &self.fonts).bounds;
        let k = (room.width / b.width().max(1.0)).min(room.height / b.height().max(1.0)).min(1.0);
        let xf = Affine::translate(centre.to_vec2()) * Affine::scale(k) * Affine::translate(-b.center().to_vec2());
        let name = d.kind.name();
        Node::new(id, name, Kind::Shape(ShapeData { geom: Geom::Diagram(Box::new(d)), fill: Paint::None, stroke: StrokeStyle::default(), xf: Xf::from(xf), frame: false }))
    }

    /// PRESSCRAFT_TEST=graphkinds: one example of every kind of diagram on a large page.
    pub(crate) fn test_graph_kinds(&mut self) {
        self.set_persona(crate::app::Persona::Graph);
        let fonts = &self.fonts;
        let laid: Vec<(DiagramKind, Diagram, kurbo::Rect)> = DiagramKind::ALL
            .iter()
            .map(|k| {
                let d = graph::example(*k);
                let b = graph::layout(&d, fonts).bounds;
                (*k, d, b)
            })
            .collect();
        let Some(tab) = self.tab_mut() else { return };
        let page = tab.page;
        if let Some(pg) = tab.pages_mut().get_mut(page) {
            pg.w = 1680.0;
            pg.h = 1060.0;
            pg.keep_own_setup();
            for l in &mut pg.layers {
                l.children.clear();
            }
        }
        for (i, (kind, d, b)) in laid.into_iter().enumerate() {
            let (cw, ch) = (540.0, 500.0);
            let centre = Point::new(30.0 + cw / 2.0 + (i % 3) as f64 * (cw + 20.0), 30.0 + ch / 2.0 + (i / 3) as f64 * (ch + 20.0));
            let k = (cw / b.width()).min(ch / b.height()).min(1.2);
            let xf = Affine::translate(centre.to_vec2()) * Affine::scale(k) * Affine::translate(-b.center().to_vec2());
            let id = tab.doc.new_id();
            tab.insert(page, Node::new(id, kind.name(), Kind::Shape(ShapeData { geom: Geom::Diagram(Box::new(d)), fill: Paint::None, stroke: StrokeStyle::default(), xf: Xf::from(xf), frame: false })));
        }
        tab.sel.clear();
        tab.need_fit = true;
        tab.touch();
    }

    /// PRESSCRAFT_TEST=graphshow:<n>: Graph's sample page with the example of kind n (0 mind map
    /// … 5 network), its root chosen.
    pub(crate) fn test_graph_show(&mut self, n: usize) {
        self.set_persona(crate::app::Persona::Graph);
        let kind = DiagramKind::ALL[n.min(5)];
        self.graph.kind = kind;
        let mut tab = self.graph_sample_tab();
        let id = tab.doc.new_id();
        let node = self.diagram_node(id, graph::example(kind), Point::new(421.0, 297.0), kurbo::Size::new(780.0, 540.0));
        if let Some(l) = tab.doc.pages[0].layers.first_mut() {
            l.children = vec![node];
        }
        tab.sel = vec![id];
        tab.doc.title = kind.name().to_string();
        self.docs.push(tab);
        self.active = self.docs.len() - 1;
        self.set_tool(Tool::Diagram);
        let root = self.diagram_of(id).and_then(|(d, _, _)| d.roots().first().copied());
        self.graph_choose(id, root);
    }

    /// PRESSCRAFT_TEST=graphline: the flowchart example with a line chosen and given a look of
    /// its own (an elbow, a circle at its start, an open arrow at its end, dotted, red).
    pub(crate) fn test_graph_line(&mut self) {
        self.test_graph_show(2);
        let Some(did) = self.tab().and_then(|t| t.sel.first().copied()) else { return };
        let edge = self.diagram_of(did).and_then(|(d, _, _)| d.laid.clone().or_else(|| Some(std::sync::Arc::new(graph::layout(d, &self.fonts))))).and_then(|l| l.edges.iter().find(|e| e.link.is_none()).map(|e| (e.from, e.to)));
        let Some((from, to)) = edge else { return };
        if let Some(t) = self.tab_mut() {
            if let Some(n) = diag_mut(t, did).and_then(|d| d.node_mut(to)) {
                n.look = graph::LineLook { route: Some(LinkStyle::Elbow), start: Some(crate::model::ArrowHead::Circle), end: Some(crate::model::ArrowHead::Open), dash: graph::LineDash::Dotted, color: Some(Rgba::hex(0xFF3B30)), width: Some(2.5), mid: None };
            }
            t.touch();
        }
        self.graph.sel = None;
        self.graph.line = Some((did, from, to, None));
    }

    /// PRESSCRAFT_TEST=graphmove: the org chart example with a person moved by hand (its team
    /// along, its lines following), an assistant beside the root, a line with Draw's dashes and a
    /// middle arrowhead, and a node filled with a gradient.
    pub(crate) fn test_graph_move(&mut self) {
        self.test_graph_show(1);
        let Some(did) = self.tab().and_then(|t| t.sel.first().copied()) else { return };
        let Some(t) = self.tab_mut() else { return };
        if let Some(d) = diag_mut(t, did) {
            let find = |d: &Diagram, s: &str| d.nodes.iter().find(|n| n.text.starts_with(s)).map(|n| n.id);
            if let Some(root) = d.roots().first().copied() {
                let a = d.add_assistant(root);
                if let Some(n) = d.node_mut(a) {
                    n.text = "Asistente\nDirección".into();
                }
            }
            if let Some(id) = find(d, "Carmen") {
                if let Some(n) = d.node_mut(id) {
                    n.offset = Some([60.0, 70.0]);
                }
            }
            if let Some(id) = find(d, "Luis") {
                if let Some(n) = d.node_mut(id) {
                    n.look = graph::LineLook { dash: graph::LineDash::DashDot, mid: Some(crate::model::ArrowHead::Triangle), color: Some(Rgba::hex(0xFF3B30)), width: Some(2.0), ..Default::default() };
                    n.paint = Some(Paint::Linear(Gradient::linear(Rgba::hex(0xFF9500), Rgba::hex(0xFF2D55))));
                }
            }
        }
        t.touch();
    }

    /// PRESSCRAFT_TEST=graphedit: Graph's sample mind map with an idea chosen and being typed in
    /// (=graphdrag: an idea dragged onto another branch, still held).
    pub(crate) fn test_graph_edit(&mut self, typing: bool) {
        self.set_persona(crate::app::Persona::Graph);
        let tab = self.graph_sample_tab();
        self.docs.push(tab);
        self.active = self.docs.len() - 1;
        self.set_tool(Tool::Diagram);
        let Some(did) = self.tab().and_then(|t| t.sel.first().copied()) else { return };
        let pick = self.diagram_of(did).and_then(|(d, _, _)| d.nodes.iter().find(|n| n.text == "Mercado").map(|n| n.id));
        if let Some(nid) = pick {
            self.graph_choose(did, Some(nid));
            if typing {
                self.graph_add(false);
                if let Some(ty) = self.graph.typing.as_mut() {
                    ty.buffer = "Encuestas a clientes".into();
                }
                let (lbl, node) = self.graph.typing.as_ref().map(|t| (t.label, t.node)).unwrap_or((None, 0));
                let _ = lbl;
                if let Some(t) = self.tab_mut() {
                    if let Some(n) = diag_mut(t, did).and_then(|d| d.node_mut(node)) {
                        n.text = "Encuestas a clientes".into();
                    }
                    t.touch();
                }
            }
        }
    }
}

/// Where a dragged node would go.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Drop {
    /// Hanging from that node.
    Onto(u32),
    /// At this place among its siblings.
    Order(usize),
    /// A mind map's main branch on the left (true) or right side.
    Side(bool),
    /// A network's node put here (diagram units).
    Free(Point),
}

fn to_c32(c: Rgba) -> Color32 {
    let [r, g, b, a] = c.to_u8();
    Color32::from_rgba_unmultiplied(r, g, b, a)
}

/// An arrowhead row as Draw's Trazado panel shows it: its name, its picture and a list of Draw's
/// arrowheads with their pictures («Del diagrama» first). Returns the one picked.
pub(crate) fn head_combo(ui: &mut egui::Ui, pal: &crate::theme::Pal, key: &str, label: &str, cur: Option<crate::model::ArrowHead>, middle: bool) -> Option<Option<crate::model::ArrowHead>> {
    use crate::model::{ArrowHead, Marker};
    let mut out = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        ui.add_sized(Vec2::new(44.0, 20.0), egui::Label::new(RichText::new(label).size(12.0)));
        let (pr, _) = ui.allocate_exact_size(Vec2::new(32.0, 18.0), egui::Sense::hover());
        if let Some(h) = cur.filter(|h| *h != ArrowHead::None) {
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(pr));
            crate::arrowedit::marker_preview(&mut child, &Marker::from_arrow(h), pr.size(), pal.ink);
        }
        let none = if middle { "Ninguna" } else { "Del diagrama" };
        let name = cur.map(|h| h.name()).unwrap_or(none);
        crate::theme::combo(key).width((ui.available_width() - 4.0).max(70.0)).selected_text(name).show_ui(ui, |ui| {
            if ui.selectable_label(cur.is_none(), none).clicked() {
                out = Some(None);
            }
            for h in ArrowHead::ALL {
                if middle && h == ArrowHead::None {
                    continue;
                }
                ui.horizontal(|ui| {
                    let pic = if h == ArrowHead::None { ui.allocate_exact_size(Vec2::new(46.0, 18.0), egui::Sense::click()).1 } else { crate::arrowedit::marker_preview(ui, &Marker::from_arrow(h), Vec2::new(46.0, 18.0), pal.ink) };
                    if ui.selectable_label(cur == Some(h), h.name()).clicked() || pic.clicked() {
                        out = Some(Some(h));
                    }
                });
            }
        });
    });
    out
}
