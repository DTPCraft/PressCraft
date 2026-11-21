//! The tools of the studios (Vector, Layout, Pixel) and the groups that share one button of the
//! tools column: what each is called, its icon and key, the options it keeps,
//! and the geometry helpers the canvas work uses (hit testing, resizing, snapping, cutting paths,
//! smoothing freehand lines). What the tools do on the canvas is in `interact.rs`.

use crate::app::{DocTab, Persona};
use crate::model::*;
use crate::raster::SelOp;
use eframe::egui::{Pos2, Rect, Vec2};
use kurbo::{Affine, BezPath, ParamCurve, ParamCurveNearest, Point, Shape as _};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Tool {
    Move,
    Node,
    Hand,
    Zoom,
    Eyedropper,
    Pen,
    Pencil,
    VBrush,
    Rect,
    Ellipse,
    Polygon,
    Star,
    /// The Shape tool's other shapes (triangle, arrow, heart, spiral...).
    Shape(ShapeKind),
    Line,
    ArtText,
    FrameText,
    Gradient,
    Fill,
    /// Cuts a path where it is clicked (in the same "Cortar" group as Crop in every studio).
    Knife,
    RectFrame,
    EllipseFrame,
    MarqueeRect,
    MarqueeEllipse,
    Lasso,
    PolyLasso,
    Wand,
    Crop,
    Brush,
    PixelPencil,
    Eraser,
    Bucket,
    Clone,
    Blur,
    Sharpen,
    Smudge,
    Dodge,
    Burn,
    Sponge,
    /// Rectangle and ellipse by three points: a base at any angle, then the height.
    Rect3,
    Ellipse3,
    Table,
    Connector(ConnStyle),
    /// A calligraphic line (pen with a nib).
    Calligraphic,
    /// Mesh fill: a grid of colours on the object.
    Mesh,
    /// Outline: applies the outline settings to an object.
    Outline,
    Transparency,
    Shadow,
    Extrude,
    Envelope,
    Perspective,
    /// Pages: choose, resize by their edges, add, delete, rotate, reorder.
    PageTool,
    /// Healing brush and solarizing brush (pixels).
    Heal,
    Solarize,
}

pub struct ToolInfo {
    pub name: &'static str,
    pub icon: &'static str,
    pub key: char,
}

/// Each tool's name, icon and key. One action keeps one icon in every studio (the Cut group shows
/// the same crop and knife icons in Vector, Layout and Pixel), and no icon stands for two things.
pub fn info(t: Tool) -> ToolInfo {
    let i = |name, icon, key| ToolInfo { name, icon, key };
    match t {
        Tool::Move => i("Mover", "mouse-pointer-2", 'V'),
        Tool::Node => i("Nodo (selección directa)", "spline-pointer", 'A'),
        Tool::Hand => i("Mano", "hand", 'H'),
        Tool::Zoom => i("Zoom", "zoom-in", 'Z'),
        Tool::Eyedropper => i("Cuentagotas", "pipette", 'I'),
        Tool::Pen => i("Pluma", "pen-tool", 'P'),
        Tool::Pencil => i("Lápiz", "pencil", 'N'),
        Tool::VBrush => i("Pincel vectorial", "paintbrush", 'B'),
        Tool::Rect => i("Rectángulo", "square", 'M'),
        Tool::Ellipse => i("Elipse", "circle", 'L'),
        Tool::Polygon => i("Polígono", "hexagon", 'U'),
        Tool::Star => i("Estrella", "star", 'U'),
        Tool::Shape(k) => i(k.name(), k.icon(), 'U'),
        Tool::Line => i("Línea", "slash", '\\'),
        Tool::ArtText => i("Texto artístico", "type", 'T'),
        Tool::FrameText => i("Marco de texto", "text-cursor-input", 'T'),
        Tool::Gradient => i("Degradado", "blend", 'G'),
        Tool::Fill => i("Relleno", "paint-bucket", 'K'),
        Tool::Knife => i("Cuchillo", "knife", 'C'),
        Tool::RectFrame => i("Marco rectangular de imagen", "frame", 'F'),
        Tool::EllipseFrame => i("Marco elíptico de imagen", "circle-dot", 'F'),
        Tool::MarqueeRect => i("Marco rectangular (selección)", "square-dashed", 'M'),
        Tool::MarqueeEllipse => i("Marco elíptico (selección)", "circle-dashed", 'M'),
        Tool::Lasso => i("Lazo", "lasso", 'L'),
        Tool::PolyLasso => i("Lazo poligonal", "lasso-select", 'L'),
        Tool::Wand => i("Varita mágica", "wand-sparkles", 'W'),
        Tool::Crop => i("Recortar", "crop", 'C'),
        Tool::Brush => i("Pincel", "brush", 'B'),
        Tool::PixelPencil => i("Lápiz de píxeles", "pen-line", 'B'),
        Tool::Eraser => i("Borrador", "eraser", 'E'),
        Tool::Bucket => i("Bote de pintura", "paint-bucket", 'G'),
        Tool::Clone => i("Tampón de clonar", "stamp", 'S'),
        Tool::Blur => i("Desenfocar", "droplet", 'R'),
        Tool::Sharpen => i("Enfocar", "sharpen", 'R'),
        Tool::Smudge => i("Dedo", "pointer", 'R'),
        Tool::Dodge => i("Sobreexponer", "lollipop", 'O'),
        Tool::Burn => i("Subexponer", "flame", 'O'),
        Tool::Sponge => i("Esponja", "sponge", 'O'),
        Tool::Rect3 => i("Rectángulo de 3 puntos", "rect-3pt", 'M'),
        Tool::Ellipse3 => i("Elipse de 3 puntos", "ellipse-3pt", 'L'),
        Tool::Table => i("Tabla", "table", 'J'),
        Tool::Connector(s) => i(s.name(), s.icon(), ' '),
        Tool::Calligraphic => i("Línea caligráfica", "calligraphy", 'B'),
        Tool::Mesh => i("Relleno de malla", "mesh", ' '),
        Tool::Outline => i("Contorno", "outline-pen", 'Q'),
        Tool::Transparency => i("Transparencia", "transparency", ' '),
        Tool::Shadow => i("Sombra", "shadow", ' '),
        Tool::Extrude => i("Extrusión", "extrude", ' '),
        Tool::Envelope => i("Envoltura", "envelope-warp", ' '),
        Tool::Perspective => i("Perspectiva", "perspective", ' '),
        Tool::PageTool => i("Página", "page-tool", ' '),
        Tool::Heal => i("Pincel corrector", "bandage", 'J'),
        Tool::Solarize => i("Solarizar", "sun", 'O'),
    }
}

/// "Name (K)" for tooltips; tools without a key show their name alone.
pub fn label(t: Tool) -> String {
    let inf = info(t);
    if inf.key == ' ' {
        inf.name.to_string()
    } else {
        format!("{} ({})", inf.name, inf.key)
    }
}

/// A button of the tools column: tools that do the same kind of work share it and open from it
/// in a flyout (the tool groups of Illustrator and Affinity).
pub struct Group {
    pub name: &'static str,
    pub tools: &'static [Tool],
}

// 1 — Selection.
const MOVE: Group = Group { name: "Selección", tools: &[Tool::Move] };
const NODE: Group = Group { name: "Edición de nodos", tools: &[Tool::Node] };
// 2 — Frames, artistic text, tables.
const FRAMES: Group = Group { name: "Marcos", tools: &[Tool::FrameText, Tool::RectFrame, Tool::EllipseFrame] };
const ART_TEXT: Group = Group { name: "Texto artístico", tools: &[Tool::ArtText] };
const TABLE: Group = Group { name: "Tabla", tools: &[Tool::Table] };
// 3 — Shapes and lines.
const RECTS: Group = Group { name: "Rectángulo", tools: &[Tool::Rect, Tool::Rect3] };
const ELLIPSES: Group = Group { name: "Elipse", tools: &[Tool::Ellipse, Tool::Ellipse3] };
const POLYGONS: Group = Group { name: "Polígono, estrella y espiral", tools: &[Tool::Polygon, Tool::Star, Tool::Shape(ShapeKind::Spiral)] };
/// The Shapes button: basic shapes, arrows, callouts and more.
pub const SHAPES: &[Tool] = &[
    Tool::Shape(ShapeKind::Triangle),
    Tool::Shape(ShapeKind::Diamond),
    Tool::Shape(ShapeKind::Trapezoid),
    Tool::Shape(ShapeKind::Cross),
    Tool::Shape(ShapeKind::Arrow),
    Tool::Shape(ShapeKind::DoubleArrow),
    Tool::Shape(ShapeKind::Heart),
    Tool::Shape(ShapeKind::Lightning),
    Tool::Shape(ShapeKind::Smiley),
    Tool::Shape(ShapeKind::Burst),
    Tool::Shape(ShapeKind::Callout),
    Tool::Shape(ShapeKind::CalloutRound),
    Tool::Shape(ShapeKind::CalloutCloud),
    Tool::Shape(ShapeKind::Cloud),
    Tool::Shape(ShapeKind::Donut),
    Tool::Shape(ShapeKind::Pie),
    Tool::Shape(ShapeKind::Crescent),
    Tool::Shape(ShapeKind::Cog),
];
const SHAPE: Group = Group { name: "Formas", tools: SHAPES };
const DRAW: Group = Group { name: "Dibujo", tools: &[Tool::Pen, Tool::Pencil, Tool::Line] };
const ART_LINES: Group = Group { name: "Líneas artísticas", tools: &[Tool::VBrush, Tool::Calligraphic] };
pub const FLOW: &[Tool] = &[
    Tool::Shape(ShapeKind::FlowProcess),
    Tool::Shape(ShapeKind::FlowDecision),
    Tool::Shape(ShapeKind::FlowTerminator),
    Tool::Shape(ShapeKind::FlowData),
    Tool::Shape(ShapeKind::FlowDocument),
    Tool::Shape(ShapeKind::FlowPredefined),
    Tool::Shape(ShapeKind::FlowManualInput),
    Tool::Shape(ShapeKind::FlowPreparation),
    Tool::Shape(ShapeKind::FlowDatabase),
    Tool::Shape(ShapeKind::FlowConnector),
    Tool::Shape(ShapeKind::FlowOffPage),
    Tool::Shape(ShapeKind::FlowDelay),
    Tool::Shape(ShapeKind::FlowManualOp),
    Tool::Shape(ShapeKind::FlowDisplay),
];
const FLOWCHART: Group = Group { name: "Diagrama de flujo", tools: FLOW };
const CONNECTORS: Group = Group { name: "Conectores", tools: &[Tool::Connector(ConnStyle::Straight), Tool::Connector(ConnStyle::Elbow), Tool::Connector(ConnStyle::Curved)] };
// 4 — Fill and outline.
const FILLS: Group = Group { name: "Relleno interactivo", tools: &[Tool::Gradient, Tool::Mesh, Tool::Fill, Tool::Eyedropper] };
const OUTLINE: Group = Group { name: "Contorno", tools: &[Tool::Outline] };
// 5 — Effects.
const EFFECTS: Group = Group { name: "Efectos", tools: &[Tool::Transparency, Tool::Shadow, Tool::Extrude, Tool::Envelope, Tool::Perspective] };
// 6 — Pages (and cutting pages and paths).
const PAGES: Group = Group { name: "Página", tools: &[Tool::PageTool] };
const CUT: Group = Group { name: "Cortar", tools: &[Tool::Crop, Tool::Knife] };
// 7 — Pixels.
const MARQUEE: Group = Group { name: "Selección de píxeles", tools: &[Tool::MarqueeRect, Tool::MarqueeEllipse] };
const LASSO: Group = Group { name: "Lazo (mano alzada)", tools: &[Tool::Lasso, Tool::PolyLasso] };
const WAND: Group = Group { name: "Varita mágica", tools: &[Tool::Wand] };
const BRUSH: Group = Group { name: "Pincel", tools: &[Tool::Brush, Tool::PixelPencil, Tool::Eraser] };
const CLONE: Group = Group { name: "Clonar y corregir", tools: &[Tool::Clone, Tool::Heal] };
const RETOUCH: Group = Group { name: "Difuminar", tools: &[Tool::Blur, Tool::Smudge, Tool::Sharpen] };
const TONE: Group = Group { name: "Tono y solarizar", tools: &[Tool::Dodge, Tool::Burn, Tool::Sponge, Tool::Solarize] };
const FILL_PIXEL: Group = Group { name: "Relleno de píxeles", tools: &[Tool::Bucket, Tool::Gradient, Tool::Eyedropper] };
// 8 — View.
const HAND: Group = Group { name: "Mano", tools: &[Tool::Hand] };
const ZOOM: Group = Group { name: "Zoom", tools: &[Tool::Zoom] };

/// The sections of the tools bar, by what they do (each studio shows the ones it uses).
pub const SECTIONS: [&str; 9] = ["Selección", "Marcos, texto y tablas", "Formas y líneas", "Relleno y contorno", "Efectos", "Página", "Píxeles", "Vista", "Colores"];

/// The tool buttons each studio shows, section by section (None separates sections).
pub fn groups_for(p: Persona) -> Vec<Option<&'static Group>> {
    let vector_like = |frames_first: bool| -> Vec<Option<&'static Group>> {
        vec![
            Some(&MOVE),
            Some(&NODE),
            None,
            Some(if frames_first { &FRAMES } else { &ART_TEXT }),
            Some(if frames_first { &ART_TEXT } else { &FRAMES }),
            Some(&TABLE),
            None,
            Some(&RECTS),
            Some(&ELLIPSES),
            Some(&POLYGONS),
            Some(&SHAPE),
            Some(&DRAW),
            Some(&ART_LINES),
            Some(&FLOWCHART),
            Some(&CONNECTORS),
            None,
            Some(&FILLS),
            Some(&OUTLINE),
            None,
            Some(&EFFECTS),
            None,
            Some(&PAGES),
            Some(&CUT),
            None,
            Some(&HAND),
            Some(&ZOOM),
        ]
    };
    match p {
        Persona::Vector => vector_like(false),
        Persona::Layout => vector_like(true),
        Persona::Pixel => vec![
            Some(&MOVE),
            None,
            Some(&ART_TEXT),
            None,
            Some(&RECTS),
            Some(&SHAPE),
            Some(&DRAW),
            None,
            Some(&FILL_PIXEL),
            None,
            Some(&MARQUEE),
            Some(&LASSO),
            Some(&WAND),
            Some(&CUT),
            Some(&BRUSH),
            Some(&CLONE),
            Some(&RETOUCH),
            Some(&TONE),
            None,
            Some(&HAND),
            Some(&ZOOM),
        ],
    }
}

/// Every tool a studio has, in the order of its buttons.
pub fn tools_for(p: Persona) -> Vec<Tool> {
    groups_for(p).into_iter().flatten().flat_map(|g| g.tools.iter().copied()).collect()
}

/// The button (group) holding a tool in a studio.
pub fn group_of(p: Persona, t: Tool) -> Option<&'static Group> {
    groups_for(p).into_iter().flatten().find(|g| g.tools.contains(&t))
}

pub fn tool_hint(t: Tool) -> &'static str {
    match t {
        Tool::Move => "Clic para seleccionar; arrastra para mover. Mayús añade a la selección, ⌥ duplica al arrastrar. Tiradores: escalar; junto a las esquinas: rotar.",
        Tool::Node => "Clic en una curva para ver sus nodos; arrastra nodos y manejadores. Doble clic en un nodo: esquina o suave. ⌫ borra el nodo.",
        Tool::Hand => "Arrastra para desplazar la vista. Con cualquier herramienta, mantén la barra espaciadora.",
        Tool::Zoom => "Clic para acercar, ⌥ clic para alejar, arrastra un rectángulo para encuadrar.",
        Tool::Eyedropper => "Clic para tomar un color del documento (⌥ para el trazo o el color secundario).",
        Tool::Pen => "Clic: nodo de esquina. Clic y arrastrar: nodo suave. Clic en el primer nodo cierra la curva; ↩ o esc terminan.",
        Tool::Pencil => "Arrastra para dibujar a mano alzada; la curva se suaviza al soltar.",
        Tool::VBrush => "Arrastra para pintar un trazo vectorial con el grosor de la barra contextual.",
        Tool::Rect | Tool::Ellipse | Tool::Polygon | Tool::Star | Tool::Line | Tool::Shape(_) => "Arrastra para dibujar. Mayús mantiene las proporciones, ⌥ dibuja desde el centro. Mantén pulsado el botón Forma para elegir otra.",
        Tool::ArtText => "Clic para escribir texto artístico, o en un texto para editarlo.",
        Tool::FrameText => "Arrastra para crear un marco de texto, o haz clic en un texto para editarlo.",
        Tool::Gradient => "Arrastra sobre un objeto (o una capa de píxeles) para aplicar un degradado; ⌥ lo hace radial.",
        Tool::Fill => "Clic en un objeto para darle el color de relleno actual.",
        Tool::Knife => "Clic sobre una curva para cortarla en ese punto.",
        Tool::RectFrame | Tool::EllipseFrame => "Arrastra para crear un marco de imagen; Archivo › Colocar… lo llena.",
        Tool::MarqueeRect | Tool::MarqueeEllipse => "Arrastra para seleccionar. Mayús añade, ⌥ resta, Mayús+⌥ interseca. Clic fuera deselecciona.",
        Tool::Lasso => "Arrastra alrededor de una zona para seleccionarla.",
        Tool::PolyLasso => "Clic para cada vértice; doble clic o ↩ cierran la selección.",
        Tool::Wand => "Clic para seleccionar los píxeles de color parecido (tolerancia en la barra contextual).",
        Tool::Crop => "Arrastra el área de la página que quieres conservar; ↩ o «Aplicar» recortan, esc cancela.",
        Tool::Brush | Tool::PixelPencil => "Pinta sobre la capa de píxeles con el color principal. [ y ] cambian el tamaño.",
        Tool::Eraser => "Borra píxeles de la capa activa.",
        Tool::Bucket => "Clic para rellenar los píxeles de color parecido con el color principal.",
        Tool::Clone => "⌥ clic define el origen; después pinta para clonar desde él.",
        Tool::Blur | Tool::Sharpen | Tool::Smudge => "Pinta sobre los píxeles para desenfocar, enfocar o arrastrar el color.",
        Tool::Dodge | Tool::Burn | Tool::Sponge => "Pinta para aclarar, oscurecer o quitar saturación.",
        Tool::Rect3 | Tool::Ellipse3 => "Arrastra la base (en cualquier ángulo), suelta y mueve el puntero para dar la altura; haz clic para terminar.",
        Tool::Table => "Arrastra para crear una tabla. Con la tabla elegida, haz doble clic en una celda para escribir en ella desde la paleta.",
        Tool::Connector(_) => "Arrastra de un objeto a otro para unirlos: la línea los sigue cuando se mueven. Las puntas de flecha están en Contorno.",
        Tool::Calligraphic => "Arrastra para trazar una línea caligráfica: el grosor cambia con la dirección, como una plumilla.",
        Tool::Mesh => "Haz clic en un objeto para darle un relleno de malla; luego elige un nodo y su color en la paleta.",
        Tool::Outline => "Haz clic en un objeto para darle el contorno de la paleta: color, grosor, estilo, esquinas, extremos, posición, flechas, caligrafía y grosor variable.",
        Tool::Transparency => "Arrastra sobre un objeto para que se desvanezca en esa dirección; ⌥ lo hace radial. La paleta da transparencia uniforme.",
        Tool::Shadow => "Arrastra desde un objeto para darle una sombra en esa dirección y a esa distancia.",
        Tool::Extrude => "Arrastra desde un objeto para extruirlo en profundidad, en esa dirección.",
        Tool::Envelope => "Elige un objeto y arrastra sus ocho tiradores para curvarlo; la paleta tiene envolturas listas.",
        Tool::Perspective => "Elige un objeto y arrastra sus esquinas para ponerlo en perspectiva.",
        Tool::PageTool => "Haz clic en una página para elegirla y arrastra sus bordes para cambiar su tamaño. La paleta añade, borra, gira y ordena páginas.",
        Tool::Heal => "Pinta sobre manchas y defectos: los cubre con lo que los rodea.",
        Tool::Solarize => "Pinta para solarizar: invierte los tonos claros donde pasa el pincel.",
    }
}

pub fn is_pixel_brush(t: Tool) -> bool {
    matches!(t, Tool::Brush | Tool::PixelPencil | Tool::Eraser | Tool::Clone | Tool::Blur | Tool::Sharpen | Tool::Smudge | Tool::Dodge | Tool::Burn | Tool::Sponge | Tool::Heal | Tool::Solarize)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BrushSettings {
    pub size: f32,
    pub hardness: f32,
    pub opacity: f32,
    pub flow: f32,
    pub spacing: f32,
    pub strength: f32,
}

impl Default for BrushSettings {
    fn default() -> Self {
        BrushSettings { size: 48.0, hardness: 0.6, opacity: 1.0, flow: 0.85, spacing: 0.12, strength: 0.5 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShapeOpts {
    pub radius: f64,
    pub sides: u32,
    pub star_points: u32,
    pub inner: f64,
    pub vbrush_width: f64,
    /// The setting of each of the Shape tool's other shapes (by `ShapeKind::idx`).
    pub preset: [f64; ShapeKind::COUNT],
    /// New tables: rows and columns.
    pub table_rows: usize,
    pub table_cols: usize,
}

impl Default for ShapeOpts {
    fn default() -> Self {
        ShapeOpts { radius: 0.0, sides: 6, star_points: 5, inner: 0.5, vbrush_width: 6.0, preset: ShapeKind::ALL.map(|k| k.default_param()), table_rows: 4, table_cols: 3 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SelOpts {
    pub op: SelOp,
    pub feather: f32,
    pub tolerance: f32,
    pub contiguous: bool,
}

impl Default for SelOpts {
    fn default() -> Self {
        SelOpts { op: SelOp::New, feather: 0.0, tolerance: 32.0, contiguous: true }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum NodePart {
    Anchor,
    In,
    Out,
}

pub enum Drag {
    None,
    Pan { start_pan: Vec2, start: Pos2 },
    Marquee { page: usize, start: Point, cur: Point, add: bool },
    MoveSel { page: usize, start: Point, orig: Vec<(u64, Node)>, bounds: kurbo::Rect, moved: bool },
    Scale { page: usize, handle: usize, bounds: kurbo::Rect, orig: Vec<(u64, Node)> },
    Rotate { page: usize, center: Point, start_angle: f64, orig: Vec<(u64, Node)> },
    Create { page: usize, tool: Tool, start: Point, node: Option<u64> },
    PenDrag { node: u64 },
    Free { page: usize, tool: Tool, pts: Vec<Point> },
    NodeEdit { node: u64, sub: usize, idx: usize, part: NodePart, start: Point, orig: Node },
    Paint { layer: u64 },
    SelShape { page: usize, tool: Tool, start: Point, pts: Vec<Point>, op: SelOp },
    CropDrag { page: usize, start: Point },
    GradientDrag { page: usize, start: Point, cur: Point },
    TextSelect { node: u64 },
    ZoomRect { start: Pos2, cur: Pos2 },
    /// A 3-point rectangle or ellipse: the base p0-p1, then the height `h` (phase 2, no button).
    ThreePt { page: usize, tool: Tool, p0: Point, p1: Point, h: f64, phase2: bool },
    /// A connector being dragged out from `a` (attached to `from`).
    Connect { page: usize, style: ConnStyle, from: Option<u64>, a: Point, cur: Point },
    /// Transparency, shadow and extrusion: a vector dragged from the object.
    Vector { page: usize, tool: Tool, node: u64, start: Point, cur: Point, orig: Node },
    /// An envelope (kind 0) or perspective (kind 1) handle.
    FxHandle { node: u64, kind: u8, idx: usize, orig: Node },
    /// A page edge or corner (0..8, as the selection handles).
    PageResize { page: usize, handle: usize, start: Point, w0: f64, h0: f64 },
}

/// The node under `pt` on a page (top first). Picks the object inside its layer, or the deepest
/// one when `deep`.
pub fn hit_test(page: &Page, pt: Point, tol: f64, deep: bool) -> Option<u64> {
    for layer in page.layers.iter().rev() {
        if !layer.visible || layer.locked {
            continue;
        }
        if layer.is_group() {
            for c in layer.children.iter().rev() {
                if !c.visible || c.locked {
                    continue;
                }
                if node_hit(c, pt, tol) {
                    return Some(if deep { deepest(c, pt, tol) } else { c.id });
                }
            }
        } else if node_hit(layer, pt, tol) {
            return Some(layer.id);
        }
    }
    None
}

fn deepest(n: &Node, pt: Point, tol: f64) -> u64 {
    if n.is_group() {
        for c in n.children.iter().rev() {
            if c.visible && !c.locked && node_hit(c, pt, tol) {
                return deepest(c, pt, tol);
            }
        }
    }
    n.id
}

pub fn node_hit(n: &Node, pt: Point, tol: f64) -> bool {
    if !n.visible {
        return false;
    }
    match &n.kind {
        Kind::Group => n.children.iter().any(|c| node_hit(c, pt, tol)),
        Kind::Shape(s) => {
            let inv = s.xf.a().inverse();
            let lp = inv * pt;
            let scale = s.xf.a().determinant().abs().sqrt().max(1e-6);
            let ltol = tol / scale;
            let bez = s.geom.to_bez();
            let bb = s.local_bounds().inflate(ltol + s.stroke.width, ltol + s.stroke.width);
            if !bb.contains(lp) {
                return false;
            }
            if (!s.fill.is_none() || s.frame || !n.children.is_empty()) && bez.contains(lp) {
                return true;
            }
            let reach = ltol + if s.stroke.visible() { s.stroke.width / 2.0 } else { 0.0 };
            let near = bez.segments().any(|seg| seg.nearest(lp, 0.1).distance_sq <= reach * reach);
            near
        }
        Kind::Text(t) => {
            let lp = t.xf.a().inverse() * pt;
            kurbo::Rect::new(0.0, 0.0, t.w, t.h).inflate(tol, tol).contains(lp)
        }
        Kind::Pixel(p) => {
            let lp = p.xf.a().inverse() * pt;
            if !p.local_bounds().contains(lp) {
                return false;
            }
            let (x, y) = (lp.x.max(0.0) as u32, lp.y.max(0.0) as u32);
            p.raster.0.pixel(x.min(p.raster.w() - 1), y.min(p.raster.h() - 1)).map(|c| c.alpha() > 8).unwrap_or(false)
        }
        Kind::Adjust(_) => false,
    }
}

/// Handles of a selection box in screen space: nw, n, ne, e, se, s, sw, w.
pub fn handle_points(r: Rect) -> [Pos2; 8] {
    let (l, t, rr, b, cx, cy) = (r.left(), r.top(), r.right(), r.bottom(), r.center().x, r.center().y);
    [Pos2::new(l, t), Pos2::new(cx, t), Pos2::new(rr, t), Pos2::new(rr, cy), Pos2::new(rr, b), Pos2::new(cx, b), Pos2::new(l, b), Pos2::new(l, cy)]
}

/// Resizes a node by `m` (page space, scale and move only): frames, rectangles and ellipses
/// change size (strokes and text keep theirs), paths move their nodes, pixels scale; a picture
/// inside a frame stays (the frame crops it), as in page layout apps.
pub fn resize_node(n: &mut Node, m: Affine, top: bool) {
    let plain = |a: Affine| {
        let c = a.as_coeffs();
        c[1].abs() < 1e-9 && c[2].abs() < 1e-9 && (c[0] - 1.0).abs() < 1e-9 && (c[3] - 1.0).abs() < 1e-9
    };
    let mc = m.as_coeffs();
    let (sx, sy) = (mc[0], mc[3]);
    match &mut n.kind {
        Kind::Text(t) if plain(t.xf.a()) => {
            let r = m.transform_rect_bbox(t.xf.a().transform_rect_bbox(kurbo::Rect::new(0.0, 0.0, t.w, t.h)));
            t.xf = Xf::translate(r.x0, r.y0);
            if t.kind == TextKind::Frame {
                t.w = r.width().max(4.0);
                t.h = r.height().max(4.0);
            }
        }
        Kind::Shape(s) if plain(s.xf.a()) && !matches!(s.geom, Geom::Path(_)) => {
            let old = s.xf.a().transform_rect_bbox(s.local_bounds());
            let r = m.transform_rect_bbox(old);
            s.xf = Xf::translate(r.x0, r.y0);
            let (w, h) = (r.width().max(0.5), r.height().max(0.5));
            if let Some((gw, gh)) = s.geom.size_mut() {
                *gw = w;
                *gh = h;
            }
            if sx < 0.0 || sy < 0.0 {
                let flip = Affine::translate((w / 2.0, h / 2.0)) * Affine::scale_non_uniform(sx.signum(), sy.signum()) * Affine::translate((-w / 2.0, -h / 2.0));
                s.xf.set(s.xf.a() * flip);
            }
        }
        Kind::Shape(s) if plain(s.xf.a()) => {
            let xf = s.xf.a();
            let a = xf.inverse() * m * xf;
            if let Geom::Path(p) = &mut s.geom {
                for sp in &mut p.subs {
                    for nd in &mut sp.nodes {
                        for q in [&mut nd.p, &mut nd.cin, &mut nd.cout] {
                            let v = a * Point::new(q[0], q[1]);
                            *q = [v.x, v.y];
                        }
                    }
                }
            }
        }
        Kind::Shape(s) => s.xf.set(m * s.xf.a()),
        Kind::Text(t) => t.xf.set(m * t.xf.a()),
        Kind::Pixel(p) => p.xf.set(m * p.xf.a()),
        _ => {}
    }
    if let Some(mk) = &mut n.mask {
        mk.xf.set(m * mk.xf.a());
    }
    let is_frame = matches!(&n.kind, Kind::Shape(s) if s.frame);
    if n.is_group() || (!is_frame && !top) || (!is_frame && !n.children.is_empty()) {
        for c in &mut n.children {
            resize_node(c, m, false);
        }
    }
}

pub fn replace_node(doc: &mut Document, id: u64, n: Node) {
    if let Some(slot) = doc.get_mut(id) {
        *slot = n;
    }
}

/// Snapping: moves `delta` so the moving box's edges or centre land on page edges, margins,
/// guides or other objects within `tol`. Returns the snapped delta and the lines hit.
pub fn snap(tab: &DocTab, page: usize, moving: kurbo::Rect, delta: kurbo::Vec2, tol: f64, skip: &[u64]) -> (kurbo::Vec2, Vec<(bool, f64)>) {
    let Some(p) = tab.pages().get(page) else { return (delta, vec![]) };
    let mut xs = vec![0.0, p.w / 2.0, p.w, p.margins[1], p.w - p.margins[3]];
    let mut ys = vec![0.0, p.h / 2.0, p.h, p.margins[0], p.h - p.margins[2]];
    for g in &p.guides {
        if g.vertical {
            xs.push(g.pos);
        } else {
            ys.push(g.pos);
        }
    }
    for l in &p.layers {
        let items: Vec<&Node> = if l.is_group() { l.children.iter().collect() } else { vec![l] };
        for c in items {
            if skip.contains(&c.id) || !c.visible {
                continue;
            }
            if let Some(b) = c.page_bounds() {
                xs.extend([b.x0, b.center().x, b.x1]);
                ys.extend([b.y0, b.center().y, b.y1]);
            }
        }
    }
    let best = |cands: &[f64], edges: [f64; 3]| -> Option<(f64, f64)> {
        let mut b: Option<(f64, f64)> = None;
        for &e in &edges {
            for &c in cands {
                let d = c - e;
                if d.abs() <= tol && b.map(|x| d.abs() < x.0.abs()).unwrap_or(true) {
                    b = Some((d, c));
                }
            }
        }
        b
    };
    let mut out = delta;
    let mut lines = vec![];
    let m = moving + delta;
    if let Some((d, c)) = best(&xs, [m.x0, m.center().x, m.x1]) {
        out.x += d;
        lines.push((true, c));
    }
    if let Some((d, c)) = best(&ys, [m.y0, m.center().y, m.y1]) {
        out.y += d;
        lines.push((false, c));
    }
    (out, lines)
}

pub fn constrain(start: Point, p: Point, square: bool, center: bool) -> kurbo::Rect {
    let mut d = p - start;
    if square {
        let s = d.x.abs().max(d.y.abs());
        d = kurbo::Vec2::new(s * if d.x < 0.0 { -1.0 } else { 1.0 }, s * if d.y < 0.0 { -1.0 } else { 1.0 });
    }
    if center {
        kurbo::Rect::new(start.x - d.x.abs(), start.y - d.y.abs(), start.x + d.x.abs(), start.y + d.y.abs())
    } else {
        kurbo::Rect::from_points(start, start + d)
    }
}

/// Splits a shape's outline at the point nearest to `pt` (page space). A closed path opens
/// there; an open path is cut in two and the second half is returned.
pub fn cut_path(n: &mut Node, pt: Point, tol: f64) -> Option<VPath> {
    let Kind::Shape(s) = &mut n.kind else { return None };
    if !matches!(s.geom, Geom::Path(_)) {
        s.geom = Geom::Path(VPath::from_bez(&s.geom.to_bez()));
    }
    let lp = s.xf.a().inverse() * pt;
    let Geom::Path(path) = &mut s.geom else { return None };
    let mut best: Option<(usize, usize, f64, f64)> = None;
    for (si, sp) in path.subs.iter().enumerate() {
        let n = sp.nodes.len();
        let segs = if sp.closed { n } else { n.saturating_sub(1) };
        for i in 0..segs {
            let a = sp.nodes[i];
            let b = sp.nodes[(i + 1) % n];
            let c = kurbo::CubicBez::new((a.p[0], a.p[1]), (a.cout[0], a.cout[1]), (b.cin[0], b.cin[1]), (b.p[0], b.p[1]));
            let nr = c.nearest(lp, 0.01);
            if best.map(|x| nr.distance_sq < x.3).unwrap_or(true) {
                best = Some((si, i, nr.t, nr.distance_sq));
            }
        }
    }
    let (si, i, t, d2) = best?;
    if d2 > tol * tol * 4.0 {
        return None;
    }
    let sp = &mut path.subs[si];
    let n_nodes = sp.nodes.len();
    let a = sp.nodes[i];
    let b = sp.nodes[(i + 1) % n_nodes];
    let c = kurbo::CubicBez::new((a.p[0], a.p[1]), (a.cout[0], a.cout[1]), (b.cin[0], b.cin[1]), (b.p[0], b.p[1]));
    let (l, r) = (c.subsegment(0.0..t), c.subsegment(t..1.0));
    let mid = PNode { p: [l.p3.x, l.p3.y], cin: [l.p2.x, l.p2.y], cout: [r.p1.x, r.p1.y], smooth: true };
    sp.nodes[i].cout = [l.p1.x, l.p1.y];
    sp.nodes[(i + 1) % n_nodes].cin = [r.p2.x, r.p2.y];
    if sp.closed {
        let mut nodes = vec![PNode { cin: mid.p, ..mid }];
        for k in 1..=n_nodes {
            nodes.push(sp.nodes[(i + k) % n_nodes]);
        }
        nodes.push(PNode { cout: mid.p, ..mid });
        sp.nodes = nodes;
        sp.closed = false;
        None
    } else {
        let tail: Vec<PNode> = std::iter::once(PNode { cin: mid.p, ..mid }).chain(sp.nodes[i + 1..].iter().copied()).collect();
        sp.nodes.truncate(i + 1);
        sp.nodes.push(PNode { cout: mid.p, ..mid });
        Some(VPath { subs: vec![SubPath { nodes: tail, closed: false }] })
    }
}

/// Smooths freehand points into a curve: thins the points, passes a Catmull-Rom spline through
/// them (smooth everywhere), then fits as few Bézier segments as the accuracy allows.
pub fn fit_freehand(pts: &[Point], accuracy: f64) -> VPath {
    let mut thin: Vec<Point> = vec![];
    for p in pts {
        if thin.last().map(|l| (*l - *p).hypot() >= accuracy * 2.0).unwrap_or(true) {
            thin.push(*p);
        }
    }
    if let (Some(l), Some(p)) = (thin.last().copied(), pts.last().copied()) {
        if l != p {
            thin.push(p);
        }
    }
    let mut b = BezPath::new();
    if thin.len() < 2 {
        if let Some(f) = pts.first() {
            b.move_to(*f);
            b.line_to(*pts.last().unwrap());
        }
        return VPath::from_bez(&b);
    }
    b.move_to(thin[0]);
    for i in 0..thin.len() - 1 {
        let p0 = if i == 0 { thin[0] } else { thin[i - 1] };
        let (p1, p2) = (thin[i], thin[i + 1]);
        let p3 = if i + 2 < thin.len() { thin[i + 2] } else { p2 };
        let c1 = p1 + (p2 - p0) / 6.0;
        let c2 = p2 - (p3 - p1) / 6.0;
        b.curve_to(c1, c2, p2);
    }
    let opts = kurbo::simplify::SimplifyOptions::default().angle_thresh(0.6);
    let s = kurbo::simplify::simplify_bezpath(b.elements().iter().cloned(), accuracy, &opts);
    VPath::from_bez(if s.elements().len() > 1 { &s } else { &b })
}

/// Gives copies of text frames their own copies of the stories they show.
pub fn duplicate_stories(doc: &mut Document, ids: &[u64]) {
    for id in ids {
        let mut frames = vec![];
        if let Some(n) = doc.get(*id) {
            n.walk(&mut |c| {
                if let Kind::Text(t) = &c.kind {
                    frames.push((c.id, t.story));
                }
            });
        }
        for (fid, sid) in frames {
            if let Some(s) = doc.story(sid).cloned() {
                let nsid = doc.new_id();
                doc.stories.push(Story { id: nsid, paras: s.paras, frames: vec![fid] });
                if let Some(Node { kind: Kind::Text(t), .. }) = doc.get_mut(fid) {
                    t.story = nsid;
                }
            }
        }
    }
}

/// A new object for a drawing tool covering `r`.
pub fn new_shape_node(id: u64, tool: Tool, r: kurbo::Rect, fill: &Paint, stroke: &StrokeStyle, o: &ShapeOpts, doc: &mut Document) -> Node {
    let (w, h) = (r.width().max(1.0), r.height().max(1.0));
    let mk = |geom: Geom, name: &str, fill: Paint, stroke: StrokeStyle, frame: bool| Node::new(id, name, Kind::Shape(ShapeData { geom, fill, stroke, xf: Xf::translate(r.x0, r.y0), frame }));
    match tool {
        Tool::Rect => mk(Geom::Rect { w, h, r: o.radius }, "Rectángulo", fill.clone(), stroke.clone(), false),
        Tool::Ellipse => mk(Geom::Ellipse { w, h }, "Elipse", fill.clone(), stroke.clone(), false),
        Tool::Polygon => mk(Geom::Polygon { w, h, sides: o.sides, star: false, inner: o.inner }, "Polígono", fill.clone(), stroke.clone(), false),
        Tool::Star => mk(Geom::Polygon { w, h, sides: o.star_points, star: true, inner: o.inner }, "Estrella", fill.clone(), stroke.clone(), false),
        Tool::Shape(k) => {
            let geom = Geom::Preset { kind: k, w, h, a: o.preset[k.idx()] };
            if k.closed() {
                mk(geom, k.name(), fill.clone(), stroke.clone(), false)
            } else {
                // Open shapes (the spiral) take the stroke, or a thin black line.
                let st = if stroke.visible() { stroke.clone() } else { StrokeStyle::solid(Rgba::BLACK, 1.0) };
                mk(geom, k.name(), Paint::None, st, false)
            }
        }
        Tool::Line => {
            let st = if stroke.visible() { stroke.clone() } else { StrokeStyle::solid(Rgba::BLACK, 1.0) };
            Node::new(id, "Línea", Kind::Shape(ShapeData { geom: Geom::Path(VPath { subs: vec![SubPath { nodes: vec![PNode::corner(r.x0, r.y0), PNode::corner(r.x1, r.y1)], closed: false }] }), fill: Paint::None, stroke: st, xf: Xf::default(), frame: false }))
        }
        Tool::RectFrame => mk(Geom::Rect { w, h, r: 0.0 }, "Marco de imagen", Paint::None, StrokeStyle::default(), true),
        Tool::EllipseFrame => mk(Geom::Ellipse { w, h }, "Marco elíptico", Paint::None, StrokeStyle::default(), true),
        Tool::Table => {
            let (rows, cols) = (o.table_rows.max(1), o.table_cols.max(1));
            mk(Geom::Table(Box::new(TableData::new(w, h, rows, cols))), "Tabla", Paint::None, StrokeStyle::default(), false)
        }
        Tool::FrameText => {
            let sid = doc.new_id();
            let style = doc.para_style("Cuerpo").or_else(|| doc.para_styles.first()).cloned().unwrap();
            doc.stories.push(Story { id: sid, paras: vec![Para::new("", &style.name, style.char.clone(), style.para.clone())], frames: vec![id] });
            Node::new(id, "Marco de texto", Kind::Text(TextData { kind: TextKind::Frame, w, h, xf: Xf::translate(r.x0, r.y0), story: sid, columns: 1, gutter: 12.0, inset: 0.0, valign: VAlign::Top, fill: Paint::None, stroke: StrokeStyle::default() }))
        }
        _ => mk(Geom::Rect { w, h, r: 0.0 }, "Rectángulo", fill.clone(), stroke.clone(), false),
    }
}

/// Follows the pointer while a new object is being dragged out.
pub fn update_created(n: &mut Node, tool: Tool, end: Point, r: kurbo::Rect) {
    let (w, h) = (r.width().max(0.5), r.height().max(0.5));
    match &mut n.kind {
        Kind::Shape(s) => {
            if tool == Tool::Line {
                if let Geom::Path(p) = &mut s.geom {
                    p.subs[0].nodes[1] = PNode::corner(end.x, end.y);
                }
                return;
            }
            s.xf = Xf::translate(r.x0, r.y0);
            if let Some((gw, gh)) = s.geom.size_mut() {
                *gw = w;
                *gh = h;
            }
        }
        Kind::Text(t) => {
            t.xf = Xf::translate(r.x0, r.y0);
            t.w = w;
            t.h = h;
        }
        _ => {}
    }
}

pub fn sel_op(m: eframe::egui::Modifiers, default: SelOp) -> SelOp {
    match (m.shift, m.alt) {
        (true, true) => SelOp::Intersect,
        (true, false) => SelOp::Add,
        (false, true) => SelOp::Subtract,
        _ => default,
    }
}
