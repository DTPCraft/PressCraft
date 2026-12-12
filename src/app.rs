//! The application: open documents (tabs), the three studios, current tool and colours, undo
//! history, the window layout (toolbar, context toolbar, tools, canvas, studio panels, status
//! bar) and the --screenshot picture.

use crate::model::*;
use crate::raster::Selection;
use crate::text::{FontDb, StoryLayout};
use crate::theme::Pal;
use crate::tools::{Drag, Tool};
use eframe::egui::{self, Color32, CornerRadius, Margin, Rect, Stroke, Vec2};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use crate::theme::Tip;

/// The studios (modes). They always appear in this order; modes added later go after them.
#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize, Hash)]
pub enum Persona {
    Vector,
    Layout,
    /// Called "Photo" in settings saved before the rename.
    #[serde(alias = "Photo")]
    Pixel,
    /// Pictures turned into curves (VectorAI 2, Vectorize 2). It works on any document; its new
    /// documents are Draw's.
    Trace,
    /// Diagrams that lay themselves out: mind maps, org charts, flows, trees, radial maps and
    /// networks (OmniGraffle, Lucidchart, MindNode, XMind). They are objects of any document; its
    /// new documents are Draw's.
    Graph,
    /// Charts from a table of numbers: columns, bars, lines, areas, pie and donut, scatter,
    /// bubbles, radar, mixed, waterfall, funnel, histogram, box, stock and treemap (Numbers,
    /// Keynote, Excel, LibreOffice). They are objects of any document; its new documents are
    /// Draw's.
    Chart,
    /// Board: tables (InDesign's, Pages' and Numbers'), made from a dialog, with rows and columns
    /// inserted, deleted, merged, split and sized; each cell holds text, a formula, a picture or a
    /// graphic. Its new documents are Form's.
    Table,
    /// Packaging dielines (templatemaker.nl, Pacdora): boxes, envelopes, bags and solids from
    /// their measurements, folded in 3D. Its new documents are Form's.
    Pack,
    /// Embroidery (Stitch Console, Ink/Stitch, Hatch): any object stitched, simulated and written
    /// for machines. Its new documents are Draw's.
    Stitch,
    /// Codes: barcodes and 2D codes (QR, Data Matrix, PDF417, Aztec...) as editable vector
    /// objects, previewed before they're made (TEC-IT, Labeljoy, QR Wizard). Draw's documents.
    Code,
    /// Formulas and equations, written LaTeX's way with buttons, as editable vector objects any
    /// mode can use. Draw's documents.
    Math,
    /// An assistant (Claude, or any model) working on the document.
    Ai,
    /// Fonts: a Lienzo per glyph, drawn with the drawing tools, exported as TTF, OTF or WOFF.
    Font,
    /// Zooming presentations: views of a large Lienzo the camera flies between.
    Deck,
}

impl Persona {
    /// In the order the person set (2026-12-09): the three on from the start (Draw, Form, Pixel),
    /// then AI, Board, Chart, Code, Deck, Graph, Font, Math, Pack, Stitch and Trace.
    pub const ALL: [Persona; 14] = [Persona::Vector, Persona::Layout, Persona::Pixel, Persona::Ai, Persona::Table, Persona::Chart, Persona::Code, Persona::Deck, Persona::Graph, Persona::Font, Persona::Math, Persona::Pack, Persona::Stitch, Persona::Trace];
    /// The modes that are kinds of document (the start window's).
    pub const DOCS: [Persona; 3] = [Persona::Vector, Persona::Layout, Persona::Pixel];
    pub fn name(self) -> &'static str {
        match self {
            Persona::Vector => "Draw",
            Persona::Layout => "Form",
            Persona::Pixel => "Pixel",
            Persona::Trace => "Trace",
            Persona::Graph => "Graph",
            Persona::Chart => "Chart",
            Persona::Table => "Board",
            Persona::Pack => "Pack",
            Persona::Stitch => "Stitch",
            Persona::Code => "Code",
            Persona::Math => "Math",
            Persona::Ai => "AI",
            Persona::Font => "Font",
            Persona::Deck => "Deck",
        }
    }
    /// The studio's own icon (no tool uses it), also on the tabs of its documents.
    pub fn icon(self) -> &'static str {
        match self {
            Persona::Vector => "studio-vector",
            Persona::Layout => "studio-layout",
            Persona::Pixel => "studio-pixel",
            Persona::Trace => "mode-trace",
            Persona::Graph => "mode-graph",
            Persona::Chart => "mode-chart",
            Persona::Table => "mode-table",
            Persona::Pack => "mode-pack",
            Persona::Stitch => "mode-stitch",
            Persona::Code => "mode-code",
            Persona::Math => "mode-math",
            Persona::Ai => "mode-ai",
            Persona::Font => "mode-font",
            Persona::Deck => "mode-deck",
        }
    }
    pub fn idx(self) -> usize {
        match self {
            Persona::Vector => 0,
            Persona::Layout => 1,
            Persona::Pixel => 2,
            Persona::Trace => 3,
            Persona::Graph => 4,
            Persona::Chart => 5,
            Persona::Table => 6,
            Persona::Pack => 7,
            Persona::Stitch => 8,
            Persona::Code => 9,
            Persona::Math => 10,
            Persona::Ai => 11,
            Persona::Font => 12,
            Persona::Deck => 13,
        }
    }
    pub fn description(self) -> &'static str {
        match self {
            Persona::Vector => "Ilustración, logotipos e iconos: pluma, formas, operaciones booleanas y degradados.",
            Persona::Layout => "Publicaciones de varios Lienzos: marcos de texto enlazados, Lienzos maestros, estilos y columnas.",
            Persona::Pixel => "Fotografía y pintura: capas de píxeles, pinceles, selecciones, ajustes y filtros.",
            Persona::Trace => "Vectorizado de imágenes: fotos, dibujos y logotipos convertidos en curvas editables, con vista previa al momento.",
            Persona::Graph => "Diagramas que se ordenan solos: mapas mentales, organigramas, flujos, árboles y redes, reorganizables y también desde un esquema de texto.",
            Persona::Chart => "Gráficos de datos desde una tabla: columnas, barras, líneas, áreas, sectores, dispersión y más, con ejes, leyendas, etiquetas, tendencias y barras de error.",
            Persona::Table => "Tablas con nombre, filas, columnas, cabecera y estilo: combina y divide celdas; cada celda guarda texto, fórmulas, imágenes o gráficos.",
            Persona::Pack => "Embalajes a medida: cajas, bandejas, sobres, bolsas y poliedros con corte, hendido, pegado y sangrado, la caja plegada en 3D y el troquel en PDF, DXF o SVG.",
            Persona::Stitch => "Bordados con cualquier objeto del Lienzo: relleno, satén y corrido con densidad y ángulo, vista de hilo, simulación puntada a puntada y archivos DST, PES, PEC, JEF y EXP.",
            Persona::Code => "Códigos de barras y bidimensionales (QR, Data Matrix, PDF417, Aztec, EAN, UPC, Code 128 y más) como objetos vectoriales editables, con vista previa.",
            Persona::Math => "Fórmulas y ecuaciones editables (fracciones, raíces, sumatorios, integrales, matrices, letras griegas…) para cualquier modo, con vista previa al momento.",
            Persona::Ai => "Un asistente de inteligencia artificial junto al documento: ve el Lienzo y lo cambia por ti (formas, textos, colores, códigos y fórmulas); cada cambio se puede deshacer.",
            Persona::Font => "Fuentes tipográficas: un Lienzo por glifo dibujado con la pluma y las formas, sus métricas, interletrado y vista previa; importa fuentes y expórtalas en TTF, OTF o WOFF.",
            Persona::Deck => "Presentaciones con zoom: el contenido en un Lienzo grande y vistas que la cámara recorre acercándose, girando y desplazándose; se proyectan desde aquí o se exportan a una página web.",
        }
    }
    pub fn for_kind(k: DocKind) -> Persona {
        match k {
            DocKind::Vector => Persona::Vector,
            DocKind::Layout => Persona::Layout,
            DocKind::Pixel => Persona::Pixel,
        }
    }
    pub fn doc_kind(self) -> DocKind {
        match self {
            Persona::Vector | Persona::Trace | Persona::Graph | Persona::Chart | Persona::Stitch | Persona::Code | Persona::Math | Persona::Ai | Persona::Font | Persona::Deck => DocKind::Vector,
            Persona::Layout | Persona::Table | Persona::Pack => DocKind::Layout,
            Persona::Pixel => DocKind::Pixel,
        }
    }
}


/// How the canvas shows the document (Affinity's view modes): vectors drawn at screen resolution,
/// the document's own pixels (or twice as many, for Retina screens), or outlines only.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ViewMode {
    Vector,
    Pixel,
    Retina,
    Outline,
}

impl ViewMode {
}

/// The flyout of a tools-column button: which studio's button, and where it is.
#[derive(Clone, Copy, Debug)]
pub struct Flyout {
    pub persona: Persona,
    pub group: usize,
    pub anchor: Rect,
    /// Opens to the left of its button (the Tools sidebar is on the right).
    pub left: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TextEdit {
    pub node: u64,
    pub story: u64,
    pub caret: (usize, usize),
    pub anchor: (usize, usize),
}

impl TextEdit {
    pub fn range(&self) -> ((usize, usize), (usize, usize)) {
        if self.caret <= self.anchor {
            (self.caret, self.anchor)
        } else {
            (self.anchor, self.caret)
        }
    }
    pub fn has_sel(&self) -> bool {
        self.caret != self.anchor
    }
}

/// The Lienzo's picture of the view and what it was drawn with (canvas.rs). A scroll draws only
/// the strips it uncovers; a zoom gesture shows the picture scaled until it rests; anything else
/// draws the view whole.
#[derive(Default)]
pub struct CanvasCache {
    pub tex: Option<egui::TextureHandle>,
    /// Set to None to have the view drawn whole again.
    pub key: Option<(u64, [u64; 6])>,
    /// The picture (device pixels).
    pub pm: Option<tiny_skia::Pixmap>,
    /// What it was drawn with besides the scroll and the zoom: the document's revision, the
    /// view's size, the screen's scale and the view options.
    pub rest: Option<(u64, [u64; 4])>,
    /// The scroll it was drawn at, in whole device pixels, and the zoom.
    pub dev_pan: (i64, i64),
    pub zoom: f64,
    /// Strips were drawn apart while scrolling: drawn whole once the view rests (an effect that
    /// spreads, a blur or a shadow, can't show a seam).
    pub patched: bool,
    /// When it last scrolled, when the zoom last changed (and to what), and when the view was
    /// last drawn whole (seconds).
    pub last_scroll: f64,
    pub zoom_changed: f64,
    pub seen_zoom: f64,
    pub drawn_at: f64,
}

pub struct DocTab {
    pub doc: Document,
    pub path: Option<PathBuf>,
    pub dirty: bool,
    pub undo: Vec<(String, Document)>,
    pub redo: Vec<(String, Document)>,
    pub rev: u64,
    pub layouts: HashMap<u64, StoryLayout>,
    pub layout_rev: u64,
    /// The revision the diagrams, charts and packages were last checked at.
    pub objects_rev: u64,
    pub zoom: f64,
    pub pan: Vec2,
    pub need_fit: bool,
    pub sel: Vec<u64>,
    pub page: usize,
    pub masters_view: bool,
    pub layer: Option<u64>,
    pub text: Option<TextEdit>,
    pub psel: Option<Selection>,
    pub pen: Option<u64>,
    pub typing_snap: bool,
    pub canvas: CanvasCache,
    pub thumbs: HashMap<(bool, usize), (u64, egui::TextureHandle)>,
    pub saved_rev: u64,
    pub view_rect: Rect,
    /// After fitting the page (or spread) to the view: whether it was the spread, and the zoom
    /// and scroll it left. While they are unchanged, the page is fitted again when the view
    /// changes size (full screen, a panel shown or hidden).
    pub fit_state: Option<(bool, f64, Vec2)>,
    /// The view's rectangle in the last frame, to notice when it changes.
    pub last_view: Rect,
    /// The selection's centre point (Affinity's transform origin, CorelDRAW's centre of
    /// rotation): what rotating, flipping and scaling from the centre turn about. Kept as a place
    /// within the selection's box (0..1 across and down, or beyond it), so it moves and grows
    /// with it; for another selection it's the box's middle again.
    pub pivot: Option<(Vec<u64>, kurbo::Point)>,
    /// The reference point chosen in Transformar (0..1 across and down the selection's box):
    /// where the centre point sits unless it was moved by hand.
    pub ref_uv: kurbo::Point,
    /// An HDR document's view exposure in stops (colours brighter than white come in below 0).
    pub exposure: f32,
}

impl DocTab {
    pub fn new(doc: Document, path: Option<PathBuf>) -> DocTab {
        DocTab {
            doc,
            path,
            dirty: false,
            undo: vec![],
            redo: vec![],
            rev: 1,
            layouts: HashMap::new(),
            layout_rev: 0,
            objects_rev: u64::MAX,
            zoom: 1.0,
            pan: Vec2::ZERO,
            need_fit: true,
            sel: vec![],
            page: 0,
            masters_view: false,
            layer: None,
            text: None,
            psel: None,
            pen: None,
            typing_snap: false,
            canvas: CanvasCache::default(),
            thumbs: HashMap::new(),
            saved_rev: 1,
            view_rect: Rect::NOTHING,
            fit_state: None,
            last_view: Rect::NOTHING,
            pivot: None,
            ref_uv: kurbo::Point::new(0.5, 0.5),
            exposure: 0.0,
        }
    }
    /// The selection's centre point on its page (the box's middle unless it was moved). It sits
    /// in the selection's own box, so it turns and slants with the object.
    pub fn pivot_point(&self) -> Option<kurbo::Point> {
        let (f, b) = self.sel_box()?;
        Some(self.pivot_in_box(f, b))
    }
    /// The centre point for the selection when its box was `b` in the units `f` puts on the page
    /// (while it's being changed).
    pub fn pivot_in_box(&self, f: kurbo::Affine, b: kurbo::Rect) -> kurbo::Point {
        let uv = match &self.pivot {
            Some((ids, uv)) if *ids == self.sel => *uv,
            _ => self.ref_uv,
        };
        f * kurbo::Point::new(b.x0 + uv.x * b.width(), b.y0 + uv.y * b.height())
    }
    /// Puts the selection's centre point at `p` (on its page).
    pub fn set_pivot(&mut self, p: kurbo::Point) {
        let Some((f, b)) = self.sel_box() else { return };
        let q = f.inverse() * p;
        let rel = |v: f64, a: f64, w: f64| if w.abs() > 1e-9 { (v - a) / w } else { 0.5 };
        self.pivot = Some((self.sel.clone(), kurbo::Point::new(rel(q.x, b.x0, b.width()), rel(q.y, b.y0, b.height()))));
    }
    /// The selection's box: one object's own box (it turns, slants and scales with it: the
    /// limits it was made with), or for several the box round them all on the page. Returns the
    /// box in its own units and the transform that puts those units on the page.
    pub fn sel_box(&self) -> Option<(kurbo::Affine, kurbo::Rect)> {
        let sel = self.selected();
        if sel.len() == 1 {
            if let Some((f, b)) = sel[0].own_box() {
                if f.determinant().abs() > 1e-12 {
                    return Some((f, b));
                }
            }
        }
        let r = sel.iter().filter_map(|n| n.box_page_bounds()).reduce(|a, b| a.union(b))?;
        Some((kurbo::Affine::IDENTITY, r))
    }
    /// Remembers the document before a change (one undo step) and marks it changed.
    pub fn snapshot(&mut self, label: &str) {
        self.undo.push((label.to_string(), self.doc.clone()));
        if self.undo.len() > 100 {
            self.undo.remove(0);
        }
        self.redo.clear();
        self.dirty = true;
        self.touch();
    }
    pub fn touch(&mut self) {
        self.rev += 1;
        // Pages follow their masters' setup after any change.
        self.doc.sync_masters();
    }
    pub fn undo(&mut self) -> bool {
        if let Some((label, d)) = self.undo.pop() {
            let cur = std::mem::replace(&mut self.doc, d);
            self.redo.push((label, cur));
            self.after_history();
            true
        } else {
            false
        }
    }
    pub fn redo(&mut self) -> bool {
        if let Some((label, d)) = self.redo.pop() {
            let cur = std::mem::replace(&mut self.doc, d);
            self.undo.push((label, cur));
            self.after_history();
            true
        } else {
            false
        }
    }
    /// Jumps to history step `i` (0 = the oldest kept).
    pub fn goto_history(&mut self, i: usize) {
        while self.undo.len() > i {
            if !self.undo() {
                break;
            }
        }
        while self.undo.len() < i {
            if !self.redo() {
                break;
            }
        }
    }
    fn after_history(&mut self) {
        self.sel.retain(|id| self.doc.find(*id).is_some());
        self.text = None;
        self.pen = None;
        self.dirty = true;
        self.page = self.page.min(self.pages().len().saturating_sub(1));
        self.touch();
    }
    pub fn pages(&self) -> &Vec<Page> {
        if self.masters_view {
            &self.doc.masters
        } else {
            &self.doc.pages
        }
    }
    pub fn pages_mut(&mut self) -> &mut Vec<Page> {
        if self.masters_view {
            &mut self.doc.masters
        } else {
            &mut self.doc.pages
        }
    }
    pub fn origins(&self) -> Vec<kurbo::Point> {
        if self.masters_view {
            let mut y = 0.0;
            self.doc
                .masters
                .iter()
                .map(|p| {
                    let o = kurbo::Point::new(0.0, y);
                    y += p.h + 48.0;
                    o
                })
                .collect()
        } else {
            self.doc.page_origins()
        }
    }
    /// Recomposes the text whenever the document changed.
    pub fn relayout(&mut self, fonts: &FontDb) {
        // Diagrams, charts and packages build their pieces again when they change — looked at
        // only when the document changed, so a Lienzo that just redraws works nothing out.
        if self.objects_rev != self.rev {
            self.objects_rev = self.rev;
            crate::graph::relayout_doc(&mut self.doc, fonts);
            crate::chart::rebuild_doc(&mut self.doc, fonts);
            crate::pack::rebuild_doc(&mut self.doc, fonts);
            crate::codes::rebuild_doc(&mut self.doc, fonts);
            crate::dims::rebuild_doc(&mut self.doc, fonts);
        }
        if self.layout_rev == self.rev {
            return;
        }
        // Parts of tables that go on in other frames, edited there: what they hold goes back to
        // their table first.
        crate::tablesplit::take_back_parts(&mut self.doc);
        // A table in a text frame never reaches past its column.
        if crate::tablesplit::fit_text_tables(&mut self.doc) {
            self.rev += 1;
        }
        self.layouts.clear();
        for s in &self.doc.stories {
            let l = crate::text::layout_story(&self.doc, fonts, s);
            self.layouts.insert(s.id, l);
        }
        // Form's automatic text frame: Lienzos are added for the text that doesn't fit, and the
        // empty ones it added at its end go; then the text is laid out again.
        let mut rounds = 0;
        while rounds < 8 && crate::autoframe::reflow(&mut self.doc, &self.layouts) {
            rounds += 1;
            self.rev += 1;
            self.layouts.clear();
            for s in &self.doc.stories {
                let l = crate::text::layout_story(&self.doc, fonts, s);
                self.layouts.insert(s.id, l);
            }
        }
        // Objects anchored in text (tables) go where the text puts them, frame by frame; a table
        // that goes on in other frames shows its first rows and has a part in each of them.
        let mut anchored: Vec<(u64, u64, kurbo::Point)> = vec![];
        let mut pieces: Vec<(u64, u64, kurbo::Point, usize, usize)> = vec![];
        let mut stories: Vec<&crate::text::StoryLayout> = self.layouts.values().collect();
        stories.sort_by_key(|l| l.frames.first().map(|f| f.node).unwrap_or(0));
        for l in stories {
            for f in &l.frames {
                for (aid, p, start, end) in &f.anchors {
                    if *start == 0 {
                        anchored.push((f.node, *aid, *p));
                    }
                    pieces.push((f.node, *aid, *p, *start, *end));
                }
            }
        }
        crate::tablesplit::sync_parts(&mut self.doc, &pieces);
        for (frame, aid, p) in anchored {
            let fxf = match self.doc.get(frame).map(|n| &n.kind) {
                Some(Kind::Text(t)) => t.xf.a(),
                _ => continue,
            };
            let at = fxf * p;
            // On the frame's page (it may have flowed to another one).
            let (fp, np) = (self.doc.find(frame).map(|x| (x.page, x.master)), self.doc.find(aid).map(|x| (x.page, x.master)));
            if let (Some(fp), Some(np)) = (fp, np) {
                if fp != np {
                    let moved = crate::ops::remove_nodes(&mut self.doc, &[aid]);
                    if let Some(pg) = self.doc.page_list_mut(fp.1).get_mut(fp.0) {
                        if let Some(l) = pg.layers.first_mut() {
                            l.children.extend(moved);
                        }
                    }
                }
            }
            if let Some(n) = self.doc.get_mut(aid) {
                if let Some(b) = n.page_bounds() {
                    let d = at - b.origin();
                    if d.hypot() > 0.01 {
                        n.transform_by(kurbo::Affine::translate(d));
                    }
                }
            }
        }
        // Artistic text takes the size of what it holds.
        let mut sizes = vec![];
        for (sid, l) in &self.layouts {
            for f in &l.frames {
                sizes.push((*sid, f.node, f.natural));
            }
        }
        for (_, node, (w, h)) in sizes {
            if let Some(n) = self.doc.get_mut(node) {
                if let Kind::Text(t) = &mut n.kind {
                    if t.kind == TextKind::Artistic {
                        t.w = w.max(4.0);
                        t.h = h.max(4.0);
                    } else if t.opts.autosize {
                        // A frame that grows with its text (InDesign's Auto-Size): as tall as it,
                        // its bottom inset under it.
                        let bottom = t.opts.insets.map(|i| i[2]).unwrap_or(t.inset);
                        t.h = (h + bottom).max(12.0);
                    }
                }
            }
        }
        // Text on a path: its box holds the path and its letters, with its own corner at the
        // box's (the path moves inside it, so nothing moves on the page).
        let boxes: Vec<(u64, u64, kurbo::Rect)> = self.layouts.iter().flat_map(|(sid, l)| l.frames.iter().filter_map(move |f| f.warp.as_ref().map(|w| (*sid, f.node, w.bounds)))).collect();
        let mut again: Vec<u64> = vec![];
        for (sid, node, b) in boxes {
            let Some(Kind::Text(t)) = self.doc.get_mut(node).map(|n| &mut n.kind) else { continue };
            let Some(tp) = t.opts.path.as_mut() else { continue };
            if b.x0.abs() > 0.01 || b.y0.abs() > 0.01 {
                for s in &mut tp.path.subs {
                    for p in &mut s.nodes {
                        for c in [&mut p.p, &mut p.cin, &mut p.cout] {
                            c[0] -= b.x0;
                            c[1] -= b.y0;
                        }
                    }
                }
                t.xf.set(t.xf.a() * kurbo::Affine::translate((b.x0, b.y0)));
                if !again.contains(&sid) {
                    again.push(sid);
                }
            }
            t.w = b.width().max(4.0);
            t.h = b.height().max(4.0);
        }
        for sid in again {
            if let Some(s) = self.doc.story(sid) {
                let l = crate::text::layout_story(&self.doc, fonts, s);
                self.layouts.insert(sid, l);
            }
        }
        // Blends make their steps again from their ends as they are now (texts laid out).
        crate::blends::rebuild_doc(&mut self.doc, &self.layouts);
        self.layout_rev = self.rev;
    }
    pub fn title(&self) -> String {
        let name = self.path.as_ref().and_then(|p| p.file_stem()).map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| self.doc.title.clone());
        name
    }
    /// The nodes selected, in document order.
    pub fn selected(&self) -> Vec<&Node> {
        self.sel.iter().filter_map(|id| self.doc.get(*id)).collect()
    }
    pub fn first_selected(&self) -> Option<&Node> {
        self.sel.first().and_then(|id| self.doc.get(*id))
    }
    /// The selection's box on the page, axis-aligned (out to the outlines, effects left out).
    pub fn sel_bounds(&self) -> Option<kurbo::Rect> {
        self.selected().iter().filter_map(|n| n.box_page_bounds()).reduce(|a, b| a.union(b))
    }
    /// The page the selection is on.
    pub fn sel_page(&self) -> Option<usize> {
        let id = self.sel.first()?;
        let p = self.doc.find(*id)?;
        (p.master == self.masters_view).then_some(p.page)
    }
    pub fn page_of(&self, id: u64) -> Option<usize> {
        let p = self.doc.find(id)?;
        (p.master == self.masters_view).then_some(p.page)
    }
    /// The active pixel layer (the selected one), if any.
    /// The rulers' zero on page `page` (points from its corner): positions are measured from it.
    pub fn zero_of(&self, page: usize) -> kurbo::Point {
        self.pages().get(page).map(|p| p.zero()).unwrap_or(kurbo::Point::ZERO)
    }
    pub fn active_pixel(&self) -> Option<u64> {
        let n = self.first_selected()?;
        matches!(n.kind, Kind::Pixel(_)).then_some(n.id)
    }
    /// Where new objects go on page `page`: the chosen layer, else the first top-level layer.
    pub fn target_layer(&mut self, page: usize) -> u64 {
        let master = self.masters_view;
        if let Some(l) = self.layer {
            if let Some(p) = self.doc.find(l) {
                if p.page == page && p.master == master && p.idx.len() == 1 {
                    return l;
                }
            }
        }
        // A selected object's top-level layer.
        if let Some(id) = self.sel.first() {
            if let Some(p) = self.doc.find(*id) {
                if p.page == page && p.master == master {
                    let top = self.doc.page_list(master)[page].layers[p.idx[0]].id;
                    if self.doc.page_list(master)[page].layers[p.idx[0]].is_group() {
                        return top;
                    }
                }
            }
        }
        let has = self.doc.page_list(master).get(page).map(|p| p.layers.iter().any(|l| l.is_group())).unwrap_or(false);
        if !has {
            let id = self.doc.new_id();
            let pl = &mut self.doc.page_list_mut(master)[page];
            pl.layers.push(Node::new(id, "Capa 1", Kind::Group));
            return id;
        }
        self.doc.page_list(master)[page].layers.iter().rev().find(|l| l.is_group()).map(|l| l.id).unwrap()
    }
    /// Adds a node to page `page` (above the selection when it shares the layer) and selects it.
    pub fn insert(&mut self, page: usize, node: Node) -> u64 {
        let id = node.id;
        let layer = self.target_layer(page);
        // Above the selected object if it is a direct child of the layer.
        let mut pos = None;
        if let (Some(sid), Some(lp)) = (self.sel.first().copied(), self.doc.find(layer)) {
            if let Some(sp) = self.doc.find(sid) {
                if sp.master == lp.master && sp.page == lp.page && sp.idx.len() == 2 && sp.idx[0] == lp.idx[0] {
                    pos = Some(sp.idx[1] + 1);
                }
            }
        }
        if let Some(l) = self.doc.get_mut(layer) {
            let at = pos.unwrap_or(l.children.len()).min(l.children.len());
            l.children.insert(at, node);
        }
        self.sel = vec![id];
        self.touch();
        id
    }
}

/// What PressCraft remembers between runs.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Settings {
    /// None: follow the system.
    pub dark: Option<bool>,
    /// Texto ▸ Revisión ▸ Revisión automática: words not in the dictionary underlined as typed.
    pub auto_spell: bool,
    pub recent: Vec<PathBuf>,
    pub rulers: bool,
    pub guides: bool,
    pub grid: bool,
    pub frame_edges: bool,
    /// Spaces, tabs, line and paragraph ends shown in text (InDesign's hidden characters).
    pub hidden_chars: bool,
    pub snap: bool,
    /// What snaps (the magnet's list).
    pub snap_to: crate::tools::SnapOpts,
    /// The person's own shape libraries (shapes kept from the canvas).
    pub shape_libs: Vec<crate::shapelib::UserLibrary>,
    /// The colour model the colour sliders show (None: the document's own: CMYK for print, RGB,
    /// grey).
    pub color_model: Option<crate::colorui::ColorModel>,
    pub grid_size: f64,
    pub left_open: bool,
    pub right_open: bool,
    pub persona: Persona,
    pub undo_levels: usize,
    /// The studios shown in the toolbar (the modes bar turns them on and off).
    pub modes: Vec<Persona>,
    /// Show the start window (new document, recent, samples) when PressCraft opens.
    pub show_start: bool,
    /// Palettes kept open in the Tools sidebar.
    pub dock: Vec<u8>,
    /// The options of the tool in use under the tool grid (Visualización ▸ Opciones de
    /// herramientas).
    pub tool_options: bool,
    /// The page, zoom and pointer overlay at the canvas's bottom left (Visualización ▸ Barra de
    /// información).
    pub info_bar: bool,
    /// The tools bar on the left.
    pub tools_bar: bool,
    /// Pop-up help over buttons and tools: on when PressCraft is first installed, until the
    /// person turns it off.
    pub tooltips: bool,
    /// The modes this copy of the settings has met: a mode added in a later version appears in
    /// the bar once (the ones the person hid stay hidden).
    #[serde(default = "Settings::first_modes")]
    pub known_modes: Vec<Persona>,
    /// The Trace mode's options, as last used.
    pub trace: crate::trace::TraceOpts,
    /// Transformar's reference point: 0..=8 across and down (top left … bottom right; 4 the
    /// centre), and whether each object turns, flips and scales from its own one.
    pub xf_ref: u8,
    pub xf_each: bool,
    /// Alignment: to the Lienzo (0), to the objects (1) or to the first chosen (2); the selection
    /// as one group or each object on its own.
    pub align_to: u8,
    pub align_group: bool,
    /// The Color section shows the harmonies (its wheel) instead of a colour system's sliders.
    pub color_harmony: bool,
    /// Math: the formulas finished lately, and the person's own keys (LaTeX).
    pub math_saved: Vec<String>,
    pub math_keys: Vec<String>,
}

impl Settings {
    /// The reference point as a place in a box (0..1 across and down).
    pub fn ref_uv(&self) -> kurbo::Point {
        let k = self.xf_ref.min(8);
        kurbo::Point::new((k % 3) as f64 / 2.0, (k / 3) as f64 / 2.0)
    }
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            auto_spell: false,
            math_saved: vec![],
            math_keys: vec![],
            dark: None,
            recent: vec![],
            rulers: true,
            guides: true,
            grid: false,
            frame_edges: true,
            hidden_chars: false,
            snap: true,
            snap_to: crate::tools::SnapOpts::default(),
            shape_libs: vec![],
            color_model: None,
            grid_size: 12.0,
            left_open: true,
            right_open: true,
            persona: Persona::Vector,
            undo_levels: 100,
            modes: Persona::DOCS.to_vec(),
            show_start: true,
            dock: vec![],
            tool_options: true,
            info_bar: true,
            tools_bar: true,
            tooltips: true,
            known_modes: Persona::ALL.to_vec(),
            trace: crate::trace::TraceOpts::default(),
            xf_ref: 4,
            xf_each: false,
            align_to: 1,
            align_group: false,
            color_harmony: false,
        }
    }
}

impl Settings {
    /// The modes settings saved before `known_modes` existed had met.
    fn first_modes() -> Vec<Persona> {
        Persona::DOCS.to_vec()
    }
    fn path() -> Option<PathBuf> {
        let base = if cfg!(target_os = "macos") {
            std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library/Application Support/PressCraft"))
        } else if cfg!(windows) {
            std::env::var_os("APPDATA").map(|h| PathBuf::from(h).join("PressCraft"))
        } else {
            std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config/presscraft"))
        };
        base.map(|b| b.join("settings.json"))
    }
    pub fn load() -> Settings {
        let mut s: Settings = Settings::path().and_then(|p| std::fs::read(p).ok()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        // PressCraft starts with the first three modes on (Draw, Form, Pixel); the person turns the
        // others on from the modes bar when they want them.
        s.known_modes = Persona::ALL.to_vec();
        s.modes = Persona::DOCS.to_vec();
        if !s.modes.contains(&s.persona) {
            s.persona = Persona::Vector;
        }
        s
    }
    pub fn save(&self) {
        // Checks (--screenshot, --selftest, PRESSCRAFT_TEST) never change the person's settings.
        if std::env::var_os("PRESSCRAFT_TEST").is_some() || std::env::args().any(|a| a == "--screenshot" || a == "--selftest") {
            return;
        }
        if let Some(p) = Settings::path() {
            if let Some(d) = p.parent() {
                let _ = std::fs::create_dir_all(d);
            }
            if let Ok(b) = serde_json::to_vec_pretty(self) {
                let _ = std::fs::write(p, b);
            }
        }
    }
    pub fn add_recent(&mut self, p: &std::path::Path) {
        self.recent.retain(|x| x != p);
        self.recent.insert(0, p.to_path_buf());
        self.recent.truncate(12);
        self.save();
    }
    /// The studios shown, always in the fixed order (at least one).
    pub fn visible_modes(&self) -> Vec<Persona> {
        let v: Vec<Persona> = Persona::ALL.iter().copied().filter(|p| self.modes.contains(p)).collect();
        if v.is_empty() {
            Persona::ALL.to_vec()
        } else {
            v
        }
    }
}

/// What a file window's answer is for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FileWhat {
    /// Open documents (from the start window: it closes once one opens).
    Open { from_start: bool },
    /// Place a picture or SVG on a page.
    Place { page: usize },
    /// The records for «Combinar datos» (CSV, TSV).
    MergeData,
    /// A file whose text styles come in (DOCX, ODT, RTF, a PressCraft document).
    TextStyles,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ColorTarget {
    Fill,
    Stroke,
}

pub struct App {
    pub pal: Pal,
    pub settings: Settings,
    pub docs: Vec<DocTab>,
    pub active: usize,
    pub persona: Persona,
    pub tools: [Tool; 14],
    /// The Trace mode: the picture being traced, its live preview and the Colours list.
    pub trace: crate::traceui::TraceState,
    /// Graph: the chosen node or line of a diagram, and the text typed into it.
    pub graph: crate::graphui::GraphState,
    pub chart: crate::chartui::ChartState,
    /// A file window open (Abrir, Colocar) and what its answer is for.
    pub file_ask: Option<(crate::fileio::FileAnswer, FileWhat)>,
    pub fill: Paint,
    pub stroke: StrokeStyle,
    pub color_target: ColorTarget,
    pub fg: Rgba,
    pub bg: Rgba,
    pub brush: crate::tools::BrushSettings,
    pub shape_opts: crate::tools::ShapeOpts,
    pub sel_opts: crate::tools::SelOpts,
    pub text_fmt: CharFmt,
    pub fonts: FontDb,
    pub font_rx: Option<std::sync::mpsc::Receiver<Vec<crate::text::FaceInfo>>>,
    /// New font lists from the font folders' watcher (a font turned on or off while open).
    pub font_watch: Option<std::sync::mpsc::Receiver<Vec<crate::text::FaceInfo>>>,
    pub tabs: HashMap<(Persona, u8), u8>,
    pub drag: Drag,
    pub stroke_buf: Option<crate::raster::StrokeBuf>,
    pub clone_src: Option<(u64, f32, f32)>,
    pub clipboard: Vec<Node>,
    pub clip_stories: Vec<Story>,
    pub dialog: Option<crate::dialogs::Dialog>,
    pub hint: String,
    pub notice: Option<(String, f64)>,
    pub screenshot: Option<PathBuf>,
    pub frame_no: u64,
    pub shot_started: Option<f64>,
    pub shot_requested: bool,
    pub shot_image: Arc<Mutex<Option<Arc<egui::ColorImage>>>>,
    pub hover_id: Option<u64>,
    /// Where the Lienzo's context menu was asked for (page, point).
    pub menu_at: Option<(usize, kurbo::Point)>,
    /// «Combinar datos»: the records and its card.
    pub merge: crate::datamerge::MergeState,
    pub canvas_rect: Rect,
    pub space_down: bool,
    pub pending_events: Vec<egui::Event>,
    /// Tab presses taken from the input before egui sees them (true with Shift).
    pub tab_keys: Vec<bool>,
    /// PRESSCRAFT_TEST=alltools: every tool tried on the canvas (src/tooltest.rs).
    pub tooltest: Option<crate::tooltest::ToolTest>,
    /// PRESSCRAFT_TEST=overflow: the check that everything fits in its palette or window, and
    /// what it is showing now.
    pub overflowtest: Option<crate::overflowtest::OverflowTest>,
    /// Pack's and Stitch's own state (the 3D view; the simulation, digitizing and files).
    pub pack: crate::packui::PackState,
    pub stitch: crate::stitchui::StitchState,
    pub overflow_label: String,
    pub last_filter: Option<crate::filters::Filter>,
    pub composite_cache: Option<(u64, usize, Arc<tiny_skia::Pixmap>)>,
    pub cursor_pt: Option<(usize, kurbo::Point)>,
    #[cfg(target_os = "macos")]
    pub native_menu: Option<crate::menus::NativeMenu>,
    pub quit_requested: bool,
    pub glyph_family: String,
    pub snap_lines: Vec<(bool, f64)>,
    /// The page the snap lines are on, and the node something snapped onto there.
    pub snap_at: Option<usize>,
    pub snap_node: Option<(usize, kurbo::Point)>,
    /// What it snapped to (named beside the point).
    pub snap_kind: Option<crate::snapping::SnapKind>,
    /// The keys held now (snapping is off for the moment while ⌘ is down).
    pub mods_now: egui::Modifiers,
    pub node_sel: Option<(u64, usize, usize)>,
    /// More nodes chosen with the node one (⇧ click, a box): they change and move together.
    pub node_more: Vec<(u64, usize, usize)>,
    /// A rectangle's corners chosen (⇧ click on their handles): only they change.
    pub corner_sel: Vec<(u64, usize)>,
    pub crop: Option<(usize, kurbo::Rect)>,
    /// Threading text: the story whose out-port was clicked.
    pub threading: Option<u64>,
    /// A guide being dragged out of a ruler: vertical?, position on the page.
    pub guide_drag: Option<(bool, f64)>,
    /// The guides' editor (its tab in the right bar), the guide in rotation mode and the guide
    /// whose menu is open (src/guides.rs).
    pub guide_ui: crate::guides::GuideUi,
    /// The rulers' zero point while it is dragged out of their corner (page points).
    pub zero_drag: Option<kurbo::Point>,
    /// The last value dragged in a panel (one undo step per burst).
    pub last_live: Option<(String, std::time::Instant)>,
    /// The tool options are being drawn (they show no Color palette of their own).
    pub options_pass: bool,
    /// Duplicación avanzada: the last copies made and the transform of what they were copied
    /// from (what was done to them since is the step the next copy repeats), and the palette's
    /// settings.
    pub dup_track: Option<(Vec<u64>, kurbo::Affine)>,
    pub dup: crate::duplicate::DupParams,
    pub glyph_tex: Option<(egui::TextureHandle, Vec<char>, usize)>,
    pub font_search: String,
    /// A font shown on the text before it's chosen: the document, its text as it was, the family
    /// shown.
    pub font_preview: Option<(usize, Vec<crate::model::Story>, String)>,
    /// Each family's name drawn in its own type, for the font list (made a few at a time).
    pub font_samples: HashMap<String, Option<egui::TextureHandle>>,
    /// How the canvas shows the document (Vector, Pixel, Retina, Outline).
    pub view_mode: ViewMode,
    /// The tool each tools-column button last used (by group name, shared by the studios).
    pub group_pick: HashMap<&'static str, Tool>,
    /// The open tool flyout.
    pub flyout: Option<Flyout>,
    /// The modes popover of the toolbar is open.
    pub modes_open: bool,
    /// The whole interface is hidden: only the document, centred (Tab hides it, Esc shows it).
    pub hide_ui: bool,
    /// The mesh node being edited: object, column, row.
    pub mesh_sel: Option<(u64, usize, usize)>,
    /// The mesh node just chosen on the Lienzo goes to the Color palette on the next pass.
    pub mesh_bind: bool,
    /// Code and Math: the settings of the next code and formula to place, and their colours.
    pub code_draft: crate::codes::Code,
    /// Modo AI: the assistant's conversation and settings.
    pub ai: crate::aimode::AiState,
    /// The knife's way (freehand or a straight line) and the eraser's nib.
    pub knife_free: bool,
    /// Families already asked of the system (FontCraft) in this session, and the document state
    /// last looked at for missing ones.
    pub fonts_asked: std::collections::HashSet<String>,
    pub fonts_checked: (usize, u64),
    /// Cotas: the next dimension's settings and colour, and the points clicked so far.
    pub dim_draft: crate::dims::Dimension,
    pub dim_ink: crate::model::Rgba,
    pub dim_pts: Vec<(kurbo::Point, crate::dims::Anchor)>,
    pub dim_page: usize,
    /// Where Cotas' points anchor (the objects' centre, their contour).
    pub dim_snap_center: bool,
    pub dim_snap_contour: bool,
    /// Medir: its unit, decimals, whether it marks the crossings, and the last measure.
    pub measure_unit: crate::model::Unit,
    pub measure_precision: u8,
    pub measure_hits: bool,
    pub measure_last: Option<(usize, kurbo::Point, kurbo::Point)>,
    /// Silueta's settings for the next contour.
    pub contour_draft: crate::model::Contour,
    /// Mezclar's settings for the next blend.
    pub blend_draft: crate::blends::BlendSpec,
    pub eraser_size: f64,
    pub eraser_square: bool,
    pub eraser_hardness: f32,
    pub eraser_strength: f32,
    pub code_ink: crate::model::Rgba,
    pub formula_draft: crate::mathobj::Formula,
    /// Deck: the view chosen, and the presentation being shown.
    pub deck_sel: Option<usize>,
    pub deck_show: Option<crate::deck::Show>,
    /// The font list shows each family on the text under the pointer, except in windows that
    /// edit a style (the text isn't what they change).
    pub no_font_preview: bool,
    /// The formula being edited on the Lienzo (Math).
    pub math_edit: Option<crate::mathedit::Editor>,
    /// The Math keyboard shown (Básico... Gráfica).
    pub math_kb: usize,
    /// Reading a picture of a formula or a graph: what is read (to come), where it goes and the
    /// page units per pixel of the picture.
    pub math_read: Option<(std::sync::mpsc::Receiver<crate::mathocr::Reading>, usize, kurbo::Point, f64)>,
    pub math_read_note: Option<String>,
    pub formula_ink: crate::model::Rgba,
    /// The extra fill or stroke (Appearance) the Fill and Outline cards edit: an object and its
    /// entry; none edits the object's own fill and stroke.
    pub look_sel: Option<(u64, crate::palettes::LookPick)>,
    /// The table cell being edited: object, row, column.
    pub table_cell: Option<(u64, usize, usize)>,
    /// Tabla: the last cell of the chosen range, when more than one cell is chosen.
    pub table_cell_end: Option<(usize, usize)>,
    /// Until when the tool options show how to make a table (a click on the Lienzo with Celdas
    /// without dragging).
    pub table_hint: f64,
    /// Texto ▸ Revisión: the spelling checker, thesauri, autocorrect and autotext.
    pub review: crate::review::Review,
    /// Tabla: the cell being typed into on the Lienzo, and the frames its field has been open.
    pub cell_typing: Option<(u64, usize, usize)>,
    pub cell_focus: u32,
    /// The palette sprung open from the Tools sidebar, and since when the pointer is off it.
    pub spring: Option<u8>,
    pub spring_left: Option<f64>,
    /// The springing palette was chosen with a click: it stays open until closed.
    pub spring_sticky: bool,
    /// The Símbolos palette's pictures, by symbol (with what they were drawn from).
    pub sym_thumbs: HashMap<u64, (u64, egui::TextureHandle)>,
    /// Where each object's pattern-like fill shows its tile on the Lienzo (its own units), once
    /// the tile has been moved: (object, which fill) → point.
    pub fill_anchor: HashMap<(u64, Option<usize>), [f64; 2]>,
    /// The gradient colour chosen on the Lienzo (object, which fill, which colour): its colour
    /// editor shows beside it.
    pub grad_stop: Option<(u64, Option<usize>, usize)>,
    /// A gradient handle being pressed has moved (a drag, not a click), and its undo step taken.
    pub grad_moved: bool,
    pub rail_hover: Option<(u8, f64)>,
    pub rail_rect: Rect,
    pub dock_focus: Option<u8>,
    /// The Layers sidebar's tab (Form: 0 layers, 1 pages).
    pub left_tab: u8,
}

impl App {
    pub fn new(cc: &eframe::CreationContext, screenshot: Option<PathBuf>, open: Vec<PathBuf>) -> App {
        crate::theme::install_fonts(&cc.egui_ctx);
        egui_extras_install(&cc.egui_ctx);
        // egui paints red notes over widgets that share an id in debug builds (the build Craft
        // Anything starts): they're for developers, shown only with PRESSCRAFT_DEBUG_IDS.
        cc.egui_ctx.options_mut(|o| o.warn_on_id_clash = std::env::var_os("PRESSCRAFT_DEBUG_IDS").is_some());
        let settings = Settings::load();
        let dark = settings.dark.unwrap_or_else(|| cc.egui_ctx.system_theme().map(|t| t == egui::Theme::Dark).unwrap_or(true));
        let pal = Pal::new(dark);
        crate::theme::apply_style(&cc.egui_ctx, &pal);
        // Fonts: a quick set now, every installed face from a background scan.
        let fonts = FontDb::quick();
        let (tx, rx) = std::sync::mpsc::channel();
        let ctx2 = cc.egui_ctx.clone();
        std::thread::spawn(move || {
            let faces = crate::text::scan_system();
            let _ = tx.send(faces);
            ctx2.request_repaint();
        });
        let mut app = App {
            pal,
            settings: settings.clone(),
            docs: vec![],
            active: 0,
            persona: if screenshot.is_some() {
                Persona::Layout
            } else if settings.visible_modes().contains(&settings.persona) {
                settings.persona
            } else {
                settings.visible_modes()[0]
            },
            tools: [Tool::Move, Tool::Move, Tool::Brush, Tool::Trace, Tool::Diagram, Tool::Chart, Tool::Cell, Tool::Pack, Tool::Move, Tool::Code, Tool::Formula, Tool::Move, Tool::Pen, Tool::Deck],
            trace: crate::traceui::TraceState::default(),
            graph: crate::graphui::GraphState::default(),
            chart: crate::chartui::ChartState::default(),
            file_ask: None,
            fill: Paint::Solid(Rgba::hex(0x7B5CFF)),
            stroke: StrokeStyle::solid(Rgba::hex(0x1D1D1F), 1.0),
            color_target: ColorTarget::Fill,
            fg: Rgba::hex(0x5A22B8),
            bg: Rgba::WHITE,
            brush: crate::tools::BrushSettings::default(),
            shape_opts: crate::tools::ShapeOpts::default(),
            sel_opts: crate::tools::SelOpts::default(),
            text_fmt: CharFmt { family: "Avenir Next".into(), style: "Regular".into(), size: 24.0, ..Default::default() },
            fonts,
            font_rx: Some(rx),
            font_watch: {
                let (wtx, wrx) = std::sync::mpsc::channel();
                crate::text::watch_fonts(wtx);
                Some(wrx)
            },
            tabs: HashMap::new(),
            drag: Drag::None,
            stroke_buf: None,
            clone_src: None,
            clipboard: vec![],
            clip_stories: vec![],
            dialog: None,
            hint: String::new(),
            notice: None,
            screenshot,
            frame_no: 0,
            shot_started: None,
            shot_requested: false,
            shot_image: Arc::new(Mutex::new(None)),
            hover_id: None,
            menu_at: None,
            merge: Default::default(),
            canvas_rect: Rect::NOTHING,
            space_down: false,
            pending_events: vec![],
            tab_keys: vec![],
            tooltest: (std::env::var("PRESSCRAFT_TEST").as_deref() == Ok("alltools")).then(crate::tooltest::ToolTest::new),
            overflowtest: (std::env::var("PRESSCRAFT_TEST").as_deref() == Ok("overflow")).then(crate::overflowtest::OverflowTest::new),
            overflow_label: String::new(),
            pack: crate::packui::PackState::default(),
            stitch: crate::stitchui::StitchState::default(),
            last_filter: None,
            composite_cache: None,
            cursor_pt: None,
            #[cfg(target_os = "macos")]
            native_menu: None,
            quit_requested: false,
            glyph_family: "Georgia".into(),
            snap_lines: vec![],
            snap_at: None,
            snap_node: None,
            snap_kind: None,
            mods_now: egui::Modifiers::NONE,
            node_sel: None,
            node_more: vec![],
            corner_sel: vec![],
            crop: None,
            threading: None,
            guide_drag: None,
            guide_ui: Default::default(),
            zero_drag: None,
            last_live: None,
            options_pass: false,
            dup_track: None,
            dup: crate::duplicate::DupParams::default(),
            glyph_tex: None,
            font_search: String::new(),
            font_preview: None,
            font_samples: HashMap::new(),
            view_mode: ViewMode::Vector,
            group_pick: HashMap::new(),
            flyout: None,
            modes_open: false,
            hide_ui: false,
            mesh_sel: None,
            mesh_bind: false,
            code_draft: crate::codes::Code::default(),
            ai: crate::aimode::AiState::default(),
            knife_free: false,
            fonts_asked: std::collections::HashSet::new(),
            fonts_checked: (usize::MAX, u64::MAX),
            dim_draft: crate::dims::Dimension::default(),
            dim_ink: crate::model::Rgba::BLACK,
            dim_pts: vec![],
            dim_page: 0,
            dim_snap_center: true,
            dim_snap_contour: true,
            measure_unit: crate::model::Unit::Mm,
            measure_precision: 1,
            measure_hits: true,
            measure_last: None,
            contour_draft: crate::model::Contour::default(),
            blend_draft: crate::blends::BlendSpec::default(),
            eraser_size: 8.0,
            eraser_square: false,
            eraser_hardness: 1.0,
            eraser_strength: 1.0,
            code_ink: crate::model::Rgba::BLACK,
            formula_draft: crate::mathobj::Formula::default(),
            deck_sel: None,
            deck_show: None,
            no_font_preview: false,
            math_edit: None,
            math_kb: 0,
            math_read: None,
            math_read_note: None,
            formula_ink: crate::model::Rgba::BLACK,
            look_sel: None,
            table_cell: None,
            table_cell_end: None,
            table_hint: 0.0,
            review: Default::default(),
            cell_typing: None,
            cell_focus: 0,
            spring: None,
            spring_left: None,
            spring_sticky: false,
            sym_thumbs: HashMap::new(),
            fill_anchor: HashMap::new(),
            grad_stop: None,
            grad_moved: false,
            rail_hover: None,
            rail_rect: Rect::NOTHING,
            dock_focus: None,
            left_tab: 0,
        };
        let mut opened = false;
        for p in open {
            if app.open_path(&p) {
                opened = true;
            }
        }
        #[cfg(target_os = "macos")]
        {
            // PRESSCRAFT_TEST=objmenu…: the window's own menu bar (as on other systems), so a
            // capture shows the menu open.
            if !std::env::var("PRESSCRAFT_TEST").is_ok_and(|t| t.starts_with("objmenu")) {
                app.native_menu = crate::menus::NativeMenu::install(&cc.egui_ctx);
            }
        }
        // --studio draw|form|pixel opens the sample in that mode (and, for Pixel, a photo); the
        // older names vector|layout|photo still work. A scripted test session starts from the
        // sample too. Otherwise the start window opens.
        let args: Vec<String> = std::env::args().collect();
        let studio = args.iter().position(|a| a == "--studio").and_then(|i| args.get(i + 1)).map(|s| s.to_lowercase());
        let scripted = std::env::var("PRESSCRAFT_TEST").is_ok();
        if !opened {
            if let Some(s) = &studio {
                let which = match s.as_str() {
                    "foto" | "photo" | "pixel" => Persona::Pixel,
                    "draw" | "vector" => Persona::Vector,
                    "trace" | "vectorizar" => Persona::Trace,
                    "graph" | "diagrama" | "diagramas" => Persona::Graph,
                    "chart" | "grafico" | "gráfico" | "graficos" | "gráficos" => Persona::Chart,
                    "tabla" | "table" | "tablas" | "tables" | "board" => Persona::Table,
                    "pack" | "envase" | "envases" | "caja" | "cajas" => Persona::Pack,
                    "stitch" | "bordado" | "bordados" => Persona::Stitch,
                    "code" | "codigo" | "código" | "codigos" | "códigos" => Persona::Code,
                    "math" | "formula" | "fórmula" | "formulas" | "fórmulas" => Persona::Math,
                    "ai" | "ia" | "asistente" => Persona::Ai,
                    _ => Persona::Layout,
                };
                app.open_sample(which);
                if which == Persona::Pixel {
                    // The photo sample shows an adjustment layer and a selection too.
                    let tab = &mut app.docs[app.active];
                    if let Some(id) = tab.doc.pages[0].layers.first().and_then(|l| l.children.first()).map(|n| n.id) {
                        tab.sel = vec![id];
                        let pid = tab.doc.new_id();
                        let adj = Node::new(pid, "Tono/saturación", Kind::Adjust(Adj::HueSaturation { hue: -12.0, saturation: 25.0, lightness: 0.0, colorize: false }));
                        tab.insert(0, adj);
                        tab.sel = vec![id];
                    }
                    let page = tab.doc.pages[0].clone();
                    let mut s = crate::raster::Selection::empty(0, page.w, page.h, 1.0);
                    let shape = s.rasterize(&kurbo::Shape::to_path(&kurbo::Ellipse::from_rect(kurbo::Rect::new(980.0, 240.0, 1320.0, 560.0)), 0.1));
                    s.combine(&shape, crate::raster::SelOp::New);
                    tab.psel = Some(s);
                }
            } else if scripted && !matches!(std::env::var("PRESSCRAFT_TEST").as_deref(), Ok("start" | "startform")) {
                app.open_sample(Persona::Layout);
            } else if app.settings.show_start || app.screenshot.is_some() || scripted {
                app.dialog = Some(crate::dialogs::Dialog::new_document(app.persona));
            }
        }
        app
    }

    /// Opens one of the samples: the magazine (Layout), its logo page (Vector) or a photo
    /// painted by PressCraft (Pixel).
    pub fn open_sample(&mut self, which: Persona) {
        self.finish_pen();
        match which {
            Persona::Pixel | Persona::Trace => {
                let doc = crate::fileio::doc_from_pixmap(crate::raster::landscape(1600, 1067, false), "Atardecer");
                self.docs.push(DocTab::new(doc, None));
                self.active = self.docs.len() - 1;
            }
            // Font: a font with the basic Latin letters, ready to draw.
            Persona::Font => {
                let doc = crate::fontmode::new_font_document("Mi fuente", crate::fontmode::SETS[0].1);
                self.docs.push(DocTab::new(doc, None));
                self.active = self.docs.len() - 1;
            }
            // Deck: the sample page with three views to fly between.
            Persona::Deck => {
                let mut doc = crate::sample::sample_document();
                let (w, h) = doc.pages.first().map(|p| (p.w, p.h)).unwrap_or((595.0, 842.0));
                let view = |name: &str, cx: f64, cy: f64, vw: f64, angle: f64| crate::deck::DeckFrame { name: name.into(), cx, cy, w: vw, angle, ..Default::default() };
                doc.deck = Some(Box::new(crate::deck::Deck {
                    frames: vec![view("Todo", w / 2.0, h / 2.0, w * 1.2, 0.0), view("Arriba", w / 2.0, h * 0.25, w * 0.7, -6.0), view("Abajo", w / 2.0, h * 0.72, w * 0.6, 4.0)],
                    ..Default::default()
                }));
                self.docs.push(DocTab::new(doc, None));
                self.active = self.docs.len() - 1;
            }
            // Graph: a page with an example mind map, ready to grow.
            Persona::Graph => {
                let tab = self.graph_sample_tab();
                self.docs.push(tab);
                self.active = self.docs.len() - 1;
            }
            // Chart: a page with example charts, ready to edit.
            Persona::Chart => {
                let tab = self.chart_sample_tab();
                self.docs.push(tab);
                self.active = self.docs.len() - 1;
            }
            // Board: a page with example tables (a formula, merged cells, a picture, a chart).
            Persona::Table => {
                let tab = self.table_sample_tab();
                self.docs.push(tab);
                self.active = self.docs.len() - 1;
            }
            // Pack: a tuck box with its artwork, folded in the 3D view.
            Persona::Pack => {
                let tab = self.pack_sample_tab();
                self.docs.push(tab);
                self.active = self.docs.len() - 1;
            }
            // Stitch: an embroidered badge in a 100 mm hoop.
            Persona::Stitch => {
                let tab = self.stitch_sample_tab();
                self.docs.push(tab);
                self.active = self.docs.len() - 1;
            }
            // Code, Math and AI: a blank Draw page, with their tool.
            Persona::Code | Persona::Math | Persona::Ai => {
                let doc = crate::sample::new_document(&crate::sample::NewDoc {
                    title: match which {
                        Persona::Code => "Códigos".into(),
                        Persona::Ai => "Con el asistente".into(),
                        _ => "Fórmulas".into(),
                    },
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
                    color: ColorMode::Cmyk,
                    profile: None,
                    transparent: false,
                });
                self.docs.push(DocTab::new(doc, None));
                self.active = self.docs.len() - 1;
            }
            Persona::Layout | Persona::Vector => {
                self.docs.push(crate::app::DocTab::new(crate::sample::sample_document(), None));
                self.active = self.docs.len() - 1;
                if which == Persona::Vector {
                    let tab = &mut self.docs[self.active];
                    tab.page = 1;
                    tab.need_fit = true;
                    if let Some(g) = tab.doc.pages[1].layers[0].children.iter().find(|n| n.is_group()).map(|n| n.id) {
                        tab.sel = vec![g];
                    }
                }
            }
        }
        if !self.settings.modes.contains(&which) {
            self.settings.modes.push(which);
        }
        self.persona = which;
    }

    #[cfg(target_os = "macos")]
    pub fn has_system_menu(&self) -> bool {
        self.native_menu.is_some()
    }
    #[cfg(not(target_os = "macos"))]
    pub fn has_system_menu(&self) -> bool {
        false
    }

    pub fn tab(&self) -> Option<&DocTab> {
        self.docs.get(self.active)
    }
    pub fn tab_mut(&mut self) -> Option<&mut DocTab> {
        self.docs.get_mut(self.active)
    }
    pub fn tool(&self) -> Tool {
        match self.tools[self.persona.idx()] {
            // «Aplicar relleno» is gone: Relleno does its work.
            Tool::Fill => Tool::Gradient,
            t => t,
        }
    }
    pub fn set_tool(&mut self, t: Tool) {
        if self.tool() != t {
            if t != Tool::Formula {
                self.math_end();
            }
            self.finish_pen();
            self.dim_pts.clear();
            if let Some(tab) = self.tab_mut() {
                let frame_typing = t == Tool::Cell && tab.text.as_ref().is_some_and(|te| matches!(tab.doc.get(te.node).map(|n| &n.kind), Some(Kind::Text(td)) if td.kind == TextKind::Frame));
                if !matches!(t, Tool::ArtText | Tool::FrameText) && !frame_typing {
                    tab.text = None;
                }
            }
        }
        self.tools[self.persona.idx()] = t;
        if let Some(g) = crate::tools::group_of(self.persona, t) {
            self.group_pick.insert(g.name, t);
        }
        self.flyout = None;
    }
    pub fn set_persona(&mut self, p: Persona) {
        if self.persona == p {
            return;
        }
        self.math_end();
        self.finish_pen();
        self.persona = p;
        self.flyout = None;
        self.settings.persona = p;
        if !self.settings.modes.contains(&p) {
            self.settings.modes.push(p);
        }
        self.settings.save();
        if let Some(tab) = self.tab_mut() {
            tab.text = None;
            tab.touch();
        }
    }
    /// Shows a file window (one at a time); its answer is used in `poll_file_ask`.
    pub fn ask_file(&mut self, what: FileWhat) {
        if self.file_ask.is_some() {
            return;
        }
        let fut = match what {
            FileWhat::Open { .. } => crate::fileio::ask_open(),
            FileWhat::Place { .. } => crate::fileio::ask_place(),
            FileWhat::MergeData => crate::fileio::ask_data(),
            FileWhat::TextStyles => crate::fileio::ask_text_styles(),
        };
        self.file_ask = Some((fut, what));
    }

    /// The file window's answer, once it closes.
    fn poll_file_ask(&mut self, ctx: &egui::Context, now: f64) {
        let Some((fut, what)) = self.file_ask.as_mut() else { return };
        let what = *what;
        let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
        match fut.as_mut().poll(&mut cx) {
            std::task::Poll::Ready(answer) => {
                self.file_ask = None;
                let Some(paths) = answer else { return };
                match what {
                    FileWhat::Open { from_start } => {
                        let mut ok = false;
                        for p in paths {
                            ok |= self.open_path(&p);
                        }
                        // The start window closes (a text being imported has its own window).
                        if ok && from_start && matches!(self.dialog, Some(crate::dialogs::Dialog::NewDocument(_))) {
                            self.dialog = None;
                        }
                    }
                    FileWhat::Place { page } => {
                        if let Some(p) = paths.first() {
                            self.place_path(p, page, now);
                        }
                    }
                    FileWhat::MergeData => {
                        if let Some(p) = paths.first() {
                            self.merge_load(p);
                        }
                    }
                    FileWhat::TextStyles => {
                        if let Some(p) = paths.first() {
                            self.start_text_import(p, crate::textimport::ImportMode::Styles, now);
                        }
                    }
                }
            }
            std::task::Poll::Pending => ctx.request_repaint_after(std::time::Duration::from_millis(120)),
        }
    }

    pub fn notify(&mut self, msg: impl Into<String>, now: f64) {
        self.notice = Some((msg.into(), now + 4.0));
    }
    pub fn apply_theme(&mut self, ctx: &egui::Context) {
        let dark = self.settings.dark.unwrap_or_else(|| ctx.system_theme().map(|t| t == egui::Theme::Dark).unwrap_or(true));
        if dark != self.pal.dark {
            self.pal = Pal::new(dark);
            crate::theme::apply_style(ctx, &self.pal);
            for t in &mut self.docs {
                t.canvas.key = None;
            }
        }
    }
    /// Edits the document as one undo step.
    pub fn edit(&mut self, label: &str, f: impl FnOnce(&mut DocTab)) {
        if let Some(tab) = self.tab_mut() {
            tab.snapshot(label);
            f(tab);
            tab.touch();
        }
    }
    pub fn finish_pen(&mut self) {
        if let Some(tab) = self.tab_mut() {
            if let Some(id) = tab.pen.take() {
                // A path with a single node is dropped.
                let tiny = matches!(tab.doc.get(id).map(|n| &n.kind), Some(Kind::Shape(ShapeData { geom: Geom::Path(p), .. })) if p.subs.iter().map(|s| s.nodes.len()).sum::<usize>() < 2);
                if tiny {
                    tab.doc.remove(id);
                    tab.sel.clear();
                }
                tab.touch();
            }
        }
    }
    pub fn open_path(&mut self, p: &std::path::Path) -> bool {
        // Word processors' texts (DOCX, ODT, RTF, TXT): read, then the import window.
        if crate::textimport::is_text_file(p) {
            let now = self.graph.now;
            self.start_text_import(p, crate::textimport::ImportMode::Open, now);
            return true;
        }
        match crate::fileio::open_any_with(p, Some(&self.fonts)) {
            Ok(doc) => {
                let persona = if doc.font.is_some() { Persona::Font } else { Persona::for_kind(doc.kind) };
                // PressCraft PDFs are documents: saving writes them back. Older .presscraft files
                // are saved as a new PDF (Save asks where).
                let keep_path = p.extension().and_then(|e| e.to_str()).map(|e| e.eq_ignore_ascii_case("pdf")).unwrap_or(false);
                self.docs.push(DocTab::new(doc, keep_path.then(|| p.to_path_buf())));
                self.active = self.docs.len() - 1;
                // In Trace, a picture opened is there to be traced: the mode stays.
                if self.persona != Persona::Trace {
                    if !self.settings.modes.contains(&persona) {
                        self.settings.modes.push(persona);
                    }
                    self.persona = persona;
                }
                self.settings.add_recent(p);
                true
            }
            Err(e) => {
                self.notice = Some((format!("No se pudo abrir {}: {e}", p.display()), f64::MAX));
                false
            }
        }
    }
}

fn egui_extras_install(_ctx: &egui::Context) {}

/// A file dropped by PRESSCRAFT_DROP.
#[derive(Debug)]
struct TestDrop(PathBuf);

impl egui::DroppedFile for TestDrop {
    fn path(&self) -> &std::path::Path {
        &self.0
    }
    fn bytes(&self) -> Result<Vec<u8>, String> {
        std::fs::read(&self.0).map_err(|e| e.to_string())
    }
}

/// Takes the Tab and Shift+Tab presses (and their releases) out of `events`, so egui doesn't move
/// the keyboard focus with them; returns each press, true when Shift was held. ⌘, Ctrl and ⌥ with
/// Tab are left alone (the system's app and window switchers).
pub(crate) fn take_tab_keys(events: &mut Vec<egui::Event>) -> Vec<bool> {
    let mut taken = vec![];
    events.retain(|e| match e {
        egui::Event::Key { key: egui::Key::Tab, pressed, modifiers, .. } if !(modifiers.command || modifiers.ctrl || modifiers.alt) => {
            if *pressed {
                taken.push(modifiers.shift);
            }
            false
        }
        _ => true,
    });
    taken
}

impl eframe::App for App {
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        raw.events.append(&mut self.pending_events);
        // The test of every tool keeps its own clock, a sixtieth of a second per frame: a window
        // the system slows down while it is covered would otherwise turn a scripted click into a
        // long press (and the tool would seem to do nothing).
        if self.tooltest.is_some() {
            raw.time = Some(self.frame_no as f64 / 60.0);
        }
        // PRESSCRAFT_TEST=1: a scripted session (draw, type, change studio, paint) for checks.
        if std::env::var("PRESSCRAFT_TEST").is_ok() {
            crate::selftest::scripted_input(self.frame_no, &mut raw.events);
        }
        // PRESSCRAFT_DROP=<file>: that file dropped on the window (a check of drops).
        if self.frame_no == 30 {
            if let Some(p) = std::env::var_os("PRESSCRAFT_DROP") {
                raw.dropped_files.push(std::sync::Arc::new(TestDrop(PathBuf::from(p))));
            }
        }
        // Tab hides the interface and Shift+Tab the panels (as in Photoshop and Affinity). They
        // are taken here, before egui uses Tab to move the keyboard focus: that would leave a
        // control (or the canvas) focused, and while anything is focused the one-key shortcuts
        // (Space, the tools' letters, Tab itself) do nothing. Dialogs and text being typed keep Tab.
        let typing = ctx.text_edit_focused() || self.tab().map(|t| t.text.is_some()).unwrap_or(false) || self.math_edit.is_some();
        if self.dialog.is_none() && !typing {
            let taken = take_tab_keys(&mut raw.events);
            self.tab_keys.extend(taken);
        }
    }

    fn ui(&mut self, root: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = root.ctx().clone();
        self.frame_no += 1;
        // A colour field clicked: the Color palette opens beside the options to edit it.
        self.mesh_sync(&ctx);
        if crate::colorui::take_open_request(&ctx) {
            self.open_palette(crate::studio::P_COLOR);
        }
        let now = ctx.input(|i| i.time);
        // How the document in front shows its colours (its mode and profile, an HDR view's
        // exposure): the colour chips, the editor and the CMYK conversions follow it.
        crate::colormgmt::set_active(self.tab().map(|t| crate::colormgmt::view_for(&t.doc, t.exposure)).unwrap_or_default());
        // Colours defined in the colour editor (typed in CMYK, HSB or LAB) are kept in the
        // document in front exactly as typed, and its own ones are known again when it opens.
        {
            let defs = crate::colormgmt::take_new_defs();
            if let Some(t) = self.docs.get_mut(self.active) {
                for d in defs {
                    let key = |c: Rgba| [c.r.to_bits(), c.g.to_bits(), c.b.to_bits()];
                    t.doc.color_defs.retain(|x| key(x.rgba) != key(d.rgba));
                    t.doc.color_defs.push(d);
                }
                let n = t.doc.color_defs.len();
                if n > 600 {
                    t.doc.color_defs.drain(0..n - 600);
                }
                crate::colormgmt::load_defs(&t.doc.color_defs);
            }
        }
        // Files dropped on the window: a picture or an SVG goes on the Lienzo in front, as with
        // «Colocar»; anything else (or any file, with no document open) opens.
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).filter(|p| p.is_file()).collect());
        for p in dropped {
            let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
            let picture = ext == "svg" || crate::imgformats::READ_EXTS.contains(&ext.as_str());
            match self.tab().map(|t| t.page) {
                Some(page) if picture && self.dialog.is_none() => self.place_path(&p, page, now),
                _ => {
                    if self.open_path(&p) && matches!(self.dialog, Some(crate::dialogs::Dialog::NewDocument(_))) {
                        self.dialog = None;
                    }
                }
            }
        }
        // The scripted session reports what was typed into its text frame (keys, then dead keys
        // composed through the input method), so the checks can read it.
        if self.frame_no == 89 && std::env::var("PRESSCRAFT_TEST").as_deref() == Ok("1") {
            if let Some(t) = self.tab() {
                if let Some(te) = &t.text {
                    if let Some(s) = t.doc.stories.iter().find(|s| s.id == te.story) {
                        println!("PRESSCRAFT_TEXT: {}", s.plain_text());
                    }
                }
            }
        }
        self.screenshot_step(&ctx, now);
        self.tool_test_step(&ctx);
        // PRESSCRAFT_TEST=mezclar…, =orient… and =pagedrag… (src/blends.rs, src/pagemove.rs).
        self.blend_test();
        self.page_drag_test();
        self.overflow_test_step(&ctx);
        self.guide_test_step(&ctx);
        self.stitch_frame(&ctx);
        // Trace: the picture to trace, the trace being made in the background and the finished
        // one shown over the picture.
        self.trace_step(&ctx);
        // A picture of a formula or a graph read in the background (Math mode).
        self.math_read_poll(&ctx);
        // PRESSCRAFT_TEST=mathread / mathgraph: a picture read by the Math mode.
        if self.frame_no == 20 && matches!(std::env::var("PRESSCRAFT_TEST").as_deref(), Ok("mathread" | "mathgraph")) {
            self.math_read_sample(std::env::var("PRESSCRAFT_TEST").as_deref() == Ok("mathgraph"));
        }
        // A file window's answer (it doesn't stop the app while it is open).
        self.poll_file_ask(&ctx, now);
        // A change made after the canvas was drawn (a panel below it) shows at once.
        if self.tab().is_some_and(|t| t.layout_rev != t.rev) {
            ctx.request_repaint();
        }
        // PRESSCRAFT_TEST=flyoutall: the shapes list opens on «Todas».
        if self.frame_no == 15 && std::env::var("PRESSCRAFT_TEST").as_deref() == Ok("flyoutall") {
            ctx.data_mut(|d| d.insert_temp::<Option<usize>>(egui::Id::new("forms-flyout"), None));
        }
        // PRESSCRAFT_TEST=tool:<name> picks the tool whose name holds <name> (captures of each
        // tool's options).
        if self.frame_no == 20 {
            if let Some(name) = std::env::var("PRESSCRAFT_TEST").ok().and_then(|t| t.strip_prefix("tool:").map(|s| s.to_lowercase())) {
                let tools = crate::tools::tools_for(self.persona);
                let exact = tools.iter().copied().find(|t| crate::tools::info(*t).name.to_lowercase() == name);
                if let Some(t) = exact.or_else(|| tools.into_iter().find(|t| crate::tools::info(*t).name.to_lowercase().contains(&name))) {
                    self.set_tool(t);
                }
            }
        }
        // PRESSCRAFT_TEST=palette:<n> opens palette n (0 is Colour); =palette:0:cmyk with the CMYK
        // sliders, =palette:0:armonias with the harmonies' wheel.
        if self.frame_no == 30 {
            if let Some(rest) = std::env::var("PRESSCRAFT_TEST").ok().and_then(|t| t.strip_prefix("palette:").map(str::to_string)) {
                let mut parts = rest.split(':');
                if let Some(n) = parts.next().and_then(|v| v.parse::<u8>().ok()) {
                    self.open_palette(n);
                }
                if let Some(m) = parts.next() {
                    if m.eq_ignore_ascii_case("armonias") {
                        self.settings.color_harmony = true;
                    } else {
                        self.settings.color_model = crate::colorui::ColorModel::ALL.iter().find(|(_, name)| name.eq_ignore_ascii_case(m)).map(|(c, _)| *c);
                    }
                }
            }
        }
        // PRESSCRAFT_TEST=drag: the palette PRESSCRAFT_PALETTE opened first, and at the end what
        // the object under PRESSCRAFT_TO has (fill, stroke, appearance, effects).
        if matches!(std::env::var("PRESSCRAFT_TEST").as_deref(), Ok("drag" | "draghold")) {
            if self.frame_no == 30 {
                if let Some(n) = std::env::var("PRESSCRAFT_PALETTE").ok().and_then(|v| v.parse::<u8>().ok()) {
                    self.open_palette(n);
                }
                if let Some(t) = std::env::var("PRESSCRAFT_TOOLNAME").ok() {
                    let tools = crate::tools::tools_for(self.persona);
                    if let Some(tl) = tools.into_iter().find(|x| crate::tools::info(*x).name.eq_ignore_ascii_case(&t)) {
                        self.set_tool(tl);
                    }
                }
            }
            if self.frame_no == 240 {
                let to = std::env::var("PRESSCRAFT_TO").ok().and_then(|v| v.split_once(',').and_then(|(a, b)| Some(egui::pos2(a.parse().ok()?, b.parse().ok()?))));
                if let (Some(pos), Some(tab)) = (to, self.tab()) {
                    let (page, pt) = self.page_point(tab, pos);
                    let hit = tab.pages().get(page).and_then(|pg| crate::tools::hit_test(pg, pt, 4.0 / tab.zoom, true));
                    match hit.and_then(|id| tab.doc.get(id)) {
                        Some(n) => {
                            let (fill, stroke) = match &n.kind {
                                crate::model::Kind::Shape(s) => (format!("{:?}", s.fill), format!("{:?} {:.1}", s.stroke.paint, s.stroke.width)),
                                crate::model::Kind::Text(t) => (format!("{:?}", t.fill), format!("{:?}", t.stroke.paint)),
                                _ => (String::new(), String::new()),
                            };
                            println!("PRESSCRAFT_DROP: «{}» relleno {fill} · trazo {stroke} · apariencia {} · efectos {:?}", n.name, n.appearance.len(), n.effects.order);
                        }
                        None => println!("PRESSCRAFT_DROP: nada en {pos:?}"),
                    }
                }
            }
        }
        // PRESSCRAFT_TEST=fontspick reports the font the chosen text ended with (and the field's).
        if self.frame_no == 250 && std::env::var("PRESSCRAFT_TEST").as_deref() == Ok("fontspick") {
            let shown = self.current_char_fmt().family;
            let runs: Vec<String> = self.tab().map(|t| t.selected().iter().filter_map(|n| if let crate::model::Kind::Text(td) = &n.kind { t.doc.story(td.story) } else { None }).flat_map(|s| s.paras.iter().flat_map(|p| p.runs.iter().map(|r| r.fmt.family.clone()))).collect()).unwrap_or_default();
            let mut fams = runs.clone();
            fams.dedup();
            println!("PRESSCRAFT_FONT: campo «{shown}», texto {:?}, vista previa {:?}", fams, self.font_preview.as_ref().map(|p| p.2.clone()));
        }
        // PRESSCRAFT_TEST=fonts: the Art Text tool, then (selftest.rs) the initials typed in the
        // font field: its list answers at once.
        if self.frame_no == 20 && matches!(std::env::var("PRESSCRAFT_TEST").as_deref(), Ok("fonts" | "fontsall")) {
            self.set_tool(Tool::ArtText);
        }
        // PRESSCRAFT_TEST=widths: a path of the page with a variable width of four points, chosen
        // with the Outline tool (its points on the canvas and the width editor).
        // PRESSCRAFT_TEST=merge: «Combinar datos» open with a field of each kind (a check of its card).
        if self.frame_no == 20 && std::env::var("PRESSCRAFT_TEST").as_deref() == Ok("merge") {
            use crate::datamerge::{FieldKind, FieldSpec};
            self.merge.open = true;
            self.merge.fields = vec!["Nombre".into(), "Número".into(), "Sorteo".into(), "Foto".into(), "Enlace".into()];
            self.merge.specs = vec![
                FieldSpec::default(),
                FieldSpec { kind: FieldKind::Number, digits: 3, prefix: "Nº ".into(), ..Default::default() },
                FieldSpec { kind: FieldKind::Random, min: 1, max: 500, ..Default::default() },
                FieldSpec { kind: FieldKind::Picture, ..Default::default() },
                FieldSpec { kind: FieldKind::Qr, ..Default::default() },
            ];
            self.merge.rows = vec![
                vec!["Ana".into(), String::new(), String::new(), "ana.jpg".into(), "https://example.com/a".into()],
                vec!["Luis".into(), String::new(), String::new(), "luis.jpg".into(), "https://example.com/b".into()],
                vec!["Marta".into(), String::new(), String::new(), "marta.jpg".into(), "https://example.com/c".into()],
            ];
        }
        // PRESSCRAFT_TEST=export:<extension> opens «Exportar» with that format chosen (a check of
        // its options); export:<extension>:list shows the «Formato» list open as well.
        if self.frame_no == 20 {
            if let Some(ext) = std::env::var("PRESSCRAFT_TEST").ok().and_then(|t| t.strip_prefix("export:").map(|s| s.split(':').next().unwrap_or("").to_string())) {
                if let Some(t) = self.tab() {
                    let mut st = crate::dialogs::ExportState::new(t);
                    if let Some(k) = crate::menus::ExportKind::all().find(|k| k.exts().contains(&ext.as_str())) {
                        st.kind = k;
                    }
                    self.dialog = Some(crate::dialogs::Dialog::Export(st));
                }
            }
        }
        if self.frame_no == 20 && std::env::var("PRESSCRAFT_TEST").as_deref() == Ok("widths") {
            self.set_tool(Tool::Outline);
            if let Some(t) = self.tab_mut() {
                let mut first = None;
                if let Some(p) = t.pages().get(t.page) {
                    for l in &p.layers {
                        l.walk(&mut |n| {
                            if first.is_none() && matches!(&n.kind, crate::model::Kind::Shape(s) if matches!(s.geom, crate::model::Geom::Path(_))) {
                                first = Some(n.id);
                            }
                        });
                    }
                }
                if let Some(id) = first {
                    if let Some(crate::model::Node { kind: crate::model::Kind::Shape(s), .. }) = t.doc.get_mut(id) {
                        use crate::model::WidthPoint as W;
                        s.stroke = crate::model::StrokeStyle { cap: crate::model::Cap::Round, widths: vec![W::new(0.0, 0.2), W::new(0.3, 1.6), W::new(0.7, 0.6), W::new(1.0, 0.2)], ..crate::model::StrokeStyle::solid(crate::model::Rgba::hex(0x5A22B8), 9.0) };
                    }
                    t.sel = vec![id];
                    t.touch();
                }
            }
        }
        // PRESSCRAFT_TEST=seltext: the page's first text frame selected with Mover (its options).
        if self.frame_no == 20 && (matches!(std::env::var("PRESSCRAFT_TEST").as_deref(), Ok("seltext" | "textframe")) || std::env::var_os("PRESSCRAFT_SELTEXT").is_some()) {
            self.set_tool(Tool::Move);
            if let Some(t) = self.tab_mut() {
                let mut first = None;
                if let Some(p) = t.pages().get(t.page) {
                    for l in &p.layers {
                        l.walk(&mut |n| {
                            if first.is_none() && matches!(&n.kind, crate::model::Kind::Text(x) if x.kind == crate::model::TextKind::Frame) {
                                first = Some(n.id);
                            }
                        });
                    }
                }
                t.sel = first.into_iter().collect();
            }
        }
        // PRESSCRAFT_TEST=guides: the grid shown, two guides and the zero point moved on the page.
        if self.frame_no == 15 && std::env::var("PRESSCRAFT_TEST").as_deref().map(|t| t == "guides" || t == "tool:Lienzo").unwrap_or(false) {
            self.settings.grid = true;
            if let Some(t) = self.tab_mut() {
                let pg = t.page;
                if let Some(p) = t.pages_mut().get_mut(pg) {
                    p.guides.push(crate::model::Guide::new(true, 150.0));
                    p.guides.push(crate::model::Guide::new(false, 300.0));
                    p.origin = Some((150.0, 300.0));
                }
                t.doc.look.grid_major = 5;
                t.touch();
            }
        }
        self.apply_theme(&ctx);
        if let Some(rx) = &self.font_rx {
            if let Ok(faces) = rx.try_recv() {
                let ready = !faces.is_empty();
                self.fonts.set_faces(faces);
                self.fonts.ready = ready;
                self.font_rx = None;
                for t in &mut self.docs {
                    t.touch();
                }
            }
        }
        // Fonts turned on or off while PressCraft is open (FontCraft, the system): the list and
        // the text follow at once, as in design apps.
        let latest = self.font_watch.as_ref().and_then(|rx| rx.try_iter().last());
        if let (Some(faces), None) = (latest, &self.font_rx) {
            let before: std::collections::HashSet<String> = self.fonts.family_names().into_iter().collect();
            self.fonts.set_faces(faces);
            let added: Vec<String> = self.fonts.family_names().into_iter().filter(|f| !before.contains(f)).collect();
            self.font_samples.clear();
            for t in &mut self.docs {
                t.touch();
            }
            if !added.is_empty() {
                let list = added.iter().take(3).cloned().collect::<Vec<_>>().join(", ");
                let more = if added.len() > 3 { format!(" y {} más", added.len() - 3) } else { String::new() };
                self.notify(format!("Fuentes nuevas disponibles: {list}{more}"), now);
            }
            ctx.request_repaint();
        }
        // Fonts the document uses that aren't here: asked of the system, where FontCraft (like
        // RightFont) offers to turn them on; once on, the font watcher brings them in.
        if self.font_rx.is_none() && self.fonts.ready {
            if let Some(tab) = self.docs.get(self.active) {
                let key = (self.active, tab.rev);
                if key != self.fonts_checked {
                    self.fonts_checked = key;
                    let ask: Vec<String> = crate::fontreq::missing(&tab.doc, &self.fonts).into_iter().filter(|f| !self.fonts_asked.contains(f)).collect();
                    if !ask.is_empty() {
                        self.fonts_asked.extend(ask.iter().cloned());
                        crate::fontreq::request(&ask);
                        let list = ask.iter().take(3).cloned().collect::<Vec<_>>().join(", ");
                        let more = if ask.len() > 3 { format!(" y {} más", ask.len() - 3) } else { String::new() };
                        self.notify(format!("Faltan fuentes: {list}{more}. Se han pedido al gestor de fuentes (FontCraft)."), now);
                    }
                }
            }
        }
        #[cfg(target_os = "macos")]
        self.poll_native_menu(&ctx);
        if let Some((_, until)) = &self.notice {
            if now > *until {
                self.notice = None;
            }
        }
        let fonts = &self.fonts;
        if let Some(tab) = self.docs.get_mut(self.active) {
            tab.relayout(fonts);
        }
        let title = match self.tab() {
            Some(t) => format!("{}{} — PressCraft", t.title(), if t.dirty { " (editado)" } else { "" }),
            None => "PressCraft".into(),
        };
        ctx.send_viewport_cmd(egui::ViewportCommand::Title(title));
        self.handle_shortcuts(&ctx);

        let pal = self.pal;
        // Systems without a global menu bar get it inside the window.
        if !self.has_system_menu() && (!self.hide_ui || self.docs.is_empty()) {
            egui::Panel::top("menubar")
                .exact_size(26.0)
                .frame(egui::Frame::NONE.fill(pal.panel).inner_margin(Margin::symmetric(8, 0)))
                .show(root, |ui| self.egui_menu_bar(ui));
        }
        // Phones and tablets: the window is laid out for at least 1180 × 720 points, so on a
        // smaller screen everything is scaled down to fit (the start window, the dialogs, the bars).
        #[cfg(any(target_os = "android", target_os = "ios"))]
        {
            let z = ctx.zoom_factor();
            let native = ctx.content_rect().size() * z;
            if native.x > 1.0 && native.y > 1.0 {
                let want = (native.x / 1180.0).min(native.y / 720.0).clamp(0.45, 1.0);
                if (want - z).abs() > 0.01 {
                    ctx.set_zoom_factor(want);
                }
            }
        }
        // Number fields measure pixels at the active document's resolution.
        crate::units::set_dpi(self.docs.get(self.active).map(|t| t.doc.dpi).unwrap_or(72.0));
        // Pop-up help follows the person's choice (on until they turn it off).
        let delay = if self.settings.tooltips { crate::theme::TIP_DELAY } else { 1.0e9 };
        if (ctx.global_style().interaction.tooltip_delay - delay).abs() > 1e-3 {
            ctx.all_styles_mut(|s| s.interaction.tooltip_delay = delay);
        }
        // Drop-down lists open whole: as tall as the window allows (egui's 200 points cut most of
        // them), so only lists longer than the window scroll.
        // A pop-up's first frame measures it inside `default_area_size` (egui's 400 points high)
        // and it keeps that size: as tall as the window, long lists and menus open whole.
        let list_h = (ctx.content_rect().height() - 120.0).max(200.0);
        if (ctx.global_style().spacing.combo_height - list_h).abs() > 1.0 {
            ctx.all_styles_mut(|s| {
                s.spacing.combo_height = list_h;
                s.spacing.default_area_size.y = list_h + 60.0;
            });
        }
        // Pixelmator Pro's arrangement, with the tools bar on the left: a slim top bar (in the
        // title bar on macOS), the documents' tabs when there are two or more, the tools bar with
        // the options of the tool in use beside it, the canvas, and Layers on the right. Floating
        // cards; the canvas keeps the rest of the window. With the interface hidden (Tab), only the
        // document is left, centred; Esc brings everything back.
        let tabs = self.docs.len() > 1;
        let ui_shown = !self.hide_ui || self.docs.is_empty();
        if ui_shown {
            egui::Panel::top("topbar")
                .exact_size(crate::topbar::TOP_H)
                .frame(egui::Frame::NONE.fill(pal.panel).stroke(if tabs { Stroke::NONE } else { Stroke::new(1.0, pal.line) }))
                .show(root, |ui| self.top_bar(ui));
        }
        if tabs && ui_shown {
            egui::Panel::top("tabbar")
                .exact_size(crate::topbar::TABS_H)
                .frame(egui::Frame::NONE.fill(pal.panel).stroke(Stroke::new(1.0, pal.line)))
                .show(root, |ui| self.tab_bar(ui));
        }
        // The tools bar and the two cards float on the canvas's own colour, each the same gap
        // from the window's edges, the top bar and each other (Pixelmator Pro's way).
        let strip_shown = self.settings.tools_bar && ui_shown;
        if strip_shown {
            let menubar = if self.has_system_menu() { 0.0 } else { 26.0 };
            let room = ctx.content_rect().height() - crate::topbar::TOP_H - if tabs { crate::topbar::TABS_H } else { 0.0 } - menubar;
            let cols = crate::toolstrip::columns(self.persona, room);
            egui::Panel::left("toolstrip")
                .exact_size(crate::toolstrip::width(cols))
                .resizable(false)
                .frame(egui::Frame::NONE.fill(pal.pasteboard))
                .show(root, |ui| self.tool_strip(ui));
        }
        if self.settings.right_open && ui_shown {
            egui::Panel::left("options")
                .exact_size(crate::sidebar::side_w(!strip_shown))
                .resizable(false)
                .frame(egui::Frame::NONE.fill(pal.pasteboard))
                .show(root, |ui| self.options_sidebar(ui));
        }
        if self.settings.left_open && ui_shown {
            egui::Panel::right("layers")
                .exact_size(crate::sidebar::side_w(true))
                .resizable(false)
                .frame(egui::Frame::NONE.fill(pal.pasteboard))
                .show(root, |ui| self.layers_sidebar(ui));
        }
        egui::CentralPanel::default().frame(egui::Frame::NONE.fill(pal.pasteboard)).show(root, |ui| {
            if self.docs.is_empty() {
                self.start_screen(ui);
            } else {
                self.canvas(ui);
                if ui_shown {
                    self.canvas_hud(ui);
                }
            }
        });
        let _ = Margin::ZERO;
        self.tool_flyout(&ctx);
        self.modes_popover(&ctx);
        self.spring_palette(&ctx);
        self.dialogs(&ctx);
        // A colour, fill, stroke, effects or style being carried to an object: its chip follows
        // the pointer.
        crate::dropstyle::paint_carried(&ctx);
        // A presentation being shown, over everything.
        self.deck_show_ui(&ctx);
        // Exports still being written: their messages; PressCraft closes once they're done.
        self.export_poll(&ctx, now);
        if self.quit_requested && !crate::export::writing() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
}

impl App {
    fn screenshot_step(&mut self, ctx: &egui::Context, now: f64) {
        let Some(path) = self.screenshot.clone() else { return };
        ctx.request_repaint();
        let started = *self.shot_started.get_or_insert(now);
        let fonts_ready = self.font_rx.is_none() || now - started > 8.0;
        let test = std::env::var("PRESSCRAFT_TEST").ok();
        let scripted = test.is_some();
        // The tools bar's help waits 0.4 s of real time, which scripted frames may outrun.
        let tip_shown = test.as_deref() != Some("tip") || ctx.data(|d| d.get_temp::<(usize, f64)>(egui::Id::new("strip-tip"))).map(|(_, t)| now - t >= 0.6).unwrap_or(false);
        // PRESSCRAFT_HOVER_STILL: the pointer rests long enough for pop-up help to show.
        let tip_shown = tip_shown && (std::env::var_os("PRESSCRAFT_HOVER_STILL").is_none() || (self.frame_no > 160 && ctx.input(|i| i.pointer.time_since_last_movement()) >= crate::theme::TIP_DELAY + 0.4));
        // In Trace, the picture waits for the trace being made.
        let tracing = self.persona == Persona::Trace && self.trace.busy() && now - started < 45.0;
        let ready = !tracing && if scripted { self.frame_no >= 260 && tip_shown } else { (self.frame_no >= 120 || (now - started >= 4.0 && self.frame_no >= 10)) && fonts_ready };
        if now - started > 60.0 {
            eprintln!("screenshot: no picture after 60 s");
            std::process::exit(1);
        }
        if ready && !self.shot_requested {
            self.shot_requested = true;
            let slot = self.shot_image.clone();
            let repaint = ctx.clone();
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::ScreenshotCallback::new(move |img| {
                *slot.lock().unwrap() = Some(img);
                repaint.request_repaint();
            })));
        }
        let shot = self.shot_image.lock().unwrap().take();
        if let Some(img) = shot {
            let [w, h] = img.size;
            let bytes: Vec<u8> = img.pixels.iter().flat_map(|c| c.to_array()).collect();
            if let Some(buf) = image::RgbaImage::from_raw(w as u32, h as u32, bytes) {
                if let Some(dir) = path.parent() {
                    let _ = std::fs::create_dir_all(dir);
                }
                if let Err(e) = buf.save(&path) {
                    eprintln!("could not save screenshot: {e}");
                }
            }
            std::process::exit(0);
        }
    }

    pub fn close_doc(&mut self, i: usize) {
        if i >= self.docs.len() {
            return;
        }
        if self.docs[i].dirty {
            self.dialog = Some(crate::dialogs::Dialog::ConfirmClose(i));
            return;
        }
        self.docs.remove(i);
        if self.active >= self.docs.len() {
            self.active = self.docs.len().saturating_sub(1);
        }
    }

    fn start_screen(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal;
        let rect = ui.available_rect_before_wrap();
        ui.painter().rect_filled(rect, 0.0, pal.pasteboard);
        let cw = 620.0f32.min(rect.width() - 40.0).max(320.0);
        let ch = (rect.height() - 60.0).clamp(300.0, 640.0);
        let card = Rect::from_center_size(rect.center(), Vec2::new(cw, ch));
        crate::theme::paint_card(ui, card, &pal);
        let inner = card.shrink(28.0);
        ui.scope_builder(egui::UiBuilder::new().max_rect(inner), |ui| {
            egui::ScrollArea::vertical().id_salt("start-screen").max_height(inner.height()).auto_shrink([false, false]).show(ui, |ui| {
                ui.set_width(inner.width() - 12.0);
                ui.horizontal(|ui| {
                    if let Some(t) = crate::icons::app_icon(ui.ctx(), 128) {
                        ui.add(egui::Image::new((t.id(), Vec2::splat(64.0))));
                    }
                    ui.vertical(|ui| {
                        ui.label(egui::RichText::new("PressCraft").font(crate::theme::semibold(26.0)).color(pal.ink));
                        ui.label(egui::RichText::new("Draw, Form y Pixel en una sola app").color(pal.muted));
                    });
                });
                ui.add_space(18.0);
                let modes = self.settings.visible_modes();
                let avail = ui.available_width();
                // As many tiles to a row as fit (at least 132 points wide each).
                let per_row = (((avail + 8.0) / (132.0 + 8.0)).floor() as usize).clamp(1, modes.len().max(1));
                let w = ((avail - 8.0 * (per_row as f32 - 1.0)) / per_row as f32).min(178.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);
                    for persona in modes {
                        // Each mode's icon and name; what it's for is its pop-up help.
                        let (r, resp) = ui.allocate_exact_size(Vec2::new(w, 92.0), egui::Sense::click());
                        let fill = if resp.hovered() { pal.hover } else { pal.panel };
                        ui.painter().rect_filled(r, CornerRadius::same(10), fill);
                        ui.painter().rect_stroke(r, CornerRadius::same(10), Stroke::new(1.0, pal.line), egui::StrokeKind::Inside);
                        crate::icons::paint(ui, persona.icon(), Rect::from_center_size(egui::pos2(r.center().x, r.top() + 36.0), Vec2::splat(28.0)), pal.accent);
                        ui.painter().text(egui::pos2(r.center().x, r.top() + 70.0), egui::Align2::CENTER_CENTER, persona.name(), crate::theme::semibold(13.0), pal.ink);
                        if resp.tip(persona.description()).clicked() {
                            self.set_persona(persona);
                            if persona == Persona::Trace {
                                // Trace starts from a picture: it opens one to trace.
                                self.action(crate::menus::Action::Open, ui.ctx());
                            } else {
                                self.dialog = Some(crate::dialogs::Dialog::new_document(persona));
                            }
                        }
                    }
                });
                ui.add_space(16.0);
                ui.horizontal_wrapped(|ui| {
                    if crate::dialogs_ui::primary(ui, &pal, "Nuevo documento…") {
                        self.dialog = Some(crate::dialogs::Dialog::new_document(self.persona));
                    }
                    if ui.button("Abrir…").clicked() {
                        self.action(crate::menus::Action::Open, ui.ctx());
                    }
                    if ui.button("Documento de muestra").clicked() {
                        self.docs.push(DocTab::new(crate::sample::sample_document(), None));
                        self.active = self.docs.len() - 1;
                        self.set_persona(Persona::Layout);
                    }
                });
                if !self.settings.recent.is_empty() {
                    ui.add_space(10.0);
                    crate::theme::section_title(ui, &pal, "Recientes");
                    let recent = self.settings.recent.clone();
                    let row_w = ui.available_width();
                    egui::Frame::NONE.fill(pal.panel).corner_radius(8.0).inner_margin(egui::Margin::same(6)).show(ui, |ui| {
                        ui.set_width(row_w - 12.0);
                        egui::ScrollArea::vertical().id_salt("start-screen-recent").max_height(150.0).auto_shrink([false, true]).show(ui, |ui| {
                            for p in &recent {
                                let name = p.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
                                let folder = p.parent().map(|f| f.display().to_string()).unwrap_or_default();
                                let resp = ui.add(egui::Button::new(egui::RichText::new(&name).size(12.5)).frame(false).truncate()).tip(&folder);
                                if resp.clicked() {
                                    self.open_path(p);
                                }
                            }
                        });
                    });
                }
            });
        });
    }

}

/// Colours for the canvas overlays.
pub fn overlay_colors(pal: &Pal) -> (Color32, Color32, Color32) {
    let sel = pal.accent;
    let guide = Color32::from_rgb(0x00, 0xB4, 0xE6);
    let margin = Color32::from_rgb(0xC0, 0x4B, 0xD6);
    let _ = pal;
    (sel, guide, margin)
}
