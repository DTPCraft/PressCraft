//! `PRESSCRAFT_TEST=overflow`: does everything fit inside its palette or window? For each mode:
//! its sample, each of the sample's objects chosen in turn, each tool (with an object chosen),
//! each palette of its strip; then the windows (and the three sections of «Crear tabla»). Each
//! is shown for a few frames, and every card, palette or window whose content ran past its right
//! edge is listed (mode · what was open · which · by how many points). Then the program quits,
//! with exit code 1 when something didn't fit.
//!
//! Run it on a visible screen: `PRESSCRAFT_TEST=overflow PressCraft`.

use crate::app::{App, Persona};
use crate::menus::Action as A;
use crate::tools::Tool;
use eframe::egui;

#[derive(Clone)]
enum Step {
    Open,
    Select(usize),
    Tool(Tool),
    Palette(u8),
    Window(A),
    TableSection(u8),
}

pub struct OverflowTest {
    steps: Vec<(Persona, Step)>,
    i: usize,
    f0: u64,
}

/// Frames each step is shown (the first two let sizes settle and are not judged).
const FRAMES: u64 = 5;

impl OverflowTest {
    pub fn new() -> OverflowTest {
        let mut steps = vec![];
        for p in Persona::ALL {
            steps.push((p, Step::Open));
            for k in 0..10 {
                steps.push((p, Step::Select(k)));
            }
            for t in crate::tools::tools_for(p) {
                steps.push((p, Step::Tool(t)));
            }
            for id in crate::sidebar::palettes(p) {
                steps.push((p, Step::Palette(id)));
            }
        }
        // The windows, in Form (its sample has pages, frames and text).
        steps.push((Persona::Layout, Step::Open));
        steps.push((Persona::Layout, Step::Select(0)));
        // The text windows too: notes' options, contents, baseline grid, fonts, and both styles'
        // options.
        for a in [A::Settings, A::Shortcuts, A::About, A::DocSetup, A::Export, A::StepRepeat, A::FindReplace, A::InsertPages, A::GoToPage, A::MarginsColumns, A::CreateGuides, A::Numbering, A::TextFrameOptions, A::TransformDialog, A::CreateTable, A::TextMore(3), A::TextMore(4), A::TextMore(6), A::TextMore(8), A::TextMore(13), A::TextMore(14), A::TextMore(15)] {
            steps.push((Persona::Layout, Step::Window(a)));
        }
        steps.push((Persona::Layout, Step::TableSection(1)));
        steps.push((Persona::Layout, Step::TableSection(2)));
        steps.push((Persona::Pixel, Step::Open));
        for a in [A::ImageSize, A::CanvasSize] {
            steps.push((Persona::Pixel, Step::Window(a)));
        }
        OverflowTest { steps, i: 0, f0: 0 }
    }
}

fn set_at(s: &str) {
    if let Ok(mut at) = crate::theme::OVERFLOW_AT.lock() {
        *at = s.to_string();
    }
}

impl App {
    /// The objects of the current page a step can choose (top level, then a group's first
    /// children), in order.
    fn overflow_objects(&self) -> Vec<(u64, String)> {
        let Some(tab) = self.tab() else { return vec![] };
        let Some(pg) = tab.pages().get(tab.page) else { return vec![] };
        let mut out = vec![];
        for l in &pg.layers {
            for n in &l.children {
                out.push((n.id, n.name.clone()));
            }
        }
        out
    }

    /// One frame of the overflow check (every frame while `PRESSCRAFT_TEST=overflow`).
    pub fn overflow_test_step(&mut self, ctx: &egui::Context) {
        let Some(mut ot) = self.overflowtest.take() else { return };
        ctx.request_repaint();
        let f = self.frame_no;
        if f < 30 {
            self.overflowtest = Some(ot);
            return;
        }
        if ot.f0 == 0 {
            ot.f0 = f;
        }
        let Some((persona, step)) = ot.steps.get(ot.i).cloned() else {
            set_at("");
            let list = crate::theme::OVERFLOWS.lock().map(|v| v.clone()).unwrap_or_default();
            for (at, what, over) in &list {
                println!("✗ {at} · {what}: {over:.0} pt más ancho que su sitio");
            }
            println!("{} pasos; {} cosas no caben", ot.steps.len(), list.len());
            std::process::exit(if list.is_empty() { 0 } else { 1 });
        };
        let k = f - ot.f0;
        if k == 0 {
            set_at("");
            // What the last step left open goes away first.
            if !matches!(step, Step::TableSection(_)) {
                self.dialog = None;
            }
            self.spring = None;
            let what = match step {
                Step::Open => {
                    self.docs.clear();
                    self.set_persona(persona);
                    self.open_sample(persona);
                    self.set_persona(persona);
                    self.set_tool(Tool::Move);
                    "muestra".to_string()
                }
                Step::Select(n) => {
                    let objects = self.overflow_objects();
                    match objects.get(n) {
                        Some((id, name)) => {
                            let id = *id;
                            self.set_tool(Tool::Move);
                            if let Some(t) = self.tab_mut() {
                                t.sel = vec![id];
                            }
                            format!("selección «{name}»")
                        }
                        None => {
                            // Nothing more to choose: the next step at once.
                            ot.i += 1;
                            ot.f0 = f + 1;
                            self.overflowtest = Some(ot);
                            return;
                        }
                    }
                }
                Step::Tool(t) => {
                    // With the first object chosen (a tool's options often show what it has).
                    if let Some((id, _)) = self.overflow_objects().first().cloned() {
                        if let Some(tab) = self.tab_mut() {
                            tab.sel = vec![id];
                        }
                    }
                    self.set_tool(t);
                    format!("herramienta {}", crate::tools::info(t).name)
                }
                Step::Palette(id) => {
                    self.set_tool(Tool::Move);
                    self.open_palette(id);
                    format!("paleta {}", crate::studio::panel_name(id).0)
                }
                Step::Window(a) => {
                    if matches!(a, crate::menus::Action::CreateTable) {
                        self.dialog = Some(crate::dialogs::Dialog::CreateTable(crate::tablemode::TableDraft::default()));
                    } else {
                        self.action(a.clone(), ctx);
                    }
                    format!("ventana {}", self.dialog.as_ref().map(|d| d.title()).unwrap_or_default())
                }
                Step::TableSection(s) => {
                    if let Some(crate::dialogs::Dialog::CreateTable(d)) = &mut self.dialog {
                        d.section = s;
                    }
                    format!("ventana Crear tabla · sección {}", ["General", "Opciones", "Estilos"][s as usize % 3])
                }
            };
            self.overflow_label = format!("{} · {what}", persona.name());
        } else if k == 2 {
            set_at(&self.overflow_label);
        } else if k >= FRAMES {
            set_at("");
            ot.i += 1;
            ot.f0 = f + 1;
        }
        self.overflowtest = Some(ot);
    }
}

// ---------------------------------------------------------------------------------------------
// Pictures for the checks

impl App {
    /// PRESSCRAFT_TEST=cornerlines: Draw's page with a rectangle of each corner kind, and two
    /// outlines of three lines (a closed one, chosen, with its width handle; an open one).
    /// PRESSCRAFT_TEST=fxwarp: extrusions (behind, in front, a narrowing base, from a thick
    /// stroke) and every warp on a rectangle with stripes.
    pub(crate) fn test_fx_warp(&mut self) {
        use crate::model::*;
        self.set_persona(Persona::Vector);
        let doc = crate::sample::new_document(&crate::sample::NewDoc {
            title: "Extrusión y deformaciones".into(),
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
        let fills = [0xFF9500u32, 0x34C759, 0x007AFF, 0xFF2D55];
        for i in 0..4 {
            let id = tab.doc.new_id();
            let mut n = Node::new(id, "Extruido", Kind::Shape(ShapeData { geom: Geom::Rect { w: 90.0, h: 70.0, r: 12.0, rc: None, ck: None }, fill: Paint::Solid(Rgba::hex(fills[i])), stroke: if i == 3 { StrokeStyle::solid(Rgba::hex(0x1D1D1F), 10.0) } else { StrokeStyle::default() }, xf: Xf::translate(40.0 + i as f64 * 200.0, 50.0), frame: false }));
            n.vfx.extrude = Some(Extrude { depth: 40.0, angle: 35.0, front: i == 1, base: if i == 2 { 45.0 } else { 100.0 }, ..Default::default() });
            tab.insert(0, n);
        }
        for (i, k) in WarpKind::ALL.iter().enumerate() {
            let id = tab.doc.new_id();
            let mut n = Node::new(id, k.name(), Kind::Shape(ShapeData { geom: Geom::Rect { w: 90.0, h: 50.0, r: 0.0, rc: None, ck: None }, fill: Paint::Pattern(PatternFill::new(PatternKind::Stripes, Rgba::hex(0x5A22B8), Rgba::hex(0xE5DBFF))), stroke: StrokeStyle::solid(Rgba::hex(0x1D1D1F), 1.0), xf: Xf::translate(30.0 + (i % 5) as f64 * 160.0, 230.0 + (i / 5) as f64 * 110.0), frame: false }));
            n.vfx.warp = Some(Warp { kind: *k, bend: 0.6, hdist: 0.0, vdist: 0.0 });
            tab.insert(0, n);
        }
        tab.need_fit = true;
        self.docs.push(tab);
        self.active = self.docs.len() - 1;
        self.set_tool(Tool::Move);
    }

    /// PRESSCRAFT_TEST=linepatterns: every corner kind on a small rectangle, every line pattern
    /// on a wavy path, and dots spaced twice as far.
    pub(crate) fn test_line_patterns(&mut self) {
        use crate::model::*;
        self.set_persona(Persona::Vector);
        let doc = crate::sample::new_document(&crate::sample::NewDoc {
            title: "Dibujos de línea".into(),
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
        for (i, k) in CornerKind::ALL.iter().enumerate() {
            let (x, y) = (30.0 + (i % 7) as f64 * 115.0, 30.0 + (i / 7) as f64 * 95.0);
            let id = tab.doc.new_id();
            let geom = Geom::Rect { w: 95.0, h: 70.0, r: 20.0, rc: None, ck: Some([*k; 4]) };
            tab.insert(0, Node::new(id, k.name(), Kind::Shape(ShapeData { geom, fill: Paint::Solid(Rgba::hex(0xB595FF)), stroke: StrokeStyle::solid(Rgba::hex(0x5A22B8), 1.5), xf: Xf::translate(x, y), frame: false })));
        }
        let mut pats: Vec<StrokeStyle> = LinePattern::ALL.iter().skip(1).map(|p| {
            let mut st = StrokeStyle::solid(Rgba::hex(0x1D1D1F), 1.6);
            st.pattern = *p;
            st
        }).collect();
        let mut dots = StrokeStyle::solid(Rgba::hex(0xFF3B30), 2.5);
        dots.dash = vec![0.01, 2.0];
        dots.cap = Cap::Round;
        dots.spacing = 2.0;
        pats.push(dots);
        for (i, st) in pats.into_iter().enumerate() {
            let (x, y) = (40.0 + (i % 2) as f64 * 400.0, 250.0 + (i / 2) as f64 * 75.0);
            let id = tab.doc.new_id();
            let path = VPath { subs: vec![SubPath { nodes: vec![PNode::corner(x, y + 20.0), PNode::corner(x + 120.0, y - 10.0), PNode::corner(x + 240.0, y + 30.0), PNode::corner(x + 360.0, y)], closed: false }] };
            tab.insert(0, Node::new(id, "Dibujo", Kind::Shape(ShapeData { geom: Geom::Path(path), fill: Paint::None, stroke: st, xf: Xf::default(), frame: false })));
        }
        tab.need_fit = true;
        self.docs.push(tab);
        self.active = self.docs.len() - 1;
        self.set_tool(Tool::Move);
    }

    pub(crate) fn test_corner_lines(&mut self) {
        use crate::model::*;
        self.set_persona(Persona::Vector);
        let doc = crate::sample::new_document(&crate::sample::NewDoc {
            title: "Esquinas y líneas".into(),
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
        let mut tab = crate::app::DocTab::new(doc, None);
        for (i, k) in CornerKind::ALL.iter().enumerate() {
            let (x, y) = (50.0 + (i % 3) as f64 * 170.0, 60.0 + (i / 3) as f64 * 140.0);
            let id = tab.doc.new_id();
            let geom = Geom::Rect { w: 140.0, h: 100.0, r: 22.0, rc: None, ck: Some([*k; 4]) };
            tab.insert(0, Node::new(id, k.name(), Kind::Shape(ShapeData { geom, fill: Paint::Solid(Rgba::hex(0xB595FF)), stroke: StrokeStyle::solid(Rgba::hex(0x5A22B8), 2.0), xf: Xf::translate(x, y), frame: false })));
        }
        let mut st = StrokeStyle::solid(Rgba::hex(0x1D1D1F), 5.0);
        st.line_gap = 3.0;
        st.lines = vec![StrokeLine { color: Rgba::hex(0xFF9500), width: 3.0, dash: vec![], gap: 3.0 }, StrokeLine { color: Rgba::hex(0x007AFF), width: 2.0, dash: vec![2.0, 1.5], gap: 0.0 }];
        let closed = tab.doc.new_id();
        tab.insert(0, Node::new(closed, "Tres líneas", Kind::Shape(ShapeData { geom: Geom::Rect { w: 230.0, h: 150.0, r: 26.0, rc: None, ck: None }, fill: Paint::Solid(Rgba::hex(0xF2F2F7)), stroke: st.clone(), xf: Xf::translate(60.0, 380.0), frame: false })));
        let open = tab.doc.new_id();
        let wave = VPath { subs: vec![SubPath { nodes: vec![PNode::corner(340.0, 460.0), PNode::corner(400.0, 390.0), PNode::corner(460.0, 500.0), PNode::corner(530.0, 420.0)], closed: false }] };
        tab.insert(0, Node::new(open, "Tres líneas abiertas", Kind::Shape(ShapeData { geom: Geom::Path(wave), fill: Paint::None, stroke: st, xf: Xf::default(), frame: false })));
        tab.sel = vec![closed];
        tab.need_fit = true;
        self.docs.push(tab);
        self.active = self.docs.len() - 1;
        self.set_tool(Tool::Move);
    }

    /// PRESSCRAFT_TEST=threads: Form's sample with the text frame whose story goes on in another
    /// one chosen: the line from one to the next shows.
    pub(crate) fn test_threads(&mut self) {
        self.set_persona(Persona::Layout);
        self.docs.push(crate::app::DocTab::new(crate::sample::sample_document(), None));
        self.active = self.docs.len() - 1;
        let tab = &mut self.docs[self.active];
        if let Some(first) = tab.doc.stories.iter().find(|s| s.frames.len() > 1).map(|s| s.frames[0]) {
            if let Some(page) = tab.page_of(first) {
                tab.page = page;
            }
            tab.sel = vec![first];
            tab.need_fit = true;
        }
        self.set_tool(Tool::Move);
    }
}
