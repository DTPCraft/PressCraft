//! `PRESSCRAFT_TEST=alltools`: every tool of the three modes, tried on the real canvas with real
//! pointer events, the way a person uses it: a drag on an empty part of the page, a click or a
//! drag on an object, a few clicks for the pen, Alt+click and a drag for the clone brush... Each
//! tool starts from a fresh test page (two rectangles and a line in Draw and Form, a photo in
//! Pixel). Before and after it, the document, the selections, the view and the colours are
//! compared, and one line per tool is printed: «✓ Draw · Corazón: documento» or «✗ … no hizo
//! nada». Then the program quits, with exit code 1 when some tool did nothing.
//!
//! Run it on a visible (unlocked) screen: `PRESSCRAFT_TEST=alltools PressCraft --studio draw`.

use crate::app::{App, DocTab, Persona};
use crate::model::*;
use crate::tools::{Drag, Tool};
use eframe::egui::{self, Event, Key, Modifiers, PointerButton, Pos2};
use kurbo::Point;
use std::hash::{Hash, Hasher};

/// The two rectangles and the line of the vector test page (points).
const R1: kurbo::Rect = kurbo::Rect::new(60.0, 60.0, 200.0, 200.0);
const R2: kurbo::Rect = kurbo::Rect::new(320.0, 60.0, 460.0, 200.0);
const LINE: [Point; 3] = [Point::new(60.0, 300.0), Point::new(260.0, 300.0), Point::new(460.0, 300.0)];
/// Where Tabla's test table is (its top-left corner, points).
const TABLE_AT: Point = Point::new(60.0, 360.0);

/// What a tool may change.
#[derive(Clone, PartialEq)]
struct State {
    /// The document with every pixel layer's pixels left out (they are compared by `pixels`:
    /// layers compare equal only when they share their pixels in memory, so a stroke that changes
    /// nothing would otherwise count as a change).
    doc: Document,
    pixels: u64,
    sel: Vec<u64>,
    psel: Option<(u32, u32, u64)>,
    view: (i64, i64, i64),
    colours: (Paint, StrokeStyle, Rgba, Rgba),
    crop: Option<(usize, kurbo::Rect)>,
    text: bool,
    marks: (Option<(u64, usize, usize)>, Option<(u64, usize, usize)>, Option<(u64, usize, usize)>, bool),
    /// The last measure Medir took (it changes nothing else).
    measure: Option<(usize, i64, i64, i64, i64)>,
    /// Every object's id (to tell what a tool made).
    ids: Vec<u64>,
}

impl State {
    /// Which parts differ, in words.
    fn changes(&self, after: &State) -> Vec<&'static str> {
        let mut out = vec![];
        if self.doc != after.doc {
            out.push("documento");
        }
        if self.pixels != after.pixels {
            out.push("píxeles");
        }
        if self.sel != after.sel {
            out.push("selección");
        }
        if self.psel != after.psel {
            out.push("selección de píxeles");
        }
        if self.view != after.view {
            out.push("vista");
        }
        if self.colours != after.colours {
            out.push("colores");
        }
        if self.crop != after.crop {
            out.push("recorte");
        }
        if self.text != after.text {
            out.push("edición de texto");
        }
        if self.marks != after.marks {
            out.push("nodos o celdas");
        }
        if self.measure != after.measure {
            out.push("medida");
        }
        out
    }
}

/// One step of a gesture: frame offset and the events sent then.
type Step = (u64, Vec<Event>);

pub struct ToolTest {
    queue: Vec<(Persona, Tool)>,
    i: usize,
    f0: u64,
    plan: Vec<Step>,
    end: u64,
    before: Option<State>,
    lines: Vec<String>,
    failed: Vec<String>,
}

impl ToolTest {
    pub fn new() -> ToolTest {
        // PRESSCRAFT_TOOLS=Rect,Mano tries only the tools whose name contains one of the words.
        let only: Vec<String> = std::env::var("PRESSCRAFT_TOOLS").map(|s| s.split(',').map(|w| w.trim().to_lowercase()).filter(|w| !w.is_empty()).collect()).unwrap_or_default();
        let mut queue = vec![];
        for p in Persona::ALL {
            for t in crate::tools::tools_for(p) {
                let name = format!("{} · {}", mode_name(p), crate::tools::info(t).name).to_lowercase();
                if !queue.contains(&(p, t)) && (only.is_empty() || only.iter().any(|w| name.contains(w.as_str()))) {
                    queue.push((p, t));
                }
            }
        }
        ToolTest { queue, i: 0, f0: 0, plan: vec![], end: 0, before: None, lines: vec![], failed: vec![] }
    }
}

/// What a tool has to change to have done its work.
fn expected(tool: Tool, pixel: bool) -> &'static str {
    match tool {
        Tool::Hand | Tool::Zoom => "vista",
        Tool::Eyedropper => "colores",
        Tool::MarqueeRect | Tool::MarqueeEllipse | Tool::Lasso | Tool::PolyLasso | Tool::Wand => "selección de píxeles",
        Tool::Brush | Tool::PixelPencil | Tool::Eraser | Tool::Clone | Tool::Heal | Tool::Blur | Tool::Sharpen | Tool::Smudge | Tool::Dodge | Tool::Burn | Tool::Sponge | Tool::Solarize | Tool::Bucket => "píxeles",
        Tool::Gradient if pixel => "píxeles",
        // Trace: a click picks the picture to vectorize (and selects it).
        Tool::Trace => "selección",
        // Tabla's cells: a drag over a table chooses cells.
        Tool::Cell => "nodos o celdas",
        // Medir only measures: its measure is what it leaves.
        Tool::Measure => "medida",
        _ => "documento",
    }
}

fn mode_name(p: Persona) -> &'static str {
    p.name()
}

/// The test page of Draw and Form: a grey and a blue rectangle (no outline) and a black line
/// through three nodes, with empty room below them.
fn vector_tab() -> DocTab {
    let doc = crate::sample::new_document(&crate::sample::NewDoc {
        title: "Prueba de herramientas".into(),
        kind: DocKind::Vector,
        w: 595.0,
        h: 842.0,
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
    let mut tab = DocTab::new(doc, None);
    let rect = |tab: &mut DocTab, r: kurbo::Rect, c: u32, name: &str| {
        let id = tab.doc.new_id();
        let fill = Paint::Solid(Rgba::hex(c));
        tab.insert(0, Node::new(id, name, Kind::Shape(ShapeData { geom: Geom::Rect { w: r.width(), h: r.height(), r: 0.0, rc: None, ck: None }, fill, stroke: StrokeStyle::default(), xf: Xf::translate(r.x0, r.y0), frame: false })));
    };
    rect(&mut tab, R1, 0x888888, "Gris");
    rect(&mut tab, R2, 0x3366CC, "Azul");
    let id = tab.doc.new_id();
    let path = VPath { subs: vec![SubPath { nodes: LINE.iter().map(|p| PNode::corner(p.x, p.y)).collect(), closed: false }] };
    tab.insert(0, Node::new(id, "Línea", Kind::Shape(ShapeData { geom: Geom::Path(path), fill: Paint::None, stroke: StrokeStyle::solid(Rgba::BLACK, 3.0), xf: Xf::default(), frame: false })));
    tab.sel.clear();
    tab
}

/// The test page of Pixel: a painted photo, nothing selected (as just opened), and the same
/// rectangles and line as in Draw on top of it (the tools Pixel shares with Draw work on them).
fn photo_tab() -> DocTab {
    let mut tab = DocTab::new(crate::fileio::doc_from_pixmap(crate::raster::landscape(1200, 800, false), "Prueba de herramientas"), None);
    for (r, c, name) in [(R1, 0x888888, "Gris"), (R2, 0x3366CC, "Azul")] {
        let id = tab.doc.new_id();
        tab.insert(0, Node::new(id, name, Kind::Shape(ShapeData { geom: Geom::Rect { w: r.width(), h: r.height(), r: 0.0, rc: None, ck: None }, fill: Paint::Solid(Rgba::hex(c)), stroke: StrokeStyle::default(), xf: Xf::translate(r.x0, r.y0), frame: false })));
    }
    let id = tab.doc.new_id();
    let path = VPath { subs: vec![SubPath { nodes: LINE.iter().map(|p| PNode::corner(p.x, p.y)).collect(), closed: false }] };
    tab.insert(0, Node::new(id, "Línea", Kind::Shape(ShapeData { geom: Geom::Path(path), fill: Paint::None, stroke: StrokeStyle::solid(Rgba::BLACK, 3.0), xf: Xf::default(), frame: false })));
    tab.sel.clear();
    tab
}

fn hash<T: Hash>(v: &T) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    v.hash(&mut h);
    h.finish()
}

/// The document without its pixels (every pixel layer points at one empty picture) and a hash of
/// the pixels it had.
fn split_pixels(doc: &Document) -> (Document, u64) {
    fn walk(nodes: &mut [Node], blank: &Raster, h: &mut std::collections::hash_map::DefaultHasher) {
        for n in nodes {
            if let Kind::Pixel(p) = &mut n.kind {
                p.raster.0.data().hash(h);
                p.raster = blank.clone();
            }
            walk(&mut n.children, blank, h);
        }
    }
    // One picture shared by every copy: layers compare equal when they share it.
    static BLANK: std::sync::OnceLock<Raster> = std::sync::OnceLock::new();
    let blank = BLANK.get_or_init(|| Raster::new(1, 1)).clone();
    let mut h = std::collections::hash_map::DefaultHasher::new();
    let mut doc = doc.clone();
    for pg in doc.pages.iter_mut().chain(doc.masters.iter_mut()) {
        walk(&mut pg.layers, &blank, &mut h);
    }
    (doc, h.finish())
}

impl App {
    fn test_state(&self) -> State {
        let tab = &self.docs[self.active];
        let (doc, pixels) = split_pixels(&tab.doc);
        State {
            doc,
            pixels,
            sel: tab.sel.clone(),
            psel: tab.psel.as_ref().map(|s| (s.w, s.h, hash(&s.data))),
            view: ((tab.zoom * 1000.0) as i64, tab.pan.x as i64, tab.pan.y as i64),
            colours: (self.fill.clone(), self.stroke.clone(), self.fg, self.bg),
            crop: self.crop,
            text: tab.text.is_some(),
            marks: (self.node_sel, self.mesh_sel, self.table_cell, self.clone_src.is_some()),
            measure: self.measure_last.map(|(p, a, b)| (p, a.x.round() as i64, a.y.round() as i64, b.x.round() as i64, b.y.round() as i64)),
            ids: {
                let mut v = vec![];
                for p in tab.doc.pages.iter().chain(tab.doc.masters.iter()) {
                    for l in &p.layers {
                        l.walk(&mut |n| v.push(n.id));
                    }
                }
                v
            },
        }
    }

    /// A fresh test page and the tool to try, with the colours every test starts from.
    fn test_reset(&mut self, persona: Persona, tool: Tool) {
        self.persona = persona;
        self.measure_last = None;
        let mut tab = if matches!(persona, Persona::Pixel | Persona::Trace) { photo_tab() } else { vector_tab() };
        // Graph's page also holds a network diagram, below on the right (its nodes are linked).
        if persona == Persona::Graph {
            let d = crate::graph::example(crate::graph::DiagramKind::Network);
            let id = tab.doc.new_id();
            let node = self.diagram_node(id, d, Point::new(470.0, 600.0), kurbo::Size::new(220.0, 300.0));
            tab.insert(0, node);
            tab.sel.clear();
        }
        // Tabla's page also holds a table of 3 × 3 cells, below the line.
        if persona == Persona::Table {
            let id = tab.doc.new_id();
            let t = TableData::new(300.0, 90.0, 3, 3);
            tab.insert(0, Node::new(id, "Tabla", Kind::Shape(ShapeData { geom: Geom::Table(Box::new(t)), fill: Paint::None, stroke: StrokeStyle::default(), xf: Xf::translate(TABLE_AT.x, TABLE_AT.y), frame: false })));
            tab.sel.clear();
        }
        self.docs = vec![tab];
        self.trace = crate::traceui::TraceState::default();
        self.graph = crate::graphui::GraphState::default();
        self.active = 0;
        self.drag = Drag::None;
        self.dialog = None;
        self.crop = None;
        self.clone_src = None;
        self.node_sel = None;
        self.node_more.clear();
        self.mesh_sel = None;
        self.table_cell = None;
        self.table_cell_end = None;
        self.cell_typing = None;
        self.threading = None;
        self.flyout = None;
        self.hide_ui = false;
        self.fill = Paint::Solid(Rgba::hex(0x7B5CFF));
        self.stroke = StrokeStyle::solid(Rgba::hex(0x1D1D1F), 1.0);
        self.fg = Rgba::hex(0x5A22B8);
        self.bg = Rgba::WHITE;
        self.tools[persona.idx()] = Tool::Move;
        self.set_tool(tool);
        // The envelope and perspective tools work on the selected object.
        if matches!(tool, Tool::Envelope | Tool::Perspective) {
            let first = self.docs[0].doc.pages[0].layers.iter().flat_map(|l| l.children.iter()).find(|n| matches!(&n.kind, Kind::Shape(s) if matches!(s.geom, Geom::Rect { .. }))).map(|n| n.id);
            self.docs[0].sel = first.into_iter().collect();
        }
    }

    /// The gesture that uses `tool` (page points turned into screen points now that the page is
    /// fitted in the window).
    fn test_plan(&self, tool: Tool) -> Vec<Step> {
        let tab = &self.docs[self.active];
        let rect = self.canvas_rect;
        let s = |p: Point| crate::canvas::page_to_screen(tab, rect, 0, p);
        let page = &tab.doc.pages[0];
        let (w, h) = (page.w, page.h);
        let pixel = matches!(self.persona, Persona::Pixel | Persona::Trace);
        // An empty part of the page (in Pixel, a part of the photo) and the objects.
        let (a, b, c) = if pixel { (Point::new(w * 0.3, h * 0.3), Point::new(w * 0.6, h * 0.65), Point::new(w * 0.4, h * 0.75)) } else { (Point::new(120.0, 450.0), Point::new(320.0, 640.0), Point::new(180.0, 700.0)) };
        let (r1, r2) = (R1.center(), R2.center());
        let none = Modifiers::NONE;
        let press = |p: Pos2| Event::PointerButton { pos: p, button: PointerButton::Primary, pressed: true, modifiers: none };
        let release = |p: Pos2| Event::PointerButton { pos: p, button: PointerButton::Primary, pressed: false, modifiers: none };
        let key = |k: Key| vec![Event::Key { key: k, physical_key: None, pressed: true, repeat: false, modifiers: none }, Event::Key { key: k, physical_key: None, pressed: false, repeat: false, modifiers: none }];
        let mut plan: Vec<Step> = vec![];
        let mut f = 0u64;
        let at = |plan: &mut Vec<Step>, f: &mut u64, ev: Vec<Event>| {
            *f += 1;
            plan.push((*f, ev));
        };
        // A click, with modifier keys held down around it when `m` has any.
        let click = |plan: &mut Vec<Step>, f: &mut u64, p: Point, m: Modifiers| {
            let q = s(p);
            at(plan, f, vec![Event::PointerMoved(q), Event::ModifiersChanged(m)]);
            at(plan, f, vec![press(q)]);
            at(plan, f, vec![release(q)]);
            at(plan, f, vec![Event::ModifiersChanged(none)]);
        };
        let drag = |plan: &mut Vec<Step>, f: &mut u64, from: Point, to: Point| {
            let (p, q) = (s(from), s(to));
            at(plan, f, vec![Event::PointerMoved(p)]);
            at(plan, f, vec![press(p)]);
            for i in 1..=8 {
                // A slight bow, so freehand tools get a curve.
                let t = i as f32 / 8.0;
                let bow = egui::vec2(0.0, (t * std::f32::consts::PI).sin() * 24.0);
                at(plan, f, vec![Event::PointerMoved(p + (q - p) * t + bow)]);
            }
            at(plan, f, vec![release(q)]);
            at(plan, f, vec![]);
        };
        match tool {
            Tool::Move if pixel => drag(&mut plan, &mut f, a, b),
            Tool::Move => drag(&mut plan, &mut f, r1, r1 + kurbo::Vec2::new(60.0, 90.0)),
            Tool::Node => {
                click(&mut plan, &mut f, Point::new(150.0, 300.0), none);
                drag(&mut plan, &mut f, LINE[1], LINE[1] + kurbo::Vec2::new(0.0, 80.0));
            }
            Tool::Zoom | Tool::Wand | Tool::Bucket | Tool::ArtText | Tool::Trace => click(&mut plan, &mut f, a, none),
            Tool::Eyedropper => click(&mut plan, &mut f, if pixel { a } else { r2 }, none),
            // Trazado keeps the object in edit mode, as Selección: it's moved.
            Tool::Outline if !pixel => drag(&mut plan, &mut f, r1, r1 + kurbo::Vec2::new(60.0, 90.0)),
            Tool::Fill | Tool::Mesh | Tool::Outline => click(&mut plan, &mut f, r1, none),
            // The eraser across the first square; Silueta outward from its right edge.
            Tool::VEraser => drag(&mut plan, &mut f, Point::new(R1.x0 - 10.0, r1.y), Point::new(R1.x1 + 10.0, r1.y)),
            Tool::Contour => drag(&mut plan, &mut f, Point::new(R1.x1 - 1.0, r1.y), Point::new(R1.x1 + 40.0, r1.y)),
            // Mezclar: from the grey square to the blue one.
            Tool::Blend => drag(&mut plan, &mut f, r1, r2),
            // Medir: across the first square.
            Tool::Measure => drag(&mut plan, &mut f, Point::new(R1.x0 - 20.0, r1.y), Point::new(R1.x1 + 20.0, r1.y)),
            // Cotas: the square's top corners, then where the line goes.
            Tool::Dimension => {
                click(&mut plan, &mut f, Point::new(R1.x0, R1.y0), none);
                click(&mut plan, &mut f, Point::new(R1.x1, R1.y0), none);
                click(&mut plan, &mut f, Point::new(r1.x, R1.y0 - 30.0), none);
            }
            Tool::Knife => click(&mut plan, &mut f, Point::new(150.0, 300.0), none),
            Tool::Gradient if !pixel => drag(&mut plan, &mut f, Point::new(R1.x0 + 10.0, r1.y), Point::new(R1.x1 - 10.0, r1.y)),
            Tool::Transparency | Tool::Shadow | Tool::Extrude => drag(&mut plan, &mut f, r1, r1 + kurbo::Vec2::new(70.0, 50.0)),
            Tool::Envelope | Tool::Perspective => {
                let kind = if tool == Tool::Envelope { 0 } else { 1 };
                let h0 = self.fx_handles(kind).first().map(|(_, _, p)| *p).unwrap_or(Point::new(R1.x0, R1.y0));
                drag(&mut plan, &mut f, h0, h0 + kurbo::Vec2::new(40.0, 30.0));
            }
            Tool::PageTool => drag(&mut plan, &mut f, Point::new(w, h / 2.0), Point::new(w + 80.0, h / 2.0)),
            // Draw and Form crop the objects under the rectangle (over the first one); Pixel the
            // Lienzo.
            Tool::Crop => {
                if pixel {
                    drag(&mut plan, &mut f, a, b);
                } else {
                    drag(&mut plan, &mut f, Point::new(R1.x0 - 10.0, R1.y0 - 10.0), r1);
                }
                at(&mut plan, &mut f, key(Key::Enter));
                at(&mut plan, &mut f, vec![]);
            }
            Tool::Pen => {
                click(&mut plan, &mut f, a, none);
                click(&mut plan, &mut f, b, none);
                click(&mut plan, &mut f, c, none);
                at(&mut plan, &mut f, key(Key::Enter));
                at(&mut plan, &mut f, vec![]);
            }
            Tool::PolyLasso => {
                click(&mut plan, &mut f, a, none);
                click(&mut plan, &mut f, b, none);
                click(&mut plan, &mut f, c, none);
                at(&mut plan, &mut f, key(Key::Enter));
                at(&mut plan, &mut f, vec![]);
            }
            Tool::Rect3 | Tool::Ellipse3 => {
                drag(&mut plan, &mut f, a, Point::new(b.x, a.y));
                for i in 1..=4 {
                    let t = i as f64 / 4.0;
                    at(&mut plan, &mut f, vec![Event::PointerMoved(s(Point::new(b.x, a.y + (b.y - a.y) * t)))]);
                }
                click(&mut plan, &mut f, Point::new(b.x, b.y), none);
            }
            Tool::Clone => {
                click(&mut plan, &mut f, c, Modifiers::ALT);
                drag(&mut plan, &mut f, a, b);
            }
            // Graph's links: from one node of the network to another it isn't linked to.
            Tool::GraphLink => {
                let centre = |text: &str| -> Option<Point> {
                    for l in &page.layers {
                        for n in &l.children {
                            if let Kind::Shape(ShapeData { geom: Geom::Diagram(d), xf, .. }) = &n.kind {
                                let laid = d.laid.as_ref()?;
                                let id = d.nodes.iter().find(|m| m.text == text)?.id;
                                return laid.node(id).map(|ln| xf.a() * ln.rect.center());
                            }
                        }
                    }
                    None
                };
                match (centre("Retícula"), centre("Imagen")) {
                    (Some(p), Some(q)) => drag(&mut plan, &mut f, p, q),
                    _ => drag(&mut plan, &mut f, a, b),
                }
            }
            // Stitch: a click on the grey square makes it embroidery.
            Tool::Stitch => click(&mut plan, &mut f, r1, none),
            // Tabla: from the first cell of the table's middle row to the last one.
            Tool::Cell => drag(&mut plan, &mut f, TABLE_AT + kurbo::Vec2::new(50.0, 45.0), TABLE_AT + kurbo::Vec2::new(250.0, 75.0)),
            _ => drag(&mut plan, &mut f, a, b),
        }
        plan
    }

    /// One frame of the tool test (called every frame while `PRESSCRAFT_TEST=alltools`).
    pub fn tool_test_step(&mut self, ctx: &egui::Context) {
        let Some(mut tt) = self.tooltest.take() else { return };
        ctx.request_repaint();
        let f = self.frame_no;
        if f < 30 {
            // Let the window settle first.
            self.tooltest = Some(tt);
            return;
        }
        if tt.f0 == 0 {
            tt.f0 = f;
        }
        let Some(&(persona, tool)) = tt.queue.get(tt.i) else {
            for l in &tt.lines {
                println!("{l}");
            }
            let total = tt.queue.len();
            println!("{} de {total} herramientas hacen su trabajo en el Lienzo", total - tt.failed.len());
            if !tt.failed.is_empty() {
                println!("No hicieron nada: {}", tt.failed.join(", "));
            }
            std::process::exit(if tt.failed.is_empty() { 0 } else { 1 });
        };
        let k = f - tt.f0;
        if k == 0 {
            self.test_reset(persona, tool);
            // Nothing is judged before this tool's gesture is planned (at k = 4).
            tt.end = u64::MAX;
            tt.before = None;
        } else if k == 4 {
            tt.before = Some(self.test_state());
            tt.plan = self.test_plan(tool);
            tt.end = 4 + tt.plan.last().map(|s| s.0).unwrap_or(0) + 4;
        } else if k > 4 && k < tt.end {
            if let Some((_, ev)) = tt.plan.iter().find(|s| s.0 + 4 == k) {
                self.pending_events.extend(ev.iter().cloned());
            }
            if std::env::var_os("PRESSCRAFT_DEBUG").is_some() {
                let hover = ctx.input(|i| i.pointer.hover_pos());
                let down = ctx.input(|i| i.pointer.primary_down());
                eprintln!("{} k={k} Lienzo={:?} puntero={hover:?} pulsado={down} arrastre={}", crate::tools::info(tool).name, self.canvas_rect, std::mem::discriminant(&self.drag) != std::mem::discriminant(&Drag::None));
            }
        } else if k >= tt.end {
            let after = self.test_state();
            let what = tt.before.as_ref().map(|b| b.changes(&after)).unwrap_or_default();
            let name = format!("{} · {}", mode_name(persona), crate::tools::info(tool).name);
            let want = expected(tool, persona == Persona::Pixel);
            // What a tool makes stays selected, ready for its fill, outline and effects.
            let made: Vec<u64> = tt.before.as_ref().map(|b| after.ids.iter().copied().filter(|id| !b.ids.contains(id)).collect()).unwrap_or_default();
            let tab = &self.docs[self.active];
            let made_objects: Vec<u64> = made.iter().copied().filter(|id| tab.doc.get(*id).is_some_and(|n| !n.is_group() || tab.doc.pages.iter().all(|p| p.layers.iter().all(|l| l.id != *id)))).collect();
            let unselected = persona != Persona::Pixel && !made_objects.is_empty() && !made_objects.iter().any(|id| after.sel.contains(id));
            if unselected {
                tt.lines.push(format!("✗ {name}: creó un objeto que no quedó seleccionado"));
                tt.failed.push(name);
            } else if what.contains(&want) {
                tt.lines.push(format!("✓ {name}: {}", what.join(", ")));
            } else if what.is_empty() {
                tt.lines.push(format!("✗ {name}: no hizo nada"));
                tt.failed.push(name);
            } else {
                tt.lines.push(format!("✗ {name}: cambió {} pero no {want}", what.join(", ")));
                tt.failed.push(name);
            }
            tt.i += 1;
            tt.f0 = f + 1;
        }
        self.tooltest = Some(tt);
    }
}
